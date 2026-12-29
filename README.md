# Mac Viewer

See and control your Mac from your phone's browser, privately over [Tailscale](https://tailscale.com).

![The Mac's desktop on a phone held sideways, with a row of buttons below it](docs/images/desktop.png)

- **Made for phones:** large buttons for the keyboard, Cmd, Ctrl, Esc and arrows, pinch to zoom, and a mouse mode that turns the screen into a trackpad.
- **Quick on mobile data:** macOS sends browsers about 3.5 MB for one full screen. Mac Viewer sends 0.1 to 0.2 MB, and adapts to your connection.
- **Private:** only devices on your own Tailscale network can open it. You sign in with your Mac's username and password, and the password is never saved.
- **Small:** one 1.6 MB program on the Mac, and nothing to install on the phone.

## What you need

- A Mac with **Screen Sharing** on: **System Settings > General > Sharing > Screen Sharing**.
- **Tailscale** on the Mac and on the phone, signed in to the same account. The free plan is enough. Get it at [tailscale.com/download](https://tailscale.com/download).
- **Rust** on the Mac, to build the program. Get it at [rustup.rs](https://rustup.rs). If macOS offers to install the command line developer tools, accept that too.

It was built and tested on an Apple silicon Mac with macOS 27, and an Android phone with Chrome. Other Macs and phones may work, but nobody has checked.

## Install

On the Mac, in Terminal:

```bash
git clone https://github.com/rojsiroj/vnc-viewer.git
cd vnc-viewer
cargo build --release
target/release/mac-viewer install
```

The last command prints the address to open, such as `https://my-mac.tail1234.ts.net`. It uses your Mac's name in Tailscale.

The first time, Tailscale may show a link to turn on HTTPS for your network. Open it and accept, and the installation continues by itself. HTTPS puts your Mac's Tailscale name in a public list of certificates. That doesn't let anyone connect.

Then, on the phone:

1. Turn on Tailscale and open the address.
2. Sign in with the username and password of your Mac account.
3. For an icon on the home screen, choose **Add to Home screen** in Chrome's menu.

Mac Viewer starts by itself when you log in to the Mac.

## Settings

It works without changing anything. To change something, edit `~/.config/mac-viewer/settings.conf`, which the installation creates:

```bash
open -e ~/.config/mac-viewer/settings.conf
```

| Setting | Usual value | What it's for |
|---|---|---|
| `name` | `Mac Viewer` | What the page and the icon on your phone are called |
| `https_port` | `443` | The port in the address you open. Change it, for example to `8443`, if the Mac already shares something else with Tailscale Serve |
| `port` | `6080` | The port used inside the Mac. Change it if another program needs it |
| `vnc` | `127.0.0.1:5900` | Where Screen Sharing listens |
| `tailscale` | found by itself | Where Tailscale's program is |

For example:

```
name = Studio Mac
https_port = 8443
```

Then use the new settings:

```bash
~/.local/bin/mac-viewer install
```

If something in the file is wrong, this says which line, and nothing changes.

## Use

<p align="center"><img src="docs/images/phone.png" width="260" alt="Zoomed in on an upright phone, with three rows of buttons"></p>

In **touch mode**, you tap what you see:

| On the phone | What it does |
|---|---|
| Tap | Click |
| Two-finger tap or long press | Right-click |
| Two-finger drag | Scroll |
| Pinch | Zoom the picture |
| Drag | Drag on the Mac, or move the picture when zoomed in |

In **mouse mode**, the screen works like a trackpad:

| On the phone | What it does |
|---|---|
| Slide one finger | Move the pointer: slowly to aim, quickly to go far |
| Tap | Click at the pointer |
| Hold for half a second, then slide | Drag |
| Two-finger tap | Right-click |
| Slide two fingers | Scroll |
| Pinch | Zoom around the pointer |

The buttons:

| Button | What it does |
|---|---|
| **Keyboard** | Open or close the phone's keyboard, and zoom in to where you last tapped. If the keyboard doesn't open, tap the bar that appears |
| **Mouse** | Switch between touch and mouse mode |
| **Zoom** / **Fit** | Zoom in to where you last tapped, or show the whole desktop |
| **Quit** | Disconnect and forget the password |
| **Right** | Make the next tap a right-click |
| **Cmd**, **Ctrl** | Hold that key until you type the next one or tap the button again. Taps count too, as in Command-click |
| **Esc**, **Tab**, **Enter**, arrows | Press that key on the Mac |

The light shows the connection: green (**Good**), orange (**Slow**: answers take more than 250 ms) or red (**Lost**: no answer).

The picture looks rough while a lot moves, and sharpens when it stops.

It also works in a browser on another computer. That computer keeps some shortcuts for itself: on a Mac, **Command-W closes the viewer**, not a window on the other Mac. Between two Macs, Apple's own Screen Sharing app is the better choice.

**What it can't do:** sound, file transfer, and copy and paste between the devices. Typing expects a U.S. keyboard layout on the Mac.

## If something doesn't work

| Problem | What helps |
|---|---|
| "Can't reach the Mac" | Check that Tailscale is on, on the phone and on the Mac, and that the Mac is awake. To keep it awake, look for the sleep settings in **System Settings > Energy** or **Battery** |
| It doesn't work after the Mac restarts | Log in at the Mac once. Mac Viewer starts at login |
| "Screen Sharing is off" | Turn it on in **System Settings > General > Sharing** |
| "Sign-in failed" | Use the short username, as in the name of your home folder. In the Screen Sharing settings, check that your account may connect |
| The phone has no internet while Tailscale is on | On Android, a **Private DNS** setting can cause this. Try turning it off |
| It's slow | Look in the log, as described below |

The log is `~/Library/Logs/mac-viewer.log`. Every minute of a connection, it says where the time goes:

- **Page:** how long the page takes to answer after a picture. If this is much longer than the network's time, the phone is slow to draw.
- **Network:** how long the phone takes to answer Tailscale, and how often it was connected directly. When there's no direct way, Tailscale uses its shared relays, which may be slow. Every change of the route has its own line.
- **Mac:** how long a typed key takes to change the screen, and how long it takes to prepare a picture.

The log never contains what you type or see, or the phone's address.

## Update or remove

To update, run this in the `vnc-viewer` folder. Your settings stay.

```bash
git pull
cargo build --release
target/release/mac-viewer install
```

To remove it, along with its address in Tailscale:

```bash
~/.local/bin/mac-viewer uninstall
```

## Security

- The program accepts connections only from the Mac itself. Tailscale Serve is the only way in from other devices, and only for your Tailscale network. **Don't use Tailscale Funnel for it**, because that would open it to the whole internet.
- Everyone on your Tailscale network can open the sign-in page. Without the username and password of a Mac account, they get no further.
- The password is encrypted for macOS, and the program passes it on unread. It's kept in memory while the page is open, and never saved, logged or put in an address. The browser remembers only the username and the mode.
- Only the page's own address may open a connection, so other websites can't.
- Turning on Screen Sharing also makes it reachable from your local network, without Mac Viewer. That's how macOS works. If "Anyone may request permission" or a VNC password is on in its settings and you don't need it, turn it off.

## How it works

```
Phone's browser  --Tailscale, HTTPS-->  mac-viewer on the Mac  -->  Screen Sharing
```

- **The page** (`web/`) is plain JavaScript. [noVNC](https://github.com/novnc/noVNC) draws the screen and does the sign-in. Touch, the trackpad, zoom, typing and the messages are Mac Viewer's own.
- **The program** (`src/`) is written in Rust and contains the page. Screen Sharing sends browsers only lossless pictures, so the program asks for uncompressed ones, which cost nothing inside one computer. It sends the page JPEGs of what changed.
- **To stay quick,** it measures the connection from how fast the page answers, and keeps little under way at a time. Small changes such as typed letters go first. Rough parts are sent again sharply once they stand still.

| File | What it does |
|---|---|
| `src/server.rs` | Serves the page, and lets only that page connect |
| `src/relay.rs` | One connection between the page and Screen Sharing |
| `src/screen.rs` | Knows which parts of the screen the page still needs |
| `src/pace.rs` | Decides how much to send, and at which quality |
| `src/report.rs` | What the log says about a connection |
| `src/settings.rs` | The settings file |
| `src/install.rs` | Installs and removes it |

## Develop

```bash
cargo test
```

This runs the Rust tests, and the JavaScript tests with the engine that comes with macOS. You don't need Node.

To try the page without a real desktop or password, start a stand-in for Screen Sharing:

```bash
cargo run --example fake_vnc -- --port 5999
```

In a second Terminal window, start Mac Viewer with it. Then open http://localhost:6090 and sign in with anything.

```bash
cargo run -- serve --origin http://localhost:6090 --port 6090 --vnc 127.0.0.1:5999
```

Add `--wallpaper FILE.bmp` to the stand-in for a desktop that keeps moving, which is the hardest case for a slow connection.

noVNC's files in `web/vendor/novnc` are unmodified. `web/session.js` replaces one of its private methods, so check that one when updating noVNC.

## License

[MIT](LICENSE). It includes [noVNC](https://github.com/novnc/noVNC) 1.7.0, which has its own licenses, mainly the [MPL 2.0](web/vendor/novnc/LICENSE.txt).
