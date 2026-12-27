// The measurements of each image, and what is said of each one.
//
// A measurement is only a drawing: `kind`, the name of its tool; `ends`, two
// points in pixels of its image; and `other`, the second line of an angle. What
// it measures is worked out again from the image.

// They are of the tab: they are still there after seeing the report, and not
// after closing it. `changed` is told of each change.
window.measureStore = function (changed) {
  "use strict";
  const KEY = "measures of " + location.pathname;
  const KINDS = ["measure", "angle", "ellipse", "rectangle"];
  const points = (ends) => Array.isArray(ends) && ends.length === 4 && ends.every(Number.isFinite);
  const good = (one) => Boolean(one) && KINDS.includes(one.kind) && points(one.ends)
    && (one.kind !== "angle" || points(one.other));

  const all = new Map(); // from "series/image" to its measurements
  try {
    for (const [name, some] of Object.entries(JSON.parse(sessionStorage.getItem(KEY)) || {})) {
      if (Array.isArray(some)) all.set(name, some.filter(good));
    }
  } catch (error) {
    // Some browsers do not allow it, and there may be anything.
  }

  function write(name, some) {
    all.set(name, some);
    try {
      sessionStorage.setItem(KEY, JSON.stringify(Object.fromEntries(all)));
    } catch (error) {
      // They will last until another page is opened.
    }
    changed();
  }

  const of = (name) => all.get(name) || [];
  return {
    of,
    add: (name, one) => write(name, [...of(name), one]),
    remove: (name, one) => write(name, of(name).filter((other) => other !== one)),
    erase: (name) => write(name, []),
    // Those of a PET, which are of a series and not of an image.
    volumes: window.volumeStore(changed),
  };
};

// The most decimals that any browser writes.
window.MOST_DECIMALS = 20;

// How many decimals a value needs: two, and more if it is so small that they say
// nothing of it. Then, its first three figures.
window.decimalsOf = function (value) {
  "use strict";
  const size = Math.abs(value);
  return size > 0 && size < 0.1 ? Math.min(window.MOST_DECIMALS, 2 - Math.floor(Math.log10(size))) : 2;
};

// What a measurement says: next to it, and in the list with everything. `texts`
// are those of the page, and `scale` the height and width of a pixel in mm, if
// they are known. Null if there is nothing to say.
window.measureReader = function (texts) {
  "use strict";
  const lang = document.documentElement.lang;
  const known = new WeakMap(); // what was said of each one, and of which image
  // Never "-0".
  const number = (value, most, least = 0) => (Number(value.toFixed(most)) || 0)
    .toLocaleString(lang, { minimumFractionDigits: least, maximumFractionDigits: most });

  // As many decimals as mean something: for one pixel, and one more for a mean.
  function digits(image, value) {
    if (image.unit === "SUVbw") return 2;
    if (image.unit === "HU" || Math.abs(value) >= 100 || Number.isInteger(image.slope)) return 0;
    // Much smaller than a step of the file, it is only what was lost in a sum.
    return Math.min(window.decimalsOf(value), window.decimalsOf(image.slope));
  }
  const ofMean = (image, value) => Math.max(1, digits(image, value));
  const withUnit = (text, image) => (image.unit ? text + " " + image.unit : text);

  function area(one, image, scale) {
    const inside = window.areaOf(image, one.kind, one.ends);
    if (!inside) return null;
    const { count, values } = inside, short = [], long = [];
    if (values) {
      const { mean, deviation, min, max } = values;
      const most = ofMean(image, mean), middle = number(mean, most);
      const around = number(deviation, deviation < 0.1 ? Math.max(most, digits(image, deviation)) : most);
      short.push(withUnit(middle + " ± " + around, image));
      long.push(texts.values.replace("[mean]", withUnit(middle, image)).replace("[deviation]", around)
        .replace("[min]", number(min, digits(image, min))).replace("[max]", number(max, digits(image, max)))
        .replace("[here]", image.position ? texts.slice : texts.image));
    }
    const pixels = number(count, 0);
    if (scale) {
      const size = number(count * scale[0] * scale[1], 1);
      short.push("≈ " + size + " mm²");
      long.push(texts.area.replace("[area]", size).replace("[count]", pixels));
    } else {
      long.push(texts.pixels.replace("[count]", pixels));
    }
    return { short: short.join("\n"), long: long.join(" ") };
  }

  function work(one, image, scale) {
    if (one.kind === "ellipse" || one.kind === "rectangle") return area(one, image, scale);
    if (!scale || one.kind === "angle" && !one.other) return null;
    let text;
    if (one.kind === "angle") {
      const angle = Number(window.angleBetween(one.ends, one.other, scale).toFixed(1));
      text = "≈ " + number(angle, 1, 1) + "° / " + number(180 - angle, 1, 1) + "°";
    } else {
      const [x1, y1, x2, y2] = one.ends;
      // Of a ball, from its middle to its side: it may not be the one of this image.
      const mm = one.mm ?? Math.hypot((x2 - x1) * scale[1], (y2 - y1) * scale[0]);
      text = one.kind === "volume" ? `r ${number(mm, 1, 1)} mm\n⌀ ${number(2 * mm, 1, 1)} mm` : "≈ " + number(mm, 1, 1) + " mm";
    }
    return { short: text, long: text };
  }

  return {
    // The value of a pixel. Of a reduced image it is the mean of some.
    value: (image, real) => withUnit((image.reduced ? "≈ " : "") + number(real, digits(image, real)), image),
    // The same drawing in the same image says the same: there may be many
    // pixels inside, and it is asked for each time that the zoom changes.
    read(one, image, scale) {
      const before = known.get(one);
      if (before && before.image === image) return before.said;
      const said = work(one, image, scale);
      known.set(one, { image, said });
      return said;
    },
  };
};
