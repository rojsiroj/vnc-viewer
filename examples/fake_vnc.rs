//! Stand-in for Screen Sharing, to check the page without anyone's Mac password.
//!
//! cargo run --example fake_vnc -- [--port 5999] [--mode MODE] [--size 1920x1080] [--log FILE]
//!     [--wallpaper FILE.bmp]
//!
//! A wallpaper keeps moving, like the one on the Mac's lock screen. Make one with
//! `sips -s format bmp -z 1080 1920 PICTURE --out FILE.bmp`.
//!
//! Modes: `ok` accepts any sign-in, `deny` refuses it, `deny-close` hangs up instead of refusing,
//! `vnc-only` offers only the VNC password, `drop` ends the first connection after 3 seconds.
//! Every key and pointer event is written to the log as one JSON line. Like the real Mac, it sends
//! lossless pictures: compressed with zlib when the viewer accepts that, and raw otherwise.

use std::fs::File;
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use flate2::{Compress, Compression, FlushCompress};

const RAW: u32 = 0;
const ZLIB: u32 = 6;
/// How often a moving wallpaper changes.
const FRAME: Duration = Duration::from_millis(33);

/// The order the real Mac offers its sign-in types in.
const MAC_TYPES: &[u8] = &[30, 33, 36, 2, 35];
const MAC_SIGN_IN: u8 = 30;
const MARK: usize = 24;
const KEY_COLOR: [u8; 3] = [20, 200, 60];

/// The 1024-bit prime from RFC 2409, section 6.2.
const PRIME: &str = "FFFFFFFFFFFFFFFFC90FDAA22168C234C4C6628B80DC1CD129024E088A67CC74\
    020BBEA63B139B22514A08798E3404DDEF9519B3CD3A431B302B0A6DF25F14374FE1356D6D51C245\
    E485B576625E7EC6F44C42E9A637ED6B0BFF5CB6F406B7EDEE386BFB5A899FA5AE9F24117C4B1FE6\
    49286651ECE65381FFFFFFFFFFFFFFFF";

type Log = Arc<Mutex<Box<dyn Write + Send>>>;

fn main() -> io::Result<()> {
    let (mut port, mut mode) = (5999, "ok".to_string());
    let mut size = (1920, 1080);
    let mut wallpaper = None;
    let mut log: Box<dyn Write + Send> = Box::new(io::stdout());
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    for option in arguments.chunks(2) {
        let [name, value] = option else { panic!("missing a value for {}", option[0]) };
        match name.as_str() {
            "--port" => port = value.parse().expect("a port number"),
            "--mode" => mode = value.clone(),
            "--log" => log = Box::new(File::create(value)?),
            "--size" => {
                let (width, height) = value.split_once('x').expect("WIDTHxHEIGHT");
                size = (width.parse().expect("a width"), height.parse().expect("a height"));
            }
            "--wallpaper" => {
                let (width, height, picture) = read_bmp(&std::fs::read(value)?);
                size = (width, height);
                wallpaper = Some(Arc::new(picture));
            }
            _ => panic!("unknown option {name}"),
        }
    }

    let log: Log = Arc::new(Mutex::new(log));
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    for (index, stream) in listener.incoming().enumerate() {
        let (stream, log, mode, wallpaper) =
            (stream?, log.clone(), mode.clone(), wallpaper.clone());
        thread::spawn(move || {
            note(&log, r#"{"event":"open"}"#);
            let _ = serve(stream, &mode, size, wallpaper.as_deref(), index == 0, &log);
            note(&log, r#"{"event":"close"}"#);
        });
    }
    Ok(())
}

fn note(log: &Log, line: &str) {
    let mut log = log.lock().unwrap();
    writeln!(log, "{line}").and_then(|()| log.flush()).expect("the log is writable");
}

fn read<const N: usize>(stream: &mut TcpStream) -> io::Result<[u8; N]> {
    let mut bytes = [0; N];
    stream.read_exact(&mut bytes)?;
    Ok(bytes)
}

fn serve(
    mut stream: TcpStream,
    mode: &str,
    size: (usize, usize),
    wallpaper: Option<&Vec<u8>>,
    first: bool,
    log: &Log,
) -> io::Result<()> {
    stream.write_all(b"RFB 003.889\n")?;
    read::<12>(&mut stream)?;

    let types = if mode == "vnc-only" { &[2] } else { MAC_TYPES };
    stream.write_all(&[types.len() as u8])?;
    stream.write_all(types)?;
    let [chosen] = read(&mut stream)?;
    note(log, &format!(r#"{{"event":"sign-in","type":{chosen}}}"#));
    if chosen != MAC_SIGN_IN {
        return Ok(());
    }

    let prime: Vec<u8> = (0..PRIME.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&PRIME[i..i + 2], 16).unwrap())
        .collect();
    let mut public_key = vec![0; prime.len()];
    *public_key.last_mut().unwrap() = 4;
    stream.write_all(&[0, 2, 0, prime.len() as u8])?;
    stream.write_all(&prime)?;
    stream.write_all(&public_key)?;
    read::<256>(&mut stream)?; // Encrypted username and password, never looked at.

    match mode {
        "deny" => {
            let reason = b"Authentication failed";
            stream.write_all(&1u32.to_be_bytes())?;
            stream.write_all(&(reason.len() as u32).to_be_bytes())?;
            return stream.write_all(reason);
        }
        "deny-close" => return Ok(()),
        _ => stream.write_all(&0u32.to_be_bytes())?,
    }

    read::<1>(&mut stream)?;
    let name = b"Stand-in Mac";
    stream.write_all(&(size.0 as u16).to_be_bytes())?;
    stream.write_all(&(size.1 as u16).to_be_bytes())?;
    stream.write_all(&[32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0])?;
    stream.write_all(&(name.len() as u32).to_be_bytes())?;
    stream.write_all(name)?;

    if mode == "drop" && first {
        let stream = stream.try_clone()?;
        thread::spawn(move || {
            thread::sleep(Duration::from_secs(3));
            let _ = stream.shutdown(Shutdown::Both);
        });
    }
    show_desktop(stream, size, wallpaper, log)
}

/// Draws a test pattern or the wallpaper, and marks every click and key so they can be checked by
/// eye.
fn show_desktop(
    stream: TcpStream,
    (width, height): (usize, usize),
    wallpaper: Option<&Vec<u8>>,
    log: &Log,
) -> io::Result<()> {
    let mut stream = stream;
    let mut picture = wallpaper.cloned().unwrap_or_else(|| test_pattern(width, height));
    let mut marks: Vec<((usize, usize), [u8; 3])> = Vec::new();
    let mut sender = Sender { encoding: RAW, zlib: Compress::new(Compression::fast(), true) };
    let mut waiting = false;
    let mut changed: Option<(usize, usize)> = None;
    let mut buttons_before = 0;
    let mut keys = 0;
    let (started, mut last_frame) = (Instant::now(), Instant::now());

    loop {
        let [kind] = read(&mut stream)?;
        match kind {
            0 => drop(read::<19>(&mut stream)?),
            2 => {
                let [_, high, low] = read(&mut stream)?;
                let mut accepted = Vec::new();
                for _ in 0..u16::from_be_bytes([high, low]) {
                    accepted.push(u32::from_be_bytes(read(&mut stream)?));
                }
                sender.encoding = if accepted.contains(&ZLIB) { ZLIB } else { RAW };
            }
            3 => {
                let [incremental, ..] = read::<9>(&mut stream)?;
                if incremental == 0 {
                    sender.send(&mut stream, &picture, width, (0, 0), (width, height))?;
                } else {
                    waiting = true;
                }
            }
            4 => {
                let [down, _, _, a, b, c, d] = read(&mut stream)?;
                let keysym = u32::from_be_bytes([a, b, c, d]);
                let down = down != 0;
                note(log, &format!(r#"{{"event":"key","keysym":{keysym},"down":{down}}}"#));
                if down {
                    let mark = (keys % 40 * MARK, height / 2);
                    fill(&mut picture, width, mark, (MARK, MARK), KEY_COLOR);
                    marks.push((mark, KEY_COLOR));
                    changed = Some(mark);
                    keys += 1;
                }
            }
            5 => {
                let [buttons, x1, x2, y1, y2] = read(&mut stream)?;
                let x = usize::from(u16::from_be_bytes([x1, x2]));
                let y = usize::from(u16::from_be_bytes([y1, y2]));
                note(log, &format!(r#"{{"event":"pointer","buttons":{buttons},"x":{x},"y":{y}}}"#));
                if buttons != 0 && buttons_before == 0 {
                    let corner =
                        |at: usize, limit: usize| at.saturating_sub(MARK / 2).min(limit - MARK);
                    let mark = (corner(x, width), corner(y, height));
                    let color = if buttons & 1 != 0 { [230, 40, 40] } else { [40, 90, 230] };
                    fill(&mut picture, width, mark, (MARK, MARK), color);
                    marks.push((mark, color));
                    changed = Some(mark);
                }
                buttons_before = buttons;
            }
            6 => {
                let [_, _, _, a, b, c, d] = read(&mut stream)?;
                // The extended clipboard uses a negative length.
                let length = i32::from_be_bytes([a, b, c, d]).unsigned_abs();
                io::copy(&mut (&mut stream).take(length.into()), &mut io::sink())?;
            }
            other => return Err(io::Error::other(format!("unknown message {other}"))),
        }
        if !waiting {
            continue;
        }
        if let Some(wallpaper) = wallpaper {
            thread::sleep(FRAME.saturating_sub(last_frame.elapsed()));
            last_frame = Instant::now();
            let shift = (started.elapsed().as_millis() / 20) as usize % width * 4;
            for (row, original) in
                picture.chunks_exact_mut(width * 4).zip(wallpaper.chunks_exact(width * 4))
            {
                row[..width * 4 - shift].copy_from_slice(&original[shift..]);
                row[width * 4 - shift..].copy_from_slice(&original[..shift]);
            }
            for (mark, color) in &marks {
                fill(&mut picture, width, *mark, (MARK, MARK), *color);
            }
            sender.send(&mut stream, &picture, width, (0, 0), (width, height))?;
            waiting = false;
        } else if let Some(mark) = changed.take() {
            sender.send(&mut stream, &picture, width, mark, (MARK, MARK))?;
            waiting = false;
        }
    }
}

struct Sender {
    encoding: u32,
    zlib: Compress,
}

impl Sender {
    fn send(
        &mut self,
        stream: &mut TcpStream,
        picture: &[u8],
        width: usize,
        (left, top): (usize, usize),
        (across, down): (usize, usize),
    ) -> io::Result<()> {
        let mut message = vec![0, 0, 0, 1];
        for value in [left, top, across, down] {
            message.extend((value as u16).to_be_bytes());
        }
        message.extend(self.encoding.to_be_bytes());
        let pixels: Vec<u8> = (top..top + down)
            .flat_map(|row| &picture[(row * width + left) * 4..][..across * 4])
            .copied()
            .collect();
        if self.encoding == ZLIB {
            let mut packed = Vec::with_capacity(pixels.len() + pixels.len() / 100 + 1000);
            self.zlib
                .compress_vec(&pixels, &mut packed, FlushCompress::Sync)
                .map_err(io::Error::other)?;
            message.extend((packed.len() as u32).to_be_bytes());
            message.extend(packed);
        } else {
            message.extend(pixels);
        }
        stream.write_all(&message)
    }
}

/// Reads a 24 or 32-bit BMP as `sips` writes it, into rows from the top of red, green, blue, 0.
fn read_bmp(file: &[u8]) -> (usize, usize, Vec<u8>) {
    let number = |at: usize| i32::from_le_bytes(file[at..at + 4].try_into().unwrap());
    let (start, width, height) = (number(10) as usize, number(18) as usize, number(22));
    let bytes = usize::from(file[28]) / 8;
    let stride = (width * bytes).next_multiple_of(4);
    let rows = height.unsigned_abs() as usize;
    let mut picture = Vec::with_capacity(width * rows * 4);
    for row in 0..rows {
        let row = if height > 0 { rows - 1 - row } else { row };
        for pixel in file[start + row * stride..][..width * bytes].chunks_exact(bytes) {
            picture.extend([pixel[2], pixel[1], pixel[0], 0]);
        }
    }
    (width, rows, picture)
}

fn fill(
    picture: &mut [u8],
    width: usize,
    (left, top): (usize, usize),
    (across, down): (usize, usize),
    [red, green, blue]: [u8; 3],
) {
    for row in top..top + down {
        for column in left..left + across {
            let at = (row * width + column) * 4;
            picture[at..at + 4].copy_from_slice(&[red, green, blue, 0]);
        }
    }
}

/// A simple desktop: menu bar, window, dock and a line every 100 pixels.
fn test_pattern(width: usize, height: usize) -> Vec<u8> {
    let mut picture = vec![0; width * height * 4];
    for y in 0..height {
        let shade = (y * 90 / height) as u8;
        fill(&mut picture, width, (0, y), (width, 1), [40, 70 + shade / 2, 110 + shade]);
    }
    for x in (0..width).step_by(100) {
        fill(&mut picture, width, (x, 0), (1, height), [120, 150, 180]);
    }
    for y in (0..height).step_by(100) {
        fill(&mut picture, width, (0, y), (width, 1), [120, 150, 180]);
    }
    let (w, h) = (width / 2, height / 2);
    fill(&mut picture, width, (width / 4, height / 5), (w, h), [245, 245, 245]);
    fill(&mut picture, width, (width / 4, height / 5), (w, 30.min(h)), [205, 208, 214]);
    fill(&mut picture, width, (0, 0), (width, 26), [235, 238, 242]);
    fill(&mut picture, width, (width / 3, height - 70), (width / 3, 60), [210, 215, 225]);
    picture
}
