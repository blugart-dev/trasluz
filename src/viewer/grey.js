// Which values are seen black and which white, and all that changes it: the two
// sliders, the numbers, the buttons of a CT, the right button of the mouse.
//
// `$` finds an element of the panel by its name; `shown` gives the image on the screen, if any, and `draw` draws it again.
window.greyWindow = function (viewer) {
  "use strict";
  const { $, shown, draw } = viewer;
  const brightness = $("brightness"), contrast = $("contrast");
  const width = $("width"), level = $("level"), invert = $("invert");
  let range = null;       // darkest and lightest value, before the sliders
  let chosen = false;     // whether the person chose that range
  let negative = false;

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
    if (!image || image.color) return;
    const now = look();
    const digits = Math.max(0, Math.min(9, 2 - Math.floor(Math.log10(now.width))));
    width.value = Number(now.width.toFixed(digits));
    level.value = Number(now.center.toFixed(digits));
    $("unit").textContent = image.unit;
  }

  // Which of the buttons is on, if any.
  function mark(button) {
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
  brightness.addEventListener("input", drawSoon);
  contrast.addEventListener("input", drawSoon);

  function write() {
    const wide = Number(width.value), middle = Number(level.value);
    const good = width.value !== "" && level.value !== "" && wide > 0 && Number.isFinite(wide + middle);
    if (!shown()) return;
    if (good) {
      set(middle - wide / 2, middle + wide / 2);
      draw();
    }
    tell();
  }
  for (const one of [width, level]) one.addEventListener("change", write);

  for (const button of $("windows").children) {
    button.addEventListener("click", () => {
      set(Number(button.dataset.low), Number(button.dataset.high), button);
      draw();
    });
  }
  invert.addEventListener("click", () => {
    if (!shown()) return;
    // The slider goes the other way, and the numbers stay.
    brightness.value = -brightness.value;
    flip(!negative);
    draw();
  });
  $("reset").addEventListener("click", () => {
    forget();
    draw();
  });

  return {
    look,
    tell,
    forget,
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
    },
  };
};
