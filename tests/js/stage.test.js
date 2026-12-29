import { done, equal, test } from "./assert.js";

let pageChangesSize;
Object.assign(globalThis, {
  ResizeObserver: class {
    constructor(run) {
      pageChangesSize = run;
    }
    observe() {}
  },
  MutationObserver: class {
    observe() {}
    disconnect() {}
  },
  MouseEvent: class {},
});
const { Stage } = await import("../../web/stage.js");

/** The Mac's desktop on an upright phone. */
function setUp() {
  const canvas = { width: 1920, height: 1080, dispatchEvent() {} };
  const screen = { style: {}, querySelector: () => canvas };
  const element = {
    clientWidth: 400,
    clientHeight: 700,
    getBoundingClientRect: () => ({ left: 0, top: 0 }),
  };
  const phone = { rescaled: 0, zoomed: null };
  const rfb = { set scaleViewport(_) { phone.rescaled += 1; } };
  const stage = new Stage(element, screen, zoomed => (phone.zoomed = zoomed));
  stage.show(rfb);

  const picture = () => {
    const [x, y] = screen.style.transform.match(/-?[\d.]+/g).map(Number);
    return { x, y, w: parseFloat(screen.style.width), h: parseFloat(screen.style.height) };
  };
  return Object.assign(phone, {
    stage,
    rfb,
    picture,
    /** How large one of the Mac's points is on the phone. */
    scale: () => Math.round((picture().w / canvas.width) * 100) / 100,
    resize(width, height) {
      element.clientWidth = width;
      element.clientHeight = height;
      pageChangesSize();
    },
    /** Taps a place on the desktop, given as fractions of its size. */
    tap(fx, fy) {
      const { x, y, w, h } = picture();
      stage.tapped(x + fx * w, y + fy * h);
    },
    isVisible(fx, fy) {
      const { x, y, w, h } = picture();
      const [left, top] = [x + fx * w, y + fy * h];
      return left >= 0 && left <= element.clientWidth && top >= 0 && top <= element.clientHeight;
    },
  });
}

test("after Quit, the old connection is let go", () => {
  const phone = setUp();
  phone.stage.zoomAt(2, 200, 400);
  equal([phone.rescaled, phone.stage.zoomed, phone.picture().w], [2, true, 800]);
  phone.stage.clear();
  pageChangesSize();
  equal([phone.rescaled, phone.stage.zoomed], [2, false]);
});

test("Zoom makes text readable where you last tapped, and then shows everything again", () => {
  const phone = setUp();
  equal([phone.scale(), phone.zoomed], [0.21, false]);
  phone.tap(0.9, 0.9);
  phone.stage.toggleZoom();
  equal([phone.scale(), phone.zoomed, phone.isVisible(0.9, 0.9)], [0.6, true, true]);
  phone.stage.toggleZoom();
  equal([phone.scale(), phone.zoomed], [0.21, false]);
});

test("before any tap, Zoom goes to the middle", () => {
  const phone = setUp();
  phone.stage.toggleZoom();
  const { x, w } = phone.picture();
  equal(Math.round(x + w / 2), 200);
});

test("opening the keyboard shows where you're typing", () => {
  const phone = setUp();
  phone.tap(0.8, 0.95);
  phone.stage.followTap();
  phone.resize(400, 300);
  equal([phone.scale(), phone.isVisible(0.8, 0.95)], [0.6, true]);
});

test("a closer zoom of your own is kept", () => {
  const phone = setUp();
  phone.stage.zoomAt(4, 100, 350);
  phone.tap(0.3, 0.9);
  phone.stage.followTap();
  phone.resize(400, 300);
  equal([phone.scale(), phone.isVisible(0.3, 0.9)], [0.83, true]);
});

test("on a turned phone, the keyboard doesn't make the text smaller", () => {
  const phone = setUp();
  phone.resize(880, 320);
  phone.tap(0.5, 0.5);
  phone.stage.followTap();
  phone.resize(880, 140);
  equal([phone.scale(), phone.isVisible(0.5, 0.5)], [0.6, true]);
});

test("without a tap, the keyboard leaves the whole desktop visible", () => {
  const phone = setUp();
  phone.stage.followTap();
  phone.resize(400, 300);
  equal(phone.zoomed, false);
});

test("moving the picture yourself stops it from following the tap", () => {
  const phone = setUp();
  phone.tap(0.2, 0.5);
  phone.stage.followTap();
  phone.stage.panBy(-500, 0);
  const { x } = phone.picture();
  phone.resize(400, 300);
  equal(phone.picture().x, x);
});

/** Where the Mac's pointer is on the phone, in whole pixels. */
const pointerAt = ({ stage }) => {
  const { clientX, clientY } = stage.pointerAt();
  return [Math.round(clientX), Math.round(clientY)];
};

test("in mouse mode, the pointer starts in the middle, moves with the finger, and stays on the desktop", () => {
  const phone = setUp();
  equal(phone.stage.pointerAt(), null);
  phone.stage.usePointer(true);
  equal(pointerAt(phone), [200, 350]);
  phone.stage.movePointer(30, -20);
  equal(pointerAt(phone), [230, 330]);
  phone.stage.movePointer(5000, 5000);
  equal(pointerAt(phone), [400, 462]);
  // Never beyond the last of the Mac's points.
  equal(phone.stage.pointerAt().clientX < 400, true);
  phone.stage.movePointer(-10, 0);
  equal(pointerAt(phone), [390, 462]);
  phone.stage.usePointer(false);
  equal(phone.stage.pointerAt(), null);
});

test("in mouse mode, a zoomed picture follows the pointer", () => {
  const phone = setUp();
  phone.stage.usePointer(true);
  phone.stage.zoomPointer(4);
  equal(pointerAt(phone), [200, 350]);
  phone.stage.movePointer(190, 0);
  const [left] = pointerAt(phone);
  equal(left <= 360 && phone.picture().x < -600, true);
  for (let i = 0; i < 50; i += 1) phone.stage.movePointer(100, 100);
  const { x, w } = phone.picture();
  equal([Math.round(x + w), pointerAt(phone)[0]], [400, 400]);
});

test("in mouse mode, Zoom and the keyboard go to the pointer", () => {
  const phone = setUp();
  phone.stage.usePointer(true);
  phone.stage.movePointer(150, 100);
  phone.stage.toggleZoom();
  equal([phone.scale(), phone.isVisible(0.875, 0.94)], [0.6, true]);
  phone.stage.toggleZoom();
  phone.stage.followTap();
  phone.resize(400, 300);
  equal([phone.scale(), phone.isVisible(0.875, 0.94)], [0.6, true]);
});

test("in mouse mode, the pointer stays visible when the keyboard opens", () => {
  const phone = setUp();
  phone.stage.usePointer(true);
  phone.stage.zoomPointer(4);
  for (let i = 0; i < 3; i += 1) phone.stage.movePointer(0, 100);
  phone.resize(400, 200);
  const [, top] = pointerAt(phone);
  equal(top >= 0 && top <= 200, true);
});

test("a new connection starts in the middle again", () => {
  const phone = setUp();
  phone.stage.usePointer(true);
  phone.stage.movePointer(100, 0);
  phone.stage.clear();
  equal(phone.stage.pointerAt(), null);
  phone.stage.movePointer(1, 1); // A late touch does no harm.
  phone.stage.show(phone.rfb);
  equal(pointerAt(phone), [200, 350]);
});

done();
