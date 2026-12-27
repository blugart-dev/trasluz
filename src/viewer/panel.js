// One image on the screen, and all that is of it: the series it is of, the way
// to go through them, the zoom, and the tools. The page may have two.
//
// Its elements have their name in the page with `suffix`. `loader` gets the
// images, `measures` has the measurements of each one, and `page` is what it needs
// of the rest: it is told when another series is `chosen`, when the panel is `used`
// or has `moved` by hand, when another image is `seen`, and when its `settings` have
// `changed`; `bars` says why this series must not be shown here, if so; `crossings`,
// where the other images go through this one; `crosses`, if dragging takes them to
// a point, which `take` is told; and `volumes`, what those of a PET need. With another image next to it, `scale` is
// how large both are, `most` how much they can be enlarged, and `framed` is told
// when this one is enlarged or moved.
window.imagePanel = function (given) {
  "use strict";
  const { suffix, loader, measures, page } = given;
  const $ = (id) => document.getElementById(id + suffix);
  const lang = document.documentElement.lang;
  const stage = $("stage"), canvas = $("picture");
  const sides = [$("side-left"), $("side-right"), $("side-top"), $("side-bottom")];
  const series = $("series"), slider = $("slice");
  // How many images are fetched before they are asked for.
  const AHEAD = 6;

  let count = 0;          // images of the series
  let at = 0;             // the one that is wanted
  let step = 1;           // where the person is going
  let current = null;     // "series/image" of what the screen says, once it is there
  let shown = null;       // the image that is drawn, if it could be read
  let zoom = 1;           // times larger than what shows all of it
  let center = [0.5, 0.5]; // what is in the middle, as parts of the image
  let gaps = [];          // [image before which some are missing, what is said]
  let views = [];         // names of the images, if they are not slices
  // Of the images of a group, one of each series: [number of the series, whose
  // it is, whether it has the windows of a CT, what it is and from when].
  let parts = [];
  let barred = null;      // why this series is not shown, if so
  let tap = null;         // where a click began, until it is something else
  let led = 0;            // 1 if the last click led to a slice, 2 in the next one

  // A button without effect says so, and keeps the focus: some browsers send the
  // keys of a disabled one nowhere.
  function enable(id, yes) {
    $(id).setAttribute("aria-disabled", String(!yes));
  }

  // --- Which images are wanted. ---

  // Asked for since the last move. Each one only once: large images push each
  // other out, and it would never end.
  const asked = new Set();

  const key = (index) => (parts.length ? parts[index][0] + "/0" : series.value + "/" + index);

  function next() {
    // A clip that is played needs all that come, and there are more than can be
    // kept in the largest ones.
    const clip = player.clip();
    const room = shown ? loader.room(shown) : AHEAD;
    const ahead = clip ? Math.max(1, Math.min(clip.length - 1, room)) : AHEAD;
    for (let away = 0; away <= ahead; away++) {
      const index = clip
        ? clip.start + (at - clip.start + away) % clip.length
        : at + away * step;
      if (index < 0 || index >= count) continue;
      const image = key(index);
      for (const name of [image === current ? null : image, fusion.over(image)]) {
        if (name && !loader.has(name) && !asked.has(name)) return { name, away };
      }
    }
    return null;
  }

  const wants = {
    next,
    asks: (name) => asked.add(name),
    lost: (name) => asked.delete(name),
    arrived(name) {
      if (count && current === null && name === key(at)) show();
      if (current && name === fusion.over(current)) {
        fusion.tell();
        draw();
        tell();
      }
    },
  };
  loader.add(wants);

  // --- Drawing. ---

  function draw() {
    if (!shown) return;
    const { low, width, flipped } = grey.look();
    const { samples, color, empty } = shown;
    const levels = new Uint8ClampedArray(color ? 256 : 65536);
    for (let raw = 0; raw < levels.length; raw++) {
      const value = color ? raw : window.realValue(shown, raw);
      const level = (value - low) / width * 255;
      levels[raw] = flipped ? 255 - level : level;
    }
    canvas.width = shown.width;
    canvas.height = shown.height;
    const context = canvas.getContext("2d");
    const pixels = context.createImageData(shown.width, shown.height);
    const out = pixels.data;
    for (let i = 0, from = 0; i < out.length; i += 4) {
      out[i] = levels[samples[from]];
      if (color) from++;
      out[i + 1] = levels[samples[from]];
      if (color) from++;
      out[i + 2] = levels[samples[from++]];
      out[i + 3] = 255;
    }
    // Nothing is seen where there is nothing.
    if (empty) empty.forEach((yes, i) => { if (yes) out[4 * i + 3] = 0; });
    fusion.paint(out, empty);
    context.putImageData(pixels, 0, 0);
    grey.tell();
    fit();
  }

  // Towards where each side is, if the image says it.
  function tellSides() {
    sides.forEach((side, i) => { side.textContent = shown && shown.sides ? shown.sides[i] : ""; });
  }

  // Where the slice is and how thick, while the image is that of the number.
  function tellPosition() {
    const mm = (value) => value.toLocaleString(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " mm";
    const image = current === null ? null : shown, lines = [], place = $("position");
    if (image && image.position) lines.push([image.position[0], mm(image.position[1])].filter(Boolean).join(" "));
    if (image && image.thickness) {
      const thick = image.thickness.toLocaleString(lang, { maximumFractionDigits: 2 }) + " mm";
      lines.push(place.dataset.thickness.replace("[mm]", thick));
    }
    if (image && image.spacing) {
      const every = image.spacing.toLocaleString(lang, { maximumFractionDigits: 2 }) + " mm";
      lines.push(place.dataset.spacing.replace("[mm]", every));
    }
    place.textContent = lines.join("\n");
  }

  // Its proportions are those inside the patient.
  const extent = () => [shown.width * shown.colMm, shown.height * shown.rowMm];

  // Pixels of the screen for each mm, as large as it fits.
  function fits() {
    const [width, height] = extent();
    return Math.min(stage.clientWidth / width, stage.clientHeight / height);
  }

  // Its size without zoom.
  function whole() {
    const scale = page.scale() || fits();
    return extent().map((side) => side * scale);
  }

  function fit() {
    const room = [stage.clientWidth, stage.clientHeight];
    // Without room, the page is hidden: there is no place to work out.
    if (!shown || !room[0] || !room[1]) return;
    const size = whole().map((side) => side * zoom);
    // No empty space on a side while there is image left on the other.
    center = center.map((part, i) => {
      const half = Math.min(0.5, room[i] / 2 / size[i]);
      return Math.max(half, Math.min(1 - half, part));
    });
    const [left, top] = center.map((part, i) => room[i] / 2 - part * size[i]);
    for (const { style } of [canvas, $("missing"), $("no-pet")]) {
      Object.assign(style, {
        width: size[0] + "px", height: size[1] + "px", left: left + "px", top: top + "px",
      });
    }
    const larger = zoom > 1;
    stage.classList.toggle("zoomed", larger);
    $("zoom").textContent = "×" + zoom.toLocaleString(lang, { maximumFractionDigits: 1 });
    enable("whole", larger);
    enable("zoom-out", larger);
    enable("zoom-in", zoom < largest());
    ruler.draw();
    tell();
    cross();
  }

  // What depends on whether the image is there.
  function tell() {
    ruler.tell();
    saver.tell();
  }

  // Where the images of the other panels go through this one.
  function cross() {
    const all = shown ? page.crossings(self) : [], lines = $("crossing");
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    const path = all.map((ends) => {
      const [x1, x2] = [ends[0], ends[2]].map((part) => box.left - around.left + part * box.width);
      const [y1, y2] = [ends[1], ends[3]].map((part) => box.top - around.top + part * box.height);
      return `M${x1} ${y1}L${x2} ${y2}`;
    }).join("");
    for (const part of lines.children) part.setAttribute("d", path);
    lines.classList.toggle("drawn", Boolean(path));
    $("about-crossing").hidden = !path;
  }

  // Stripes where a slice is missing: it is not that there is nothing there.
  const tellMissing = () => window.putBands($("missing"), shown ? shown.missing : [], shown);

  // --- Zoom. ---

  // Until each pixel of the image is seen well.
  const most = () => 4 * shown.width / whole()[0];
  const largest = () => Math.max(8, page.most() || most());

  // As a person wants it.
  function frame(wanted, middle) {
    const before = center;
    zoom = wanted;
    center = middle;
    fit();
    page.framed(self, before);
  }

  // What part of the image is under a point of the screen.
  function under(x, y) {
    const box = canvas.getBoundingClientRect();
    return [(x - box.left) / box.width, (y - box.top) / box.height];
  }

  // Puts that part of the image under that point, this much larger.
  function place(part, x, y, wanted) {
    // Back by the same steps, give or take the rounding.
    const now = wanted < 1.001 ? 1 : Math.min(largest(), wanted);
    const around = stage.getBoundingClientRect(), size = whole();
    const room = [stage.clientWidth, stage.clientHeight];
    const from = [x - around.left, y - around.top];
    frame(now, part.map((one, i) => one + (room[i] / 2 - from[i]) / (size[i] * now)));
  }

  function zoomAt(x, y, times) {
    if (shown) place(under(x, y), x, y, zoom * times);
  }

  function zoomInMiddle(times) {
    const around = stage.getBoundingClientRect();
    zoomAt(around.left + stage.clientWidth / 2, around.top + stage.clientHeight / 2, times);
  }

  // An eighth of what is seen, to each side.
  function move(across, down) {
    const size = whole();
    frame(zoom, [
      center[0] + across * stage.clientWidth / 8 / (size[0] * zoom),
      center[1] + down * stage.clientHeight / 8 / (size[1] * zoom),
    ]);
  }

  const seeWhole = () => { if (shown) frame(1, center); };

  $("zoom-in").addEventListener("click", () => zoomInMiddle(1.5));
  $("zoom-out").addEventListener("click", () => zoomInMiddle(1 / 1.5));
  $("whole").addEventListener("click", seeWhole);
  stage.addEventListener("dblclick", (event) => {
    if (ruler.on || led) return;
    if (zoom > 1) seeWhole();
    else zoomAt(event.clientX, event.clientY, 2.5);
  });

  function show() {
    const image = loader.image(key(at));
    $("unreadable").hidden = image !== null;
    $("loading").hidden = true;
    canvas.classList.toggle("absent", !image);
    canvas.classList.remove("late");
    current = key(at);
    shown = image;
    ruler.clear();
    tellSides();
    tellPosition();
    tellMissing();
    if (image) {
      const alike = "alike" in series.selectedOptions[0].dataset;
      grey.use(image, alike);
      loader.use(current, image);
      draw();
    }
    fusion.tell();
    tell();
    page.seen();
  }

  // --- Moving. ---

  // Where the person was in each series, for when they come back from the
  // report. Only while the tab is open, and some browsers do not allow it.
  const spot = () => "image of " + series.value + suffix;

  function remember() {
    try {
      sessionStorage.setItem(spot(), at + 1);
    } catch (error) {
      // It will start where it always does.
    }
  }

  function remembered() {
    try {
      return Number(sessionStorage.getItem(spot())) - 1;
    } catch (error) {
      return -1;
    }
  }

  // Who goes to another image does not want it to go away.
  function go(to) {
    player.stop();
    see(Math.max(0, Math.min(count - 1, to)));
    page.moved(self);
  }

  function see(to) {
    if (!count || to === at && current) return;
    const from = at;
    if (to !== at) {
      step = to > at ? 1 : -1;
      asked.clear();
      loader.hurry();
      // What was being measured is not there any more.
      if (drag && drag.what === "measure") drag = null;
    }
    at = to;
    current = null;
    // Another series: nothing of the last one is for it.
    if (parts.length && to !== from) begin();
    if (!player.clip()) remember();
    player.update();
    tellGaps(from);
    const text = (at + 1) + " / " + count + (views[at] ? " · " + views[at] : "");
    slider.value = at + 1;
    slider.setAttribute("aria-valuetext", parts.length ? text + " · " + parts[at][1] : text);
    $("where").textContent = text;
    enable("previous", at > 0);
    enable("next", at < count - 1);
    if (loader.has(key(at))) {
      show();
    } else {
      // The one on the screen is not the one of the number.
      canvas.classList.add("late");
      $("unreadable").hidden = true;
      $("loading").hidden = Boolean(shown);
      ruler.clear();
      tell();
      tellPosition();
      page.seen();
    }
    loader.get();
  }

  // Says what is missing next to the image or, if nothing is, what the person
  // has gone past to get to it. While a clip is played it would only blink.
  function tellGaps(from) {
    const next = gaps.filter(([place]) => place === at || place === at + 1);
    const past = gaps.filter(([place]) => place > Math.min(from, at) && place <= Math.max(from, at));
    const near = next.length ? next : at > from ? past.slice(-2) : past.slice(0, 2);
    const text = player.clip() ? "" : near.map(([, said]) => said).join(" ");
    window.say($("gap"), text);
  }

  // On the slider, between the places of two images.
  function markGaps() {
    $("how-to-gaps").hidden = !gaps.length;
    $("marks").replaceChildren(...gaps.map(([place]) => {
      const mark = document.createElement("span");
      const part = Math.max(0, Math.min(1, (place - 0.5) / Math.max(1, count - 1)));
      // The middle of its handle does not get to the ends.
      mark.style.left = `calc(8px + (100% - 16px) * ${part.toFixed(4)})`;
      return mark;
    }));
  }

  const player = window.clipPlayer({
    $,
    at: () => at,
    see,
    has: (index) => loader.has(key(index)),
    reads: (index) => loader.image(key(index)) !== null,
    started() {
      asked.clear();
      tellGaps(at);
      loader.get();
    },
    stopped() {
      remember();
      tellGaps(at);
    },
  });

  const changed = () => page.changed(self);
  const grey = window.greyWindow({ $, shown: () => shown, draw, changed });
  const fusion = window.petOver({
    $, loader, shown: () => shown, name: () => current, draw, get: () => loader.get(), changed,
  });
  const ruler = window.imageRuler({
    $, shown: () => shown, name: () => current, measures, point, changed, over: (pixel) => fusion.at(pixel),
    volumes: { ...page.volumes, visit: (top) => page.volumes.visit(self, top) },
  });
  const saver = window.viewSaver({
    $, shown: () => shown, name: () => current, whole: () => !fusion.late, without: () => fusion.without,
  });

  const list = (text) => JSON.parse(text || "[]");

  // At this image if it is given, or where the person was.
  function choose(wanted = -1) {
    const option = series.selectedOptions[0];
    if (!option) return;
    asked.clear();
    // Without images there is nothing to go to, to draw or to ask for.
    barred = page.bars(self);
    count = barred ? 0 : Number(option.dataset.count);
    gaps = list(option.dataset.gaps);
    views = list(option.dataset.views);
    parts = list(option.dataset.parts);
    fusion.choose(barred ? [] : list(option.dataset.over));
    const moves = player.choose(barred ? [] : list(option.dataset.clips));
    markGaps();
    offerOverall();
    const alike = "alike" in option.dataset;
    slider.max = count;
    for (const id of ["slices", "how-to-move", "how-to-turn"]) $(id).hidden = count < 2;
    current = null;
    const before = wanted >= 0 ? wanted : remembered();
    // Halfway through the body there is more to see than at its ends. What
    // moves begins at its beginning.
    const first = before >= 0 ? before : alike && !moves ? Math.floor(count / 2) : 0;
    // Nobody has gone past anything to get here.
    at = Math.max(0, Math.min(first, count - 1));
    step = 1;
    begin();
    window.say($("refused"), barred || "");
    if (barred) $("loading").hidden = true;
    see(at);
    page.chosen(self);
  }

  // Before the first image of a series is seen: whose it is, what is said of
  // it, and all as it was.
  function begin() {
    const option = series.selectedOptions[0];
    const [number, name, ct, about] = parts.length ? parts[at]
      : [series.value.split("-")[0], option.dataset.whose, "ct" in option.dataset, option.dataset.about];
    $("windows").hidden = !ct;
    window.say($("about"), about || "");
    saver.begin();
    $("about-suv").hidden = !("suv" in option.dataset);
    window.say($("no-suv"), option.dataset.nosuv || "");
    stage.classList.toggle("leads", "rows" in option.dataset);
    shown = null;
    grey.forget();
    ruler.clear();
    tell();
    tellSides();
    tellPosition();
    tellMissing();
    zoom = 1;
    center = [0.5, 0.5];
    canvas.classList.add("absent");
    $("unreadable").hidden = true;
    $("loading").hidden = false;
    const whose = $("whose"), alone = "alone" in option.dataset;
    whose.textContent = name;
    whose.className = (option.dataset.colour || "whose") + (alone ? " alone" : "");
    $("notes").hidden = true;
    for (const notes of $("notes").children) {
      notes.hidden = notes.dataset.series !== number;
      if (notes.hidden) continue;
      $("notes").hidden = false;
      $("notes").classList.toggle("told", "told" in notes.dataset);
    }
  }

  // The whole body at once, of the series that have it.
  function offerOverall() {
    const [number, inside] = series.value.split("-");
    const there = number + "-all", button = $("overall");
    button.hidden = ![...series.options].some((option) => option.value === there);
    button.textContent = inside ? button.dataset.slices : button.dataset.overall;
    $("about-overall").hidden = !inside;
  }
  $("overall").addEventListener("click", () => {
    const [number, inside] = series.value.split("-");
    series.value = inside ? number : number + "-all";
    choose();
  });

  // From the whole body to the slice at the height that was clicked.
  function goInside(event) {
    const rows = list(series.selectedOptions[0].dataset.rows), part = under(event.clientX, event.clientY);
    if (!rows.length || !shown || part.some((one) => one < 0 || one > 1)) return;
    const away = rows.map((row) => Math.abs(row + 0.5 - part[1] * shown.height));
    series.value = series.value.split("-")[0];
    led = 1;
    choose(away.indexOf(Math.min(...away)));
  }

  series.addEventListener("change", () => {
    page.used(self);
    choose();
  });
  // After using one of these with the mouse, the arrows are for the images. With
  // the keyboard they are still for it.
  for (const one of [series, $("brightness"), $("contrast"), $("speed"), $("pet"), $("strength"), $("named"), $("rule")]) {
    let pointed = false;
    one.addEventListener("pointerdown", () => { pointed = true; });
    one.addEventListener("keydown", () => { pointed = false; });
    one.addEventListener("change", () => {
      if (pointed) one.blur();
      pointed = false;
    });
  }
  slider.addEventListener("input", () => go(slider.value - 1));
  $("previous").addEventListener("click", () => go(at - 1));
  $("next").addEventListener("click", () => go(at + 1));

  // What has its own use for the keys, and what may not fit where it is.
  const own = ["select", ...["brightness", "contrast", "width", "level", "strength", "most", "named", "from"].map((id) => "#" + id + suffix)].join(", ");
  const texts = ["#verdict", "#notices", "#notes" + suffix, "#more" + suffix].join(", ");

  function press(event) {
    if (event.target.matches(own)) return;
    // A text that does not fit is read with the keys.
    const text = event.target.closest(texts);
    if (text && text.scrollHeight > text.clientHeight) return;
    if (event.key === " ") {
      // Those have their own use for it.
      if (event.target.closest("button, a, summary")) return;
      const used = event.repeat ? player.clip() : player.toggle();
      if (used) event.preventDefault();
      return;
    }
    const larger = { "+": 1.5, "=": 1.5, "-": 1 / 1.5, "0": 0 }[event.key];
    if (larger !== undefined) {
      event.preventDefault();
      if (larger) zoomInMiddle(larger);
      else seeWhole();
      return;
    }
    const side = {
      ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0],
    }[event.key];
    if (event.shiftKey && side && shown && zoom > 1) {
      event.preventDefault();
      move(...side);
      return;
    }
    const to = {
      ArrowUp: at - 1, ArrowLeft: at - 1, ArrowDown: at + 1, ArrowRight: at + 1,
      PageUp: at - 10, PageDown: at + 10, Home: 0, End: count - 1,
    }[event.key];
    if (to === undefined || count < 2) return;
    event.preventDefault();
    go(to);
  }

  // A wheel gives large steps and a touchpad many small ones. Two fingers on a
  // touchpad arrive as a wheel with Ctrl.
  let turned = 0;
  stage.addEventListener("wheel", (event) => {
    event.preventDefault();
    const unit = event.deltaMode === 0 ? 40 : 1;
    const delta = event.deltaY / unit;
    if (event.ctrlKey || event.metaKey) {
      const some = Math.max(-1, Math.min(1, delta));
      zoomAt(event.clientX, event.clientY, Math.pow(2, -some / 2));
      return;
    }
    turned = Math.sign(turned) === Math.sign(delta) ? turned + delta : delta;
    if (Math.abs(delta) >= 1) turned = Math.sign(delta);
    const steps = Math.trunc(turned);
    if (steps) {
      turned -= steps;
      go(at + steps);
    }
  }, { passive: false });

  // --- Dragging: to measure, to move a large image or to go through them. ---

  const fingers = new Map(); // where each pointer that is down is
  let drag = null;
  let pinch = null;

  // Where a pointer is, in pixels of the image, without leaving what is seen.
  function point(event) {
    const around = stage.getBoundingClientRect();
    const inside = (value, from, to) => Math.max(from, Math.min(to, value));
    const [across, down] = under(
      inside(event.clientX, around.left, around.left + stage.clientWidth),
      inside(event.clientY, around.top, around.top + stage.clientHeight));
    return [inside(across, 0, 1) * shown.width, inside(down, 0, 1) * shown.height];
  }

  function takeCross(event) {
    const [x, y] = point(event);
    page.take(self, [x / shown.width, y / shown.height]);
  }

  // The point between two fingers and how far apart they are.
  function between() {
    const [a, b] = [...fingers.values()];
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, apart: Math.hypot(a.x - b.x, a.y - b.y) };
  }

  stage.addEventListener("pointerdown", (event) => {
    const middle = event.button === 1, right = event.button === 2;
    if (event.button !== 0 && !middle && !right) return;
    page.used(self);
    stage.setPointerCapture(event.pointerId);
    fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    led = led === 1 ? 2 : 0;
    const click = event.button === 0 && fingers.size === 1 && !ruler.on;
    tap = click ? { x: event.clientX, y: event.clientY } : null;
    if (fingers.size === 2) {
      // What the first finger did alone was not wanted.
      if (drag && drag.what === "go") go(drag.from);
      if (drag && drag.what === "measure") ruler.undo();
      drag = null;
      if (!shown) return;
      const { x, y, apart } = between();
      pinch = { part: under(x, y), zoom, apart: Math.max(apart, 1) };
      ruler.draw();
      return;
    }
    if (fingers.size > 2) return;
    const x = event.clientX, y = event.clientY;
    if (right) {
      if (shown && !shown.color) drag = grey.hold(x, y);
      return;
    }
    // Who measures waits for the image, and never wants to go to another.
    const measure = ruler.on && !middle;
    if (measure && current === null) return;
    const held = measure && ruler.hold(event);
    // To touch it or to measure on it, it has to be still.
    if (!middle && (held || !(zoom > 1 && shown))) player.stop();
    if (held) {
      drag = held;
    } else if (measure && ruler.outside) {
      // It says that there it cannot be.
    } else if (!middle && !measure && page.crosses(self)) {
      if (current === null || !shown) return;
      drag = { what: "cross" };
      takeCross(event);
    } else if (zoom > 1 && shown) {
      drag = { what: "pan", part: under(x, y) };
      stage.classList.add("panning");
    } else if (!middle && !measure) {
      drag = { what: "go", from: at, x, y };
    }
  });

  stage.addEventListener("pointermove", (event) => {
    if (!fingers.has(event.pointerId)) return;
    const x = event.clientX, y = event.clientY;
    fingers.set(event.pointerId, { x, y });
    if (tap && Math.hypot(x - tap.x, y - tap.y) >= 4) tap = null;
    if (!shown && !(drag && drag.what === "go")) return;
    if (pinch && fingers.size === 2) {
      const now = between();
      place(pinch.part, now.x, now.y, pinch.zoom * now.apart / pinch.apart);
    } else if (drag && drag.what === "cross") {
      takeCross(event);
    } else if (drag && drag.what === "measure") {
      ruler.drag(drag, event);
    } else if (drag && drag.what === "grey") {
      grey.drag(drag, x, y);
    } else if (drag && drag.what === "pan") {
      place(drag.part, x, y, zoom);
    } else if (drag) {
      // Up or left is forward, as when a page is pushed away.
      const moved = drag.x - x + drag.y - y;
      const each = Math.max(4, Math.min(24, stage.clientHeight / count));
      go(drag.from + Math.trunc(moved / each));
    }
  });

  // The finger that stays after two does nothing until it is lifted too.
  const drop = (event) => {
    if (drag && drag.what === "measure") {
      if (event.type === "pointerup") ruler.drop();
      else ruler.undo();
      ruler.draw();
    }
    fingers.delete(event.pointerId);
    drag = pinch = null;
    stage.classList.remove("panning");
    if (tap && event.type === "pointerup") goInside(event);
    tap = null;
  };
  stage.addEventListener("pointerup", drop);
  stage.addEventListener("pointercancel", drop);
  // The right button is for the brightness.
  stage.addEventListener("contextmenu", (event) => event.preventDefault());
  // Some browsers scroll the page with the middle button.
  stage.addEventListener("mousedown", (event) => {
    if (event.button === 1) event.preventDefault();
  });

  new ResizeObserver(() => {
    fit();
    page.seen();
  }).observe(stage);

  const self = {
    suffix, choose, fit, press, cross,
    get series() { return series.value; },
    get option() { return series.selectedOptions[0]; },
    get options() { return series.options; },
    get at() { return at; },
    get barred() { return Boolean(barred); },
    // That of the image on the screen, if it is the one that is wanted.
    get name() { return shown && current; },
    // The image on the screen, and how it is seen.
    get image() { return shown; },
    get zoom() { return zoom; },
    get center() { return center; },
    fits, most,
    // As the other image is, which a person has enlarged or moved.
    frame(wanted, middle) {
      if (!shown) return;
      zoom = wanted;
      center = middle || center;
      fit();
    },
    // With the greys of the other image.
    paint(state) { grey.adopt(state); },
    // To where the other image is.
    follow(to) {
      if (!count) return;
      player.stop();
      see(to);
    },
    // To a pixel of this series, in the middle if it is enlarged: `top` has its
    // image, its row and its column in the slices and in each cut.
    visit(top) {
      const [number, inside] = series.value.split("-");
      // The whole body at once has no slices.
      if (inside === "all") {
        series.value = number;
        choose(top[""][0]);
        return;
      }
      const [index, y, x] = top[series.value.slice(number.length)];
      self.follow(index);
      if (shown && zoom > 1) self.frame(zoom, [(x + 0.5) / shown.width, (y + 0.5) / shown.height]);
    },
    // The other image is another one: whether this may be next to it.
    review() {
      if (page.bars(self) !== barred) choose();
    },
    // Out of sight it asks for nothing.
    sleep() {
      player.stop();
      loader.remove(wants);
    },
    wake() { loader.add(wants); },
    // Of all the series that can be chosen, the one of this number: a link to
    // an image of a group leads to it. False if there is none.
    open(wanted) {
      for (const option of series.options) {
        // The report has a link to each series, also to those of a group.
        const part = list(option.dataset.parts).findIndex(([number]) => number === wanted);
        if (option.value !== wanted && part < 0) continue;
        series.value = option.value;
        choose(part);
        return true;
      }
      return false;
    },
    stop() { player.stop(); },
    // Shows this series, which is not one that can be chosen.
    only(option) {
      series.replaceChildren(option);
      series.value = option.value;
      choose();
    },
    // In which plane it is, if there are several.
    label(text) { $("plane").textContent = text; },
    // The window, the tool and the PET, for another panel.
    get settings() { return { grey: grey.state, tool: ruler.tool, fusion: fusion.state }; },
    adopt(settings) {
      grey.adopt(settings.grey);
      ruler.tool = settings.tool;
      fusion.adopt(settings.fusion);
    },
    // Another panel may have the same image.
    measured() { ruler.draw(); },
  };
  return self;
};
