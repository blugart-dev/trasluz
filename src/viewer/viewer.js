// Shows the images of a series one by one. Every text is already in the page.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const html = document.documentElement;
  const stage = $("stage"), canvas = $("picture");
  const sides = [$("side-left"), $("side-right"), $("side-top"), $("side-bottom")];
  const series = $("series"), slider = $("slice");
  const HEADER = 13 * 8;
  // Images kept, and how many are fetched before they are asked for.
  const KEPT_BYTES = 192 * 1024 * 1024;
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

  // A button without effect says so, and keeps the focus: some browsers send the
  // keys of a disabled one nowhere.
  function enable(id, yes) {
    $(id).setAttribute("aria-disabled", String(!yes));
  }

  // --- Getting images: one at a time, first the one that is wanted. ---

  const kept = new Map(); // from "series/image" to an image, or null if unreadable
  let keptBytes = 0;
  let busy = false;
  // Asked for since the last move. Each one only once: large images push each
  // other out, and it would never end.
  const asked = new Set();

  const key = (index) => (parts.length ? parts[index][0] + "/0" : series.value + "/" + index);

  function keep(name, image) {
    kept.set(name, image);
    keptBytes += image ? image.bytes : 0;
    for (const [old, other] of kept) {
      if (keptBytes <= KEPT_BYTES || old === name) break;
      kept.delete(old);
      keptBytes -= other ? other.bytes : 0;
    }
  }

  function decode(buffer) {
    const head = new Float64Array(buffer, 0, 13);
    const more = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, HEADER, head[12])));
    const from = HEADER + head[12];
    const color = head[2] === 3;
    return {
      width: head[0], height: head[1], color, signed: head[3] === 1,
      slope: head[4], intercept: head[5], inverted: head[6] === 1,
      low: head[7], high: head[8], rowMm: head[9], colMm: head[10],
      measurable: head[11] === 1, bytes: buffer.byteLength,
      unit: more.unit, sides: more.sides, regions: more.regions || [], reduced: more.reduced,
      samples: color ? new Uint8Array(buffer, from) : new Uint16Array(buffer, from),
    };
  }

  function next() {
    // A clip that is played needs all that come, and there are more than can be
    // kept in the largest ones.
    const clip = player.clip();
    const room = shown ? Math.floor(KEPT_BYTES / shown.bytes / 2) : AHEAD;
    const ahead = clip ? Math.max(1, Math.min(clip.length - 1, room)) : AHEAD;
    for (let away = 0; away <= ahead; away++) {
      const index = clip
        ? clip.start + (at - clip.start + away) % clip.length
        : at + away * step;
      if (index < 0 || index >= count) continue;
      const name = key(index);
      if (name === current) continue;
      if (!kept.has(name) && !asked.has(name)) return index;
    }
    return null;
  }

  // A request without an answer is made again: after a while, longer each time,
  // or when the person moves.
  const RETRIES = 10, LONGEST_WAIT = 20 * 1000;
  let failures = 0;
  let retry = 0;
  let over = false;       // the person has closed the viewer

  async function fetchImages() {
    if (busy || over) return;
    busy = true;
    clearTimeout(retry);
    let name;
    try {
      for (let index = next(); index !== null; index = next()) {
        name = key(index);
        asked.add(name);
        const answer = await fetch("i/" + name);
        keep(name, answer.ok ? decode(await answer.arrayBuffer()) : null);
        // The page may be saying that the viewer is closed.
        if (failures) window.viewerIsAlive();
        failures = 0;
        if (name === key(at)) show();
      }
    } catch (error) {
      asked.delete(name);
      if (!over) window.viewerIsAlive();
      if (failures < RETRIES) {
        retry = setTimeout(fetchImages, Math.min(1000 * 2 ** failures, LONGEST_WAIT));
        failures++;
      }
    }
    busy = false;
  }

  // --- Drawing. ---

  function draw() {
    if (!shown) return;
    const { low, width, flipped } = grey.look();
    const { samples, color, signed, slope, intercept } = shown;
    const levels = new Uint8ClampedArray(color ? 256 : 65536);
    for (let raw = 0; raw < levels.length; raw++) {
      const stored = signed && raw > 32767 ? raw - 65536 : raw;
      const value = color ? raw : stored * slope + intercept;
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
    context.putImageData(pixels, 0, 0);
    grey.tell();
    fit();
  }

  // Towards where each side is, if the image says it.
  function tellSides() {
    sides.forEach((side, i) => { side.textContent = shown && shown.sides ? shown.sides[i] : ""; });
  }

  // Its size without zoom: as large as it fits, with its proportions inside
  // the patient.
  function whole() {
    const width = shown.width * shown.colMm, height = shown.height * shown.rowMm;
    const scale = Math.min(stage.clientWidth / width, stage.clientHeight / height);
    return [width * scale, height * scale];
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
    Object.assign(canvas.style, {
      width: size[0] + "px", height: size[1] + "px", left: left + "px", top: top + "px",
    });
    const larger = zoom > 1;
    stage.classList.toggle("zoomed", larger);
    $("zoom").textContent = "×" + zoom.toLocaleString(html.lang, { maximumFractionDigits: 1 });
    enable("whole", larger);
    enable("zoom-out", larger);
    enable("zoom-in", zoom < largest());
    ruler.draw();
    ruler.tell();
  }

  // --- Zoom. ---

  // Until each pixel of the image is seen well.
  function largest() {
    return Math.max(8, 4 * shown.width / whole()[0]);
  }

  // What part of the image is under a point of the screen.
  function under(x, y) {
    const box = canvas.getBoundingClientRect();
    return [(x - box.left) / box.width, (y - box.top) / box.height];
  }

  // Puts that part of the image under that point, this much larger.
  function place(part, x, y, wanted) {
    zoom = Math.min(largest(), wanted);
    // Back by the same steps, give or take the rounding.
    if (zoom < 1.001) zoom = 1;
    const around = stage.getBoundingClientRect(), size = whole();
    const room = [stage.clientWidth, stage.clientHeight];
    const from = [x - around.left, y - around.top];
    center = part.map((one, i) => one + (room[i] / 2 - from[i]) / (size[i] * zoom));
    fit();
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
    center[0] += across * stage.clientWidth / 8 / (size[0] * zoom);
    center[1] += down * stage.clientHeight / 8 / (size[1] * zoom);
    fit();
  }

  function seeWhole() {
    zoom = 1;
    fit();
  }

  $("zoom-in").addEventListener("click", () => zoomInMiddle(1.5));
  $("zoom-out").addEventListener("click", () => zoomInMiddle(1 / 1.5));
  $("whole").addEventListener("click", seeWhole);
  stage.addEventListener("dblclick", (event) => {
    if (ruler.on) return;
    if (zoom > 1) seeWhole();
    else zoomAt(event.clientX, event.clientY, 2.5);
  });

  // With the image go whose it is and what is needed to move and measure.
  const frame = $("frame"), full = $("full");
  const fill = frame.requestFullscreen || frame.webkitRequestFullscreen;
  const filling = () => document.fullscreenElement || document.webkitFullscreenElement;
  full.hidden = !fill;
  full.addEventListener("click", () => {
    if (filling()) (document.exitFullscreen || document.webkitExitFullscreen).call(document);
    else Promise.resolve(fill.call(frame)).catch(() => { full.hidden = true; });
  });
  for (const change of ["fullscreenchange", "webkitfullscreenchange"]) {
    document.addEventListener(change, () => {
      frame.classList.toggle("full", Boolean(filling()));
      fit();
    });
  }

  function show() {
    const image = kept.get(key(at));
    $("unreadable").hidden = image !== null;
    $("loading").hidden = true;
    canvas.classList.toggle("absent", !image);
    canvas.classList.remove("late");
    current = key(at);
    shown = image;
    ruler.clear();
    tellSides();
    if (image) {
      const alike = "alike" in series.selectedOptions[0].dataset;
      grey.use(image, alike);
      // The most recent ones are the last to go.
      kept.delete(current);
      kept.set(current, image);
      draw();
    }
    ruler.tell();
  }

  // --- Moving. ---

  // Where the person was in each series, for when they come back from the
  // report. Only while the tab is open, and some browsers do not allow it.
  function remember() {
    try {
      sessionStorage.setItem("image of " + series.value, at + 1);
    } catch (error) {
      // It will start where it always does.
    }
  }

  function remembered() {
    try {
      return Number(sessionStorage.getItem("image of " + series.value)) - 1;
    } catch (error) {
      return -1;
    }
  }

  // Who goes to another image does not want it to go away.
  function go(to) {
    player.stop();
    see(Math.max(0, Math.min(count - 1, to)));
  }

  function see(to) {
    if (!count || to === at && current) return;
    const from = at;
    if (to !== at) {
      step = to > at ? 1 : -1;
      asked.clear();
      failures = 0;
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
    const place = (at + 1) + " / " + count + (views[at] ? " · " + views[at] : "");
    slider.value = at + 1;
    slider.setAttribute("aria-valuetext", parts.length ? place + " · " + parts[at][1] : place);
    $("where").textContent = place;
    enable("previous", at > 0);
    enable("next", at < count - 1);
    if (kept.has(key(at))) {
      show();
    } else {
      // The one on the screen is not the one of the number.
      canvas.classList.add("late");
      $("unreadable").hidden = true;
      $("loading").hidden = Boolean(shown);
      ruler.clear();
      ruler.tell();
    }
    fetchImages();
  }

  // Says what is missing next to the image or, if nothing is, what the person
  // has gone past to get to it. While a clip is played it would only blink.
  function tellGaps(from) {
    const next = gaps.filter(([place]) => place === at || place === at + 1);
    const past = gaps.filter(([place]) => place > Math.min(from, at) && place <= Math.max(from, at));
    const near = next.length ? next : at > from ? past.slice(-2) : past.slice(0, 2);
    const text = player.clip() ? "" : near.map(([, said]) => said).join(" ");
    $("gap").hidden = !text;
    if ($("gap").textContent !== text) $("gap").textContent = text;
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
    at: () => at,
    see,
    has: (index) => kept.has(key(index)),
    reads: (index) => kept.get(key(index)) !== null,
    started() {
      asked.clear();
      tellGaps(at);
      fetchImages();
    },
    stopped() {
      remember();
      tellGaps(at);
    },
  });

  const grey = window.greyWindow({ shown: () => shown, draw });
  const ruler = window.imageRuler({ shown: () => shown, arrived: () => current !== null, point });

  const list = (text) => JSON.parse(text || "[]");

  // At this image if it is given, or where the person was.
  function choose(wanted = -1) {
    const option = series.selectedOptions[0];
    if (!option) return;
    asked.clear();
    count = Number(option.dataset.count);
    gaps = list(option.dataset.gaps);
    views = list(option.dataset.views);
    parts = list(option.dataset.parts);
    const moves = player.choose(list(option.dataset.clips));
    markGaps();
    offerOverall();
    const alike = "alike" in option.dataset;
    slider.max = count;
    for (const id of ["slices", "how-to-move", "how-to-turn"]) $(id).hidden = count < 2;
    current = null;
    history.replaceState(null, "", "#" + series.value);
    const before = wanted >= 0 ? wanted : remembered();
    // Halfway through the body there is more to see than at its ends. What
    // moves begins at its beginning.
    const first = before >= 0 ? before : alike && !moves ? Math.floor(count / 2) : 0;
    // Nobody has gone past anything to get here.
    at = Math.min(first, count - 1);
    step = 1;
    begin();
    see(at);
  }

  // Before the first image of a series is seen: whose it is, what is said of
  // it, and all as it was.
  function begin() {
    const option = series.selectedOptions[0];
    const [number, name, ct, about] = parts.length ? parts[at]
      : [series.value.split("-")[0], option.dataset.whose, "ct" in option.dataset, option.dataset.about];
    $("windows").hidden = !ct;
    $("about").hidden = !about;
    $("about").textContent = about || "";
    $("about-suv").hidden = !("suv" in option.dataset);
    $("no-suv").hidden = !("nosuv" in option.dataset);
    shown = null;
    grey.forget();
    ruler.clear();
    ruler.tell();
    tellSides();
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

  function chooseFromAddress() {
    const wanted = location.hash.slice(1);
    let place = -1;
    for (const option of series.options) {
      // The report has a link to each series, also to those of a group.
      const part = list(option.dataset.parts).findIndex(([number]) => number === wanted);
      if (option.value !== wanted && part < 0) continue;
      series.value = option.value;
      place = part;
    }
    choose(place);
  }

  series.addEventListener("change", () => choose());
  // After using one of these with the mouse, the arrows are for the images. With
  // the keyboard they are still for it.
  for (const one of [series, $("brightness"), $("contrast"), $("speed")]) {
    let pointed = false;
    one.addEventListener("pointerdown", () => { pointed = true; });
    one.addEventListener("keydown", () => { pointed = false; });
    one.addEventListener("change", () => {
      if (pointed) one.blur();
      pointed = false;
    });
  }
  addEventListener("hashchange", chooseFromAddress);
  slider.addEventListener("input", () => go(slider.value - 1));
  $("previous").addEventListener("click", () => go(at - 1));
  $("next").addEventListener("click", () => go(at + 1));

  addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.target.matches("select, #brightness, #contrast, #width, #level")) return;
    // A text that does not fit is read with the keys.
    const text = event.target.closest("#verdict, #notes, #more");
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
  });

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

  // The point between two fingers and how far apart they are.
  function between() {
    const [a, b] = [...fingers.values()];
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, apart: Math.hypot(a.x - b.x, a.y - b.y) };
  }

  stage.addEventListener("pointerdown", (event) => {
    const middle = event.button === 1, right = event.button === 2;
    if (event.button !== 0 && !middle && !right) return;
    stage.setPointerCapture(event.pointerId);
    fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (fingers.size === 2) {
      // What the first finger did alone was not wanted.
      if (drag && drag.what === "go") go(drag.from);
      if (drag && drag.what === "measure") ruler.undo(drag);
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
    } else if (measure && !$("outside-scale").hidden) {
      // It says that there it cannot be.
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
    if (!shown && !(drag && drag.what === "go")) return;
    if (pinch && fingers.size === 2) {
      const now = between();
      place(pinch.part, now.x, now.y, pinch.zoom * now.apart / pinch.apart);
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
    fingers.delete(event.pointerId);
    drag = pinch = null;
    stage.classList.remove("panning");
  };
  stage.addEventListener("pointerup", drop);
  stage.addEventListener("pointercancel", drop);
  // The right button is for the brightness.
  stage.addEventListener("contextmenu", (event) => event.preventDefault());
  // Some browsers scroll the page with the middle button.
  stage.addEventListener("mousedown", (event) => {
    if (event.button === 1) event.preventDefault();
  });

  $("close").addEventListener("click", async () => {
    over = true;
    player.stop();
    clearTimeout(retry);
    try {
      await fetch("close");
    } catch (error) {
      // It was already closed.
    }
    html.classList.add("closed");
  });

  new ResizeObserver(fit).observe(stage);
  chooseFromAddress();
})();
