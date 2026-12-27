// Volumes of a PET that are moved, made larger or smaller, and counted each one in
// its own way: node viewer_volume_hands.mjs ADDRESS
//
// `viewer_volumes.rs` starts it, makes the images and checks the numbers of the
// program: here, that the page asks for the right ball.
import assert from "node:assert";
import { run } from "./browser/browser.mjs";
import { asked, ball, ballOf, close, known, listed, open, outline, placeOf, places, said, sameBall, sides, tags } from "./browser/volumes.mjs";

const MM = 3.27; // between slices
const at = (panel) => parseInt(panel.$("where").textContent) - 1;
const image = (panel) => panel.image(`i/${panel.series.value}/${at(panel)}`);
const point = (panel, size, x, y) => panel.over([x / size.width, y / size.height]);

// The hand goes from a point of the image to another one, in pixels of it.
async function pull(page, [x1, y1], [x2, y2], more, panel = page) {
  const size = await image(panel);
  panel.stage.fire("pointerdown", { ...point(panel, size, x1, y1), ...more });
  panel.stage.fire("pointermove", { ...point(panel, size, x2, y2), ...more });
  panel.stage.fire("pointerup", { ...point(panel, size, x2, y2), ...more });
  await page.settle();
}
const last = (page) => ballOf(asked(page).at(-1));
const number = (page) => page.series.value;
const items = (page) => page.$("volumes-list").children;
const set = async (page, list, box, rule, value) => {
  list.value = rule;
  list.fire("change");
  if (value !== undefined) {
    box.value = value;
    box.fire("change");
  }
  await page.settle();
};
const own = (page, i, rule, value) => set(page, items(page)[i].children[3], items(page)[i].children[4], rule, value);
const every = (page, rule, value) => set(page, page.$("rule"), page.$("from"), rule, value);

const checks = {
  async "it is moved by its middle"() {
    const page = await open("Cuerpo"), size = page.size;
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    await ball(page, [16.5, 14.5, 18.5, 14.5]);
    const plane = (await places(page, number(page)))[page.at], radius = 4 * size.col;
    const [, second] = listed(page), count = asked(page).length;
    // While the hand has it there is only the one of the hand, as large as it is.
    page.stage.fire("pointerdown", point(page, size, 10.6, 9.4));
    page.stage.fire("pointermove", point(page, size, 8.35, 8.15));
    assert.equal(page.reading, `r ${said(radius, 1)} mm\n⌀ ${said(2 * radius, 1)} mm`);
    assert.deepEqual([sides(page, size).length, tags(page)], [1, ["V2"]]);
    assert.equal(asked(page).length, count);
    page.stage.fire("pointerup", point(page, size, 8.35, 8.15));
    await page.settle();
    assert.equal(asked(page).length, count + 1);
    // By as much as the hand, that did not take it right in the middle.
    sameBall(last(page), number(page), placeOf(plane, size, 10.5 - 2.25, 9.5 - 1.25), radius, "moved");
    // It is still the first one, and the other one is as it was.
    assert.deepEqual([tags(page), listed(page)[1]], [["V1", "V2"], second]);
    const its = await known(page), text = listed(page)[0];
    assert(text.includes(`SUVmax ${said(its.max, 2)} · SUVmean ${said(its.mean, 2)}`), text);
    const [side] = sides(page, size);
    for (const [got, expected] of [[side.x, 8.25], [side.y, 8.25], [side.across, 4]]) close(got, expected, "drawn");
    assert.deepEqual(page.readings, []);
    // It is not taken to its highest value: who moves it is looking at this slice.
    page.click("planes");
    await page.settle();
    const before = [page, page.second, page.third].map(at);
    await pull(page, [8.25, 8.25], [9.25, 8.25]);
    assert.deepEqual([page, page.second, page.third].map(at), before);
  },

  async "it is made larger or smaller by its side"() {
    const page = await open("Cuerpo"), size = page.size;
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    const center = last(page).center, radius = 4 * size.col;
    // From below, as from any other place of it.
    const low = 9.5 + radius / size.row;
    await pull(page, [10.5, low], [10.5, low - 1.5]);
    sameBall(last(page), number(page), center, radius - 1.5 * size.row, "smaller");
    assert.equal(listed(page).length, 1);
    // By as much as the hand goes out, wherever it took it.
    const now = radius - 1.5 * size.row, right = 10.5 + now / size.col;
    await pull(page, [right + 0.1, 9.5], [right + 2.1, 9.5]);
    sameBall(last(page), number(page), center, now + 2 * size.col, "larger");
    // Through its middle, and never to nothing.
    const wide = now / size.col + 2;
    await pull(page, [10.5 - wide, 9.5], [10.5, 9.5]);
    assert(last(page).radius > 1 && last(page).radius <= size.col, last(page).radius);
    sameBall(last(page), number(page), center, last(page).radius, "smallest");
  },

  async "from a slice that does not go through its middle"() {
    const page = await open("Cuerpo"), size = page.size;
    await ball(page, [10.5, 9.5, 15.5, 9.5]);
    const { center } = last(page), radius = 5 * size.col, far = 2 * MM;
    page.key("ArrowDown");
    page.key("ArrowDown");
    await page.settle();
    const plane = (await places(page, number(page)))[page.at], here = Math.sqrt(radius ** 2 - far ** 2);
    close(Math.abs(plane[2] - center[2]), far, "two slices");
    close(sides(page, size)[0].across, here / size.col, "its side here");
    // It moves along the slice, and its middle is still in the other one.
    page.stage.fire("pointerdown", point(page, size, 10.5, 9.5));
    page.stage.fire("pointermove", point(page, size, 11.5, 9.5));
    assert.equal(page.reading, `r ${said(radius, 1)} mm\n⌀ ${said(2 * radius, 1)} mm`);
    page.stage.fire("pointerup", point(page, size, 11.5, 9.5));
    await page.settle();
    const moved = placeOf(plane, size, 11.5, 9.5);
    sameBall(last(page), number(page), [moved[0], moved[1], center[2]], radius, "moved");
    // What is seen of it is as large as the hand wants, so all of it is larger.
    const right = 11.5 + here / size.col;
    await pull(page, [right, 9.5], [right + 1, 9.5]);
    sameBall(last(page), number(page), [moved[0], moved[1], center[2]], Math.hypot(here + size.col, far), "larger");
    close(sides(page, size)[0].across, here / size.col + 1, "its new side");
  },

  async "from another plane, along what is not seen in the slices"() {
    const page = await open("Cuerpo"), size = page.size;
    await ball(page, [10.5, 9.5, 13.5, 9.5]);
    page.click("planes");
    await page.settle();
    const { second, third } = page, { center, radius } = last(page);
    // The one from the front goes through it.
    page.click("volume");
    page.drag(point(page, size, 10.5, 9.5), point(page, size, 10.5, 9.5));
    await page.settle();
    page.click("volume");
    const [plane, cut] = [(await places(page, second.series.value))[at(second)], await image(second)];
    const up = (plane[2] - center[2]) / (cut.height * MM) * cut.height;
    await pull(page, [10.5, up], [10.5, up - 0.75], {}, second);
    // Up in the image is towards the head.
    sameBall(last(page), number(page), [center[0], center[1], center[2] + 0.75 * MM], radius, "towards the head");
    // Between two slices, and in all the planes where it is.
    const [slice] = sides(page, size), [front] = sides(second, cut);
    close(front.y, up - 0.75, "from the front");
    const far = Math.abs((await places(page, number(page)))[at(page)][2] - center[2] - 0.75 * MM);
    close(slice.across, Math.sqrt(radius ** 2 - far ** 2) / size.col, "in the slice");
    assert.deepEqual([listed(page).length, listed(second), listed(third)], [1, listed(page), listed(page)]);
  },

  async "what was not wanted leaves it as it was"() {
    const page = await open("Cuerpo"), size = page.size;
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    const before = [listed(page), sides(page, size), tags(page), outline(page), asked(page).length];
    const now = () => [listed(page), sides(page, size), tags(page), outline(page), asked(page).length];
    const [middle, away] = [point(page, size, 10.5, 9.5), point(page, size, 13.5, 11.5)];
    // The browser takes it away, a second finger comes, and a click.
    page.stage.fire("pointerdown", middle);
    page.stage.fire("pointermove", away);
    assert.notDeepEqual(now(), before);
    page.stage.fire("pointercancel", away);
    assert.deepEqual(now(), before);
    page.stage.fire("pointerdown", middle);
    page.stage.fire("pointermove", away);
    page.stage.fire("pointerdown", { ...point(page, size, 3, 3), pointerId: 2 });
    page.stage.fire("pointerup", { ...away, pointerId: 2 });
    page.stage.fire("pointerup", away);
    page.drag(middle, middle);
    await page.settle();
    assert.deepEqual(now(), before);
    // Without the tool, dragging goes through the images as always.
    page.click("volume");
    const slice = page.at;
    page.drag(middle, { ...middle, clientY: middle.clientY - 60 });
    await page.settle();
    assert.notEqual(page.at, slice);
    assert.deepEqual(listed(page), before[0]);
  },

  async "the hand is told what it would take"() {
    const page = await open("Cuerpo"), size = page.size;
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    const over = (x, y, more) => {
      page.stage.fire("pointermove", { ...point(page, size, x, y), ...more });
      return ["moves", "sizes"].filter((name) => page.stage.classList.has(name));
    };
    assert.deepEqual([over(10.5, 9.5), over(14.5, 9.5), over(12.5, 9.5), over(18, 9.5)], [["moves"], ["sizes"], [], []]);
    // Between them a new one is begun, as always.
    await pull(page, [12.4, 9.5], [13.4, 9.5]);
    assert.equal(listed(page).length, 2);
    // A finger does not need to be so near.
    const wide = page.box.width / size.width, near = 14 / wide;
    assert(near < 1, near);
    assert.deepEqual([over(14.5 + near, 9.5), over(14.5 + near, 9.5, { pointerType: "touch" })], [[], ["sizes"]]);
    over(10.5, 9.5);
    page.click("volume");
    assert.deepEqual(["moves", "sizes"].filter((name) => page.stage.classList.has(name)), []);
  },

  async "each one may be counted in its own way"() {
    const tab = new Map(), page = await open("Cuerpo", tab);
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    await ball(page, [16.5, 11.5, 18.5, 11.5]);
    const first = listed(page)[0], [one, other] = asked(page).map(ballOf);
    const rules = () => items(page).map(({ children }) => [children[3].value, children[4].value, children[4].hidden]);
    assert.deepEqual(rules(), [["part", "41", false], ["part", "41", false]]);
    await own(page, 1, "suv", 1.2);
    // The same ball, with another rule; and the first one as it was.
    assert.deepEqual(last(page), { ...other, rule: "1.200" });
    assert(listed(page)[1].includes("Se cuenta desde SUV 1,20."), listed(page)[1]);
    assert.equal(listed(page)[0], first);
    assert.deepEqual(rules(), [["part", "41", false], ["suv", "1.2", false]]);
    // The one for all says that they are not alike. A new one has the last of these.
    assert.deepEqual([page.$("rule").value, page.$("from").hidden], ["", true]);
    await ball(page, [6.5, 13.5, 8, 13.5]);
    assert.equal(last(page).rule, "41.000p");
    page.$("volumes-list").children[2].children[1].fire("click");
    await own(page, 0, "all");
    assert.deepEqual(last(page), { ...one, rule: "all" });
    assert.deepEqual(rules()[0].slice(0, 1).concat(rules()[0][2]), ["all", true]);
    // What cannot be is not taken, and nothing is asked for.
    const count = asked(page).length;
    await own(page, 1, "suv", -3);
    assert.deepEqual([rules()[1], asked(page).length], [["suv", "1.2", false], count]);
    // It goes with the ball when it is moved, and stays in the tab.
    await pull(page, [16.5, 11.5], [15.5, 11.5]);
    assert.equal(last(page).rule, "1.200");
    const again = await open("Cuerpo", tab);
    assert.deepEqual([listed(again), again.$("rule").value], [listed(page), ""]);
    // And one for all again.
    await every(page, "part", 50);
    assert.deepEqual(rules(), [["part", "50", false], ["part", "50", false]]);
    assert.deepEqual([page.$("rule").value, page.$("from").value, page.$("from").hidden], ["part", "50", false]);
    // The arrows and what is typed there are for the box.
    const slice = page.at;
    for (const box of items(page)[0].children.slice(3)) page.key("ArrowDown", box);
    assert.equal(page.at, slice);
  },

  async "a box never keeps a threshold that is not used"() {
    const page = await open("Cuerpo");
    await ball(page, [10.5, 9.5, 14.5, 9.5]);
    const box = () => items(page)[0].children[4], from = page.$("from");
    // What was asked for once is not asked for again: each has its own numbers.
    for (const [which, good, next] of [[box, "70", "55"], [() => from, "80", "65"]]) {
      await every(page, "part", 41);
      await page.write(which(), good);
      assert.deepEqual([which().value, last(page).rule], [good, good + ".000p"]);
      const count = asked(page).length, text = listed(page)[0];
      // With Enter, and still with the focus there.
      for (const wrong of ["150", "0", "-5", "", "1e30"]) {
        await page.write(which(), wrong);
        assert.equal(which().value, good, `${wrong} with Enter`);
        // Or by going elsewhere.
        await page.leave(which(), wrong);
        assert.equal(which().value, good, `${wrong} and away`);
      }
      // What a browser does not take for a number is not told as a change.
      page.world.document.activeElement = which();
      which().value = "";
      await page.leave(which());
      assert.equal(which().value, good);
      assert.deepEqual([asked(page).length, listed(page)[0]], [count, text]);
      // While it is being written, nothing is taken away from the hand.
      page.world.document.activeElement = which();
      which().value = "5";
      page.key("ArrowDown");
      await page.settle();
      assert.equal(which().value, "5");
      await page.leave(which(), next);
      assert.deepEqual([which().value, last(page).rule], [next, next + ".000p"]);
    }
    // One that goes away with the focus in it.
    page.world.document.activeElement = box();
    const gone = box();
    page.click("erase-volumes");
    await page.leave(gone, "3");
    assert.deepEqual(listed(page), []);
  },
};

await run(checks);
