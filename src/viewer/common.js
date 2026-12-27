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
