// Volumes of a PET, drawn, told and forgotten: node viewer_volumes.mjs ADDRESS
//
// `viewer_volumes.rs` starts it, makes the images and checks the numbers of the
// program: here, that the page asks for the right ball and says what it is told.
import assert from "node:assert";
import { Page, run, STAGE } from "./browser/browser.mjs";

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
// From the middle of a ball to a point of its side, in pixels of the image.
async function ball(page, [x1, y1, x2, y2], size = page.size) {
  if (page.$("volume").attributes["aria-pressed"] !== "true") page.click("volume");
  const spot = (x, y) => page.over([x / size.width, y / size.height]);
  page.drag(spot(x1, y1), spot(x2, y2));
  await page.settle();
}
const listed = (page) => page.$("volumes-list").children.map((one) => one.children[0].textContent);
const tags = (page) => page.$("tags").children.map((one) => one.textContent);
const outline = (page) => page.$("outlines").children[1].attributes.d;
const said = (value, digits) => value.toLocaleString("es", { minimumFractionDigits: digits, maximumFractionDigits: digits });
const hinted = (page) => ["how-to-volume", "no-volume", "how-to-measure"].filter((id) => !page.$(id).hidden);
const asked = (page) => page.requests.filter((route) => route.startsWith("v/"));

// What the program says of the last ball that was asked for.
async function known(page) {
  const answer = await page.fetch(asked(page).at(-1));
  return JSON.parse(new TextDecoder().decode(await answer.arrayBuffer()));
}

// The pixels inside an outline: those with an odd number of upright sides at
// their left.
function filled(page, image) {
  const { box } = page, found = [];
  const across = (x) => (x - box.left + STAGE.left) / box.width * image.width;
  const down = (y) => (y - box.top + STAGE.top) / box.height * image.height;
  const sides = [...outline(page).matchAll(/M(\S+) (\S+)V([\d.e-]+)/g)].map(([, x, from, to]) =>
    [across(Number(x)), down(Number(from)), down(Number(to))]);
  for (let y = 0; y < image.height; y++) {
    for (let x = 0; x < image.width; x++) {
      const left = sides.filter(([at, from, to]) => at < x + 0.5 && from < y + 0.5 && to > y + 0.5);
      if (left.length % 2) found.push([y, x].join());
    }
  }
  return found;
}
const pixels = (rows) => rows.flatMap(([y, from, to]) => Array.from({ length: to - from }, (_, i) => [y, from + i].join()));

const checks = {
  async "a ball is drawn, asked for and told"() {
    const page = await open("Cuerpo");
    assert.equal(page.$("volume").hidden, false);
    assert.equal(page.$("volumes").hidden, true);
    page.click("volume");
    assert.deepEqual(hinted(page), ["how-to-volume"]);
    const { rowMm, colMm } = { rowMm: page.size.row, colMm: page.size.col };
    const radius = Math.hypot(3 * colMm, 2 * rowMm);
    // While it is drawn, how large it is, and nothing is asked for.
    const spot = (x, y) => page.over([x / page.size.width, y / page.size.height]);
    page.stage.fire("pointerdown", spot(10.5, 9.5));
    page.stage.fire("pointermove", spot(13.5, 11.5));
    assert.equal(page.reading, `⌀ ${said(2 * radius, 1)} mm`);
    assert.deepEqual(asked(page), []);
    page.stage.fire("pointerup", spot(13.5, 11.5));
    assert.deepEqual(page.readings, []);
    assert.equal(listed(page)[0], `Esfera de ${said(2 * radius, 1)} mm de diámetro: calculando…`);
    await page.settle();
    const [, view, at, x, y, mm, rule] = asked(page)[0].split("/");
    assert.deepEqual([view, Number(at), rule], [page.series.value, page.at, "41.000p"]);
    for (const [got, expected] of [[x, 10.5], [y, 9.5], [mm, radius]]) assert(Math.abs(got - expected) < 0.002, got);
    const its = await known(page);
    const text = listed(page)[0];
    for (const part of [`SUVmax ${said(its.max, 2)} · SUVmean ${said(its.mean, 2)} · SUVpeak ${said(its.peak, 2)} · MTV `,
      `TLG ${said(its.mean * its.ml, its.mean * its.ml < 10 ? 2 : 1)} g`, `vóxeles: ${its.count}.`, `Se cuenta desde SUV ${said(its.from, 2)}.`]) {
      assert(text.includes(part), `${part} in ${text}`);
    }
    assert.deepEqual([tags(page), hinted(page)], [["V1"], []]);
    // It is no measurement of this image.
    assert.equal(page.$("measures").hidden, true);
  },

  async "what is counted is outlined in every image, and nowhere else"() {
    const page = await open("Cuerpo");
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    const { drawn } = await known(page);
    for (let zoom = 0; zoom < 2; zoom++) {
      assert.deepEqual(filled(page, page.size), pixels(drawn[""][page.at]));
      page.key("+");
    }
    page.key("Home");
    await page.settle();
    let seen = 0;
    for (let at = 0; at < page.count; at++) {
      const rows = drawn[""][at];
      assert.equal(page.$("outlines").classList.has("drawn"), Boolean(rows), "image " + at);
      if (rows) assert.deepEqual(filled(page, page.size), pixels(rows));
      seen += Boolean(rows);
      assert.equal(listed(page).length, 1, "it is of the series");
      page.key("ArrowDown");
      await page.settle();
    }
    assert(seen > 2, "slices: " + seen);
  },

  async "in three planes, the same ball in the three"() {
    const page = await open("Cuerpo");
    page.click("planes");
    await page.settle();
    const { second, third } = page;
    const size = await page.image(`i/${second.series.value}/${parseInt(second.$("where").textContent) - 1}`);
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    for (const panel of [page, second, third]) {
      assert.deepEqual(listed(panel), listed(page));
      assert.equal(panel.$("volume").attributes["aria-pressed"], "true");
    }
    // And one that is drawn in a cut.
    second.stage.fire("pointerdown", second.over([10.5 / size.width, 8.5 / size.height]));
    second.stage.fire("pointermove", second.over([12.5 / size.width, 8.5 / size.height]));
    second.stage.fire("pointerup", second.over([12.5 / size.width, 8.5 / size.height]));
    await page.settle();
    assert(asked(page).at(-1).startsWith(`v/${second.series.value}/`), asked(page).at(-1));
    for (const panel of [page, second, third]) assert.equal(listed(panel).length, 2);
  },

  async "another threshold is for all of them"() {
    const page = await open("Cuerpo");
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    const before = listed(page);
    const set = async (rule, value) => {
      page.$("rule").value = rule;
      page.$("rule").fire("change");
      if (value !== undefined) {
        page.$("from").value = value;
        page.$("from").fire("change");
      }
      await page.settle();
    };
    await set("suv", 1.2);
    assert(asked(page).at(-1).endsWith("/1.200"));
    assert(listed(page)[0].includes("Se cuenta desde SUV 1,20."), listed(page)[0]);
    await set("all");
    assert(asked(page).at(-1).endsWith("/all"));
    assert.equal(page.$("from").hidden, true);
    assert(listed(page)[0].includes("· volumen ") && !/MTV|TLG|desde/.test(listed(page)[0]), listed(page)[0]);
    // What cannot be is not taken.
    await set("part", 0);
    assert.equal(page.$("from").value, "41");
    assert.deepEqual(listed(page), before);
    await set("part", 140);
    assert.deepEqual([page.$("from").value, listed(page)], ["41", before]);
    // From 41 %, from SUV 2.5, from 1.2 and all: what was known is not asked for again.
    assert.equal(asked(page).length, 4);
    // Nothing gets there.
    await set("suv", 900);
    assert(listed(page)[0].endsWith("nada en ella llega a SUV 900,00."), listed(page)[0]);
    assert.deepEqual([tags(page), page.$("outlines").classList.has("drawn")], [[], false]);
    // The arrows and the numbers that are typed there are for the box.
    const { at } = page;
    page.key("ArrowDown", page.$("from"));
    assert.equal(page.at, at);
  },

  async "without all of it, it says why"() {
    const page = await open("Cuerpo");
    await ball(page, [2, 2, 9, 9]);
    assert(listed(page)[0].endsWith("se sale de las imágenes. Dibuja una más pequeña."), listed(page)[0]);
    assert.deepEqual(tags(page), []);
    page.lost = "v/";
    await ball(page, [10, 9, 13, 9]);
    assert(listed(page)[1].endsWith("no se ha podido calcular."), listed(page)[1]);
    assert.equal(page.$("volumes-list").children.length, 2);
  },

  async "they are kept in the tab and taken away"() {
    const tab = new Map(), page = await open("Cuerpo", tab);
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    await ball(page, [10.5, 9.5, 12.5, 9.5]);
    assert.deepEqual(tags(page), ["V1", "V2"]);
    const again = await open("Cuerpo", tab);
    assert.deepEqual(listed(again), listed(page));
    // Not what they say: only what was drawn.
    for (const kept of tab.values()) assert(!/SUV|max|mean/.test(kept), kept);
    const second = listed(again)[1];
    again.$("volumes-list").children[0].children[1].fire("click");
    await again.settle();
    assert.deepEqual([listed(again), tags(again)], [[second], ["V1"]]);
    again.click("erase-volumes");
    assert.deepEqual([listed(again), again.$("volumes").hidden], [[], true]);
    const [name, kept] = [...tab].find(([one]) => one.startsWith("volumes"));
    for (const wrong of ["nonsense", "null", "7", '{"balls":3}', '{"balls":[null,{"view":"1"}],"rule":{"kind":"x"}}',
      '{"balls":[{"view":"1/../close","at":0,"spot":[1,1],"radius":3}]}', '{"balls":[{"view":"1","at":0,"spot":["1",1],"radius":3}]}']) {
      const other = await open("Cuerpo", new Map([[name, wrong]]));
      assert.deepEqual(listed(other), [], wrong);
      assert.equal(other.$("from").value, "41", wrong);
    }
    assert(kept);
  },

  async "only of a PET with SUV and with its slices in order"() {
    const page = await open("Torax");
    assert.equal(page.$("volume").hidden, true);
    await to(page, "Cuerpo");
    assert.equal(page.$("volume").hidden, false);
    page.click("volume");
    // The tool goes on when the series changes, and says that there it cannot be.
    await to(page, "Torax");
    assert.equal(page.$("volume").hidden, false);
    assert.deepEqual(hinted(page), ["no-volume"]);
    page.drag(page.over([0.4, 0.4]), page.over([0.6, 0.6]));
    page.click("volume");
    assert.equal(page.$("volume").hidden, true);
    await to(page, "Desigual");
    page.click("volume");
    assert.deepEqual(hinted(page), ["no-volume"]);
    assert.deepEqual(asked(page), []);
    // In the whole body at once there is no depth.
    await to(page, "Cuerpo");
    page.click("overall");
    await page.settle();
    assert.deepEqual(hinted(page), ["no-volume"]);
  },

  async "a view that is saved has them, with their numbers"() {
    const page = await open("Cuerpo");
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    page.click("save");
    const { drawn } = page.saved[0].canvas.pen;
    const lines = drawn.filter(({ what }) => what === "line").map(({ path }) => path);
    assert(lines.includes(outline(page)));
    const texts = drawn.filter(({ what }) => what === "text").map(({ text }) => text);
    assert(texts.includes("V1"));
    assert(texts.join(" ").includes("V1: " + listed(page)[0]), texts.join(" "));
  },
};

await run(checks);
