// The page: its panel with an image, the whole screen, the address and the end.
// Every text is already in the page.
(function () {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const html = document.documentElement;
  const loader = window.imageLoader();
  const measures = window.measureStore(() => panel.measured());
  const panel = window.imagePanel({ suffix: "", loader, measures, page: { chosen } });

  // The address leads to the series, to come back to it.
  function chosen() {
    history.replaceState(null, "", "#" + panel.series);
  }

  function openFromAddress() {
    if (!panel.open(location.hash.slice(1))) panel.choose();
  }
  addEventListener("hashchange", openFromAddress);

  addEventListener("keydown", (event) => {
    if (event.ctrlKey || event.metaKey || event.altKey) return;
    panel.press(event);
  });

  // With the image go whose it is and what is needed to move and measure.
  const frame = $("frame"), full = $("full");
  const fill = frame.requestFullscreen || frame.webkitRequestFullscreen;
  const filling = () => document.fullscreenElement || document.webkitFullscreenElement;
  full.hidden = !fill;
  full.addEventListener("click", () => {
    if (filling()) (document.exitFullscreen || document.webkitExitFullscreen).call(document);
    else Promise.resolve(fill.call(frame)).catch(() => { full.hidden = true; });
  });
  for (const change of ["fullscreenchange", "webkitfullscreenchange"]) {
    document.addEventListener(change, () => {
      frame.classList.toggle("full", Boolean(filling()));
      panel.fit();
    });
  }

  $("close").addEventListener("click", async () => {
    loader.close();
    panel.stop();
    try {
      await fetch("close");
    } catch (error) {
      // It was already closed.
    }
    html.classList.add("closed");
  });

  openFromAddress();
})();
