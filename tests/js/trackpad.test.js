import { done, equal, test } from "./assert.js";
import { Trackpad } from "../../web/trackpad.js";

/** A trackpad whose actions are written down. Moves are added up, to one decimal. */
function setUp() {
  const log = [];
  let hold = null;
  let now = 0;
  const fingers = new Map();
  const add = (name, ...values) => {
    const last = log.at(-1);
    if (last?.[0] === name && ["move", "scroll"].includes(name)) {
      values.forEach((value, i) => (last[i + 1] = Math.round((last[i + 1] + value) * 10) / 10));
    } else log.push([name, ...values.map(value => Math.round(value * 10) / 10)]);
  };
  const names = ["click", "rightClick", "press", "release", "move", "scroll", "zoom"];
  const actions = Object.fromEntries(names.map(name => [name, (...values) => add(name, ...values)]));
  const trackpad = new Trackpad(actions, {
    later: run => {
      hold = run;
      return 1;
    },
    cancel: () => (hold = null),
  });
  const touches = () => [...fingers.values()];
  return {
    log,
    trackpad,
    down(id, x, y) {
      fingers.set(id, { identifier: id, clientX: x, clientY: y });
      trackpad.touched(touches(), now);
    },
    /** Moves fingers in ten steps, by default slowly. */
    slide(changes, ms = 500) {
      for (let step = 1; step <= 10; step += 1) {
        now += ms / 10;
        for (const [id, dx, dy] of changes) {
          const { clientX, clientY } = fingers.get(id);
          const at = { identifier: id, clientX: clientX + dx / 10, clientY: clientY + dy / 10 };
          fingers.set(id, at);
        }
        trackpad.moved(touches(), now);
      }
    },
    up(id) {
      fingers.delete(id);
      trackpad.lifted(touches(), now);
    },
    wait() {
      now += 450;
      hold?.();
    },
  };
}
const names = log => log.map(([name]) => name);

test("a tap clicks, wherever the finger is", () => {
  const { log, down, up } = setUp();
  down(1, 300, 700);
  up(1);
  equal(log, [["click"]]);
});

test("a tap with a slightly moving finger is still a tap", () => {
  const { log, down, slide, up } = setUp();
  down(1, 100, 100);
  slide([[1, 4, 4]], 80);
  up(1);
  equal(log, [["click"]]);
});

test("one finger moves the pointer and never clicks", () => {
  const { log, down, slide, up } = setUp();
  down(1, 100, 100);
  slide([[1, 100, 0]]);
  up(1);
  equal(names(log), ["move"]);
  equal(log[0][1] > 40 && log[0][2] === 0, true);
});

test("a quick finger moves the pointer further than a slow one", () => {
  const distance = ms => {
    const { log, down, slide } = setUp();
    down(1, 100, 100);
    slide([[1, 100, 0]], ms);
    return log[0][1];
  };
  equal(distance(2000) < 80, true);
  equal(distance(60) > 150, true);
});

test("holding, then moving, drags", () => {
  const { log, down, wait, slide, up } = setUp();
  down(1, 100, 100);
  wait();
  slide([[1, 0, 50]]);
  up(1);
  equal(names(log), ["press", "move", "release"]);
});

test("a finger that already moves the pointer doesn't start to drag", () => {
  const { log, down, slide, wait, up } = setUp();
  down(1, 100, 100);
  slide([[1, 50, 0]]);
  wait();
  up(1);
  equal(names(log), ["move"]);
});

test("a tap with two fingers right-clicks, in whatever order they come and go", () => {
  const { log, down, up } = setUp();
  down(1, 100, 100);
  down(2, 180, 100);
  up(1);
  up(2);
  equal(log, [["rightClick"]]);
});

test("two fingers scroll without clicking, also when one lifts first", () => {
  const { log, down, slide, up } = setUp();
  down(1, 100, 100);
  down(2, 180, 100);
  slide([[1, 0, 120], [2, 0, 120]]);
  up(1);
  slide([[2, 0, 50]]);
  up(2);
  equal(names(log), ["scroll"]);
  equal(log[0][1], 0);
  equal(log[0][2] > 100, true);
});

test("a pinch zooms", () => {
  const { log, down, slide, up } = setUp();
  down(1, 150, 100);
  down(2, 250, 100);
  slide([[1, -50, 0], [2, 50, 0]]);
  up(1);
  up(2);
  equal(new Set(names(log)).has("zoom") && names(log).every(name => name === "zoom"), true);
});

test("a second finger lets go of what is being dragged", () => {
  const { log, down, wait, up } = setUp();
  down(1, 100, 100);
  wait();
  down(2, 200, 100);
  up(1);
  up(2);
  equal(names(log), ["press", "release"]);
});

test("an interrupted touch does nothing more, and lets go", () => {
  const { log, trackpad, down, wait, up } = setUp();
  down(1, 100, 100);
  trackpad.stop();
  up(1);
  equal(log, []);
  down(1, 100, 100);
  wait();
  trackpad.stop();
  equal(names(log), ["press", "release"]);
});

test("works again even if the phone never said that a finger was lifted", () => {
  const { log, trackpad, down, up } = setUp();
  down(1, 100, 100);
  trackpad.stop();
  down(1, 100, 100);
  up(1);
  equal(log, [["click"]]);
});

done();
