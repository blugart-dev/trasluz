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

// The pixels of an image that are over what is counted of a ball of a PET, by rows as
// in `outlineOf`: those whose middle is in one of its voxels. `said` is what the
// program says of the ball, `slices` where those of the PET are, and `here` where the
// image is.
window.rowsOver = function (said, slices, here, image, ball) {
  "use strict";
  const { drawn, voxel } = said, { height, parts } = window.planeMath;
  // A voxel that is counted goes out of the ball by half of it at the most.
  const reach = ball.radius + Math.hypot(...voxel) / 2;
  if (Math.abs(height(here, ball.center)) > reach) return null;
  const [u, v] = parts(here, ball.center);
  const range = (middle, mm, count) => [Math.max(0, Math.floor(middle - reach / mm)), Math.min(count, Math.ceil(middle + reach / mm))];
  const [left, right] = range(u * image.width, image.colMm, image.width);
  const [top, bottom] = range(v * image.height, image.rowMm, image.height);

  // The slices with something, from one side to the other. All of them lie alike, so
  // the middle of each pixel is as far along each side as those before it.
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const counted = Object.keys(drawn[""]).map((at) => {
    const rows = new Map();
    for (const [y, from, to] of drawn[""][at]) rows.set(y, [...(rows.get(y) || []), [from, to]]);
    return { plane: slices[at], rows };
  });
  if (!counted.length || counted.some(({ plane }) => !plane)) return null;
  const [{ plane: first }] = counted;
  const unit = (side) => side.map((one) => one / Math.hypot(...side));
  const ways = [[unit(first.across), voxel[0]], [unit(first.down), voxel[1]], [first.normal, voxel[2]]]
    .map(([way, mm]) => way.map((one) => one / mm));
  const starts = counted.map(({ plane }) => ways.map((way) => dot(way, plane.corner)));
  const all = [];
  for (let y = top; y < bottom; y++) {
    let from = null;
    for (let x = left; x <= right; x++) {
      const [a, b] = [(x + 0.5) / image.width, (y + 0.5) / image.height];
      const place = here.corner.map((one, i) => one + a * here.across[i] + b * here.down[i]);
      const [col, row, high] = ways.map((way) => dot(way, place));
      const at = x < right ? starts.findIndex((start) => high - start[2] >= -0.5 && high - start[2] < 0.5) : -1;
      const runs = at >= 0 && counted[at].rows.get(Math.floor(row - starts[at][1]));
      const spot = at >= 0 && Math.floor(col - starts[at][0]);
      const inside = Boolean(runs) && runs.some(([one, before]) => one <= spot && spot < before);
      if (inside && from === null) from = x;
      if (!inside && from !== null) {
        all.push([y, from, x]);
        from = null;
      }
    }
  }
  return all.length ? all : null;
};
