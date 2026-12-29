// Zoom and pan maths. Nothing here touches the page.
//
// A view is {zoom, x, y}: how much larger than "fit" the picture is, and where its top left corner
// goes. `box` is the visible area, and `fit` is the picture's size at zoom 1.

export const FIT = Object.freeze({ zoom: 1, x: 0, y: 0 });
const MAX_ZOOM = 5;
// How large one of the Mac's points must be on the page for its text to be readable on a phone.
const READABLE = 0.6;
// How close the pointer may get to the edge before the picture moves along, in pixels.
const EDGE = 40;

/** The largest size at which the whole desktop is visible. */
export function fitPicture(box, desktop) {
  const scale = Math.min(box.w / desktop.w, box.h / desktop.h);
  return { w: desktop.w * scale, h: desktop.h * scale };
}

/** Leaves no gap at the edges, and centres the picture where it's smaller than the box. */
export function clampView({ zoom, x, y }, box, fit = box) {
  const clamp = (offset, visible, size) =>
    size <= visible ? (visible - size) / 2 : Math.min(0, Math.max(visible - size, offset));
  return { zoom, x: clamp(x, box.w, fit.w * zoom), y: clamp(y, box.h, fit.h * zoom) };
}

/** Zooms while keeping `point` in place. */
export function zoomAt(view, factor, point, box, fit = box) {
  const zoom = Math.min(MAX_ZOOM, Math.max(1, view.zoom * factor));
  const change = zoom / view.zoom;
  const x = point.x - (point.x - view.x) * change;
  const y = point.y - (point.y - view.y) * change;
  return clampView({ zoom, x, y }, box, fit);
}

/** The zoom at which one of the Mac's points has the size `scale` on the page. */
export function zoomFor(scale, desktop, fit) {
  return Math.min(MAX_ZOOM, Math.max(1, (scale * desktop.w) / fit.w));
}

/** A scale at which the Mac's text is readable, or the current one if that's already larger. */
export function readableScale(zoom, desktop, fit) {
  return Math.max(READABLE, (zoom * fit.w) / desktop.w);
}

/** Puts a place on the desktop, given as fractions of its size, in the middle of the box. */
export function centreOn({ x, y }, zoom, box, fit = box) {
  return clampView(
    { zoom, x: box.w / 2 - x * fit.w * zoom, y: box.h / 2 - y * fit.h * zoom }, box, fit,
  );
}

export function panBy({ zoom, x, y }, dx, dy, box, fit = box) {
  return clampView({ zoom, x: x + dx, y: y + dy }, box, fit);
}

/** Moves the picture just far enough to show a place, given as fractions of the desktop's size. */
export function reveal({ zoom, x, y }, place, box, fit = box) {
  const shift = (offset, at, visible) => {
    const edge = Math.min(EDGE, visible / 4);
    return Math.max(edge - at, Math.min(visible - edge - at, offset));
  };
  const at = { x: place.x * fit.w * zoom, y: place.y * fit.h * zoom };
  return clampView({ zoom, x: shift(x, at.x, box.w), y: shift(y, at.y, box.h) }, box, fit);
}

/**
 * noVNC reports a gesture only once the fingers have moved 50 pixels. This closes that gap over the
 * next few moves, so the picture neither jumps nor stays behind the fingers.
 */
export class CatchUp {
  #gap = null;
  #reached;

  /** `start` is where the gesture began, as a list of numbers. */
  constructor(start) {
    this.#reached = start;
  }

  /** Returns how far to move for the fingers' new position. */
  step(position) {
    this.#gap = this.#gap
      ? this.#gap.map(gap => gap * 0.75)
      : position.map((value, i) => value - this.#reached[i]);
    const next = position.map((value, i) => value - this.#gap[i]);
    const step = next.map((value, i) => value - this.#reached[i]);
    this.#reached = next;
    return step;
  }
}
