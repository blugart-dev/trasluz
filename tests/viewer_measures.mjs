// Several measurements of an image, and what is inside an area of it:
// node viewer_measures.mjs ADDRESS
//
// `viewer_measures.rs` starts it and makes the images. The numbers that are
// written here come from numpy.
import assert from "node:assert";
import { html, Page, run, STAGE } from "./browser/browser.mjs";

async function open(name, tab) {
  const page = new Page("", tab);
  await page.settle();
  await to(page, name);
  return page;
}
async function to(page, name) {
  const option = page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all"));
  assert(option, "no " + name);
  await page.choose(option.value);
  page.size = await page.image();
}
// From a point to another, in pixels of the image.
function drag(page, tool, [x1, y1, x2, y2], more) {
  if (page.$(tool).attributes["aria-pressed"] !== "true") page.click(tool);
  const spot = (x, y) => page.over([x / page.size.width, y / page.size.height]);
  page.drag(spot(x1, y1), spot(x2, y2), more);
}
const said = (value, digits, least = 0) =>
  value.toLocaleString("es", { minimumFractionDigits: least, maximumFractionDigits: digits });
const hints = ["how-to-measure", "how-to-angle", "second-line", "how-to-area", "cannot-measure", "no-areas", "outside-scale"];
const hinted = (page) => hints.filter((id) => !page.$(id).hidden);

// Of the pixels inside, in the plainest way there is.
function known(image, kind, [x1, y1, x2, y2]) {
  const values = [];
  for (let y = 0; y < image.height; y++) {
    for (let x = 0; x < image.width; x++) {
      const [px, py] = [x + 0.5, y + 0.5];
      const inside = kind === "ellipse"
        ? ((px - (x1 + x2) / 2) / ((x2 - x1) / 2)) ** 2 + ((py - (y1 + y2) / 2) / ((y2 - y1) / 2)) ** 2 <= 1
        : px >= Math.min(x1, x2) && px <= Math.max(x1, x2) && py >= Math.min(y1, y2) && py <= Math.max(y1, y2);
      if (inside) values.push(image.raw[y * image.width + x] * image.slope + image.intercept);
    }
  }
  const mean = values.reduce((sum, one) => sum + one, 0) / values.length;
  const deviation = Math.sqrt(values.reduce((sum, one) => sum + (one - mean) ** 2, 0) / values.length);
  return { count: values.length, mean, deviation, min: Math.min(...values), max: Math.max(...values) };
}

const checks = {
  async "each measurement stays, and says what it is"() {
    const page = await open("Torax");
    drag(page, "measure", [5, 5, 45, 5]);
    drag(page, "measure", [10, 5, 12, 35]);
    assert.deepEqual(page.readings, ["≈ 20,0 mm", "≈ 24,0 mm"]);
    assert.deepEqual(page.listed, page.readings);
    drag(page, "angle", [5, 5, 45, 5]);
    assert.deepEqual(hinted(page), ["second-line"]);
    assert.equal(page.readings.length, 2, "one line has no angle");
    drag(page, "angle", [5, 30, 25, 10]);
    assert.equal(page.readings[2], "≈ 58,0° / 122,0°");
    assert.deepEqual(hinted(page), []);
    drag(page, "angle", [10, 5, 12, 35]);
    drag(page, "angle", [40, 30, 15, 8]);
    assert.equal(page.readings[3], "≈ 33,0° / 147,0°");
    // Without a tool they are still there.
    page.click("angle");
    assert.equal(page.readings.length, 4);
    assert.equal(page.$("measures").hidden, false);
    // Each of the readings is in sight, and none is over another.
    const boxes = page.boxes;
    for (const [i, a] of boxes.entries()) {
      assert(a.left >= 0 && a.top >= 0 && a.right <= STAGE.width && a.bottom <= STAGE.height);
      for (const b of boxes.slice(i + 1)) {
        assert(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top, "one over another");
      }
    }
  },

  // The sides of the patient are always seen, wherever they are and whatever is measured.
  async "no reading is over a letter of the sides"() {
    const page = await open("Torax");
    const apart = (a, b) => a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top;
    const clear = (what) => {
      assert.equal(page.letters.length, 4);
      for (const [i, one] of page.boxes.entries()) {
        for (const letter of page.letters) assert(apart(one, letter), `${what} ${i}: ${JSON.stringify([one, letter])}`);
        for (const other of page.boxes.slice(i + 1)) assert(apart(one, other), `${what} ${i}: one over another`);
      }
    };
    const { width, height } = page.size;
    let near = 0;
    for (const at of [undefined, [0.5, 0.15], [0.45, 0.3]]) {
      page.$("side-top").at = at;
      for (const pointerType of ["mouse", "touch"]) {
        for (let y = 1; y < height; y += 3) {
          for (const tool of ["measure", "rectangle"]) {
            drag(page, tool, [width * 0.3, y, width * 0.7, Math.min(height, y + 4)], { pointerType });
            clear(`${tool} ${at} ${y} ${pointerType}`);
            near++;
            page.click("erase");
          }
        }
      }
    }
    assert(near > 20);
    // Several in one place, and enlarged so that they are not in sight.
    for (let i = 0; i < 4; i++) drag(page, "measure", [width * 0.3, 3 + i, width * 0.7, 3 + i]);
    clear("four");
    for (let i = 0; i < 5; i++) {
      page.wheel(-100, { ctrlKey: true, ...page.over([0.5, 0.9]) });
      for (const one of page.boxes) for (const letter of page.letters) assert(apart(one, letter), "enlarged " + i);
    }
    // They move when something else is said over the image.
    page.key("0");
    page.click("erase");
    drag(page, "measure", [width * 0.3, height * 0.5, width * 0.7, height * 0.5]);
    const [{ left, top }] = page.boxes;
    page.$("side-top").at = [left / STAGE.width, top / STAGE.height];
    page.resized();
    clear("moved");
  },

  async "one is taken away, or all"() {
    const page = await open("Torax");
    assert.equal(page.$("measures").hidden, true);
    drag(page, "measure", [5, 5, 45, 5]);
    drag(page, "measure", [10, 5, 12, 35]);
    drag(page, "measure", [5, 5, 25, 5]);
    page.forget(1);
    assert.deepEqual(page.readings, ["≈ 20,0 mm", "≈ 10,0 mm"]);
    assert.deepEqual(page.listed, page.readings);
    page.click("erase");
    assert.deepEqual([page.readings, page.listed], [[], []]);
    assert.equal(page.$("measures").hidden, true);
    assert(!page.$("ruler").classList.has("drawn"));
  },

  async "they are of their image, and are there when coming back"() {
    const tab = new Map(), page = await open("Torax", tab), { at } = page;
    drag(page, "measure", [5, 5, 45, 5]);
    drag(page, "ellipse", [5.2, 4.1, 30.7, 28.3]);
    const { readings, listed } = page, drawn = page.drawn;
    page.key("ArrowDown");
    assert.deepEqual(page.readings, [], "not even while it arrives");
    await page.settle();
    assert.deepEqual([page.readings, page.listed], [[], []]);
    drag(page, "measure", [5, 5, 25, 5]);
    page.key("ArrowUp");
    await page.settle();
    assert.equal(page.at, at);
    assert.deepEqual([page.readings, page.listed, page.drawn], [readings, listed, drawn]);
    const number = page.series.value;
    await to(page, "Cuerpo");
    assert.deepEqual(page.readings, []);
    await page.choose(number);
    assert.deepEqual(page.readings, readings);
    // Also from the report, and only in this tab.
    const again = await open("Torax", tab);
    assert.equal(again.at, at);
    assert.deepEqual([again.readings, again.listed], [readings, listed]);
    const other = await open("Torax");
    assert.deepEqual(other.readings, []);
    // The values of the patient are not kept anywhere.
    for (const kept of tab.values()) assert(!/HU|mm|231|462/.test(kept), kept);
  },

  async "what is kept may be anything"() {
    const tab = new Map(), page = await open("Torax", tab);
    drag(page, "measure", [5, 5, 45, 5]);
    const [name] = [...tab].find(([, kept]) => kept.includes("measure") || kept.includes("ends"));
    const image = `${page.series.value}/${page.at}`;
    const one = (more) => JSON.stringify({ [image]: [{ kind: "measure", ends: [1, 1, 9, 9], ...more }] });
    assert.equal((await open("Torax", new Map([[name, one({})]]))).readings.length, 1);
    for (const wrong of ["nonsense", "null", "7", "[]", '{"a":3}', JSON.stringify({ [image]: 5 }), JSON.stringify({ [image]: [null, 3] }),
      one({ kind: "constructor" }), one({ ends: [1, 2] }), one({ ends: ["1", 2, 3, 4] }), one({ ends: [1, 2, 3, null] }), one({ kind: "angle" })]) {
      const after = await open("Torax", new Map([[name, wrong]]));
      assert.deepEqual(after.readings, [], wrong);
      drag(after, "measure", [5, 5, 45, 5]);
      assert.deepEqual(after.readings, ["≈ 20,0 mm"], wrong);
    }
    // Some browsers do not let the page have one.
    const refuses = { get() { throw new Error("SecurityError"); }, set() { throw new Error("SecurityError"); } };
    const without = await open("Torax", refuses);
    drag(without, "measure", [5, 5, 45, 5]);
    assert.deepEqual(without.readings, ["≈ 20,0 mm"]);
  },

  async "an area says what is inside it"() {
    const page = await open("Torax");
    assert.equal(page.at, 6);
    drag(page, "ellipse", [5.2, 4.1, 30.7, 28.3]);
    drag(page, "rectangle", [20, 15, 10, 10]);
    drag(page, "ellipse", [44.2, 31.4, 49.9, 39.7]);
    assert.deepEqual(page.readings, [
      "-232 ± 462,9 HU\n≈ 195,2 mm²",
      "-613,5 ± 408 HU\n≈ 20 mm²",
      "-511,9 ± 204,6 HU\n≈ 16 mm²",
    ]);
    assert.equal(page.listed[0],
      "Media -232 HU, desviación 462,9, mínimo -998 y máximo 499 en este corte. Área ≈ 195,2 mm², píxeles: 488.");
    assert.equal(page.listed[1],
      "Media -613,5 HU, desviación 408, mínimo -994 y máximo 486 en este corte. Área ≈ 20 mm², píxeles: 50.");
    // Another window and another size change what is seen and not what there is.
    const { listed } = page;
    page.click("invert");
    await page.slide("brightness", 40);
    page.key("+"); page.key("+");
    assert.deepEqual(page.listed, listed);
  },

  async "an area is the same with any image, size and place"() {
    let done = 0;
    for (const [name, digits] of [["Torax", 1], ["Cuerpo", 2]]) {
      const page = await open(name), { width, height } = page.size;
      for (const kind of ["ellipse", "rectangle"]) {
        for (const part of [[0.11, 0.13, 0.93, 0.88], [0, 0, 1, 1], [0.31, 0.62, 0.72, 0.17], [0.52, 0.3, 0.99, 0.97]]) {
          for (const zoom of [0, 1]) {
            page.key("0");
            const [x1, y1, x2, y2] = part.map((one, i) => one * (i % 2 ? height : width));
            for (let i = 0; i < zoom; i++) page.key("+");
            const [a, b] = [page.over([part[0], part[1]]), page.over([part[2], part[3]])];
            if (zoom && [a, b].some(({ clientX, clientY }) => clientX < STAGE.left || clientY < STAGE.top
              || clientX > STAGE.left + STAGE.width || clientY > STAGE.top + STAGE.height)) continue;
            drag(page, kind, [x1, y1, x2, y2]);
            const { mean, deviation, min, max, count } = known(page.size, kind, [x1, y1, x2, y2]);
            const extreme = name === "Torax" ? 0 : 2, last = page.listed.at(-1);
            for (const text of [`Media ${said(mean, digits)} `, `desviación ${said(deviation, digits)},`, `mínimo ${said(min, extreme)} `,
              `máximo ${said(max, extreme)} `, `píxeles: ${said(count, 0)}.`, `≈ ${said(count * page.size.row * page.size.col, 1)} mm²`]) {
              assert(last.includes(text), `${text} in ${last}`);
            }
            done++;
          }
        }
      }
    }
    assert(done >= 20, "areas " + done);
  },

  async "the uptake of an area is in SUV"() {
    const page = await open("Cuerpo");
    assert.equal(page.at, 6);
    drag(page, "rectangle", [2, 1, 7, 4]);
    assert.equal(page.readings[0], "2,79 ± 1,25 SUVbw\n≈ 1,9 mm²");
    assert.equal(page.listed[0],
      "Media 2,79 SUVbw, desviación 1,25, mínimo 0,51 y máximo 5,06 en este corte. Área ≈ 1,9 mm², píxeles: 15.");
  },

  async "nothing inside is no area"() {
    const page = await open("Torax");
    // Large on the screen, and without the middle of any pixel.
    for (let i = 0; i < 6; i++) page.key("+");
    const [x, y] = page.under(page.middle).map((part, i) => Math.floor(part * [50, 40][i]));
    drag(page, "rectangle", [x + 0.55, y + 0.1, x + 1.45, y + 0.9]);
    assert.deepEqual(page.readings, []);
    drag(page, "rectangle", [x + 0.1, y + 0.1, x + 0.9, y + 0.9]);
    assert(page.listed[0].endsWith("píxeles: 1."), page.listed[0]);
    assert(page.listed[0].includes("desviación 0,"), page.listed[0]);
  },

  // What is on the screen is not what the file has.
  async "a picture made of others has no areas"() {
    const page = await open("Grande");
    assert.equal(page.size.reduced, true);
    page.click("measure");
    assert.deepEqual(hinted(page), ["how-to-measure"]);
    for (const tool of ["ellipse", "rectangle"]) {
      drag(page, tool, [100, 1, 2000, 3]);
      assert.deepEqual([page.readings, hinted(page)], [[], ["no-areas"]]);
    }
    const pet = await open("Cuerpo");
    pet.click("overall");
    await pet.settle();
    pet.size = await pet.image();
    drag(pet, "ellipse", [1, 1, 5, 6]);
    assert.deepEqual([pet.readings, hinted(pet)], [[], ["no-areas"]]);
    pet.click("measure");
    assert.deepEqual(hinted(pet), ["cannot-measure"]);
  },

  async "without a scale there are values and no size"() {
    const page = await open("Radiografia");
    drag(page, "rectangle", [1, 1, 4, 5]);
    const { mean, deviation, min, max } = known(page.size, "rectangle", [1, 1, 4, 5]);
    assert.equal(page.readings[0], `${said(mean, 1)} ± ${said(deviation, 1)}`);
    assert.equal(page.listed[0],
      `Media ${said(mean, 1)}, desviación ${said(deviation, 1)}, mínimo ${said(min, 0)} y máximo ${said(max, 0)} en esta imagen. Píxeles: 12.`);
    page.click("angle");
    assert.deepEqual(hinted(page), ["cannot-measure"]);
  },

  async "an area of an ultrasound is whole in one of its parts"() {
    const page = await open("Eco con escala");
    page.click("ellipse");
    assert.deepEqual(hinted(page), ["how-to-area"]);
    // 40 by 20 pixels of 0.1 by 0.2 mm.
    drag(page, "rectangle", [40, 40, 80, 60]);
    assert.equal(page.readings[0], "≈ 16 mm²");
    assert.equal(page.listed[0], "Área ≈ 16 mm², píxeles: 800.");
    // Not from where there is none.
    drag(page, "rectangle", [50, 90, 60, 95]);
    assert.deepEqual(hinted(page), ["outside-scale"]);
    // Nor is how to do it forgotten if nothing was measured yet.
    page.click("erase");
    drag(page, "rectangle", [50, 90, 60, 95]);
    assert.deepEqual(hinted(page), ["how-to-area", "outside-scale"]);
    drag(page, "rectangle", [40, 40, 80, 60]);
    assert.deepEqual(hinted(page), []);
    assert.equal(page.readings.length, 1);
    // Nor to where there is another, or none; and it is said.
    for (const ends of [[90, 60, 119, 99], [70, 70, 12, 20.5]]) {
      drag(page, "rectangle", [40, 40, 80, 60]);
      assert.deepEqual(hinted(page), []);
      drag(page, "rectangle", ends);
      assert.deepEqual(hinted(page), ["outside-scale"]);
      assert(page.readings.every((one) => one === "≈ 16 mm²"), page.readings.join());
    }
    // An angle keeps its first line.
    page.click("erase");
    drag(page, "angle", [40, 40, 80, 60]);
    drag(page, "angle", [40, 40, 119, 99]);
    assert.deepEqual([page.readings, hinted(page)], [[], ["outside-scale"]]);
    drag(page, "angle", [40, 40, 40, 60]);
    assert.equal(page.readings.length, 1);
    // The corners are outside of it, and the area is not.
    page.click("erase");
    drag(page, "ellipse", [13, 32, 60, 20.5]);
    assert(page.readings.length < 2);
    for (const text of page.readings) assert.notEqual(text, "≈ 10,8 mm²");
    // In colour and with no scale there is nothing to say.
    const film = await open("Pelicula");
    drag(film, "ellipse", [0, 0, 2, 2]);
    assert.deepEqual([film.readings, hinted(film)], [[], ["cannot-measure"]]);
  },

  async "a line of an angle that is not wanted is forgotten"() {
    const page = await open("Torax");
    drag(page, "angle", [5, 5, 45, 5]);
    page.key("ArrowDown"); page.key("ArrowUp");
    await page.settle();
    assert.deepEqual(hinted(page), ["how-to-angle"]);
    drag(page, "angle", [5, 5, 45, 5]);
    page.click("angle"); page.click("angle");
    assert.deepEqual(hinted(page), ["how-to-angle"]);
    // A second finger takes away only what it was drawing.
    drag(page, "angle", [5, 5, 45, 5]);
    const { middle } = page;
    page.stage.fire("pointerdown", { ...middle, pointerId: 1 });
    page.stage.fire("pointermove", { clientX: middle.clientX, clientY: middle.clientY + 90, pointerId: 1 });
    assert.equal(page.readings.length, 1);
    page.stage.fire("pointerdown", { clientX: middle.clientX + 90, clientY: middle.clientY, pointerId: 2 });
    assert.equal(page.readings.length, 0);
    page.stage.fire("pointerup", { pointerId: 1 });
    page.stage.fire("pointerup", { pointerId: 2 });
    assert.deepEqual(hinted(page), ["second-line"]);
    drag(page, "angle", [5, 30, 25, 10]);
    assert.deepEqual(page.readings, ["≈ 58,0° / 122,0°"]);
    assert.deepEqual(page.listed, page.readings);
  },

  async "one tool at a time, and none of them moves the image"() {
    const page = await open("Torax"), { at } = page;
    const tools = ["measure", "angle", "ellipse", "rectangle"];
    const pressed = () => tools.filter((id) => page.$(id).attributes["aria-pressed"] === "true");
    for (const tool of tools) {
      page.click(tool);
      assert.deepEqual(pressed(), [tool]);
      drag(page, tool, [10, 10, 30, 35]);
      page.stage.fire("dblclick", page.middle);
      assert(Math.abs(page.zoom - 1) < 1e-9);
      assert.equal(page.at, at);
    }
    page.click("rectangle");
    assert.deepEqual(pressed(), []);
    // One that the browser takes away was not finished.
    const before = page.readings;
    page.click("measure");
    const { middle } = page;
    page.stage.fire("pointerdown", middle);
    page.stage.fire("pointermove", { clientX: middle.clientX + 60, clientY: middle.clientY });
    page.stage.fire("pointercancel", middle);
    assert.deepEqual(page.readings, before);
  },

  async "the place and the thickness of a slice"() {
    const page = await open("Torax");
    page.key("Home");
    await page.settle();
    assert.equal(page.$("position").textContent, "F 7,5 mm\nGrosor 2,5 mm");
    for (const text of ["F 5,0 mm", "F 2,5 mm", "0,0 mm", "H 2,5 mm"]) {
      page.key("ArrowDown");
      assert(["", text + "\nGrosor 2,5 mm"].includes(page.$("position").textContent), "it is of another");
      await page.settle();
      assert.equal(page.$("position").textContent, text + "\nGrosor 2,5 mm");
    }
    await to(page, "Radiografia");
    assert.equal(page.$("position").textContent, "");
    const pet = await open("Cuerpo");
    assert.equal(pet.$("position").textContent, "H 6,0 mm", "it does not say how thick it is");
    pet.click("overall");
    await pet.settle();
    assert.equal(pet.$("position").textContent, "");
  },

  async "the window of the mediastinum"() {
    const page = await open("Torax");
    const button = page.$("windows").children.find((one) => one.dataset.low === "-125");
    button.fire("click");
    await page.check({ low: -125, high: 225 });
    assert.deepEqual([page.$("width").value, page.$("level").value], ["350", "50"]);
    assert(html.includes(">Mediastino</button>"));
  },
};

await run(checks);
