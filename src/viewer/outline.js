// The drawings of what is measured, as the paths of an SVG.

// A circle, or an ellipse, as a path: its middle and how far its sides are.
window.ovalOf = function (x, y, across, down) {
  "use strict";
  const half = `A${across} ${down} 0 1 0 `;
  return `M${x - across} ${y}${half}${x + across} ${y}${half}${x - across} ${y}Z`;
};

// The outline of some pixels, as a path. `rows` has, for each one, its number and
// from which pixel to before which one; `across` and `down` give the place on the
// screen of a side of a pixel.
window.outlineOf = function (rows, across, down) {
  "use strict";
  const sides = new Map(); // from a line of the image to the pixels above and below
  const flip = (line, x) => {
    if (!sides.has(line)) sides.set(line, new Set());
    const some = sides.get(line);
    // What two rows share is not a side.
    if (!some.delete(x)) some.add(x);
  };
  const parts = [];
  // The upright sides of the last rows that go on: from "x" to where it began.
  let open = new Map(), last = null;
  const close = (some, y) => { for (const [x, from] of some) parts.push(`M${across(x)} ${down(from)}V${down(y)}`); };
  const numbers = [...new Set(rows.map(([y]) => y))].sort((a, b) => a - b);
  for (const y of numbers) {
    const now = new Map();
    if (last !== null && last !== y - 1) {
      close(open, last + 1);
      open = new Map();
    }
    for (const [row, from, to] of rows) {
      if (row !== y) continue;
      for (const x of [from, to]) now.set(x, open.has(x) ? open.get(x) : y);
      for (let x = from; x < to; x++) {
        flip(y, x);
        flip(y + 1, x);
      }
    }
    close([...open].filter(([x]) => !now.has(x)), y);
    open = now;
    last = y;
  }
  if (last !== null) close(open, last + 1);
  for (const [line, some] of sides) {
    const all = [...some].sort((a, b) => a - b);
    all.forEach((x, i) => {
      if (all[i - 1] === x - 1) return;
      let end = i;
      while (all[end + 1] === all[end] + 1) end++;
      parts.push(`M${across(x)} ${down(line)}H${across(all[end] + 1)}`);
    });
  }
  return parts.join("");
};
