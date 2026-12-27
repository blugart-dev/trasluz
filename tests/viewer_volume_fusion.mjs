// Volumes of a PET over a CT: node viewer_volume_fusion.mjs ADDRESS
//
// `viewer_volume_fusion.rs` starts it and makes the images: "Cuerpo" goes over
// "Torax" and over "Inclinado", and so does "Sin peso", which has no SUV.
import assert from "node:assert";
import { run } from "./browser/browser.mjs";
import {
  asked, ball, ballOf, close, filled, known, listed, open as openAt, outline, pixelOf, placeOf, places, said, sameBall, sides, tags, to,
} from "./browser/volumes.mjs";

const option = (page, name) => page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all")).value;
const at = (panel) => parseInt(panel.$("where").textContent) - 1;
const pick = async (page, name) => {
  page.$("pet").value = name && option(page, name);
  page.$("pet").fire("change");
  await page.settle();
};
// A CT with the PET over it.
async function open(name = "Torax", tab = undefined) {
  const page = await openAt(name, tab);
  await pick(page, "Cuerpo");
  return page;
}
// The slice of the CT that is nearest to a height of the patient.
async function height(page, mm) {
  const planes = await places(page, page.series.value), middle = (plane) => placeOf(plane, page.size, page.size.width / 2, page.size.height / 2)[2];
  const far = planes.map((plane) => Math.abs(middle(plane) - mm));
  await page.slide("slice", far.indexOf(Math.min(...far)) + 1);
  return planes;
}
// Where the spot is, in the patient.
const SPOT = [-40 + 12.4 * 3.9, -35 + 8.2 * 4.1, 100 + 8.3 * 3.27];
// And in an image, in pixels of it.
function spotIn(plane, image, place = SPOT) {
  const way = place.map((one, i) => one - plane[i]);
  return [[3, "width"], [6, "height"]].map(([from, side]) => {
    const along = plane.slice(from, from + 3);
    return way.reduce((sum, one, i) => sum + one * along[i], 0) / along.reduce((sum, one) => sum + one * one, 0) * image[side];
  });
}

// The pixels of an image whose place is in a voxel of the PET that is counted.
async function expected(page, panel, image) {
  const pet = option(page, "Cuerpo"), planes = await places(page, pet), { drawn } = await known(page);
  const plane = (await places(page, panel.series.value))[at(panel)], found = [], size = { width: 22, height: 20 };
  for (let y = 0; y < image.height; y++) {
    for (let x = 0; x < image.width; x++) {
      const place = placeOf(plane, image, x + 0.5, y + 0.5), [slice, row, col] = pixelOf(planes, size, place);
      // Out of the first and the last slice there is nothing.
      if (Math.abs(planes[slice][2] - place[2]) > 3.27 / 2) continue;
      const rows = drawn[""][slice] ?? [];
      if (rows.some(([one, from, before]) => one === row && from <= col && col < before)) found.push([y, x].join());
    }
  }
  return found;
}

const checks = {
  async "it is offered with a PET that has SUV over it"() {
    const page = await openAt("Torax");
    assert.equal(page.$("volume").hidden, true);
    await pick(page, "Sin peso");
    assert.equal(page.$("volume").hidden, true);
    await pick(page, "Cuerpo");
    assert.equal(page.$("volume").hidden, false);
    page.click("volume");
    assert.deepEqual(["how-to-volume", "no-volume"].filter((id) => !page.$(id).hidden), ["how-to-volume"]);
    // Without it, it says that there it cannot be.
    await pick(page, "");
    assert.deepEqual(["how-to-volume", "no-volume"].filter((id) => !page.$(id).hidden), ["no-volume"]);
    page.drag(page.over([0.4, 0.4]), page.over([0.6, 0.6]));
    await page.settle();
    assert.deepEqual(asked(page), []);
  },

  async "it is that of the PET, with its numbers"() {
    const page = await open(), pet = option(page, "Cuerpo");
    const planes = await height(page, SPOT[2]), [x, y] = spotIn(planes[page.at], page.size);
    await ball(page, [x, y, x + 8, y]);
    const { center, ...rest } = ballOf(asked(page)[0]);
    sameBall({ center, ...rest }, pet, placeOf(planes[page.at], page.size, x, y), 8 * page.size.col, "asked");
    const its = await known(page);
    assert(its.count > 20 && listed(page)[0].includes(`SUVmax ${said(its.max, 2)} · SUVmean ${said(its.mean, 2)}`), listed(page)[0]);
    const [side] = sides(page, page.size);
    for (const [got, wanted] of [[side.x, x], [side.y, y], [side.across, 8]]) close(got, wanted, "drawn");
    assert.deepEqual(tags(page), ["V1"]);
    // In the PET alone it is the same one, and it is not of the CT.
    const text = listed(page), count = asked(page).length;
    await to(page, "Cuerpo");
    assert.deepEqual([listed(page), asked(page).length], [text, count]);
    await to(page, "Torax");
    assert.deepEqual([listed(page), page.$("volumes").hidden, tags(page), outline(page) ?? ""], [[], true, [], ""]);
  },

  async "what is counted is outlined where it is, in any slice"() {
    for (const name of ["Torax", "Inclinado"]) {
      const page = await open(name), planes = await height(page, SPOT[2]), start = page.at;
      const [x, y] = spotIn(planes[start], page.size);
      // Just as far as the middle of a voxel, whose other half goes out of the ball. It
      // is not seen with a threshold, and is with all of it.
      await ball(page, [x, y, x + 8.3, y]);
      for (const rule of ["part", "all"]) {
        page.$("rule").value = rule;
        page.$("rule").fire("change");
        await page.settle();
        let seen = 0;
        for (let slice = 0; slice < page.count; slice++) {
          await page.slide("slice", slice + 1);
          const wanted = await expected(page, page, page.size);
          assert.deepEqual(page.$("outlines").classList.has("drawn") ? filled(page, page.size) : [], wanted, `${name}, ${rule}, ${slice}`);
          seen += wanted.length > 0;
        }
        assert(seen > 3 && seen < page.count + (rule === "all"), `${name}, ${rule}: ${seen}`);
      }
      // Enlarged it is still there.
      await page.slide("slice", start + 1);
      page.key("+");
      assert.deepEqual(filled(page, page.size), await expected(page, page, page.size));
    }
  },

  async "in the three planes, with the cross at its highest value"() {
    const page = await open();
    page.click("planes");
    await page.settle();
    const { second, third } = page, planes = await height(page, SPOT[2]), [x, y] = spotIn(planes[page.at], page.size);
    await ball(page, [x - 3, y - 2, x + 5, y - 2]);
    const { top } = await known(page);
    for (const panel of [page, second, third]) {
      const image = await panel.image(`i/${panel.series.value}/${at(panel)}`);
      const [slice] = pixelOf(await places(page, panel.series.value), image, top);
      assert.equal(at(panel), slice, panel.series.value);
      assert.deepEqual(filled(panel, image), await expected(page, panel, image), panel.series.value);
      assert.deepEqual([listed(panel), tags(panel), sides(panel, image).length], [listed(page), ["V1"], 1]);
    }
  },

  async "it is moved over the CT, and its button goes to it"() {
    const page = await open(), planes = await height(page, SPOT[2]), start = page.at;
    const [x, y] = spotIn(planes[start], page.size), spot = (a, b) => page.over([a / page.size.width, b / page.size.height]);
    await ball(page, [x, y, x + 8, y]);
    const before = ballOf(asked(page).at(-1));
    page.drag(spot(x, y), spot(x - 2, y + 1));
    await page.settle();
    sameBall(ballOf(asked(page).at(-1)), before.series, placeOf(planes[start], page.size, x - 2, y + 1), before.radius, "moved");
    await page.slide("slice", 1);
    page.$("volumes-list").children[0].children[2].fire("click");
    await page.settle();
    assert.equal(page.at, pixelOf(planes, page.size, (await known(page)).top)[0]);
    // And it is in the picture that is saved, with its numbers.
    page.click("save");
    const { drawn } = page.saved[0].canvas.pen;
    assert(drawn.some(({ what, path }) => what === "line" && path === outline(page)));
    const texts = drawn.filter(({ what }) => what === "text").map(({ text }) => text).join(" ");
    assert(texts.includes("V1: " + listed(page)[0]), texts);
  },
};

await run(checks);
