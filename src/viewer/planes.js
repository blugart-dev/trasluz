// Where the images are in the body, and what follows from it: which one of a
// series is nearest to one of another, and where two go through each other.
//
// A plane is a corner of an image, `across` and `down`, which go from it to the
// ends of its rows and of its columns, `normal`, one mm straight out of it, and
// `frame`, the number of the point that all that is told from, or null.

// The planes of each series. `arrived` is told when there are more.
window.planeStore = function (arrived) {
  "use strict";
  const known = new Map(); // from a number of series to its planes
  // The slices of a series, or its cuts.
  const PLACED = /^\d+(-(sag|cor|tra))?$/;

  const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
  function plane(numbers) {
    if (!numbers) return null;
    const [across, down] = [numbers.slice(3, 6), numbers.slice(6, 9)];
    const normal = cross(across, down), size = Math.hypot(...normal);
    return { corner: numbers.slice(0, 3), across, down, normal: normal.map((one) => one / size), frame: numbers[9] };
  }

  async function ask(series) {
    known.set(series, undefined);
    try {
      const answer = await fetch("p/" + series);
      const text = new TextDecoder().decode(await answer.arrayBuffer());
      known.set(series, answer.ok ? JSON.parse(text).map(plane) : []);
    } catch (error) {
      // It is asked for again when somebody needs it.
      known.delete(series);
      return;
    }
    arrived();
  }

  // Undefined while they are not known. All of a body at once has no place: the
  // program is not asked for it.
  function of(series) {
    if (!PLACED.test(series)) return [];
    if (!known.has(series)) ask(series);
    return known.get(series);
  }
  return {
    of,
    // That of an image by its name, "series/image".
    at(name) {
      const [series, index] = name.split("/");
      const some = of(series);
      return some && some[index] || null;
    },
  };
};

window.planeMath = (function () {
  "use strict";
  const dot = (a, b) => a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
  const from = (a, b) => [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
  // How far a point is from a plane, in mm, with its side.
  const height = (plane, point) => dot(plane.normal, from(plane.corner, point));
  const spot = (plane, u, v) => plane.corner.map((one, i) => one + u * plane.across[i] + v * plane.down[i]);
  // Between two planes, from 0 to 90 degrees, whichever side they are seen from.
  const angle = (a, b) => Math.acos(Math.min(1, Math.abs(dot(a.normal, b.normal)))) * 180 / Math.PI;
  // How far the middle of an image is from a plane, with its side.
  const away = (plane, other) => height(plane, spot(other, 0.5, 0.5));

  // Of several distances, the smallest, and of the same ones the nearest to `now`.
  // There may be many images in one place: of other moments, or of other kinds.
  function smallest(distances, now) {
    let best = 0;
    distances.forEach((mm, i) => {
      const less = Math.abs(mm) - Math.abs(distances[best]);
      const nearer = Math.abs(i - now) < Math.abs(best - now);
      if (less < -1e-3 || less <= 1e-3 && nearer) best = i;
    });
    return { index: best, mm: Math.abs(distances[best]) };
  }

  return {
    angle,
    height,
    // A point of an image, from parts of its width and its height.
    spot,
    // And the other way: the parts of an image at which a point is.
    parts(plane, point) {
      const way = from(plane.corner, point);
      return [plane.across, plane.down].map((side) => dot(way, side) / dot(side, side));
    },
    // Which one of a stack goes nearest to a point.
    through: (planes, point, now) => smallest(planes.map((plane) => height(plane, point)), now).index,
    // Which of `others` goes nearest to the middle of an image.
    nearest: (plane, others, now) => smallest(others.map((other) => away(other, plane)), now),
    // How far the slices of a stack are from one of them.
    distances: (planes, one) => planes.map((plane) => dot(one.normal, from(one.corner, plane.corner))),
    smallest,
    // Whether they lie one over another.
    stack: (planes) => planes.length > 0 && planes.every((plane) => plane && angle(plane, planes[0]) < 1),
    // The usual distance between two slices.
    step(planes) {
      const places = planes.map((plane) => dot(planes[0].normal, from(planes[0].corner, plane.corner))).sort((a, b) => a - b);
      const steps = places.slice(1).map((one, i) => one - places[i]).filter((mm) => mm > 1e-3).sort((a, b) => a - b);
      return steps.length ? steps[Math.floor(steps.length / 2)] : 0;
    },
    // Where the image of `other` goes through the one of `mine`: two points, as
    // parts of its width and its height. Null if it does not, or if they are
    // so alike that it would say nothing.
    crossing(mine, other, least) {
      if (angle(mine, other) < least) return null;
      const [a, b] = [dot(other.normal, mine.across), dot(other.normal, mine.down)];
      const c = dot(other.normal, from(mine.corner, other.corner));
      // The line a u + b v = c, from one side of the image to the opposite one.
      const at = Math.abs(a) > Math.abs(b) ? (t) => [(c - b * t) / a, t] : (t) => [t, (c - a * t) / b];
      const parts = (t) => {
        const there = at(t), way = from(other.corner, spot(mine, ...there));
        const of = (side) => dot(way, side) / dot(side, side);
        return [...there, of(other.across), of(other.down)];
      };
      // And of it, only what is inside both images.
      let [first, last] = [0, 1];
      const [begin, end] = [parts(0), parts(1)];
      for (const [i, start] of begin.entries()) {
        const slope = end[i] - start;
        if (Math.abs(slope) < 1e-12) {
          if (start < 0 || start > 1) return null;
          continue;
        }
        const ends = [-start / slope, (1 - start) / slope].sort((x, y) => x - y);
        first = Math.max(first, ends[0]);
        last = Math.min(last, ends[1]);
      }
      return first < last ? [...at(first), ...at(last)] : null;
    },
  };
})();
