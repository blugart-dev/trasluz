// Measures a distance on the image, and says the value under the pointer.
//
// `$` finds an element of the panel by its name; `shown` gives the image on the screen, if any; `arrived`, whether it is the
// one that is wanted; `point`, where a pointer is, in pixels of the image.
window.imageRuler = function (viewer) {
  "use strict";
  const { $, shown, arrived, point } = viewer;
  const lang = document.documentElement.lang;
  const stage = $("stage"), canvas = $("picture"), ruler = $("ruler");
  const reading = $("distance"), value = $("value");
  let on = false;
  let line = null;          // { ends: [x1, y1, x2, y2] in pixels, mm: [height, width] of one }
  let outside = false;      // whether the last try began where there is no scale
  let fingertip = false;    // whether a finger covers what it points at

  // --- The scale. ---

  const scaled = (region) => region[4] > 0 && region[5] > 0;
  const measurable = () => {
    const image = shown();
    return Boolean(image) && (image.measurable || image.regions.some(scaled));
  };

  // What a pixel measures there, and up to where. A part of an ultrasound may
  // be over another one: with two scales in a place, nobody knows which it is.
  function scaleAt([x, y]) {
    const image = shown();
    if (image.measurable) {
      return { mm: [image.rowMm, image.colMm], box: [0, 0, image.width, image.height] };
    }
    const here = image.regions.filter(
      ([left, top, right, bottom]) => x >= left && x <= right && y >= top && y <= bottom);
    const same = (one) => one[4] === here[0][4] && one[5] === here[0][5];
    if (!here.length || !here.every((one) => scaled(one) && same(one))) return null;
    return { mm: here[0].slice(4), box: here[0].slice(0, 4) };
  }

  // Where the reading goes, for a line between two points of the stage: off the
  // line and next to it, always whole and in sight.
  function besideLine(x1, y1, x2, y2) {
    const size = [reading.offsetWidth, reading.offsetHeight];
    const room = [stage.clientWidth - size[0], stage.clientHeight - size[1]];
    const inside = (value, i) => Math.max(0, Math.min(room[i], value));
    const away = fingertip ? 44 : 14;
    const [top, bottom] = y1 < y2 ? [[x1, y1], [x2, y2]] : [[x2, y2], [x1, y1]];
    const middle = [(x1 + x2) / 2, (y1 + y2) / 2 - size[1] / 2];
    // As far from a leaning line, which comes closer to the corners of the text.
    const across = Math.abs(x2 - x1), down = Math.max(1, bottom[1] - top[1]);
    const aside = (away * Math.hypot(across, down) + across * size[1] / 2) / down;
    const above = [inside(top[0] - size[0] / 2, 0), top[1] - away - size[1]];
    const below = [inside(bottom[0] - size[0] / 2, 0), bottom[1] + away];
    const sides = [[middle[0] + aside, middle[1]], [middle[0] - aside - size[0], middle[1]]];
    // The hand is below what it draws. The side of a line lying down is far.
    const steep = down >= Math.max(across, size[1]);
    const places = steep ? [above, ...sides, below] : [above, below, ...sides];
    const fits = (place) => place.every((value, i) => value === inside(value, i));
    return (places.find(fits) || places[0]).map(inside);
  }

  function draw() {
    const image = shown(), can = measurable();
    $("measure").setAttribute("aria-pressed", String(on));
    $("cannot-measure").hidden = !(on && image && !can);
    $("outside-scale").hidden = !(on && can && outside);
    // It is over the image, where one would begin to measure.
    $("how-to-measure").hidden = !(on && can) || outside || Boolean(line);
    stage.classList.toggle("measuring", on && can);
    stage.classList.toggle("still", on && !can);
    ruler.classList.toggle("drawn", Boolean(line));
    if (!line) {
      reading.textContent = "";
      return;
    }
    const [x1, y1, x2, y2] = line.ends;
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    const across = (x) => box.left - around.left + x / image.width * box.width;
    const down = (y) => box.top - around.top + y / image.height * box.height;
    const ends = [across(x1), down(y1), across(x2), down(y2)];
    for (const part of ruler.children) {
      ["x1", "y1", "x2", "y2"].forEach((name, i) => part.setAttribute(name, ends[i]));
    }
    const mm = Math.hypot((x2 - x1) * line.mm[1], (y2 - y1) * line.mm[0]);
    const one = { minimumFractionDigits: 1, maximumFractionDigits: 1 };
    reading.textContent = "≈ " + mm.toLocaleString(lang, one) + " mm";
    const [left, top] = besideLine(...ends);
    Object.assign(reading.style, { left: left + "px", top: top + "px" });
  }

  function clear() {
    line = null;
    outside = false;
    draw();
  }

  $("measure").addEventListener("click", () => {
    on = !on;
    clear();
  });

  // --- The value under the pointer. ---

  let pointer = null;       // where it is in the window

  function tell() {
    const image = shown();
    const box = canvas.getBoundingClientRect();
    const part = pointer && [(pointer.x - box.left) / box.width, (pointer.y - box.top) / box.height];
    const over = part && part.every((one) => one >= 0 && one < 1);
    if (!image || image.color || !arrived() || !over) {
      value.textContent = "";
      return;
    }
    const row = Math.floor(part[1] * image.height), col = Math.floor(part[0] * image.width);
    const raw = image.samples[row * image.width + col];
    const stored = image.signed && raw > 32767 ? raw - 65536 : raw;
    const real = stored * image.slope + image.intercept;
    const small = Math.abs(real) < 100 && !Number.isInteger(image.slope);
    const digits = image.unit === "HU" ? 0 : image.unit === "SUVbw" || small ? 2 : 0;
    // Of a reduced image it is the mean of some.
    const text = (image.reduced ? "≈ " : "") + real.toLocaleString(lang, { maximumFractionDigits: digits });
    value.textContent = image.unit ? text + " " + image.unit : text;
  }
  for (const type of ["pointerdown", "pointermove"]) {
    stage.addEventListener(type, (event) => {
      pointer = { x: event.clientX, y: event.clientY };
      tell();
    });
  }
  stage.addEventListener("pointerleave", () => {
    pointer = null;
    tell();
  });

  return {
    draw,
    clear,
    tell,
    get on() { return on; },
    // What the hand holds from here, or nothing if there it cannot be measured.
    hold(event) {
      if (!measurable()) return null;
      const start = point(event), scale = scaleAt(start);
      outside = !scale;
      fingertip = event.pointerType === "touch";
      draw();
      return scale && { what: "measure", start, scale, before: line, x: event.clientX, y: event.clientY, moved: false };
    },
    drag(from, event) {
      // A click is not a distance, and does not take away the one there is.
      from.moved = from.moved || Math.hypot(event.clientX - from.x, event.clientY - from.y) >= 3;
      if (!from.moved) return;
      const { mm, box } = from.scale;
      const end = point(event).map((one, i) => Math.max(box[i], Math.min(box[i + 2], one)));
      const there = scaleAt(end);
      if (!there || there.mm[0] !== mm[0] || there.mm[1] !== mm[1]) return;
      line = { ends: [...from.start, ...end], mm };
      draw();
    },
    // It was not wanted.
    undo(from) {
      line = from.before;
    },
  };
};
