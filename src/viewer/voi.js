// Volumes of a PET: a ball with its middle in a point of an image, that goes
// through all its slices. The program works out what is inside (`voi.rs`), and
// here it is asked for, drawn in every image that it goes through, and told.
//
// A ball is only a drawing, as a measurement: `view`, the series or the cut where
// it was drawn; `at`, its image; `spot`, its middle in pixels of it; `size`, how
// many it has across and down; and `radius`, in mm. What is counted of them is one
// rule for all, to compare them.

// They are of the tab. `changed` is told of each change.
window.volumeStore = function (changed) {
  "use strict";
  const KEY = "volumes of " + location.pathname;
  // Those that are usual: from 41 % of the highest value, and from SUV 2.5.
  const USUAL = { kind: "part", part: 41, suv: 2.5 };
  const isNumber = (one) => Number.isFinite(one) && one >= 0;
  const goodBall = (one) => Boolean(one) && /^\d+(-(sag|cor|tra))?$/.test(one.view) && Number.isInteger(one.at) && one.at >= 0
    && [one.spot, one.size].every((two) => Array.isArray(two) && two.length === 2 && two.every(isNumber))
    && one.size.every((side) => side > 0) && isNumber(one.radius) && one.radius > 0;
  // Never with an exponent, which the program does not read: a place in thousandths,
  // and a threshold as it is, or as near as it can be written.
  const plain = (value) => value.toFixed(3);
  const exact = (value) => (Number(plain(value)) === value ? plain(value) : value.toFixed(20).slice(0, 24));
  const goodFrom = (value) => Number.isFinite(value) && value < 1e15 && Number(exact(value)) > 0;
  const goodRule = (one) => Boolean(one) && ["all", "part", "suv"].includes(one.kind)
    && goodFrom(one.part) && one.part <= 100 && goodFrom(one.suv);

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
  const name = () => ({ all: "all", part: exact(rule.part) + "p", suv: exact(rule.suv) })[rule.kind];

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

// A circle, or an ellipse, as a path: its middle and how far its sides are.
window.ovalOf = function (x, y, across, down) {
  "use strict";
  const half = `A${across} ${down} 0 1 0 `;
  return `M${x - across} ${y}${half}${x + across} ${y}${half}${x - across} ${y}Z`;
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
// one that is wanted; `planes` has where the images are; `visit` goes to a pixel of
// them; and `added` is told of a volume that is new.
window.petVolumes = function (viewer) {
  "use strict";
  const { $, shown, name, store, planes, visit, added } = viewer;
  const stage = $("stage"), canvas = $("picture"), series = $("series"), tags = $("tags");
  const list = $("volumes-list"), rule = $("rule"), from = $("from");
  const texts = list.dataset, lang = document.documentElement.lang;
  const number = (value, most, least = most) => (Number(value.toFixed(most)) || 0)
    .toLocaleString(lang, { minimumFractionDigits: least, maximumFractionDigits: most });
  const suv = (value) => number(value, 2);
  // One that is very small, with its first three figures: it is not nothing.
  const small = (value) => number(value, window.decimalsOf(value));
  const ml = (value) => (value < 10 ? small(value) : number(value, 1));
  const has = () => store.of(series.value);

  // What is known of a ball, in one line.
  function tell(ball) {
    const said = store.said(ball), across = texts.ball.replace("[mm]", number(2 * ball.radius, 1));
    if (said === undefined) return across + ": " + texts.waiting;
    if (said === null) return across + ": " + texts.lost;
    if (said.none === "empty") {
      return across + ": " + (said.from ? texts.empty.replace("[suv]", small(said.from)) : texts.nothing);
    }
    if (said.none) return across + ": " + texts[said.none];
    const part = said.from !== null;
    const what = [
      `SUVmax ${suv(said.max)}`, `SUVmean ${suv(said.mean)}`, `SUVpeak ${said.peak === null ? "—" : suv(said.peak)}`,
      `${part ? "MTV" : texts.volume} ${ml(said.ml)} ml`, ...(part ? [`TLG ${ml(said.mean * said.ml)} g`] : []),
      texts.voxels.replace("[count]", number(said.count, 0)),
    ].join(" · ");
    const more = [];
    if (part) more.push(texts.from.replace("[suv]", small(said.from)));
    if (said.pieces > 1) more.push(texts.pieces.replace("[count]", number(said.pieces, 0)));
    if (said.goes_on) more.push(texts.goeson);
    if (said.peak === null) more.push(texts.nopeak);
    // What is lost in the sums is not seen in the numbers.
    else if (said.peak > said.max && suv(said.peak) !== suv(said.max)) more.push(texts.above);
    return [across + ": " + what + ".", ...more].join(" ");
  }

  function tellAll(balls) {
    $("volumes").hidden = !balls.length;
    const items = [...list.children].slice(0, balls.length);
    while (items.length < balls.length) {
      const item = document.createElement("li");
      const [forget, go] = ["button", "button"].map((tag) => document.createElement(tag));
      for (const button of [forget, go]) button.setAttribute("type", "button");
      forget.setAttribute("aria-label", texts.erase);
      forget.setAttribute("title", texts.erase);
      forget.textContent = "×";
      const its = () => has()[[...list.children].indexOf(item)];
      forget.addEventListener("click", () => store.remove(its()));
      go.textContent = texts.top;
      go.addEventListener("click", () => {
        const said = store.said(its());
        if (said && said.top) visit(said.top);
      });
      item.replaceChildren(document.createElement("span"), forget, go);
      items.push(item);
    }
    if (items.length !== list.children.length) list.replaceChildren(...items);
    balls.forEach((ball, i) => {
      const text = tell(ball), [place, , go] = items[i].children, said = store.said(ball);
      if (place.textContent !== text) place.textContent = text;
      go.hidden = !(said && said.top);
    });
    const { kind, part, suv: least } = store.rule;
    rule.value = kind;
    from.hidden = kind === "all";
    // Who is writing there has not finished.
    if (document.activeElement !== from) from.value = kind === "part" ? part : least;
  }

  // Where a ball has its side in the image on the screen, in pixels: its middle, and
  // how far it is across and down. Null if it does not go through it, or while it
  // is not known where the image is.
  function sideOf(ball, image) {
    const here = planes.at(name()), its = planes.at(ball.view + "/" + ball.at);
    const oval = ([x, y], mm) => ({ x, y, across: mm / image.colMm, down: mm / image.rowMm });
    if (name() === ball.view + "/" + ball.at) return oval(ball.spot, ball.radius);
    if (!here || !its) return null;
    const { spot, height, parts } = window.planeMath;
    const middle = spot(its, ball.spot[0] / ball.size[0], ball.spot[1] / ball.size[1]);
    const left = ball.radius ** 2 - height(here, middle) ** 2;
    // What only touches it is lost in the sums.
    if (left < -1e-6 * ball.radius ** 2) return null;
    const [u, v] = parts(here, middle);
    return oval([u * image.width, v * image.height], Math.sqrt(Math.max(0, left)));
  }

  function put(id, paths) {
    $(id).classList.toggle("drawn", paths.length > 0);
    for (const part of $(id).children) part.setAttribute("d", paths.join(""));
  }

  // The balls in the image on the screen, what is counted of them there, and the
  // number of each one.
  function outline(balls) {
    const image = shown(), here = image && name();
    const paths = [], sides = [], marks = [];
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    if (here) {
      const [view, at] = name().split("/");
      const across = (x) => box.left - around.left + x / image.width * box.width;
      const down = (y) => box.top - around.top + y / image.height * box.height;
      balls.forEach((ball, i) => {
        const said = store.said(ball), drawn = said && said.drawn && said.drawn[view.slice(view.split("-")[0].length)];
        const rows = drawn && drawn[at], side = sideOf(ball, image);
        if (rows) paths.push(window.outlineOf(rows, across, down));
        let corner = null;
        if (side) {
          const [x, y] = [across(side.x), down(side.y)];
          const [wide, high] = [across(side.x + side.across) - x, down(side.y + side.down) - y];
          sides.push(window.ovalOf(x, y, wide, high));
          // Up and to the right of it.
          corner = [x + wide * Math.SQRT1_2, y - high * Math.SQRT1_2];
        } else if (rows) {
          corner = [across(Math.max(...rows.map(([, , to]) => to))), down(Math.min(...rows.map(([y]) => y)))];
        }
        if (corner) marks.push({ text: "V" + (i + 1), left: corner[0] + 4, top: corner[1] - 12 });
      });
    }
    put("outlines", paths);
    put("balls", sides);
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
    add([x1, y1, x2, y2], { width, height, rowMm, colMm }) {
      const [view, at] = name().split("/"), radius = Math.hypot((x2 - x1) * colMm, (y2 - y1) * rowMm);
      const ball = { view, at: Number(at), spot: [x1, y1], size: [width, height], radius };
      added(ball);
      store.add(ball);
    },
  };
};
