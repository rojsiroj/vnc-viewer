// Turns pinch and drag into zoom and pan, and a tap into a right-click when asked.
//
// noVNC recognises the gestures and reports them as events on its canvas. Ours are caught on the
// way there, so the Mac never receives them.
import { CatchUp } from "./viewport.js";

/**
 * `element` is the visible area around noVNC's canvas, and `stage` is what moves.
 * `takeRightClick()` says whether this tap should be a right-click.
 */
export function attachGestures(element, stage, takeRightClick) {
  let action = null; // "zoom", "pan" or "ignore". Null leaves the gesture to noVNC.
  let catchUp;

  const on = (type, handle) => {
    const listener = event => {
      // Safari has its own events with these names. Only noVNC's are custom events. Those of mouse
      // mode go straight to noVNC.
      if (event instanceof CustomEvent && !event.detail.isPointer) handle(event, event.detail);
    };
    element.addEventListener(type, listener, { capture: true });
  };

  // Zoom is measured on a logarithmic scale, where steps add up as they do for a pan.
  const position = ({ clientX, clientY, magnitudeX, magnitudeY }) =>
    action === "zoom"
      ? [Math.log(Math.max(1, Math.hypot(magnitudeX, magnitudeY)))]
      : [clientX, clientY];

  on("gesturestart", (event, detail) => {
    const { type, clientX, clientY } = detail;
    if (type === "onetap" && isInside(event.target, clientX, clientY)) {
      stage.tapped(clientX, clientY);
    }
    if (type === "pinch") action = "zoom";
    else if (type === "drag" && stage.zoomed) action = "pan";
    else if (!isInside(event.target, clientX, clientY)) action = "ignore";
    else if (type === "onetap" && takeRightClick()) {
      // noVNC turns a two-finger tap into a right-click.
      const twoTap = { detail: { ...detail, type: "twotap" } };
      event.target.dispatchEvent(new CustomEvent("gesturestart", twoTap));
      event.target.dispatchEvent(new CustomEvent("gestureend", twoTap));
      action = "ignore";
    } else action = null;
    if (!action) return;
    event.stopPropagation();
    catchUp = new CatchUp(position(detail));
  });

  on("gesturemove", (event, detail) => {
    if (!action) return;
    event.stopPropagation();
    if (action === "ignore") return;
    const step = catchUp.step(position(detail));
    if (action === "zoom") stage.zoomAt(Math.exp(step[0]), detail.clientX, detail.clientY);
    else stage.panBy(...step);
  });

  on("gestureend", event => {
    if (action) event.stopPropagation();
    action = null;
  });

  // noVNC only notices touches that start on the picture. Pass on the others too, or a pinch with
  // one finger beside the picture would be missed.
  for (const type of ["touchstart", "touchmove", "touchend", "touchcancel"]) {
    const passOn = event => {
      const canvas = element.querySelector("canvas");
      if (!canvas || event.target === canvas) return;
      event.preventDefault();
      const copy = new Event(type, { cancelable: true });
      copy.changedTouches = event.changedTouches;
      canvas.dispatchEvent(copy);
    };
    element.addEventListener(type, passOn, { passive: false });
  }
}

function isInside(element, x, y) {
  const { left, right, top, bottom } = element.getBoundingClientRect();
  return x >= left && x < right && y >= top && y < bottom;
}
