import { CatchUp, FIT, clampView, fitPicture, panBy, zoomAt } from "../../web/viewport.js";
import { done, equal, test } from "./assert.js";

const box = { w: 400, h: 800 };

test("the point under the fingers stays put while zooming", () => {
  equal(zoomAt(FIT, 2, { x: 100, y: 200 }, box), { zoom: 2, x: -100, y: -200 });
});

test("zoom stays between 1 and 5", () => {
  equal(zoomAt(FIT, 0.5, { x: 100, y: 200 }, box), FIT);
  equal(zoomAt(FIT, 100, { x: 0, y: 0 }, box).zoom, 5);
});

test("panning stops at the edges", () => {
  equal(panBy({ zoom: 2, x: 0, y: 0 }, 50, 50, box), { zoom: 2, x: 0, y: 0 });
  equal(panBy({ zoom: 2, x: -400, y: -800 }, -50, -50, box), { zoom: 2, x: -400, y: -800 });
  equal(panBy({ zoom: 2, x: -100, y: -100 }, 30, -30, box), { zoom: 2, x: -70, y: -130 });
});

test("rotating the phone keeps the picture in bounds", () => {
  equal(clampView({ zoom: 2, x: -400, y: -800 }, { w: 800, h: 400 }), { zoom: 2, x: -400, y: -400 });
});

test("a wide desktop fits an upright phone by width, and a turned phone by height", () => {
  equal(fitPicture(box, { w: 1600, h: 800 }), { w: 400, h: 200 });
  equal(fitPicture({ w: 800, h: 300 }, { w: 1600, h: 800 }), { w: 600, h: 300 });
});

test("a picture smaller than the screen is centred and can't be dragged away", () => {
  const fit = { w: 400, h: 200 };
  equal(clampView(FIT, box, fit), { zoom: 1, x: 0, y: 300 });
  // At zoom 2 it's 800 by 400: wider than the screen, but still not as tall.
  equal(panBy({ zoom: 2, x: -100, y: 200 }, -50, -90, box, fit), { zoom: 2, x: -150, y: 200 });
});

test("pinching in and out again returns to the same view", () => {
  const fit = { w: 400, h: 200 };
  const start = clampView(FIT, box, fit);
  const zoomed = zoomAt(start, 4, { x: 150, y: 400 }, box, fit);
  equal(zoomAt(zoomed, 0.25, { x: 150, y: 400 }, box, fit), start);
});

test("the picture doesn't jump when a gesture is first noticed", () => {
  equal(new CatchUp([100, 40]).step([150, 40]), [0, 0]);
});

test("the picture catches up with the fingers within a few moves", () => {
  const catchUp = new CatchUp([0]);
  catchUp.step([50]);
  let moved = 0;
  for (let finger = 55; finger <= 150; finger += 5) {
    const [step] = catchUp.step([finger]);
    if (step > 20) throw new Error(`moved ${step} pixels at once`);
    moved += step;
  }
  equal(Math.round(moved), 150);
});

done();
