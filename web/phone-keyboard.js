// Opens and closes the phone's own keyboard from a button.

const TIME_TO_OPEN_MS = 1000;
const LOWEST_KEYBOARD = 100; // In pixels.

export class PhoneKeyboard {
  #box;
  #isFocused;
  #size;
  #onStuck;
  #later;
  #closed = { width: 0, height: 0 }; // The page's size without the keyboard.
  #floats = false; // A floating keyboard leaves the page's size alone.

  /**
   * `box` is what the keyboard types into, and `size()` is the page's size.
   * `onStuck(isStuck)` runs with true when the keyboard doesn't open, to offer another way.
   */
  constructor({ box, isFocused, size, onStuck, later = run => setTimeout(run, TIME_TO_OPEN_MS) }) {
    this.#box = box;
    this.#isFocused = isFocused;
    this.#size = size;
    this.#onStuck = onStuck;
    this.#later = later;
  }

  /** Opens or closes the keyboard, and says whether it's opening. */
  toggle() {
    const wasOpen = this.#isOpen;
    this.close();
    if (wasOpen) return false;
    this.#closed = this.#size();
    this.#box.focus();
    this.#later(() => { if (this.#isFocused() && !this.#isOpen) this.#onStuck(true); });
    return true;
  }

  close() {
    this.#box.blur();
    this.#floats = false;
    this.#onStuck(false);
  }

  /** Call this when something was typed. Nothing else shows that a floating keyboard is open. */
  typed() {
    this.#floats = !this.#isShorter;
    this.#onStuck(false);
  }

  /** Call this when the page changed size. */
  resized() {
    if (this.#isOpen) this.#onStuck(false);
  }

  // A page can't ask whether the keyboard is open, but the page is shorter when it is.
  get #isShorter() {
    const { width, height } = this.#size();
    return width === this.#closed.width && height < this.#closed.height - LOWEST_KEYBOARD;
  }

  get #isOpen() {
    return this.#isFocused() && (this.#isShorter || this.#floats);
  }
}
