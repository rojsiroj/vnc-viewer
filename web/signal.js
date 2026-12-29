// Tells how good the connection to the Mac is, from how long it takes to answer.

const SLOW_MS = 250; // From here on, typing feels slow.
const EVERY_MS = 2000;

export class Signal {
  #times = [];

  /** Takes how long the last answer took, or null when there was none. */
  add(ms) {
    if (ms === null) {
      this.#times = [];
      return { level: "lost", ms: null };
    }
    // The middle one of the last three, so a single late answer changes nothing.
    this.#times = [...this.#times, ms].slice(-3);
    const sorted = this.#times.toSorted((a, b) => a - b);
    const usual = sorted[Math.floor((sorted.length - 1) / 2)];
    return { level: usual > SLOW_MS ? "slow" : "good", ms: Math.round(usual) };
  }
}

/** Asks the Mac again and again while it's on, and shows the result. */
export class SignalWatch {
  #ask;
  #show;
  #later;
  #cancel;
  #signal;
  #isOn = false;
  #check = 0; // Counts the checks. Only the last one may show anything.
  #timer;

  /** `ask()` returns how long the answer took, and throws when there was none. */
  constructor({ ask, show, later = (run, ms) => setTimeout(run, ms), cancel = clearTimeout }) {
    this.#ask = ask;
    this.#show = show;
    this.#later = later;
    this.#cancel = id => cancel(id);
  }

  start() {
    this.#isOn = true;
    this.#signal = new Signal();
    this.check();
  }

  stop() {
    this.#isOn = false;
    this.#check += 1;
    this.#cancel(this.#timer);
  }

  /** Asks now instead of waiting for the next turn. */
  async check() {
    if (!this.#isOn) return;
    this.#cancel(this.#timer);
    const check = ++this.#check;
    let ms = null;
    try {
      ms = await this.#ask();
    } catch {
      // No answer.
    }
    if (check !== this.#check) return;
    this.#show(this.#signal.add(ms));
    this.#timer = this.#later(() => this.check(), EVERY_MS);
  }
}
