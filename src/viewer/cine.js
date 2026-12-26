// Plays the clips of a series: images of one file, taken one after another.
// `viewer` is what this needs of the page: where it is, how to go to another
// image without stopping, and what is known of each one.
window.clipPlayer = function (viewer) {
  "use strict";
  const $ = (id) => document.getElementById(id);
  const button = $("play"), speed = $("speed");
  // After longer than this without a picture, in ms, the page was hidden.
  const LOST = 500;

  let clips = [];         // of the series: { start, length, rate, text }
  let turn = 0;           // changes when it starts or stops
  let playing = false;

  const clipAt = (index) =>
    clips.find(({ start, length }) => index >= start && index < start + length);

  // Says what can be done with the image of this place.
  function update() {
    const clip = clipAt(viewer.at());
    button.setAttribute("aria-disabled", String(!clip));
    const text = clip ? clip.text : "";
    if ($("pace").textContent !== text) $("pace").textContent = text;
  }

  function tell() {
    button.classList.toggle("playing", playing);
    const text = playing ? button.dataset.pause : button.dataset.play;
    button.setAttribute("aria-label", text);
    button.title = text;
    // A reader of screens would say many numbers a second.
    $("where").setAttribute("aria-live", playing ? "off" : "polite");
  }

  function play() {
    const mine = ++turn;
    let last = null;      // time of the last picture of the screen
    let due = 0;          // images that should have gone by
    playing = true;
    tell();
    viewer.started();
    requestAnimationFrame(function step(now) {
      if (mine !== turn) return;
      requestAnimationFrame(step);
      const passed = last === null ? 0 : now - last;
      last = now;
      const from = viewer.at(), clip = clipAt(from);
      if (!viewer.has(from)) return;
      due = passed > LOST ? 1 : due + passed * clip.rate * speed.value / 1000;
      // A slow screen misses some of them. One that has not arrived is waited
      // for, and it is not missed: it may be what matters.
      let to = from, readable = true;
      while (due >= 1 && readable) {
        const next = clip.start + (to - clip.start + 1) % clip.length;
        if (!viewer.has(next)) {
          due = 1;
          break;
        }
        due--;
        to = next;
        readable = viewer.reads(to);
      }
      if (to !== from) viewer.see(to);
      if (!readable) stopHere();
    });
  }

  function stop() {
    if (!playing) return;
    turn++;
    playing = false;
    tell();
  }

  function stopHere() {
    if (!playing) return;
    stop();
    viewer.stopped();
  }

  // Whether there is something to play or to stop.
  function toggle() {
    if (playing) stopHere();
    else if (clipAt(viewer.at())) play();
    else return false;
    return true;
  }

  button.addEventListener("click", toggle);

  return {
    update, toggle, stop: stopHere,
    // The clip that goes round, if one does.
    clip: () => (playing ? clipAt(viewer.at()) : null),
    // Of the series that has just been chosen.
    choose(list) {
      stop();
      clips = list.map(([start, length, rate, text]) => ({ start, length, rate, text }));
      $("cine").hidden = $("how-to-play").hidden = !clips.length;
      return clips.length > 0;
    },
  };
};
