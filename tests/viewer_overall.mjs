// The view of a whole PET: node viewer_overall.mjs ADDRESS
//
// `viewer_overall.rs` starts it and makes the images: 13 slices, one missing.
import assert from "node:assert";
import { html, Page, run } from "./browser/browser.mjs";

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

  // The height of a point is a slice: 14 rows, from the head, and slice 4 is missing.
  async "a click goes to the slice of that height"() {
    const page = new Page("#1-all");
    await page.settle();
    const press = async (part, more = {}) => {
      page.stage.fire("pointerdown", { ...page.over(part), ...more });
      page.stage.fire("pointerup", { ...page.over(part), ...more });
      await page.settle();
    };
    for (const [row, view] of [[0, 0], [3, 1], [8, 0], [10, 1], [13, 0]]) {
      await page.choose("1-all");
      if (page.at !== view) {
        page.key(view ? "End" : "Home");
        await page.settle();
      }
      await press([0.3, (row + 0.5) / 14]);
      assert.equal(page.series.value, "1", "row " + row);
      assert.equal(page.world.location.hash, "#1");
      // From the feet, 3 mm each: its place is said next to it.
      const feet = 13 - row, mm = Math.abs(feet * 3).toLocaleString("es", { minimumFractionDigits: 1 });
      assert(page.$("position").textContent.includes(mm + " mm"), `${page.$("position").textContent} and not ${mm}`);
      await page.check();
    }
    // Where one is missing, one next to it, and it is said.
    await page.choose("1-all");
    await press([0.5, 9.5 / 14]);
    assert.equal(page.$("gap").hidden, false);
    // Enlarged too, and dragging is still dragging.
    await page.choose("1-all");
    page.key("Home");
    await page.settle();
    page.key("+"); page.key("+");
    page.drag(page.middle, { clientX: page.middle.clientX, clientY: page.middle.clientY + 30 });
    assert.equal(page.series.value, "1-all");
    const row = Math.floor(page.under(page.middle)[1] * 14);
    page.stage.fire("pointerdown", page.middle);
    page.stage.fire("pointerup", page.middle);
    await page.settle();
    assert.equal(page.series.value, "1");
    const mm = ((13 - row) * 3).toLocaleString("es", { minimumFractionDigits: 1 });
    assert(page.$("position").textContent.includes(mm + " mm"), page.$("position").textContent);
    // The second click of two does not enlarge what the first one led to.
    page.stage.fire("pointerdown", page.middle);
    page.stage.fire("pointerup", page.middle);
    page.stage.fire("dblclick", page.middle);
    assert(Math.abs(page.zoom - 1) < 1e-9);
    page.stage.fire("pointerdown", page.middle);
    page.stage.fire("pointerup", page.middle);
    page.stage.fire("pointerdown", page.middle);
    page.stage.fire("pointerup", page.middle);
    page.stage.fire("dblclick", page.middle);
    assert(page.zoom > 2);
    // Neither who measures, nor the other buttons, nor two fingers, go anywhere.
    await page.choose("1-all");
    page.click("measure");
    await press([0.5, 0.5]);
    page.click("measure");
    await press([0.5, 0.5], { button: 1 });
    await press([0.5, 0.5], { button: 2 });
    const spot = page.over([0.5, 0.5]);
    page.stage.fire("pointerdown", { ...spot, pointerId: 1 });
    page.stage.fire("pointerdown", { ...spot, pointerId: 2 });
    page.stage.fire("pointerup", { ...spot, pointerId: 1 });
    page.stage.fire("pointerup", { ...spot, pointerId: 2 });
    await page.settle();
    assert.equal(page.series.value, "1-all");
    assert(html.includes("Pulse en un punto para ir al corte de esa altura."), "it is not said");
    // A click on a slice is nothing.
    await page.choose("1");
    const { where } = page;
    await press([0.5, 0.2]);
    assert.equal(page.where, where);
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
