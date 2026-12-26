// Series of several people side by side: node viewer_people.mjs ADDRESS
//
// `viewer_pairs.rs` starts it and makes the images. Two people are never compared
// as if they were one, and a doubt is always said.
import assert from "node:assert";
import { Page, run } from "./browser/browser.mjs";

const option = (page, name) => {
  const found = page.series.options.find((one) => one.dataset.about?.startsWith(name));
  assert(found, "no " + name);
  return found.value;
};
async function open(name, other) {
  const page = new Page();
  await page.settle();
  await page.choose(option(page, name));
  page.click("compare");
  await page.settle();
  const asked = page.requests.length;
  await page.second.choose(option(page, other));
  return [page, page.second, page.requests.slice(asked)];
}
const state = (page) => {
  const refused = !page.$("refused-b").hidden, doubt = !page.$("doubt").hidden;
  assert(!(refused && doubt), "one thing or the other");
  return refused ? "refused" : doubt ? "doubt" : "fine";
};

const NAMES = ["Ana uno", "Ana dos", "Ana otra", "Luis", "Duda", "Nadie", "Mezcla", "Escrita"];
// Which ones may be compared, from what their files say.
const FINE = ["Ana uno/Ana dos", "Ana uno/Ana otra", "Ana dos/Ana otra"];
const DOUBT = ["Ana uno/Duda", "Ana dos/Duda", "Ana otra/Duda", "Ana uno/Nadie", "Ana dos/Nadie", "Ana otra/Nadie", "Luis/Nadie",
  "Duda/Nadie", "Nadie/Escrita",
  // One study that writes her in two ways.
  "Ana uno/Escrita", "Ana dos/Escrita", "Ana otra/Escrita"];
// "Duda/Escrita" is not one of them: without a number, one of those two ways is
// another person.

const checks = {
  async "every pair is refused, told or let, as its files say"() {
    const seen = { fine: 0, doubt: 0, refused: 0 };
    const pairs = NAMES.flatMap((name, i) => NAMES.slice(i + 1).map((other) => [name, other]));
    // Most of the time goes in waiting: several at once.
    const some = async () => {
      for (let next = pairs.shift(); next; next = pairs.shift()) {
        const [name, other] = next, pair = `${name}/${other}`;
        const expected = FINE.includes(pair) ? "fine" : DOUBT.includes(pair) ? "doubt" : "refused";
        for (const [one, two] of [[name, other], [other, name]]) {
          const [page, second, asked] = await open(one, two);
          const got = state(page);
          assert.equal(got, expected, `${one} and ${two}`);
          seen[got]++;
          await page.check();
          if (got !== "refused") {
            await second.check();
            continue;
          }
          // Not one of its images is asked for, nor seen.
          assert(second.canvas.classList.has("absent"));
          assert.deepEqual(asked.filter((route) => route.startsWith(`i/${second.series.value}/`)), []);
          assert(second.$("refused").textContent.length > 20);
          assert(second.$("loading").hidden && page.$("link").hidden);
          assert.equal(page.$("pairing").textContent, "");
          second.key("ArrowDown"); second.wheel(100); second.click("next");
          second.click("measure");
          second.drag(second.middle, { clientX: 100, clientY: 200 });
          await page.settle();
          assert(second.canvas.classList.has("absent"));
          assert.deepEqual(second.readings, []);
          assert(!page.requests.slice(-3).some((route) => route.startsWith(`i/${second.series.value}/`)));
        }
      }
    };
    await Promise.all([some(), some(), some(), some()]);
    assert(seen.fine === 6 && seen.doubt === 24 && seen.refused > 10, JSON.stringify(seen));
  },

  async "it looks again when either of them changes"() {
    const [page, second] = await open("Ana uno", "Ana otra");
    await page.choose(option(page, "Luis"));
    assert.equal(state(page), "refused");
    assert(second.canvas.classList.has("absent"));
    await page.check();
    await page.choose(option(page, "Duda"));
    assert.equal(state(page), "doubt");
    await second.check();
    await page.choose(option(page, "Ana dos"));
    assert.equal(state(page), "fine");
    await second.check();
    await second.choose(option(page, "Luis"));
    assert.equal(state(page), "refused");
    // Alone, nobody is taken for anybody.
    page.click("compare");
    await page.choose(option(page, "Mezcla"));
    assert.equal(page.$("doubt").hidden, true);
    await page.check();
  },

  async "it does not begin with someone else"() {
    for (const name of NAMES) {
      const page = new Page();
      await page.settle();
      await page.choose(option(page, name));
      page.click("compare");
      await page.settle();
      const got = state(page);
      assert(name === "Mezcla" || got !== "refused", name);
      if (name.startsWith("Ana")) assert.equal(got, "fine", name);
    }
    // Nor from the address.
    const page = new Page();
    await page.settle();
    const again = new Page(`#${option(page, "Ana uno")}+${option(page, "Luis")}`);
    await again.settle();
    assert.equal(state(again), "refused");
    assert(!again.requests.some((route) => route.startsWith(`i/${option(page, "Luis")}/`)));
  },

  // Whose each one is, over its image.
  async "each image says whose it is"() {
    const [page, second] = await open("Ana uno", "Luis");
    assert(page.$("whose").textContent.startsWith("Paciente 1"));
    assert(second.$("whose").textContent.startsWith("Paciente 2"));
    assert.notEqual(page.$("whose").className, second.$("whose").className);
  },
};

await run(checks);
