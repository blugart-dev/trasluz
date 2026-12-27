// What a professional does with an image: node viewer_tools.mjs ADDRESS
//
// `viewer_tools.rs` starts it and makes the images.
import assert from "node:assert";
import { html, Page, run, STAGE } from "./browser/browser.mjs";

// The series by its description, as the page is told of them.
async function open(name) {
  const page = new Page();
  await page.settle();
  const option = page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all"));
  assert(option, "no " + name);
  await page.choose(option.value);
  return page;
}
const number = (page, id) => Number(page.$(id).value);
const said = (value, digits) => value.toLocaleString("es", { maximumFractionDigits: digits });
const close = (a, b, by = 1e-9) => assert(Math.abs(a - b) <= by, `${a} and not ${b}`);
const type = (page, id, value) => { page.$(id).value = value; page.$(id).fire("change"); };
const letters = (page) => ["left", "right", "top", "bottom"].map((side) => page.$("side-" + side).textContent);

const checks = {
  async "each series says what it is and from when"() {
    const page = await open("Torax");
    assert.equal(page.$("about").textContent, "Torax 1.0 · 2024-02-29");
    assert.equal(page.$("about").hidden, false);
    assert(html.includes("Torax 1.0</option>"));
    const eco = await open("Eco");
    assert.equal(eco.$("about").textContent, "Eco con escala");
    // One that says nothing does not keep what was said of another.
    const silent = page.series.options.find((one) => !("about" in one.dataset));
    await page.choose(silent.value);
    assert.equal(page.$("about").hidden, true);
  },

  async "the sides have letters only if they are known"() {
    const page = await open("Torax");
    assert.deepEqual(letters(page), ["R", "L", "A", "P"]);
    const other = page.series.options.find((one) => one.dataset.about?.startsWith("Eco"));
    page.series.value = other.value;
    page.series.fire("change");
    // Not even while the image arrives.
    assert.deepEqual(letters(page), ["", "", "", ""]);
    await page.settle();
    assert.deepEqual(letters(page), ["", "", "", ""]);
    const pet = await open("Cuerpo");
    pet.click("overall");
    await pet.settle();
    assert.deepEqual(letters(pet), ["R", "L", "H", "F"]);
    pet.key("ArrowDown");
    await pet.settle();
    assert.deepEqual(letters(pet), ["A", "P", "H", "F"]);
  },

  async "the value under the pointer is that of the image"() {
    let tried = 0;
    for (const [name, digits] of [["Torax", 0], ["Cuerpo", 2]]) {
      const page = await open(name), out = page.$("value");
      const image = await page.image();
      for (const zoom of [0, 3, 2]) {
        for (let i = 0; i < zoom; i++) page.key("+");
        for (const [x, y] of [[0.5, 0.5], [0.41, 0.63], [0.55, 0.37]]) {
          const spot = page.over([x, y]);
          page.stage.fire("pointermove", spot);
          const at = Math.floor(y * image.height) * image.width + Math.floor(x * image.width);
          assert.equal(out.textContent, `${said(image.raw[at] * image.slope + image.intercept, digits)} ${image.unit}`);
          tried++;
        }
      }
      // The hand is still, and the image is another.
      const before = out.textContent;
      page.key("ArrowDown");
      await page.settle();
      const next = await page.image(), [x, y] = page.under(page.over([0.55, 0.37]));
      const at = Math.floor(y * next.height) * next.width + Math.floor(x * next.width);
      assert.equal(out.textContent, `${said(next.raw[at] * next.slope + next.intercept, digits)} ${next.unit}`);
      assert.notEqual(out.textContent, before);
      page.key("0");
      page.stage.fire("pointermove", { clientX: STAGE.left + 1, clientY: STAGE.top + 1 });
      assert.equal(out.textContent, "", "it is not over the image");
      page.stage.fire("pointermove", page.middle);
      assert.notEqual(out.textContent, "");
      page.stage.fire("pointerleave");
      assert.equal(out.textContent, "");
    }
    assert.equal(tried, 18);
    const color = await open("Eco");
    color.stage.fire("pointermove", color.middle);
    assert.equal(color.$("value").textContent, "", "colours are not values");
  },

  async "the window is seen and written"() {
    const page = await open("Torax");
    const { low, high } = await page.check();
    close(number(page, "width"), high - low);
    close(number(page, "level"), (high + low) / 2);
    assert.equal(page.$("unit").textContent, "HU");
    type(page, "width", 80);
    type(page, "level", 40);
    await page.check({ low: 0, high: 80 });
    // As the buttons, it stays from one image to another.
    page.key("ArrowDown");
    await page.settle();
    await page.check({ low: 0, high: 80 });
    // What cannot be is not taken.
    for (const wrong of ["", "0", "-5", "wide"]) {
      type(page, "width", wrong);
      assert.equal(number(page, "width"), 80, "width " + wrong);
    }
    type(page, "level", "");
    assert.equal(page.$("level").value, "40");
    await page.check({ low: 0, high: 80 });
    // The rest of the controls say what they do.
    await page.slide("contrast", 25);
    close(number(page, "width"), 40);
    close(number(page, "level"), 40);
    await page.slide("brightness", 50);
    close(number(page, "level"), 0);
    await page.check({ low: -20, high: 20 });
    const button = page.$("windows").children.find((one) => one.dataset.low === "-1350");
    button.fire("click");
    assert.deepEqual([number(page, "width"), number(page, "level")], [1500, -600]);
    type(page, "width", 1400);
    assert.equal(button.attributes["aria-pressed"], "false");
    await page.check({ low: -1300, high: 100 });
    page.click("reset");
    await page.check();
    close(number(page, "width"), high - low);
    // Keys write in them, and are not for the images.
    const place = page.where;
    for (const name of ["1", "0", "-", "ArrowUp", " "]) assert(!page.key(name, page.$("width")).prevented, name);
    assert.equal(page.where, place);
    // In colour there is none.
    const color = await open("Eco");
    assert.equal(color.$("levels").hidden, true);
  },

  async "the right button changes the window and not the image"() {
    const page = await open("Torax"), { at } = page;
    type(page, "width", 400);
    type(page, "level", 40);
    const from = page.middle, by = (x, y) => ({ clientX: from.clientX + x, clientY: from.clientY + y });
    page.drag(from, by(100, 0), { button: 2 });
    const width = number(page, "width");
    assert(width > 420, "width " + width);
    assert.equal(number(page, "level"), 40);
    page.drag(from, by(0, -100), { button: 2 });
    assert(number(page, "level") > 60, "level " + number(page, "level"));
    assert.equal(number(page, "width"), width);
    page.drag(from, by(-5000, 0), { button: 2 });
    assert(number(page, "width") > 0);
    assert.equal(page.at, at);
    assert(page.stage.fire("contextmenu").prevented, "the menu would be in the way");
    page.click("measure");
    page.drag(from, by(60, 60), { button: 2 });
    assert.equal(page.reading, "");
    assert.equal(page.at, at);
  },

  async "it can be seen in negative"() {
    const page = await open("Cuerpo");
    await page.slide("brightness", 30);
    const plain = [...page.pixels], level = number(page, "level");
    page.click("invert");
    assert.equal(page.$("invert").attributes["aria-pressed"], "true");
    assert(page.pixels.every((one, i) => i % 4 === 3 || Math.abs(one - (255 - plain[i])) <= 1));
    close(number(page, "level"), level, 1e-9);
    // Lighter is lighter there too.
    const { mean } = page;
    await page.slide("brightness", Number(page.$("brightness").value) + 20);
    assert(page.mean > mean, `${page.mean} ${mean}`);
    page.click("invert");
    page.click("reset");
    await page.check();
    page.click("invert");
    page.click("reset");
    assert.equal(page.$("invert").attributes["aria-pressed"], "false");
    await page.check();
  },

  async "a PET says its uptake, or why not"() {
    const page = await open("Cuerpo");
    await page.check({ low: 0, high: 7 });
    assert.equal(page.$("unit").textContent, "SUVbw");
    assert.equal(page.$("about-suv").hidden, false);
    assert.equal(page.$("no-suv").hidden, true);
    const without = await open("Sin dosis");
    assert.equal(without.$("unit").textContent, "Bq/ml");
    assert.equal(without.$("about-suv").hidden, true);
    assert.equal(without.$("no-suv").hidden, false);
    // Which datum it is, and not only that something is missing.
    assert.match(without.$("no-suv").textContent, /^Sin SUV: .*\(PatientWeight\)/);
    const ct = await open("Torax");
    assert(ct.$("about-suv").hidden && ct.$("no-suv").hidden);
  },

  async "an ultrasound is measured where it has a scale"() {
    const page = await open("Eco con escala"), { where } = page;
    const image = await page.image(), hint = (id) => !page.$(id).hidden;
    page.click("measure");
    assert(hint("how-to-measure") && !hint("cannot-measure") && !hint("outside-scale"));
    // Pixels of the image, of 100 by 120.
    const spot = (x, y) => page.over([x / image.width, y / image.height]);
    page.drag(spot(20, 30), spot(80, 70));
    // 60 across of 0.1 mm, and 40 down of 0.2.
    assert.equal(page.reading, "≈ 10,0 mm");
    page.drag(spot(20, 30), spot(20, 60));
    assert.equal(page.reading, "≈ 6,0 mm");
    // Beyond where that scale is there is no number: the line goes where the hand
    // does, it is said, and nothing stays. However fast the hand goes.
    const kept = page.readings;
    for (const by of [59, 20, 1]) {
      page.stage.fire("pointerdown", spot(60, 50));
      for (let x = 60 + by; x < 119; x += by) page.stage.fire("pointermove", spot(x, 50));
      page.stage.fire("pointermove", spot(119, 50));
      const [, end] = page.line;
      close(end.clientX, spot(119, 50).clientX, 1e-6);
      assert.deepEqual(page.readings, kept, "a number of another line");
      assert(hint("outside-scale"), "it does not say why");
      page.stage.fire("pointerup", spot(119, 50));
      assert.deepEqual([page.readings, page.listed], [kept, kept]);
      assert(hint("outside-scale"), "it is gone before it is read");
    }
    // Back inside, it is measured again.
    page.stage.fire("pointerdown", spot(60, 50));
    page.stage.fire("pointermove", spot(119, 50));
    page.stage.fire("pointermove", spot(100, 50));
    assert.equal(page.reading, "≈ 4,0 mm");
    assert(!hint("outside-scale"));
    page.stage.fire("pointerup", spot(100, 50));
    assert.equal(page.reading, "≈ 4,0 mm");
    // A trace has no millimetres.
    for (const from of [spot(50, 90), spot(3, 3)]) {
      page.drag(from, spot(50, 50));
      assert.equal(page.reading, "≈ 4,0 mm", "what there was is still there");
      assert(hint("outside-scale"));
    }
    page.drag(spot(20, 30), spot(20, 60));
    assert(!hint("outside-scale"));
    // Neither from a part with another scale over it, nor into it.
    page.drag(spot(40, 25), spot(32, 25));
    const edge = page.reading;
    page.drag(spot(40, 25), spot(25, 25));
    assert.equal(page.reading, edge);
    assert(hint("outside-scale"));
    // Nor through it, with both ends where they can be.
    page.drag(spot(40, 25), spot(12, 25));
    assert.equal(page.reading, edge);
    assert(hint("outside-scale"));
    page.drag(spot(25, 25), spot(50, 50));
    assert.equal(page.reading, edge);
    assert(hint("outside-scale"));
    assert.equal(page.where, where);
    page.click("measure");
    assert(!hint("outside-scale") && !hint("how-to-measure"));
  },

  // Whatever the image is, who measures does not want another.
  async "with the ruler a drag never changes the image"() {
    let without = 0;
    const page = new Page();
    await page.settle();
    page.click("measure");
    for (const { value } of page.series.options) {
      await page.choose(value);
      if (page.count < 2) continue;
      const { where } = page, { clientX, clientY } = page.middle;
      for (const pointerType of ["mouse", "touch"]) {
        for (const [x, y] of [[0, -150], [0, 150], [250, 0], [-390, -190]]) {
          page.drag(page.middle, { clientX: clientX + x, clientY: clientY + y }, { pointerType });
          page.drag({ clientX: STAGE.left + 3, clientY: STAGE.top + 3 }, { clientX, clientY: clientY + y }, { pointerType });
        }
      }
      assert.equal(page.where, where, "series " + value);
      without += !page.$("cannot-measure").hidden;
      // The rest of the ways are still there.
      page.wheel(page.at ? -100 : 100);
      assert.notEqual(page.where, where);
    }
    assert(without > 0, "all can be measured");
    // Nor with one that cannot be read.
    await page.choose(page.series.options[0].value);
    page.unreadable.add(`i/${page.series.value}/0`);
    const again = new Page("#" + page.series.value);
    again.unreadable = page.unreadable;
    await again.settle();
    again.key("Home");
    again.click("measure");
    await again.settle();
    again.drag(again.middle, { clientX: again.middle.clientX, clientY: STAGE.top });
    assert.equal(again.at, 0);
  },
};

await run(checks);
