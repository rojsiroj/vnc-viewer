import { done, equal, test } from "./assert.js";
import { PhoneKeyboard } from "../../web/phone-keyboard.js";

/** A phone whose page gets shorter while the keyboard is open. */
function phone({ opens = true } = {}) {
  const it = { width: 400, height: 800, focused: false, helps: false, timers: [] };
  it.open = () => { it.height = 450; };
  it.close = () => { it.height = 800; };
  const box = {
    focus() { it.focused = true; if (opens) it.open(); },
    blur() { it.focused = false; it.close(); },
  };
  it.keyboard = new PhoneKeyboard({
    box,
    isFocused: () => it.focused,
    size: () => ({ width: it.width, height: it.height }),
    onStuck: isStuck => { it.helps = isStuck; },
    later: run => it.timers.push(run),
  });
  it.wait = () => it.timers.splice(0).forEach(run => run());
  return it;
}

test("the button opens the keyboard, and closes it again", () => {
  const it = phone();
  equal(it.keyboard.toggle(), true);
  equal([it.focused, it.height], [true, 450]);
  equal(it.keyboard.toggle(), false);
  equal([it.focused, it.height], [false, 800]);
});

test("the button opens the keyboard again after Android's own Back closed it", () => {
  const it = phone();
  it.keyboard.toggle();
  it.keyboard.typed();
  it.close();
  equal(it.keyboard.toggle(), true);
  equal(it.height, 450);
});

test("offers another way when the keyboard doesn't open", () => {
  const it = phone({ opens: false });
  it.keyboard.toggle();
  equal(it.helps, false);
  it.wait();
  equal(it.helps, true);
});

test("offers nothing when the keyboard opened, or was closed since", () => {
  const opened = phone();
  opened.keyboard.toggle();
  opened.wait();
  equal(opened.helps, false);
  const closed = phone({ opens: false });
  closed.keyboard.toggle();
  closed.focused = false;
  closed.wait();
  equal(closed.helps, false);
});

test("the offer goes away once the keyboard opens or something is typed", () => {
  const it = phone({ opens: false });
  it.keyboard.toggle();
  it.wait();
  it.keyboard.resized();
  equal(it.helps, true); // Nothing changed yet.
  it.open();
  it.keyboard.resized();
  equal(it.helps, false);

  // A floating keyboard doesn't make the page shorter, but typing shows that it's there.
  const floating = phone({ opens: false });
  floating.keyboard.toggle();
  floating.wait();
  floating.keyboard.typed();
  equal(floating.helps, false);
});

test("the button closes a floating keyboard too, once something was typed", () => {
  const it = phone({ opens: false });
  it.keyboard.toggle();
  it.keyboard.typed();
  equal(it.keyboard.toggle(), false);
  equal(it.focused, false);
});

test("nothing stays behind when the connection ends", () => {
  const it = phone({ opens: false });
  it.keyboard.toggle();
  it.wait();
  it.keyboard.close();
  equal([it.focused, it.helps], [false, false]);
});

done();
