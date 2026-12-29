import { done, equal, test } from "./assert.js";
import { keepInView } from "../../web/visible-area.js";

/** A phone whose visible part can change. By itself, the element always fills the whole page. */
function setUp() {
  const listeners = {};
  const page = { width: 400, height: 800 };
  const view = {
    offsetLeft: 0, offsetTop: 0, width: 400, height: 800.4,
    addEventListener: (type, run) => (listeners[type] = run),
  };
  const style = {};
  const element = {
    style,
    get clientWidth() { return parseFloat(style.width) || page.width; },
    get clientHeight() { return parseFloat(style.height) || page.height; },
  };
  const place = keepInView(element, view);
  const at = () => [style.left, style.top, style.width, style.height];
  return { page, view, element, place, listeners, at };
}
const UNTOUCHED = ["", "", "", ""];

test("leaves it to the page while all of it can be seen, so nothing is late when it turns", () => {
  const { page, view, listeners, at } = setUp();
  equal(at(), UNTOUCHED);
  Object.assign(page, { width: 800, height: 400 });
  Object.assign(view, { width: 800, height: 400 });
  listeners.resize();
  equal(at(), UNTOUCHED);
});

test("follows when the page is zoomed, or moved by the phone, and back", () => {
  const { view, listeners, at } = setUp();
  Object.assign(view, { offsetLeft: 90, offsetTop: 120, width: 200, height: 400 });
  listeners.resize();
  equal(at(), ["90px", "120px", "200px", "400px"]);
  view.offsetTop = 300;
  listeners.scroll();
  equal(at(), ["90px", "300px", "200px", "400px"]);
  Object.assign(view, { offsetLeft: 0, offsetTop: 0, width: 400, height: 800 });
  listeners.resize();
  equal(at(), UNTOUCHED);
});

test("stays above a keyboard that covers the page", () => {
  const { view, listeners, at } = setUp();
  view.height = 500;
  listeners.resize();
  equal(at(), ["0px", "0px", "400px", "500px"]);
});

test("can be placed again in case the phone didn't report a change", () => {
  const { view, place, at } = setUp();
  view.offsetTop = 200;
  place();
  equal(at(), ["0px", "200px", "400px", "800.4px"]);
});

done();
