// Tells the viewer that somebody is looking, so that it does not close, and
// tells the page when it has closed.
(function () {
  "use strict";
  const EVERY = 20 * 1000;
  // An image may be looked at for a while without touching anything.
  const UNUSED = 30 * 60 * 1000;
  let used = Date.now();

  for (const type of ["pointerdown", "pointermove", "keydown", "wheel", "scroll"]) {
    addEventListener(type, () => { used = Date.now(); }, { capture: true, passive: true });
  }

  function closed(yes) {
    document.documentElement.classList.toggle("closed", yes);
  }

  async function ask(what) {
    try {
      const answer = await fetch(what);
      closed(!answer.ok);
    } catch (error) {
      closed(true);
    }
  }

  function tell() {
    if (Date.now() - used < UNUSED) ask("alive");
  }

  window.viewerIsAlive = () => ask("alive");
  setInterval(tell, EVERY);
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) tell();
  });
})();
