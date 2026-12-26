// The view of a whole PET: node viewer_overall.mjs ADDRESS
//
// `viewer_overall.rs` starts it and makes the images: 13 slices, one missing.
import assert from "node:assert";
import { Page, run } from "./browser/browser.mjs";

const checks = {
  async "a button goes there and back"() {
    const page = new Page();
    await page.settle();
    assert.equal(page.series.value, "1");
    assert.equal(page.$("overall").hidden, false);
    assert.equal(page.$("overall").textContent, "Vista de conjunto");
    assert.equal(page.$("about-overall").hidden, true);
    page.key("End");
    await page.settle();
    page.click("overall");
    await page.settle();
    assert.equal(page.series.value, "1-all");
    assert.equal(page.world.location.hash, "#1-all");
    assert.equal(page.$("overall").textContent, "Volver a los cortes");
    assert.equal(page.$("about-overall").hidden, false);
    assert.equal(page.where, "1 / 2 · De frente");
    await page.check();
    page.key("ArrowDown");
    await page.settle();
    assert.equal(page.where, "2 / 2 · De lado");
    assert.equal(page.$("slice").attributes["aria-valuetext"], "2 / 2 · De lado");
    await page.check();
    page.click("measure");
    assert.equal(page.$("cannot-measure").hidden, false);
    page.click("measure");
    page.click("overall");
    await page.settle();
    assert.equal(page.series.value, "1");
    // Where the person was.
    assert.equal(page.where, "13 / 13");
    assert.equal(page.$("about-overall").hidden, true);
  },

  async "it says whose it is and what is wrong with its series"() {
    const page = new Page("#1-all");
    await page.settle();
    assert.equal(page.series.value, "1-all");
    assert(page.$("whose").textContent.includes("1. PET"), page.$("whose").textContent);
    assert.equal(page.$("notes").children.filter((one) => !one.hidden).length, 1);
    // The marks are of the slices.
    assert.equal(page.$("marks").children.length, 0);
    assert.equal(page.$("cine").hidden, true);
  },
};

await run(checks);
