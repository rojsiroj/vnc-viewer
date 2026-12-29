// Places the picture on the page, and keeps it in bounds when the page or the desktop changes size.
import {
  FIT, centreOn, clampView, fitPicture, panBy, readableScale, reveal, zoomAt, zoomFor,
} from "./viewport.js";

const MIDDLE = { x: 0.5, y: 0.5 };

export class Stage {
  #element;
  #screen;
  #onPlaced;
  #rfb = null;
  #canvas = null;
  #view = FIT;
  #tap = null; // The last tap, as fractions of the desktop's size.
  #followScale = null; // Set while the picture follows the last tap or the pointer.
  #hasPointer = false;
  #pointer = MIDDLE; // Where the Mac's pointer is in mouse mode, as fractions of the desktop's size.
  #desktopChanges = new MutationObserver(() => this.#resized());

  /**
   * `element` is the visible area, and `screen` inside it holds noVNC's canvas.
   * `onPlaced(isZoomed)` runs whenever the picture or the pointer is placed.
   */
  constructor(element, screen, onPlaced) {
    this.#element = element;
    this.#screen = screen;
    this.#onPlaced = onPlaced;
    new ResizeObserver(() => this.#resized()).observe(element);
  }

  /** Shows a new connection, once noVNC knows the desktop's size. */
  show(rfb) {
    this.#rfb = rfb;
    this.#canvas = this.#screen.querySelector("canvas");
    this.#desktopChanges.disconnect();
    this.#desktopChanges.observe(this.#canvas, { attributeFilter: ["width", "height"] });
    this.#tap = null;
    this.#pointer = MIDDLE;
    this.fit();
  }

  /** Lets go of an ended connection. noVNC keeps the password for as long as it's in use. */
  clear() {
    this.#rfb = null;
    this.#canvas = null;
    this.#view = FIT;
    this.#followScale = null;
    this.#desktopChanges.disconnect();
  }

  get zoomed() {
    return this.#view.zoom > 1;
  }

  fit() {
    this.#followScale = null;
    this.#place(FIT);
  }

  /** Remembers a tap, given in page coordinates. */
  tapped(clientX, clientY) {
    const { left, top } = this.#element.getBoundingClientRect();
    const { fit } = this.#sizes();
    const { zoom, x, y } = this.#view;
    this.#tap = {
      x: (clientX - left - x) / (fit.w * zoom),
      y: (clientY - top - y) / (fit.h * zoom),
    };
  }

  /** Makes text readable around the last tap, or shows the whole desktop again. */
  toggleZoom() {
    if (this.zoomed) {
      this.fit();
    } else {
      this.#showTap(this.#readableScale());
    }
  }

  /**
   * Makes text readable around the last tap or the pointer, and keeps that place visible while the phone's
   * keyboard opens and closes. Moving the picture by hand ends this.
   */
  followTap() {
    if (!this.#focus) return;
    this.#followScale = this.#readableScale();
    this.#resized();
  }

  /** Zooms around a point given in page coordinates. */
  zoomAt(factor, clientX, clientY) {
    this.#followScale = null;
    const { left, top } = this.#element.getBoundingClientRect();
    const { box, fit } = this.#sizes();
    this.#place(zoomAt(this.#view, factor, { x: clientX - left, y: clientY - top }, box, fit));
  }

  panBy(dx, dy) {
    this.#followScale = null;
    const { box, fit } = this.#sizes();
    this.#place(panBy(this.#view, dx, dy, box, fit));
  }

  /** Turns mouse mode on or off. In mouse mode, the picture moves along to keep the pointer visible. */
  usePointer(isOn) {
    if (isOn && this.#tap) this.#pointer = this.#tap;
    if (!isOn && this.#hasPointer) this.#tap = this.#pointer;
    this.#hasPointer = isOn;
    this.#place(this.#view);
  }

  /** Moves the pointer by a distance on the page. */
  movePointer(dx, dy) {
    if (!this.#isReady) return;
    const { box, desktop, fit } = this.#sizes();
    const { zoom, x, y } = this.#view;
    const move = (at, distance, size, points) =>
      Math.max(0, Math.min(1 - 0.5 / points, at + distance / (size * zoom)));
    this.#pointer = {
      x: move(this.#pointer.x, dx, fit.w, desktop.w),
      y: move(this.#pointer.y, dy, fit.h, desktop.h),
    };
    const next = reveal(this.#view, this.#pointer, box, fit);
    if (next.x === x && next.y === y) this.#onPlaced(this.zoomed);
    else this.#place(next);
  }

  /** Where the pointer is on the page, or null when there is none. */
  pointerAt() {
    if (!this.#hasPointer || !this.#isReady) return null;
    const { left, top } = this.#element.getBoundingClientRect();
    const { fit } = this.#sizes();
    const { zoom, x, y } = this.#view;
    return {
      clientX: left + x + this.#pointer.x * fit.w * zoom,
      clientY: top + y + this.#pointer.y * fit.h * zoom,
    };
  }

  /** Zooms around the pointer. */
  zoomPointer(factor) {
    const at = this.pointerAt();
    if (at) this.zoomAt(factor, at.clientX, at.clientY);
  }

  /** The place that zooming and typing are about. */
  get #focus() {
    return this.#hasPointer ? this.#pointer : this.#tap;
  }

  #sizes() {
    const box = { w: this.#element.clientWidth, h: this.#element.clientHeight };
    const desktop = { w: this.#canvas.width, h: this.#canvas.height };
    return { box, desktop, fit: fitPicture(box, desktop) };
  }

  #readableScale() {
    const { desktop, fit } = this.#sizes();
    return readableScale(this.#view.zoom, desktop, fit);
  }

  #showTap(scale) {
    if (!this.#isReady) return;
    const { box, desktop, fit } = this.#sizes();
    this.#place(centreOn(this.#focus ?? MIDDLE, zoomFor(scale, desktop, fit), box, fit));
  }

  #resized() {
    if (this.#followScale) this.#showTap(this.#followScale);
    else this.#place(this.#view);
  }

  get #isReady() {
    return Boolean(this.#canvas?.width && this.#element.clientWidth && this.#element.clientHeight);
  }

  #place(view) {
    if (!this.#isReady) return;
    const { box, fit } = this.#sizes();
    const placed = this.#hasPointer
      ? reveal(view, this.#pointer, box, fit)
      : clampView(view, box, fit);
    const { style } = this.#screen;

    // Change the real size instead of using CSS scale, or noVNC would misplace every tap.
    const { zoom, x, y } = placed;
    this.#view = placed;
    style.width = `${fit.w * zoom}px`;
    style.height = `${fit.h * zoom}px`;
    style.transform = `translate(${x}px, ${y}px)`;
    this.#rfb.scaleViewport = true; // Rescale now. noVNC would do it one frame later.

    // The pointer noVNC draws doesn't move with the picture, so hide it until it's placed again.
    this.#canvas.dispatchEvent(new MouseEvent("mouseleave"));
    this.#onPlaced(this.zoomed);
  }
}
