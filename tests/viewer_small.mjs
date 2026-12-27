// Values that are small in themselves: node viewer_small.mjs ADDRESS
//
// `viewer_small.rs` starts it and makes the images.
import assert from "node:assert";
import { Page, run } from "./browser/browser.mjs";

const option = (page, name) => page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all")).value;
async function open(name) {
  const page = new Page();
  await page.settle();
  await page.choose(option(page, name));
  page.size = await page.image();
  return page;
}
// As it is written in Spanish, whole.
const plain = (value) => value.toLocaleString("es", { maximumFractionDigits: 20 });
// With its first three figures.
const three = (value) => plain(Number(value.toPrecision(3)));
const point = (page) => page.stage.fire("pointermove", page.over([0.5 / 8, 0.5 / 6]));
// The whole image: 48 pixels.
function area(page) {
  page.click("rectangle");
  page.drag(page.over([0.001, 0.001]), page.over([0.999, 0.999]));
  const values = [...page.size.raw].map((one) => one * page.size.slope + page.size.intercept);
  const mean = values.reduce((sum, one) => sum + one, 0) / values.length;
  const deviation = Math.sqrt(values.reduce((sum, one) => sum + (one - mean) ** 2, 0) / values.length);
  return { first: values[0], mean, deviation, min: Math.min(...values), max: Math.max(...values) };
}
const says = ({ mean, deviation, min, max }, how) =>
  `Media ${how(mean)}, desviación ${how(deviation)}, mínimo ${how(min)} y máximo ${how(max)} `;
// What is written in the last picture that was saved.
function saved(page) {
  page.click("save");
  return page.saved.at(-1).canvas.pen.drawn.filter(({ what }) => what === "text").map(({ text }) => text);
}

const checks = {
  async "a map of diffusion says its values"() {
    const page = await open("Difusion"), real = area(page);
    // Worked out by hand: from 600 to 1352 millionths.
    assert.equal(says(real, three), "Media 0,000976, desviación 0,000222, mínimo 0,0006 y máximo 0,00135 ");
    assert(page.listed[0].startsWith(says(real, three)), page.listed[0]);
    const short = `${three(real.mean)} ± ${three(real.deviation)}`;
    assert.equal(page.readings[0].split("\n")[0], short);
    point(page);
    assert.equal(page.$("value").textContent, "0,0006");
    assert(saved(page).includes(short), "nor in the picture that is saved");
  },

  async "also much smaller ones, with their window"() {
    const page = await open("Metros"), real = area(page);
    assert(page.listed[0].startsWith(says(real, three)), page.listed[0]);
    assert(real.max < 1e-8 && real.max > 0);
    point(page);
    assert.equal(page.$("value").textContent, "0,0000000006");
    const { low, high } = page.size;
    const [width, level] = [page.$("width"), page.$("level")].map((one) => Number(one.value));
    assert(Math.abs(width / (high - low) - 1) < 0.01, `${width} and not ${high - low}`);
    assert(Math.abs(level / ((high + low) / 2) - 1) < 0.01, `${level}`);
    const window = `Ancho ${plain(width)} · Nivel ${plain(level)}`;
    assert.equal(page.$("shade").textContent, window);
    assert(saved(page).includes(window), "nor in the picture that is saved");
  },

  async "each value has the decimals that it needs"() {
    const page = await open("Permeabilidad"), real = area(page);
    assert(page.listed[0].startsWith(says(real, three)), page.listed[0]);
    assert(page.listed[0].includes("mínimo 0,0037 y máximo 0,0319 "), page.listed[0]);
    point(page);
    assert.equal(page.$("value").textContent, "0,0037");
  },

  async "one of a tenth or more has two, as before"() {
    const page = await open("Fraccion"), real = area(page);
    const two = (one) => plain(Number(one.toFixed(2)));
    assert(page.listed[0].startsWith(says(real, (one) => (one < 0.1 ? three(one) : two(one)))), page.listed[0]);
    point(page);
    assert.equal(page.$("value").textContent, "0,42");
  },

  async "a mean that is nothing is written as nothing"() {
    const page = await open("Cambio");
    area(page);
    assert.equal(page.readings[0].split("\n")[0], "0 ± 0,001");
    assert(page.listed[0].includes("mínimo -0,001 y máximo 0,001 "), page.listed[0]);
  },

  async "nor is the scale of a PET from nothing to nothing"() {
    const page = await open("Torax");
    page.$("pet").value = page.$("pet").children[1].value;
    page.$("pet").fire("change");
    await page.settle();
    const most = Number(page.$("most").value);
    assert(most > 0 && most < 0.01, page.$("most").value);
    assert(page.$("scale-text").textContent.startsWith(`0 – ${plain(most)}`), page.$("scale-text").textContent);
    point(page);
    assert(page.$("value").textContent.includes("PET 0,0006"), page.$("value").textContent);
    assert(saved(page).includes(page.$("scale-text").textContent));
  },
};
await run(checks);
