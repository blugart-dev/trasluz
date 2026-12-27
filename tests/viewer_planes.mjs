// A series in three planes: node viewer_planes.mjs ADDRESS
//
// `viewer_planes.rs` starts it and makes the images: in "Torax" the value at a
// point is column + 16 row + 256 slice - 1000, and slice 7 is missing.
import assert from "node:assert";
import { Page, run } from "./browser/browser.mjs";

const [COLS, ROWS, SLICES] = [13, 11, 24];
const option = (page, name) => page.series.options.find((one) => one.dataset.about?.startsWith(name)).value;
async function open(name = "Torax", more = {}) {
  const page = new Page(more.hash ?? "", more.tab);
  await page.settle();
  await page.choose(option(page, name));
  page.click("planes");
  await page.settle();
  return [page, page.second, page.third];
}
const shown = (page) => !page.$("screen").hidden;
// Where the lines of the other two are, as parts of the image.
const lines = (page) => {
  const path = page.$("crossing-line").attributes.d, around = page.stage.getBoundingClientRect(), { box } = page;
  return path.split("M").slice(1).map((line) => line.split(/[ L]/).map(Number).map((one, i) => (i % 2
    ? (one + around.top - box.top) / box.height : (one + around.left - box.left) / box.width)));
};
const near = (a, b, most = 1e-6) => assert(a.length === b.length && a.every((one, i) => Math.abs(one - b[i]) < most), `${a} and not ${b}`);
const press = (page, part) => {
  page.stage.fire("pointerdown", page.over(part));
  page.stage.fire("pointerup", page.over(part));
};
const hover = (page, part) => {
  page.stage.fire("pointermove", page.over(part));
  return page.$("value").textContent;
};
const middle = (col, row, cols, rows) => [(col + 0.5) / cols, (row + 0.5) / rows];
const said = (col, row, slice) => (col + 16 * row + 256 * slice - 1000).toLocaleString("es") + " HU";

const checks = {
  async "a series in three planes, and back"() {
    const [page, second, third] = await open();
    assert(shown(page) && shown(second) && shown(third));
    assert(page.$("frame").classList.has("planes") && !page.$("frame").classList.has("two"));
    assert(page.$("choice-b").hidden && page.$("choice-c").hidden && page.$("together").hidden);
    assert.deepEqual([page, second, third].map((one) => one.$("plane").textContent), ["Axial", "Coronal", "Sagital"]);
    assert.deepEqual([page, second, third].map((one) => one.count), [SLICES - 1, ROWS, COLS]);
    assert.deepEqual(["left", "right", "top", "bottom"].map((side) => second.$("side-" + side).textContent), ["R", "L", "H", "F"]);
    assert.deepEqual(["left", "right", "top", "bottom"].map((side) => third.$("side-" + side).textContent), ["A", "P", "H", "F"]);
    assert.equal(page.world.location.hash, `#${page.series.value}+planes`);
    assert.equal(page.$("planes").textContent, "Volver a un plano");
    // Whose it is, next to each one, and what a measurement across is worth.
    assert.equal(second.$("whose").textContent, page.$("whose").textContent);
    assert(second.$("position").textContent.endsWith("Cortes cada 2,5 mm"), second.$("position").textContent);
    assert(!page.$("position").textContent.includes("Cortes cada"));
    assert(!page.$("about-planes").hidden && !page.$("how-to-cross").hidden);

    page.click("planes-c");
    await page.settle();
    assert(shown(page) && !shown(second) && !shown(third));
    assert(!page.$("frame").classList.has("planes"));
    assert.equal(page.$("plane").textContent, "");
    assert.equal(page.world.location.hash, "#" + page.series.value);
    assert(page.requests.includes("rest"), "the program still has all the series in memory");
    assert(page.$("about-planes").hidden && page.$("crossing-line").attributes.d === "");
    // Nothing more is asked for the ones that are not seen.
    const before = page.requests.length;
    page.key("Home");
    await page.settle();
    assert(page.requests.slice(before).every((route) => route.startsWith(`i/${page.series.value}/`)));
  },

  async "the cross is the same point in the three"() {
    const [page, second, third] = await open();
    // On the slice: column 9, row 2.
    press(page, middle(9, 2, COLS, ROWS));
    await page.settle();
    assert.equal(second.at, 2);
    assert.equal(third.at, 9);
    let slice = page.at + (page.at > 6 ? 1 : 0);
    const [a, b] = lines(page);
    near(a, [0, 2.5 / ROWS, 1, 2.5 / ROWS]);
    near(b, [9.5 / COLS, 0, 9.5 / COLS, 1]);
    // The head is up.
    near(lines(second)[0], [0, (SLICES - slice - 0.5) / SLICES, 1, (SLICES - slice - 0.5) / SLICES]);
    near(lines(second)[1], [9.5 / COLS, 0, 9.5 / COLS, 1]);
    near(lines(third)[1], [2.5 / ROWS, 0, 2.5 / ROWS, 1]);
    // From the front: column 4, slice 20. The one touched stays.
    press(second, middle(4, SLICES - 1 - 20, COLS, SLICES));
    await page.settle();
    assert.deepEqual([page.at, second.at, third.at], [19, 2, 4]);
    // The value there is the same in the three.
    assert.equal(hover(page, middle(4, 2, COLS, ROWS)), said(4, 2, 20));
    assert.equal(hover(second, middle(4, 3, COLS, SLICES)), said(4, 2, 20));
    assert.equal(hover(third, middle(2, 3, ROWS, SLICES)), said(4, 2, 20));
    // And from the side: row 10, slice 1, dragging.
    third.drag(third.over(middle(5, 5, ROWS, SLICES)), third.over(middle(10, SLICES - 2, ROWS, SLICES)));
    await page.settle();
    assert.deepEqual([page.at, second.at, third.at], [1, 10, 4]);
    // The wheel and the keys still go through the images, and the lines follow.
    second.wheel(-100);
    await page.settle();
    assert.equal(second.at, 9);
    near(lines(page)[0], [0, 9.5 / ROWS, 1, 9.5 / ROWS]);
    page.key("Home");
    await page.settle();
    assert.equal(second.at, 0, "the keys are not of the one that was touched");
  },

  async "where a slice is missing nothing is said to be there"() {
    const [page, second] = await open();
    const row = SLICES - 1 - 7;
    const [band] = second.$("missing").children;
    assert.equal(second.$("missing").children.length, 1);
    near([band.style.top, band.style.height, band.style.left, band.style.width].map(parseFloat),
      [100 * row / SLICES, 100 / SLICES, 0, 100]);
    assert.equal(hover(second, middle(3, row, COLS, SLICES)), "");
    assert.notEqual(hover(second, middle(3, row - 1, COLS, SLICES)), "");
    for (let y = 0; y < SLICES; y++) {
      for (let x = 0; x < COLS; x++) assert.equal(second.pixels[4 * (y * COLS + x) + 3], y === row ? 0 : 255);
    }
    assert.equal(page.$("missing").children.length, 0);
    // An area does not count it: three rows of four pixels, and one is not there.
    page.click("rectangle-b");
    second.drag(second.over([2 / COLS, (row - 1) / SLICES]), second.over([6 / COLS, (row + 2) / SLICES]));
    assert(second.listed[0].includes("píxeles: 8."), second.listed[0]);
    // The nearest slice, and not one that there is not.
    page.click("rectangle-b");
    press(second, middle(3, row, COLS, SLICES));
    await page.settle();
    assert([6, 7].includes(page.at));
  },

  async "what is chosen in one is for the three"() {
    const [page, second, third] = await open();
    page.$("windows").children[1].fire("click");
    await page.settle();
    for (const one of [page, second, third]) {
      assert.equal(Number(one.$("width").value), 1500);
      assert.equal(Number(one.$("level").value), -600);
    }
    // Drawn so too: -1350 to 150.
    const value = 3 + 16 * second.at + 256 * 23 - 1000;
    assert(Math.abs(second.pixels[4 * 3] - Math.min(255, (value + 1350) / 1500 * 255)) <= 1);
    page.click("invert-c");
    await page.settle();
    assert.equal(page.$("invert").attributes["aria-pressed"], "true");
    page.click("measure");
    assert.equal(third.$("measure").attributes["aria-pressed"], "true");
    // To measure is not to move the cross. Ten rows of 0.75 mm, and 4 slices of 2.5.
    const before = [page.at, second.at];
    third.drag(third.over([0, 0]), third.over([4 / ROWS, 0]));
    assert.equal(third.reading, "≈ 3,0 mm");
    third.drag(third.over([0, 0]), third.over([0, 4 / SLICES]));
    assert.equal(third.reading, "≈ 10,0 mm");
    assert.deepEqual([page.at, second.at], before);
    page.click("reset-b");
    await page.settle();
    assert.notEqual(Number(page.$("width").value), 1500);
  },

  // The slices have the large place until another one is wanted there.
  async "any of the three can be the large one"() {
    const [page, second, third] = await open(), frame = page.$("frame").classList;
    const large = () => ["", "-b", "-c"].filter((suffix) => page.$("larger" + suffix).hidden);
    assert.deepEqual(large(), [""]);
    assert(!frame.has("large-b") && !frame.has("large-c"));
    second.click("larger");
    assert.deepEqual(large(), ["-b"]);
    assert(frame.has("large-b") && !frame.has("large-c"));
    third.click("larger");
    assert.deepEqual(large(), ["-c"]);
    assert(!frame.has("large-b") && frame.has("large-c"));
    page.click("larger");
    assert.deepEqual(large(), [""]);
    // Alone there is nothing to choose, and next time it is as always.
    second.click("larger");
    page.click("planes");
    await page.settle();
    assert(page.$("larger").hidden && !frame.has("large-b"));
    page.click("compare");
    await page.settle();
    assert(page.$("larger").hidden && second.$("larger").hidden);
  },

  async "another series, also one that cannot be cut"() {
    const [page, second, third] = await open();
    await page.choose(option(page, "Rodilla"));
    assert.deepEqual([page, second, third].map((one) => one.$("plane").textContent), ["Coronal", "Sagital", "Axial"]);
    assert.equal(third.$("side-top").textContent, "A");
    await page.choose(option(page, "Pocos"));
    assert(!shown(second) && !shown(third) && page.$("planes").hidden && page.$("no-planes").hidden);
    await page.check();
    await page.choose(option(page, "Desigual"));
    assert(page.$("planes").hidden && !page.$("no-planes").hidden);
    await page.choose(option(page, "Torax"));
    assert(!page.$("planes").hidden && page.$("no-planes").hidden && !shown(second));
  },

  async "the address leads to the three, and comparing is another thing"() {
    const [page] = await open();
    const { hash } = page.world.location;
    const again = new Page(hash);
    await again.settle();
    assert(shown(again.third) && again.third.series.value.endsWith("-sag"));
    // To two series, with the list whole again.
    again.click("compare-b");
    await again.settle();
    assert(!shown(again.third) && shown(again.second) && again.$("frame").classList.has("two"));
    assert.equal(again.second.series.children.length, again.series.children.length);
    assert.equal(again.second.$("plane").textContent, "");
    assert(!again.$("choice-b").hidden && again.$("planes").hidden);
    await again.second.check();
    again.click("compare");
    await again.settle();
    assert(!shown(again.second) && !again.$("planes").hidden);
    // One that cannot be is seen alone.
    const alone = new Page(`#${option(page, "Pocos")}+planes`);
    await alone.settle();
    assert(!shown(alone.second));
    await alone.check();
  },

  async "a cut that does not come says so"() {
    const page = new Page();
    await page.settle();
    await page.choose(option(page, "Torax"));
    const name = `i/${page.series.value}-cor/`;
    for (let at = 0; at < ROWS; at++) page.unreadable.add(name + at);
    page.click("planes");
    await page.settle();
    assert(!page.second.$("unreadable").hidden && page.third.$("unreadable").hidden);
    assert.equal(page.second.$("missing").children.length, 0);
    press(page.second, [0.5, 0.5]);
    press(page.third, [0.5, 0.5]);
    await page.settle();
  },
};
await run(checks);
