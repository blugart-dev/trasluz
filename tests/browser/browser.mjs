// A browser as small as it can be, to run the scripts of the viewer against a
// real one: node SOMETHING.mjs ADDRESS
//
// The tests in Rust start the viewer and make the images. It needs only Node.
import assert from "node:assert";
import vm from "node:vm";

const address = process.argv[2];
const get = (route) => fetch(new URL(route, address));
const text = async (route) => (await get(route)).text();
export const html = await text("");
// Those of the page, in its order.
const scripts = await Promise.all([...html.matchAll(/<script src="([^"]+)"/g)].map(([, route]) => text(route)));
const written = (value) => value.replace(/&quot;/g, '"').replace(/&#39;/g, "'").replace(/&lt;/g, "<").replace(/&gt;/g, ">").replace(/&amp;/g, "&");
// Not at the corner of the window, and with a size that is not whole.
export const STAGE = { left: 37, top: 121.5, width: 800, height: 400 };
// What is said over an image, and where in it: from 0 at the left and the top to 1.
const SAID = {
  "side-left": [0, 0.5], "side-right": [1, 0.5], "side-top": [0.5, 0], "side-bottom": [0.5, 1],
  plane: [0, 0], shade: [0, 0], scale: [1, 0], value: [0, 1], position: [1, 1],
  "second-line": [0.5, 0], "cannot-measure": [0.5, 0], "no-areas": [0.5, 0], "outside-scale": [0.5, 0], "no-volume": [0.5, 0],
  gap: [0.5, 1],
};

class Classes extends Set {
  remove(name) { this.delete(name); }
  contains(name) { return this.has(name); }
  toggle(name, yes) { if (yes) this.add(name); else this.delete(name); }
}

class Element {
  constructor(tag, tagText) {
    this.tag = tag;
    this.attributes = {};
    this.dataset = {};
    this.listeners = {};
    this.children = [];
    this.style = {};
    this.textContent = "";
    this.hidden = / hidden/.test(tagText);
    for (const [, name, value] of tagText.matchAll(/([\w-]+)="([^"]*)"/g)) this.attributes[name] = written(value);
    if (/ selected/.test(tagText)) this.attributes.selected = "";
    for (const [, name] of tagText.matchAll(/ data-(\w+)/g)) this.dataset[name] = this.attributes["data-" + name] ?? "";
    this.classList = new Classes(this.attributes.class?.split(" "));
    this.text = this.attributes.value ?? "";
    this.clientWidth = STAGE.width;
    this.clientHeight = this.scrollHeight = STAGE.height;
    // Of the reading of a measurement.
    this.offsetWidth = 92;
    this.offsetHeight = 31;
  }
  blur() { this.blurred = true; }
  click() { this.fire("click"); }
  getAttribute(name) { return this.attributes[name] ?? null; }
  cloneNode() {
    const copy = new Element(this.tag, "");
    Object.assign(copy, { attributes: { ...this.attributes }, dataset: { ...this.dataset }, text: this.text, hidden: this.hidden });
    return copy;
  }
  get value() { return this.text; }
  set value(value) { this.text = String(value); }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  replaceChildren(...children) { this.children = children; }
  addEventListener(type, what) { (this.listeners[type] ??= []).push(what); }
  fire(type, more = {}) {
    const event = {
      type, target: this, isPrimary: true, button: 0, pointerId: 1, prevented: false,
      preventDefault() { this.prevented = true; }, ...more,
    };
    for (const listener of this.listeners[type] ?? []) listener(event);
    return event;
  }
  matches(list) {
    return list.split(/,\s*/).some((one) => one === "#" + this.attributes.id || one === this.tag || this.classList.has(one.slice(1)));
  }
  closest(list) { return this.matches(list) ? this : null; }
  setPointerCapture() {}
  // Of a text over the image: a test may put it elsewhere with `at`, as the page does
  // where there is little room.
  said([across, down]) {
    const isScale = this.attributes.id.startsWith("scale"), lines = this.textContent.split("\n");
    if (this.hidden || !isScale && !this.textContent) return { left: 0, top: 0, width: 0, height: 0 };
    const wide = 8 * Math.max(...lines.map((line) => line.length)) + (this.tight ? 2 : 12);
    const width = isScale ? 130 : wide, height = isScale ? 40 : 22 * lines.length;
    return { left: STAGE.left + 4 + across * (STAGE.width - 8 - width), top: STAGE.top + 4 + down * (STAGE.height - 8 - height), width, height };
  }
  getBoundingClientRect() {
    const place = SAID[this.attributes.id?.replace(/-[bc]$/, "")];
    if (place) return this.said(this.at ?? place);
    if (!this.attributes.id?.startsWith("picture")) return { ...STAGE };
    const side = (name) => parseFloat(this.style[name]);
    return { left: STAGE.left + side("left"), top: STAGE.top + side("top"), width: side("width"), height: side("height") };
  }
  getContext() { return this.pen ??= new Pen(this); }
  toBlob(done, kind) { done(this.lost ? null : { canvas: this, kind }); }
}

// What is drawn: `drawn` has it in its order, in pixels of the canvas. Each letter
// is half as wide as it is high.
class Pen {
  constructor(canvas) {
    this.canvas = canvas;
    this.drawn = [];
    this.times = 1;
  }
  createImageData(width, height) { return { data: new Uint8ClampedArray(width * height * 4) }; }
  putImageData(pixels) { this.canvas.pixels = pixels.data; }
  scale(times) { this.times *= times; }
  add(what, place, more) { this.drawn.push({ what, place: place.map((one) => one * this.times), ...more }); }
  measureText(text) { return { width: String(text).length * this.size / 2 }; }
  get size() { return parseFloat(this.font.split(" ")[1]); }
  fillText(text, x, y) {
    this.add("text", [x, y - this.size / 2, this.measureText(text).width, this.size], { text, color: this.fillStyle });
  }
  fillRect(...place) { this.add("box", place, { color: this.fillStyle }); }
  drawImage(from, ...place) { this.add("image", place, { from, pixels: [...from.pixels] }); }
  stroke(path) { this.add("line", [this.lineWidth], { path: path?.path, color: this.strokeStyle }); }
  rect(...place) { this.around = place; }
  clip() { this.add("clip", this.around); }
  createLinearGradient() { return { addColorStop() {} }; }
  save() {}
  restore() {}
  beginPath() {}
  moveTo() {}
  lineTo() {}
  setLineDash() {}
}

/// The page, just opened. `storage` is that of the tab, and `fills` whether
/// the browser can show a part of the page alone.
export class Page {
  constructor(hash = "", storage = new Map(), fills = true) {
    const all = [...html.matchAll(/<([a-z]+)([^>]*)>/g)].map(([, tag, tagText]) => new Element(tag, tagText));
    this.$ = (id) => all.find((element) => element.attributes.id === id) ?? null;
    this.series = this.$("series");
    // One after another, those that follow an element.
    const after = (id, test) => {
      const from = all.indexOf(this.$(id)) + 1, end = all.findIndex((element, i) => i >= from && !test(element));
      return all.slice(from, end);
    };
    for (const suffix of ["", "-b", "-c"]) {
      const series = this.$("series" + suffix);
      Object.defineProperties(series, {
        options: { get() { return this.children; } },
        selectedOptions: { get() { return this.options.filter((option) => option.value === this.value); } },
      });
      this.$("speed" + suffix).value = 1;
      this.$("pet" + suffix).children = after("pet" + suffix, (element) => element.tag === "option");
      this.$("ruler" + suffix).children = after("ruler" + suffix, (element) => element.tag === "path");
      this.$("outlines" + suffix).children = after("outlines" + suffix, (element) => element.tag === "path");
      this.$("balls" + suffix).children = after("balls" + suffix, (element) => element.tag === "path");
      this.$("crossing" + suffix).children = after("crossing" + suffix, (element) => element.tag === "path");
      this.$("windows" + suffix).children = after("windows" + suffix, (element) => "low" in element.dataset);
    }
    this.series.children = all.filter((element) => element.tag === "option" && "count" in element.dataset);
    // The one that the page says, as in a browser.
    const marked = this.series.options.find((option) => "selected" in option.attributes);
    this.series.value = (marked ?? this.series.options[0]).value;
    this.$("notes").children = all.filter((element) => "series" in element.dataset);
    this.root = all.find((element) => element.tag === "html");
    this.root.lang = this.root.attributes.lang;
    this.canvas = this.$("picture");
    this.stage = this.$("stage");
    this.window = new Element("window", "");
    this.requests = [];
    this.sized = [];       // what is told of a new size of the window
    this.waits = [];       // of the retries, in ms
    this.unreadable = new Set(); // images that the viewer cannot read any more
    this.broken = 0;       // how many of the next requests of images fail
    this.busy = 0;
    this.clock = 1000;     // of the pictures of the browser, in ms
    this.frames = [];      // what is waiting for the next one
    this.saved = [];       // the files that were saved
    const document = Object.assign(new Element("document", ""), {
      getElementById: (id) => { assert(this.$(id), "no #" + id); return this.$(id); },
      createElement: (tag) => {
        const element = new Element(tag, "");
        if (tag === "canvas") element.lost = this.cannotSave;
        if (tag === "a") element.addEventListener("click", () => this.saved.push({ name: element.download, ...element.href }));
        return element;
      },
      documentElement: this.root,
      fullscreenElement: null,
      exitFullscreen: () => { document.fullscreenElement = null; document.fire("fullscreenchange"); },
    });
    if (fills) {
      this.$("frame").requestFullscreen = async function () {
        document.fullscreenElement = this;
        document.fire("fullscreenchange");
      };
    }
    const page = this;
    const world = this.world = vm.createContext({
      document, console, Number, Math, TextDecoder,
      location: { hash, pathname: new URL(address).pathname },
      history: { replaceState: (state, title, to) => { world.location.hash = to; } },
      sessionStorage: {
        getItem: (name) => storage.get(name) ?? null,
        setItem: (name, value) => { storage.set(name, String(value)); },
      },
      addEventListener: this.window.addEventListener.bind(this.window),
      requestAnimationFrame: (what) => { this.frames.push(what); },
      setInterval() {},
      setTimeout: (what, ms) => {
        this.waits.push(ms);
        // What tidies up a minute later: nothing on the page waits for it.
        return ms < 60000 ? this.later(what, ms / 100) : null;
      },
      clearTimeout: (timer) => { if (timer && !timer.done) { clearTimeout(timer.id); this.finish(timer); } },
      Path2D: class { constructor(path) { this.path = path; } },
      URL: { createObjectURL: (blob) => blob, revokeObjectURL() {} },
      getComputedStyle: () => ({ fontSize: "16px" }),
      ResizeObserver: class { constructor(what) { page.sized.push(what); } observe() {} },
      fetch: (route) => this.fetch(route),
    });
    world.window = world;
    for (const script of scripts) vm.runInContext(script, world);
  }

  resized() { for (const what of this.sized) what(); }

  // The page as who looks at its second image finds it.
  get second() { return this.other("-b"); }
  get third() { return this.other("-c"); }
  other(suffix) {
    return Object.create(this, {
      $: { value: (id) => this.$(id + suffix) },
      ...Object.fromEntries(["series", "stage"].map((id) => [id, { value: this.$(id + suffix) }])),
      canvas: { value: this.$("picture" + suffix) },
    });
  }

  finish(timer) { timer.done = true; this.busy--; }

  later(what, ms) {
    this.busy++;
    const timer = { done: false };
    timer.id = setTimeout(() => { this.finish(timer); what(); }, ms);
    return timer;
  }

  async fetch(route) {
    this.requests.push(route);
    this.busy++;
    try {
      if (this.lost && route.startsWith(this.lost)) throw new TypeError("Failed to fetch");
      if (/^[if]\//.test(route) && this.broken > 0) {
        this.broken--;
        throw new TypeError("Failed to fetch");
      }
      const answer = await get(route);
      const body = await answer.arrayBuffer();
      return { ok: answer.ok && !this.unreadable.has(route), arrayBuffer: async () => body };
    } finally {
      this.busy--;
    }
  }

  // Some time later, the browser draws again.
  tick(ms = 0) {
    this.clock += ms;
    for (const what of this.frames.splice(0)) what(this.clock);
  }

  // This long, in a screen that draws `times` a second.
  run(ms, times = 60) {
    for (let i = 0; i < Math.round(ms * times / 1000); i++) this.tick(1000 / times);
  }

  // Until there is nothing on its way. The clock stands still.
  async settle() {
    for (let quiet = 0; quiet < 3;) {
      await new Promise((resolve) => setTimeout(resolve, 1));
      this.tick();
      quiet = this.busy ? 0 : quiet + 1;
    }
  }

  get where() { return this.$("where").textContent; }
  get at() { return parseInt(this.where) - 1; }
  get option() { return this.series.selectedOptions[0]; }
  get count() { return Number(this.option.dataset.count); }
  get pixels() { return this.canvas.pixels; }
  get mean() {
    let sum = 0;
    for (let i = 0; i < this.pixels.length; i += 4) sum += this.pixels[i];
    return sum / (this.pixels.length / 4);
  }
  key(name, target = this.root, more = {}) { return this.window.fire("keydown", { key: name, target, ...more }); }
  click(id) { this.$(id).fire("click"); }
  // Something is written in a box, that keeps the focus, and Enter is pressed.
  async write(box, value) {
    this.world.document.activeElement = box;
    box.value = value;
    box.fire("change");
    await this.settle();
  }
  // The focus goes elsewhere: if what was `typed` had no Enter, it is taken now.
  async leave(box, typed) {
    if (typed !== undefined) box.value = typed;
    if (typed !== undefined) box.fire("change");
    this.world.document.activeElement = null;
    box.fire("blur");
    await this.settle();
  }
  async slide(id, value) {
    this.$(id).value = value;
    this.$(id).fire("input");
    await this.settle();
  }
  async choose(series) {
    this.series.value = series;
    this.series.fire("change");
    await this.settle();
  }

  get box() { return this.canvas.getBoundingClientRect(); }
  get zoom() { return this.box.width / Math.min(STAGE.width, STAGE.height * this.box.width / this.box.height); }
  get middle() { return { clientX: STAGE.left + STAGE.width / 2, clientY: STAGE.top + STAGE.height / 2 }; }
  // Part of the image under a point of the window, and the other way.
  under({ clientX, clientY }) {
    return [(clientX - this.box.left) / this.box.width, (clientY - this.box.top) / this.box.height];
  }
  over([across, down]) {
    return { clientX: this.box.left + across * this.box.width, clientY: this.box.top + down * this.box.height };
  }
  wheel(deltaY, more) { return this.stage.fire("wheel", { deltaY, deltaMode: 0, ...this.middle, ...more }); }
  drag(from, to, more) {
    this.stage.fire("pointerdown", { ...from, ...more });
    this.stage.fire("pointermove", { ...to, ...more });
    this.stage.fire("pointerup", { ...to, ...more });
  }
  // All that is drawn on the image, and the ends of the last line of it, in
  // points of the window.
  get drawn() { return this.$("ruler").children[1].attributes.d; }
  get line() {
    const [x1, y1, x2, y2] = this.drawn.slice(this.drawn.lastIndexOf("M") + 1).split(/[ L]/).map(Number);
    return [[x1, y1], [x2, y2]].map(([x, y]) => ({ clientX: STAGE.left + x, clientY: STAGE.top + y }));
  }
  // What is said next to each measurement and in the list, and the last one.
  get readings() { return [...this.$("readings").children.map((one) => one.textContent)]; }
  get listed() { return [...this.$("list").children.map((one) => one.children[0].textContent)]; }
  get reading() { return this.readings.at(-1) ?? ""; }
  forget(index) { this.$("list").children[index].children[1].fire("click"); }
  // Where they are, in points of the stage.
  get boxes() {
    return this.$("readings").children.map((one) => {
      const left = parseFloat(one.style.left), top = parseFloat(one.style.top);
      return { left, top, right: left + one.offsetWidth, bottom: top + one.offsetHeight };
    });
  }
  // Those of the letters of its sides.
  get letters() {
    return ["side-left", "side-right", "side-top", "side-bottom"].map((id) => this.$(id)).filter((one) => one.textContent).map((one) => {
      const { left, top, width, height } = one.getBoundingClientRect();
      return { left: left - STAGE.left, top: top - STAGE.top, right: left - STAGE.left + width, bottom: top - STAGE.top + height };
    });
  }
  off(id) { return this.$(id).attributes["aria-disabled"] === "true"; }

  // An enlarged image leaves no gap, and one that fits is in the middle.
  tidy() {
    const { box } = this;
    for (const [from, side] of [["left", "width"], ["top", "height"]]) {
      const before = box[from] - STAGE[from], after = STAGE[side] - before - box[side];
      if (box[side] > STAGE[side] + 0.01) assert(before <= 0.01 && after <= 0.01, `gap ${before} ${after}`);
      else assert(Math.abs(before - after) < 0.01, `not in the middle: ${before} ${after}`);
    }
  }

  // What the viewer says of the image of the screen, or of that of a route.
  async image(route = `i/${this.series.value}/${this.at}`) {
    const buffer = await (await get(route)).arrayBuffer();
    const [width, height, channels, signed, slope, intercept, inverted, low, high, row, col, measurable, length] =
      new Float64Array(buffer, 0, 13);
    const more = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 104, length))), from = 104 + length;
    const raw = channels === 3 ? new Uint8Array(buffer, from)
      : signed ? new Int16Array(buffer, from) : new Uint16Array(buffer, from);
    return { width, height, channels, slope, intercept, inverted, low, high, row, col, measurable, raw, ...more };
  }

  // The screen has it, with this window and its proportions.
  async check(window, image) {
    image ??= await this.image();
    const { low, high } = window ?? image;
    assert(!this.canvas.classList.has("absent") && !this.canvas.classList.has("late"));
    assert.equal(this.pixels.length, image.width * image.height * 4);
    const channel = image.channels === 3 ? [0, 1, 2] : [0, 0, 0];
    for (let pixel = 0; pixel < image.width * image.height; pixel++) {
      for (const side of [0, 1, 2]) {
        const stored = image.raw[pixel * image.channels + channel[side]];
        const value = image.channels === 3 ? stored : stored * image.slope + image.intercept;
        let level = Math.max(0, Math.min(255, (value - low) / (high - low) * 255));
        if (image.inverted) level = 255 - level;
        const drawn = this.pixels[pixel * 4 + side];
        assert(Math.abs(drawn - level) <= 1, `pixel ${pixel} of ${this.where}: ${drawn} and not ${level}`);
      }
      assert.equal(this.pixels[pixel * 4 + 3], 255);
    }
    const box = this.canvas.getBoundingClientRect();
    const shape = (image.width * image.col) / (image.height * image.row);
    assert(Math.abs(box.width / box.height / shape - 1) < 1e-6, `shape ${box.width} x ${box.height}`);
    this.tidy();
    return image;
  }
}
/// Runs every check, says how it went and ends.
export async function run(checks) {
  let failed = 0;
  for (const [name, check] of Object.entries(checks)) {
    try {
      await check();
      console.log("ok      " + name);
    } catch (error) {
      failed++;
      console.log("FAILED  " + name + "\n" + (error.stack ?? error));
    }
  }
  process.exit(failed ? 1 : 0);
}
