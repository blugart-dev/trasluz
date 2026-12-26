// The page: one image or two side by side, the whole screen, the address and the
// end. Every text is already in the page.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const html = document.documentElement, frame = $("frame"), together = $("together");
  // Two images less turned than this go through each other nearly everywhere:
  // a line would say nothing.
  const TURNED = 10;

  const loader = window.imageLoader();
  const measures = window.measureStore(() => { for (const panel of panels) panel.measured(); });
  const planes = window.planeStore(() => seen(true));
  // What a panel needs of the rest of the page.
  const page = { bars, chosen, used, moved, seen, crossing };
  const first = window.imagePanel({ suffix: "", loader, measures, page });
  const panels = [first]; // those that are seen
  let second = null;      // the other one, once it has been wanted
  let link = null;        // how they go together
  let active = first;     // the one that has the tools and the keys

  // --- Two images. ---

  // Why the second image is not shown next to the first one, if it must not be.
  function bars(panel) {
    if (panel === first || panels.length < 2) return null;
    const how = window.samePerson(first.option.dataset, second.option.dataset);
    $("doubt").hidden = how !== "doubt";
    return { apart: together.dataset.apart, mixed: together.dataset.mixed }[how] || null;
  }

  // The address leads to the series, to come back to them.
  function address() {
    history.replaceState(null, "", "#" + panels.map(({ series }) => series).join("+"));
  }

  function chosen(panel) {
    address();
    if (panels.length < 2) return;
    link.chosen(panel);
    if (panel === first) second.review();
    seen(true);
  }

  // The tools and the help are those of the image in use.
  function used(panel) {
    active = panel;
    if (!second) return;
    for (const one of [first, second]) {
      for (const id of ["tools", "more"]) $(id + one.suffix).hidden = one !== active;
    }
    frame.classList.toggle("on-b", active === second);
  }

  function moved(panel) {
    used(panel);
    if (panels.length > 1) link.moved(panel);
  }

  // Something else is on the screen, or `more` is known of where the images are.
  function seen(more = false) {
    if (panels.length < 2) return;
    if (more) link.look();
    for (const panel of panels) panel.cross();
  }

  // Where the other image goes through this one, if both are told from the
  // same point.
  function crossing(panel) {
    const other = panels.find((one) => one !== panel);
    if (!other || !panel.name || !other.name) return null;
    const [mine, its] = [panel, other].map(({ name }) => planes.at(name));
    if (!mine || !its || mine.frame === null || mine.frame !== its.frame) return null;
    return window.planeMath.crossing(mine, its, TURNED);
  }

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

  function compare(yes, wanted = null) {
    if (yes === panels.length > 1 && !wanted) return;
    const last = second && second.option;
    if (yes && !second) {
      for (const id of ["series", "notes"]) {
        $(id + "-b").replaceChildren(...[...$(id).children].map((child) => child.cloneNode(true)));
      }
      second = window.imagePanel({ suffix: "-b", loader, measures, page });
      link = window.panelLink({ panels: [first, second], planes, $, active: () => active });
    }
    panels.splice(1, 1, ...(yes ? [second] : []));
    for (const id of ["choice-b", "screen-b", "together"]) $(id).hidden = !yes;
    frame.classList.toggle("two", yes);
    for (const id of ["compare", "compare-b"]) {
      $(id).textContent = yes ? $(id).dataset.leave : $(id).dataset.enter;
    }
    if (yes) {
      second.wake();
      used(second);
      if (!wanted || !second.open(wanted)) second.open(likely(last));
    } else {
      second.sleep();
      $("notes-b").hidden = true;
      used(first);
      address();
    }
    for (const panel of panels) panel.fit();
  }
  for (const id of ["compare", "compare-b"]) {
    $(id).addEventListener("click", () => compare(panels.length < 2));
  }
  // With the keyboard, the image in use is the one where it is.
  for (const id of ["choice", "screen"]) {
    $(id).addEventListener("focusin", () => used(first));
    $(id + "-b").addEventListener("focusin", () => used(second));
  }

  function openFromAddress() {
    const [one, other] = location.hash.slice(1).split("+");
    if (!first.open(one)) first.choose();
    if (other || panels.length > 1) compare(Boolean(other), other);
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
