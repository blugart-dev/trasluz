// What the page of the viewer does with a study: node viewer_page.mjs ADDRESS
//
// `viewer_page.rs` starts it and makes the images.
import assert from "node:assert";
import { html, Page, run, STAGE } from "./browser/browser.mjs";

const checks = {
  async "every series opens, with its shape and its window"() {
    const page = new Page();
    await page.settle();
    const shapes = [];
    for (const { value } of page.series.options) {
      await page.choose(value);
      assert.equal(page.world.location.hash, "#" + value);
      const middle = "alike" in page.option.dataset && !("clips" in page.option.dataset);
      assert.equal(page.at, middle ? Math.floor(page.count / 2) : 0);
      const image = await page.check();
      assert(Math.abs(page.zoom - 1) < 1e-9, "zoom " + page.zoom);
      shapes.push(image.row / image.col);
      assert.equal(page.$("windows").hidden, !("ct" in page.option.dataset));
      assert(page.$("windows").hidden || image.channels === 1, "densities of colours");
    }
    assert(shapes.includes(2), "none with pixels that are not square: " + shapes);
  },

  async "the address says the series"() {
    const last = new Page().series.options.at(-1).value;
    const page = new Page("#" + last);
    await page.settle();
    assert.equal(page.series.value, last);
    await page.check();
  },

  async "keys, buttons, wheel and finger"() {
    const page = new Page();
    await page.settle();
    const { count, stage } = page;
    assert(count > 20);
    const place = (at) => assert.equal(page.where, `${at + 1} / ${count}`);
    page.key("End"); place(count - 1);
    page.key("ArrowDown"); place(count - 1);
    page.key("Home"); place(0);
    page.key("ArrowUp"); place(0);
    page.click("next"); place(1);
    page.click("previous"); place(0);
    page.key("PageDown"); place(10);
    page.key("ArrowRight"); place(11);
    assert(!page.key("End", page.$("brightness")).prevented); place(11);
    const turn = (deltaY, more) => stage.fire("wheel", { deltaY, deltaMode: 0, ...more });
    turn(100); place(12);
    turn(-100); place(11);
    for (let i = 0; i < 11; i++) turn(4);
    place(12);
    page.$("slice").value = 11;
    page.$("slice").fire("input"); place(10);
    stage.fire("pointerdown", { clientX: 400, clientY: 300 });
    stage.fire("pointermove", { clientX: 400, clientY: 300 - 400 / count * 3 - 1 }); place(13);
    stage.fire("pointerup");
    stage.fire("pointermove", { clientX: 400, clientY: 100 }); place(13);
    await page.settle();
    await page.check();
  },

  async "zoom keeps what is under the pointer"() {
    const page = new Page();
    await page.settle();
    const place = page.where, spot = page.over([0.31, 0.62]);
    // While one side fits, it stays in the middle; when it does not, it is the
    // pointer that says what stays.
    const closer = (deltaY, more) => {
      const was = page.box, part = page.under(spot), { zoom } = page;
      assert(page.wheel(deltaY, { ...spot, ...more }).prevented, "the browser would zoom the page too");
      assert(page.zoom > zoom, "zoom " + page.zoom);
      page.tidy();
      const now = page.under(spot);
      const held = [was.width >= STAGE.width, was.height >= STAGE.height].map((large, i) => {
        assert(!large || Math.abs(part[i] - now[i]) < 1e-9, `${part} moved to ${now}`);
        return large;
      });
      return held.every(Boolean);
    };
    let held = 0;
    for (let i = 0; i < 5; i++) held += closer(-100, i % 2 ? { ctrlKey: true } : { metaKey: true });
    assert(held >= 2 && page.zoom > 4, `zoom ${page.zoom}, held ${held}`);
    // Two fingers on a touchpad give many small turns.
    page.key("0");
    for (let i = 0; i < 10; i++) closer(-4, { ctrlKey: true });
    assert(page.zoom > 1.2 && page.zoom < 2, "zoom " + page.zoom);
    page.click("zoom-in");
    page.tidy();
    for (let i = 0; i < 60; i++) page.wheel(-100, { ...spot, ctrlKey: true });
    const most = page.zoom;
    page.wheel(-100, { ...spot, ctrlKey: true });
    assert(most >= 7.9 && Math.abs(page.zoom - most) < 1e-9, "without end: " + page.zoom);
    assert(page.off("zoom-in") && !page.off("zoom-out"));
    page.tidy();
    for (let i = 0; i < 60; i++) { page.wheel(100, { ...spot, ctrlKey: true }); page.tidy(); }
    assert(Math.abs(page.zoom - 1) < 1e-9);
    assert.equal(page.where, place, "zoom changed the image");
    // Whatever it was, back to all of it.
    for (const back of [() => page.click("whole"), () => page.key("0"), () => page.stage.fire("dblclick", spot)]) {
      page.key("+"); page.key("=");
      assert(page.zoom > 2);
      assert(page.stage.classList.has("zoomed") && !page.off("whole"));
      assert.equal(page.$("zoom").textContent, "×2,3");
      back();
      assert(Math.abs(page.zoom - 1) < 1e-9 && !page.stage.classList.has("zoomed"));
      assert.equal(page.$("zoom").textContent, "×1");
      assert(page.off("whole") && page.off("zoom-out") && !page.off("zoom-in"));
      page.tidy();
    }
    page.stage.fire("dblclick", spot);
    assert(Math.abs(page.zoom - 2.5) < 1e-9);
    assert.equal(page.where, place);
  },

  async "a large image is dragged and the wheel still changes it"() {
    const page = new Page();
    await page.settle();
    const { at } = page, [x, y] = [page.middle.clientX, page.middle.clientY];
    for (const button of [0, 1]) {
      page.key("0");
      page.key("+"); page.key("+"); page.key("+");
      const part = page.under({ clientX: x, clientY: y });
      page.drag({ clientX: x, clientY: y }, { clientX: x - 40, clientY: y + 25 }, { button });
      const now = page.under({ clientX: x - 40, clientY: y + 25 });
      assert(part.every((one, i) => Math.abs(one - now[i]) < 1e-9), "it does not follow the hand");
      assert.equal(page.at, at, "dragging changed the image");
      // As far as it goes, and no further.
      page.drag({ clientX: x, clientY: y }, { clientX: x + 90000, clientY: y - 90000 }, { button });
      page.tidy();
      assert(Math.abs(page.box.left - STAGE.left) < 0.01);
      assert(!page.stage.classList.has("panning"));
    }
    const { zoom } = page, corner = page.under(page.middle);
    page.wheel(100); assert.equal(page.at, at + 1);
    page.key("ArrowDown"); assert.equal(page.at, at + 2);
    page.click("previous"); assert.equal(page.at, at + 1);
    await page.settle();
    await page.check();
    // To compare the same place of two images.
    assert(Math.abs(page.zoom - zoom) < 1e-9);
    assert(page.under(page.middle).every((one, i) => Math.abs(one - corner[i]) < 1e-9));
    // Another series is another thing.
    await page.choose(page.series.options[1].value);
    assert(Math.abs(page.zoom - 1) < 1e-9);
    // The middle button does not go through the images.
    await page.choose(page.series.options[0].value);
    const place = page.at;
    page.drag({ clientX: x, clientY: y }, { clientX: x, clientY: y - 200 }, { button: 1 });
    assert.equal(page.at, place);
  },

  // One that cannot be read must not stop the hand on it.
  async "a finger goes past an image that cannot be read"() {
    const page = new Page();
    const { stage } = page, x = 400, each = STAGE.height / page.count + 1;
    page.unreadable.add("i/1/5");
    await page.settle();
    page.key("Home"); page.key("ArrowDown"); page.key("ArrowDown"); page.key("ArrowDown"); page.key("ArrowDown");
    await page.settle();
    stage.fire("pointerdown", { clientX: x, clientY: 400 });
    stage.fire("pointermove", { clientX: x, clientY: 400 - each });
    await page.settle();
    assert.equal(page.at, 5);
    assert.equal(page.$("unreadable").hidden, false);
    stage.fire("pointermove", { clientX: x, clientY: 400 - 2 * each });
    assert.equal(page.at, 6);
    stage.fire("pointermove", { clientX: x, clientY: 400 - each });
    stage.fire("pointerup");
    await page.settle();
    // Nor leave it there.
    page.key("+"); page.key("0"); page.wheel(-100, { ctrlKey: true });
    stage.fire("dblclick", page.middle);
    stage.fire("pointerdown", { clientX: x, clientY: 400 });
    stage.fire("pointermove", { clientX: x, clientY: 400 - each });
    assert.equal(page.at, 6);
    stage.fire("pointerup");
    await page.settle();
    await page.check();
  },

  async "two fingers make it larger"() {
    const page = new Page();
    await page.settle();
    const { at, stage } = page, { clientX: x, clientY: y } = page.middle;
    const finger = (type, pointerId, clientX, clientY) =>
      stage.fire("pointer" + type, { pointerId, isPrimary: pointerId === 7, clientX, clientY });
    finger("down", 7, x - 50, y);
    finger("move", 7, x - 50, y - 60);
    assert.notEqual(page.at, at, "one finger goes through the images");
    finger("move", 7, x - 50, y);
    finger("down", 8, x + 50, y);
    assert.equal(page.at, at, "the first finger alone was not wanted");
    const part = page.under({ clientX: x, clientY: y });
    finger("move", 7, x - 150, y + 10);
    finger("move", 8, x + 150, y + 10);
    assert(Math.abs(page.zoom - 3) < 1e-9, "zoom " + page.zoom);
    const now = page.under({ clientX: x, clientY: y + 10 });
    assert(part.every((one, i) => Math.abs(one - now[i]) < 1e-9), "not between the fingers");
    // The one that stays does not make it jump.
    finger("up", 7, x - 150, y + 10);
    const still = page.box;
    finger("move", 8, x, y + 90);
    assert.deepEqual(page.box, still);
    finger("up", 8, x, y + 90);
    assert.equal(page.at, at);
    // Then one finger moves it.
    finger("down", 9, x, y);
    finger("move", 9, x + 30, y);
    assert(Math.abs(page.box.left - still.left - 30) < 1e-6);
    finger("cancel", 9, x + 30, y);
    page.tidy();
  },

  async "full screen has all that is needed, where there is one"() {
    const page = new Page();
    await page.settle();
    page.key("+");
    assert.equal(page.$("full").hidden, false);
    page.click("full");
    assert(page.$("frame").classList.has("full"));
    page.click("full");
    assert(!page.$("frame").classList.has("full"));
    const inside = html.slice(html.indexOf('id="frame"'), html.indexOf('id="more"'));
    for (const id of ["series", "notes", "whose", "stage", "slice", "zoom-in", "whole", "full", "measure", "readings", "position", "list"]) {
      assert(inside.includes(`id="${id}"`), id);
    }
    const without = new Page("", new Map(), false);
    await without.settle();
    assert.equal(without.$("full").hidden, true);
    await without.check();
  },

  // Next to the image, with a colour, and never who it is.
  async "it says whose each image is"() {
    const page = new Page();
    await page.settle();
    const seen = new Map(), warned = [];
    for (const { value } of page.series.options) {
      await page.choose(value);
      const whose = page.$("whose"), number = page.option.dataset.patient;
      assert(whose.textContent.includes("Estudio "), whose.textContent);
      assert(whose.textContent.includes(` · ${value}. `), whose.textContent);
      assert(!whose.className.includes("alone"));
      assert(whose.className.includes("whose p" + number), whose.className);
      if (whose.textContent.startsWith("Paciente ")) seen.set(parseInt(whose.textContent.slice(9)), whose.className);
      const { hidden, children } = page.$("notes");
      for (const notes of children) assert.equal(notes.hidden, notes.dataset.series !== value);
      assert.equal(hidden, !children.some((notes) => notes.dataset.series === value));
      warned.push(hidden);
    }
    assert(warned.includes(true) && warned.includes(false), "nothing to say of any series, or of all: " + warned);
    assert.deepEqual([...seen.keys()].slice(0, 2).sort(), [1, 2]);
    assert.notEqual(seen.get(1), seen.get(2));
    assert(!html.includes("SOMEONE") && !html.includes("SECRET"));
  },

  async "while the image arrives, it says so"() {
    const page = new Page();
    assert.equal(page.$("loading").hidden, false);
    await page.settle();
    assert.equal(page.$("loading").hidden, true);
  },

  async "many moves ask only for the images that matter"() {
    const page = new Page();
    await page.settle();
    page.key("Home");
    await page.settle();
    const before = page.requests.length;
    for (let i = 0; i < page.count; i++) page.key("ArrowDown");
    await page.settle();
    assert(page.requests.length - before <= 8, "requests: " + page.requests.slice(before));
    await page.check();
  },

  // A window for the whole volume, and "as it was" is as it was.
  async "brightness does not jump and goes back"() {
    const page = new Page();
    await page.settle();
    const { low, high } = await page.check();
    for (const key of ["Home", "End", "ArrowUp"]) {
      page.key(key);
      await page.settle();
      await page.check({ low, high });
    }
    const plain = [...page.pixels];
    await page.slide("brightness", 40);
    assert.notDeepEqual([...page.pixels], plain);
    page.click("reset");
    assert.deepEqual([...page.pixels], plain);
    assert.equal(page.$("brightness").value, "0");
  },

  // Halfway there is still something to see, and at the end there is not.
  async "all the way of the brightness is of use"() {
    const page = new Page();
    await page.settle();
    const { low, high } = await page.check();
    const width = high - low;
    for (const [value, moved] of [[50, 0.5], [-50, -0.5], [100, 1], [-100, -1], [0, 0]]) {
      await page.slide("brightness", value);
      await page.check({ low: low - moved * width, high: high - moved * width });
    }
    await page.slide("contrast", 25);
    await page.check({ low: low + width / 4, high: high - width / 4 });
  },

  async "the buttons of the CT stay from one slice to another"() {
    const page = new Page();
    await page.settle();
    page.$("windows").children[1].fire("click");
    await page.check({ low: -1350, high: 150 });
    const pressed = () => page.$("windows").children.map((one) => one.attributes["aria-pressed"]);
    assert.deepEqual(pressed(), ["false", "true", "false", "false", "false", "false"]);
    page.key("ArrowUp");
    await page.settle();
    await page.check({ low: -1350, high: 150 });
    page.click("reset");
    assert(!pressed().includes("true"));
    await page.check();
  },

  // The same two points of the body, seen at any size and from any place.
  async "measuring is exact at any zoom"() {
    const page = new Page();
    await page.settle();
    let done = 0;
    for (const { value } of page.series.options) {
      await page.choose(value);
      const image = await page.image();
      if (!image.measurable) continue;
      page.click("measure");
      const text = (from, to) => {
        const mm = Math.hypot((to[0] - from[0]) * image.width * image.col, (to[1] - from[1]) * image.height * image.row);
        return "≈ " + mm.toLocaleString("es", { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " mm";
      };
      for (const spot of [[0.5, 0.5], [0.2, 0.85], [0.97, 0.03]]) {
        page.key("0");
        for (let turns = 0; turns < 9; turns++) {
          // Both ends in sight, a third of the window apart.
          const seen = [STAGE.width / page.box.width, STAGE.height / page.box.height].map((part) => Math.min(1, part));
          const middle = page.under(page.middle);
          const from = middle.map((part, i) => part - seen[i] * 0.31), to = middle.map((part, i) => part + seen[i] * 0.17);
          page.drag(page.over(from), page.over(to));
          assert.equal(page.reading, text(from, to), `at ×${page.zoom}`);
          // The line stays on those points however it is looked at.
          const said = page.reading;
          for (const move of [() => page.key("+"), () => page.key("-"), () => page.wheel(-70, { ctrlKey: true, ...page.over(from) })]) {
            move();
            assert.equal(page.reading, said);
            for (const [end, part] of [[0, from], [1, to]]) {
              const expected = page.over(part), drawn = page.line[end];
              assert(Math.abs(expected.clientX - drawn.clientX) < 1e-6 && Math.abs(expected.clientY - drawn.clientY) < 1e-6,
                `the line is not where it was at ×${page.zoom}`);
            }
          }
          page.wheel(-70, { ctrlKey: true, ...page.over(spot) });
          done++;
        }
        assert(page.zoom > 5, "not much zoom: " + page.zoom);
        // Going out of the window ends at its edge, not at something unseen.
        const start = page.under(page.middle);
        page.drag(page.middle, { clientX: STAGE.left + STAGE.width + 500, clientY: page.middle.clientY });
        const edge = page.under({ clientX: Math.min(STAGE.left + STAGE.width, page.box.left + page.box.width), clientY: page.middle.clientY });
        assert.equal(page.reading, text(start, edge));
        // A second finger is for the zoom: what was measured stays.
        const was = page.reading, { clientX, clientY } = page.middle;
        page.stage.fire("pointerdown", { ...page.middle, pointerId: 1 });
        page.stage.fire("pointermove", { clientX: clientX - 40, clientY, pointerId: 1 });
        assert.notEqual(page.reading, was);
        page.stage.fire("pointerdown", { ...page.middle, pointerId: 2 });
        assert.equal(page.reading, was);
        page.stage.fire("pointermove", { clientX: clientX + 9, clientY, pointerId: 2 });
        assert.equal(page.reading, was);
        page.stage.fire("pointerup", { pointerId: 1 });
        page.stage.fire("pointerup", { pointerId: 2 });
      }
      page.click("measure");
    }
    assert(done >= 27, "measured " + done);
  },

  async "measuring"() {
    const page = new Page();
    await page.settle();
    const drawn = [];
    for (const { value } of page.series.options) {
      await page.choose(value);
      const image = await page.check(), place = page.where;
      page.click("measure");
      assert.equal(page.$("measure").attributes["aria-pressed"], "true");
      assert.equal(page.$("how-to-measure").hidden, !image.measurable);
      assert.equal(page.$("cannot-measure").hidden, Boolean(image.measurable));
      if (image.measurable) {
        const box = page.canvas.getBoundingClientRect();
        page.stage.fire("pointerdown", { clientX: box.left, clientY: box.top });
        page.stage.fire("pointermove", { clientX: box.left + box.width / 2, clientY: box.top + box.height / 2 });
        page.stage.fire("pointerup");
        const mm = Math.hypot(image.width / 2 * image.col, image.height / 2 * image.row);
        assert.equal(page.reading, "≈ " + mm.toLocaleString(page.root.lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " mm");
        assert.equal(page.where, place, "measuring does not move");
        assert.equal(page.$("how-to-measure").hidden, true, "it is known by now");
        page.key("ArrowUp");
        assert.equal(page.reading, "");
        await page.settle();
        assert.equal(page.$("how-to-measure").hidden, false);
      }
      drawn.push(image.measurable);
      page.click("measure");
      await page.settle();
    }
    assert(drawn.includes(1) && drawn.includes(0));
  },

  // Who measures looks at the line: the result is there, whatever the window
  // shows of the rest of the page.
  async "the reading is next to the line, off it and in sight"() {
    const inside = html.slice(html.indexOf('id="stage"'), html.indexOf('id="slices"'));
    for (const id of ["readings", "cannot-measure"]) assert(inside.includes(`id="${id}"`), id);
    const page = new Page();
    await page.settle();
    page.click("measure");
    const { width, height } = STAGE;
    // How far a point is from a rectangle, and the nearest of a line to it.
    const away = (box, x, y) => Math.hypot(Math.max(box.left - x, 0, x - box.right), Math.max(box.top - y, 0, y - box.bottom));
    const apart = (box, [a, b]) => {
      let least = Infinity;
      for (let i = 0; i <= 400; i++) {
        const [x, y] = [0, 1].map((side) => a[side] + (b[side] - a[side]) * i / 400);
        least = Math.min(least, away(box, x, y));
      }
      return least;
    };
    const places = [0.001, 0.08, 0.3, 0.5, 0.77, 0.92, 0.999];
    let lines = 0;
    for (const pointerType of ["mouse", "touch"]) {
      for (const [x1, y1] of places.flatMap((x) => places.map((y) => [x, y]))) {
        for (const [x2, y2] of places.flatMap((x) => places.map((y) => [x, y]))) {
          // On the image, which leaves black at its sides.
          const at = ([x, y]) => page.over([x, y]);
          const from = at([x1, y1]), to = at([x2, y2]);
          if (Math.hypot(from.clientX - to.clientX, from.clientY - to.clientY) < 5) continue;
          page.drag(from, to, { pointerType });
          // Each one alone, with all the room for it.
          const ends = page.line.map(({ clientX, clientY }) => [clientX - STAGE.left, clientY - STAGE.top]);
          const box = page.boxes[0], name = `${pointerType} ${JSON.stringify(ends)} ${JSON.stringify(box)}`;
          assert(box.left >= 0 && box.top >= 0 && box.right <= width && box.bottom <= height, "out of sight: " + name);
          const gap = apart(box, ends);
          assert(gap >= 5, "on the line: " + name);
          assert(gap <= 70, "far from the line: " + name);
          // The hand must not be on it.
          if (pointerType === "touch") assert(away(box, ...ends[1]) >= 25, "under the finger: " + name);
          page.click("erase");
          lines++;
        }
      }
    }
    assert(lines > 4000, "lines: " + lines);
    // A line that goes out of the window still says how long it is.
    page.drag(page.over([0.1, 0.1]), page.over([0.9, 0.9]));
    for (const spot of [[0.1, 0.1], [0.9, 0.9], [0.5, 0.5], [0.9, 0.1], [0.05, 0.95]]) {
      page.key("0");
      for (let i = 0; i < 6; i++) {
        page.wheel(-100, { ctrlKey: true, ...page.over(spot) });
        const [box] = page.boxes;
        assert(box.left >= 0 && box.top >= 0 && box.right <= width && box.bottom <= height, JSON.stringify(box));
      }
    }
  },

  // It is long, and in a small image it covered the letters of its sides.
  async "how to measure is said next to the tools, and not over the image"() {
    const tools = html.slice(html.indexOf('id="tools"'), html.indexOf('id="measures"'));
    for (const id of ["how-to-measure", "how-to-angle", "how-to-area", "how-to-volume"]) {
      assert(tools.includes(`id="${id}"`), id);
    }
    // All that is said over the image takes turns in one place, so that nothing is
    // over something else.
    const over = html.slice(html.indexOf('id="over"'), html.indexOf('id="slices"'));
    for (const id of ["side-left", "side-right", "side-top", "side-bottom", "plane", "shade", "scale", "value", "position",
      "gap", "second-line", "cannot-measure", "no-areas", "outside-scale", "no-volume"]) {
      assert(over.includes(`id="${id}"`), id);
    }
    // While the hand draws the page does not change: the image would move under it.
    const page = new Page();
    await page.settle();
    page.click("measure");
    page.stage.fire("pointerdown", page.over([0.3, 0.3]));
    page.stage.fire("pointermove", page.over([0.6, 0.6]));
    assert(page.reading && !page.$("how-to-measure").hidden);
    page.stage.fire("pointerup", page.over([0.6, 0.6]));
    assert(page.reading && page.$("how-to-measure").hidden);
  },

  // "≈ 0,0 mm" is nobody's answer, and it took away the good one.
  async "a click without dragging measures nothing"() {
    const page = new Page();
    await page.settle();
    const spot = page.middle;
    page.click("measure");
    page.stage.fire("pointerdown", spot);
    assert.equal(page.reading, "");
    page.stage.fire("pointermove", { clientX: spot.clientX + 1, clientY: spot.clientY + 1 });
    page.stage.fire("pointerup", spot);
    assert.equal(page.reading, "");
    assert.equal(page.$("how-to-measure").hidden, false);
    page.drag(spot, { clientX: spot.clientX + 90, clientY: spot.clientY });
    const said = page.reading, { line } = page;
    assert(said.startsWith("≈ "));
    page.drag(spot, spot);
    assert.equal(page.reading, said);
    assert.deepEqual(page.line, line);
    // Nor does a hand that was measuring go on in another image.
    page.stage.fire("pointerdown", spot);
    page.key("ArrowUp");
    await page.settle();
    page.stage.fire("pointermove", { clientX: spot.clientX + 90, clientY: spot.clientY });
    assert.equal(page.reading, "");
    page.stage.fire("pointerup", spot);
  },

  async "a button that would do nothing says so"() {
    const page = new Page();
    await page.settle();
    assert(!page.off("previous") && !page.off("next"));
    page.key("Home"); assert(page.off("previous") && !page.off("next"));
    page.key("End"); assert(!page.off("previous") && page.off("next"));
    page.key("ArrowUp"); assert(!page.off("previous") && !page.off("next"));
    let alone = 0;
    for (const { value } of page.series.options) {
      await page.choose(value);
      const one = page.count === 1;
      assert.equal(page.$("slices").hidden, one);
      assert.equal(page.$("how-to-move").hidden, one);
      alone += one;
    }
    assert(alone > 0 && alone < page.series.options.length);
  },

  // The arrows would go on changing the series, and not the image.
  async "after choosing a series with the mouse the keys are for the images"() {
    const page = new Page();
    await page.settle();
    const [first, second] = page.series.options.map((option) => option.value);
    page.series.fire("pointerdown");
    await page.choose(second);
    assert(page.series.blurred);
    // With the keyboard, who chooses stays there.
    page.series.blurred = false;
    page.series.fire("keydown", { key: "ArrowUp" });
    await page.choose(first);
    assert(!page.series.blurred);
    // A text that does not fit is read with the arrows.
    const { at } = page, more = page.$("more");
    assert(page.key("ArrowDown", more).prevented);
    assert.equal(page.at, at + 1);
    more.scrollHeight = more.clientHeight + 50;
    assert(!page.key("ArrowDown", more).prevented);
    assert.equal(page.at, at + 1);
  },

  // Who has no mouse, and who measures and cannot drag.
  async "Shift and the arrows move a large image"() {
    const page = new Page();
    await page.settle();
    const { at } = page, shift = { shiftKey: true };
    for (let i = 0; i < 4; i++) page.key("+");
    for (const [name, side, sign] of [["ArrowRight", "left", -1], ["ArrowLeft", "left", 1], ["ArrowDown", "top", -1], ["ArrowUp", "top", 1]]) {
      const before = page.box;
      assert(page.key(name, page.root, shift).prevented);
      assert(sign * (page.box[side] - before[side]) > 20, name);
      assert.equal(page.box[side === "left" ? "top" : "left"], before[side === "left" ? "top" : "left"]);
    }
    for (let i = 0; i < 90; i++) page.key("ArrowRight", page.root, shift);
    page.tidy();
    assert(Math.abs(page.box.left + page.box.width - STAGE.left - STAGE.width) < 0.01, "not as far as the edge");
    assert.equal(page.at, at);
    page.key("0");
    page.key("ArrowDown", page.root, shift);
    assert.equal(page.at, at + 1, "there is nothing to move");
  },

  async "after using a slider with the mouse the keys are for the images"() {
    const page = new Page();
    await page.settle();
    for (const id of ["brightness", "contrast"]) {
      const slider = page.$(id);
      slider.fire("pointerdown");
      slider.fire("change");
      assert(slider.blurred, id);
      slider.blurred = false;
      slider.fire("keydown", { key: "ArrowUp" });
      slider.fire("change");
      assert(!slider.blurred, id + " with the keyboard");
    }
  },

  async "keys that would do nothing are for the browser"() {
    const page = new Page();
    await page.settle();
    const alone = page.series.options.find((option) => option.dataset.count === "1");
    await page.choose(alone.value);
    for (const name of ["ArrowDown", "PageDown", "End"]) assert(!page.key(name).prevented, name);
  },

  async "a hand that is early to measure does not change the image"() {
    const page = new Page();
    await page.settle();
    page.click("measure");
    page.key("Home");
    const spot = page.middle, there = { clientX: spot.clientX, clientY: spot.clientY - 150 };
    page.drag(spot, there);
    assert.equal(page.at, 0);
    assert.equal(page.reading, "", "it is of the image before");
    await page.settle();
    page.drag(spot, there);
    assert.equal(page.at, 0);
    assert(page.reading.startsWith("≈ "));
  },

  async "what is said of an image is not said of the next one"() {
    const page = new Page();
    page.unreadable.add("i/1/5");
    await page.settle();
    page.key("Home"); page.key("PageDown");
    for (let i = 0; i < 5; i++) page.key("ArrowUp");
    await page.settle();
    assert.equal(page.at, 5);
    assert.equal(page.$("unreadable").hidden, false);
    page.key("End");
    assert.equal(page.$("unreadable").hidden, true);
    assert.equal(page.$("loading").hidden, false);
    await page.settle();
    assert.equal(page.$("loading").hidden, true);
    await page.check();
  },

  // The page is hidden while it says that the viewer is closed.
  async "hiding the image does not misplace it"() {
    const page = new Page();
    await page.settle();
    page.key("+");
    page.stage.clientWidth = page.stage.clientHeight = 0;
    page.resized();
    page.stage.clientWidth = STAGE.width;
    page.stage.clientHeight = STAGE.height;
    page.resized();
    page.tidy();
    page.click("whole");
    await page.check();
  },

  // A passing failure must not leave the page with another image for ever.
  async "an image that did not arrive is asked for again"() {
    const page = new Page();
    await page.settle();
    page.broken = 3;
    page.key("Home");
    await page.settle();
    assert.equal(page.where, `1 / ${page.count}`);
    assert.equal(page.broken, 0);
    await page.check();
    assert(!page.root.classList.has("closed"));
    assert.equal(page.waits.length, 3);
    assert(page.waits.every((ms, i) => ms >= 500 && (!i || ms > page.waits[i - 1])), "waits " + page.waits);
    // It does not go on for ever either.
    page.broken = Infinity;
    page.key("End");
    await page.settle();
    assert(page.waits.length < 30 && Math.max(...page.waits) <= 20000, "waits " + page.waits);
    // And moving is trying again.
    page.broken = 0;
    page.key("ArrowUp");
    await page.settle();
    await page.check();
  },

  async "coming back from the report finds the same image"() {
    const tab = new Map();
    let page = new Page("", tab);
    await page.settle();
    const [first, second] = page.series.options.map((option) => option.value);
    page.key("Home"); page.key("PageDown"); page.key("ArrowDown");
    await page.settle();
    page = new Page("#" + first, tab);
    await page.settle();
    assert.equal(page.at, 11);
    await page.check();
    await page.choose(second);
    await page.choose(first);
    assert.equal(page.at, 11);
    // What another copy left there may not fit.
    for (const name of tab.keys()) tab.set(name, 100000);
    page = new Page("#" + first, tab);
    await page.settle();
    assert.equal(page.at, page.count - 1);
    for (const name of tab.keys()) tab.set(name, "nonsense");
    page = new Page("#" + first, tab);
    await page.settle();
    assert.equal(page.at, Math.floor(page.count / 2));
    // Some browsers do not let the page have a storage.
    const refuses = { get() { throw new Error("SecurityError"); }, set() { throw new Error("SecurityError"); } };
    page = new Page("", refuses);
    await page.settle();
    page.key("End");
    await page.settle();
    await page.check();
  },

  // The last one: there is no viewer after it.
  async "closing"() {
    const page = new Page();
    await page.settle();
    page.click("close");
    await page.settle();
    assert(page.root.classList.has("closed"));
    const before = page.requests.length;
    page.key("Home");
    await page.settle();
    assert(page.requests.slice(before).every((route) => route === "alive") || page.requests.length === before,
      "after closing: " + page.requests.slice(before));
    assert(page.root.classList.has("closed"));
  },
};

await run(checks);
