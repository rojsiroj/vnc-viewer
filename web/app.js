// Connects the page's parts: sign-in form, desktop, toolbar and messages.
import { Connection } from "./connection.js";
import { attachGestures } from "./gestures.js";
import { StickyKeys, attachKeyboard } from "./keyboard.js";
import { describeEnd } from "./messages.js";
import { attachMouse } from "./mouse.js";
import { PhoneKeyboard } from "./phone-keyboard.js";
import { openSession } from "./session.js";
import { SignalWatch } from "./signal.js";
import { Stage } from "./stage.js";
import { keepInView } from "./visible-area.js";

const $ = id => document.getElementById(id);
const RELAY = `${location.protocol === "https:" ? "wss:" : "ws:"}//${location.host}/websockify`;

const connection = new Connection(
  options => openSession({ target: $("screen"), url: RELAY, ...options }),
  { connecting: showConnecting, connected: showDesktop, ended: leaveDesktop },
);
const stage = new Stage($("stage"), $("screen"), isZoomed => {
  $("zoom").textContent = isZoomed ? "Fit" : "Zoom";
  mouse.place();
});
const sticky = new StickyKeys((keysym, down) => connection.rfb?.sendKey(keysym, null, down));
const keyboard = attachKeyboard({ input: $("typing"), sticky, onPress: showPressed });
const phoneKeyboard = new PhoneKeyboard({
  box: $("typing"),
  isFocused: () => document.activeElement === $("typing"),
  size: () => ({ width: innerWidth, height: innerHeight }),
  onStuck: isStuck => $("typing-bar").classList.toggle("stuck", isStuck),
});
document.body.classList.toggle("touch", navigator.maxTouchPoints > 0);

const placeDesktop = window.visualViewport
  ? keepInView($("desktop"), window.visualViewport)
  : () => {};
const signalWatch = new SignalWatch({ ask: askMac, show: showSignal });

let rightClickNext = false;
let tryAgain = null; // What the message's main button does.

/** Keeps something for the next visit. Never use this for the password. */
function remember(name, value) {
  try {
    localStorage.setItem(name, value);
  } catch {
    // The browser may not allow it. Then every visit starts anew.
  }
}
function remembered(name) {
  try {
    return localStorage.getItem(name);
  } catch {
    return null;
  }
}

// Connecting

$("username").value = remembered("username") ?? "";
$("form").addEventListener("submit", event => {
  event.preventDefault();
  $("signin-error").hidden = true;
  connection.signIn($("username").value.trim(), $("password").value);
  $("password").value = "";
  showPassword(false);
});

function showPassword(isShown) {
  $("password").type = isShown ? "text" : "password";
  $("show").textContent = isShown ? "Hide" : "Show";
  $("show").setAttribute("aria-pressed", isShown);
}
$("show").addEventListener("click", () => showPassword($("password").type === "password"));

function showConnecting(isConnecting) {
  if (isConnecting) $("notice").close();
  $("connect").disabled = isConnecting;
  $("connect").textContent = isConnecting ? "Connecting…" : "Connect";
  $("reconnecting").hidden = !isConnecting;
}

function showDesktop(rfb) {
  document.body.dataset.view = "desktop";
  remember("username", $("username").value.trim()); // Only now it's sure to be right.
  placeDesktop(); // It couldn't be measured while the sign-in page was shown.
  stage.show(rfb);
  signalWatch.start();
  sticky.clear(); // An earlier connection may have dropped while Command was held.
  rfb.focus();
  if (!history.state) history.pushState("desktop", "");
}

function leaveDesktop(message) {
  signalWatch.stop();
  mouse.stop();
  stage.clear();
  mouse.place(); // Hides the pointer.
  sticky.release();
  rightClickNext = false;
  showPressed();
  phoneKeyboard.close();
  keyboard.reset(); // It may still hold a password typed on the Mac's lock screen.
  showMessage(message, () => connection.connect());
}

function quit() {
  mouse.stop();
  sticky.release();
  connection.quit();
}

/** Returns how many milliseconds the Mac took to answer. */
async function askMac(limit = 3000) {
  const start = performance.now();
  const signal = AbortSignal.timeout(limit);
  const reply = await fetch("alive.txt", { cache: "no-store", signal });
  if (!reply.ok) throw new Error(`Status ${reply.status}`);
  await reply.text();
  return performance.now() - start;
}

/** The phone can open its own copy of the page, so check that the Mac is there too. */
async function checkMac() {
  $("notice").close();
  try {
    await askMac(5000);
  } catch {
    if (!connection.rfb) showMessage(describeEnd({ everConnected: false }), checkMac);
  }
}

// Messages

function showMessage(message, again) {
  if (!message) {
    showSignIn();
  } else if (message.action === "signin") {
    showSignIn();
    const [title, body] = $("signin-error").children;
    title.textContent = message.title;
    body.textContent = message.body;
    $("signin-error").hidden = false;
    $("password").focus();
  } else {
    $("notice-title").textContent = message.title;
    $("notice-body").textContent = message.body;
    $("notice-again").textContent = message.action === "retry" ? "Try again" : "Reconnect";
    tryAgain = again;
    $("notice").showModal();
  }
}

function showSignIn() {
  connection.forget();
  $("password").value = "";
  showPassword(false);
  $("notice").close();
  document.body.dataset.view = "signin";
}

$("notice-again").addEventListener("click", () => tryAgain());
$("notice-back").addEventListener("click", showSignIn);
$("notice").addEventListener("cancel", showSignIn);

// Toolbar, touch and typing

function showPressed() {
  for (const name of ["cmd", "ctrl"]) $(name).setAttribute("aria-pressed", sticky.isOn(name));
  $("right").setAttribute("aria-pressed", rightClickNext);
}

function takeRightClick() {
  const wanted = rightClickNext;
  rightClickNext = false;
  showPressed();
  return wanted;
}
const mouse = attachMouse($("stage"), stage, $("arrow"), takeRightClick);
attachGestures($("stage"), stage, takeRightClick);

function useMouse(isOn) {
  $("mouse").setAttribute("aria-pressed", isOn);
  mouse.turn(isOn);
}
let hintTimer;
$("mouse").addEventListener("click", () => {
  const isOn = $("mouse").getAttribute("aria-pressed") !== "true";
  useMouse(isOn);
  remember("mode", isOn ? "mouse" : "touch");
  $("hint").textContent = isOn
    ? "Mouse: slide to move the pointer, tap to click, hold and slide to drag."
    : "Touch: tap where you want to click.";
  clearTimeout(hintTimer);
  hintTimer = setTimeout(() => ($("hint").textContent = ""), 4000);
});
useMouse(remembered("mode") === "mouse");

$("stage").addEventListener("pointerdown", () => {
  // Touching the desktop may move the Mac's cursor, so what was typed before no longer applies.
  keyboard.reset();
  // Keep the phone's keyboard open. Without it, the desktop takes the focus for a real keyboard.
  if (connection.rfb) connection.rfb.focusOnClick = document.activeElement !== $("typing");
}, { capture: true });
// These buttons never take the focus, for the same reason.
for (const buttons of [$("toolbar"), $("show")]) {
  buttons.addEventListener("pointerdown", event => event.preventDefault());
  buttons.addEventListener("mousedown", event => event.preventDefault());
}

$("keys").addEventListener("click", () => {
  keyboard.reset();
  if (phoneKeyboard.toggle()) stage.followTap();
});
$("typing").addEventListener("input", () => phoneKeyboard.typed());
// A tap on the bar moves the text cursor, but typing must always continue at the end.
$("typing").addEventListener("click", () => keyboard.reset());
addEventListener("resize", () => phoneKeyboard.resized());
$("right").addEventListener("click", () => {
  rightClickNext = !rightClickNext;
  showPressed();
});
for (const button of document.querySelectorAll("[data-key]")) {
  button.addEventListener("click", () => keyboard.press(parseInt(button.dataset.key, 16)));
}
for (const name of ["cmd", "ctrl"]) $(name).addEventListener("click", () => keyboard.toggle(name));
$("zoom").addEventListener("click", () => stage.toggleZoom());
$("quit").addEventListener("click", quit);

// Signal

const LEVELS = { good: "Good", slow: "Slow", lost: "Lost" };
function showSignal({ level, ms }) {
  $("signal").dataset.level = level;
  if ($("signal-level").textContent !== LEVELS[level]) $("signal-level").textContent = LEVELS[level];
  $("signal-time").textContent = ms === null ? "" : `${ms} ms`;
  placeDesktop(); // Phones don't always report that the visible area changed.
}
for (const type of ["online", "offline"]) addEventListener(type, () => signalWatch.check());

// Don't leave a key held on the Mac when the phone is locked or the page is closed.
function releaseWhenAway() {
  mouse.stop();
  sticky.clear();
  showPressed();
}
addEventListener("pagehide", releaseWhenAway);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) {
    releaseWhenAway();
  } else {
    placeDesktop();
    signalWatch.check();
  }
});

// Android's Back gesture starts at the screen's edge, where dragging the desktop can trigger it.
// Don't let it end the session. Quit does that.
addEventListener("popstate", () => { if (connection.rfb) history.pushState("desktop", ""); });

// Opening the page

showConnecting(false); // The button waits for this script, so the browser can't send the form itself.
// Only needed for opening the page without a connection, so a failure here does no harm.
navigator.serviceWorker?.register("sw.js").catch(() => {});
checkMac();
