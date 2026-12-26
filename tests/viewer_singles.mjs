// What the page does with the single images of a study, which are of one series
// each: node viewer_singles.mjs ADDRESS
//
// `viewer_singles.rs` starts it and makes the images.
import assert from "node:assert";
import { html, Page, run } from "./browser/browser.mjs";

const group = (page) => page.series.options.find((option) => "parts" in option.dataset);
const partsOf = (page) => JSON.parse(group(page).dataset.parts);
// What the screen has, compared with what the viewer says of that series.
async function check(page, number) {
  const route = `i/${number}/0`;
  assert(page.requests.includes(route), "it has not asked for " + route);
  const image = await page.image(route);
  await page.check(undefined, image);
  return image;
}

const checks = {
  async "it opens at what is most useful"() {
    const page = new Page();
    await page.settle();
    assert("selected" in page.option.attributes);
    assert(!("parts" in page.option.dataset));
    assert.equal(page.count, 12);
    assert(!page.$("how-to-turn").hidden);
    await page.check();
  },

  async "each image is of its series"() {
    const page = new Page();
    const parts = partsOf(page);
    assert.equal(parts.length, 4);
    await page.choose(group(page).value);
    assert.equal(page.where, "1 / 4");
    const seen = new Set();
    for (const [index, [number, whose, ct]] of parts.entries()) {
      assert.equal(page.$("whose").textContent, whose);
      assert(whose.startsWith("Paciente 1 · Estudio 1 · " + number + ". "), whose);
      assert(!page.$("whose").className.includes("alone"));
      assert(page.$("whose").className.includes("p1"));
      assert.equal(page.$("windows").hidden, !ct);
      assert(page.$("slice").attributes["aria-valuetext"].includes(whose));
      await check(page, number);
      seen.add(page.mean);
      assert.equal(page.where, `${index + 1} / 4`);
      page.key("ArrowDown");
      await page.settle();
    }
    // Nothing failed, so nothing was tried again.
    assert.deepEqual(page.waits, []);
    assert(parts.some(([, , ct]) => ct) && parts.some(([, , ct]) => !ct));
    assert.equal(page.at, 3);
  },

  // The brightness, the zoom and the line that suit one say nothing of the next.
  async "nothing of one image stays in the next"() {
    const page = new Page();
    await page.choose(group(page).value);
    const parts = partsOf(page), at = parts.findIndex(([, , ct]) => ct);
    for (let i = 0; i < at; i++) { page.key("ArrowDown"); await page.settle(); }
    page.$("windows").children[2].fire("click");
    await page.slide("brightness", 40);
    page.click("zoom-in");
    assert(page.zoom > 1);
    const way = at + 1 < parts.length ? "ArrowDown" : "ArrowUp";
    page.key(way);
    await page.settle();
    assert(Math.abs(page.zoom - 1) < 1e-9);
    assert.equal(Number(page.$("brightness").value), 0);
    assert(page.$("windows").children.every((one) => one.attributes["aria-pressed"] === "false"));
    await check(page, parts[page.at][0]);
  },

  async "while the next one comes, the last one is not under its name"() {
    const page = new Page(), parts = partsOf(page);
    await page.settle();
    page.unreadable.add(`i/${parts[1][0]}/0`);
    page.series.value = group(page).value;
    page.series.fire("change");
    page.key("ArrowDown");
    assert(page.canvas.classList.has("absent") && !page.$("loading").hidden);
    assert.equal(page.$("whose").textContent, parts[1][1]);
    await page.settle();
    assert(!page.$("unreadable").hidden && page.canvas.classList.has("absent"));
    page.key("ArrowDown");
    await page.settle();
    assert(page.$("unreadable").hidden);
    await check(page, parts[2][0]);
  },

  async "what is said of one is said with it"() {
    const page = new Page();
    await page.choose(group(page).value);
    const said = page.$("notes").children.map((notes) => notes.dataset.series);
    let found = 0;
    for (const [number] of partsOf(page)) {
      const seen = page.$("notes").children.filter((notes) => !notes.hidden);
      assert.deepEqual(seen.map((notes) => notes.dataset.series), said.filter((one) => one === number));
      assert.equal(page.$("notes").hidden, !seen.length);
      found += seen.length;
      page.key("ArrowDown");
      await page.settle();
    }
    assert.equal(found, 1);
  },

  // The links of the report have the number of the series.
  async "the address of a series leads to its image"() {
    const parts = partsOf(new Page());
    for (const [index, [number, whose]] of parts.entries()) {
      const storage = new Map();
      const page = new Page("#" + number, storage);
      await page.settle();
      assert.equal(page.series.value, group(page).value);
      assert.equal(page.at, index);
      assert.equal(page.$("whose").textContent, whose);
      await check(page, number);
      // And back from the report, to where one was.
      const again = new Page(page.world.location.hash, storage);
      await again.settle();
      assert.equal(again.at, index);
      assert.equal(again.$("whose").textContent, whose);
    }
  },

  async "the other series are as they were"() {
    const page = new Page();
    await page.settle();
    const first = page.series.value;
    await page.choose(group(page).value);
    await page.choose(first);
    assert.equal(page.at, 6);
    await page.check();
    page.key("ArrowDown");
    await page.settle();
    await page.check();
    const alone = page.series.options.at(-1);
    await page.choose(alone.value);
    assert.equal(page.$("whose").textContent, alone.dataset.whose);
    assert(alone.dataset.whose.startsWith("Paciente 2"));
    // There is nothing to go through.
    assert(page.$("how-to-move").hidden && page.$("how-to-turn").hidden);
    await page.check();
  },

  async "the close button closes it"() {
    const page = new Page();
    await page.settle();
    page.click("close");
    await page.settle();
    assert(page.root.classList.has("closed"));
    assert(html.length);
  },
};

await run(checks);
