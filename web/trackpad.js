// Turns touches into what a trackpad does. Nothing here touches the page.
//
// One finger moves the pointer, a tap clicks, holding and then moving drags. Two fingers scroll,
// their tap is a right-click, and a pinch zooms.

const SLOP = 8; // How far a finger may move, in pixels, and still be tapping.
const HOLD_MS = 450;

export class Trackpad {
  #do;
  #later;
  #cancel;
  // "none", "touch" (may become a tap), "move", "drag", "two" (may become a tap), "scroll", "zoom",
  // "lifting" (two fingers tapped, and one is still there) or "over" (ignores the rest).
  #state = "none";
  #start; // Where the fingers were when this state began.
  #last; // Where they were last, and when.
  #speed = 0; // In pixels per millisecond.
  #timer;

  /**
   * `actions` has click(), rightClick(), press(), release(), move(dx, dy), scroll(dx, dy) and
   * zoom(factor).
   */
  constructor(actions, { later = (run, ms) => setTimeout(run, ms), cancel = clearTimeout } = {}) {
    this.#do = actions;
    this.#later = later;
    this.#cancel = id => cancel(id);
  }

  /** A finger was put down. `touches` always lists all fingers. */
  touched(touches, now) {
    this.#cancel(this.#timer);
    if (this.#state === "drag") {
      this.#do.release();
      this.#state = "over";
    } else if (this.#state === "none" || touches.length === 1) {
      this.#state = touches.length === 1 ? "touch" : "two";
      if (this.#state === "touch") this.#timer = this.#later(() => this.#hold(), HOLD_MS);
    } else if (touches.length === 2 && this.#state === "touch") {
      this.#state = "two";
    } else {
      this.#state = "over";
    }
    this.#speed = 0;
    this.#begin(touches, now);
  }

  moved(touches, now) {
    const at = measure(touches);
    const from = this.#last;
    const time = Math.max(1, now - from.now);
    const [dx, dy] = [at.x - from.x, at.y - from.y];
    this.#last = { ...at, now };

    switch (this.#state) {
      case "touch":
        if (distance(at, this.#start) > SLOP) {
          this.#cancel(this.#timer);
          this.#state = "move";
        }
        break;
      case "two": {
        const spread = Math.abs(at.spread - this.#start.spread);
        const moved = distance(at, this.#start);
        if (spread > 2 * SLOP && spread > moved) this.#state = "zoom";
        else if (moved > SLOP) this.#state = "scroll";
        break;
      }
      case "move":
      case "drag": {
        // Slowly for aiming, and further when quick, so one stroke can cross the desktop.
        this.#speed = (this.#speed + Math.hypot(dx, dy) / time) / 2;
        const gain = Math.min(2, 0.6 + this.#speed);
        this.#do.move(dx * gain, dy * gain);
        break;
      }
      case "scroll":
        this.#do.scroll(dx, dy);
        break;
      case "zoom":
        this.#do.zoom(Math.max(1, at.spread) / Math.max(1, from.spread));
        break;
    }
  }

  /** A finger was lifted. `touches` lists the ones that are still there. */
  lifted(touches, now) {
    this.#cancel(this.#timer);
    const state = this.#state;
    if (state === "drag") this.#do.release();
    if (touches.length > 0) {
      this.#state = state === "two" || state === "lifting" ? "lifting" : "over";
      this.#begin(touches, now);
      return;
    }
    this.#state = "none";
    if (state === "touch") this.#do.click();
    if (state === "two" || state === "lifting") this.#do.rightClick();
  }

  /** The phone took the touches away, or this is no longer wanted. */
  stop() {
    this.#cancel(this.#timer);
    if (this.#state === "drag") this.#do.release();
    this.#state = "over";
  }

  #hold() {
    this.#state = "drag";
    this.#do.press();
  }

  #begin(touches, now) {
    this.#start = measure(touches);
    this.#last = { ...this.#start, now };
  }
}

/** The middle of the first two fingers, and how far apart they are. */
function measure([a, b = a]) {
  return {
    x: (a.clientX + b.clientX) / 2,
    y: (a.clientY + b.clientY) / 2,
    spread: Math.hypot(a.clientX - b.clientX, a.clientY - b.clientY),
  };
}

const distance = (a, b) => Math.hypot(a.x - b.x, a.y - b.y);
