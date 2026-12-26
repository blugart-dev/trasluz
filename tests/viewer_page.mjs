// Runs the scripts of the viewer against a real one, with a browser as small
// as it can be: node viewer_page.mjs ADDRESS
//
// `viewer_page.rs` starts it and makes the images. It needs only Node.
import assert from "node:assert";
import vm from "node:vm";

const address = process.argv[2];
const get = (route) => fetch(new URL(route, address));
const text = async (route) => (await get(route)).text();
const html = await text("");
const scripts = [await text("alive.js"), await text("viewer.js")];
// Not at the corner of the window, and with a size that is not whole.
const STAGE = { left: 37, top: 121.5, width: 800, height: 400 };

class Classes extends Set {
  remove(name) { this.delete(name); }
  contains(name) { return this.has(name); }
  toggle(name, yes) { if (yes) this.add(name); else this.delete(name); }
}

class Element {
  constructor(tag, written) {
    this.tag = tag;
    this.attributes = {};
    this.dataset = {};
    this.listeners = {};
    this.children = [];
    this.style = {};
    this.classList = new Classes();
    this.textContent = "";
    this.hidden = / hidden/.test(written);
    for (const [, name, value] of written.matchAll(/([\w-]+)="([^"]*)"/g)) this.attributes[name] = value;
    for (const [, name] of written.matchAll(/data-(\w+)/g)) this.dataset[name] = this.attributes["data-" + name] ?? "";
    this.text = this.attributes.value ?? "";
    this.clientWidth = STAGE.width;
    this.clientHeight = this.scrollHeight = STAGE.height;
    // Of the reading of a distance.
    this.offsetWidth = 92;
    this.offsetHeight = 31;
  }
  blur() { this.blurred = true; }
  get value() { return this.text; }
  set value(value) { this.text = String(value); }
  setAttribute(name, value) { this.attributes[name] = String(value); }
  addEventListener(type, what) { (this.listeners[type] ??= []).push(what); }
  fire(type, more = {}) {
    const event = {
      target: this, isPrimary: true, button: 0, pointerId: 1, prevented: false,
      preventDefault() { this.prevented = true; }, ...more,
    };
    for (const listener of this.listeners[type] ?? []) listener(event);
    return event;
  }
  matches(list) {
    return list.split(/,\s*/).some((one) => one === "#" + this.attributes.id || one === this.tag);
  }
  closest(list) { return this.matches(list) ? this : null; }
  setPointerCapture() {}
  getBoundingClientRect() {
    if (this.attributes.id !== "picture") return { ...STAGE };
    const side = (name) => parseFloat(this.style[name]);
    return { left: STAGE.left + side("left"), top: STAGE.top + side("top"), width: side("width"), height: side("height") };
  }
  getContext() {
    return {
      createImageData: (width, height) => ({ data: new Uint8ClampedArray(width * height * 4) }),
      putImageData: (pixels) => { this.pixels = pixels.data; },
    };
  }
}

/// The page, just opened. `storage` is that of the tab, and `fills` whether
/// the browser can show a part of the page alone.
class Page {
  constructor(hash = "", storage = new Map(), fills = true) {
    const all = [...html.matchAll(/<([a-z]+)([^>]*)>/g)].map(([, tag, written]) => new Element(tag, written));
    this.$ = (id) => all.find((element) => element.attributes.id === id) ?? null;
    this.series = this.$("series");
    this.series.options = all.filter((element) => element.tag === "option");
    Object.defineProperty(this.series, "selectedOptions", {
      get() { return this.options.filter((option) => option.value === this.value); },
    });
    this.series.value = this.series.options[0].value;
    this.$("ruler").children = all.filter((element) => element.tag === "line");
    this.$("windows").children = all.filter((element) => "low" in element.dataset);
    this.$("notes").children = all.filter((element) => "series" in element.dataset);
    this.root = all.find((element) => element.tag === "html");
    this.root.lang = this.root.attributes.lang;
    this.canvas = this.$("picture");
    this.stage = this.$("stage");
    this.window = new Element("window", "");
    this.requests = [];
    this.waits = [];       // of the retries, in ms
    this.unreadable = new Set(); // images that the viewer cannot read any more
    this.broken = 0;       // how many of the next requests of images fail
    this.busy = 0;
    const document = Object.assign(new Element("document", ""), {
      getElementById: (id) => { assert(this.$(id), "no #" + id); return this.$(id); },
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
      document, console, Number, Math,
      location: { hash, pathname: new URL(address).pathname },
      history: { replaceState: (state, title, to) => { world.location.hash = to; } },
      sessionStorage: {
        getItem: (name) => storage.get(name) ?? null,
        setItem: (name, value) => { storage.set(name, String(value)); },
      },
      addEventListener: this.window.addEventListener.bind(this.window),
      requestAnimationFrame: (what) => { this.later(what, 0); },
      setInterval() {},
      setTimeout: (what, ms) => { this.waits.push(ms); return this.later(what, ms / 100); },
      clearTimeout: (timer) => { if (timer && !timer.done) { clearTimeout(timer.id); this.finish(timer); } },
      ResizeObserver: class { constructor(what) { page.resized = what; } observe() {} },
      fetch: (route) => this.fetch(route),
    });
    world.window = world;
    for (const script of scripts) vm.runInContext(script, world);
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
      if (route.startsWith("i/") && this.broken > 0) {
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

  // Until there is nothing on its way.
  async settle() {
    for (let quiet = 0; quiet < 3;) {
      await new Promise((resolve) => setTimeout(resolve, 1));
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
  // The ends of the drawn line, in points of the window.
  get line() {
    const { x1, y1, x2, y2 } = this.$("ruler").children[1].attributes;
    return [[x1, y1], [x2, y2]].map(([x, y]) => ({ clientX: STAGE.left + Number(x), clientY: STAGE.top + Number(y) }));
  }
  // Where the reading is, in points of the stage.
  get reading() {
    const out = this.$("distance"), left = parseFloat(out.style.left), top = parseFloat(out.style.top);
    return { left, top, right: left + out.offsetWidth, bottom: top + out.offsetHeight };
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

  // What the viewer says of the image of the screen.
  async image() {
    const buffer = await (await get(`i/${this.series.value}/${this.at}`)).arrayBuffer();
    const [width, height, channels, signed, slope, intercept, inverted, low, high, row, col, measurable] =
      new Float64Array(buffer, 0, 12);
    const raw = channels === 3 ? new Uint8Array(buffer, 96)
      : signed ? new Int16Array(buffer, 96) : new Uint16Array(buffer, 96);
    return { width, height, channels, slope, intercept, inverted, low, high, row, col, measurable, raw };
  }

  // The screen has it, with this window and its proportions.
  async check(window) {
    const image = await this.image();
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

const checks = {
  async "every series opens, with its shape and its window"() {
    const page = new Page();
    await page.settle();
    const shapes = [];
    for (const { value } of page.series.options) {
      await page.choose(value);
      assert.equal(page.world.location.hash, "#" + value);
      const alike = "alike" in page.option.dataset;
      assert.equal(page.at, alike ? Math.floor(page.count / 2) : 0);
      const image = await page.check();
      assert(Math.abs(page.zoom - 1) < 1e-9, "zoom " + page.zoom);
      shapes.push(image.row / image.col);
      assert.equal(page.$("windows").hidden, !("ct" in page.option.dataset));
      assert(page.$("windows").hidden || image.channels === 1, "densities of colours");
    }
    assert(shapes.includes(2), "none with pixels that are not square: " + shapes);
  },

  async "the address says the series"() {
    const last = new Page().series.options.at(-1).value;
    const page = new Page("#" + last);
    await page.settle();
    assert.equal(page.series.value, last);
    await page.check();
  },

  async "keys, buttons, wheel and finger"() {
    const page = new Page();
    await page.settle();
    const { count, stage } = page;
    assert(count > 20);
    const place = (at) => assert.equal(page.where, `${at + 1} / ${count}`);
    page.key("End"); place(count - 1);
    page.key("ArrowDown"); place(count - 1);
    page.key("Home"); place(0);
    page.key("ArrowUp"); place(0);
    page.click("next"); place(1);
    page.click("previous"); place(0);
    page.key("PageDown"); place(10);
    page.key("ArrowRight"); place(11);
    assert(!page.key("End", page.$("brightness")).prevented); place(11);
    const turn = (deltaY, more) => stage.fire("wheel", { deltaY, deltaMode: 0, ...more });
    turn(100); place(12);
    turn(-100); place(11);
    for (let i = 0; i < 11; i++) turn(4);
    place(12);
    page.$("slice").value = 11;
    page.$("slice").fire("input"); place(10);
    stage.fire("pointerdown", { clientX: 400, clientY: 300 });
    stage.fire("pointermove", { clientX: 400, clientY: 300 - 400 / count * 3 - 1 }); place(13);
    stage.fire("pointerup");
    stage.fire("pointermove", { clientX: 400, clientY: 100 }); place(13);
    await page.settle();
    await page.check();
  },

  async "zoom keeps what is under the pointer"() {
    const page = new Page();
    await page.settle();
    const place = page.where, spot = page.over([0.31, 0.62]);
    // While one side fits, it stays in the middle; when it does not, it is the
    // pointer that says what stays.
    const closer = (deltaY, more) => {
      const was = page.box, part = page.under(spot), { zoom } = page;
      assert(page.wheel(deltaY, { ...spot, ...more }).prevented, "the browser would zoom the page too");
      assert(page.zoom > zoom, "zoom " + page.zoom);
      page.tidy();
      const now = page.under(spot);
      const held = [was.width >= STAGE.width, was.height >= STAGE.height].map((large, i) => {
        assert(!large || Math.abs(part[i] - now[i]) < 1e-9, `${part} moved to ${now}`);
        return large;
      });
      return held.every(Boolean);
    };
    let held = 0;
    for (let i = 0; i < 5; i++) held += closer(-100, i % 2 ? { ctrlKey: true } : { metaKey: true });
    assert(held >= 2 && page.zoom > 4, `zoom ${page.zoom}, held ${held}`);
    // Two fingers on a touchpad give many small turns.
    page.key("0");
    for (let i = 0; i < 10; i++) closer(-4, { ctrlKey: true });
    assert(page.zoom > 1.2 && page.zoom < 2, "zoom " + page.zoom);
    page.click("zoom-in");
    page.tidy();
    for (let i = 0; i < 60; i++) page.wheel(-100, { ...spot, ctrlKey: true });
    const most = page.zoom;
    page.wheel(-100, { ...spot, ctrlKey: true });
    assert(most >= 7.9 && Math.abs(page.zoom - most) < 1e-9, "without end: " + page.zoom);
    assert(page.off("zoom-in") && !page.off("zoom-out"));
    page.tidy();
    for (let i = 0; i < 60; i++) { page.wheel(100, { ...spot, ctrlKey: true }); page.tidy(); }
    assert(Math.abs(page.zoom - 1) < 1e-9);
    assert.equal(page.where, place, "zoom changed the image");
    // Whatever it was, back to all of it.
    for (const back of [() => page.click("whole"), () => page.key("0"), () => page.stage.fire("dblclick", spot)]) {
      page.key("+"); page.key("=");
      assert(page.zoom > 2);
      assert(page.stage.classList.has("zoomed") && !page.off("whole"));
      assert.equal(page.$("zoom").textContent, "×2,3");
      back();
      assert(Math.abs(page.zoom - 1) < 1e-9 && !page.stage.classList.has("zoomed"));
      assert.equal(page.$("zoom").textContent, "×1");
      assert(page.off("whole") && page.off("zoom-out") && !page.off("zoom-in"));
      page.tidy();
    }
    page.stage.fire("dblclick", spot);
    assert(Math.abs(page.zoom - 2.5) < 1e-9);
    assert.equal(page.where, place);
  },

  async "a large image is dragged and the wheel still changes it"() {
    const page = new Page();
    await page.settle();
    const { at } = page, [x, y] = [page.middle.clientX, page.middle.clientY];
    for (const button of [0, 1]) {
      page.key("0");
      page.key("+"); page.key("+"); page.key("+");
      const part = page.under({ clientX: x, clientY: y });
      page.drag({ clientX: x, clientY: y }, { clientX: x - 40, clientY: y + 25 }, { button });
      const now = page.under({ clientX: x - 40, clientY: y + 25 });
      assert(part.every((one, i) => Math.abs(one - now[i]) < 1e-9), "it does not follow the hand");
      assert.equal(page.at, at, "dragging changed the image");
      // As far as it goes, and no further.
      page.drag({ clientX: x, clientY: y }, { clientX: x + 90000, clientY: y - 90000 }, { button });
      page.tidy();
      assert(Math.abs(page.box.left - STAGE.left) < 0.01);
      assert(!page.stage.classList.has("panning"));
    }
    const { zoom } = page, corner = page.under(page.middle);
    page.wheel(100); assert.equal(page.at, at + 1);
    page.key("ArrowDown"); assert.equal(page.at, at + 2);
    page.click("previous"); assert.equal(page.at, at + 1);
    await page.settle();
    await page.check();
    // To compare the same place of two images.
    assert(Math.abs(page.zoom - zoom) < 1e-9);
    assert(page.under(page.middle).every((one, i) => Math.abs(one - corner[i]) < 1e-9));
    // Another series is another thing.
    await page.choose(page.series.options[1].value);
    assert(Math.abs(page.zoom - 1) < 1e-9);
    // The middle button does not go through the images.
    await page.choose(page.series.options[0].value);
    const place = page.at;
    page.drag({ clientX: x, clientY: y }, { clientX: x, clientY: y - 200 }, { button: 1 });
    assert.equal(page.at, place);
  },

  // One that cannot be read must not stop the hand on it.
  async "a finger goes past an image that cannot be read"() {
    const page = new Page();
    const { stage } = page, x = 400, each = STAGE.height / page.count + 1;
    page.unreadable.add("i/1/5");
    await page.settle();
    page.key("Home"); page.key("ArrowDown"); page.key("ArrowDown"); page.key("ArrowDown"); page.key("ArrowDown");
    await page.settle();
    stage.fire("pointerdown", { clientX: x, clientY: 400 });
    stage.fire("pointermove", { clientX: x, clientY: 400 - each });
    await page.settle();
    assert.equal(page.at, 5);
    assert.equal(page.$("unreadable").hidden, false);
    stage.fire("pointermove", { clientX: x, clientY: 400 - 2 * each });
    assert.equal(page.at, 6);
    stage.fire("pointermove", { clientX: x, clientY: 400 - each });
    stage.fire("pointerup");
    await page.settle();
    // Nor leave it there.
    page.key("+"); page.key("0"); page.wheel(-100, { ctrlKey: true });
    stage.fire("dblclick", page.middle);
    stage.fire("pointerdown", { clientX: x, clientY: 400 });
    stage.fire("pointermove", { clientX: x, clientY: 400 - each });
    assert.equal(page.at, 6);
    stage.fire("pointerup");
    await page.settle();
    await page.check();
  },

  async "two fingers make it larger"() {
    const page = new Page();
    await page.settle();
    const { at, stage } = page, { clientX: x, clientY: y } = page.middle;
    const finger = (type, pointerId, clientX, clientY) =>
      stage.fire("pointer" + type, { pointerId, isPrimary: pointerId === 7, clientX, clientY });
    finger("down", 7, x - 50, y);
    finger("move", 7, x - 50, y - 60);
    assert.notEqual(page.at, at, "one finger goes through the images");
    finger("move", 7, x - 50, y);
    finger("down", 8, x + 50, y);
    assert.equal(page.at, at, "the first finger alone was not wanted");
    const part = page.under({ clientX: x, clientY: y });
    finger("move", 7, x - 150, y + 10);
    finger("move", 8, x + 150, y + 10);
    assert(Math.abs(page.zoom - 3) < 1e-9, "zoom " + page.zoom);
    const now = page.under({ clientX: x, clientY: y + 10 });
    assert(part.every((one, i) => Math.abs(one - now[i]) < 1e-9), "not between the fingers");
    // The one that stays does not make it jump.
    finger("up", 7, x - 150, y + 10);
    const still = page.box;
    finger("move", 8, x, y + 90);
    assert.deepEqual(page.box, still);
    finger("up", 8, x, y + 90);
    assert.equal(page.at, at);
    // Then one finger moves it.
    finger("down", 9, x, y);
    finger("move", 9, x + 30, y);
    assert(Math.abs(page.box.left - still.left - 30) < 1e-6);
    finger("cancel", 9, x + 30, y);
    page.tidy();
  },

  async "full screen has all that is needed, where there is one"() {
    const page = new Page();
    await page.settle();
    page.key("+");
    assert.equal(page.$("full").hidden, false);
    page.click("full");
    assert(page.$("frame").classList.has("full"));
    page.click("full");
    assert(!page.$("frame").classList.has("full"));
    const inside = html.slice(html.indexOf('id="frame"'), html.indexOf('id="more"'));
    for (const id of ["series", "notes", "whose", "stage", "slice", "zoom-in", "whole", "full", "measure", "distance"]) {
      assert(inside.includes(`id="${id}"`), id);
    }
    const without = new Page("", new Map(), false);
    await without.settle();
    assert.equal(without.$("full").hidden, true);
    await without.check();
  },

  // Next to the image, with a colour, and never who it is.
  async "it says whose each image is"() {
    const page = new Page();
    await page.settle();
    const seen = new Map(), warned = [];
    for (const { value } of page.series.options) {
      await page.choose(value);
      const whose = page.$("whose"), number = page.option.dataset.patient;
      assert(whose.textContent.includes("Estudio "), whose.textContent);
      assert(whose.textContent.includes(` · ${value}. `), whose.textContent);
      assert(!whose.className.includes("alone"));
      assert(whose.className.includes("whose p" + number), whose.className);
      if (whose.textContent.startsWith("Paciente ")) seen.set(parseInt(whose.textContent.slice(9)), whose.className);
      const { hidden, children } = page.$("notes");
      for (const notes of children) assert.equal(notes.hidden, notes.dataset.series !== value);
      assert.equal(hidden, !children.some((notes) => notes.dataset.series === value));
      warned.push(hidden);
    }
    assert(warned.includes(true) && warned.includes(false), "nothing to say of any series, or of all: " + warned);
    assert.deepEqual([...seen.keys()].slice(0, 2).sort(), [1, 2]);
    assert.notEqual(seen.get(1), seen.get(2));
    assert(!html.includes("SOMEONE") && !html.includes("SECRET"));
  },

  async "while the image arrives, it says so"() {
    const page = new Page();
    assert.equal(page.$("loading").hidden, false);
    await page.settle();
    assert.equal(page.$("loading").hidden, true);
  },

  async "many moves ask only for the images that matter"() {
    const page = new Page();
    await page.settle();
    page.key("Home");
    await page.settle();
    const before = page.requests.length;
    for (let i = 0; i < page.count; i++) page.key("ArrowDown");
    await page.settle();
    assert(page.requests.length - before <= 8, "requests: " + page.requests.slice(before));
    await page.check();
  },

  // A window for the whole volume, and "as it was" is as it was.
  async "brightness does not jump and goes back"() {
    const page = new Page();
    await page.settle();
    const { low, high } = await page.check();
    for (const key of ["Home", "End", "ArrowUp"]) {
      page.key(key);
      await page.settle();
      await page.check({ low, high });
    }
    const plain = [...page.pixels];
    await page.slide("brightness", 40);
    assert.notDeepEqual([...page.pixels], plain);
    page.click("reset");
    assert.deepEqual([...page.pixels], plain);
    assert.equal(page.$("brightness").value, "0");
  },

  // Halfway there is still something to see, and at the end there is not.
  async "all the way of the brightness is of use"() {
    const page = new Page();
    await page.settle();
    const { low, high } = await page.check();
    const width = high - low;
    for (const [value, moved] of [[50, 0.5], [-50, -0.5], [100, 1], [-100, -1], [0, 0]]) {
      await page.slide("brightness", value);
      await page.check({ low: low - moved * width, high: high - moved * width });
    }
    await page.slide("contrast", 25);
    await page.check({ low: low + width / 4, high: high - width / 4 });
  },

  async "the buttons of the CT stay from one slice to another"() {
    const page = new Page();
    await page.settle();
    page.$("windows").children[1].fire("click");
    await page.check({ low: -1350, high: 150 });
    const pressed = () => page.$("windows").children.map((one) => one.attributes["aria-pressed"]);
    assert.deepEqual(pressed(), ["false", "true", "false"]);
    page.key("ArrowUp");
    await page.settle();
    await page.check({ low: -1350, high: 150 });
    page.click("reset");
    assert.deepEqual(pressed(), ["false", "false", "false"]);
    await page.check();
  },

  // The same two points of the body, seen at any size and from any place.
  async "measuring is exact at any zoom"() {
    const page = new Page();
    await page.settle();
    let done = 0;
    for (const { value } of page.series.options) {
      await page.choose(value);
      const image = await page.image();
      if (!image.measurable) continue;
      page.click("measure");
      const text = (from, to) => {
        const mm = Math.hypot((to[0] - from[0]) * image.width * image.col, (to[1] - from[1]) * image.height * image.row);
        return "≈ " + mm.toLocaleString("es", { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " mm";
      };
      const out = page.$("distance");
      for (const spot of [[0.5, 0.5], [0.2, 0.85], [0.97, 0.03]]) {
        page.key("0");
        for (let turns = 0; turns < 9; turns++) {
          // Both ends in sight, a third of the window apart.
          const seen = [STAGE.width / page.box.width, STAGE.height / page.box.height].map((part) => Math.min(1, part));
          const middle = page.under(page.middle);
          const from = middle.map((part, i) => part - seen[i] * 0.31), to = middle.map((part, i) => part + seen[i] * 0.17);
          page.drag(page.over(from), page.over(to));
          assert.equal(out.textContent, text(from, to), `at ×${page.zoom}`);
          // The line stays on those points however it is looked at.
          const said = out.textContent;
          for (const move of [() => page.key("+"), () => page.key("-"), () => page.wheel(-70, { ctrlKey: true, ...page.over(from) })]) {
            move();
            assert.equal(out.textContent, said);
            for (const [end, part] of [[0, from], [1, to]]) {
              const expected = page.over(part), drawn = page.line[end];
              assert(Math.abs(expected.clientX - drawn.clientX) < 1e-6 && Math.abs(expected.clientY - drawn.clientY) < 1e-6,
                `the line is not where it was at ×${page.zoom}`);
            }
          }
          page.wheel(-70, { ctrlKey: true, ...page.over(spot) });
          done++;
        }
        assert(page.zoom > 5, "not much zoom: " + page.zoom);
        // Going out of the window ends at its edge, not at something unseen.
        const start = page.under(page.middle);
        page.drag(page.middle, { clientX: STAGE.left + STAGE.width + 500, clientY: page.middle.clientY });
        const edge = page.under({ clientX: Math.min(STAGE.left + STAGE.width, page.box.left + page.box.width), clientY: page.middle.clientY });
        assert.equal(out.textContent, text(start, edge));
        // A second finger is for the zoom: what was measured stays.
        const was = out.textContent, { clientX, clientY } = page.middle;
        page.stage.fire("pointerdown", { ...page.middle, pointerId: 1 });
        page.stage.fire("pointermove", { clientX: clientX - 40, clientY, pointerId: 1 });
        assert.notEqual(out.textContent, was);
        page.stage.fire("pointerdown", { ...page.middle, pointerId: 2 });
        assert.equal(out.textContent, was);
        page.stage.fire("pointermove", { clientX: clientX + 9, clientY, pointerId: 2 });
        assert.equal(out.textContent, was);
        page.stage.fire("pointerup", { pointerId: 1 });
        page.stage.fire("pointerup", { pointerId: 2 });
      }
      page.click("measure");
    }
    assert(done >= 27, "measured " + done);
  },

  async "measuring"() {
    const page = new Page();
    await page.settle();
    const drawn = [];
    for (const { value } of page.series.options) {
      await page.choose(value);
      const image = await page.check(), place = page.where, out = page.$("distance");
      page.click("measure");
      assert.equal(page.$("measure").attributes["aria-pressed"], "true");
      assert.equal(page.$("how-to-measure").hidden, !image.measurable);
      assert.equal(page.$("cannot-measure").hidden, Boolean(image.measurable));
      if (image.measurable) {
        const box = page.canvas.getBoundingClientRect();
        page.stage.fire("pointerdown", { clientX: box.left, clientY: box.top });
        page.stage.fire("pointermove", { clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 });
        page.stage.fire("pointerup");
        const mm = Math.hypot(image.width / 2 * image.col, image.height / 2 * image.row);
        assert.equal(out.textContent, "≈ " + mm.toLocaleString(page.root.lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " mm");
        assert.equal(page.where, place, "measuring does not move");
        assert.equal(page.$("how-to-measure").hidden, true, "it would cover what is measured");
        page.key("ArrowUp");
        assert.equal(out.textContent, "");
        await page.settle();
        assert.equal(page.$("how-to-measure").hidden, false);
      }
      drawn.push(image.measurable);
      page.click("measure");
      await page.settle();
    }
    assert(drawn.includes(1) && drawn.includes(0));
  },

  // Who measures looks at the line: the result is there, whatever the window
  // shows of the rest of the page.
  async "the reading is next to the line, off it and in sight"() {
    const inside = html.slice(html.indexOf('id="stage"'), html.indexOf('id="slices"'));
    for (const id of ["distance", "how-to-measure", "cannot-measure"]) assert(inside.includes(`id="${id}"`), id);
    const page = new Page();
    await page.settle();
    page.click("measure");
    const { width, height } = STAGE;
    // How far a point is from a rectangle, and the nearest of a line to it.
    const away = (box, x, y) => Math.hypot(Math.max(box.left - x, 0, x - box.right), Math.max(box.top - y, 0, y - box.bottom));
    const apart = (box, [a, b]) => {
      let least = Infinity;
      for (let i = 0; i <= 400; i++) {
        const [x, y] = [0, 1].map((side) => a[side] + (b[side] - a[side]) * i / 400);
        least = Math.min(least, away(box, x, y));
      }
      return least;
    };
    const places = [0.001, 0.08, 0.3, 0.5, 0.77, 0.92, 0.999];
    let lines = 0;
    for (const pointerType of ["mouse", "touch"]) {
      for (const [x1, y1] of places.flatMap((x) => places.map((y) => [x, y]))) {
        for (const [x2, y2] of places.flatMap((x) => places.map((y) => [x, y]))) {
          // On the image, which leaves black at its sides.
          const at = ([x, y]) => page.over([x, y]);
          const from = at([x1, y1]), to = at([x2, y2]);
          if (Math.hypot(from.clientX - to.clientX, from.clientY - to.clientY) < 5) continue;
          page.drag(from, to, { pointerType });
          const ends = page.line.map(({ clientX, clientY }) => [clientX - STAGE.left, clientY - STAGE.top]);
          const box = page.reading, name = `${pointerType} ${JSON.stringify(ends)} ${JSON.stringify(box)}`;
          assert(box.left >= 0 && box.top >= 0 && box.right <= width && box.bottom <= height, "out of sight: " + name);
          const gap = apart(box, ends);
          assert(gap >= 5, "on the line: " + name);
          assert(gap <= 70, "far from the line: " + name);
          // The hand must not be on it.
          if (pointerType === "touch") assert(away(box, ...ends[1]) >= 25, "under the finger: " + name);
          lines++;
        }
      }
    }
    assert(lines > 4000, "lines: " + lines);
    // A line that goes out of the window still says how long it is.
    page.drag(page.over([0.1, 0.1]), page.over([0.9, 0.9]));
    for (const spot of [[0.1, 0.1], [0.9, 0.9], [0.5, 0.5], [0.9, 0.1], [0.05, 0.95]]) {
      page.key("0");
      for (let i = 0; i < 6; i++) {
        page.wheel(-100, { ctrlKey: true, ...page.over(spot) });
        const box = page.reading;
        assert(box.left >= 0 && box.top >= 0 && box.right <= width && box.bottom <= height, JSON.stringify(box));
      }
    }
  },

  // "≈ 0,0 mm" is nobody's answer, and it took away the good one.
  async "a click without dragging measures nothing"() {
    const page = new Page();
    await page.settle();
    const out = page.$("distance"), spot = page.middle;
    page.click("measure");
    page.stage.fire("pointerdown", spot);
    assert.equal(out.textContent, "");
    page.stage.fire("pointermove", { clientX: spot.clientX + 1, clientY: spot.clientY + 1 });
    page.stage.fire("pointerup", spot);
    assert.equal(out.textContent, "");
    assert.equal(page.$("how-to-measure").hidden, false);
    page.drag(spot, { clientX: spot.clientX + 90, clientY: spot.clientY });
    const said = out.textContent, { line } = page;
    assert(said.startsWith("≈ "));
    page.drag(spot, spot);
    assert.equal(out.textContent, said);
    assert.deepEqual(page.line, line);
    // Nor does a hand that was measuring go on in another image.
    page.stage.fire("pointerdown", spot);
    page.key("ArrowUp");
    await page.settle();
    page.stage.fire("pointermove", { clientX: spot.clientX + 90, clientY: spot.clientY });
    assert.equal(out.textContent, "");
    page.stage.fire("pointerup", spot);
  },

  async "a button that would do nothing says so"() {
    const page = new Page();
    await page.settle();
    assert(!page.off("previous") && !page.off("next"));
    page.key("Home"); assert(page.off("previous") && !page.off("next"));
    page.key("End"); assert(!page.off("previous") && page.off("next"));
    page.key("ArrowUp"); assert(!page.off("previous") && !page.off("next"));
    let alone = 0;
    for (const { value } of page.series.options) {
      await page.choose(value);
      const one = page.count === 1;
      assert.equal(page.$("slices").hidden, one);
      assert.equal(page.$("how-to-move").hidden, one);
      alone += one;
    }
    assert(alone > 0 && alone < page.series.options.length);
  },

  // The arrows would go on changing the series, and not the image.
  async "after choosing a series with the mouse the keys are for the images"() {
    const page = new Page();
    await page.settle();
    const [first, second] = page.series.options.map((option) => option.value);
    page.series.fire("pointerdown");
    await page.choose(second);
    assert(page.series.blurred);
    // With the keyboard, who chooses stays there.
    page.series.blurred = false;
    page.series.fire("keydown", { key: "ArrowUp" });
    await page.choose(first);
    assert(!page.series.blurred);
    // A text that does not fit is read with the arrows.
    const { at } = page, more = page.$("more");
    assert(page.key("ArrowDown", more).prevented);
    assert.equal(page.at, at + 1);
    more.scrollHeight = more.clientHeight + 50;
    assert(!page.key("ArrowDown", more).prevented);
    assert.equal(page.at, at + 1);
  },

  // Who has no mouse, and who measures and cannot drag.
  async "Shift and the arrows move a large image"() {
    const page = new Page();
    await page.settle();
    const { at } = page, shift = { shiftKey: true };
    for (let i = 0; i < 4; i++) page.key("+");
    for (const [name, side, sign] of [["ArrowRight", "left", -1], ["ArrowLeft", "left", 1], ["ArrowDown", "top", -1], ["ArrowUp", "top", 1]]) {
      const before = page.box;
      assert(page.key(name, page.root, shift).prevented);
      assert(sign * (page.box[side] - before[side]) > 20, name);
      assert.equal(page.box[side === "left" ? "top" : "left"], before[side === "left" ? "top" : "left"]);
    }
    for (let i = 0; i < 90; i++) page.key("ArrowRight", page.root, shift);
    page.tidy();
    assert(Math.abs(page.box.left + page.box.width - STAGE.left - STAGE.width) < 0.01, "not as far as the edge");
    assert.equal(page.at, at);
    page.key("0");
    page.key("ArrowDown", page.root, shift);
    assert.equal(page.at, at + 1, "there is nothing to move");
  },

  async "after using a slider with the mouse the keys are for the images"() {
    const page = new Page();
    await page.settle();
    for (const id of ["brightness", "contrast"]) {
      const slider = page.$(id);
      slider.fire("pointerdown");
      slider.fire("change");
      assert(slider.blurred, id);
      slider.blurred = false;
      slider.fire("keydown", { key: "ArrowUp" });
      slider.fire("change");
      assert(!slider.blurred, id + " with the keyboard");
    }
  },

  async "keys that would do nothing are for the browser"() {
    const page = new Page();
    await page.settle();
    const alone = page.series.options.find((option) => option.dataset.count === "1");
    await page.choose(alone.value);
    for (const name of ["ArrowDown", "PageDown", "End"]) assert(!page.key(name).prevented, name);
  },

  async "a hand that is early to measure does not change the image"() {
    const page = new Page();
    await page.settle();
    page.click("measure");
    page.key("Home");
    const spot = page.middle, there = { clientX: spot.clientX, clientY: spot.clientY - 150 };
    page.drag(spot, there);
    assert.equal(page.at, 0);
    assert.equal(page.$("distance").textContent, "", "it is of the image before");
    await page.settle();
    page.drag(spot, there);
    assert.equal(page.at, 0);
    assert(page.$("distance").textContent.startsWith("≈ "));
  },

  async "what is said of an image is not said of the next one"() {
    const page = new Page();
    page.unreadable.add("i/1/5");
    await page.settle();
    page.key("Home"); page.key("PageDown");
    for (let i = 0; i < 5; i++) page.key("ArrowUp");
    await page.settle();
    assert.equal(page.at, 5);
    assert.equal(page.$("unreadable").hidden, false);
    page.key("End");
    assert.equal(page.$("unreadable").hidden, true);
    assert.equal(page.$("loading").hidden, false);
    await page.settle();
    assert.equal(page.$("loading").hidden, true);
    await page.check();
  },

  // The page is hidden while it says that the viewer is closed.
  async "hiding the image does not misplace it"() {
    const page = new Page();
    await page.settle();
    page.key("+");
    page.stage.clientWidth = page.stage.clientHeight = 0;
    page.resized();
    page.stage.clientWidth = STAGE.width;
    page.stage.clientHeight = STAGE.height;
    page.resized();
    page.tidy();
    page.click("whole");
    await page.check();
  },

  // A passing failure must not leave the page with another image for ever.
  async "an image that did not arrive is asked for again"() {
    const page = new Page();
    await page.settle();
    page.broken = 3;
    page.key("Home");
    await page.settle();
    assert.equal(page.where, `1 / ${page.count}`);
    assert.equal(page.broken, 0);
    await page.check();
    assert(!page.root.classList.has("closed"));
    assert.equal(page.waits.length, 3);
    assert(page.waits.every((ms, i) => ms >= 500 && (!i || ms > page.waits[i - 1])), "waits " + page.waits);
    // It does not go on for ever either.
    page.broken = Infinity;
    page.key("End");
    await page.settle();
    assert(page.waits.length < 30 && Math.max(...page.waits) <= 20000, "waits " + page.waits);
    // And moving is trying again.
    page.broken = 0;
    page.key("ArrowUp");
    await page.settle();
    await page.check();
  },

  async "coming back from the report finds the same image"() {
    const tab = new Map();
    let page = new Page("", tab);
    await page.settle();
    const [first, second] = page.series.options.map((option) => option.value);
    page.key("Home"); page.key("PageDown"); page.key("ArrowDown");
    await page.settle();
    page = new Page("#" + first, tab);
    await page.settle();
    assert.equal(page.at, 11);
    await page.check();
    await page.choose(second);
    await page.choose(first);
    assert.equal(page.at, 11);
    // What another copy left there may not fit.
    for (const name of tab.keys()) tab.set(name, 100000);
    page = new Page("#" + first, tab);
    await page.settle();
    assert.equal(page.at, page.count - 1);
    for (const name of tab.keys()) tab.set(name, "nonsense");
    page = new Page("#" + first, tab);
    await page.settle();
    assert.equal(page.at, Math.floor(page.count / 2));
    // Some browsers do not let the page have a storage.
    const refuses = { get() { throw new Error("SecurityError"); }, set() { throw new Error("SecurityError"); } };
    page = new Page("", refuses);
    await page.settle();
    page.key("End");
    await page.settle();
    await page.check();
  },

  // The last one: there is no viewer after it.
  async "closing"() {
    const page = new Page();
    await page.settle();
    page.click("close");
    await page.settle();
    assert(page.root.classList.has("closed"));
    const before = page.requests.length;
    page.key("Home");
    await page.settle();
    assert(page.requests.slice(before).every((route) => route === "alive") || page.requests.length === before,
      "after closing: " + page.requests.slice(before));
    assert(page.root.classList.has("closed"));
  },
};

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
