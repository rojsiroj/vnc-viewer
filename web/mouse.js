// Mouse mode: the screen works like a trackpad that moves the Mac's pointer.
//
// noVNC turns its own gestures into mouse buttons and moves. Mouse mode sends it the same kind of
// events, at the place of the pointer instead of the fingers.
import { Trackpad } from "./trackpad.js";

/**
 * `element` is the visible area around noVNC's canvas, and `stage` knows where the pointer is.
 * `arrow` is shown at that place while the Mac hasn't sent the pointer's own picture.
 * `takeRightClick()` says whether this click should be a right-click.
 * Attach this before other listeners for touches, because in mouse mode it's the only one.
 */
export function attachMouse(element, stage, arrow, takeRightClick) {
  let isOn = false;
  const scrolled = { magnitudeX: 0, magnitudeY: 0 };

  const send = (type, gesture, more) => {
    const canvas = element.querySelector("canvas");
    const at = stage.pointerAt();
    if (!canvas || !at) return;
    const detail = { type: gesture, ...at, magnitudeX: 0, magnitudeY: 0, isPointer: true, ...more };
    canvas.dispatchEvent(new CustomEvent(type, { detail }));
  };
  // To noVNC, a drag holds the left button, a long press the right one, and two fingers none.
  const click = gesture => {
    send("gesturestart", gesture);
    send("gestureend", gesture);
  };
  let isPressed = false;
  /** Shows the pointer where the stage has it, and tells the Mac. */
  const place = () => {
    if (!isOn) return;
    const at = stage.pointerAt();
    arrow.toggleAttribute("hidden", !at || hasOwnPicture()); // SVG has no "hidden" property.
    if (!at) return;
    arrow.style.transform = `translate(${at.clientX}px, ${at.clientY}px)`;
    send(isPressed ? "gesturemove" : "gesturestart", isPressed ? "drag" : "twodrag");
  };

  const trackpad = new Trackpad({
    click: () => click(takeRightClick() ? "longpress" : "drag"),
    rightClick: () => click("longpress"),
    press() {
      isPressed = true;
      send("gesturestart", "drag");
      navigator.vibrate?.(15); // So you can feel that moving now drags.
    },
    release() {
      send("gestureend", "drag");
      isPressed = false;
    },
    move: (dx, dy) => stage.movePointer(dx, dy),
    scroll(dx, dy) {
      scrolled.magnitudeX += dx;
      scrolled.magnitudeY += dy;
      send("gesturemove", "twodrag", scrolled);
    },
    zoom: factor => stage.zoomPointer(factor),
  });

  const listen = (type, handle) => {
    const listener = event => {
      if (!isOn) return;
      event.preventDefault();
      event.stopImmediatePropagation();
      // Fingers on the buttons don't count.
      handle([...event.touches].filter(touch => element.contains(touch.target)), event.timeStamp);
    };
    element.addEventListener(type, listener, { capture: true, passive: false });
  };
  listen("touchstart", (touches, now) => {
    Object.assign(scrolled, { magnitudeX: 0, magnitudeY: 0 });
    send("gesturestart", "twodrag"); // noVNC measures scrolling from here.
    trackpad.touched(touches, now);
  });
  listen("touchmove", (touches, now) => trackpad.moved(touches, now));
  listen("touchend", (touches, now) => trackpad.lifted(touches, now));
  listen("touchcancel", (touches, now) => {
    trackpad.stop();
    trackpad.lifted(touches, now);
  });

  return {
    place,
    /** Lets go of what is being dragged. */
    stop: () => trackpad.stop(),
    turn(on) {
      trackpad.stop();
      isOn = on;
      arrow.setAttribute("hidden", "");
      stage.usePointer(on);
    },
  };
}

/** Whether noVNC draws the pointer itself. Its picture is a canvas directly in the body. */
function hasOwnPicture() {
  return document.querySelector("body > canvas")?.width > 0;
}
