// How large the image of a panel is on the screen, and what part of it is seen.
//
// `$` finds an element of the panel by its name; `shown` gives the image on the
// screen, if any; `enable` says whether a button has effect; `scale` and `most` are
// what the image next to it wants, if any: how large both are and how much they can
// be enlarged; `framed` is told when a person enlarges or moves it, and `fitted`,
// each time that it is put in its place.
window.imageFraming = function (viewer) {
  "use strict";
  const { $, shown, enable, scale, most: mostOfBoth, framed, fitted } = viewer;
  const lang = document.documentElement.lang;
  const stage = $("stage"), canvas = $("picture");
  let zoom = 1;           // times larger than what shows all of it
  let center = [0.5, 0.5]; // what is in the middle, as parts of the image

  // Its proportions are those inside the patient.
  const extent = () => [shown().width * shown().colMm, shown().height * shown().rowMm];

  // Pixels of the screen for each mm, as large as it fits.
  function fits() {
    const [width, height] = extent();
    return Math.min(stage.clientWidth / width, stage.clientHeight / height);
  }

  // Its size without zoom.
  function whole() {
    const every = scale() || fits();
    return extent().map((side) => side * every);
  }

  // Until each pixel of the image is seen well.
  const most = () => 4 * shown().width / whole()[0];
  const largest = () => Math.max(8, mostOfBoth() || most());

  function fit() {
    const room = [stage.clientWidth, stage.clientHeight];
    // Without room, the page is hidden: there is no place to work out.
    if (!shown() || !room[0] || !room[1]) return;
    const size = whole().map((side) => side * zoom);
    // No empty space on a side while there is image left on the other.
    center = center.map((part, i) => {
      const half = Math.min(0.5, room[i] / 2 / size[i]);
      return Math.max(half, Math.min(1 - half, part));
    });
    const [left, top] = center.map((part, i) => room[i] / 2 - part * size[i]);
    for (const { style } of [canvas, $("missing"), $("no-pet")]) {
      Object.assign(style, {
        width: size[0] + "px", height: size[1] + "px", left: left + "px", top: top + "px",
      });
    }
    const larger = zoom > 1;
    stage.classList.toggle("zoomed", larger);
    $("zoom").textContent = "×" + zoom.toLocaleString(lang, { maximumFractionDigits: 1 });
    enable("whole", larger);
    enable("zoom-out", larger);
    enable("zoom-in", zoom < largest());
    fitted();
  }

  // As a person wants it.
  function frame(wanted, middle) {
    const before = center;
    zoom = wanted;
    center = middle;
    fit();
    framed(before);
  }

  // What part of the image is under a point of the screen.
  function under(x, y) {
    const box = canvas.getBoundingClientRect();
    return [(x - box.left) / box.width, (y - box.top) / box.height];
  }

  // Puts that part of the image under that point, this much larger.
  function place(part, x, y, wanted) {
    // Back by the same steps, give or take the rounding.
    const now = wanted < 1.001 ? 1 : Math.min(largest(), wanted);
    const around = stage.getBoundingClientRect(), size = whole();
    const room = [stage.clientWidth, stage.clientHeight];
    const from = [x - around.left, y - around.top];
    frame(now, part.map((one, i) => one + (room[i] / 2 - from[i]) / (size[i] * now)));
  }

  function enlarge(x, y, times) {
    if (shown()) place(under(x, y), x, y, zoom * times);
  }

  function enlargeMiddle(times) {
    const around = stage.getBoundingClientRect();
    enlarge(around.left + stage.clientWidth / 2, around.top + stage.clientHeight / 2, times);
  }

  // An eighth of what is seen, to each side.
  function move(across, down) {
    const size = whole();
    frame(zoom, [
      center[0] + across * stage.clientWidth / 8 / (size[0] * zoom),
      center[1] + down * stage.clientHeight / 8 / (size[1] * zoom),
    ]);
  }

  const seeWhole = () => { if (shown()) frame(1, center); };

  $("zoom-in").addEventListener("click", () => enlargeMiddle(1.5));
  $("zoom-out").addEventListener("click", () => enlargeMiddle(1 / 1.5));
  $("whole").addEventListener("click", seeWhole);

  return {
    fit, fits, most, under, place, enlarge, enlargeMiddle, move, seeWhole,
    get zoom() { return zoom; },
    get center() { return center; },
    // Of another image, all of it.
    reset() {
      zoom = 1;
      center = [0.5, 0.5];
    },
    // As the other image is, which a person has enlarged or moved.
    adopt(wanted, middle) {
      if (!shown()) return;
      zoom = wanted;
      center = middle || center;
      fit();
    },
  };
};
