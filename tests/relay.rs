//! What reaches the Mac and the phone, checked with a stand-in for each.

use std::net::SocketAddr;
use std::os::unix::fs::PermissionsExt;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use mac_viewer::server::{Config, router};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::{sleep, timeout};
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;

const ORIGIN: &str = "https://mac-viewer.example.ts.net";
const SOON: Duration = Duration::from_secs(5);
/// In bytes per millisecond, as on Wi-Fi.
const FAST: usize = 5_000;
const WIDTH: usize = 1280;
const HEIGHT: usize = 768;
const TIGHT: i32 = 7;
const CURSOR: i32 = -239;
const NEW_SIZE: i32 = -223;

/// The Mac's side of a connection.
struct Mac {
    stream: TcpStream,
}

impl Mac {
    async fn take(&mut self, count: usize) -> Vec<u8> {
        let mut bytes = vec![0; count];
        timeout(SOON, self.stream.read_exact(&mut bytes)).await.expect("no answer").unwrap();
        bytes
    }

    async fn send(&mut self, bytes: &[u8]) {
        timeout(SOON, self.stream.write_all(bytes)).await.expect("nobody reads this").unwrap();
    }

    /// The next whole message from the viewer.
    async fn message(&mut self) -> Vec<u8> {
        let mut message = self.take(1).await;
        let rest = match message[0] {
            0 => 19,
            2 => {
                message.extend(self.take(3).await);
                usize::from(u16::from_be_bytes([message[2], message[3]])) * 4
            }
            3 => 9,
            4 => 7,
            5 => 5,
            6 => {
                message.extend(self.take(7).await);
                u32::from_be_bytes(message[4..8].try_into().unwrap()) as usize
            }
            other => panic!("unexpected message {other}"),
        };
        message.extend(self.take(rest).await);
        message
    }

    /// Waits until the viewer asks for a picture.
    async fn asked(&mut self) {
        while self.message().await[0] != 3 {}
    }

    async fn show(&mut self, left: usize, top: usize, picture: &Picture) {
        let mut message = vec![0, 0, 0, 1];
        message.extend(area(left, top, picture.width, picture.height, 0));
        message.extend(&picture.pixels);
        self.send(&message).await;
    }

    /// Shows something new whenever the viewer asks.
    async fn keep_moving(&mut self) {
        let mut photo = Picture::photo(WIDTH, HEIGHT);
        loop {
            photo.pixels.iter_mut().for_each(|color| *color = color.wrapping_add(6));
            self.asked().await;
            self.show(0, 0, &photo).await;
        }
    }
}

fn area(left: usize, top: usize, width: usize, height: usize, encoding: i32) -> Vec<u8> {
    let mut bytes: Vec<u8> =
        [left, top, width, height].iter().flat_map(|&n| (n as u16).to_be_bytes()).collect();
    bytes.extend(encoding.to_be_bytes());
    bytes
}

#[derive(Clone)]
struct Picture {
    width: usize,
    height: usize,
    pixels: Vec<u8>,
}

impl Picture {
    /// Smooth colors with some grain, which lossless compression can't do much with.
    fn photo(width: usize, height: usize) -> Self {
        let mut grain = 7u32;
        let pixels = (0..width * height)
            .flat_map(|i| {
                let (x, y) = (i % width, i / width);
                grain = grain.wrapping_mul(1_103_515_245).wrapping_add(12345);
                let light = (grain >> 16) as usize % 12;
                [
                    (x * 200 / width + light) as u8,
                    (y * 200 / height + light) as u8,
                    ((x + y) * 200 / (width + height) + light) as u8,
                    0,
                ]
            })
            .collect();
        Self { width, height, pixels }
    }

    fn plain(width: usize, height: usize, [red, green, blue]: [u8; 3]) -> Self {
        Self { width, height, pixels: [red, green, blue, 0].repeat(width * height) }
    }

    fn put(&mut self, left: usize, top: usize, other: &Picture) {
        for row in 0..other.height {
            let at = ((top + row) * self.width + left) * 4;
            let from = row * other.width * 4;
            self.pixels[at..at + other.width * 4]
                .copy_from_slice(&other.pixels[from..from + other.width * 4]);
        }
    }

    /// How far the colors are off on average, from 0 to 255.
    fn difference(&self, other: &Picture) -> f64 {
        let total: u64 = self
            .pixels
            .chunks(4)
            .zip(other.pixels.chunks(4))
            .flat_map(|(a, b)| (0..3).map(|i| u64::from(a[i].abs_diff(b[i]))))
            .sum();
        total as f64 / (self.width * self.height * 3) as f64
    }
}

type Socket = tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<TcpStream>>;

/// The phone's side of a connection.
struct Phone {
    socket: Socket,
    unread: Vec<u8>,
    screen: Picture,
}

/// What one update brought.
struct Update {
    bytes: usize,
    /// The place and kind of every part.
    parts: Vec<(usize, usize, usize, usize, i32)>,
}

impl Phone {
    async fn open(helper: SocketAddr) -> Self {
        Self::open_from(helper, None).await
    }

    /// `address` is what Tailscale says about where the page is.
    async fn open_from(helper: SocketAddr, address: Option<&str>) -> Self {
        let mut request = format!("ws://{helper}/websockify").into_client_request().unwrap();
        request.headers_mut().insert("Origin", ORIGIN.parse().unwrap());
        if let Some(address) = address {
            request.headers_mut().insert("X-Forwarded-For", address.parse().unwrap());
        }
        let (socket, _) = tokio_tungstenite::connect_async(request).await.unwrap();
        Self { socket, unread: Vec::new(), screen: Picture::plain(WIDTH, HEIGHT, [0; 3]) }
    }

    /// Reads until there are `count` bytes. `None` when the connection ended.
    async fn try_take(&mut self, count: usize) -> Option<Vec<u8>> {
        while self.unread.len() < count {
            match timeout(SOON, self.socket.next()).await.expect("nothing arrived") {
                Some(Ok(Message::Binary(bytes))) => self.unread.extend_from_slice(&bytes),
                Some(Ok(Message::Ping(_))) => {}
                _ => return None,
            }
        }
        Some(self.unread.drain(..count).collect())
    }

    async fn take(&mut self, count: usize) -> Vec<u8> {
        self.try_take(count).await.expect("the connection ended")
    }

    async fn send(&mut self, bytes: &[u8]) {
        let sending = self.socket.send(Message::binary(bytes.to_vec()));
        timeout(SOON, sending).await.expect("nobody reads this").unwrap();
    }

    async fn ask(&mut self) {
        self.ask_for(true).await;
    }

    async fn ask_for(&mut self, only_changes: bool) {
        let mut message = vec![3, u8::from(only_changes)];
        message.extend(&area(0, 0, WIDTH, HEIGHT, 0)[..8]);
        self.send(&message).await;
    }

    /// Receives one update and draws it, as noVNC does.
    async fn update(&mut self) -> Update {
        let header = self.take(4).await;
        assert_eq!(header[0], 0, "expected a picture");
        let mut update = Update { bytes: 4, parts: Vec::new() };
        for _ in 0..u16::from_be_bytes([header[2], header[3]]) {
            let header = self.take(12).await;
            let number = |i: usize| usize::from(u16::from_be_bytes([header[i], header[i + 1]]));
            let (left, top, width, height) = (number(0), number(2), number(4), number(6));
            let encoding = i32::from_be_bytes(header[8..].try_into().unwrap());
            update.parts.push((left, top, width, height, encoding));
            update.bytes += 12;
            match encoding {
                TIGHT => {
                    assert_eq!(self.take(1).await, [0x90], "expected a JPEG");
                    let mut length = 0;
                    let mut length_bytes = 0;
                    loop {
                        let byte = usize::from(self.take(1).await[0]);
                        let bits = if length_bytes == 2 { byte } else { byte & 0x7f };
                        length |= bits << (7 * length_bytes);
                        length_bytes += 1;
                        if length_bytes == 3 || byte < 0x80 {
                            break;
                        }
                    }
                    let file = self.take(length).await;
                    update.bytes += 1 + length_bytes + length;
                    let mut decoder = jpeg_decoder::Decoder::new(&file[..]);
                    let colors = decoder.decode().expect("a valid JPEG");
                    let info = decoder.info().unwrap();
                    assert_eq!((info.width.into(), info.height.into()), (width, height));
                    let pixels = colors.chunks(3).flat_map(|c| [c[0], c[1], c[2], 0]).collect();
                    self.screen.put(left, top, &Picture { width, height, pixels });
                }
                CURSOR => {
                    let length = width * height * 4 + width.div_ceil(8) * height;
                    self.take(length).await;
                    update.bytes += length;
                }
                NEW_SIZE => self.screen = Picture::plain(width, height, [0; 3]),
                other => panic!("unexpected encoding {other}"),
            }
        }
        update
    }

    /// Receives updates until the screen looks like this. Returns how many bytes that took.
    /// Answers each one after as long as a connection with this speed would take.
    async fn until_shows(&mut self, picture: &Picture, bytes_per_ms: usize) -> usize {
        let mut bytes = 0;
        while self.screen.difference(picture) > 8.0 {
            let update = self.update().await;
            sleep(Duration::from_millis((update.bytes / bytes_per_ms) as u64)).await;
            self.ask().await;
            bytes += update.bytes;
        }
        bytes
    }

    /// Asks again and again until nothing arrives for a while.
    async fn until_quiet(&mut self) {
        loop {
            self.ask().await;
            let Ok(Some(Ok(message))) =
                timeout(Duration::from_millis(700), self.socket.next()).await
            else {
                return;
            };
            if let Message::Binary(bytes) = message {
                self.unread.extend_from_slice(&bytes);
                self.update().await;
            }
        }
    }
}

async fn start() -> (SocketAddr, TcpListener) {
    start_with("/usr/bin/false").await
}

/// `tailscale` stands in for Tailscale's own program.
async fn start_with(tailscale: &str) -> (SocketAddr, TcpListener) {
    let vnc = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let helper = listener.local_addr().unwrap();
    let app = router(Config {
        origin: ORIGIN.into(),
        vnc: vnc.local_addr().unwrap().to_string(),
        ping_every: Duration::from_secs(30),
        tailscale: tailscale.into(),
        name: "Mac Viewer".into(),
    });
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (helper, vnc)
}

async fn connect(helper: SocketAddr, vnc: &TcpListener) -> (Mac, Phone) {
    let phone = Phone::open(helper).await;
    let (stream, _) = vnc.accept().await.unwrap();
    (Mac { stream }, phone)
}

/// Signs in as noVNC does, and checks that neither side notices the helper.
async fn sign_in(mac: &mut Mac, phone: &mut Phone) {
    mac.send(b"RFB 003.889\n").await;
    assert_eq!(phone.take(12).await, b"RFB 003.889\n");
    phone.send(b"RFB 003.008\n").await;
    assert_eq!(mac.take(12).await, b"RFB 003.008\n");
    mac.send(&[2, 30, 2]).await;
    assert_eq!(phone.take(3).await, [2, 30, 2]);
    phone.send(&[30]).await;
    assert_eq!(mac.take(1).await, [30]);

    let keys: Vec<u8> = [0, 2, 0, 128].into_iter().chain((0..256).map(|i| i as u8)).collect();
    mac.send(&keys).await;
    assert_eq!(phone.take(260).await, keys);
    let secret: Vec<u8> = (0..256).map(|i| (i * 7) as u8).collect();
    phone.send(&secret).await;
    assert_eq!(mac.take(256).await, secret);
    mac.send(&[0; 4]).await;
    assert_eq!(phone.take(4).await, [0; 4]);
    phone.send(&[1]).await;
    assert_eq!(mac.take(1).await, [1]);

    let mut welcome = vec![];
    welcome.extend((WIDTH as u16).to_be_bytes());
    welcome.extend((HEIGHT as u16).to_be_bytes());
    welcome.extend([32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0, 0, 0, 0, 3]);
    welcome.extend(b"Mac");
    mac.send(&welcome).await;
    assert_eq!(phone.take(welcome.len()).await, welcome);

    // noVNC's own choices: 32-bit color with red first, and every encoding it knows.
    phone.send(&[0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0]).await;
    let mut encodings = vec![2, 0, 0, 4];
    for encoding in [1i32, TIGHT, 16, CURSOR] {
        encodings.extend(encoding.to_be_bytes());
    }
    phone.send(&encodings).await;
    phone.ask_for(false).await;
}

async fn connected() -> (Mac, Phone) {
    let (helper, vnc) = start().await;
    let (mut mac, mut phone) = connect(helper, &vnc).await;
    sign_in(&mut mac, &mut phone).await;
    (mac, phone)
}

#[tokio::test]
async fn sends_compressed_pictures() {
    let (mut mac, mut phone) = connected().await;
    let photo = Picture::photo(WIDTH, HEIGHT);
    mac.asked().await;
    mac.show(0, 0, &photo).await;
    let bytes = phone.until_shows(&photo, FAST).await;
    assert!(bytes < photo.pixels.len() / 15, "sent {bytes} bytes");
}

#[tokio::test]
async fn sends_the_next_picture_while_the_last_one_is_on_its_way() {
    let (mut mac, mut phone) = connected().await;
    mac.asked().await;
    mac.show(0, 0, &Picture::photo(WIDTH, HEIGHT)).await;
    phone.update().await;
    phone.update().await;
}

#[tokio::test]
async fn a_typed_letter_does_not_wait_for_a_large_change() {
    let (mut mac, mut phone) = connected().await;
    let photo = Picture::photo(WIDTH, HEIGHT);
    mac.asked().await;
    mac.show(0, 0, &photo).await;
    let mut sent = phone.update().await.bytes;
    phone.ask().await;
    mac.asked().await;
    mac.show(640, 700, &Picture::plain(10, 14, [255, 255, 255])).await;
    let mut updates = 0;
    loop {
        let update = phone.update().await;
        phone.ask().await;
        (updates, sent) = (updates + 1, sent + update.bytes);
        if update.parts.iter().any(|&(left, top, width, height, _)| {
            (left..left + width).contains(&640) && (top..top + height).contains(&700)
        }) {
            break;
        }
    }
    assert!(updates <= 3 && phone.screen.difference(&photo) > 8.0, "after {updates}, {sent} bytes");
}

#[tokio::test]
async fn sends_only_what_changed() {
    let (mut mac, mut phone) = connected().await;
    let mut photo = Picture::photo(WIDTH, HEIGHT);
    mac.asked().await;
    mac.show(0, 0, &photo).await;
    phone.update().await;
    phone.until_quiet().await;

    // The Mac sends everything again, but only a letter is new.
    photo.put(200, 100, &Picture::plain(10, 14, [255, 255, 255]));
    mac.asked().await;
    mac.show(0, 0, &photo).await;
    let update = phone.update().await;
    let sent: usize = update.parts.iter().map(|(_, _, width, height, _)| width * height).sum();
    assert!(sent <= 2 * 64 * 128, "sent {:?}", update.parts);
    let difference = phone.screen.difference(&photo);
    assert!(difference < 8.0, "the colors are off by {difference}");
}

#[tokio::test]
async fn nothing_is_sent_when_nothing_changed() {
    let (mut mac, mut phone) = connected().await;
    let photo = Picture::photo(WIDTH, HEIGHT);
    mac.asked().await;
    mac.show(0, 0, &photo).await;
    phone.update().await;
    phone.until_quiet().await;
    mac.asked().await;
    mac.show(0, 0, &photo).await;
    let more = timeout(Duration::from_millis(300), phone.socket.next()).await;
    assert!(more.is_err(), "the same picture was sent again");
    mac.asked().await; // The phone still waits for a picture, so the Mac must be asked again.
}

#[tokio::test]
async fn sharpens_the_picture_once_it_stops_moving() {
    let (mut mac, mut phone) = connected().await;
    // Thin colored strokes, like small text, all over the screen.
    let mut text = Picture::plain(WIDTH, HEIGHT, [250, 250, 250]);
    for left in (0..WIDTH).step_by(5) {
        text.put(left, 0, &Picture::plain(1, HEIGHT, [220, 30, 30]));
    }
    mac.asked().await;
    mac.show(0, 0, &text).await;
    phone.update().await;
    let at_first = phone.screen.difference(&text);
    phone.until_quiet().await;
    let later = phone.screen.difference(&text);
    assert!(later < at_first / 3.0, "off by {at_first} at first, and {later} later");
}

#[tokio::test]
async fn stops_when_the_phone_stops_answering() {
    let (mut mac, mut phone) = connected().await;
    let receiving = async {
        let mut bytes = 0;
        while let Ok(update) = timeout(Duration::from_millis(700), phone.update()).await {
            bytes += update.bytes;
        }
        // More would keep the connection busy for long, once it works again.
        assert!(bytes < 100_000, "{bytes} bytes were sent without an answer");
        phone.ask().await;
        phone.update().await;
    };
    tokio::select! {
        () = mac.keep_moving() => {}
        () = receiving => {}
    }
}

#[tokio::test]
async fn keys_clicks_and_copied_text_reach_the_mac_unchanged() {
    let (mut mac, mut phone) = connected().await;
    mac.asked().await;
    let key = [4, 1, 0, 0, 0, 0, 0xff, 0x0d];
    let click = [5, 1, 1, 2, 0, 200];
    let text = [6, 0, 0, 0, 0, 0, 0, 2, b'h', b'i'];
    // Messages may be split or joined on the way.
    let all = [&key[..], &click, &text].concat();
    phone.send(&all[..3]).await;
    phone.send(&all[3..]).await;
    assert_eq!(mac.message().await, key);
    assert_eq!(mac.message().await, click);
    assert_eq!(mac.message().await, text);
}

#[tokio::test]
async fn passes_on_the_pointer_and_a_new_screen_size() {
    let (mut mac, mut phone) = connected().await;
    mac.asked().await;
    let mut message = vec![0, 0, 0, 2];
    message.extend(area(1, 1, 9, 2, CURSOR));
    message.extend(vec![9; 9 * 2 * 4 + 2 * 2]);
    message.extend(area(0, 0, 320, 200, NEW_SIZE));
    mac.send(&message).await;
    let update = phone.update().await;
    assert_eq!(update.parts[0], (1, 1, 9, 2, CURSOR));
    assert_eq!(update.parts[1], (0, 0, 320, 200, NEW_SIZE));

    phone.ask().await;
    let photo = Picture::photo(320, 200);
    mac.asked().await;
    mac.show(0, 0, &photo).await;
    while phone.screen.difference(&photo) > 8.0 {
        phone.update().await;
        phone.ask().await;
    }
}

#[tokio::test]
async fn passes_on_a_refused_sign_in() {
    let (helper, vnc) = start().await;
    let (mut mac, mut phone) = connect(helper, &vnc).await;
    mac.send(b"RFB 003.889\n").await;
    phone.take(12).await;
    phone.send(b"RFB 003.008\n").await;
    mac.take(12).await;
    mac.send(&[1, 30]).await;
    phone.take(2).await;
    phone.send(&[30]).await;
    mac.take(1).await;
    mac.send(&[&[0, 2, 0, 16][..], &[5; 32]].concat()).await;
    phone.take(36).await;
    phone.send(&[6; 144]).await;
    mac.take(144).await;
    let refusal = [&[0, 0, 0, 1, 0, 0, 0, 2][..], b"No"].concat();
    mac.send(&refusal).await;
    assert_eq!(phone.take(10).await, refusal);
    drop(mac);
    assert!(phone.try_take(1).await.is_none(), "the phone was left waiting");
}

/// Starts to sign in with the VNC password, and checks that the Mac never hears of it.
async fn refuses_the_vnc_password(helper: SocketAddr, vnc: &TcpListener) {
    let (mut mac, mut phone) = connect(helper, vnc).await;
    mac.send(b"RFB 003.889\n").await;
    phone.take(12).await;
    phone.send(b"RFB 003.008\n").await;
    mac.take(12).await;
    mac.send(&[2, 30, 2]).await;
    phone.take(3).await;
    phone.send(&[2]).await;
    let mut rest = Vec::new();
    timeout(SOON, mac.stream.read_to_end(&mut rest)).await.unwrap().unwrap();
    assert!(rest.is_empty(), "the choice reached the Mac");
}

#[tokio::test]
async fn only_signs_in_with_the_mac_username() {
    let (helper, vnc) = start().await;
    refuses_the_vnc_password(helper, &vnc).await;
}

/// In older versions of the protocol the Mac picks the way to sign in, not the page.
#[tokio::test]
async fn refuses_older_versions_of_the_protocol() {
    let (helper, vnc) = start().await;
    for version in [b"RFB 003.003\n", b"RFB 003.007\n"] {
        let (mut mac, mut phone) = connect(helper, &vnc).await;
        mac.send(b"RFB 003.889\n").await;
        phone.take(12).await;
        phone.send(version).await;
        let mut rest = Vec::new();
        timeout(SOON, mac.stream.read_to_end(&mut rest)).await.unwrap().unwrap();
        assert!(rest.is_empty(), "the version reached the Mac");
    }
}

/// A future macOS may do something the helper doesn't know. Then a slow desktop beats none.
#[tokio::test]
async fn passes_everything_through_after_something_unknown() {
    let (helper, vnc) = start().await;
    let (mut mac, mut phone) = connect(helper, &vnc).await;
    sign_in(&mut mac, &mut phone).await;
    mac.asked().await;
    mac.send(&[&[0, 0, 0, 1][..], &area(0, 0, 8, 8, 1234)].concat()).await;
    assert!(phone.try_take(1).await.is_none(), "the connection should end");

    refuses_the_vnc_password(helper, &vnc).await;

    let (mut mac, mut phone) = connect(helper, &vnc).await;
    sign_in(&mut mac, &mut phone).await;
    // What the page asks for now reaches the Mac unchanged too.
    assert_eq!(mac.message().await[..8], [0, 0, 0, 0, 32, 24, 0, 1]);
    assert_eq!(mac.message().await.len(), 4 + 4 * 4);
    mac.asked().await;
    let sent: Vec<u8> = (0..3 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let (_, received) = tokio::join!(mac.send(&sent), phone.take(sent.len()));
    assert!(received == sent, "the bytes changed on the way to the phone");
    let (_, received) = tokio::join!(phone.send(&sent), mac.take(sent.len()));
    assert!(received == sent, "the bytes changed on the way to the Mac");
}

#[tokio::test]
async fn checks_the_route_to_the_phone_that_is_connected() {
    let folder = std::env::temp_dir().join(format!("mac-viewer-route-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let (program, asked) = (folder.join("tailscale"), folder.join("asked"));
    let script = format!(
        "#!/bin/sh\necho \"$TAILSCALE_BE_CLI $@\" >> '{}'\necho 'pong from poco (100.64.0.7) via DERP(sin) in 56ms'\n",
        asked.display()
    );
    std::fs::write(&program, script).unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let (helper, vnc) = start_with(program.to_str().unwrap()).await;

    // Only an address is ever handed to the program.
    for address in ["--help", "100.64.0.7; ls", "example.com"] {
        let mut phone = Phone::open_from(helper, Some(address)).await;
        let mut mac = Mac { stream: vnc.accept().await.unwrap().0 };
        sign_in(&mut mac, &mut phone).await;
        mac.asked().await;
        mac.show(0, 0, &Picture::plain(64, 64, [9; 3])).await;
        phone.update().await;
        sleep(Duration::from_millis(400)).await;
    }
    assert!(!asked.exists(), "{:?}", std::fs::read_to_string(&asked));

    let mut phone = Phone::open_from(helper, Some("100.64.0.7")).await;
    let mut mac = Mac { stream: vnc.accept().await.unwrap().0 };
    sign_in(&mut mac, &mut phone).await;
    mac.asked().await;
    for _ in 0..50 {
        if asked.exists() {
            break;
        }
        sleep(Duration::from_millis(50)).await;
    }
    // Keys still reach the Mac while a check is running.
    phone.send(&[4, 1, 0, 0, 0, 0, 0, 97]).await;
    assert_eq!(mac.message().await, [4, 1, 0, 0, 0, 0, 0, 97]);
    let arguments = std::fs::read_to_string(&asked).expect("the route was never checked");
    assert!(arguments.trim_end().ends_with(" 100.64.0.7"), "{arguments}");
    // Without this, Tailscale's program opens its window when a login item runs it.
    assert!(arguments.starts_with("true ping "), "{arguments}");
    std::fs::remove_dir_all(&folder).unwrap();
}
