// The marks where images are missing: node viewer_gaps.mjs ADDRESS
//
// `viewer_gaps.rs` starts it and makes the images: 16 slices, with two missing
// between 5 and 6, a damaged one between 6 and 7 and another after the last;
// and a series of 5 with nothing wrong.
import assert from "node:assert";
import { html, Page, run } from "./browser/browser.mjs";

const MISSING = "Entre las imágenes 5 y 6: faltan 2 cortes.";
const DAMAGED = "Entre las imágenes 6 y 7: 1 imagen no se abre.";
const LAST = "Después de la última imagen: 1 imagen no se abre.";

async function open(count = 16) {
  const page = new Page();
  await page.settle();
  await page.choose(page.series.options.find((one) => Number(one.dataset.count) === count).value);
  return page;
}
const said = (page) => (page.$("gap").hidden ? "" : page.$("gap").textContent);
const jump = (page, to) => { page.$("slice").value = to; page.$("slice").fire("input"); };

const checks = {
  async "the marks are where the images are missing"() {
    const page = await open(), marks = page.$("marks").children;
    assert.equal(marks.length, 3);
    // Part of the way from the first to the last, and between two of them.
    const places = marks.map((mark) => parseFloat(mark.style.left.match(/\* ([\d.]+)\)/)[1]));
    [4.5 / 15, 5.5 / 15, 1].forEach((place, i) => assert(Math.abs(places[i] - place) < 1e-3, places));
    assert.equal(page.$("how-to-gaps").hidden, false);
    assert.equal(page.$("marks").attributes["aria-hidden"], "true");
  },

  async "who arrives there is told"() {
    const page = await open();
    page.key("Home");
    // To get here it has gone past some.
    assert.equal(said(page), MISSING + " " + DAMAGED);
    page.key("ArrowDown");
    page.key("ArrowUp");
    const seen = [];
    for (let i = 0; i < 16; i++) { seen.push(said(page)); page.key("ArrowDown"); }
    const expected = Array(16).fill("");
    expected[4] = MISSING;
    expected[5] = MISSING + " " + DAMAGED;
    expected[6] = DAMAGED;
    expected[15] = LAST;
    assert.deepEqual(seen, expected);
  },

  async "and who goes past it in one step"() {
    const page = await open();
    jump(page, 2);
    page.key("ArrowDown");
    assert.equal(said(page), "", "nothing here, and nothing on the way");
    jump(page, 13);
    assert.equal(said(page), MISSING + " " + DAMAGED);
    page.key("ArrowDown");
    assert.equal(said(page), "", "it is behind");
    jump(page, 7);
    assert.equal(said(page), DAMAGED, "the image next to it says more than the way");
    jump(page, 1);
    assert.equal(said(page), MISSING + " " + DAMAGED);
    // The page opens in the middle: nobody has gone past anything.
    const other = await open();
    assert.equal(other.at, 8);
    assert.equal(said(other), "");
  },

  async "only of the series that has them"() {
    const page = await open();
    jump(page, 5);
    assert.equal(said(page), MISSING);
    await page.choose(page.series.options.find((one) => Number(one.dataset.count) === 5).value);
    assert.equal(said(page), "");
    assert.equal(page.$("marks").children.length, 0);
    assert.equal(page.$("how-to-gaps").hidden, true);
    for (let i = 0; i < 5; i++) { page.key("ArrowUp"); assert.equal(said(page), ""); }
  },

  // On the image, where the person looks, also in full screen.
  async "it is on the image, and does not stop measuring"() {
    const stage = html.slice(html.indexOf('id="stage"'), html.indexOf('id="slices"'));
    assert(stage.includes('id="gap"'));
    const page = await open();
    jump(page, 5);
    await page.settle();
    page.click("measure");
    page.drag(page.middle, { clientX: page.middle.clientX + 90, clientY: page.middle.clientY });
    assert(page.$("distance").textContent.startsWith("≈ "));
    assert.equal(said(page), MISSING);
    await page.check();
  },

  // What the reasons already say is not said again under the controls.
  async "what is already said takes no room"() {
    const page = await open();
    assert(page.$("notes").classList.contains("told"));
    const shown = page.$("notes").children.filter((one) => !one.hidden);
    assert.equal(shown.length, 1, "in full screen it is needed");
  },
};

await run(checks);
