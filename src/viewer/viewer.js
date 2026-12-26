// Shows the images of a series one by one. Every text is already in the page.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const html = document.documentElement;
  const stage = $("stage"), canvas = $("picture"), ruler = $("ruler");
  const series = $("series"), slider = $("slice");
  const brightness = $("brightness"), contrast = $("contrast");
  const reading = $("distance");
  const HEADER = 12 * 8;
  // Images kept, and how many are fetched before they are asked for.
  const KEPT_BYTES = 192 * 1024 * 1024;
  const AHEAD = 6;

  let count = 0;          // images of the series
  let at = 0;             // the one that is wanted
  let step = 1;           // where the person is going
  let current = null;     // "series/image" of what the screen says, once it is there
  let shown = null;       // the image that is drawn, if it could be read
  let range = null;       // darkest and lightest value, before the sliders
  let chosen = false;     // whether the person chose that range with a button
  let measuring = false;
  let line = null;        // [x1, y1, x2, y2] in pixels of the image
  let zoom = 1;           // times larger than what shows all of it
  let center = [0.5, 0.5]; // what is in the middle, as parts of the image
  let gaps = [];          // [image before which some are missing, what is said]
  let views = [];         // names of the images, if they are not slices
  // Of the images of a group, one of each series: [number of the series, whose
  // it is, whether it has the windows of a CT].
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
    const head = new Float64Array(buffer, 0, 12);
    const color = head[2] === 3;
    return {
      width: head[0], height: head[1], color, signed: head[3] === 1,
      slope: head[4], intercept: head[5], inverted: head[6] === 1,
      low: head[7], high: head[8], rowMm: head[9], colMm: head[10],
      measurable: head[11] === 1, bytes: buffer.byteLength,
      samples: color ? new Uint8Array(buffer, HEADER) : new Uint16Array(buffer, HEADER),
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

  // The values from black to white, after the sliders.
  function limits() {
    const width = (range.high - range.low) * Math.pow(2, -contrast.value / 25);
    // At the ends of the slider nothing is seen, and before them something is.
    const up = (range.high - range.low) * brightness.value / 100;
    const center = (range.high + range.low) / 2 + (shown.inverted ? up : -up);
    return { low: center - width / 2, width };
  }

  function draw() {
    if (!shown) return;
    const { low, width } = limits();
    const { samples, color, signed, slope, intercept, inverted } = shown;
    const grey = new Uint8ClampedArray(color ? 256 : 65536);
    for (let raw = 0; raw < grey.length; raw++) {
      const stored = signed && raw > 32767 ? raw - 65536 : raw;
      const value = color ? raw : stored * slope + intercept;
      const level = (value - low) / width * 255;
      grey[raw] = inverted ? 255 - level : level;
    }
    canvas.width = shown.width;
    canvas.height = shown.height;
    const context = canvas.getContext("2d");
    const pixels = context.createImageData(shown.width, shown.height);
    const out = pixels.data;
    for (let i = 0, from = 0; i < out.length; i += 4) {
      out[i] = grey[samples[from]];
      if (color) from++;
      out[i + 1] = grey[samples[from]];
      if (color) from++;
      out[i + 2] = grey[samples[from++]];
      out[i + 3] = 255;
    }
    context.putImageData(pixels, 0, 0);
    fit();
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
    drawLine();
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
    if (measuring) return;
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
    line = null;
    current = key(at);
    shown = image;
    if (image) {
      const alike = "alike" in series.selectedOptions[0].dataset;
      if (!range || !(chosen || alike)) range = { low: image.low, high: image.high };
      // The most recent ones are the last to go.
      kept.delete(current);
      kept.set(current, image);
      draw();
    }
    explain();
    drawLine();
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
      line = null;
      drawLine();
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

  // Which of the windows of a CT is on, if any.
  function mark(button) {
    chosen = Boolean(button);
    for (const one of $("windows").children) {
      one.setAttribute("aria-pressed", String(one === button));
    }
  }

  function reset() {
    mark(null);
    range = shown && { low: shown.low, high: shown.high };
    brightness.value = contrast.value = 0;
    draw();
  }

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
    const [number, name, ct] = parts.length ? parts[at]
      : [series.value.split("-")[0], option.dataset.whose, "ct" in option.dataset];
    $("windows").hidden = !ct;
    shown = null;
    range = null;
    line = null;
    explain();
    drawLine();
    mark(null);
    brightness.value = contrast.value = 0;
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
  for (const one of [series, brightness, contrast, $("speed")]) {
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
    if (event.target.matches("select, #brightness, #contrast")) return;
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
  let fingertip = false;    // whether a finger covers what it points at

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
    const middle = event.button === 1;
    if (event.button !== 0 && !middle) return;
    stage.setPointerCapture(event.pointerId);
    fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (fingers.size === 2) {
      // What the first finger did alone was not wanted.
      if (drag && drag.what === "go") go(drag.from);
      if (drag && drag.what === "measure") line = drag.before;
      drag = null;
      if (!shown) return;
      const { x, y, apart } = between();
      pinch = { part: under(x, y), zoom, apart: Math.max(apart, 1) };
      drawLine();
      return;
    }
    if (fingers.size > 2) return;
    // Who measures waits for the image, and does not want to go to another.
    if (measuring && current === null && !middle) return;
    const x = event.clientX, y = event.clientY;
    const measure = measuring && shown && shown.measurable;
    // To touch it or to measure on it, it has to be still.
    if (!middle && (measure || !(zoom > 1 && shown))) player.stop();
    if (measure && !middle) {
      fingertip = event.pointerType === "touch";
      drag = { what: "measure", start: point(event), before: line, x, y, moved: false };
    } else if (zoom > 1 && shown) {
      drag = { what: "pan", part: under(x, y) };
      stage.classList.add("panning");
    } else if (!middle) {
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
      // A click is not a distance, and does not take away the one there is.
      drag.moved = drag.moved || Math.hypot(x - drag.x, y - drag.y) >= 3;
      if (!drag.moved) return;
      line = [...drag.start, ...point(event)];
      drawLine();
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
  // Some browsers scroll the page with the middle button.
  stage.addEventListener("mousedown", (event) => {
    if (event.button === 1) event.preventDefault();
  });

  // --- Measuring. ---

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

  function drawLine() {
    ruler.classList.toggle("drawn", Boolean(line));
    // It is over the image, where one would begin to measure.
    $("how-to-measure").hidden = !(measuring && shown && shown.measurable) || Boolean(line);
    if (!line) {
      reading.textContent = "";
      return;
    }
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    const across = (x) => box.left - around.left + x / shown.width * box.width;
    const down = (y) => box.top - around.top + y / shown.height * box.height;
    const ends = [across(line[0]), down(line[1]), across(line[2]), down(line[3])];
    for (const part of ruler.children) {
      ["x1", "y1", "x2", "y2"].forEach((name, i) => part.setAttribute(name, ends[i]));
    }
    const mm = Math.hypot(
      (line[2] - line[0]) * shown.colMm, (line[3] - line[1]) * shown.rowMm);
    const one = { minimumFractionDigits: 1, maximumFractionDigits: 1 };
    reading.textContent = "≈ " + mm.toLocaleString(html.lang, one) + " mm";
    const [left, top] = besideLine(...ends);
    Object.assign(reading.style, { left: left + "px", top: top + "px" });
  }

  function explain() {
    const can = Boolean(shown) && shown.measurable;
    $("measure").setAttribute("aria-pressed", String(measuring));
    $("cannot-measure").hidden = !(measuring && shown && !can);
    stage.classList.toggle("measuring", measuring && can);
  }

  $("measure").addEventListener("click", () => {
    measuring = !measuring;
    line = null;
    explain();
    drawLine();
  });

  // --- Brightness and contrast. ---

  let waiting = false;
  function drawSoon() {
    if (waiting) return;
    waiting = true;
    requestAnimationFrame(() => { waiting = false; draw(); });
  }
  brightness.addEventListener("input", drawSoon);
  contrast.addEventListener("input", drawSoon);
  $("reset").addEventListener("click", reset);
  for (const button of $("windows").children) {
    button.addEventListener("click", () => {
      mark(button);
      range = { low: Number(button.dataset.low), high: Number(button.dataset.high) };
      brightness.value = contrast.value = 0;
      draw();
    });
  }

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
