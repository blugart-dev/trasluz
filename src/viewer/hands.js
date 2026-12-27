// What the hands do on the image of a panel: the pointer, one or two fingers, the
// wheel and the keys. To measure, to enlarge, to move a large image or to go through
// them.
//
// `$` finds an element of the panel by its name, which ends in `suffix`; `shown` gives
// the image on the screen, if any, and `name` its name if it is the one that is
// wanted; `at` and `count` say which one that is of how many, and `go` goes to
// another; `inside` goes to the slice that was clicked in the whole body, if it can;
// `used` is told when they do something here; `crosses`, whether dragging takes the
// cross, which `take` is told; and `framing`, `ruler`, `grey` and `player` are those
// of the panel.
window.panelHands = function (viewer) {
  "use strict";
  const { $, suffix, shown, name, at, count, go, inside, used, crosses, take } = viewer;
  const { framing, ruler, grey, player } = viewer;
  const stage = $("stage");
  const fingers = new Map(); // where each pointer that is down is
  let drag = null;
  let pinch = null;
  let tap = null;         // where a click began, until it is something else
  let led = 0;            // 1 if the last click led to a slice, 2 in the next one

  // --- The keys. ---

  // What has its own use for the keys, and what may not fit where it is.
  const own = ["select", ".own", ...["brightness", "contrast", "width", "level", "strength", "most", "named", "from"].map((id) => "#" + id + suffix)].join(", ");
  const texts = ["#verdict", "#notices", "#notes" + suffix, "#more" + suffix].join(", ");

  function press(event) {
    if (event.target.matches(own)) return;
    // A text that does not fit is read with the keys.
    const text = event.target.closest(texts);
    if (text && text.scrollHeight > text.clientHeight) return;
    if (event.key === " ") {
      // Those have their own use for it.
      if (event.target.closest("button, a, summary")) return;
      const played = event.repeat ? player.clip() : player.toggle();
      if (played) event.preventDefault();
      return;
    }
    const larger = { "+": 1.5, "=": 1.5, "-": 1 / 1.5, "0": 0 }[event.key];
    if (larger !== undefined) {
      event.preventDefault();
      if (larger) framing.enlargeMiddle(larger);
      else framing.seeWhole();
      return;
    }
    const side = {
      ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0],
    }[event.key];
    if (event.shiftKey && side && shown() && framing.zoom > 1) {
      event.preventDefault();
      framing.move(...side);
      return;
    }
    const to = {
      ArrowUp: at() - 1, ArrowLeft: at() - 1, ArrowDown: at() + 1, ArrowRight: at() + 1,
      PageUp: at() - 10, PageDown: at() + 10, Home: 0, End: count() - 1,
    }[event.key];
    if (to === undefined || count() < 2) return;
    event.preventDefault();
    go(to);
  }

  // --- The wheel. ---

  // A wheel gives large steps and a touchpad many small ones. Two fingers on a
  // touchpad arrive as a wheel with Ctrl.
  let turned = 0;
  stage.addEventListener("wheel", (event) => {
    event.preventDefault();
    const unit = event.deltaMode === 0 ? 40 : 1;
    const delta = event.deltaY / unit;
    if (event.ctrlKey || event.metaKey) {
      const some = Math.max(-1, Math.min(1, delta));
      framing.enlarge(event.clientX, event.clientY, Math.pow(2, -some / 2));
      return;
    }
    turned = Math.sign(turned) === Math.sign(delta) ? turned + delta : delta;
    if (Math.abs(delta) >= 1) turned = Math.sign(delta);
    const steps = Math.trunc(turned);
    if (steps) {
      turned -= steps;
      go(at() + steps);
    }
  }, { passive: false });

  // --- The pointer. ---

  stage.addEventListener("dblclick", (event) => {
    if (ruler.on || led) return;
    if (framing.zoom > 1) framing.seeWhole();
    else framing.enlarge(event.clientX, event.clientY, 2.5);
  });

  // Where a pointer is, in pixels of the image, without leaving what is seen.
  function point(event) {
    const around = stage.getBoundingClientRect(), image = shown();
    const within = (value, from, to) => Math.max(from, Math.min(to, value));
    const [across, down] = framing.under(
      within(event.clientX, around.left, around.left + stage.clientWidth),
      within(event.clientY, around.top, around.top + stage.clientHeight));
    return [within(across, 0, 1) * image.width, within(down, 0, 1) * image.height];
  }

  function takeCross(event) {
    const [x, y] = point(event);
    take([x / shown().width, y / shown().height]);
  }

  // The point between two fingers and how far apart they are.
  function between() {
    const [a, b] = [...fingers.values()];
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, apart: Math.hypot(a.x - b.x, a.y - b.y) };
  }

  stage.addEventListener("pointerdown", (event) => {
    const middle = event.button === 1, right = event.button === 2;
    if (event.button !== 0 && !middle && !right) return;
    used();
    stage.setPointerCapture(event.pointerId);
    fingers.set(event.pointerId, { x: event.clientX, y: event.clientY });
    led = led === 1 ? 2 : 0;
    const click = event.button === 0 && fingers.size === 1 && !ruler.on;
    tap = click ? { x: event.clientX, y: event.clientY } : null;
    if (fingers.size === 2) {
      // What the first finger did alone was not wanted.
      if (drag && drag.what === "go") go(drag.from);
      if (drag && drag.what === "measure") ruler.undo();
      drag = null;
      if (!shown()) return;
      const { x, y, apart } = between();
      pinch = { part: framing.under(x, y), zoom: framing.zoom, apart: Math.max(apart, 1) };
      ruler.draw();
      return;
    }
    if (fingers.size > 2) return;
    const x = event.clientX, y = event.clientY;
    if (right) {
      if (shown() && !shown().color) drag = grey.hold(x, y);
      return;
    }
    // Who measures waits for the image, and never wants to go to another.
    const measure = ruler.on && !middle, large = framing.zoom > 1 && Boolean(shown());
    if (measure && name() === null) return;
    const held = measure && ruler.hold(event);
    // To touch it or to measure on it, it has to be still.
    if (!middle && (held || !large)) player.stop();
    if (held) {
      drag = held;
    } else if (measure && ruler.outside) {
      // It says that there it cannot be.
    } else if (!middle && !measure && crosses()) {
      if (name() === null || !shown()) return;
      drag = { what: "cross" };
      takeCross(event);
    } else if (large) {
      drag = { what: "pan", part: framing.under(x, y) };
      stage.classList.add("panning");
    } else if (!middle && !measure) {
      drag = { what: "go", from: at(), x, y };
    }
  });

  stage.addEventListener("pointermove", (event) => {
    if (!fingers.has(event.pointerId)) return;
    const x = event.clientX, y = event.clientY;
    fingers.set(event.pointerId, { x, y });
    if (tap && Math.hypot(x - tap.x, y - tap.y) >= 4) tap = null;
    if (!shown() && !(drag && drag.what === "go")) return;
    if (pinch && fingers.size === 2) {
      const now = between();
      framing.place(pinch.part, now.x, now.y, pinch.zoom * now.apart / pinch.apart);
    } else if (drag && drag.what === "cross") {
      takeCross(event);
    } else if (drag && drag.what === "measure") {
      ruler.drag(drag, event);
    } else if (drag && drag.what === "grey") {
      grey.drag(drag, x, y);
    } else if (drag && drag.what === "pan") {
      framing.place(drag.part, x, y, framing.zoom);
    } else if (drag) {
      // Up or left is forward, as when a page is pushed away.
      const moved = drag.x - x + drag.y - y;
      const each = Math.max(4, Math.min(24, stage.clientHeight / count()));
      go(drag.from + Math.trunc(moved / each));
    }
  });

  // The finger that stays after two does nothing until it is lifted too.
  const drop = (event) => {
    if (drag && drag.what === "measure") {
      if (event.type === "pointerup") ruler.drop();
      else ruler.undo();
      ruler.draw();
    }
    fingers.delete(event.pointerId);
    drag = pinch = null;
    stage.classList.remove("panning");
    if (tap && event.type === "pointerup" && inside(framing.under(event.clientX, event.clientY))) led = 1;
    tap = null;
  };
  stage.addEventListener("pointerup", drop);
  stage.addEventListener("pointercancel", drop);
  // The right button is for the brightness.
  stage.addEventListener("contextmenu", (event) => event.preventDefault());
  // Some browsers scroll the page with the middle button.
  stage.addEventListener("mousedown", (event) => {
    if (event.button === 1) event.preventDefault();
  });

  return {
    press, point,
    // What was being measured is not there any more.
    leave() { if (drag && drag.what === "measure") drag = null; },
  };
};
