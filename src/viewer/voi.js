// Volumes of a PET: a ball with its middle in a place of the patient, that goes
// through all the slices. The program works out what is inside (`voi.rs`), and
// here it is asked for, drawn in every image that it goes through, and told.
//
// A ball is only a drawing, as a measurement: the number of its `series`; `center`,
// where its middle is, and `radius`, in mm of the patient; and `rule`, what is
// counted of it. That is the same for all, to compare them, until one gets its own.

// They are of the tab. `changed` is told of each change.
window.volumeStore = function (changed) {
  "use strict";
  const KEY = "volumes of " + location.pathname;
  // Those that are usual: from 41 % of the highest value, and from SUV 2.5.
  const USUAL = { kind: "part", part: 41, suv: 2.5 };
  // Never with an exponent, which the program does not read: a place in thousandths,
  // and a threshold as it is, or as near as it can be written.
  const plain = (value) => value.toFixed(3);
  const exact = (value) => (Number(plain(value)) === value ? plain(value) : value.toFixed(20).slice(0, 24));
  const goodFrom = (value) => Number.isFinite(value) && value < 1e15 && Number(exact(value)) > 0;
  const goodRule = (one) => Boolean(one) && ["all", "part", "suv"].includes(one.kind)
    && goodFrom(one.part) && one.part <= 100 && goodFrom(one.suv);
  const goodBall = (one) => Boolean(one) && /^\d+$/.test(one.series) && Array.isArray(one.center) && one.center.length === 3
    && one.center.every(Number.isFinite) && Number.isFinite(one.radius) && one.radius > 0 && goodRule(one.rule);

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
  const named = ({ kind, part, suv }) => ({ all: "all", part: exact(part) + "p", suv: exact(suv) })[kind];

  return {
    of: (series) => balls.filter((one) => one.series === series),
    add(one) {
      balls.push(one);
      write();
    },
    // Another place, another size or another rule. The rest is as it was.
    change(one, what) {
      const next = { ...one, ...what };
      // Also if it cannot be: the page has to say what there is.
      if (goodBall(next)) balls = balls.map((other) => (other === one ? next : other));
      write();
    },
    remove(one) {
      balls = balls.filter((other) => other !== one);
      write();
    },
    erase(series) {
      balls = balls.filter((one) => one.series !== series);
      write();
    },
    // That of the next ones and, once it is set, of all those that there are.
    get rule() { return rule; },
    set rule(wanted) {
      if (goodRule(wanted)) {
        rule = wanted;
        balls = balls.map((one) => ({ ...one, rule }));
      }
      write();
    },
    // Whether a ball has another one.
    differs: (one) => named(one.rule) !== named(rule),
    said({ series, center, radius, rule: its }) {
      const route = ["v", series, ...center.map(plain), plain(radius), named(its)].join("/");
      if (!known.has(route)) ask(route);
      return known.get(route);
    },
  };
};

// The volumes of the series of a panel: `$` finds an element of it by its name,
// `shown` gives the image on the screen, if any, and `name` its name if it is the
// one that is wanted; `planes` has where the images are; `over` gives the number of
// the PET with SUV that is over the image, if any: then they are of that one; `visit`
// goes to a place of the patient; `added` is told of a volume that is new; and `roomFor`
// gives, of some places, one that leaves the letters of the sides in sight.
window.petVolumes = function (viewer) {
  "use strict";
  const { $, shown, name, store, planes, over, visit, added, roomFor } = viewer;
  const { spot, height, parts } = window.planeMath;
  const stage = $("stage"), canvas = $("picture"), series = $("series"), tags = $("tags");
  const list = $("volumes-list"), rule = $("rule"), from = $("from");
  // The room that the name of one takes, to each side.
  const TAG = 28;
  const texts = list.dataset, lang = document.documentElement.lang;
  const number = (value, most, least = most) => (Number(value.toFixed(most)) || 0)
    .toLocaleString(lang, { minimumFractionDigits: least, maximumFractionDigits: most });
  const suv = (value) => number(value, 2);
  // One that is very small, with its first three figures: it is not nothing.
  const small = (value) => number(value, window.decimalsOf(value));
  const ml = (value) => (value < 10 ? small(value) : number(value, 1));
  // Whether the series that is chosen is a PET with SUV.
  const own = () => Boolean(series.selectedOptions[0]) && "suv" in series.selectedOptions[0].dataset;
  // The number of the one that is measured.
  const pet = () => (own() ? series.value.split("-")[0] : over());
  const has = () => store.of(pet());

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

  // What a rule is in a list and its number, and what they are told to be.
  const leastOf = ({ kind, part, suv: value }) => (kind === "part" ? part : value);
  function tellRule(which, least, its) {
    which.value = its.kind;
    least.hidden = its.kind === "all";
    // Who is writing there has not finished.
    if (document.activeElement !== least) least.value = leastOf(its);
  }
  // `set` is given what the hand makes of the rule that `now` says.
  function hearRule(which, least, now, set) {
    which.addEventListener("change", () => set({ ...now(), kind: which.value }));
    // One that cannot be is not left there: it would seem to be the one that is used.
    // Its ball may have gone meanwhile.
    const tell = () => {
      if (now()) least.value = leastOf(now());
    };
    least.addEventListener("change", () => {
      const kind = now()?.kind;
      if (kind && kind !== "all") set({ ...now(), [kind]: Number(least.value) });
      tell();
    });
    least.addEventListener("blur", tell);
  }

  // What is said of one ball, and what can be done with it.
  function line() {
    const item = document.createElement("li"), its = () => has()[[...list.children].indexOf(item)];
    const [place, forget, go, which, least] = ["span", "button", "button", "select", "input"]
      .map((tag) => document.createElement(tag));
    for (const button of [forget, go]) button.setAttribute("type", "button");
    forget.setAttribute("aria-label", texts.erase);
    forget.setAttribute("title", texts.erase);
    forget.textContent = "×";
    forget.addEventListener("click", () => store.remove(its()));
    go.textContent = texts.top;
    go.addEventListener("click", () => {
      const said = store.said(its());
      if (said && said.top) visit(said.top);
    });
    // As the one for all, but for the one that says that each has its own.
    which.replaceChildren(...[...rule.children].filter((one) => one.value).map((one) => one.cloneNode(true)));
    window.giveBack(which);
    for (const one of ["type", "step", "min", "aria-label"]) least.setAttribute(one, from.getAttribute(one));
    // It has its own use for the keys.
    least.classList.add("own");
    hearRule(which, least, () => its()?.rule, (wanted) => store.change(its(), { rule: wanted }));
    item.replaceChildren(place, forget, go, which, least);
    return item;
  }

  function tellAll(balls) {
    $("volumes").hidden = !balls.length;
    const items = [...list.children].slice(0, balls.length);
    while (items.length < balls.length) items.push(line());
    if (items.length !== list.children.length) list.replaceChildren(...items);
    balls.forEach((ball, i) => {
      const text = tell(ball), [place, , go, which, least] = items[i].children, said = store.said(ball);
      if (place.textContent !== text) place.textContent = text;
      go.hidden = !(said && said.top);
      which.setAttribute("aria-label", texts.own.replace("[name]", "V" + (i + 1)));
      tellRule(which, least, ball.rule);
    });
    tellRule(rule, from, store.rule);
    if (balls.some(store.differs)) {
      rule.value = "";
      from.hidden = true;
    }
  }

  // Where a ball has its side in the image on the screen, in pixels: its middle, and
  // how far it is across and down. Null if it does not go through it, or while it
  // is not known where the image is.
  function sideOf(ball, image) {
    const here = planes.at(name());
    if (!here) return null;
    const left = ball.radius ** 2 - height(here, ball.center) ** 2;
    // What only touches it is lost in the sums.
    if (left < -1e-6 * ball.radius ** 2) return null;
    const [u, v] = parts(here, ball.center), mm = Math.sqrt(Math.max(0, left));
    return { x: u * image.width, y: v * image.height, across: mm / image.colMm, down: mm / image.rowMm };
  }

  // The pixels of the image on the screen that are counted of a ball, by rows.
  const kept = new WeakMap(); // from what is said of one to those of the last image
  function countedOf(ball, image) {
    const said = store.said(ball);
    if (!said || !said.drawn) return null;
    const [view, at] = name().split("/");
    if (own()) return (said.drawn[view.slice(ball.series.length)] || {})[at] || null;
    const last = kept.get(said);
    if (last && last.name === name()) return last.rows;
    const [slices, here] = [planes.of(ball.series), planes.at(name())];
    if (!slices || !here) return null;
    const rows = window.rowsOver(said, slices, here, image, ball);
    kept.set(said, { name: name(), rows });
    return rows;
  }

  function put(id, paths) {
    $(id).classList.toggle("drawn", paths.length > 0);
    for (const part of $(id).children) part.setAttribute("d", paths.join(""));
  }

  // The balls in the image on the screen, what is counted of them there, and the
  // number of each one. With `handles`, also where their middles can be taken hold
  // of. The one that the hand has is drawn with it.
  function outline(balls, { held, handles }) {
    const image = shown(), here = image && name();
    const paths = [], sides = [], marks = [];
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    if (here) {
      const across = (x) => box.left - around.left + x / image.width * box.width;
      const down = (y) => box.top - around.top + y / image.height * box.height;
      balls.forEach((ball, i) => {
        if (ball === held) return;
        const rows = countedOf(ball, image), side = sideOf(ball, image);
        if (rows) paths.push(window.outlineOf(rows, across, down));
        let corner = null;
        if (side) {
          const [x, y] = [across(side.x), down(side.y)];
          const [wide, high] = [across(side.x + side.across) - x, down(side.y + side.down) - y];
          sides.push(window.ovalOf(x, y, wide, high));
          if (handles && wide > 12) sides.push(...[-3, 3].map((far) => `M${x} ${y}H${x + far}M${x} ${y}V${y + far}`));
          corner = [x, y, wide * Math.SQRT1_2, high * Math.SQRT1_2];
        } else if (rows) {
          const [from, to] = [Math.min(...rows.map(([, one]) => one)), Math.max(...rows.map(([, , one]) => one))].map(across);
          const [top, bottom] = [rows[0][0], rows.at(-1)[0] + 1].map(down);
          corner = [(from + to) / 2, (top + bottom) / 2, (to - from) / 2, (bottom - top) / 2];
        }
        if (corner) marks.push({ text: "V" + (i + 1), corner });
      });
    }
    put("outlines", paths);
    put("balls", sides);
    const inside = (value, side) => Math.max(0, Math.min(side - TAG, value));
    tags.replaceChildren(...marks.map(({ text, corner: [x, y, wide, high] }) => {
      const mark = document.createElement("p");
      mark.textContent = text;
      // Up and to the right of it, or at another corner, or a little further.
      const places = [0, TAG].flatMap((more) => [[1, -1], [-1, -1], [1, 1], [-1, 1]].map(([right, lower]) => [
        inside(x + right * (wide + more) + (right > 0 ? 4 : -TAG), stage.clientWidth),
        inside(y + lower * (high + more) - 12, stage.clientHeight),
      ]));
      const [left, top] = roomFor(places, [TAG, TAG], []);
      Object.assign(mark.style, { left: left + "px", top: top + "px" });
      return mark;
    }));
  }

  hearRule(rule, from, () => store.rule, (wanted) => { store.rule = wanted; });
  $("erase-volumes").addEventListener("click", () => store.erase(pet()));

  return {
    // Whether there may be volumes in the series that is chosen, and in the image
    // on the screen: with SUV, and with all its slices in their place.
    get offered() { return pet() !== null; },
    get here() {
      const image = shown(), option = series.selectedOptions[0];
      if (!image || !image.measurable || !this.offered) return false;
      // What goes over an image is always in its place.
      if (!own()) return true;
      const isCut = /-(sag|cor|tra)$/.test(series.value);
      return image.unit === "SUVbw" && image.areas && ("planes" in option.dataset || isCut);
    },
    // Whether it is known where that image is: until then nothing can be drawn.
    get ready() { return Boolean(planes.at(name())); },
    get some() { return has().length > 0; },
    draw(how) {
      const balls = has();
      // So as to know it when it is wanted.
      if (this.offered) for (const one of [series.value, pet()]) planes.of(one);
      tellAll(balls);
      outline(balls, how);
    },
    // From its middle to a point of its side, in pixels of the image.
    add([x1, y1, x2, y2], { width, height: high, rowMm, colMm }) {
      const center = spot(planes.at(name()), x1 / width, y1 / high);
      const ball = { series: pet(), center, radius: Math.hypot((x2 - x1) * colMm, (y2 - y1) * rowMm), rule: store.rule };
      added(ball);
      store.add(ball);
    },
    // What there is to take hold of at a point of the image, no further away than
    // this in the screen: the middle of a ball, to move it, or its side, to have it
    // larger or smaller. Of several, the nearest one.
    grab(from, reach) {
      const image = shown(), box = canvas.getBoundingClientRect();
      const far = ([x, y], side) => Math.hypot((x - side.x) / image.width * box.width, (y - side.y) / image.height * box.height);
      let best = null;
      for (const ball of has()) {
        const side = sideOf(ball, image);
        if (!side) continue;
        const away = far(from, side), radius = side.across / image.width * box.width;
        // Of a small one, the middle is not all of it.
        const ways = [["move", away, Math.min(reach, radius / 2)], ["size", Math.abs(away - radius), reach]];
        for (const [how, mine, most] of ways) {
          if (mine <= most && (!best || mine <= best.mine)) best = { ball, how, mine, side, from };
        }
      }
      return best;
    },
    // Where that ball goes with the hand here: how it is drawn, its radius in mm, and
    // what changes of it.
    pull({ ball, how, side, from }, [x, y]) {
      const { width, height: high, colMm, rowMm } = shown();
      if (how === "move") {
        const plane = planes.at(name()), by = [x - from[0], y - from[1]];
        const [here, there] = [spot(plane, 0, 0), spot(plane, by[0] / width, by[1] / high)];
        const middle = [side.x + by[0], side.y + by[1]];
        const center = ball.center.map((one, i) => one + there[i] - here[i]);
        return { ends: [...middle, middle[0] + side.across, middle[1]], mm: ball.radius, next: { center } };
      }
      const far = (at) => Math.hypot((at[0] - side.x) * colMm, (at[1] - side.y) * rowMm);
      const before = side.across * colMm, now = far([x, y]);
      // By as much as the hand has gone out, and never to nothing.
      const mm = Math.max(colMm / 2, before + now - far(from)), part = now > 0 ? mm / now : 0;
      const end = part ? [side.x + (x - side.x) * part, side.y + (y - side.y) * part] : [side.x + mm / colMm, side.y];
      // This image may not go through its middle.
      const radius = Math.sqrt(Math.max(0, ball.radius ** 2 - before ** 2) + mm ** 2);
      return { ends: [side.x, side.y, ...end], mm: radius, next: { radius } };
    },
    change: store.change,
  };
};
