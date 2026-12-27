// A PET in colour over the image of a panel. The program says which PET can go over
// a series, and works out its values at each pixel; here they get their colour.
//
// `$` finds an element of the panel by its name; `loader` has what has come; `name`
// gives the name of the image on the screen, if it is the one that is wanted;
// `draw` draws it again, `get` asks for what is wanted now, and `changed` is told
// of each change.
window.petOver = function (viewer) {
  "use strict";
  const { $, loader, name, draw, get, changed } = viewer;
  const list = $("pet"), strength = $("strength"), most = $("most"), scale = $("scale");
  const lang = document.documentElement.lang;
  // Below this part of the scale the colour fades away: where there is little, the
  // image under it is seen as it is.
  const FAINT = 0.25;
  let white = null;       // the value that a person has chosen for white

  // From black through red and yellow to white, as much of each colour as this.
  const colour = (part) => [3 * part, 3 * part - 1, 3 * part - 2].map((one) => 255 * Math.max(0, Math.min(1, one)));

  // The name of what goes over an image, if a PET is wanted.
  const over = (image) => (list.value && image ? `f/${list.value}/${image}` : null);
  // Undefined while it has not come, and null if it cannot be read.
  const now = () => loader.image(over(name()));
  const top = (pet) => white ?? pet.high;

  function tell() {
    const pet = now(), on = Boolean(list.value);
    $("about-fusion").hidden = !on;
    $("about-pet-values").hidden = !on;
    for (const id of ["strength", "most"]) $(id).setAttribute("aria-disabled", String(!on));
    scale.hidden = !on || pet === undefined;
    if (!on || pet === undefined) return;
    scale.classList.toggle("lost", pet === null);
    const upTo = pet && top(pet).toLocaleString(lang, { maximumFractionDigits: 2 });
    $("scale-text").textContent = pet
      ? `${pet.low.toLocaleString(lang)} – ${upTo} ${pet.unit}`.trim() : scale.dataset.lost;
    if (!pet) return;
    if (document.activeElement !== most) most.value = Number(top(pet).toPrecision(3));
    $("most-unit").textContent = pet.unit;
  }

  function set() {
    tell();
    draw();
    get();
    changed();
  }
  list.addEventListener("change", () => {
    white = null;
    set();
  });
  strength.addEventListener("input", set);
  most.addEventListener("change", () => {
    const value = Number(most.value);
    white = most.value !== "" && value > 0 && Number.isFinite(value) ? value : null;
    set();
  });

  return {
    over,
    tell,
    // The PET that can go over a series: the one there was, if it is among them.
    choose(pets) {
      const before = list.value;
      const none = list.children[0];
      list.replaceChildren(none, ...pets.map(([number, text]) => {
        const option = document.createElement("option");
        option.value = number;
        option.textContent = text;
        return option;
      }));
      list.value = pets.some(([number]) => number === before) ? before : "";
      $("fusion").hidden = !pets.length;
      tell();
    },
    // Over what has been drawn: `out` has four numbers for each pixel, and those of
    // `empty` have nothing.
    paint(out, empty) {
      const pet = now();
      if (!pet) return;
      const { own, samples, slope, intercept, low } = pet;
      const wide = top(pet) - low || 1, all = strength.value / 100;
      const table = Array.from({ length: 256 }, (_, i) => colour(i / 255));
      for (let i = 0; i < own.length; i++) {
        if (Number.isNaN(own[i]) || empty && empty[i]) continue;
        const part = Math.max(0, Math.min(1, (samples[i] * slope + intercept - low) / wide));
        const much = all * Math.min(1, part / FAINT), hue = table[Math.round(part * 255)];
        for (let side = 0; side < 3; side++) {
          out[4 * i + side] = out[4 * i + side] * (1 - much) + hue[side] * much;
        }
      }
    },
    // The value of the file at a pixel, with its scale, for who writes it.
    at(pixel) {
      const pet = now();
      if (!pet || Number.isNaN(pet.own[pixel])) return null;
      return { image: pet, value: pet.own[pixel] };
    },
    // Whether one is wanted that has not come.
    get late() { return Boolean(list.value) && now() === undefined; },
    // What a person has chosen, for another panel with the same series.
    get state() { return { pet: list.value, white, strength: strength.value }; },
    adopt(state) {
      const same = ["pet", "white", "strength"].every((one) => state[one] === this.state[one]);
      if (same) return;
      list.value = state.pet;
      white = state.white;
      strength.value = state.strength;
      tell();
      draw();
      get();
    },
  };
};

// As `decode` in `loader.js`, of what goes over an image: `own` has the values of
// the file, and `samples` those of the colour.
window.decodeOver = function (parts) {
  "use strict";
  const { head, more, buffer, from } = parts;
  const count = head[0] * head[1];
  return {
    width: head[0], height: head[1], slope: head[4], intercept: head[5], low: head[7], high: head[8],
    unit: more.unit, bytes: buffer.byteLength,
    own: new Float32Array(buffer, from, count), samples: new Uint16Array(buffer, from + 4 * count, count),
  };
};
