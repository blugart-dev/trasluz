// Two series of one person side by side: node viewer_pairs.mjs ADDRESS
//
// `viewer_pairs.rs` starts it and makes the images.
import assert from "node:assert";
import { html, Page, run } from "./browser/browser.mjs";

const option = (page, name) => {
  const found = page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all"));
  assert(found, "no " + name);
  return found.value;
};
// Two series, one next to the other.
async function open(name, other, more = {}) {
  const page = new Page(more.hash ?? "", more.tab);
  await page.settle();
  await page.choose(option(page, name));
  page.click("compare");
  await page.settle();
  await page.second.choose(option(page, other));
  return [page, page.second];
}
// In mm, towards the head or whatever it goes to.
const place = (page) => {
  const [, letter, mm] = page.$("position").textContent.match(/^([A-Z]*) ?([\d,]+) mm/) ?? [];
  assert(mm, page.$("position").textContent);
  return (/[FRA]/.test(letter) ? -1 : 1) * Number(mm.replace(",", "."));
};
const told = (page) => page.$("pairing").textContent;
const far = (page) => (page.$("far").hidden ? "" : page.$("far").textContent);
// Goes to the slice at this place. They are evenly spaced.
async function to(page, mm) {
  const go = async (index) => {
    page.$("slice").value = index + 1;
    page.$("slice").fire("input");
    await page.settle();
    return place(page);
  };
  const first = await go(0), second = await go(1);
  assert.equal(await go(Math.round((mm - first) / (second - first))), mm);
}
const crossing = (page) => {
  const path = page.$("crossing-line").attributes.d;
  if (!path) return null;
  return path.slice(1).split(/[ L]/).map(Number).map((one, i) => {
    const { box, stage } = page, around = stage.getBoundingClientRect();
    return i % 2 ? (one + around.top - box.top) / box.height : (one + around.left - box.left) / box.width;
  });
};
// Of the screen, for each pixel.
async function mm(page) {
  const { width, col } = await page.image();
  return width * col / page.box.width;
}
async function same(page, second) {
  const [one, other] = [await mm(page), await mm(second)];
  assert(Math.abs(one / other - 1) < 1e-6, `${one} mm in one and ${other} in the other`);
}
const near = (a, b) => assert(a && a.every((one, i) => Math.abs(one - b[i]) < 1e-6), `${a} and not ${b}`);

const checks = {
  async "one image is as it was until two are wanted"() {
    const page = new Page();
    await page.settle();
    assert(page.$("screen-b").hidden && page.$("together").hidden && page.$("choice-b").hidden);
    assert.equal(page.requests.some((route) => route.startsWith("p/")), false);
    page.click("compare");
    await page.settle();
    assert(!page.$("screen-b").hidden && !page.$("together").hidden && !page.$("choice-b").hidden);
    assert(page.$("frame").classList.has("two"));
    const { second } = page;
    assert.notEqual(second.series.value, page.series.value);
    assert.equal(page.world.location.hash, `#${page.series.value}+${second.series.value}`);
    await page.check();
    await second.check();
    page.click("compare");
    await page.settle();
    assert(page.$("screen-b").hidden && page.$("together").hidden && page.$("choice-b").hidden);
    assert(!page.$("frame").classList.has("two"));
    assert.equal(page.world.location.hash, "#" + page.series.value);
    // Nothing more is asked for the one that is not seen.
    const before = page.requests.length;
    page.key("End");
    await page.settle();
    assert(page.requests.slice(before).every((route) => route.startsWith(`i/${page.series.value}/`)));
  },

  async "the address leads to both"() {
    const [page, second] = await open("Axial", "Otro");
    const { hash } = page.world.location;
    const again = new Page(hash);
    await again.settle();
    assert.equal(again.series.value, page.series.value);
    assert.equal(again.second.series.value, second.series.value);
    await again.second.check();
    for (const odd of [hash.replace(/\+.*/, "+99"), hash.replace(/\+.*/, "+"), "#+", "#99+99"]) {
      const page = new Page(odd);
      await page.settle();
      await page.check();
    }
  },

  async "with one point of reference they go together by their place"() {
    const [page, second] = await open("Axial", "Fino");
    assert(told(page).startsWith("Se mueven juntas"), told(page));
    assert(told(page).includes("no lo nota"), "it does not say what it cannot know");
    for (const [mm, other] of [[12, 12], [21, 21], [33, 33], [15, 15]]) {
      await to(page, mm);
      assert.equal(place(second), other);
      assert.equal(far(page), "");
      await second.check();
    }
    // And the other way, to the nearest one.
    for (const [mm, other] of [[20, 21], [22, 21], [25, 24], [10, 9]]) {
      await to(second, mm);
      assert.equal(place(page), other, "for " + mm);
      assert.equal(far(page), "");
    }
    // Where one has no slices, it is said.
    await to(page, 0);
    assert.equal(place(second), 10);
    assert(far(page).includes("10,0 mm"), far(page));
    await to(page, 12);
    assert.equal(far(page), "");
    // Each one alone if that is wanted, and again.
    page.click("link");
    assert.equal(page.$("link").attributes["aria-pressed"], "false");
    await to(page, 30);
    assert.equal(place(second), 12);
    page.click("link");
    await page.settle();
    assert.equal(place(second), 30);
  },

  // The wheel, the keys and the hand are ways to go too.
  async "any way to go moves both"() {
    const [page, second] = await open("Axial", "Fino");
    await to(page, 15);
    page.wheel(100);
    await page.settle();
    assert.equal(place(second), place(page));
    assert.notEqual(place(page), 15);
    second.stage.fire("pointerdown", second.middle);
    second.stage.fire("pointerup", second.middle);
    const before = place(second);
    page.key("ArrowDown");
    await page.settle();
    assert.equal(Math.abs(place(second) - before), 1, "the keys are not of the one that was touched");
    assert(Math.abs(place(page) - place(second)) <= 1.5);
  },

  async "without it, only from what a person pairs"() {
    for (const [other, from, up] of [["Otro", 110, 1], ["Sin referencia", 60, 1], ["Al reves", 212, 1]]) {
      const [page, second] = await open("Axial", other);
      assert(!/juntas por/.test(told(page)), other + ": " + told(page));
      await to(page, 12);
      const alone = place(second);
      await to(page, 21);
      assert.equal(place(second), alone, other + " moved alone");
      await to(page, 12);
      await to(second, from);
      assert.equal(place(page), 12);
      page.click("link");
      assert(told(page).startsWith("Emparejadas a mano"), told(page));
      await to(page, 18);
      assert.equal(place(second), from + 6 * up, other);
      await to(page, 6);
      assert.equal(place(second), from - 6 * up, other);
      await to(second, from + 6 * up);
      assert.equal(place(page), 18, other);
      page.click("link");
      assert(!told(page).startsWith("Emparejadas"), told(page));
      await to(page, 12);
      assert.equal(place(second), from + 6 * up);
      // What was paired is of those two series.
      page.click("link");
      await second.choose(option(page, "Fino"));
      await second.choose(option(page, other));
      assert(!told(page).startsWith("Emparejadas"), "still paired");
    }
  },

  async "what does not go the same way does not go together"() {
    for (const other of ["Coronal", "Eco"]) {
      const [page, second] = await open("Axial", other);
      assert(told(page).startsWith("No se pueden mover juntas"), `${other}: ${told(page)}`);
      assert.equal(page.$("link").hidden, true);
      const { at } = second;
      await to(page, 21);
      assert.equal(second.at, at);
    }
  },

  // By hand: the slice of z = 12 is at 28.4 of the 32 mm of the coronal, and that of
  // y = -4 at 11.4 of the 32 of the axial. Only as far as both images reach.
  async "a line says where the other slice goes"() {
    const [page, second] = await open("Axial", "Coronal");
    await to(page, 12);
    await to(second, -4);
    near(crossing(second), [0.08, 0.8875, 1, 0.8875]);
    near(crossing(page), [0, 0.35625, 0.92, 0.35625]);
    // The same two again after a while alone, and whatever the zoom.
    page.click("compare"); page.click("compare");
    await page.settle();
    assert.equal(second.series.value, option(page, "Coronal"));
    page.wheel(-100, { ctrlKey: true });
    near(crossing(page), [0, 0.35625, 0.92, 0.35625]);
    await to(page, 15);
    near(crossing(second), [0.08, 0.79375, 1, 0.79375]);
    // Not of the image before while another one arrives.
    {
      const [page, second] = await open("Axial", "Coronal");
      page.$("slice").value = 12;
      page.$("slice").fire("input");
      // An image kept from before is shown at once, with its own line: whether it
      // is kept depends on how fast the machine is.
      const soon = [crossing(page), crossing(second)];
      await page.settle();
      near(crossing(second), [0.08, 0.23125, 1, 0.23125]);
      [crossing(page), crossing(second)].forEach((settled, i) => soon[i] && near(soon[i], settled));
    }
    // Neither with slices side by side, nor with another point of reference.
    for (const [name, other] of [["Axial", "Fino"], ["Coronal", "Otro"], ["Coronal", "Sin referencia"], ["Coronal", "Eco"]]) {
      const [page, second] = await open(name, other);
      assert.deepEqual([crossing(page), crossing(second)], [null, null], other);
    }
  },

  // One has the tools and the keys, and it is seen which.
  async "the controls are of the image in use"() {
    const [page, second] = await open("Axial", "Otro");
    const tools = () => [!page.$("tools").hidden, !page.$("tools-b").hidden, page.$("frame").classList.has("on-b")];
    assert.deepEqual(tools(), [false, true, true], "the one that was chosen last");
    page.stage.fire("pointerdown", page.middle);
    page.stage.fire("pointerup", page.middle);
    assert.deepEqual(tools(), [true, false, false]);
    const [a, b] = [page.at, second.at];
    page.key("ArrowDown");
    assert.deepEqual([page.at, second.at], [a + 1, b]);
    second.wheel(100);
    assert.deepEqual(tools(), [false, true, true]);
    page.key("ArrowDown");
    assert.deepEqual([page.at, second.at], [a + 1, b + 2]);
    await page.settle();
    // Each one with its window, its zoom and its measurements.
    page.click("same-size");
    second.click("invert");
    second.key("+");
    assert(second.zoom > 1.4 && Math.abs(page.zoom - 1) < 1e-9);
    assert.equal(page.$("invert").attributes["aria-pressed"], "false");
    second.click("measure");
    second.drag(second.over([0.3, 0.4]), second.over([0.6, 0.5]));
    assert.deepEqual([page.readings.length, second.readings.length], [0, 1]);
    // Leaving two, the one that stays has them.
    page.click("compare-b");
    assert.deepEqual(tools(), [true, false, false]);
  },

  // What is larger in one because of its field looks as if it had grown.
  async "a millimetre is as long in both"() {
    const [page, second] = await open("Axial", "Doble");
    const said = () => page.$("sizes").textContent;
    await same(page, second);
    near([page.zoom, second.zoom], [0.5, 1]);
    assert(said().startsWith("Las dos a la misma escala"), said());
    assert.equal(page.$("same-size").attributes["aria-pressed"], "true");
    // Whoever is enlarged, the other one too, and by the same steps.
    const before = await mm(second);
    for (const [who, what] of [[second, () => second.key("+", second.stage)], [page, () => page.wheel(-100, { ctrlKey: true })],
      [second, () => second.stage.fire("dblclick", second.middle)], [page, () => page.click("zoom-in")]]) {
      who.stage.fire("pointerdown", who.middle);
      who.stage.fire("pointerup", who.middle);
      what();
      await same(page, second);
      assert.equal(page.$("zoom").textContent, second.$("zoom").textContent);
      page.tidy(); second.tidy();
    }
    page.click("whole");
    near([await mm(second)], [before]);
    // As far as the one that needs the most.
    for (let i = 0; i < 12; i++) page.click("zoom-in");
    await same(page, second);
    assert(page.off("zoom-in") && second.off("zoom-in"));
    // Another series is as the one that stays, and so are other sizes of the window.
    page.click("whole");
    page.click("zoom-in");
    await second.choose(option(page, "Fino"));
    await same(page, second);
    near([page.zoom, second.zoom], [1.5, 1.5]);
    page.resized();
    await same(page, second);
    // Alone if that is wanted, and it is said how much they differ.
    page.click("whole");
    await second.choose(option(page, "Doble"));
    page.click("same-size");
    near([page.zoom, second.zoom], [1, 1]);
    assert.equal(page.$("same-size").attributes["aria-pressed"], "false");
    assert(said().includes("la primera imagen está") && said().includes("×2 "), said());
    assert(page.$("sizes").classList.has("apart"));
    second.click("zoom-in"); second.click("zoom-in"); second.click("zoom-in");
    near([page.zoom], [1]);
    assert(said().includes("la segunda imagen está") && said().includes("×1,69 "), said());
    page.click("same-size");
    await same(page, second);
    assert(!page.$("sizes").classList.has("apart"));
    // Back to one it is as large as it fits.
    page.click("compare");
    await page.settle();
    page.key("0");
    near([page.zoom], [1]);
  },

  async "with a size that is not known it is said"() {
    const [page, second] = await open("Axial", "Eco");
    near([page.zoom, second.zoom], [1, 1]);
    assert(page.$("sizes").textContent.startsWith("No se pueden poner a la misma escala"));
    assert(page.$("same-size").hidden);
    page.key("+", page.stage);
    near([Math.min(page.zoom, second.zoom)], [1]);
    await second.choose(option(page, "Doble"));
    assert(!page.$("same-size").hidden);
    await same(page, second);
  },

  // Enlarged, the same point of the body is in the middle of both, if they are
  // told from one; if not, they move as many mm.
  async "what is enlarged is the same place"() {
    const middle = (page, [x, y], [wide, high]) => {
      const [across, down] = page.under(page.middle);
      return [x + across * wide, y + down * high];
    };
    const axial = (page) => middle(page, [-10.25, -15.4], [25, 32]);
    const wide = (page) => middle(page, [-20.5, -35.8], [50, 64]);
    const [page, second] = await open("Axial", "Campo");
    const at = page.over([0.6, 0.45]);
    page.wheel(-100, { ctrlKey: true, ...at }); page.wheel(-100, { ctrlKey: true, ...at });
    page.wheel(-100, { ctrlKey: true, ...at }); page.wheel(-100, { ctrlKey: true, ...at });
    page.wheel(-100, { ctrlKey: true, ...at });
    near(axial(page), wide(second));
    page.drag(page.middle, { clientX: page.middle.clientX - 30, clientY: page.middle.clientY + 20 });
    near(axial(page), wide(second));
    second.stage.fire("pointerdown", second.middle);
    second.stage.fire("pointerup", second.middle);
    page.key("ArrowDown", page.root, { shiftKey: true });
    near(axial(page), wide(second));
    // The one that comes later goes there too, however late it is known where.
    await second.choose(option(page, "Fino"));
    await second.choose(option(page, "Campo"));
    near(axial(page), wide(second));
    // Of two studies nobody knows it: the same way from where each one was.
    {
      const [page, second] = await open("Axial", "Doble");
      const other = (page) => middle(page, [-30.5, -30.8], [50, 64]);
      for (let i = 0; i < 6; i++) page.click("zoom-in");
      const before = [axial(page), other(second)];
      page.drag(page.middle, { clientX: page.middle.clientX - 12, clientY: page.middle.clientY + 9 });
      const moved = [axial(page), other(second)].map((now, i) => now.map((one, side) => one - before[i][side]));
      assert(Math.abs(moved[0][0]) > 0.1 && Math.abs(moved[0][1]) > 0.1, moved.join());
      near(moved[0], moved[1]);
      // What a person has put apart by hand stays so.
      page.click("same-size");
      second.drag(second.middle, { clientX: second.middle.clientX - 25, clientY: second.middle.clientY });
      const apart = other(second)[0] - axial(page)[0];
      page.click("same-size");
      near([other(second)[0] - axial(page)[0]], [apart]);
    }
    // In another direction each one stays where it is.
    {
      const [page, second] = await open("Axial", "Coronal");
      for (let i = 0; i < 4; i++) page.click("zoom-in");
      const { box } = second;
      page.drag(page.middle, { clientX: page.middle.clientX - 30, clientY: page.middle.clientY + 20 });
      assert.deepEqual(second.box, box);
      await same(page, second);
    }
  },

  async "the greys go together if it is wanted, and if they are of the same"() {
    const [page, second] = await open("Axial", "Doble");
    const type = (page, id, value) => { page.$(id).value = value; page.$(id).fire("change"); };
    const greys = (page) => ["width", "level"].map((id) => Number(page.$(id).value));
    const button = page.$("same-grey");
    assert(!button.hidden && button.attributes["aria-pressed"] === "false" && page.$("greys").hidden);
    type(second, "width", 400); type(second, "level", 40);
    assert.notDeepEqual(greys(page), [400, 40]);
    // Each one says its own on its image.
    assert.equal(second.$("shade").textContent, "Ancho 400 · Nivel 40 HU");
    assert.notEqual(page.$("shade").textContent, second.$("shade").textContent);
    page.click("same-grey");
    await page.settle();
    assert.equal(button.attributes["aria-pressed"], "true");
    assert.deepEqual([greys(page), greys(second)], [[400, 40], [400, 40]], "that of the one in use");
    assert.equal(page.$("shade").textContent, second.$("shade").textContent);
    await page.check({ low: -160, high: 240 });
    // Any way to change it, from any of them.
    page.drag(page.middle, { clientX: page.middle.clientX + 60, clientY: page.middle.clientY - 30 }, { button: 2 });
    await page.settle();
    assert.notDeepEqual(greys(page), [400, 40]);
    assert.deepEqual(greys(second), greys(page));
    second.$("windows").children[1].fire("click");
    await page.settle();
    assert.deepEqual(greys(page), [1500, -600]);
    page.key("ArrowDown");
    await page.settle();
    assert.deepEqual([greys(page), greys(second)], [[1500, -600], [1500, -600]]);
    // Another series too; and one that is not in the same unit, never.
    await second.choose(option(page, "Fino"));
    assert.deepEqual(greys(second), [1500, -600]);
    await second.choose(option(page, "Resonancia"));
    assert(button.hidden && !page.$("greys").hidden);
    assert(page.$("greys").textContent.includes("HU / sin unidad"), page.$("greys").textContent);
    assert.notDeepEqual(greys(second), [1500, -600]);
    type(second, "width", 77);
    assert.deepEqual(greys(page), [1500, -600]);
    // A series is comparable with itself, whatever it is in.
    await page.choose(option(page, "Resonancia"));
    assert(!button.hidden && page.$("greys").hidden);
    // Colours have none.
    await second.choose(option(page, "Eco"));
    assert(button.hidden && page.$("greys").hidden);
    assert.equal(second.$("shade").textContent, "");
    await page.choose(option(page, "Axial"));
    await second.choose(option(page, "Doble"));
    page.click("same-grey");
    type(page, "width", 333);
    assert.notEqual(greys(second)[0], 333);
  },

  async "the same image on both sides has the same measurements"() {
    const [page, second] = await open("Axial", "Axial");
    await to(page, 12);
    assert.equal(place(second), 12);
    page.click("measure");
    page.drag(page.over([0.3, 0.4]), page.over([0.6, 0.5]));
    assert.equal(page.readings.length, 1);
    assert.deepEqual(second.readings, page.readings);
    second.click("erase");
    assert.deepEqual(page.readings, []);
  },

  async "nobody is warned about two series of one person"() {
    const [page, second] = await open("Axial", "Coronal");
    assert.equal(page.$("doubt").hidden, true);
    assert.equal(second.$("refused").hidden, true);
  },

  async "an answer that does not come does not pair anything"() {
    const page = new Page();
    await page.settle();
    await page.choose(option(page, "Axial"));
    page.lost = "p/";
    page.click("compare");
    await page.settle();
    await page.second.choose(option(page, "Fino"));
    const before = place(page.second);
    await to(page, 24);
    assert.equal(place(page.second), before);
    assert(!told(page).startsWith("Se mueven"), told(page));
    page.lost = null;
    await to(page, 27);
    await page.settle();
    await to(page, 24);
    assert.equal(place(page.second), 24);
  },

  async "the second image has all its elements"() {
    const own = html.slice(html.indexOf('id="stage"'), html.indexOf('id="slices"'));
    for (const [, id] of own.matchAll(/ id="([\w-]+)"/g)) {
      assert.equal(html.split(` id="${id}-b"`).length, 2, id);
    }
  },
};

await run(checks);
