// What more than one of the other scripts needs.

// What a stored sample of an image of greys means.
window.realValue = function (image, raw) {
  "use strict";
  const stored = image.signed && raw > 32767 ? raw - 65536 : raw;
  return stored * image.slope + image.intercept;
};

// Puts a text in the page, or hides its place if there is none. The same one is
// not put again: it would be read aloud twice.
window.say = function (element, text) {
  "use strict";
  element.hidden = !text;
  if (element.textContent !== text) element.textContent = text;
};

// After using one of these with the mouse, the arrows are for the images. With
// the keyboard they are still for it.
window.giveBack = function (element) {
  "use strict";
  let pointed = false;
  element.addEventListener("pointerdown", () => { pointed = true; });
  element.addEventListener("keydown", () => { pointed = false; });
  element.addEventListener("change", () => {
    if (pointed) element.blur();
    pointed = false;
  });
};
