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
const STAGE = { width: 800, height: 400 };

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
    this.clientHeight = STAGE.height;
  }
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
  setPointerCapture() {}
  getBoundingClientRect() {
    const width = parseFloat(this.style.width ?? STAGE.width);
    const height = parseFloat(this.style.height ?? STAGE.height);
    return { left: (STAGE.width - width) / 2, top: (STAGE.height - height) / 2, width, height };
  }
  getContext() {
    return {
      createImageData: (width, height) => ({ data: new Uint8ClampedArray(width * height * 4) }),
      putImageData: (pixels) => { this.pixels = pixels.data; },
    };
  }
}

/// The page, just opened. `storage` is that of the tab.
class Page {
  constructor(hash = "", storage = new Map()) {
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
    this.root = all.find((element) => element.tag === "html");
    this.root.lang = this.root.attributes.lang;
    this.canvas = this.$("picture");
    this.stage = this.$("stage");
    this.window = new Element("window", "");
    this.requests = [];
    this.waits = [];       // of the retries, in ms
    this.broken = 0;       // how many of the next requests of images fail
    this.busy = 0;
    const document = Object.assign(new Element("document", ""), {
      getElementById: (id) => { assert(this.$(id), "no #" + id); return this.$(id); },
      documentElement: this.root,
    });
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
      ResizeObserver: class { observe() {} },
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
      return { ok: answer.ok, arrayBuffer: async () => body };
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
  key(name, target = this.root) { return this.window.fire("keydown", { key: name, target }); }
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
    assert(box.width <= STAGE.width + 0.01 && box.height <= STAGE.height + 0.01);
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
    assert(!turn(100, { ctrlKey: true }).prevented); place(12);
    page.$("slice").value = 11;
    page.$("slice").fire("input"); place(10);
    stage.fire("pointerdown", { clientX: 400, clientY: 300 });
    stage.fire("pointermove", { clientX: 400, clientY: 300 - 400 / count * 3 - 1 }); place(13);
    stage.fire("pointerup");
    stage.fire("pointermove", { clientX: 400, clientY: 100 }); place(13);
    await page.settle();
    await page.check();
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
    page.key("ArrowUp");
    await page.settle();
    await page.check({ low: -1350, high: 150 });
    page.click("reset");
    await page.check();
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
        page.key("ArrowUp");
        assert.equal(out.textContent, "");
      }
      drawn.push(image.measurable);
      page.click("measure");
      await page.settle();
    }
    assert(drawn.includes(1) && drawn.includes(0));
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
