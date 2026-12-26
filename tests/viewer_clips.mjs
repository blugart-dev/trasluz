// How the page plays clips: node viewer_clips.mjs ADDRESS
//
// `viewer_clips.rs` starts it and makes the images: a series with a clip of 12
// images at 25 a second, a single image and a clip of 5 that does not say its
// speed; one with a clip of 8 at 10 a second; and one of slices.
import assert from "node:assert";
import { html, Page, run } from "./browser/browser.mjs";

const EXAM = 18, ANGIOGRAPHY = 8, SLICES = 5;

/// The page with that series, and all its images already there.
async function open(count, loaded = true) {
  const page = new Page();
  await page.settle();
  const option = page.series.options.find((one) => Number(one.dataset.count) === count);
  await page.choose(option.value);
  if (loaded) {
    for (let i = 0; i < count; i++) { page.key("ArrowDown"); await page.settle(); }
    page.key("Home");
    await page.settle();
  }
  return page;
}
const playing = (page) => page.$("play").classList.has("playing");
const speed = (page, value) => { page.$("speed").value = value; page.$("speed").fire("change"); };
// The first picture of the browser only starts the clock.
const play = (page) => { page.click("play"); page.tick(); assert(playing(page)); };

const checks = {
  async "it goes as fast as the file says, and round"() {
    const page = await open(EXAM);
    assert.equal(page.at, 0);
    assert(!playing(page));
    play(page);
    for (let second = 1; second <= 20; second++) {
      page.run(1000);
      const away = Math.abs(page.at - (25 * second) % 12);
      assert(Math.min(away, 12 - away) <= 1, `after ${second} s: ${page.where}`);
      assert(page.at < 12, "out of the clip: " + page.where);
      assert.equal(Number(page.$("slice").value), page.at + 1);
    }
    page.click("play");
    assert(!playing(page));
    const { at } = page;
    page.run(1000);
    assert.equal(page.at, at);
    await page.settle();
    await page.check();
  },

  async "every image is shown, in its order"() {
    const page = await open(ANGIOGRAPHY);
    play(page);
    const seen = [page.at];
    for (let i = 0; i < 60 * 3; i++) {
      page.tick(1000 / 60);
      if (page.at !== seen.at(-1)) seen.push(page.at);
    }
    assert(seen.length >= 29 && seen.length <= 32, "in 3 s: " + seen);
    seen.forEach((at, i) => assert.equal(at, i % 8, "order: " + seen));
  },

  async "the speed can be changed while it plays"() {
    for (const [times, expected] of [[0.25, 5], [0.5, 10], [2, 40], [1, 20]]) {
      const page = await open(ANGIOGRAPHY);
      play(page);
      page.run(300);
      speed(page, times);
      assert(playing(page));
      let moved = 0, { at } = page;
      for (let i = 0; i < 120; i++) {
        page.tick(1000 / 60);
        moved += (page.at - at + 8) % 8;
        ({ at } = page);
      }
      assert(Math.abs(moved - expected) <= 1, `×${times}: ${moved} in 2 s`);
    }
  },

  async "a slow screen shows fewer images, not a slower clip"() {
    const page = await open(EXAM);
    play(page);
    let moved = 0, { at } = page;
    for (let i = 0; i < 80; i++) {
      page.tick(100);
      moved += (page.at - at + 12) % 12;
      ({ at } = page);
    }
    assert(Math.abs(moved - 200) <= 3, "in 8 s: " + moved);
  },

  async "it waits for the images that have not arrived"() {
    const page = await open(EXAM, false);
    play(page);
    // Nothing arrives while the clock runs alone.
    page.run(3000);
    assert(page.at > 0 && page.at < 11, "it went on without images: " + page.where);
    assert(!page.canvas.classList.has("late") && !page.canvas.classList.has("absent"));
    const seen = [page.at];
    for (let i = 0; i < 100; i++) {
      page.tick(1000 / 60);
      await page.settle();
      if (page.at !== seen.at(-1)) seen.push(page.at);
    }
    // The first time round, all of them.
    seen.forEach((at, i) => assert.equal(at, (seen[0] + i) % 12, "order: " + seen));
    assert(seen.length > 20, "it stopped: " + seen);
  },

  async "once they are here, they are not asked for again"() {
    const page = await open(EXAM);
    const before = page.requests.length;
    play(page);
    for (let i = 0; i < 10; i++) { page.run(500); await page.settle(); }
    assert.equal(page.requests.length, before);
  },

  async "who moves stops it"() {
    const page = await open(EXAM);
    for (const [name, move] of [
      ["key", () => page.key("ArrowDown")],
      ["end", () => page.key("Home")],
      ["wheel", () => page.wheel(100)],
      ["slider", () => { page.$("slice").value = 7; page.$("slice").fire("input"); }],
      ["next", () => page.click("next")],
      ["previous", () => page.click("previous")],
      ["finger", () => page.drag(page.middle, { clientX: page.middle.clientX, clientY: page.middle.clientY - 90 })],
      ["touch", () => page.drag(page.middle, page.middle)],
    ]) {
      page.key("Home");
      page.key("PageDown");
      play(page);
      page.run(30);
      move();
      assert(!playing(page), name);
      const { at } = page;
      page.run(500);
      assert.equal(page.at, at, name);
    }
    // The same wheel that makes it larger, and the hand that moves it, do not.
    play(page);
    page.wheel(-100, { ctrlKey: true });
    page.key("+");
    assert(playing(page));
    page.drag(page.middle, { clientX: page.middle.clientX + 20, clientY: page.middle.clientY });
    assert(playing(page), "moving a large image");
    const { zoom } = page;
    page.run(200);
    assert(Math.abs(page.zoom - zoom) < 1e-9);
    await page.slide("brightness", 30);
    assert(playing(page), "brightness");
    // To another series, it does not go on.
    await page.choose(page.series.options.find((one) => Number(one.dataset.count) === SLICES).value);
    const { at } = page;
    page.run(500);
    assert.equal(page.at, at);
    assert(!playing(page));
  },

  async "the space bar plays and stops"() {
    const page = await open(EXAM);
    assert(page.key(" ").prevented);
    assert(playing(page));
    // A key that is held is not pressed many times.
    page.key(" ", page.root, { repeat: true });
    assert(playing(page));
    page.key(" ", page.$("slice"));
    assert(!playing(page));
    // A button has its own use for it.
    for (const id of ["play", "zoom-in", "speed"]) {
      assert(!page.key(" ", page.$(id)).prevented, id);
      assert(!playing(page), id);
    }
  },

  async "only where there is a clip"() {
    const page = await open(EXAM);
    assert.equal(page.$("cine").hidden, false);
    assert(!page.off("play"));
    page.key("End");
    assert(!page.off("play"), "the last one is of a clip");
    for (let i = 0; i < 5; i++) page.key("ArrowUp");
    assert.equal(page.at, 12);
    assert(page.off("play"), "a single image");
    page.click("play");
    assert(!page.key(" ").prevented);
    page.run(500);
    assert(!playing(page) && page.at === 12);
    // Each clip says its own speed, and goes round alone.
    assert(page.$("pace").textContent === "", page.$("pace").textContent);
    page.key("ArrowDown");
    assert(page.$("pace").textContent.includes("20"), page.$("pace").textContent);
    play(page);
    for (let i = 0; i < 40; i++) { page.run(100); assert(page.at >= 13, page.where); }
    page.key("Home");
    assert(page.$("pace").textContent.includes("25"), page.$("pace").textContent);
    await page.choose(page.series.options.find((one) => Number(one.dataset.count) === SLICES).value);
    assert.equal(page.$("cine").hidden, true);
    assert.equal(page.$("how-to-play").hidden, true);
    assert(!page.key(" ").prevented);
  },

  // What happens first is seen first; of a volume, the middle says more.
  async "a clip begins at its beginning"() {
    const page = await open(ANGIOGRAPHY, false);
    assert.equal(page.at, 0);
    await page.choose(page.series.options.find((one) => Number(one.dataset.count) === SLICES).value);
    assert.equal(page.at, 2);
  },

  async "an image that cannot be read stops it, and it is said"() {
    const page = new Page();
    await page.settle();
    const option = page.series.options.find((one) => Number(one.dataset.count) === ANGIOGRAPHY);
    page.unreadable.add(`i/${option.value}/4`);
    await page.choose(option.value);
    play(page);
    for (let i = 0; i < 20; i++) { page.run(100); await page.settle(); }
    assert(!playing(page));
    assert.equal(page.at, 4);
    assert.equal(page.$("unreadable").hidden, false);
    // It can go on from there.
    play(page);
    page.run(150);
    assert.equal(page.at, 5);
  },

  async "it does not run after a page that was hidden"() {
    const page = await open(ANGIOGRAPHY);
    play(page);
    page.run(500);
    const { at } = page;
    page.tick(60 * 1000);
    assert((page.at - at + 8) % 8 <= 1, `from ${at} to ${page.at}`);
    page.run(1000);
    assert(playing(page));
  },

  // A reader of screens would say ten numbers a second.
  async "it is quiet while it plays"() {
    const page = await open(ANGIOGRAPHY);
    const live = () => page.$("where").attributes["aria-live"];
    assert.notEqual(live(), "off");
    play(page);
    assert.equal(live(), "off");
    page.click("play");
    assert.notEqual(live(), "off");
    const frame = html.slice(html.indexOf('id="screen"'), html.indexOf('id="tools"'));
    for (const id of ["play", "speed", "pace"]) assert(frame.includes(`id="${id}"`), id + " in full screen");
  },

  async "it stops with the viewer"() {
    const page = await open(ANGIOGRAPHY);
    play(page);
    page.click("close");
    await page.settle();
    assert(!playing(page));
    page.run(1000);
    assert.equal(page.frames.length, 0);
  },
};

await run(checks);
