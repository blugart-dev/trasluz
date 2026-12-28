// One image on the screen, and all that is of it: the series it is of, the way
// to go through them and what is said of it. How large it is, is in `framing.js`, and
// what the hands do on it, in `hands.js`. The page may have three.
//
// Its elements have their name in the page with `suffix`. `loader` gets the
// images, `measures` has the measurements of each one, and `page` is what it needs
// of the rest: it is told when another series is `chosen`, when the panel is `used`
// or has `moved` by hand, when another image is `seen`, and when its `settings` have
// `changed`; `bars` says why this series must not be shown here, if so; `crossings`,
// where the other images go through this one; `crosses`, if dragging takes them to
// a point, which `take` is told; and `volumes`, what those of a PET need. With another image next to it, `scale` is
// how large both are, `most` how much they can be enlarged, and `framed` is told
// when this one is enlarged or moved.
window.imagePanel = function (given) {
  "use strict";
  const { suffix, loader, measures, page } = given;
  const $ = (id) => document.getElementById(id + suffix);
  const lang = document.documentElement.lang;
  const stage = $("stage"), canvas = $("picture");
  const sides = [$("side-left"), $("side-right"), $("side-top"), $("side-bottom")];
  const series = $("series"), slider = $("slice");
  // How many images are fetched before they are asked for.
  const AHEAD = 6;

  let count = 0;          // images of the series
  let at = 0;             // the one that is wanted
  let step = 1;           // where the person is going
  let current = null;     // "series/image" of what the screen says, once it is there
  let shown = null;       // the image that is drawn, if it could be read
  let gaps = [];          // [image before which some are missing, what is said]
  let views = [];         // names of the images, if they are not slices
  // Of the images of a group, one of each series: [number of the series, whose
  // it is, whether it has the windows of a CT, what it is and from when].
  let parts = [];
  let barred = null;      // why this series is not shown, if so

  // A button without effect says so, and keeps the focus: some browsers send the
  // keys of a disabled one nowhere.
  function enable(id, yes) {
    $(id).setAttribute("aria-disabled", String(!yes));
  }

  // --- Which images are wanted. ---

  // Asked for since the last move. Each one only once: large images push each
  // other out, and it would never end.
  const asked = new Set();

  const key = (index) => (parts.length ? parts[index][0] + "/0" : series.value + "/" + index);

  function next() {
    // A clip that is played needs all that come, and there are more than can be
    // kept in the largest ones.
    const clip = player.clip();
    const room = shown ? loader.room(shown) : AHEAD;
    const ahead = clip ? Math.max(1, Math.min(clip.length - 1, room)) : AHEAD;
    for (let away = 0; away <= ahead; away++) {
      const index = clip
        ? clip.start + (at - clip.start + away) % clip.length
        : at + away * step;
      if (index < 0 || index >= count) continue;
      const image = key(index);
      for (const name of [image === current ? null : image, fusion.over(image)]) {
        if (name && !loader.has(name) && !asked.has(name)) return { name, away };
      }
    }
    return null;
  }

  const wants = {
    next,
    asks: (name) => asked.add(name),
    lost: (name) => asked.delete(name),
    arrived(name) {
      if (count && current === null && name === key(at)) show();
      if (current && name === fusion.over(current)) {
        fusion.tell();
        draw();
        tell();
      }
    },
  };
  loader.add(wants);

  // --- Drawing. ---

  function draw() {
    if (!shown) return;
    const { low, width, flipped } = grey.look();
    const { samples, color, empty } = shown;
    const levels = new Uint8ClampedArray(color ? 256 : 65536);
    for (let raw = 0; raw < levels.length; raw++) {
      const value = color ? raw : window.realValue(shown, raw);
      const level = (value - low) / width * 255;
      levels[raw] = flipped ? 255 - level : level;
    }
    canvas.width = shown.width;
    canvas.height = shown.height;
    const context = canvas.getContext("2d");
    const pixels = context.createImageData(shown.width, shown.height);
    const out = pixels.data;
    for (let i = 0, from = 0; i < out.length; i += 4) {
      out[i] = levels[samples[from]];
      if (color) from++;
      out[i + 1] = levels[samples[from]];
      if (color) from++;
      out[i + 2] = levels[samples[from++]];
      out[i + 3] = 255;
    }
    // Nothing is seen where there is nothing.
    if (empty) empty.forEach((yes, i) => { if (yes) out[4 * i + 3] = 0; });
    fusion.paint(out, empty);
    context.putImageData(pixels, 0, 0);
    grey.tell();
    framing.fit();
  }

  // Towards where each side is, if the image says it.
  function tellSides() {
    sides.forEach((side, i) => { side.textContent = shown && shown.sides ? shown.sides[i] : ""; });
  }

  // Where the slice is and how thick, while the image is that of the number.
  function tellPosition() {
    const mm = (value) => value.toLocaleString(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " mm";
    const image = current === null ? null : shown, lines = [], place = $("position");
    if (image && image.position) lines.push([image.position[0], mm(image.position[1])].filter(Boolean).join(" "));
    if (image && image.thickness) {
      const thick = image.thickness.toLocaleString(lang, { maximumFractionDigits: 2 }) + " mm";
      lines.push(place.dataset.thickness.replace("[mm]", thick));
    }
    if (image && image.spacing) {
      const every = image.spacing.toLocaleString(lang, { maximumFractionDigits: 2 }) + " mm";
      lines.push(place.dataset.spacing.replace("[mm]", every));
    }
    place.textContent = lines.join("\n");
  }

  // What depends on whether the image is there.
  function tell() {
    ruler.tell();
    saver.tell();
  }

  // Where the images of the other panels go through this one.
  function cross() {
    const all = shown ? page.crossings(self) : [], lines = $("crossing");
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    const path = all.map((ends) => {
      const [x1, x2] = [ends[0], ends[2]].map((part) => box.left - around.left + part * box.width);
      const [y1, y2] = [ends[1], ends[3]].map((part) => box.top - around.top + part * box.height);
      return `M${x1} ${y1}L${x2} ${y2}`;
    }).join("");
    for (const part of lines.children) part.setAttribute("d", path);
    lines.classList.toggle("drawn", Boolean(path));
    $("about-crossing").hidden = !path;
  }

  // Stripes where a slice is missing: it is not that there is nothing there.
  const tellMissing = () => window.putBands($("missing"), shown ? shown.missing : [], shown);

  function show() {
    const image = loader.image(key(at));
    $("unreadable").hidden = image !== null;
    $("loading").hidden = true;
    canvas.classList.toggle("absent", !image);
    canvas.classList.remove("late");
    current = key(at);
    shown = image;
    ruler.clear();
    tellSides();
    tellPosition();
    tellMissing();
    if (image) {
      const alike = "alike" in series.selectedOptions[0].dataset;
      grey.use(image, alike);
      loader.use(current, image);
    }
    // Before what goes on the image, which has to leave room for it.
    fusion.tell();
    if (image) draw();
    tell();
    page.seen();
  }

  // --- Moving. ---

  // Where the person was in each series, for when they come back from the
  // report. Only while the tab is open, and some browsers do not allow it.
  const spot = () => "image of " + series.value + suffix;

  function remember() {
    try {
      sessionStorage.setItem(spot(), at + 1);
    } catch (error) {
      // It will start where it always does.
    }
  }

  function remembered() {
    try {
      return Number(sessionStorage.getItem(spot())) - 1;
    } catch (error) {
      return -1;
    }
  }

  // Who goes to another image does not want it to go away.
  function go(to) {
    player.stop();
    see(Math.max(0, Math.min(count - 1, to)));
    page.moved(self);
  }

  function see(to) {
    if (!count || to === at && current) return;
    const from = at;
    if (to !== at) {
      step = to > at ? 1 : -1;
      asked.clear();
      loader.hurry();
      hands.leave();
    }
    at = to;
    current = null;
    // Another series: nothing of the last one is for it.
    if (parts.length && to !== from) begin();
    if (!player.clip()) remember();
    player.update();
    tellGaps(from);
    const text = (at + 1) + " / " + count + (views[at] ? " · " + views[at] : "");
    slider.value = at + 1;
    slider.setAttribute("aria-valuetext", parts.length ? text + " · " + parts[at][1] : text);
    $("where").textContent = text;
    enable("previous", at > 0);
    enable("next", at < count - 1);
    if (loader.has(key(at))) {
      show();
    } else {
      // The one on the screen is not the one of the number.
      canvas.classList.add("late");
      $("unreadable").hidden = true;
      $("loading").hidden = Boolean(shown);
      ruler.clear();
      tell();
      tellPosition();
      page.seen();
    }
    loader.get();
  }

  // Says what is missing next to the image or, if nothing is, what the person
  // has gone past to get to it. While a clip is played it would only blink.
  function tellGaps(from) {
    const next = gaps.filter(([place]) => place === at || place === at + 1);
    const past = gaps.filter(([place]) => place > Math.min(from, at) && place <= Math.max(from, at));
    const near = next.length ? next : at > from ? past.slice(-2) : past.slice(0, 2);
    const text = player.clip() ? "" : near.map(([, said]) => said).join(" ");
    window.say($("gap"), text);
  }

  // On the slider, between the places of two images.
  function markGaps() {
    $("how-to-gaps").hidden = !gaps.length;
    $("marks").replaceChildren(...gaps.map(([place]) => {
      const mark = document.createElement("span");
      const part = Math.max(0, Math.min(1, (place - 0.5) / Math.max(1, count - 1)));
      // The middle of its handle does not get to the ends.
      mark.style.left = `calc(8px + (100% - 16px) * ${part.toFixed(4)})`;
      return mark;
    }));
  }

  const player = window.clipPlayer({
    $,
    at: () => at,
    see,
    has: (index) => loader.has(key(index)),
    reads: (index) => loader.image(key(index)) !== null,
    started() {
      asked.clear();
      tellGaps(at);
      loader.get();
    },
    stopped() {
      remember();
      tellGaps(at);
    },
  });

  const changed = () => page.changed(self);
  const framing = window.imageFraming({
    $, shown: () => shown, enable, scale: page.scale, most: page.most,
    framed: (before) => page.framed(self, before),
    fitted() {
      ruler.draw();
      tell();
      cross();
    },
  });
  const grey = window.greyWindow({ $, shown: () => shown, draw, changed });
  const fusion = window.petOver({
    $, loader, shown: () => shown, name: () => current, draw, get: () => loader.get(), changed,
  });
  const ruler = window.imageRuler({
    $, shown: () => shown, name: () => current, measures, changed,
    point: (event) => hands.point(event), over: (pixel) => fusion.at(pixel),
    volumes: { ...page.volumes, over: () => fusion.measured, visit: (top) => page.volumes.visit(self, top) },
  });
  const saver = window.viewSaver({
    $, shown: () => shown, name: () => current, whole: () => !fusion.late, without: () => fusion.without,
  });
  const hands = window.panelHands({
    $, suffix, shown: () => shown, name: () => current, at: () => at, count: () => count, go, inside,
    used: () => page.used(self), crosses: () => page.crosses(self), take: (part) => page.take(self, part),
    framing, ruler, grey, player,
  });

  const list = (text) => JSON.parse(text || "[]");

  // At this image if it is given, or where the person was.
  function choose(wanted = -1) {
    const option = series.selectedOptions[0];
    if (!option) return;
    asked.clear();
    // Without images there is nothing to go to, to draw or to ask for.
    barred = page.bars(self);
    count = barred ? 0 : Number(option.dataset.count);
    gaps = list(option.dataset.gaps);
    views = list(option.dataset.views);
    parts = list(option.dataset.parts);
    fusion.choose(barred ? [] : list(option.dataset.over));
    const moves = player.choose(barred ? [] : list(option.dataset.clips));
    markGaps();
    offerOverall();
    const alike = "alike" in option.dataset;
    slider.max = count;
    for (const id of ["slices", "how-to-move", "how-to-turn"]) $(id).hidden = count < 2;
    current = null;
    const before = wanted >= 0 ? wanted : remembered();
    // Halfway through the body there is more to see than at its ends. What
    // moves begins at its beginning.
    const first = before >= 0 ? before : alike && !moves ? Math.floor(count / 2) : 0;
    // Nobody has gone past anything to get here.
    at = Math.max(0, Math.min(first, count - 1));
    step = 1;
    begin();
    window.say($("refused"), barred || "");
    if (barred) $("loading").hidden = true;
    see(at);
    page.chosen(self);
  }

  // Before the first image of a series is seen: whose it is, what is said of
  // it, and all as it was.
  function begin() {
    const option = series.selectedOptions[0];
    const [number, name, ct, about] = parts.length ? parts[at]
      : [series.value.split("-")[0], option.dataset.whose, "ct" in option.dataset, option.dataset.about];
    $("windows").hidden = !ct;
    window.say($("about"), about || "");
    saver.begin();
    $("about-suv").hidden = !("suv" in option.dataset);
    window.say($("no-suv"), option.dataset.nosuv || "");
    stage.classList.toggle("leads", "rows" in option.dataset);
    shown = null;
    grey.forget();
    ruler.clear();
    tell();
    tellSides();
    tellPosition();
    tellMissing();
    framing.reset();
    canvas.classList.add("absent");
    $("unreadable").hidden = true;
    $("loading").hidden = false;
    const whose = $("whose"), alone = "alone" in option.dataset;
    whose.textContent = name;
    whose.className = (option.dataset.colour || "whose") + (alone ? " alone" : "");
    $("notes").hidden = true;
    for (const notes of $("notes").children) {
      notes.hidden = notes.dataset.series !== number;
      if (notes.hidden) continue;
      $("notes").hidden = false;
      $("notes").classList.toggle("told", "told" in notes.dataset);
    }
  }

  // The whole body at once, of the series that have it.
  function offerOverall() {
    const [number, inside] = series.value.split("-");
    const there = number + "-all", button = $("overall");
    button.hidden = ![...series.options].some((option) => option.value === there);
    button.textContent = inside ? button.dataset.slices : button.dataset.overall;
    $("about-overall").hidden = !inside;
  }
  $("overall").addEventListener("click", () => {
    const [number, inside] = series.value.split("-");
    series.value = inside ? number : number + "-all";
    choose();
  });

  // From the whole body to the slice at the height that was clicked: whether it goes.
  function inside(part) {
    const rows = list(series.selectedOptions[0].dataset.rows);
    if (!rows.length || !shown || part.some((one) => one < 0 || one > 1)) return false;
    const away = rows.map((row) => Math.abs(row + 0.5 - part[1] * shown.height));
    series.value = series.value.split("-")[0];
    choose(away.indexOf(Math.min(...away)));
    return true;
  }

  series.addEventListener("change", () => {
    page.used(self);
    choose();
  });
  for (const one of [series, $("brightness"), $("contrast"), $("speed"), $("pet"), $("strength"), $("named"), $("rule")]) {
    window.giveBack(one);
  }
  slider.addEventListener("input", () => go(slider.value - 1));
  $("previous").addEventListener("click", () => go(at - 1));
  $("next").addEventListener("click", () => go(at + 1));

  new ResizeObserver(() => {
    framing.fit();
    page.seen();
  }).observe(stage);
  // What is said over the image takes more room, or less: a letter may be elsewhere.
  const said = new ResizeObserver(() => ruler.draw());
  for (const id of ["over-top", "over-bottom"]) said.observe($(id));

  const self = {
    suffix, choose, cross, fit: framing.fit, press: hands.press, fits: framing.fits, most: framing.most,
    get series() { return series.value; },
    get option() { return series.selectedOptions[0]; },
    get options() { return series.options; },
    get at() { return at; },
    get barred() { return Boolean(barred); },
    // That of the image on the screen, if it is the one that is wanted.
    get name() { return shown && current; },
    // The image on the screen, and how it is seen.
    get image() { return shown; },
    get zoom() { return framing.zoom; },
    get center() { return framing.center; },
    frame: framing.adopt,
    // With the greys of the other image.
    paint(state) { grey.adopt(state); },
    // To where the other image is.
    follow(to) {
      if (!count) return;
      player.stop();
      see(to);
    },
    // To a place of the patient, in the middle if it is enlarged.
    visit(place) {
      const [number, inside] = series.value.split("-");
      // The whole body at once has no slices.
      const stack = page.volumes.planes.of(inside === "all" ? number : series.value);
      if (!stack || !stack.length || !stack.every(Boolean)) return;
      const { through, parts: partsOf } = window.planeMath, index = through(stack, place, at);
      if (inside === "all") {
        series.value = number;
        choose(index);
        return;
      }
      self.follow(index);
      if (shown && framing.zoom > 1) framing.adopt(framing.zoom, partsOf(stack[index], place));
    },
    // The other image is another one: whether this may be next to it.
    review() {
      if (page.bars(self) !== barred) choose();
    },
    // Out of sight it asks for nothing.
    sleep() {
      player.stop();
      loader.remove(wants);
    },
    wake() { loader.add(wants); },
    // Of all the series that can be chosen, the one of this number: a link to
    // an image of a group leads to it. False if there is none.
    open(wanted) {
      for (const option of series.options) {
        // The report has a link to each series, also to those of a group.
        const part = list(option.dataset.parts).findIndex(([number]) => number === wanted);
        if (option.value !== wanted && part < 0) continue;
        series.value = option.value;
        choose(part);
        return true;
      }
      return false;
    },
    stop() { player.stop(); },
    // Shows this series, which is not one that can be chosen.
    only(option) {
      series.replaceChildren(option);
      series.value = option.value;
      choose();
    },
    // In which plane it is, if there are several.
    label(text) { $("plane").textContent = text; },
    // The window, the tool and the PET, for another panel.
    get settings() { return { grey: grey.state, tool: ruler.tool, fusion: fusion.state }; },
    adopt(settings) {
      grey.adopt(settings.grey);
      ruler.tool = settings.tool;
      fusion.adopt(settings.fusion);
    },
    // Another panel may have the same image.
    measured() { ruler.draw(); },
  };
  return self;
};
