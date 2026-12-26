// Two series side by side: whether they may be, and how they go together.
//
// Nothing is guessed here. Two people are not compared, and a doubt is said. Two
// series go together by themselves only if the scanner says where both are from one
// point; if not, a person says which two slices are the same place, and the page
// says all the time that it was done by hand.

// Whether two entries of the list are of one person, from what the program says
// of each: "same", "doubt", "apart" or, if one mixes several, "mixed".
window.samePerson = function (a, b) {
  "use strict";
  if ([a, b].some(({ who }) => who === "several")) return "mixed";
  if (a.patient !== b.patient) {
    if (!a.patient || !b.patient || [a, b].some(({ who }) => who === "none")) return "doubt";
    // The one with the higher number says which ones before it may be the same.
    const [first, second] = [a, b].sort((one, other) => one.patient - other.patient);
    return JSON.parse(second.maybe || "[]").includes(Number(first.patient)) ? "doubt" : "apart";
  }
  // Two studies that do not say whose they are.
  if (a.who === "none" && a.study !== b.study) return "doubt";
  return "doubt" in a || "doubt" in b ? "doubt" : "same";
};

// Of what is given, `panels` has the two, `planes` where the images are, `$` finds an element of the
// page, and `active` gives the panel in use.
window.panelLink = function (given) {
  "use strict";
  const { panels, planes, $, active } = given;
  const { angle, nearest, distances, smallest, stack, step } = window.planeMath;
  // Up to here two stacks go the same way: a head moves this much in a scan.
  const ALIKE = 5;
  // And up to here a person may say that two of them do.
  const ROUGHLY = 30;
  const lang = document.documentElement.lang;
  const button = $("link"), said = $("together").dataset;
  let on = false;         // whether those that can go together by themselves do
  let pair = null;        // the slice of each one that a person has put together
  let last = null;        // the panel whose series was chosen last
  let waiting = false;    // to put it where the other one is

  // How they can go together: "place", "hand", "never", or null while it is not
  // known.
  function kind() {
    if (panels.some((panel) => panel.barred)) return "never";
    const series = panels.map((panel) => panel.series);
    if (!series.every((one) => /^\d+$/.test(one))) return "never";
    const all = series.map((one) => planes.of(one));
    if (all.some((some) => !some)) return null;
    if (!all.every(stack)) return "never";
    const [a, b] = all, turned = angle(a[0], b[0]);
    const { frame } = a[0];
    if (turned <= ALIKE && frame !== null && [...a, ...b].every((plane) => plane.frame === frame)) return "place";
    return turned <= ROUGHLY && a.length > 1 && b.length > 1 ? "hand" : "never";
  }

  // The image of `other` that goes with the one of `mine`, and how far it is.
  function partner(mine, other) {
    const [here, there] = [mine, other].map((panel) => planes.of(panel.series));
    if (!pair) return nearest(here[mine.at], there, other.at);
    const [from, to] = [mine, other].map((panel) => pair[panels.indexOf(panel)]);
    // As many mm towards the same side of the body, whichever way each goes.
    const moved = distances([here[mine.at]], here[from])[0];
    const side = Math.sign(here[from].normal.reduce((sum, one, i) => sum + one * there[to].normal[i], 0));
    return smallest(distances(there, there[to]).map((mm) => mm - side * moved), other.at);
  }

  const together = (how) => (how === "place" ? on : how === "hand" && Boolean(pair));

  function write(id, text) {
    $(id).hidden = !text;
    if ($(id).textContent !== text) $(id).textContent = text;
  }

  function tell(how, far = null) {
    const barred = panels.some((panel) => panel.barred);
    const linked = together(how);
    let text = "", action = "";
    if (how === "place") [text, action] = [linked ? said.linked : said.alone, said.link];
    if (how === "hand") {
      const numbers = pair && pair.map((index) => (index + 1).toLocaleString(lang));
      text = pair ? said.paired.replace("[a]", numbers[0]).replace("[b]", numbers[1]) : said.pairable;
      action = pair ? said.unpair : said.pair;
    }
    if (how === "never" && !barred) text = said.never;
    write("pairing", text);
    button.hidden = !action;
    if (button.textContent !== action) button.textContent = action;
    button.setAttribute("aria-pressed", String(linked));
    const mm = far === null ? "" : far.toLocaleString(lang, { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " mm";
    write("far", mm && said.far.replace("[mm]", mm));
  }

  // The other one goes to where this one is, if they go together.
  function follow(mine) {
    const how = kind(), other = panels.find((panel) => panel !== mine);
    if (!together(how)) {
      tell(how);
      return;
    }
    const { index, mm } = partner(mine, other);
    other.follow(index);
    // Further than half a step, there is no slice of that place.
    const most = step(planes.of(other.series)) / 2 + 0.5;
    tell(how, mm > most ? mm : null);
  }

  // With what is known now. The series that was chosen goes to where the other is.
  function look() {
    const how = kind();
    if (waiting && how) {
      waiting = false;
      if (how === "place") {
        follow(panels.find((panel) => panel !== last));
        return;
      }
    }
    if (together(how)) follow(panels.find((panel) => panel !== last));
    else tell(how);
  }

  button.addEventListener("click", () => {
    const how = kind();
    if (how === "place") on = !on;
    if (how === "hand") pair = pair ? null : panels.map((panel) => panel.at);
    follow(active());
  });

  return {
    look,
    // Another series: what was said of the one before is not for it.
    chosen(panel) {
      last = panel;
      pair = null;
      on = waiting = true;
    },
    moved(panel) {
      last = panels.find((other) => other !== panel);
      waiting = false;
      follow(panel);
    },
  };
};
