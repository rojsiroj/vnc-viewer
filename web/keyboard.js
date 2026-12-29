// Typing on a phone, and the Cmd and Ctrl buttons that stay on for one key.
import keysyms from "./vendor/novnc/core/input/keysymdef.js";

const BACKSPACE = 0xff08;
const RETURN = 0xff0d;
const SHIFT = 0xffe1;
// macOS treats the VNC "Super" key as Command and "Meta" as Option.
const COMMAND = 0xffeb;
const COMMAND_ON_MACBOOK = 0xffe9; // How noVNC sends a MacBook's own Command key.
const CONTROL = 0xffe3;
const STICKY = { cmd: COMMAND, ctrl: CONTROL };
const OPTION_LEFT = 0xffe7;
const OPTION_RIGHT = 0xffe8;
// What needs Shift on a US keyboard, which is the Mac's layout.
const NEEDS_SHIFT = /^[A-Z~!@#$%^&*()_+{}|:"<>?]$/;

/** noVNC sends a MacBook's Option keys as AltGr, which is meant for other systems. */
export function toMacKeysym(keysym) {
  if (keysym === 0xff7e) return OPTION_LEFT;
  if (keysym === 0xfe03) return OPTION_RIGHT;
  return keysym;
}

/** How to turn `prev` into `next` by deleting from the end and typing. */
export function diffInput(prev, next) {
  const [from, to] = [[...prev], [...next]];
  let same = 0;
  while (same < from.length && from[same] === to[same]) same += 1;
  return { backspaces: from.length - same, text: to.slice(same).join("") };
}

/** Presses keys on the Mac. "cmd" and "ctrl" can be turned on, and stay on for one key. */
export class StickyKeys {
  #on = new Set();
  #send;

  /** `send(keysym, down)` presses or releases a key on the Mac. */
  constructor(send) {
    this.#send = send;
  }

  isOn(name) {
    return this.#on.has(name);
  }

  get anyOn() {
    return this.#on.size > 0;
  }

  // The key is held on the Mac while it's on, so it also works with a click.
  toggle(name) {
    const isOn = !this.#on.delete(name);
    if (isOn) this.#on.add(name);
    this.#send(STICKY[name], isOn);
  }

  release() {
    for (const name of [...this.#on]) this.toggle(name);
  }

  /** Releases these keys however they were pressed, even by an earlier connection. */
  clear() {
    this.#on.clear();
    for (const keysym of [COMMAND, CONTROL, COMMAND_ON_MACBOOK]) this.#send(keysym, false);
  }

  press(keysym) {
    // Sent as a real keyboard would, because some systems ignore the character's own case.
    const shift = keysym < 0x7f && NEEDS_SHIFT.test(String.fromCharCode(keysym));
    if (shift) this.#send(SHIFT, true);
    this.#send(keysym, true);
    this.#send(keysym, false);
    if (shift) this.#send(SHIFT, false);
    this.release();
  }
}

// Phones report changed text rather than keys, and an empty box doesn't report Backspace at all.
// So the box always starts with some empty lines that can be deleted.
const PADDING = "\n".repeat(16);

/** Sends what's typed in the text area `input` to the Mac. `onPress` runs after every key. */
export function attachKeyboard({ input, sticky, onPress }) {
  let before;

  /** Forgets earlier text, so autocorrect can't change it after the user moves elsewhere. */
  function reset() {
    before = PADDING;
    input.value = PADDING;
    input.setSelectionRange(PADDING.length, PADDING.length);
  }

  function press(keysym) {
    const isShortcut = sticky.anyOn;
    sticky.press(keysym);
    // A shortcut may change the Mac's text, and its letter isn't part of a word.
    if (isShortcut) reset();
    onPress();
  }

  /** For the page's own buttons. Arrows and Tab move the Mac's cursor, so a new word starts. */
  function pressButton(keysym) {
    press(keysym);
    reset();
  }

  function toggle(name) {
    sticky.toggle(name);
    // Otherwise the phone could still correct the last word, with the key held.
    reset();
    onPress();
  }

  input.addEventListener("input", ({ isComposing }) => {
    let { backspaces, text } = diffInput(before, input.value);
    const kept = [...before].length - backspaces;
    const reachedPadding = kept < PADDING.length;
    // A phone may delete all the empty lines at once. On the Mac that's one Backspace.
    if (reachedPadding) backspaces -= PADDING.length - kept - 1;
    before = input.value;

    for (let i = 0; i < backspaces; i += 1) press(BACKSPACE);
    for (const character of text) {
      press(character === "\n" ? RETURN : keysyms.lookup(character.codePointAt(0)));
    }
    if (reachedPadding || (text.endsWith("\n") && !isComposing)) reset();
  });

  reset();
  return { press: pressButton, toggle, reset };
}
