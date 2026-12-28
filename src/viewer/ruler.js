// Measures on the image: distances, angles, areas and, of a PET, volumes. And says
// the value under the pointer.
//
// `$` finds an element of the panel by its name; `shown` gives the image on the
// screen, if any, and `name` its name if it is the one that is wanted;
// `measures` has those of each image; `point`, where a pointer is, in pixels of
// the image; `changed` is told when another tool is chosen; `over` gives the value
// of the PET that is over a pixel, if there is one; and `volumes` has what those
// of a PET need besides.
window.imageRuler = function (viewer) {
  "use strict";
  const { $, shown, name, measures, point, changed, over: petAt } = viewer;
  const stage = $("stage"), canvas = $("picture"), ruler = $("ruler");
  const readings = $("readings"), list = $("list"), value = $("value");
  const reader = window.measureReader(list.dataset);
  // The tools, with the hint of how to use each one.
  const HINTS = {
    measure: "how-to-measure", angle: "how-to-angle", ellipse: "how-to-area", rectangle: "how-to-area",
    volume: "how-to-volume",
  };
  // What is said over the image of what stops them, or of what comes next.
  const STOPS = ["second-line", "cannot-measure", "no-areas", "outside-scale", "no-volume"];
  const volumes = window.petVolumes({ $, shown, name, store: measures.volumes, roomFor, ...viewer.volumes });
  let tool = null;
  let drawing = null;       // what the hand is drawing
  let first = null;         // the first line of an angle that has no second one
  let outside = false;      // whether the last try began or went where there is no scale
  let fingertip = false;    // whether a finger covers what it points at

  // How near the hand has to be to take hold of a ball, in the screen.
  const reach = (event) => (event.pointerType === "touch" ? 22 : 7);
  // What it would take there, or null.
  const held = (event) => (tool === "volume" && shown() && !whyNot(tool) && volumes.ready
    ? volumes.grab(point(event), reach(event)) : null);

  const isArea = (kind) => kind === "ellipse" || kind === "rectangle";
  const has = () => (shown() && name() ? measures.of(name()) : []);

  // --- The scale. ---

  const scaled = (region) => region[4] > 0 && region[5] > 0;

  // Why nothing can be measured with a tool in this image, as the hint of it.
  function whyNot(kind) {
    const image = shown();
    if (kind === "volume") return volumes.here ? null : "no-volume";
    if (isArea(kind)) {
      if (!image.areas) return "no-areas";
      // Of values without a scale something can be said, and of colours not.
      if (!image.regions.length && !image.color) return null;
    }
    return image.measurable || image.regions.some(scaled) ? null : "cannot-measure";
  }

  // What a pixel measures there, and up to where. A part of an ultrasound may
  // be over another one: with two scales in a place, nobody knows which it is.
  function scaleAt([x, y], kind) {
    const image = shown(), all = [0, 0, image.width, image.height];
    if (image.measurable) return { mm: [image.rowMm, image.colMm], box: all };
    if (!image.regions.length) return isArea(kind) && !image.color ? { mm: null, box: all } : null;
    const here = image.regions.filter(
      ([left, top, right, bottom]) => x >= left && x <= right && y >= top && y <= bottom);
    const same = (one) => one[4] === here[0][4] && one[5] === here[0][5];
    if (!here.length || !here.every((one) => scaled(one) && same(one))) return null;
    return { mm: here[0].slice(4), box: here[0].slice(0, 4) };
  }

  const alike = (a, b) => Boolean(a && b) && a[0] === b[0] && a[1] === b[1];

  // Whether no part with another scale is inside, not even a corner of it.
  function whole([x1, y1, x2, y2], mm) {
    return shown().regions.every((region) => alike(region.slice(4), mm)
      || region[0] >= Math.max(x1, x2) || region[2] <= Math.min(x1, x2)
      || region[1] >= Math.max(y1, y2) || region[3] <= Math.min(y1, y2));
  }

  // Whether all of it is where the scale of its beginning is, and not only its
  // ends: with a part of another one in between, nobody knows how long it is.
  function within(ends, { mm, box }) {
    const [x1, y1, x2, y2] = ends;
    if (x2 < box[0] || x2 > box[2] || y2 < box[1] || y2 > box[3]) return false;
    if (isArea(tool)) return !mm || whole(ends, mm);
    if (!shown().regions.length) return true;
    const steps = Math.ceil(Math.hypot(x2 - x1, y2 - y1));
    for (let i = 1; i <= steps; i++) {
      const there = scaleAt([x1 + (x2 - x1) * i / steps, y1 + (y2 - y1) * i / steps], tool);
      if (!there || !alike(there.mm, mm)) return false;
    }
    return true;
  }

  // What a measurement says, if it does in this image. Nothing while the hand is
  // where it cannot be.
  function read(one) {
    if (one.lost) return null;
    const scale = whyNot(one.kind) ? null : scaleAt(one.ends, one.kind);
    return scale && reader.read(one, shown(), scale.mm);
  }

  // --- Drawing. ---

  // Where a reading goes, for a line between two points of the stage: off the
  // line and next to it. All of them in sight, the best ones first.
  function besideLine([x1, y1, x2, y2], size, inside) {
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
    return steep ? [above, ...sides, below] : [above, below, ...sides];
  }

  function besideArea([x1, y1, x2, y2], size, inside) {
    const away = fingertip ? 44 : 8;
    const [left, right] = [Math.min(x1, x2), Math.max(x1, x2)];
    const [top, bottom] = [Math.min(y1, y2), Math.max(y1, y2)];
    const across = inside((left + right - size[0]) / 2, 0), down = inside((top + bottom - size[1]) / 2, 1);
    return [[across, top - away - size[1]], [right + away, down], [left - away - size[0], down], [across, bottom + away]];
  }

  // Where these are, in points of the stage: [left, top, right, bottom].
  function boxes(ids) {
    const around = stage.getBoundingClientRect();
    return ids.map((id) => $(id).getBoundingClientRect()).filter(({ width }) => width)
      .map(({ left, top, width, height }) => [left - around.left, top - around.top, left - around.left + width, top - around.top + height]);
  }
  const letters = () => boxes(["side-left", "side-right", "side-top", "side-bottom"]);
  const apart = (a, b) => a[2] <= b[0] || b[2] <= a[0] || a[3] <= b[1] || b[3] <= a[1];

  // The first of some places, of something of this size, where it is over none of
  // `taken` nor over a letter of the sides. If there is none, at least not over a letter.
  function roomFor(places, [width, height], taken) {
    const sides = letters();
    const free = (others) => ([left, top]) => others.every((one) => apart(one, [left, top, left + width, top + height]));
    return places.find(free([...taken, ...sides])) || places.find(free(sides)) || places[0];
  }

  // Next to what it is of and, if there is where, not over another reading, nor over
  // what is said in the corners.
  function put(reading, one, ends, taken) {
    const size = [reading.offsetWidth, reading.offsetHeight];
    const room = [stage.clientWidth - size[0], stage.clientHeight - size[1]];
    const inside = (value, i) => Math.max(0, Math.min(room[i], value));
    const [x, y] = ends, far = Math.hypot(ends[2] - x, ends[3] - y);
    // Outside of a ball, and not next to its radius.
    const places = one.kind === "volume" ? besideArea([x - far, y - far, x + far, y + far], size, inside)
      : (isArea(one.kind) ? besideArea : besideLine)(ends, size, inside);
    const fits = places.filter((place) => place.every((value, i) => value === inside(value, i)));
    const near = fits.length ? fits : [places[0].map(inside)];
    // Otherwise, as near as there is room around what is there.
    const corners = boxes(["plane", "shade", "scale", "position", "gap", ...STOPS]);
    const away = ([left, top]) => Math.hypot(left - near[0][0], top - near[0][1]);
    const around = [...taken, ...corners, ...letters()].flatMap(([left, top, right, bottom]) => [
      [near[0][0], top - size[1]], [near[0][0], bottom], [left - size[0], near[0][1]], [right, near[0][1]],
      [left, top - size[1]], [left, bottom],
    ]).map((place) => place.map(inside)).sort((a, b) => away(a) - away(b));
    const [left, top] = roomFor([...near, ...around], size, [...taken, ...corners]);
    Object.assign(reading.style, { left: left + "px", top: top + "px" });
    taken.push([left, top, left + size[0], top + size[1]]);
  }

  function outline(kind, [x1, y1, x2, y2]) {
    if (kind === "volume") {
      // With its radius, which is what the hand draws.
      const far = Math.hypot(x2 - x1, y2 - y1);
      return `${window.ovalOf(x1, y1, far, far)}M${x1} ${y1}L${x2} ${y2}`;
    }
    if (kind === "rectangle") return `M${x1} ${y1}H${x2}V${y2}H${x1}Z`;
    if (kind !== "ellipse") return `M${x1} ${y1}L${x2} ${y2}`;
    return window.ovalOf((x1 + x2) / 2, (y1 + y2) / 2, Math.abs(x2 - x1) / 2, Math.abs(y2 - y1) / 2);
  }

  // The children of `parent`, as many as `count`: those that there were stay.
  function children(parent, count, make) {
    const some = [...parent.children];
    if (some.length === count) return some;
    const now = Array.from({ length: count }, (_, i) => some[i] || make());
    parent.replaceChildren(...now);
    return now;
  }
  const write = (element, text) => { if (element.textContent !== text) element.textContent = text; };

  function drawAll(shapes) {
    const image = shown();
    const drawn = shapes.length || first;
    ruler.classList.toggle("drawn", Boolean(drawn));
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    const seen = (ends) => ends.map((end, i) => (i % 2
      ? box.top - around.top + end / image.height * box.height
      : box.left - around.left + end / image.width * box.width));
    const paths = shapes.flatMap(({ one }) => [one.ends, ...(one.other ? [one.other] : [])]
      .map((ends) => outline(one.kind, seen(ends))));
    if (first && !(drawing && drawing.other)) paths.unshift(outline("angle", seen(first.ends)));
    for (const part of ruler.children) part.setAttribute("d", paths.join(""));
    const said = shapes.filter(({ says }) => says), taken = [];
    children(readings, said.length, () => document.createElement("p")).forEach((reading, i) => {
      const { one, says } = said[i];
      write(reading, says.short);
      reading.setAttribute("data-number", i + 1);
      put(reading, one, seen(one.other || one.ends), taken);
    });
  }

  // All that there is of this image, with everything that is known of it.
  function tellAll(shapes) {
    const some = shapes.filter(({ says, one }) => says && one !== drawing);
    $("measures").hidden = !some.length;
    children(list, some.length, () => {
      const item = document.createElement("li"), forget = document.createElement("button");
      forget.setAttribute("type", "button");
      forget.setAttribute("aria-label", list.dataset.erase);
      forget.setAttribute("title", list.dataset.erase);
      forget.textContent = "×";
      forget.addEventListener("click", () => {
        measures.remove(name(), has()[[...list.children].indexOf(item)]);
      });
      item.replaceChildren(document.createElement("span"), forget);
      return item;
    }).forEach((item, i) => write(item.children[0], some[i].says.long));
  }

  function draw() {
    const image = shown(), why = tool && image ? whyNot(tool) : null, can = Boolean(tool && image) && !why;
    const all = [...has(), ...(drawing ? [drawing] : [])];
    const shapes = image ? all.map((one) => ({ one, says: read(one) })) : [];
    for (const id of Object.keys(HINTS)) $(id).setAttribute("aria-pressed", String(id === tool));
    // How to do it is said until it is done, next to the tools. While the hand draws
    // that does not change: with it would change the room for the image.
    const done = tool === "volume" ? volumes.some
      : shapes.some(({ one, says }) => says && one !== drawing && HINTS[one.kind] === HINTS[tool]);
    const how = can && !done && !first ? HINTS[tool] : null;
    // And what stops it, over the image, where one looks.
    const hint = !can ? why : outside ? "outside-scale" : first && !drawing ? "second-line" : null;
    for (const id of new Set(Object.values(HINTS))) $(id).hidden = id !== how;
    for (const id of STOPS) $(id).hidden = id !== hint;
    stage.classList.toggle("measuring", can);
    stage.classList.toggle("still", Boolean(tool) && !can);
    drawAll(shapes.filter(({ one, says }) => says || one === drawing));
    tellAll(shapes);
    $("volume").hidden = !volumes.offered && tool !== "volume";
    // Nothing of the rest changes while the hand draws.
    if (!drawing || drawing.held) volumes.draw({ held: drawing && drawing.held.ball, handles: tool === "volume" });
    if (tool !== "volume") stage.classList.remove("moves", "sizes");
  }

  // What was half done is not wanted any more.
  function clear() {
    drawing = first = null;
    outside = false;
    draw();
  }

  for (const id of Object.keys(HINTS)) {
    $(id).addEventListener("click", () => {
      tool = tool === id ? null : id;
      clear();
      changed();
    });
  }
  $("erase").addEventListener("click", () => { if (name()) measures.erase(name()); });

  // --- The value under the pointer. ---

  let pointer = null;       // where it is in the window

  function tell() {
    const image = shown();
    const box = canvas.getBoundingClientRect();
    const part = pointer && [(pointer.x - box.left) / box.width, (pointer.y - box.top) / box.height];
    const over = part && part.every((one) => one >= 0 && one < 1);
    if (!image || image.color || !name() || !over) {
      value.textContent = "";
      return;
    }
    const pixel = Math.floor(part[1] * image.height) * image.width + Math.floor(part[0] * image.width);
    if (image.empty && image.empty[pixel]) {
      value.textContent = "";
      return;
    }
    const pet = petAt(pixel);
    const lines = [reader.value(image, window.realValue(image, image.samples[pixel]))];
    if (pet) lines.push(value.dataset.pet + " " + reader.value(pet.image, pet.value));
    value.textContent = lines.join("\n");
  }
  for (const type of ["pointerdown", "pointermove"]) {
    stage.addEventListener(type, (event) => {
      pointer = { x: event.clientX, y: event.clientY };
      tell();
      if (drawing) return;
      const its = held(event);
      for (const [name, how] of [["moves", "move"], ["sizes", "size"]]) stage.classList.toggle(name, Boolean(its) && its.how === how);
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
    get on() { return tool !== null; },
    get tool() { return tool; },
    // That of another panel is for this one too.
    set tool(other) {
      if (other === tool) return;
      tool = other;
      clear();
    },
    get outside() { return outside; },
    // What the hand holds from here, or nothing if there it cannot be measured.
    hold(event) {
      if (!shown() || whyNot(tool)) return null;
      const start = point(event);
      if (tool === "volume" && !volumes.ready) return null;
      const its = held(event);
      if (its) {
        outside = false;
        fingertip = event.pointerType === "touch";
        return { what: "measure", its, x: event.clientX, y: event.clientY, moved: false };
      }
      let scale = scaleAt(start, tool);
      // The two lines of an angle are in the same place of the body.
      if (scale && first && !alike(scale.mm, scaleAt(first.ends, "angle").mm)) scale = null;
      outside = !scale;
      fingertip = event.pointerType === "touch";
      draw();
      return scale && { what: "measure", start, scale, x: event.clientX, y: event.clientY, moved: false };
    },
    drag(from, event) {
      // A click measures nothing.
      from.moved = from.moved || Math.hypot(event.clientX - from.x, event.clientY - from.y) >= 3;
      if (!from.moved) return;
      if (from.its) {
        drawing = { kind: tool, held: from.its, ...volumes.pull(from.its, point(event)) };
        draw();
        return;
      }
      // It goes where the hand does. A shorter one would have a number that nobody
      // asked for.
      const ends = [...from.start, ...point(event)];
      const lost = outside = !within(ends, from.scale);
      drawing = first ? { kind: tool, ends: first.ends, other: ends } : { kind: tool, ends };
      if (lost) drawing.lost = true;
      draw();
    },
    // The hand is lifted: it stays, if it can be.
    drop() {
      const one = drawing;
      drawing = null;
      if (!one || one.lost) return;
      if (one.held) {
        volumes.change(one.held.ball, one.next);
        return;
      }
      if (tool === "angle" && !one.other) {
        first = one;
      } else {
        first = null;
        if (tool === "volume") volumes.add(one.ends, shown());
        else if (read(one)) measures.add(name(), one);
      }
    },
    // It was not wanted.
    undo() {
      drawing = null;
      outside = false;
    },
  };
};
