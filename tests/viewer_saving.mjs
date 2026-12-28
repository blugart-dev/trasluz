// Saving what is seen: node viewer_saving.mjs ADDRESS
//
// `viewer_saving.rs` starts it and makes the images. The small browser keeps what
// is drawn, in its order and in pixels of the picture.
import assert from "node:assert";
import { Page, STAGE, run } from "./browser/browser.mjs";

const CAVEAT = "No apta para diagnóstico. Hecha con Trasluz, que no es un dispositivo médico.";
const option = (page, name) => page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all")).value;
async function open(name = "Torax") {
  const page = new Page();
  await page.settle();
  await page.choose(name ? option(page, name) : page.series.options.find((one) => !one.dataset.about).value);
  return page;
}
// The last picture: its size, and what it has, in the measures of the screen.
function save(page) {
  const before = page.saved.length;
  page.click("save");
  assert.equal(page.saved.length, before + 1, "nothing was saved");
  const { name, kind, canvas } = page.saved.at(-1);
  assert.equal(kind, "image/png");
  const times = canvas.width / STAGE.width;
  const drawn = canvas.pen.drawn.map((one) => ({ ...one, place: one.place.map((value) => value / times) }));
  return { name, canvas, times, drawn, texts: drawn.filter(({ what }) => what === "text").map(({ text }) => text) };
}
const near = (a, b) => a.length === b.length && a.every((one, i) => Math.abs(one - b[i]) < 0.51);
const box = (page) => [page.box.left - STAGE.left, page.box.top - STAGE.top, page.box.width, page.box.height];

// The image is where it is on the screen, with the same pixels, and nothing goes out of the picture.
function same(page, saved) {
  const images = saved.drawn.filter(({ what }) => what === "image");
  assert.equal(images.length, 1);
  assert(near(images[0].place, box(page)), `${images[0].place} and not ${box(page)}`);
  assert.deepEqual(images[0].pixels, [...page.pixels]);
  const high = saved.canvas.height / saved.times;
  for (const { what, place: [left, top, width, height], text } of saved.drawn) {
    if (what !== "text") continue;
    assert(left >= 0 && top >= 0 && left + width <= STAGE.width + 0.5 && top + height <= high + 0.5, `"${text}" is out`);
  }
  // What is said below is over the image, and not the other way.
  const last = saved.drawn.findLastIndex(({ what, color }) => what === "box" && color === "#12161b");
  assert(last > saved.drawn.indexOf(images[0]));
  assert.equal(saved.drawn[last].place[1], STAGE.height);
}

const checks = {
  async "the image, its letters, its window, and nothing of whose it is"() {
    const page = await open();
    const saved = save(page);
    same(page, saved);
    assert.equal(saved.name, `trasluz-${page.series.value}-${page.at + 1}.png`);
    const window = `Ancho ${Number(page.$("width").value).toLocaleString("es")} · Nivel ${Number(page.$("level").value).toLocaleString("es")} HU`;
    // All that it says.
    const expected = ["R", "L", "A", "P", ...page.$("position").textContent.split("\n"), CAVEAT, window];
    assert.deepEqual([...saved.texts].sort(), expected.sort());
    // Each letter is at its side.
    const middle = (letter) => {
      const [left, top, width, height] = saved.drawn.find(({ text }) => text === letter).place;
      return [left + width / 2, top + height / 2];
    };
    assert(middle("R")[0] < 30 && middle("L")[0] > STAGE.width - 30);
    assert(middle("A")[1] < 30 && middle("P")[1] > STAGE.height - 30 && middle("P")[1] < STAGE.height);
    for (const letter of ["R", "L"]) assert(Math.abs(middle(letter)[1] - STAGE.height / 2) < 1);
    for (const letter of ["A", "P"]) assert(Math.abs(middle(letter)[0] - STAGE.width / 2) < 1);
    // Black as white is said.
    page.click("invert");
    assert(save(page).texts.includes(window + " · Invertida"));
  },

  // Where there is little room the page puts a letter below what is next to it, and
  // so does the picture.
  async "each text is where it is on the screen"() {
    const page = await open();
    page.$("side-bottom").at = [0.5, 0.8];
    page.$("position").at = [0.6, 1];
    const saved = save(page);
    for (const [id, text] of [["side-bottom", "P"], ["position", page.$("position").textContent.split("\n")[0]]]) {
      const { left, top, width, height } = page.$(id).getBoundingClientRect();
      const place = [left - STAGE.left, top - STAGE.top, width, height];
      assert(saved.drawn.some((one) => one.what === "box" && near(one.place, place)), id);
      const its = saved.drawn.find((one) => one.text === text).place;
      assert(its[0] >= place[0] && its[1] >= place[1] && its[1] + its[3] <= place[1] + height, id);
    }
    // One that just fits on the screen is not broken in two, one over the other.
    page.$("position").tight = true;
    const { texts } = save(page);
    for (const line of page.$("position").textContent.split("\n")) assert(texts.includes(line), `${line} in ${texts}`);
  },

  async "the description and the date only if they are asked for"() {
    const page = await open();
    const about = page.$("about").textContent;
    assert(about.startsWith("Torax") && about.includes("2024") && !page.$("with-about").hidden);
    page.$("named").checked = true;
    const saved = save(page);
    assert(saved.texts.includes(about));
    assert(!/torax|2024/i.test(saved.name));
    // It was for that series.
    await page.choose(option(page, "Cuerpo"));
    assert.equal(page.$("named").checked, false);
    const other = save(page).texts.join(" ");
    assert(!/Torax|Cuerpo|2024|SECRET|Paciente/.test(other), other);
  },

  async "what is measured, enlarged and moved"() {
    const page = await open();
    page.click("measure");
    page.drag(page.over([0.2, 0.3]), page.over([0.7, 0.3]));
    let saved = save(page);
    const reading = page.readings[0];
    assert(reading.endsWith("mm") && saved.texts.includes(reading));
    const lines = saved.drawn.filter(({ what, path }) => what === "line" && path);
    assert.deepEqual(lines.map(({ path }) => path), [page.drawn, page.drawn]);
    assert.deepEqual(lines.map(({ color }) => color), ["#000", "#ffe14d"]);
    // Two of them have their numbers.
    page.click("rectangle");
    page.drag(page.over([0.1, 0.5]), page.over([0.6, 0.9]));
    page.wheel(-300, { ctrlKey: true });
    page.click("rectangle");
    page.drag(page.over([0.5, 0.5]), page.over([0.55, 0.52]));
    assert(page.zoom > 1);
    saved = save(page);
    same(page, saved);
    for (const text of ["1", "2", ...page.readings.flatMap((one) => one.split("\n"))]) assert(saved.texts.includes(text), text);
    page.boxes.forEach(({ left, top }) => {
      assert(saved.drawn.some(({ what, place }) => what === "box" && near(place.slice(0, 2), [left, top])));
    });
    // As sharp as the image, up to a limit.
    assert(saved.canvas.width >= STAGE.width && saved.canvas.width <= 4096);
  },

  async "a cut with its missing slice, its cross and its PET"() {
    const page = await open();
    page.$("pet").value = option(page, "Cuerpo");
    page.$("pet").fire("change");
    await page.settle();
    page.click("planes");
    await page.settle();
    const cut = page.second, saved = save(cut);
    same(cut, saved);
    assert.equal(saved.name, `trasluz-${cut.series.value}-${cut.at + 1}.png`);
    assert(/^trasluz-\d+-(cor|sag|tra)-\d+\.png$/.test(saved.name), saved.name);
    assert(saved.texts.includes(cut.$("plane").textContent) && cut.$("plane").textContent);
    assert(saved.texts.includes(cut.$("scale-text").textContent) && saved.texts.join(" ").includes("SUVbw"));
    // The warning of the breathing goes with it, in as many lines as it takes.
    assert(saved.texts.join(" ").includes(cut.$("about-fusion").textContent));
    const crossing = cut.$("crossing").children[1].attributes.d;
    assert.equal(saved.drawn.filter(({ path }) => path === crossing).length, 2);
    const { missing, width, height } = await cut.image();
    const [left, top, wide, high] = box(cut);
    const bands = saved.drawn.filter(({ what }) => what === "clip").map(({ place }) => place);
    assert.equal(bands.length, 1);
    const [from, up, to, down] = missing[0];
    assert(near(bands[0], [left + from / width * wide, top + up / height * high, (to - from) / width * wide, (down - up) / height * high]));
  },

  async "nothing is saved while what is seen is not what is said"() {
    const page = await open();
    assert(!page.off("save"));
    const none = () => {
      const before = page.saved.length;
      assert(page.off("save"));
      page.click("save");
      assert.equal(page.saved.length, before);
    };
    page.$("pet").value = option(page, "Cuerpo");
    page.$("pet").fire("change");
    none();
    await page.settle();
    assert(!page.off("save"));
    // One that has not been asked for yet.
    page.key("Home");
    none();
    await page.settle();
    assert(!page.off("save"));
    // And one that cannot be read, which is not that it is late.
    const bad = new Page();
    bad.unreadable.add(`i/${page.series.value}/10`);
    await bad.settle();
    await bad.choose(page.series.value);
    bad.key("End");
    await bad.settle();
    assert(!bad.$("unreadable").hidden && bad.off("save"));
    bad.click("save");
    assert.equal(bad.saved.length, 0);
  },

  async "if it cannot be, it says so"() {
    const page = await open();
    page.cannotSave = true;
    page.click("save");
    assert(page.saved.length === 0 && !page.$("not-saved").hidden);
    page.cannotSave = false;
    save(page);
    assert(page.$("not-saved").hidden);
  },

  async "one in colour has no window"() {
    const page = await open(null);
    const saved = save(page);
    same(page, saved);
    assert.deepEqual(saved.texts, [CAVEAT]);
    assert(page.$("with-about").hidden);
  },
};
await run(checks);
