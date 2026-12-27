// A PET in colour over a CT: node viewer_fusion.mjs ADDRESS
//
// `viewer_fusion.rs` starts it and makes the images: "Cuerpo" goes over "Torax",
// and not over "Otro".
import assert from "node:assert";
import { Page, run } from "./browser/browser.mjs";

const address = process.argv[2];
const option = (page, name) => page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all")).value;
async function open(name = "Torax", more = {}) {
  const page = new Page(more.hash ?? "", more.tab);
  await page.settle();
  await page.choose(option(page, name));
  return page;
}
const pick = async (page, value) => {
  page.$("pet").value = value;
  page.$("pet").fire("change");
  await page.settle();
};
async function over(page) {
  const buffer = await (await fetch(new URL(`f/${page.$("pet").value}/${page.series.value}/${page.at}`, address))).arrayBuffer();
  const head = new Float64Array(buffer, 0, 13), from = 104 + head[12], count = head[0] * head[1];
  const smooth = new Uint16Array(buffer, from + 4 * count, count);
  return { own: new Float32Array(buffer, from, count), smooth: Array.from(smooth, (one) => one * head[4] + head[5]) };
}
const hot = (part) => [3 * part, 3 * part - 1, 3 * part - 2].map((one) => 255 * Math.max(0, Math.min(1, one)));

// Each pixel is the grey one of the CT, with this much of the colour of the PET.
async function check(page, { white = 7, strength = 60 } = {}) {
  const ct = await page.image(), pet = await over(page);
  let coloured = 0, grey = 0;
  for (let i = 0; i < ct.raw.length; i++) {
    const value = ct.raw[i] * ct.slope + ct.intercept;
    const level = Math.max(0, Math.min(255, (value - ct.low) / (ct.high - ct.low) * 255));
    const part = Math.max(0, Math.min(1, pet.smooth[i] / white));
    const much = Number.isNaN(pet.own[i]) ? 0 : strength / 100 * Math.min(1, 4 * part);
    const expected = hot(part).map((one) => level * (1 - much) + one * much);
    const drawn = [...page.pixels.slice(4 * i, 4 * i + 3)];
    // The colours are in 256 steps, of up to three levels each.
    assert(drawn.every((one, side) => Math.abs(one - expected[side]) <= 3.5), `pixel ${i}: ${drawn} and not ${expected}`);
    if (Number.isNaN(pet.own[i])) grey++;
    else coloured++;
  }
  assert(coloured > 50 && (grey > 10 || !page.series.value.includes("-")), `${coloured} ${grey}`);
}

const checks = {
  async "it is offered only over what is in the same place"() {
    const page = await open();
    assert(!page.$("fusion").hidden && page.$("about-fusion").hidden && page.$("scale").hidden);
    // Of a PET that is not there, there is nothing to change.
    assert(page.$("pet-look").hidden);
    assert.equal(page.$("pet").children.length, 2);
    assert(page.$("pet").children[1].textContent.endsWith("Cuerpo"));
    await page.check();
    assert(!page.requests.some((route) => route.startsWith("f/")));
    for (const name of ["Otro", "Cuerpo"]) {
      await page.choose(option(page, name));
      assert(page.$("fusion").hidden, name);
      await page.check();
    }
  },

  async "colour over grey, with its scale and a warning"() {
    const page = await open();
    await pick(page, option(page, "Cuerpo"));
    await check(page);
    assert(!page.$("about-fusion").hidden && page.$("about-fusion").textContent !== null);
    assert(!page.$("scale").hidden && !page.$("pet-look").hidden);
    assert.equal(page.$("scale-text").textContent, "0 – 7 SUVbw");
    // More of it, and white from another value.
    await page.slide("strength", 100);
    await check(page, { strength: 100 });
    page.$("most").value = 3;
    page.$("most").fire("change");
    await check(page, { strength: 100, white: 3 });
    assert.equal(page.$("scale-text").textContent, "0 – 3 SUVbw");
    page.$("most").value = -1;
    page.$("most").fire("change");
    await check(page, { strength: 100 });
    // Another slice, with its own.
    page.key("ArrowDown");
    await page.settle();
    await check(page, { strength: 100 });
    // And without it, as it was.
    await pick(page, "");
    await page.check();
    assert(page.$("scale").hidden && page.$("about-fusion").hidden && page.$("pet-look").hidden);
  },

  async "the value under the pointer is that of the two files"() {
    const page = await open();
    await pick(page, option(page, "Cuerpo"));
    const { own } = await over(page), ct = await page.image();
    const has = own.findIndex((one, i) => i > 40 && !Number.isNaN(one)), not = own.findIndex(Number.isNaN);
    const at = (pixel) => page.over([(pixel % ct.width + 0.5) / ct.width, (Math.floor(pixel / ct.width) + 0.5) / ct.height]);
    page.stage.fire("pointermove", at(has));
    const [hu, suv] = page.$("value").textContent.split("\n");
    assert.equal(hu, (ct.raw[has] - 1000).toLocaleString("es") + " HU");
    assert.equal(suv, "PET " + own[has].toLocaleString("es", { maximumFractionDigits: 2 }) + " SUVbw");
    page.stage.fire("pointermove", at(not));
    assert(!page.$("value").textContent.includes("PET"));
    // An area is of the image in grey.
    page.click("rectangle");
    page.drag(page.over([0.2, 0.2]), page.over([0.6, 0.6]));
    assert(page.listed[0].includes("HU") && !page.listed[0].includes("SUV"));
  },

  async "in the three planes, the same in all"() {
    const page = await open();
    await pick(page, option(page, "Cuerpo"));
    page.click("planes");
    await page.settle();
    for (const one of [page, page.second, page.third]) {
      assert.equal(one.$("pet").value, page.$("pet").value);
      await check(one);
      assert(!one.$("scale").hidden);
    }
    await page.third.slide("strength", 30);
    for (const one of [page, page.second, page.third]) await check(one, { strength: 30 });
    await pick(page.second, "");
    for (const one of [page, page.second, page.third]) await one.check();
  },

  async "one that cannot be read says so"() {
    const page = await open();
    const pet = option(page, "Cuerpo");
    page.unreadable.add(`f/${pet}/${page.series.value}/${page.at}`);
    await pick(page, pet);
    await page.check();
    assert.equal(page.$("scale-text").textContent, "El PET no se puede leer.");
    assert(page.$("scale").classList.has("lost"));
  },
};
await run(checks);
