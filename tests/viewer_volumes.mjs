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
// The sides of the balls themselves, in pixels of the image: middle and radii.
function sides(page, image) {
  const { box } = page, svg = page.$("balls");
  const path = svg.children[1].attributes.d ?? "";
  assert.equal(svg.classList.has("drawn"), path !== "");
  assert.equal(svg.children[0].attributes.d ?? "", path);
  const [wide, high] = [image.width / box.width, image.height / box.height];
  return [...path.matchAll(/M(\S+) (\S+)A(\S+) (\S+) 0 1 0 (\S+) (\S+?)A[^Z]+Z/g)].map((found) => {
    const [x1, y, across, down, x2] = found.slice(1).map(Number);
    return { x: ((x1 + x2) / 2 - box.left + STAGE.left) * wide, y: (y - box.top + STAGE.top) * high, across: across * wide, down: down * high };
  });
}
const close = (got, expected, what) => assert(Math.abs(got - expected) < 1e-3, `${what}: ${got} and not ${expected}`);
// Where a ball has its side in an image this far from its middle, in mm.
function sideIs(found, [x, y], radius, far, image, what) {
  if (Math.abs(far) >= radius) {
    assert.deepEqual(found, [], what);
    return false;
  }
  assert.equal(found.length, 1, what);
  const mm = Math.sqrt(radius ** 2 - far ** 2);
  for (const [got, expected] of [[found[0].x, x], [found[0].y, y], [found[0].across, mm / image.col], [found[0].down, mm / image.row]]) {
    close(got, expected, what);
  }
  return true;
}
const places = async (page, series) => JSON.parse(new TextDecoder().decode(await (await page.fetch("p/" + series)).arrayBuffer()));
const goes = (page, i = 0) => page.$("volumes-list").children[i].children[2];
// The value of a pixel of an image: its row and its column.
const valueAt = (image, y, x) => image.raw[y * image.width + x] * image.slope + image.intercept;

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
// Where the two lines of a panel meet, one upright and one lying.
function cross(panel) {
  const lines = panel.$("crossing").children[1].attributes.d.split("M").slice(1).map((line) => line.split(/[ L]/).map(Number));
  assert.equal(lines.length, 2);
  const upright = lines.find(([x1, , x2]) => Math.abs(x1 - x2) < 1e-6), lying = lines.find(([, y1, , y2]) => Math.abs(y1 - y2) < 1e-6);
  return { clientX: STAGE.left + upright[0], clientY: STAGE.top + lying[1] };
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
    assert.equal(page.reading, `r ${said(radius, 1)} mm\n⌀ ${said(2 * radius, 1)} mm`);
    // With the radius itself, from the middle to the hand.
    const [from, to] = page.line;
    for (const [end, at] of [[from, spot(10.5, 9.5)], [to, spot(13.5, 11.5)]]) {
      for (const side of ["clientX", "clientY"]) close(end[side], at[side], side);
    }
    assert.equal(sides(page, page.size).length, 0, "it is of the hand yet");
    // It is not over the ball, that would hide what is inside.
    const [reading] = page.boxes, middle = spot(10.5, 9.5), far = Math.hypot(to.clientX - from.clientX, to.clientY - from.clientY);
    const [left, top] = [middle.clientX - STAGE.left, middle.clientY - STAGE.top];
    assert(reading.right <= left - far || reading.left >= left + far || reading.bottom <= top - far || reading.top >= top + far,
      JSON.stringify({ reading, left, top, far }));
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

  async "the ball itself is drawn in every slice that it goes through"() {
    const page = await open("Cuerpo");
    const start = page.at, radius = 4 * page.size.col;
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    const counted = (await known(page)).drawn[""];
    page.key("Home");
    await page.settle();
    let seen = 0, alone = 0;
    for (let at = 0; at < page.count; at++) {
      const far = (at - start) * 3.27, what = "image " + at;
      const there = sideIs(sides(page, page.size), [10.5, 9.5], radius, far, page.size, what);
      assert.deepEqual(tags(page), there ? ["V1"] : [], what);
      seen += there;
      // Also where nothing gets to the threshold.
      alone += there && !counted[at];
      page.key("ArrowDown");
      await page.settle();
    }
    assert(seen > 6 && alone > 0, `${seen}, ${alone}`);
    // Enlarged it is still in its place.
    await page.slide("slice", start + 1);
    page.key("+");
    sideIs(sides(page, page.size), [10.5, 9.5], radius, 0, page.size, "enlarged");
  },

  async "and in the three planes, from any of them"() {
    const page = await open("Cuerpo");
    page.click("planes");
    await page.settle();
    const { second, third } = page, heights = (await places(page, page.series.value)).map((plane) => plane[2]);
    // Rows go to the back and columns to the left; in a cut, the head is up.
    const lowest = Math.min(...heights), up = (at) => heights.length - 0.5 - (heights[at] - lowest) / 3.27;
    const index = (panel) => parseInt(panel.$("where").textContent) - 1;
    const image = (panel) => page.image(`i/${panel.series.value}/${index(panel)}`);
    const check = async ([col, row, height], radius, what) => {
      const [slice, front, side] = await Promise.all([page, second, third].map(image));
      let seen = 0;
      seen += sideIs(sides(page, slice), [col, row], radius, (up(page.at) - height) * 3.27, slice, what + ", slice");
      seen += sideIs(sides(second, front), [col, height], radius, (index(second) + 0.5 - row) * 4.1, front, what + ", front");
      seen += sideIs(sides(third, side), [row, height], radius, (index(third) + 0.5 - col) * 3.9, side, what + ", side");
      return seen;
    };
    const height = up(page.at);
    await ball(page, [10.5, 9.5, 15.5, 9.5]);
    assert.equal(await check([10.5, 9.5, height], 5 * 3.9, "from a slice"), 3);
    page.click("erase-volumes");
    // Out of the threshold, out of the images and without an answer, it is there too.
    page.lost = "v/";
    const front = await image(second), row = index(second) + 0.5;
    const spot = (x, y) => second.over([x / front.width, y / front.height]);
    second.stage.fire("pointerdown", spot(9.25, 7.75));
    second.stage.fire("pointermove", spot(12.25, 7.75));
    second.stage.fire("pointerup", spot(12.25, 7.75));
    await page.settle();
    assert(listed(page)[0].endsWith("no se ha podido calcular."), listed(page)[0]);
    await check([9.25, row, 7.75], 3 * 3.9, "from the front");
    assert.equal(sides(second, front).length, 1);
    // The others do not go through it: they do when the cross gets there.
    second.click("volume");
    second.stage.fire("pointerdown", spot(9.5, 7.5));
    second.stage.fire("pointerup", spot(9.5, 7.5));
    await page.settle();
    assert.equal(await check([9.25, row, 7.75], 3 * 3.9, "with the cross"), 3);
    // Back to one plane, the one drawn in a cut is still in the slices.
    page.click("planes");
    await page.settle();
    assert.equal(sides(page, await image(page)).length, 1);
  },

  async "the cross goes to the highest value"() {
    const page = await open("Cuerpo");
    page.click("planes");
    await page.settle();
    const { second, third } = page, panels = [page, second, third];
    const index = (panel) => parseInt(panel.$("where").textContent) - 1;
    const there = async (its, what) => {
      for (const panel of panels) {
        const view = panel.series.value, [at, y, x] = its.top[view.slice(1)];
        assert.equal(index(panel), at, `${what}, ${view}`);
        // The cross is in the middle of that pixel, and it has that value.
        const image = await page.image(`i/${view}/${at}`), pixel = panel.under(cross(panel));
        close(pixel[0] * image.width, x + 0.5, what);
        close(pixel[1] * image.height, y + 0.5, what);
        assert(Math.abs(valueAt(image, y, x) - its.max) < 1e-3 * its.max, `${what}, ${view}: ${its.max}`);
      }
    };
    const before = panels.map(index);
    // Far from the spot: its highest value is at a side of the ball.
    await ball(page, [7.5, 7.5, 10.5, 7.5]);
    const first = await known(page);
    assert.notDeepEqual(panels.map(index), before);
    await there(first, "after drawing");
    await ball(page, [16.5, 11.5, 18.5, 11.5]);
    const its = await known(page);
    await there(its, "another");
    // And back, with the button of each one.
    goes(third, 0).fire("click");
    await page.settle();
    await there(first, "by the button");
    // What a person does while it is worked out is not undone.
    page.stage.fire("pointerdown", page.over([0.5, 0.5]));
    page.stage.fire("pointermove", page.over([0.62, 0.5]));
    page.stage.fire("pointerup", page.over([0.62, 0.5]));
    page.click("previous");
    const now = panels.map(index);
    await page.settle();
    assert.deepEqual(panels.map(index), now);
    assert.equal(listed(page).length, 3);
    // Another threshold is no other place.
    page.$("rule").value = "all";
    page.$("rule").fire("change");
    await page.settle();
    assert.deepEqual(panels.map(index), now);
  },

  async "in one plane a button goes to it"() {
    const page = await open("Cuerpo");
    await ball(page, [7.5, 7.5, 11.5, 7.5]);
    const start = page.at, { top } = await known(page);
    // Who is looking at a slice is not taken away from it.
    assert.notEqual(top[""][0], start);
    assert.deepEqual([goes(page).hidden, goes(page).textContent], [false, "Ir a su máximo"]);
    goes(page).fire("click");
    await page.settle();
    assert.equal(page.at, top[""][0]);
    // From the whole body at once, to that slice.
    page.click("overall");
    await page.settle();
    assert(page.series.value.endsWith("-all"));
    assert.deepEqual([sides(page, page.size), tags(page)], [[], []]);
    goes(page).fire("click");
    await page.settle();
    assert.deepEqual([page.series.value.endsWith("-all"), page.at], [false, top[""][0]]);
    // Enlarged, it is brought to the middle, as far as there is image.
    for (let i = 0; i < 5; i++) page.key("+");
    page.key("Home");
    goes(page).fire("click");
    await page.settle();
    const spot = page.over([(top[""][2] + 0.5) / page.size.width, (top[""][1] + 0.5) / page.size.height]);
    assert(spot.clientX > STAGE.left && spot.clientX < STAGE.left + STAGE.width, "across");
    assert(spot.clientY > STAGE.top && spot.clientY < STAGE.top + STAGE.height, "down");
    // Without a highest value there is nowhere to go.
    page.key("0");
    await ball(page, [2, 2, 9, 9]);
    assert.equal(goes(page, 1).hidden, true);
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
    assert.deepEqual([tags(page), page.$("outlines").classList.has("drawn")], [["V1"], false]);
    assert.equal(sides(page, page.size).length, 1);
    // The arrows and the numbers that are typed there are for the box.
    const { at } = page;
    page.key("ArrowDown", page.$("from"));
    assert.equal(page.at, at);
  },

  async "without all of it, it says why"() {
    const page = await open("Cuerpo");
    await ball(page, [2, 2, 9, 9]);
    assert(listed(page)[0].endsWith("se sale de las imágenes. Dibuja una más pequeña."), listed(page)[0]);
    assert.deepEqual([tags(page), sides(page, page.size).length], [["V1"], 1]);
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
    assert(lines.includes(page.$("balls").children[1].attributes.d));
    const texts = drawn.filter(({ what }) => what === "text").map(({ text }) => text);
    assert(texts.includes("V1"));
    assert(texts.join(" ").includes("V1: " + listed(page)[0]), texts.join(" "));
  },
};

await run(checks);
