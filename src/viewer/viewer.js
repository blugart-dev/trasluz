// Shows the images of a series one by one. Every text is already in the page.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const html = document.documentElement;
  const stage = $("stage"), canvas = $("picture"), ruler = $("ruler");
  const series = $("series"), slider = $("slice");
  const brightness = $("brightness"), contrast = $("contrast");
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

  // --- Getting images: one at a time, first the one that is wanted. ---

  const kept = new Map(); // from "series/image" to an image, or null if unreadable
  let keptBytes = 0;
  let busy = false;
  // Asked for since the last move. Each one only once: large images push each
  // other out, and it would never end.
  const asked = new Set();

  const key = (index) => series.value + "/" + index;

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
    for (let away = 0; away <= AHEAD; away++) {
      const index = at + away * step;
      const name = key(index);
      if (index < 0 || index >= count || name === current) continue;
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
    if (!shown) return;
    const room = [stage.clientWidth, stage.clientHeight];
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
    $("whole").disabled = $("zoom-out").disabled = !larger;
    $("zoom-in").disabled = zoom >= largest();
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

  function go(to) {
    if (!count) return;
    to = Math.max(0, Math.min(count - 1, to));
    if (to === at && current) return;
    if (to !== at) {
      step = to > at ? 1 : -1;
      asked.clear();
      failures = 0;
    }
    at = to;
    current = null;
    remember();
    const place = (at + 1) + " / " + count;
    slider.value = at + 1;
    slider.setAttribute("aria-valuetext", place);
    $("where").textContent = place;
    if (kept.has(key(at))) {
      show();
    } else {
      // The one on the screen is not the one of the number.
      canvas.classList.add("late");
      line = null;
      drawLine();
    }
    fetchImages();
  }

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

  function choose() {
    const option = series.selectedOptions[0];
    if (!option) return;
    asked.clear();
    count = Number(option.dataset.count);
    const alike = "alike" in option.dataset;
    slider.max = count;
    $("windows").hidden = !("ct" in option.dataset);
    current = null;
    shown = null;
    range = null;
    line = null;
    drawLine();
    mark(null);
    brightness.value = contrast.value = 0;
    zoom = 1;
    center = [0.5, 0.5];
    canvas.classList.add("absent");
    $("unreadable").hidden = true;
    $("loading").hidden = false;
    const whose = $("whose"), alone = "alone" in option.dataset;
    whose.textContent = option.dataset.whose;
    whose.className = (option.dataset.colour || "whose") + (alone ? " alone" : "");
    for (const notes of $("notes").children) {
      notes.hidden = notes.dataset.series !== series.value;
    }
    history.replaceState(null, "", "#" + series.value);
    const before = remembered();
    // Halfway through the body there is more to see than at its ends.
    go(before >= 0 ? before : alike ? Math.floor(count / 2) : 0);
  }

  function chooseFromAddress() {
    const wanted = location.hash.slice(1);
    for (const option of series.options) {
      if (option.value === wanted) series.value = wanted;
    }
    choose();
  }

  series.addEventListener("change", choose);
  addEventListener("hashchange", chooseFromAddress);
  slider.addEventListener("input", () => go(slider.value - 1));
  $("previous").addEventListener("click", () => go(at - 1));
  $("next").addEventListener("click", () => go(at + 1));

  addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    if (event.target.matches("select, #brightness, #contrast")) return;
    const larger = { "+": 1.5, "=": 1.5, "-": 1 / 1.5, "0": 0 }[event.key];
    if (larger !== undefined) {
      event.preventDefault();
      if (larger) zoomInMiddle(larger);
      else seeWhole();
      return;
    }
    const to = {
      ArrowUp: at - 1, ArrowLeft: at - 1, ArrowDown: at + 1, ArrowRight: at + 1,
      PageUp: at - 10, PageDown: at + 10, Home: 0, End: count - 1,
    }[event.key];
    if (to === undefined) return;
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
    const middle = event.button === 1;
    if (event.button !== 0 && !middle) return;
    stage.setPointerCapture(event.pointerId);
    fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    if (fingers.size === 2) {
      // What the first finger did alone was not wanted.
      if (drag && drag.what === "go") go(drag.from);
      if (drag && drag.what === "measure") line = null;
      drag = null;
      if (!shown) return;
      const { x, y, apart } = between();
      pinch = { part: under(x, y), zoom, apart: Math.max(apart, 1) };
      drawLine();
      return;
    }
    if (fingers.size > 2) return;
    const x = event.clientX, y = event.clientY;
    const measure = measuring && shown && shown.measurable && current !== null;
    if (measure && !middle) {
      const start = point(event);
      line = [...start, ...start];
      drag = { what: "measure" };
      drawLine();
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
      if (!line) return;
      line = [line[0], line[1], ...point(event)];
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

  function drawLine() {
    ruler.classList.toggle("drawn", Boolean(line));
    const out = $("distance");
    if (!line) {
      out.textContent = "";
      return;
    }
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    const across = (x) => box.left - around.left + x / shown.width * box.width;
    const down = (y) => box.top - around.top + y / shown.height * box.height;
    for (const part of ruler.children) {
      part.setAttribute("x1", across(line[0]));
      part.setAttribute("y1", down(line[1]));
      part.setAttribute("x2", across(line[2]));
      part.setAttribute("y2", down(line[3]));
    }
    const mm = Math.hypot(
      (line[2] - line[0]) * shown.colMm, (line[3] - line[1]) * shown.rowMm);
    const one = { minimumFractionDigits: 1, maximumFractionDigits: 1 };
    out.textContent = "≈ " + mm.toLocaleString(html.lang, one) + " mm";
  }

  function explain() {
    const can = Boolean(shown) && shown.measurable;
    $("measure").setAttribute("aria-pressed", String(measuring));
    $("how-to-measure").hidden = !(measuring && can);
    $("cannot-measure").hidden = !(measuring && shown && !can);
    stage.classList.toggle("measuring", measuring && can);
  }

  $("measure").addEventListener("click", () => {
    measuring = !measuring;
    line = null;
    drawLine();
    explain();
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
