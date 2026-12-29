import { StickyKeys, attachKeyboard, diffInput, toMacKeysym } from "../../web/keyboard.js";
import { done, equal, test } from "./assert.js";

const COMMAND = 0xffeb;
const CONTROL = 0xffe3;
const SHIFT = 0xffe1;
const BACKSPACE = 0xff08;
const RETURN = 0xff0d;

function recorder() {
  const sent = [];
  return { sent, sticky: new StickyKeys((keysym, down) => sent.push([keysym, down])) };
}

/** A text area that behaves like the phone's: `becomes` sets what the typed part now says. */
function typing() {
  const listeners = {};
  const input = {
    value: "",
    addEventListener: (type, listener) => (listeners[type] = listener),
    setSelectionRange() {},
  };
  const { sent, sticky } = recorder();
  const keyboard = attachKeyboard({ input, sticky, onPress() {} });
  const empty = input.value;
  return {
    sent,
    keyboard,
    /** The keys pressed so far, without modifiers. */
    get pressed() {
      return sent.filter(([keysym, down]) => down && keysym !== SHIFT && keysym !== COMMAND)
        .map(([keysym]) => keysym);
    },
    becomes(text, isComposing = false) {
      input.value = empty + text;
      listeners.input({ isComposing });
    },
    losesPadding(count) {
      input.value = empty.slice(0, -count);
      listeners.input({ isComposing: false });
    },
    isEmpty: () => input.value === empty,
  };
}

const codes = text => [...text].map(character => character.codePointAt(0));

test("finds what changed in the text", () => {
  equal(diffInput("", "a"), { backspaces: 0, text: "a" });
  equal(diffInput("teh", "the "), { backspaces: 2, text: "he " });
  equal(diffInput("abc", "ab"), { backspaces: 1, text: "" });
  equal(diffInput("abc", "abc"), { backspaces: 0, text: "" });
});

test("counts an accent or emoji as one character", () => {
  equal([...diffInput("", "é👍").text].length, 2);
  equal(diffInput("a👍", "a"), { backspaces: 1, text: "" });
  equal(diffInput("👍", "👎"), { backspaces: 1, text: "👎" });
});

test("Cmd stays on for one key", () => {
  const { sent, sticky } = recorder();
  sticky.toggle("cmd");
  equal(sticky.isOn("cmd"), true);
  sticky.press(0x63);
  equal(sent, [[COMMAND, true], [0x63, true], [0x63, false], [COMMAND, false]]);
  equal(sticky.isOn("cmd"), false);
  sticky.press(0x64);
  equal(sent.slice(4), [[0x64, true], [0x64, false]]);
});

test("tapping Cmd twice leaves nothing held", () => {
  const { sent, sticky } = recorder();
  sticky.toggle("cmd");
  sticky.toggle("cmd");
  equal(sent, [[COMMAND, true], [COMMAND, false]]);
  equal(sticky.isOn("cmd"), false);
});

test("releasing Cmd happens once", () => {
  const { sent, sticky } = recorder();
  sticky.release();
  equal(sent, []);
  sticky.toggle("cmd");
  sticky.release();
  sticky.release();
  equal(sent, [[COMMAND, true], [COMMAND, false]]);
});

test("capital letters are typed with Shift, as on a real keyboard", () => {
  const { sent, sticky } = recorder();
  sticky.press(0x41);
  equal(sent, [[SHIFT, true], [0x41, true], [0x41, false], [SHIFT, false]]);
});

test("symbols above the numbers get Shift too, but plain ones don't", () => {
  const { sent, sticky } = recorder();
  sticky.press(codes("!")[0]);
  sticky.press(codes("1")[0]);
  sticky.press(codes("/")[0]);
  equal(sent.filter(([keysym]) => keysym === SHIFT).length, 2);
  equal(sent[0], [SHIFT, true]);
});

test("Ctrl works like Cmd, and both can be on together", () => {
  const { sent, sticky } = recorder();
  sticky.toggle("ctrl");
  equal([sticky.isOn("ctrl"), sticky.isOn("cmd")], [true, false]);
  sticky.press(0x63);
  equal(sent, [[CONTROL, true], [0x63, true], [0x63, false], [CONTROL, false]]);
  sent.length = 0;
  sticky.toggle("ctrl");
  sticky.toggle("cmd");
  sticky.press(0x66);
  equal(sent.slice(0, 2), [[CONTROL, true], [COMMAND, true]]);
  equal(sent.slice(-2), [[CONTROL, false], [COMMAND, false]]);
  equal([sticky.isOn("ctrl"), sticky.isOn("cmd")], [false, false]);
});

test("moving the Mac's cursor with an arrow starts a new word", () => {
  const phone = typing();
  phone.becomes("teh", true);
  phone.keyboard.press(0xff51);
  equal(phone.isEmpty(), true);
});

test("deleting an emoji and more at once doesn't lose the next Backspace", () => {
  const phone = typing();
  phone.becomes("👍");
  phone.losesPadding(1);
  equal(phone.isEmpty(), true);
  phone.losesPadding(1);
  equal(phone.pressed.slice(1), [BACKSPACE, BACKSPACE, BACKSPACE]);
});

test("Command and Control are released however they were pressed", () => {
  const { sent, sticky } = recorder();
  sticky.clear();
  // A MacBook's own Command key arrives as Alt.
  equal(sent, [[COMMAND, false], [CONTROL, false], [0xffe9, false]]);
  sticky.toggle("cmd");
  sticky.clear();
  equal(sticky.isOn("cmd"), false);
});

test("Cmd then Space opens Spotlight, even if the phone corrects the last word", () => {
  const phone = typing();
  phone.becomes("teh", true);
  phone.sent.length = 0;
  phone.keyboard.toggle("cmd");
  equal(phone.isEmpty(), true);
  phone.becomes(" ");
  equal(phone.sent, [[COMMAND, true], [0x20, true], [0x20, false], [COMMAND, false]]);
});

test("the letter of a shortcut isn't part of the next word", () => {
  const phone = typing();
  phone.keyboard.toggle("cmd");
  phone.becomes("v");
  equal(phone.isEmpty(), true);
  phone.becomes("and");
  equal(phone.pressed, codes("vand"));
});

test("types letters, Return and Backspace", () => {
  const phone = typing();
  phone.becomes("h");
  phone.becomes("hi");
  phone.becomes("h");
  phone.becomes("h\n");
  equal(phone.pressed, [...codes("hi"), BACKSPACE, RETURN]);
  equal(phone.isEmpty(), true);
});

test("autocorrect replaces the word on the Mac too", () => {
  const phone = typing();
  phone.becomes("teh", true);
  phone.becomes("the ");
  equal(phone.pressed, [...codes("teh"), BACKSPACE, BACKSPACE, ...codes("he ")]);
});

test("Backspace works before anything was typed", () => {
  const phone = typing();
  phone.losesPadding(1);
  phone.losesPadding(1);
  equal(phone.pressed, [BACKSPACE, BACKSPACE]);
});

test("deleting a whole word at the start doesn't send a burst of Backspaces", () => {
  const phone = typing();
  phone.losesPadding(8);
  equal(phone.pressed, [BACKSPACE]);
});

test("after moving elsewhere on the Mac, earlier text is left alone", () => {
  const phone = typing();
  phone.becomes("teh", true);
  phone.keyboard.reset();
  phone.becomes("x");
  equal(phone.pressed, [...codes("teh"), ...codes("x")]);
});

test("Option on a MacBook is sent as the key macOS treats as Option", () => {
  equal(toMacKeysym(0xff7e), 0xffe7);
  equal(toMacKeysym(0xfe03), 0xffe8);
  equal(toMacKeysym(0x61), 0x61);
});

done();
