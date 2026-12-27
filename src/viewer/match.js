// Two images side by side, one as large as the other and with the same greys.
//
// Whoever compares them does it by eye: what is seen larger because the scanner took
// a smaller field looks as if it had grown. So a millimetre is as long in both
// unless a person does not want it, and the page says which of the two it is. The
// greys go together only if that is asked for, and only if they mean the same.
//
// Of what is given, `panels` has the two, `planes` where the images are, `$` finds
// an element of the page, and `active` gives the panel in use.
window.pairMatch = function (given) {
  "use strict";
  const { panels, planes, $, active } = given;
  const { angle, spot, parts } = window.planeMath;
  // Slices less turned than this go the same way: what moves in one, in the other.
  const SAME_WAY = 30;
  const lang = document.documentElement.lang;
  const said = $("together").dataset, size = $("same-size"), grey = $("same-grey");
  let same = true;        // whether they are wanted as large as each other
  let scale = null;       // pixels of the screen for each mm, in both
  let fitted = null;      // the one with which they were drawn
  let alike = false;      // whether the same greys are wanted
  let toPlace = null;     // the panel with another series, until it is as the other one
  let toPaint = null;     // and until it has its greys

  const other = (panel) => panels.find((one) => one !== panel);
  const images = () => panels.map((panel) => panel.image);

  // How large they are: "same", "own", "never" if one does not say it, or null
  // while an image is on its way.
  function sizes() {
    const all = images();
    if (!all.every(Boolean)) return null;
    if (!all.every((image) => image.measurable)) return "never";
    return same ? "same" : "own";
  }

  // The one that shows all of both. While an image is on its way, that of before:
  // the one that stays must not jump.
  function shared() {
    const how = sizes();
    if (how === "same") scale = Math.min(...panels.map((panel) => panel.fits()));
    else if (how) scale = null;
    return scale;
  }

  // Whether the greys of both are of the same: null while it is not known, or if
  // there are none.
  function comparable() {
    const all = images();
    if (!all.every(Boolean) || all.some((image) => image.color)) return null;
    const [a, b] = all.map((image) => image.unit);
    return panels[0].series === panels[1].series || Boolean(a) && a === b;
  }

  // What is in the middle of `its` when `mine` is as it is now: the same point of
  // the body, if both are told from one; if not, it moves as many mm as `mine`
  // did since `before`. Null if they do not go the same way.
  function middle(mine, its, before) {
    const [a, b] = [mine, its].map(({ name }) => name && planes.at(name));
    if (!a || !b || angle(a, b) > SAME_WAY) return null;
    const now = spot(a, ...mine.center);
    if (a.frame !== null && a.frame === b.frame) return parts(b, now);
    const from = spot(a, ...before);
    return parts(b, spot(b, ...its.center).map((one, i) => one + now[i] - from[i]));
  }

  // Whether all that can be known of where they are is.
  const known = () => panels.every(({ series }) => !/^\d+$/.test(series) || planes.of(series));

  function paint(mine) {
    const state = { ...mine.settings.grey, chosen: true };
    for (const panel of panels) panel.paint(state);
  }

  function write(id, text) {
    $(id).hidden = !text;
    if ($(id).textContent !== text) $(id).textContent = text;
  }

  // Which one is larger, and how much.
  function difference() {
    const [a, b] = panels.map((panel) => panel.fits() * panel.zoom);
    const times = Math.max(a, b) / Math.min(a, b);
    if (!(times > 1.005)) return "";
    const text = "×" + times.toLocaleString(lang, { maximumFractionDigits: 2 });
    return (a > b ? said.larger : said.smaller).replace("[times]", text);
  }

  function tell() {
    const barred = panels.some((panel) => panel.barred);
    const how = barred ? "never" : sizes(), greys = barred ? null : comparable();
    if (how) {
      const apart = how === "own" ? difference() : "";
      write("sizes", barred ? "" : how === "never" ? said.nosize : apart || said.samesize);
      $("sizes").classList.toggle("apart", Boolean(apart));
      size.hidden = how === "never";
    }
    size.setAttribute("aria-pressed", String(same));
    // While an image is on its way, what was said stays.
    if (barred || images().every(Boolean)) {
      const units = greys === false ? images().map((image) => image.unit || said.nounit) : [];
      write("greys", units.length ? said.greys.replace("[a]", units[0]).replace("[b]", units[1]) : "");
      grey.hidden = !greys;
    }
    grey.setAttribute("aria-pressed", String(alike));
  }

  // Something else is on the screen, or more is known of where it is.
  function settle() {
    const how = sizes();
    if (toPlace && how === "same") {
      const guide = other(toPlace), ready = known();
      toPlace.frame(guide.zoom, ready ? middle(guide, toPlace, [0.5, 0.5]) : null);
      if (ready) toPlace = null;
    } else if (how) {
      toPlace = null;
    }
    const greys = comparable();
    if (toPaint && greys !== null) {
      if (alike && greys) paint(other(toPaint));
      toPaint = null;
    }
    if (shared() !== fitted) {
      fitted = scale;
      for (const panel of panels) panel.fit();
    }
    tell();
  }

  size.addEventListener("click", () => {
    same = !same;
    const mine = active();
    if (sizes() === "same") other(mine).frame(mine.zoom, middle(mine, other(mine), mine.center));
    settle();
  });
  grey.addEventListener("click", () => {
    alike = !alike;
    if (alike && comparable()) paint(active());
    tell();
  });

  return {
    settle,
    shared,
    // As far as the one that needs the most to be seen well.
    most: () => (sizes() === "same" ? Math.max(...panels.map((panel) => panel.most())) : 0),
    // Two images again.
    begin() { scale = fitted = null; },
    // Another series: it goes as the one that stays.
    chosen(panel) { toPlace = toPaint = panel; },
    // A person has enlarged or moved this one.
    framed(mine, before) {
      if (sizes() === "same") {
        toPlace = null;
        other(mine).frame(mine.zoom, middle(mine, other(mine), before));
      }
      tell();
    },
    // Or has changed its greys.
    changed(mine) { if (alike && comparable()) paint(mine); },
  };
};
