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

  // As large as it fits, with its proportions inside the patient.
  function fit() {
    if (!shown) return;
    const width = shown.width * shown.colMm, height = shown.height * shown.rowMm;
    const scale = Math.min(stage.clientWidth / width, stage.clientHeight / height);
    canvas.style.width = width * scale + "px";
    canvas.style.height = height * scale + "px";
    drawLine();
  }

  function show() {
    const image = kept.get(key(at));
    $("unreadable").hidden = image !== null;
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

  function reset() {
    chosen = false;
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
    chosen = false;
    brightness.value = contrast.value = 0;
    canvas.classList.add("absent");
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
    const to = {
      ArrowUp: at - 1, ArrowLeft: at - 1, ArrowDown: at + 1, ArrowRight: at + 1,
      PageUp: at - 10, PageDown: at + 10, Home: 0, End: count - 1,
    }[event.key];
    if (to === undefined) return;
    event.preventDefault();
    go(to);
  });

  // A wheel gives large steps and a touchpad many small ones.
  let turned = 0;
  stage.addEventListener("wheel", (event) => {
    if (event.ctrlKey) return; // the browser makes the page larger
    event.preventDefault();
    const unit = event.deltaMode === 0 ? 40 : 1;
    const delta = event.deltaY / unit;
    turned = Math.sign(turned) === Math.sign(delta) ? turned + delta : delta;
    if (Math.abs(delta) >= 1) turned = Math.sign(delta);
    const steps = Math.trunc(turned);
    if (steps) {
      turned -= steps;
      go(at + steps);
    }
  }, { passive: false });

  // --- Dragging: to move or to measure. ---

  let drag = null;

  // Where a pointer is, in pixels of the image.
  function point(event) {
    const box = canvas.getBoundingClientRect();
    const inside = (value, size) => Math.max(0, Math.min(size, value));
    return [
      inside((event.clientX - box.left) / box.width, 1) * shown.width,
      inside((event.clientY - box.top) / box.height, 1) * shown.height,
    ];
  }

  stage.addEventListener("pointerdown", (event) => {
    if (!event.isPrimary || event.button !== 0 || !shown) return;
    stage.setPointerCapture(event.pointerId);
    const measure = measuring && shown.measurable && current !== null;
    drag = { from: at, x: event.clientX, y: event.clientY, measure };
    if (measure) {
      const start = point(event);
      line = [...start, ...start];
      drawLine();
    }
  });

  stage.addEventListener("pointermove", (event) => {
    if (!drag || !event.isPrimary) return;
    if (drag.measure) {
      if (!line) return;
      line = [line[0], line[1], ...point(event)];
      drawLine();
      return;
    }
    // Up or left is forward, as when a page is pushed away.
    const moved = drag.x - event.clientX + drag.y - event.clientY;
    const each = Math.max(4, Math.min(24, stage.clientHeight / count));
    go(drag.from + Math.trunc(moved / each));
  });

  const drop = () => { drag = null; };
  stage.addEventListener("pointerup", drop);
  stage.addEventListener("pointercancel", drop);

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
      chosen = true;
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
