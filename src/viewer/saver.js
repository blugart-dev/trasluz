// Saves what is seen of an image as a picture: the image with its zoom, what was
// measured on it and what is written over it, and below, the window and that it is
// not for a diagnosis.
//
// It leaves the viewer, so it does not say whose it is. What the files call the
// series and the day of the study are written only if a person ticks a box, and
// never go in the name of the file.
//
// `$` finds an element of the panel by its name; `shown` gives the image on the
// screen, if any; `name`, its name if it is the one that is wanted; and `whole`
// says whether all that goes over it has come.
window.viewSaver = function (viewer) {
  "use strict";
  const { $, shown, name, whole } = viewer;
  const stage = $("stage"), canvas = $("picture"), save = $("save"), named = $("named");
  const lang = document.documentElement.lang;
  // The longest side of the picture, in pixels.
  const MOST = 4096;
  // Those of `viewer.css`.
  const BACK = "#12161bd9", TEXT = "#e8edf1", MUTED = "#a9b4be", WARN = "#f0b64a", LINE = "#ffe14d";
  const font = (size, weight = 600) => `${weight} ${size}px system-ui, -apple-system, "Segoe UI", Roboto, sans-serif`;

  const ready = () => Boolean(shown() && name() && whole());

  // What is written below: a text and its colour. Only what is asked for says
  // anything of the patient.
  function sayings() {
    const all = [[save.dataset.caveat, WARN]], image = shown();
    if (!image.color) {
      const number = (id) => Number($(id).value).toLocaleString(lang, { maximumFractionDigits: window.MOST_DECIMALS });
      const text = `${save.dataset.width} ${number("width")} · ${save.dataset.level} ${number("level")} ${image.unit}`.trim();
      const inverted = $("invert").getAttribute("aria-pressed") === "true";
      all.push([inverted ? `${text} · ${save.dataset.inverted}` : text, TEXT]);
    }
    if (!$("about-fusion").hidden) all.push([$("about-fusion").textContent, TEXT]);
    if (named.checked && $("about").textContent) all.push([$("about").textContent, TEXT]);
    return all;
  }

  // The lines of a text that is no wider than this.
  function lines(pen, text, width) {
    const all = [];
    for (const word of text.split(" ")) {
      const longer = all.length ? all.at(-1) + " " + word : word;
      if (all.length && pen.measureText(longer).width <= width) all[all.length - 1] = longer;
      else all.push(word);
    }
    return all;
  }

  // A text over the image. `across` and `down` are where in the stage, from 0 at
  // the left and the top to 1; it is as near as this to its sides.
  function label(pen, text, [across, down], size, room, color = TEXT, least = 0) {
    if (!text) return;
    const all = text.split("\n"), high = size * 1.4;
    pen.font = font(size);
    const wide = Math.max(least, ...all.map((line) => pen.measureText(line).width)) + 12;
    const gap = 4, left = gap + across * (room[0] - wide - 2 * gap);
    const top = gap + down * (room[1] - high * all.length - 2 * gap);
    pen.fillStyle = BACK;
    pen.fillRect(left, top, wide, high * all.length);
    pen.fillStyle = color;
    pen.textAlign = "left";
    all.forEach((line, i) => {
      const at = across === 1 ? left + wide - 6 - pen.measureText(line).width : left + 6;
      pen.fillText(line, at, top + (i + 0.5) * high);
    });
  }

  function stroke(pen, id, color, under, dashes) {
    const svg = $(id);
    if (!svg.classList.contains("drawn")) return;
    const path = new Path2D(svg.children[1].getAttribute("d"));
    pen.lineCap = dashes.length ? "butt" : "round";
    pen.setLineDash(dashes);
    for (const [style, width] of [["#000", under], [color, 2]]) {
      pen.strokeStyle = style;
      pen.lineWidth = width;
      pen.stroke(path);
    }
    pen.setLineDash([]);
  }

  // Stripes where a slice is missing, as on the screen.
  function stripes(pen, [left, top, width, height]) {
    const image = shown();
    for (const [from, up, to, down] of image.missing || []) {
      const x = left + from / image.width * width, y = top + up / image.height * height;
      const wide = (to - from) / image.width * width, high = (down - up) / image.height * height;
      pen.save();
      pen.beginPath();
      pen.rect(x, y, wide, high);
      pen.clip();
      pen.fillStyle = "#12161b";
      pen.fillRect(x, y, wide, high);
      pen.strokeStyle = "#57452a";
      pen.lineWidth = 5;
      pen.beginPath();
      for (let at = x - high; at < x + wide + high; at += 17) {
        pen.moveTo(at, y + high);
        pen.lineTo(at + high, y);
      }
      pen.stroke();
      pen.restore();
    }
  }

  function readings(pen) {
    const all = [...$("readings").children];
    all.forEach((reading, i) => {
      const [left, top] = [reading.style.left, reading.style.top].map(parseFloat);
      const size = all.length === 1 ? 19.2 : 16, high = size * 1.25;
      pen.fillStyle = BACK;
      pen.fillRect(left, top, reading.offsetWidth, reading.offsetHeight);
      pen.textAlign = "left";
      let from = left + 8;
      if (all.length > 1) {
        // With the number of the list.
        pen.font = font(12.8);
        pen.fillStyle = MUTED;
        pen.fillText(String(i + 1), from, top + 2 + high / 2);
        from += pen.measureText(i + 1 + " ").width;
      }
      pen.font = font(size);
      pen.fillStyle = LINE;
      reading.textContent.split("\n").forEach((line, row) => {
        pen.fillText(line, row ? left + 8 : from, top + 2 + (row + 0.5) * high);
      });
    });
  }

  // What each colour of the PET is worth.
  function scale(pen, room) {
    if ($("scale").hidden) return;
    const wide = 100;
    const lost = $("scale").classList.contains("lost"), text = $("scale-text").textContent;
    label(pen, lost ? text : "\n" + text, [1, 0], 14.4, room, lost ? WARN : TEXT, lost ? 0 : wide);
    if (lost) return;
    const left = room[0] - 10 - wide;
    const colours = pen.createLinearGradient(left, 0, left + wide, 0);
    for (const [part, colour] of [[0, "#000"], [1 / 3, "#f00"], [2 / 3, "#ff0"], [1, "#fff"]]) {
      colours.addColorStop(part, colour);
    }
    pen.fillStyle = colours;
    pen.fillRect(left, 10, wide, 8);
  }

  // All of it, in the measures of the screen but as sharp as the image.
  function picture() {
    const room = [stage.clientWidth, stage.clientHeight], image = shown();
    const box = canvas.getBoundingClientRect(), around = stage.getBoundingClientRect();
    const place = [box.left - around.left, box.top - around.top, box.width, box.height];
    const out = document.createElement("canvas"), pen = out.getContext("2d");
    pen.font = font(14.4);
    const below = sayings().flatMap(([text, color]) =>
      lines(pen, text, room[0] - 16).map((line) => [line, color]));
    const each = 20, height = room[1] + 12 + each * below.length;
    const sharp = Math.max(1, window.devicePixelRatio || 1, image.width / box.width, image.height / box.height);
    const times = Math.min(sharp, MOST / Math.max(room[0], height));
    // This forgets all that was set before.
    out.width = Math.round(room[0] * times);
    out.height = Math.round(height * times);
    pen.scale(times, times);
    pen.textBaseline = "middle";
    pen.fillStyle = "#000";
    pen.fillRect(0, 0, room[0], height);
    pen.drawImage(canvas, ...place);
    stripes(pen, place);
    stroke(pen, "crossing", "#59d3ff", 4, [9, 7]);
    stroke(pen, "ruler", LINE, 5, []);
    readings(pen);
    const texts = [
      ["side-left", [0, 0.5], 16], ["side-right", [1, 0.5], 16], ["side-top", [0.5, 0], 16], ["side-bottom", [0.5, 1], 16],
      ["plane", [0, 0], 14.4], ["position", [1, 1], 14.4],
    ];
    for (const [id, where, size] of texts) label(pen, $(id).textContent, where, size, room);
    scale(pen, room);
    // Over what is enlarged and does not fit.
    pen.fillStyle = "#12161b";
    pen.fillRect(0, room[1], room[0], height - room[1]);
    pen.font = font(14.4);
    pen.textAlign = "left";
    below.forEach(([text, color], i) => {
      pen.fillStyle = color;
      pen.fillText(text, 8, room[1] + 6 + (i + 0.5) * each);
    });
    return out;
  }

  // The number of the series, which plane if it is a cut, and that of the image.
  function file() {
    const [series, at] = name().split("/");
    return `trasluz-${series}-${Number(at) + 1}.png`;
  }

  function keep(blob, called) {
    const link = document.createElement("a"), address = URL.createObjectURL(blob);
    link.href = address;
    link.download = called;
    link.click();
    // Some browsers begin a little later.
    setTimeout(() => URL.revokeObjectURL(address), 60000);
  }

  save.addEventListener("click", () => {
    if (!ready()) return;
    const tell = (lost) => { $("not-saved").hidden = !lost; };
    try {
      const called = file();
      picture().toBlob((blob) => {
        if (blob) keep(blob, called);
        tell(!blob);
      }, "image/png");
    } catch (error) {
      tell(true);
    }
  });

  return {
    // Whether there is something to save now.
    tell() { save.setAttribute("aria-disabled", String(!ready())); },
    // Another series: what was asked for was of the last one.
    begin() {
      named.checked = false;
      $("with-about").hidden = !$("about").textContent;
      $("not-saved").hidden = true;
    },
  };
};
