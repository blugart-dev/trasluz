// The page: one image, two side by side or one series in three planes; the whole
// screen, the address and the end. Every text is already in the page.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const html = document.documentElement, frame = $("frame"), together = $("together");
  // Two images less turned than this go through each other nearly everywhere:
  // a line would say nothing.
  const TURNED = 10;

  const loader = window.imageLoader();
  const tellMeasured = () => { for (const panel of panels) panel.measured(); };
  const measures = window.measureStore(() => {
    tellMeasured();
    visitNew();
  });
  const planes = window.planeStore(() => {
    seen(true);
    // A volume is drawn in all the images that it goes through.
    tellMeasured();
  });
  // What a panel needs of the rest of the page.
  const page = {
    bars, chosen, used, moved, seen, crossings, changed, crosses, take,
    volumes: { planes, visit, added: (ball) => { newest = ball; } },
    scale: () => (mode === "two" && match ? match.shared() : null),
    most: () => (mode === "two" && match ? match.most() : 0),
    framed(panel, before) { if (mode === "two" && match) match.framed(panel, before); },
  };
  const first = window.imagePanel({ suffix: "", loader, measures, page });
  const made = [first];   // all that have been wanted
  const panels = [first]; // those that are seen
  let mode = "one";       // or "two", or "planes"
  let second = null;      // the other one
  let link = null;        // how two go together
  let match = null;       // and how large they are
  let three = null;       // and how three do
  let active = first;     // the one that has the tools and the keys
  let newest = null;      // the volume that was just drawn, until its numbers come

  // An element of a panel.
  function part(id, { suffix }) { return $(id + suffix); }

  // As many panels as are wanted. Those out of sight ask for nothing.
  function show(count) {
    for (const suffix of ["-b", "-c"].slice(made.length - 1, count - 1)) {
      const panel = window.imagePanel({ suffix, loader, measures, page });
      panel.sleep();
      made.push(panel);
    }
    second = made[1] || null;
    for (const panel of made.slice(1)) {
      const seen = made.indexOf(panel) < count;
      if (seen !== panels.includes(panel)) panel[seen ? "wake" : "sleep"]();
      part("screen", panel).hidden = !seen;
      part("notes", panel).hidden = true;
    }
    panels.splice(0, 3, ...made.slice(0, count));
    $("choice-b").hidden = $("together").hidden = mode !== "two";
    frame.classList.toggle("two", mode === "two");
    frame.classList.toggle("planes", mode === "planes");
  }

  // What the buttons do now, and what is said of the planes.
  function offer() {
    const { dataset } = first.option || { dataset: {} };
    for (const panel of made) {
      const say = (id, yes) => { part(id, panel).hidden = !yes; };
      for (const [id, one] of [["compare", "two"], ["planes", "planes"]]) {
        const button = part(id, panel);
        button.textContent = mode === one ? button.dataset.leave : button.dataset.enter;
      }
      say("planes", mode === "planes" || mode === "one" && dataset.planes);
      say("how-to-cross", mode === "planes");
      say("about-planes", mode === "planes");
      say("no-planes", mode === "one" && "noplanes" in dataset);
      say("heavy-planes", mode !== "two" && dataset.heavy);
      part("heavy-planes", panel).textContent = dataset.heavy || "";
    }
  }

  // --- Two images. ---

  // Why the second image is not shown next to the first one, if it must not be.
  function bars(panel) {
    if (panel === first || mode !== "two") return null;
    const how = window.samePerson(first.option.dataset, second.option.dataset);
    $("doubt").hidden = how !== "doubt";
    return { apart: together.dataset.apart, mixed: together.dataset.mixed }[how] || null;
  }

  // The address leads to the series, to come back to them.
  function address() {
    const all = mode === "planes" ? [first.series, "planes"] : panels.map(({ series }) => series);
    history.replaceState(null, "", "#" + all.join("+"));
  }

  function chosen(panel) {
    if (mode === "planes") {
      if (panel === first) planesOf();
      return;
    }
    address();
    offer();
    if (mode === "one") return;
    link.chosen(panel);
    match.chosen(panel);
    if (panel === first) second.review();
    seen(true);
  }

  // The tools and the help are those of the image in use.
  function used(panel) {
    // Who does something else does not want to be taken to it any more.
    newest = null;
    active = panel;
    for (const one of made) {
      for (const id of ["tools", "more"]) $(id + one.suffix).hidden = one !== active;
      if (one !== first) frame.classList.toggle("on" + one.suffix, one === active);
    }
  }

  function moved(panel) {
    used(panel);
    if (mode === "two") link.moved(panel);
  }

  // Something else is on the screen, or `more` is known of where the images are.
  function seen(more = false) {
    if (panels.length < 2) return;
    if (more && mode === "two") link.look();
    if (mode === "two" && match) match.settle();
    for (const panel of panels) panel.cross();
  }

  // Where the other images go through this one, if both are told from the same
  // point: as those of one series always are.
  function crossings(panel) {
    const crossing = (other) => {
      if (other === panel || !panel.name || !other.name) return null;
      const [mine, its] = [panel, other].map(({ name }) => planes.at(name));
      if (!mine || !its) return null;
      if (mode === "two" && (mine.frame === null || mine.frame !== its.frame)) return null;
      return window.planeMath.crossing(mine, its, TURNED);
    };
    return panels.map(crossing).filter(Boolean);
  }

  // --- Three planes. ---

  function crosses() { return mode === "planes"; }
  function take(panel, part) { three.take(panel, part); }

  // To the highest value of a volume: all three, or the image that is asked.
  function visit(panel, place) {
    for (const one of mode === "planes" ? panels : [panel]) one.visit(place);
    if (mode !== "planes") moved(panel);
  }

  // The cross goes there by itself after drawing one: what is counted may be in
  // none of the images on the screen. With one image there is no cross, and it
  // is not taken away from who looks at it.
  function visitNew() {
    const said = mode === "planes" && newest ? measures.volumes.said(newest) : undefined;
    if (said === undefined) return;
    newest = null;
    if (said && said.top) visit(first, said.top);
  }

  // The slices have the large place, unless another plane is wanted there.
  function enlarge(large) {
    for (const panel of made) {
      part("larger", panel).hidden = mode !== "planes" || panel === large;
      if (panel !== first) frame.classList.toggle("large" + panel.suffix, mode === "planes" && panel === large);
    }
  }

  // What is one series has one window and one tool.
  function changed(panel) {
    if (mode === "two" && match) match.changed(panel);
    if (mode !== "planes") return;
    for (const other of panels) if (other !== panel) other.adopt(panel.settings);
  }

  // The series of the first image in three planes or, if it cannot be, alone.
  function planesOf() {
    if (!three.can(first.option)) {
      arrange("one");
      return;
    }
    three.show();
    address();
    offer();
    seen(true);
  }

  // One image, or a series in three planes. For two, see `compare`.
  function arrange(wanted) {
    const before = mode;
    mode = wanted;
    show({ one: 1, two: 2, planes: 3 }[mode]);
    enlarge(first);
    if (before === "planes" && mode !== "planes") {
      first.label("");
      // The program may forget the series.
      fetch("rest").catch(() => {});
    }
    if (mode === "planes") {
      three ??= window.threePlanes({ panels: made, planes });
      used(first);
      planesOf();
    } else if (mode === "one") {
      used(first);
      address();
      offer();
      seen();
    }
    for (const panel of panels) panel.fit();
  }
  const toggle = () => arrange(mode === "planes" ? "one" : "planes");

  const fits = (option) => !["apart", "mixed"].includes(window.samePerson(first.option.dataset, option.dataset));

  // The one to begin with: that of the last time or, if not, one of the same
  // person, then another one than the first, of its study, and with slices.
  function likely(last) {
    if (last && fits(last)) return last.value;
    const mine = first.option;
    let best = first.series, most = -1;
    for (const option of first.options) {
      if (!fits(option)) continue;
      const slices = "alike" in option.dataset && option.dataset.count > 1;
      const same = window.samePerson(mine.dataset, option.dataset) === "same";
      const marks = [same, option !== mine, option.dataset.study === mine.dataset.study, slices];
      const points = marks.reduce((sum, yes) => 2 * sum + yes, 0);
      if (points > most) [best, most] = [option.value, points];
    }
    return best;
  }

  let compared = null;    // what was the second one the last time
  function compare(wanted = null) {
    if (mode !== "two") {
      arrange("two");
      // The second one may have had a plane, or nothing.
      for (const id of ["series", "notes"]) {
        $(id + "-b").replaceChildren(...[...$(id).children].map((child) => child.cloneNode(true)));
      }
      second.label("");
      const both = { panels: [first, second], planes, $, active: () => active };
      link ??= window.panelLink(both);
      match ??= window.pairMatch(both);
      match.begin();
      used(second);
    }
    if (!wanted || !second.open(wanted)) second.open(likely(compared));
    for (const panel of panels) panel.fit();
  }
  function alone() {
    if (mode === "two") compared = second.option;
    arrange("one");
  }
  for (const suffix of ["", "-b", "-c"]) {
    part("compare", { suffix }).addEventListener("click", () => (mode === "two" ? alone() : compare()));
    part("planes", { suffix }).addEventListener("click", toggle);
    part("larger", { suffix }).addEventListener("click", () => enlarge(made.find((panel) => panel.suffix === suffix)));
  }
  // With the keyboard, the image in use is the one where it is.
  for (const [i, suffix] of ["", "-b", "-c"].entries()) {
    for (const id of ["choice", "screen"]) $(id + suffix).addEventListener("focusin", () => used(made[i]));
  }

  function openFromAddress() {
    const [one, other] = location.hash.slice(1).split("+");
    if (!first.open(one)) first.choose();
    if (other === "planes") {
      if (mode !== "planes" && JSON.parse(first.option.dataset.planes || "null")) arrange("planes");
    } else if (other) {
      compare(other);
    } else if (mode !== "one") {
      alone();
    }
  }
  addEventListener("hashchange", openFromAddress);

  addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    active.press(event);
  });

  // --- The whole screen: with the image go whose it is and what is used with it. ---

  const fill = frame.requestFullscreen || frame.webkitRequestFullscreen;
  const filling = () => document.fullscreenElement || document.webkitFullscreenElement;
  for (const full of [$("full"), $("full-b")]) {
    full.hidden = !fill;
    full.addEventListener("click", () => {
      if (filling()) (document.exitFullscreen || document.webkitExitFullscreen).call(document);
      else Promise.resolve(fill.call(frame)).catch(() => { full.hidden = true; });
    });
  }
  for (const change of ["fullscreenchange", "webkitfullscreenchange"]) {
    document.addEventListener(change, () => {
      frame.classList.toggle("full", Boolean(filling()));
      for (const panel of panels) panel.fit();
    });
  }

  $("close").addEventListener("click", async () => {
    loader.close();
    for (const panel of panels) panel.stop();
    try {
      await fetch("close");
    } catch (error) {
      // It was already closed.
    }
    html.classList.add("closed");
  });

  openFromAddress();
})();
