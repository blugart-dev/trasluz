// Where there is no PET over a CT: node viewer_no_pet.mjs ADDRESS
//
// `viewer_fusion.rs` starts it and makes the images: a PET without one of its
// slices, which ends before the CT does, over a straight CT and a tilted one.
import assert from "node:assert";
import { Page, STAGE, run } from "./browser/browser.mjs";

const address = process.argv[2];
const GAP = "Aquí no hay PET: falta un corte.", FAR = "Aquí no hay PET: no llega hasta aquí.", PART = "Donde hay rayas azules no hay PET.";
// With a PET over this series, which cannot be read at one image of it, if any.
async function open(name, lost) {
  const page = new Page();
  await page.settle();
  await page.choose(page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all")).value);
  const pet = page.$("pet").children[1].value;
  page.unreadable.add(`f/${pet}/${page.series.value}/${lost}`);
  await pick(page, pet);
  return page;
}
async function pick(page, value) {
  page.$("pet").value = value;
  page.$("pet").fire("change");
  await page.settle();
}
async function go(page, at) {
  page.$("slice").value = at + 1;
  page.$("slice").fire("input");
  await page.settle();
}

// How many of these rectangles each pixel is in, by its middle.
function times(rectangles, width, height) {
  const all = new Uint8Array(width * height);
  for (const [left, top, right, bottom] of rectangles) {
    for (let y = 0; y < height; y++) {
      for (let x = 0; x < width; x++) {
        if (x + 0.5 > left && x + 0.5 < right && y + 0.5 > top && y + 0.5 < bottom) all[y * width + x]++;
      }
    }
  }
  return [...all];
}

// What the page says of the image on the screen, which has to be what its pixels
// have; and the same in the picture that is saved.
async function check(page) {
  const image = await page.image(), { width, height } = image;
  const buffer = await (await fetch(new URL(`f/${page.$("pet").value}/${page.series.value}/${page.at}`, address))).arrayBuffer();
  const own = new Float32Array(buffer, 104 + new Float64Array(buffer, 0, 13)[12], width * height);
  const empty = times([...image.missing ?? [], ...image.outside ?? []], width, height);
  const none = Array.from(own, (one, i) => (Number.isNaN(one) && !empty[i] ? 1 : 0));
  const without = none.includes(1), some = own.some((one, i) => !Number.isNaN(one) && !empty[i]);

  const text = page.$("scale-none").hidden ? "" : page.$("scale-none").textContent;
  if (!without) assert.equal(text, "");
  else if (some) assert.equal(text, PART);
  else assert([GAP, FAR].includes(text), text);
  const bands = page.$("no-pet").children.map(({ style }) => {
    const [left, top, wide, high] = ["left", "top", "width", "height"].map((side) => {
      assert(style[side].endsWith("%"));
      return parseFloat(style[side]) / 100;
    });
    return [left * width, top * height, (left + wide) * width, (top + high) * height];
  });
  // On an image with no PET at all they would only cover it.
  assert.deepEqual(times(bands, width, height), without && some ? none : none.map(() => 0));
  // They go with the image.
  assert.deepEqual(page.$("no-pet").style, page.$("missing").style);
  assert(page.$("no-pet").style.width);

  page.click("save");
  const { canvas } = page.saved.at(-1), scale = canvas.width / STAGE.width;
  const drawn = canvas.pen.drawn, said = drawn.filter(({ what }) => what === "text");
  assert(said.map((one) => one.text).join(" ").includes(text), "the picture does not say it");
  assert(text || !said.some((one) => /no hay PET/.test(one.text)));
  for (const { place: [left, top, wide, high] } of said) {
    assert(left >= 0 && top >= 0 && (left + wide) / scale <= STAGE.width + 0.5 && top + high <= canvas.height + 0.5);
  }
  const box = [page.box.left - STAGE.left, page.box.top - STAGE.top];
  const clips = drawn.filter(({ what }) => what === "clip").map(({ place }) => {
    const [left, top, wide, high] = place.map((one) => one / scale);
    const [x, y] = [(left - box[0]) / page.box.width * width, (top - box[1]) / page.box.height * height];
    return [x, y, x + wide / page.box.width * width, y + high / page.box.height * height];
  });
  assert.equal(clips.length, bands.length + (image.missing ?? []).length);
  assert.deepEqual(times(clips, width, height), times([...bands, ...image.missing ?? []], width, height));
  return text;
}

const checks = {
  async "in each slice of the CT, and why"() {
    const page = await open("Torax");
    for (let at = 0; at < page.count; at++) {
      await go(page, at);
      const mm = parseFloat(page.$("position").textContent.replace(/^[^\d]*/, "").replace(",", "."));
      assert.equal(await check(page), mm === 107.5 ? GAP : mm >= 120 ? FAR : "", `at ${mm} mm`);
      assert(!page.$("scale").hidden);
    }
    assert.equal(page.count, 13);
  },

  async "in the cuts there are stripes"() {
    const page = await open("Torax");
    page.click("planes");
    await page.settle();
    for (const cut of [page.second, page.third]) {
      assert.equal(await check(cut), PART);
      // The slice that is missing, and the end that the PET does not get to.
      assert.equal(cut.$("no-pet").children.length, 2);
    }
    await check(page);
    // Without the PET there is nothing to say of it.
    await pick(page, "");
    for (const one of [page, page.second, page.third]) {
      assert(one.$("scale").hidden && one.$("scale-none").hidden);
      assert.equal(one.$("no-pet").children.length, 0);
    }
  },

  async "also over slices that are not parallel to those of the PET"() {
    const page = await open("Inclinado"), said = new Set();
    for (let at = 0; at < page.count; at++) {
      await go(page, at);
      said.add(await check(page));
    }
    assert(said.has(PART) && said.has(FAR), [...said].join());
    page.click("planes");
    await page.settle();
    assert.equal(await check(page.second), PART);
    assert.equal(await check(page.third), PART);
  },

  async "a PET that cannot be read says only that"() {
    const page = await open("Torax", 12);
    page.key("End");
    await page.settle();
    assert.equal(page.$("scale-text").textContent, "El PET no se puede leer.");
    assert(page.$("scale-none").hidden);
    assert.equal(page.$("no-pet").children.length, 0);
  },
};
await run(checks);
