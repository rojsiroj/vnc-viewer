//! Stands between the page and Screen Sharing.
//!
//! Screen Sharing sends browsers only lossless pictures: megabytes for one screen, which takes
//! seconds on a phone's connection. So once the page has signed in, the helper asks the Mac for
//! uncompressed pictures, which cost nothing inside one computer. It sends the page JPEGs of what
//! changed, in portions and at a quality that fit the connection, and sharpens what stands still.
//!
//! The sign-in passes through unread. The password in it is encrypted for the Mac.

use std::io::{self, ErrorKind};
use std::net::IpAddr;
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use axum::body::Bytes;
use axum::extract::ws::{CloseFrame, Message, WebSocket};
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use tokio::io::{AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::sync::{Mutex as AsyncMutex, Notify};
use tokio::task::spawn_blocking;
use tokio::time::{
    Instant, MissedTickBehavior, interval, interval_at, sleep, sleep_until, timeout, timeout_at,
};

use crate::pace::{Pace, SHARP};
use crate::report::{Report, read_ping};
use crate::screen::{Area, PIXEL, Screen, compress};
use crate::server::Config;

/// Tells the page that Screen Sharing is off, rather than the Mac being unreachable.
const SCREEN_SHARING_OFF: u16 = 4001;
const CONNECT_LIMIT: Duration = Duration::from_secs(5);

const MAC_SIGN_IN: u8 = 30;
const VERSION: &[u8] = b"RFB 003.008\n";

// Kinds of picture parts.
const RAW: i32 = 0;
const TIGHT: i32 = 7;
const NEW_SIZE: i32 = -223;
const LAST_PART: i32 = -224;
const POINTER: i32 = -239;

/// 32 bits per pixel: red, green, blue, unused. This is what the page asks for too.
const PIXEL_FORMAT: [u8; 20] =
    [0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 0, 8, 16, 0, 0, 0];

/// Rough parts are sent again sharply once they haven't changed for this long.
const STILL: Duration = Duration::from_millis(300);
/// Large areas are compressed in parts of this many rows, at the same time.
const STRIP: usize = 256;
/// Don't ask the Mac for pictures faster than a screen can show them.
const FASTEST: Duration = Duration::from_millis(15);
/// How often to write to the log how the connection is doing.
const REPORT_EVERY: Duration = Duration::from_secs(60);
/// How often to check the way to the phone.
const CHECK_EVERY: Duration = Duration::from_secs(5);

type ToPage = AsyncMutex<SplitSink<WebSocket, Message>>;
type ToMac = AsyncMutex<OwnedWriteHalf>;

/// Runs one connection. When Screen Sharing sends something unknown, `pass_through` is set, and
/// later connections are passed on as they are: slow, but working.
/// `viewer` is the phone's or MacBook's address on the Tailscale network, if known.
pub async fn relay(
    mut socket: WebSocket,
    config: Config,
    viewer: Option<IpAddr>,
    pass_through: &AtomicBool,
) {
    let Ok(Ok(mac)) = timeout(CONNECT_LIMIT, TcpStream::connect(config.vnc)).await else {
        let frame = CloseFrame { code: SCREEN_SHARING_OFF, reason: "Screen Sharing is off".into() };
        let _ = socket.send(Message::Close(Some(frame))).await;
        return;
    };
    let _ = mac.set_nodelay(true);
    let (from_mac, to_mac) = mac.into_split();
    let (to_page, from_page) = socket.split();
    let from_mac = BufReader::with_capacity(256 * 1024, from_mac);
    let to_page = AsyncMutex::new(to_page);
    let to_mac = AsyncMutex::new(to_mac);
    // A page that loses signal can't say goodbye, but it also stops answering pings. Closing the
    // connection then ends the session on the Mac. Be patient, because on a slow connection the
    // answers wait until a large picture has arrived.
    let silence_limit = config.ping_every * 8;
    let from_page = FromPage { stream: from_page, unread: Vec::new(), silence_limit };

    let pings = async {
        let mut ping = interval(config.ping_every);
        loop {
            ping.tick().await;
            if to_page.lock().await.send(Message::Ping(Bytes::new())).await.is_err() {
                break;
            }
        }
    };
    let session = Session { unchanged: pass_through.load(Ordering::Relaxed), ..Session::default() };
    let started = Instant::now();
    let talk = async {
        tokio::select! {
            result = session.listen_to_mac(from_mac, &to_page) => {
                let Err(error) = result else { return };
                let hung_up = error.kind() == ErrorKind::UnexpectedEof;
                if error.kind() == ErrorKind::InvalidData || hung_up && session.has_no_picture() {
                    println!("Pictures will be passed on uncompressed from now on: {error}");
                    pass_through.store(true, Ordering::Relaxed);
                }
            }
            _ = session.listen_to_page(from_page, &to_mac) => {}
            _ = session.send_pictures(&to_page) => {}
            _ = session.ask_for_pictures(&to_mac) => {}
            () = session.keep_reporting(started) => {}
            () = session.watch_route(started, config.tailscale, viewer) => {}
        }
    };
    tokio::select! {
        () = talk => {}
        () = pings => {}
    }
    session.report("Disconnected", started.elapsed());
    let _ = to_page.lock().await.close().await;
}

async fn copy_to_page(mut from_mac: BufReader<OwnedReadHalf>, to_page: &ToPage) -> io::Result<()> {
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let count = from_mac.read(&mut buffer).await?;
        if count == 0 {
            return Ok(());
        }
        send(to_page, buffer[..count].to_vec()).await?;
    }
}

async fn copy_to_mac(mut from_page: FromPage, to_mac: &ToMac) -> io::Result<()> {
    to_mac.lock().await.write_all(&from_page.unread).await?;
    loop {
        let bytes = from_page.next().await?;
        to_mac.lock().await.write_all(&bytes).await?;
    }
}

async fn send(to_page: &ToPage, bytes: Vec<u8>) -> io::Result<()> {
    to_page.lock().await.send(Message::Binary(bytes.into())).await.map_err(io::Error::other)
}

struct FromPage {
    stream: SplitStream<WebSocket>,
    unread: Vec<u8>,
    silence_limit: Duration,
}

impl FromPage {
    async fn next(&mut self) -> io::Result<Bytes> {
        loop {
            match timeout(self.silence_limit, self.stream.next()).await {
                Ok(Some(Ok(Message::Binary(bytes)))) => return Ok(bytes),
                Ok(Some(Ok(Message::Close(_)) | Err(_)) | None) | Err(_) => {
                    return Err(ErrorKind::UnexpectedEof.into());
                }
                Ok(Some(Ok(_))) => {}
            }
        }
    }

    /// The next `count` bytes. Messages may be split or joined on the way.
    async fn take(&mut self, count: usize) -> io::Result<Vec<u8>> {
        while self.unread.len() < count {
            let bytes = self.next().await?;
            self.unread.extend_from_slice(&bytes);
        }
        Ok(self.unread.drain(..count).collect())
    }

    /// Adds the next `count` bytes to `message`.
    async fn extend(&mut self, message: &mut Vec<u8>, count: usize) -> io::Result<()> {
        message.extend(self.take(count).await?);
        Ok(())
    }
}

async fn take(from_mac: &mut BufReader<OwnedReadHalf>, count: usize) -> io::Result<Vec<u8>> {
    let mut bytes = vec![0; count];
    from_mac.read_exact(&mut bytes).await?;
    Ok(bytes)
}

fn unknown(what: impl std::fmt::Display) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, format!("Screen Sharing sent {what}"))
}

fn number16(bytes: &[u8], at: usize) -> usize {
    u16::from_be_bytes([bytes[at], bytes[at + 1]]).into()
}

fn number32(bytes: &[u8], at: usize) -> u32 {
    u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]])
}

/// What both sides of a connection share.
#[derive(Default)]
struct Session {
    /// Pass on everything after the sign-in as it is.
    unchanged: bool,
    state: Mutex<State>,
    /// Something happened that may let `send_pictures` go on.
    news: Notify,
    /// Something happened that may let `ask_for_pictures` go on.
    room: Notify,
}

struct State {
    /// The size of the Mac's key in the sign-in, known before the page needs it.
    key_length: usize,
    signed_in: bool,
    screen: Screen,
    /// Parts to pass on as they are, such as the pointer's shape.
    extras: Vec<Vec<u8>>,
    /// The page has asked for its first picture.
    page_is_ready: bool,
    /// The page wants the whole screen, not only changes.
    page_wants_all: bool,
    /// The Mac was asked for changes and hasn't answered yet.
    mac_asked: bool,
    last_asked: Instant,
    /// When the page last sent a key or a tap.
    last_input: Instant,
    /// An answer from the Mac is only partly here.
    is_receiving: bool,
    pace: Pace,
    report: Report,
    pictures: usize,
    sent: usize,
}

impl Default for State {
    fn default() -> Self {
        Self {
            key_length: 0,
            signed_in: false,
            screen: Screen::new(0, 0),
            extras: Vec::new(),
            page_is_ready: false,
            page_wants_all: false,
            mac_asked: false,
            last_asked: Instant::now(),
            last_input: Instant::now(),
            is_receiving: false,
            pace: Pace::default(),
            report: Report::default(),
            pictures: 0,
            sent: 0,
        }
    }
}

/// What to do next about the page's picture.
enum Next {
    Send { extras: Vec<Vec<u8>>, areas: Vec<(Area, Vec<u8>)>, quality: u8 },
    WaitUntil(Instant),
    Wait,
}

impl State {
    fn next(&mut self, now: Instant) -> Next {
        if !self.page_is_ready || self.is_receiving || !self.pace.has_room(now) {
            return Next::Wait;
        }
        let quality = self.pace.quality(self.screen.changed());
        let mut parts: Vec<_> = self.screen.take_changes(self.pace.pixels(quality));
        self.screen.mark_rough(&parts);
        let mut quality = quality;
        // Sharpen only when nothing else is under way, so that a typed key never waits for it.
        if parts.is_empty() && self.pace.is_quiet() && now >= self.last_input + STILL {
            let still_since = now.checked_sub(STILL).unwrap_or(now);
            quality = SHARP;
            parts = self.screen.take_rough(self.pace.pixels(SHARP), still_since);
        }
        if parts.is_empty() && self.extras.is_empty() {
            return match self.screen.rough_since() {
                Some(since) if self.pace.is_quiet() => {
                    Next::WaitUntil(since.max(self.last_input) + STILL)
                }
                _ => Next::Wait,
            };
        }
        let areas = parts.iter().flat_map(|area| {
            let bottom = area.top + area.height;
            (area.top..bottom).step_by(STRIP).map(move |top| Area {
                top,
                height: STRIP.min(bottom - top),
                ..*area
            })
        });
        let areas = areas.map(|area| (area, self.screen.copy(area))).collect();
        Next::Send { extras: std::mem::take(&mut self.extras), areas, quality }
    }

    fn key_pressed(&mut self, now: Instant, is_down: bool) {
        self.last_input = now;
        // Otherwise the Mac couldn't answer at once, which says nothing about how fast it is.
        if is_down && self.mac_asked && !self.is_receiving {
            self.report.key_sent(now);
        }
    }

    fn should_ask(&self) -> bool {
        self.page_is_ready
            && (self.page_wants_all || !self.mac_asked && self.pace.has_room(Instant::now()))
    }
}

impl Session {
    /// For short looks only. Never held while waiting for something else.
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("no other part of this session has crashed")
    }

    /// The sign-in worked, but the Mac never answered with a picture.
    fn has_no_picture(&self) -> bool {
        let state = self.state();
        state.signed_in && state.pictures == 0
    }

    fn report(&self, what: &str, lasted: Duration) {
        let mut state = self.state();
        if state.signed_in {
            let (speed, delay, slowest) = state.pace.report();
            let (pictures, megabytes) = (state.pictures, state.sent as f64 / 1e6);
            println!(
                "{what} after {} s: {pictures} pictures, {megabytes:.1} MB, at {speed:.1} Mbit/s. \
                 Page: answers after {delay} ms, at worst {slowest} ms. {}",
                lasted.as_secs(),
                state.report.take()
            );
        }
    }

    /// Checks the way to the phone again and again, and logs every change at once.
    async fn watch_route(&self, started: Instant, tailscale: String, viewer: Option<IpAddr>) {
        let Some(viewer) = viewer else { return std::future::pending().await };
        while !self.state().signed_in {
            sleep(Duration::from_millis(250)).await;
        }
        let mut checks = interval(CHECK_EVERY);
        checks.set_missed_tick_behavior(MissedTickBehavior::Delay);
        loop {
            checks.tick().await;
            let mut ping = Command::new(&tailscale);
            ping.args(["ping", "--c", "1", "--until-direct=false", "--timeout", "3s"]);
            ping.arg(viewer.to_string());
            ping.env("TAILSCALE_BE_CLI", "true"); // Without a terminal, it would open its window.
            let Ok(Ok(output)) = spawn_blocking(move || ping.output()).await else { continue };
            let answer = read_ping(&String::from_utf8_lossy(&output.stdout));
            if let Some(route) = self.state().report.pinged(answer) {
                println!("Route after {} s: {route}", started.elapsed().as_secs());
            }
        }
    }

    async fn keep_reporting(&self, started: Instant) {
        let mut minutes = interval_at(started + REPORT_EVERY, REPORT_EVERY);
        loop {
            minutes.tick().await;
            self.report("Connected", started.elapsed());
        }
    }

    async fn listen_to_mac(
        &self,
        mut from_mac: BufReader<OwnedReadHalf>,
        to_page: &ToPage,
    ) -> io::Result<()> {
        // The greeting, and the ways to sign in.
        send(to_page, take(&mut from_mac, 12).await?).await?;
        let mut types = take(&mut from_mac, 1).await?;
        if types[0] == 0 {
            send(to_page, types).await?;
            return copy_to_page(from_mac, to_page).await;
        }
        types.extend(take(&mut from_mac, types[0].into()).await?);
        send(to_page, types).await?;

        // The Mac's half of the key exchange, and its verdict.
        let mut keys = take(&mut from_mac, 4).await?;
        let key_length = number16(&keys, 2);
        keys.extend(take(&mut from_mac, 2 * key_length).await?);
        self.state().key_length = key_length;
        send(to_page, keys).await?;
        let verdict = take(&mut from_mac, 4).await?;
        let is_refused = number32(&verdict, 0) != 0;
        send(to_page, verdict).await?;
        if is_refused || self.unchanged {
            return copy_to_page(from_mac, to_page).await;
        }

        // The desktop's size, pixel format and name.
        let mut welcome = take(&mut from_mac, 24).await?;
        let name_length = number32(&welcome, 20) as usize;
        welcome.extend(take(&mut from_mac, name_length.min(1 << 16)).await?);
        {
            let mut state = self.state();
            state.screen = Screen::new(number16(&welcome, 0), number16(&welcome, 2));
            state.signed_in = true;
        }
        send(to_page, welcome).await?;

        loop {
            match from_mac.read_u8().await? {
                0 => {
                    self.receive_picture(&mut from_mac).await?;
                    self.news.notify_one();
                    self.room.notify_one();
                }
                1 => {
                    let header = take(&mut from_mac, 5).await?;
                    take(&mut from_mac, number16(&header, 3) * 6).await?;
                }
                2 => send(to_page, vec![2]).await?,
                3 => {
                    let mut message = vec![3];
                    message.extend(take(&mut from_mac, 7).await?);
                    let length = number32(&message, 4) as usize;
                    if length > 1 << 26 {
                        return Err(unknown(format!("{length} bytes of copied text")));
                    }
                    message.extend(take(&mut from_mac, length).await?);
                    send(to_page, message).await?;
                }
                kind => return Err(unknown(format!("a message of kind {kind}"))),
            }
        }
    }

    async fn receive_picture(&self, from_mac: &mut BufReader<OwnedReadHalf>) -> io::Result<()> {
        self.state().is_receiving = true;
        let started = Instant::now();
        let header = take(from_mac, 3).await?;
        for _ in 0..number16(&header, 1) {
            let header = take(from_mac, 12).await?;
            let (left, top) = (number16(&header, 0), number16(&header, 2));
            let (width, height) = (number16(&header, 4), number16(&header, 6));
            match number32(&header, 8) as i32 {
                RAW => {
                    let (screen_width, screen_height) = self.state().screen.size();
                    if left + width > screen_width || top + height > screen_height {
                        return Err(unknown("a picture that is larger than the screen"));
                    }
                    let mut row = vec![0; width * PIXEL];
                    for at in top..top + height {
                        from_mac.read_exact(&mut row).await?;
                        self.state().screen.write(left, at, &row);
                    }
                }
                NEW_SIZE => {
                    if width * height > 1 << 26 {
                        return Err(unknown(format!("a screen of {width} by {height}")));
                    }
                    let mut state = self.state();
                    state.screen.resize(width, height);
                    state.extras.push(header);
                }
                POINTER => {
                    let mut part = header;
                    let length = width * height * PIXEL + width.div_ceil(8) * height;
                    part.extend(take(from_mac, length).await?);
                    self.state().extras.push(part);
                }
                LAST_PART => break,
                encoding => return Err(unknown(format!("a picture of kind {encoding}"))),
            }
        }
        let mut state = self.state();
        let now = Instant::now();
        state.screen.finish_update(now);
        state.report.mac_changed(now);
        state.report.prepared(now - started);
        state.is_receiving = false;
        state.mac_asked = false;
        Ok(())
    }

    /// Fetches changes from the Mac for as long as the page can take them.
    async fn ask_for_pictures(&self, to_mac: &ToMac) -> io::Result<()> {
        loop {
            if !self.state().should_ask() {
                self.room.notified().await;
                continue;
            }
            let next = self.state().last_asked + FASTEST;
            sleep_until(next).await;
            let (all, (width, height)) = {
                let mut state = self.state();
                (state.mac_asked, state.last_asked) = (true, Instant::now());
                (std::mem::take(&mut state.page_wants_all), state.screen.size())
            };
            let mut message = vec![3, (!all).into(), 0, 0, 0, 0];
            message.extend((width as u16).to_be_bytes());
            message.extend((height as u16).to_be_bytes());
            to_mac.lock().await.write_all(&message).await?;
        }
    }

    async fn listen_to_page(&self, mut from_page: FromPage, to_mac: &ToMac) -> io::Result<()> {
        let pass = async |message: Vec<u8>| to_mac.lock().await.write_all(&message).await;
        // In older versions the Mac picks the way to sign in, so the check below would miss it.
        let version = from_page.take(12).await?;
        if version != VERSION {
            return Err(ErrorKind::PermissionDenied.into());
        }
        pass(version).await?;
        let choice = from_page.take(1).await?;
        if choice[0] != MAC_SIGN_IN {
            return Err(ErrorKind::PermissionDenied.into());
        }
        pass(choice).await?;
        // The encrypted username and password, and the page's half of the key exchange.
        let mut secret = from_page.take(128).await?;
        let key_length = self.state().key_length;
        from_page.extend(&mut secret, key_length).await?;
        pass(secret).await?;
        pass(from_page.take(1).await?).await?;
        if self.unchanged {
            return copy_to_mac(from_page, to_mac).await;
        }

        loop {
            let mut message = from_page.take(1).await?;
            match message[0] {
                0 => {
                    from_page.take(19).await?;
                    pass(PIXEL_FORMAT.to_vec()).await?;
                }
                2 => {
                    let header = from_page.take(3).await?;
                    from_page.take(number16(&header, 1) * 4).await?;
                    let mut encodings = vec![2, 0, 0, 4];
                    for encoding in [RAW, POINTER, NEW_SIZE, LAST_PART] {
                        encodings.extend(encoding.to_be_bytes());
                    }
                    pass(encodings).await?;
                }
                3 => {
                    let request = from_page.take(9).await?;
                    {
                        let mut state = self.state();
                        state.page_is_ready = true;
                        state.page_wants_all |= request[0] == 0;
                        // The page asks for the next picture as soon as it has the last one.
                        state.pace.answered(Instant::now());
                    }
                    self.news.notify_one();
                    self.room.notify_one();
                }
                4 => {
                    from_page.extend(&mut message, 7).await?;
                    self.state().key_pressed(Instant::now(), message[1] != 0);
                    pass(message).await?;
                }
                5 => {
                    from_page.extend(&mut message, 5).await?;
                    self.state().last_input = Instant::now();
                    pass(message).await?;
                }
                6 => {
                    from_page.extend(&mut message, 7).await?;
                    let length = number32(&message, 4) as usize;
                    from_page.extend(&mut message, length).await?;
                    pass(message).await?;
                }
                _ => return Err(ErrorKind::InvalidInput.into()),
            }
        }
    }

    async fn send_pictures(&self, to_page: &ToPage) -> io::Result<()> {
        loop {
            let next = self.state().next(Instant::now());
            let (extras, areas, quality) = match next {
                Next::Send { extras, areas, quality } => (extras, areas, quality),
                Next::WaitUntil(time) => {
                    let _ = timeout_at(time, self.news.notified()).await;
                    continue;
                }
                Next::Wait => {
                    self.news.notified().await;
                    continue;
                }
            };
            let started = Instant::now();
            let mut message = vec![0, 0];
            message.extend(((extras.len() + areas.len()) as u16).to_be_bytes());
            extras.iter().for_each(|part| message.extend(part));
            // Compress on other threads, so keys and taps go on to the Mac meanwhile.
            let parts: Vec<_> = areas
                .into_iter()
                .map(|(area, pixels)| {
                    let (width, height) = (area.width, area.height);
                    (area, spawn_blocking(move || compress(&pixels, width, height, quality)))
                })
                .collect();
            let (mut pixels, mut bytes) = (0, 0);
            for (area, file) in parts {
                let file = file.await?;
                pixels += area.width * area.height;
                bytes += file.len();
                for value in [area.left, area.top, area.width, area.height] {
                    message.extend((value as u16).to_be_bytes());
                }
                message.extend(TIGHT.to_be_bytes());
                message.push(0x90); // A JPEG follows.
                let length = file.len();
                // Seven bits at a time, with the highest bit set when more follow.
                match length {
                    0..0x80 => message.push(length as u8),
                    0x80..0x4000 => message.extend([length as u8 | 0x80, (length >> 7) as u8]),
                    _ => message.extend([
                        length as u8 | 0x80,
                        (length >> 7) as u8 | 0x80,
                        (length >> 14) as u8,
                    ]),
                }
                message.extend(file);
            }
            {
                let mut state = self.state();
                state.pictures += 1;
                state.sent += message.len();
                state.report.prepared(started.elapsed());
                state.pace.compressed(pixels, quality, bytes);
                state.pace.sent(Instant::now(), message.len());
            }
            send(to_page, message).await?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pace::GOOD;

    const WIDTH: usize = 1920;
    const HEIGHT: usize = 1080;

    /// The quality and the number of pixels of the first picture after the whole screen changed.
    fn first_picture(speed: f64) -> (u8, usize) {
        let mut state = State {
            page_is_ready: true,
            screen: Screen::new(WIDTH, HEIGHT),
            pace: Pace::with_speed(speed),
            ..State::default()
        };
        for row in 0..HEIGHT {
            state.screen.write(0, row, &[9; WIDTH * PIXEL]);
        }
        state.screen.finish_update(Instant::now());
        match state.next(Instant::now()) {
            Next::Send { areas, quality, .. } => {
                (quality, areas.iter().map(|(area, _)| area.width * area.height).sum())
            }
            _ => panic!("nothing is sent"),
        }
    }

    #[test]
    fn quality_and_size_follow_the_speed_of_the_connection() {
        let (quality, pixels) = first_picture(1.2e5); // 1 Mbit/s
        assert!(quality <= 20 && pixels < WIDTH * HEIGHT / 10, "{quality}, {pixels}");
        let (quality, pixels) = first_picture(1.2e7); // 100 Mbit/s
        assert!(quality == GOOD && pixels == WIDTH * HEIGHT, "{quality}, {pixels}");
    }

    #[test]
    fn typing_goes_before_sharpening() {
        let start = Instant::now();
        let later = start + Duration::from_secs(5);
        let mut state =
            State { page_is_ready: true, screen: Screen::new(WIDTH, HEIGHT), ..State::default() };
        state.screen.mark_rough(&[Area { left: 0, top: 0, width: WIDTH, height: HEIGHT }]);
        state.last_input = later - STILL + Duration::from_millis(200);
        let until = later + Duration::from_millis(200);
        assert!(matches!(state.next(later), Next::WaitUntil(time) if time == until));
        state.last_input = start;
        assert!(matches!(state.next(later), Next::Send { quality: SHARP, .. }));
    }
}
