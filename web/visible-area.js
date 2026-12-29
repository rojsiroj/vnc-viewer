// Keeps an element exactly over the part of the page that can be seen.
//
// Phones can zoom or move the page itself, for example when the keyboard opens, and the page may not
// be able to move back. Everything at its edges would then be out of reach.

/**
 * `element` must fill the whole page by itself, and `view` is the browser's `visualViewport`.
 * Returns a function that places the element again, in case the phone didn't report a change.
 */
export function keepInView(element, view) {
  const put = (left, top, width, height) => Object.assign(element.style, { left, top, width, height });
  const place = () => {
    put("", "", "", "");
    const isAllVisible =
      view.offsetLeft === 0 && view.offsetTop === 0 &&
      Math.abs(view.width - element.clientWidth) < 1 &&
      Math.abs(view.height - element.clientHeight) < 1;
    if (isAllVisible) return;
    put(...[view.offsetLeft, view.offsetTop, view.width, view.height].map(value => `${value}px`));
  };
  view.addEventListener("resize", place);
  view.addEventListener("scroll", place);
  place();
  return place;
}
