// Volumes of a PET: a ball with its middle in a point of an image, that goes
// through all its slices. The program works out what is inside (`voi.rs`), and
// here it is asked for, drawn in every image that it goes through, and told.
//
// A ball is only a drawing, as a measurement: `view`, the series or the cut where
// it was drawn; `at`, its image; `spot`, its middle in pixels of it; and `radius`,
// in mm. What is counted of them is one rule for all, to compare them.

// They are of the tab. `changed` is told of each change.
window.volumeStore = function (changed) {
  "use strict";
  const KEY = "volumes of " + location.pathname;
  // Those that are usual: from 41 % of the highest value, and from SUV 2.5.
  const USUAL = { kind: "part", part: 41, suv: 2.5 };
  const isNumber = (one) => Number.isFinite(one) && one >= 0;
  const goodBall = (one) => Boolean(one) && /^\d+(-(sag|cor|tra))?$/.test(one.view) && Number.isInteger(one.at) && one.at >= 0
    && Array.isArray(one.spot) && one.spot.length === 2 && one.spot.every(isNumber) && isNumber(one.radius) && one.radius > 0;
  const goodRule = (one) => Boolean(one) && ["all", "part", "suv"].includes(one.kind)
    && one.part > 0 && one.part <= 100 && Number.isFinite(one.suv) && one.suv > 0;

  let balls = [], rule = USUAL;
  try {
    const kept = JSON.parse(sessionStorage.getItem(KEY)) || {};
    if (Array.isArray(kept.balls)) balls = kept.balls.filter(goodBall);
    if (goodRule(kept.rule)) rule = kept.rule;
  } catch (error) {
    // Some browsers do not allow it, and there may be anything.
  }

  function write() {
    try {
      sessionStorage.setItem(KEY, JSON.stringify({ balls, rule }));
    } catch (error) {
      // They will last until another page is opened.
    }
    changed();
  }

  // What the program has said of each address: nothing while it is on its way, and
  // null if it could not say it.
  const known = new Map();
  async function ask(route) {
    known.set(route, undefined);
    let said = null;
    try {
      const answer = await fetch(route);
      const text = new TextDecoder().decode(await answer.arrayBuffer());
      if (answer.ok) said = JSON.parse(text);
    } catch (error) {
      // It is asked for again with another ball or another rule.
    }
    known.set(route, said);
    changed();
  }
  // Never with an exponent, which the program does not read.
  const plain = (value) => value.toFixed(3);
  const name = () => ({ all: "all", part: plain(rule.part) + "p", suv: plain(rule.suv) })[rule.kind];

  const seriesOf = (view) => view.split("-")[0];
  return {
    of: (series) => balls.filter((one) => seriesOf(one.view) === seriesOf(series)),
    add(one) {
      balls.push(one);
      write();
    },
    remove(one) {
      balls = balls.filter((other) => other !== one);
      write();
    },
    erase(series) {
      balls = balls.filter((one) => seriesOf(one.view) !== seriesOf(series));
      write();
    },
    get rule() { return rule; },
    set rule(wanted) {
      if (goodRule(wanted)) rule = wanted;
      // Also if it is not: the page has to say the one that there is.
      write();
    },
    said({ view, at, spot, radius }) {
      const route = ["v", view, at, ...spot.map(plain), plain(radius), name()].join("/");
      if (!known.has(route)) ask(route);
      return known.get(route);
    },
  };
};

// The outline of some pixels, as a path. `rows` has, for each one, its number and
// from which pixel to before which one; `across` and `down` give the place on the
// screen of a side of a pixel.
window.outlineOf = function (rows, across, down) {
  "use strict";
  const sides = new Map(); // from a line of the image to the pixels above and below
  const flip = (line, x) => {
    if (!sides.has(line)) sides.set(line, new Set());
    const some = sides.get(line);
    // What two rows share is not a side.
    if (!some.delete(x)) some.add(x);
  };
  const parts = [];
  // The upright sides of the last rows that go on: from "x" to where it began.
  let open = new Map(), last = null;
  const close = (some, y) => { for (const [x, from] of some) parts.push(`M${across(x)} ${down(from)}V${down(y)}`); };
  const numbers = [...new Set(rows.map(([y]) => y))].sort((a, b) => a - b);
  for (const y of numbers) {
    const now = new Map();
    if (last !== null && last !== y - 1) {
      close(open, last + 1);
      open = new Map();
    }
    for (const [row, from, to] of rows) {
      if (row !== y) continue;
      for (const x of [from, to]) now.set(x, open.has(x) ? open.get(x) : y);
      for (let x = from; x < to; x++) {
        flip(y, x);
        flip(y + 1, x);
      }
    }
    close([...open].filter(([x]) => !now.has(x)), y);
    open = now;
    last = y;
  }
  if (last !== null) close(open, last + 1);
  for (const [line, some] of sides) {
    const all = [...some].sort((a, b) => a - b);
    all.forEach((x, i) => {
      if (all[i - 1] === x - 1) return;
      let end = i;
      while (all[end + 1] === all[end] + 1) end++;
      parts.push(`M${across(x)} ${down(line)}H${across(all[end] + 1)}`);
    });
  }
  return parts.join("");
};

// The volumes of the series of a panel: `$` finds an element of it by its name,
// `shown` gives the image on the screen, if any, and `name` its name if it is the
// one that is wanted.
window.petVolumes = function (viewer) {
  "use strict";
  const { $, shown, name, store } = viewer;
  const stage = $("stage"), canvas = $("picture"), series = $("series"), lines = $("outlines"), tags = $("tags");
  const list = $("volumes-list"), rule = $("rule"), from = $("from");
  const texts = list.dataset, lang = document.documentElement.lang;
  const number = (value, most, least = most) => (Number(value.toFixed(most)) || 0)
    .toLocaleString(lang, { minimumFractionDigits: least, maximumFractionDigits: most });
  const suv = (value) => number(value, 2);
  const ml = (value) => number(value, value < 10 ? 2 : 1);
  const has = () => store.of(series.value);

  // What is known of a ball, in one line.
  function tell(ball) {
    const said = store.said(ball), across = texts.ball.replace("[mm]", number(2 * ball.radius, 1));
    if (said === undefined) return across + ": " + texts.waiting;
    if (said === null) return across + ": " + texts.lost;
    if (said.none === "empty") {
      return across + ": " + (said.from ? texts.empty.replace("[suv]", suv(said.from)) : texts.nothing);
    }
    if (said.none) return across + ": " + texts[said.none];
    const part = said.from !== null;
    const what = [
      `SUVmax ${suv(said.max)}`, `SUVmean ${suv(said.mean)}`, `SUVpeak ${said.peak === null ? "—" : suv(said.peak)}`,
      `${part ? "MTV" : texts.volume} ${ml(said.ml)} ml`, ...(part ? [`TLG ${ml(said.mean * said.ml)} g`] : []),
      texts.voxels.replace("[count]", number(said.count, 0)),
    ].join(" · ");
    const more = [];
    if (part) more.push(texts.from.replace("[suv]", suv(said.from)));
    if (said.pieces > 1) more.push(texts.pieces.replace("[count]", number(said.pieces, 0)));
    if (said.goes_on) more.push(texts.goeson);
    if (said.peak === null) more.push(texts.nopeak);
    return [across + ": " + what + ".", ...more].join(" ");
  }

  function tellAll(balls) {
    $("volumes").hidden = !balls.length;
    const items = [...list.children].slice(0, balls.length);
    while (items.length < balls.length) {
      const item = document.createElement("li"), forget = document.createElement("button");
      forget.setAttribute("type", "button");
      forget.setAttribute("aria-label", texts.erase);
      forget.setAttribute("title", texts.erase);
      forget.textContent = "×";
      forget.addEventListener("click", () => store.remove(has()[[...list.children].indexOf(item)]));
      item.replaceChildren(document.createElement("span"), forget);
      items.push(item);
    }
    if (items.length !== list.children.length) list.replaceChildren(...items);
    balls.forEach((ball, i) => {
      const text = tell(ball), place = items[i].children[0];
      if (place.textContent !== text) place.textContent = text;
    });
    const { kind, part, suv: least } = store.rule;
    rule.value = kind;
    from.hidden = kind === "all";
    // Who is writing there has not finished.
    if (document.activeElement !== from) from.value = kind === "part" ? part : least;
  }

  // What is counted in the image on the screen, and the number of each ball.
  function outline(balls) {
    const image = shown(), here = image && name();
    const paths = [], marks = [];
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    if (here) {
      const [view, at] = name().split("/");
      const across = (x) => box.left - around.left + x / image.width * box.width;
      const down = (y) => box.top - around.top + y / image.height * box.height;
      balls.forEach((ball, i) => {
        const said = store.said(ball), drawn = said && said.drawn && said.drawn[view.slice(view.split("-")[0].length)];
        const rows = drawn && drawn[at];
        if (!rows) return;
        paths.push(window.outlineOf(rows, across, down));
        const right = Math.max(...rows.map(([, , to]) => to)), top = Math.min(...rows.map(([y]) => y));
        marks.push({ text: "V" + (i + 1), left: across(right) + 4, top: down(top) - 12 });
      });
    }
    lines.classList.toggle("drawn", paths.length > 0);
    for (const part of lines.children) part.setAttribute("d", paths.join(""));
    tags.replaceChildren(...marks.map(({ text, left, top }) => {
      const mark = document.createElement("p");
      mark.textContent = text;
      const inside = (value, side) => Math.max(0, Math.min(side - 28, value));
      Object.assign(mark.style, { left: inside(left, stage.clientWidth) + "px", top: inside(top, stage.clientHeight) + "px" });
      return mark;
    }));
  }

  function choose() {
    const value = Number(from.value), kind = rule.value;
    store.rule = { ...store.rule, kind, ...(kind === "part" && { part: value }), ...(kind === "suv" && { suv: value }) };
  }
  rule.addEventListener("change", () => { store.rule = { ...store.rule, kind: rule.value }; });
  from.addEventListener("change", choose);
  $("erase-volumes").addEventListener("click", () => store.erase(series.value));

  return {
    // Whether there may be volumes in the series that is chosen, and in the image
    // on the screen: with SUV, and with all its slices in their place.
    get offered() { return Boolean(series.selectedOptions[0]) && "suv" in series.selectedOptions[0].dataset; },
    get here() {
      const image = shown(), option = series.selectedOptions[0];
      const isCut = /-(sag|cor|tra)$/.test(series.value);
      return Boolean(image) && image.unit === "SUVbw" && image.measurable && image.areas && ("planes" in option.dataset || isCut);
    },
    get some() { return has().length > 0; },
    draw() {
      const balls = has();
      tellAll(balls);
      outline(balls);
    },
    // From its middle to a point of its side, in pixels of the image.
    add([x1, y1, x2, y2], { rowMm, colMm }) {
      const [view, at] = name().split("/");
      store.add({ view, at: Number(at), spot: [x1, y1], radius: Math.hypot((x2 - x1) * colMm, (y2 - y1) * rowMm) });
    },
  };
};
