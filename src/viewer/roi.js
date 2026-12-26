// What there is inside an area of an image: the values of its pixels, and how
// many they are. A pixel is inside if its middle is, as in `region_statistics`
// of the MCP server, so that both say the same of the same pixels.
//
// `ends` are two opposite corners of a rectangle, in pixels of the image, or of
// the one around an ellipse.
window.areaOf = function (image, kind, ends) {
  "use strict";
  const [left, right] = [ends[0], ends[2]].sort((a, b) => a - b);
  const [top, bottom] = [ends[1], ends[3]].sort((a, b) => a - b);
  const across = (left + right) / 2, down = (top + bottom) / 2;
  const [wide, high] = [(right - left) / 2, (bottom - top) / 2];
  const first = (from) => Math.max(0, Math.ceil(from - 0.5));
  const last = (to, side) => Math.min(side - 1, Math.floor(to - 0.5));
  let count = 0, mean = 0, squares = 0, min = Infinity, max = -Infinity;
  for (let y = first(top); y <= last(bottom, image.height); y++) {
    const part = kind === "ellipse" ? ((y + 0.5 - down) / high) ** 2 : 0;
    for (let x = first(left); x <= last(right, image.width); x++) {
      if (kind === "ellipse" && !(((x + 0.5 - across) / wide) ** 2 + part <= 1)) continue;
      if (image.empty && image.empty[y * image.width + x]) continue;
      count++;
      if (image.color) continue;
      const raw = image.samples[y * image.width + x];
      const stored = image.signed && raw > 32767 ? raw - 65536 : raw;
      const value = stored * image.slope + image.intercept;
      // Without adding them all up, which loses the last digits.
      const away = value - mean;
      mean += away / count;
      squares += away * (value - mean);
      min = Math.min(min, value);
      max = Math.max(max, value);
    }
  }
  if (!count) return null;
  // Of all the pixels there are, and not of a sample of them.
  const values = image.color ? null : { mean, deviation: Math.sqrt(squares / count), min, max };
  return { count, values };
};

// The angle between two lines, from 0 to 90 degrees, as they are in the body.
// `mm` are the height and the width of a pixel.
window.angleBetween = function (a, b, mm) {
  "use strict";
  const way = ([x1, y1, x2, y2]) => Math.atan2((y2 - y1) * mm[0], (x2 - x1) * mm[1]);
  const turn = Math.abs(way(a) - way(b)) * 180 / Math.PI % 180;
  return Math.min(turn, 180 - turn);
};
