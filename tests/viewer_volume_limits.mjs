// Volumes of a PET that are very small, or very large, or next to something
// brighter: node viewer_volume_limits.mjs ADDRESS
//
// `viewer_volume_limits.rs` starts it and makes the images.
import assert from "node:assert";
import { run } from "./browser/browser.mjs";
import { asked, ball, known, listed, open, said } from "./browser/volumes.mjs";

const set = async (page, rule, value) => {
  page.$("rule").value = rule;
  page.$("rule").fire("change");
  if (value !== undefined) {
    page.$("from").value = value;
    page.$("from").fire("change");
  }
  await page.settle();
};
const middle = async (page) => page.slide("slice", page.count / 2);

const checks = {
  async "a volume of some voxels is not nothing"() {
    const page = await open("Raton");
    await middle(page);
    await ball(page, [12, 12, 16, 12]);
    const its = await known(page), text = listed(page)[0];
    assert.equal(its.count, 8);
    assert(Math.abs(its.ml - 0.000512) < 1e-9, its.ml);
    // With its first three figures, and the grams too.
    assert(text.includes("MTV 0,000512 ml"), text);
    const grams = its.mean * its.ml;
    assert(grams > 1e-4 && grams < 0.1, grams);
    assert(text.includes(`TLG ${said(grams, 2 - Math.floor(Math.log10(grams)))} g`), text);
    // One that is not so small, as always.
    await set(page, "all");
    const all = await known(page);
    assert(all.ml > 0.01 && all.ml < 0.1, all.ml);
    assert(listed(page)[0].includes(`volumen ${said(all.ml, 4)} ml`), listed(page)[0]);
    // From its middle, the first one would be moved.
    page.click("erase-volumes");
    await ball(page, [12, 12, 23, 12]);
    const large = await known(page);
    assert(large.ml > 0.1);
    assert(listed(page)[0].includes(`volumen ${said(large.ml, 2)} ml`), listed(page)[0]);
  },

  async "a threshold of nearly nothing is one"() {
    const page = await open("Raton");
    await middle(page);
    await ball(page, [12, 12, 16, 12]);
    const all = async () => {
      const its = await known(page);
      // The ball is of about 268 voxels, and all have something.
      assert(its.count > 200, JSON.stringify(its));
      assert(!/no se ha podido|0,00\./.test(listed(page)[0]), listed(page)[0]);
      return asked(page).at(-1).split("/").at(-1);
    };
    for (const [kind, value] of [["part", 0.0004], ["part", 1e-9], ["suv", 0.0004], ["suv", 2.5e-10]]) {
      await set(page, kind, value);
      const sent = await all();
      assert(/^[\d.]+p?$/.test(sent) && parseFloat(sent) === value, `${value} was sent as ${sent}`);
      assert.equal(Number(page.$("from").value), value);
    }
    // As written, and not rounded.
    await set(page, "suv", 1.23456);
    assert.equal(parseFloat(asked(page).at(-1).split("/").at(-1)), 1.23456);
    // What cannot even be written is not taken.
    for (const value of [1e-30, 1e30]) {
      await set(page, "suv", value);
      assert.equal(Number(page.$("from").value), 1.23456);
    }
  },

  async "a peak that is of what is next to it is said to be"() {
    const page = await open("Vecino");
    await middle(page);
    // Up to a voxel before the bright part.
    await ball(page, [7.5, 10.5, 9.4, 10.5]);
    await set(page, "all");
    const its = await known(page), why = "El SUVpeak es mayor que el SUVmax porque";
    assert(its.peak > 1.2 * its.max, `${its.peak} ${its.max}`);
    assert(listed(page)[0].includes(why), listed(page)[0]);
    await set(page, "part", 41);
    assert(listed(page)[0].includes(why), listed(page)[0]);
    // Far from it there is nothing to say, not even of what is lost in a sum.
    await ball(page, [4.5, 6.5, 6.4, 6.5]);
    const far = await known(page);
    assert(far.peak !== null && far.peak < far.max * (1 + 1e-9));
    assert(!listed(page)[1].includes(why), listed(page)[1]);
  },

  async "one with too many voxels says so"() {
    const page = await open("Enorme");
    await middle(page);
    await ball(page, [85.5, 85.5, 169.5, 85.5]);
    assert(listed(page)[0].endsWith("tiene demasiados vóxeles. Dibuja una más pequeña."), listed(page)[0]);
  },
};

await run(checks);
