// Which values are seen black and which white, and all that changes it: the two
// sliders, the numbers, the buttons of a CT, the right button of the mouse.
//
// `$` finds an element of the panel by its name; `shown` gives the image on the
// screen, if any, `draw` draws it again, and `changed` is told of each change.
window.greyWindow = function (viewer) {
  "use strict";
  const { $, shown, draw, changed } = viewer;
  const brightness = $("brightness"), contrast = $("contrast");
  const width = $("width"), level = $("level"), invert = $("invert");
  // The same on the image: next to another one, the numbers are of the one in use.
  const shade = $("shade"), lang = document.documentElement.lang;
  let range = null;       // darkest and lightest value, before the sliders
  let chosen = false;     // whether the person chose that range
  let negative = false;
  let pressed = null;     // the button of that range, if any

  // The values from black to white, after the sliders, and whether it is from
  // white to black.
  function look() {
    const image = shown(), flipped = image.inverted !== negative;
    const width = (range.high - range.low) * Math.pow(2, -contrast.value / 25);
    // At the ends of the slider nothing is seen, and before them something is.
    const up = (range.high - range.low) * brightness.value / 100;
    const center = (range.high + range.low) / 2 + (flipped ? up : -up);
    return { low: center - width / 2, width, center, flipped };
  }

  // The numbers, with as many decimals as make a difference.
  function tell() {
    const image = shown();
    $("levels").hidden = $("about-levels").hidden = Boolean(image) && image.color;
    shade.textContent = "";
    if (!image || image.color) return;
    const now = look();
    const digits = Math.max(0, Math.min(window.MOST_DECIMALS, 2 - Math.floor(Math.log10(now.width))));
    width.value = Number(now.width.toFixed(digits));
    level.value = Number(now.center.toFixed(digits));
    $("unit").textContent = image.unit;
    const [wide, middle] = [width, level].map((one) => Number(one.value).toLocaleString(lang, { maximumFractionDigits: window.MOST_DECIMALS }));
    shade.textContent = `${shade.dataset.width} ${wide} · ${shade.dataset.level} ${middle} ${image.unit}`.trim();
  }

  // Which of the buttons is on, if any.
  function mark(button) {
    pressed = button || null;
    for (const one of $("windows").children) {
      one.setAttribute("aria-pressed", String(one === button));
    }
  }

  function flip(yes) {
    negative = yes;
    invert.setAttribute("aria-pressed", String(yes));
  }

  function set(low, high, button = null) {
    range = { low, high };
    chosen = true;
    brightness.value = contrast.value = 0;
    mark(button);
  }

  // As the image asks for, or as another series begins, without any.
  function forget() {
    const image = shown();
    if (!image) shade.textContent = "";
    range = image ? { low: image.low, high: image.high } : null;
    chosen = false;
    brightness.value = contrast.value = 0;
    mark(null);
    flip(false);
  }

  let waiting = false;
  function drawSoon() {
    if (waiting) return;
    waiting = true;
    requestAnimationFrame(() => { waiting = false; draw(); });
  }
  for (const one of [brightness, contrast]) {
    one.addEventListener("input", () => {
      drawSoon();
      changed();
    });
  }

  function write() {
    const wide = Number(width.value), middle = Number(level.value);
    const good = width.value !== "" && level.value !== "" && wide > 0 && Number.isFinite(wide + middle);
    if (!shown()) return;
    if (good) {
      set(middle - wide / 2, middle + wide / 2);
      draw();
      changed();
    }
    tell();
  }
  for (const one of [width, level]) one.addEventListener("change", write);

  for (const button of $("windows").children) {
    button.addEventListener("click", () => {
      set(Number(button.dataset.low), Number(button.dataset.high), button);
      draw();
      changed();
    });
  }
  invert.addEventListener("click", () => {
    if (!shown()) return;
    // The slider goes the other way, and the numbers stay.
    brightness.value = -brightness.value;
    flip(!negative);
    draw();
    changed();
  });
  $("reset").addEventListener("click", () => {
    forget();
    draw();
    changed();
  });

  return {
    look,
    tell,
    forget,
    // All that a person has changed, for another panel with the same series.
    get state() {
      const button = [...$("windows").children].indexOf(pressed);
      return { range, chosen, negative, button, sliders: [brightness.value, contrast.value] };
    },
    adopt(state) {
      ({ range, chosen } = state);
      flip(state.negative);
      mark($("windows").children[state.button]);
      [brightness.value, contrast.value] = state.sliders;
      if (shown()) drawSoon();
    },
    // For the image that is going to be drawn. `alike`: as the one before.
    use(image, alike) {
      if (!range || !(chosen || alike)) range = { low: image.low, high: image.high };
    },
    // From here the hand goes to the right for a wider one, and up for a higher
    // one: the numbers grow.
    hold: (x, y) => ({ what: "grey", x, y, ...look() }),
    drag(from, x, y) {
      const width = from.width * Math.pow(2, (x - from.x) / 200);
      const center = from.center + (from.y - y) / 300 * from.width;
      set(center - width / 2, center + width / 2);
      tell();
      drawSoon();
      changed();
    },
  };
};
