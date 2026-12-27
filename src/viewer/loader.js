// Gets the images that the panels want: one at a time, first those that are on
// the screen, and then those that may come.
//
// A panel gives `next`: the name ("series/image", or "f/pet/series/image" for a PET
// that goes over it) of what it wants and has not
// got, and how many images away from the one on the screen it is, or null. It is
// told with `arrived`, and asked with `lost` to want again what did not come.
window.imageLoader = function () {
  "use strict";
  const HEADER = 13 * 8;
  // All the images that are kept.
  const KEPT_BYTES = 192 * 1024 * 1024;
  const panels = [];

  const kept = new Map(); // from a name to an image, or null if unreadable
  let keptBytes = 0;
  let busy = false;

  function keep(name, image) {
    kept.set(name, image);
    keptBytes += image ? image.bytes : 0;
    for (const [old, other] of kept) {
      if (keptBytes <= KEPT_BYTES || old === name) break;
      kept.delete(old);
      keptBytes -= other ? other.bytes : 0;
    }
  }

  function decode(buffer, isOver) {
    const head = new Float64Array(buffer, 0, 13);
    const more = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, HEADER, head[12])));
    const from = HEADER + head[12];
    if (isOver) return window.decodeOver({ head, more, buffer, from });
    const color = head[2] === 3;
    const missing = more.missing || [];
    return {
      // Of an image made of many slices: how far they are from each other, where
      // one is missing, and which pixels have nothing.
      spacing: more.spacing || null, missing,
      empty: window.emptyPixels(head[0], head[1], [...missing, ...(more.outside || [])]),
      width: head[0], height: head[1], color, signed: head[3] === 1,
      slope: head[4], intercept: head[5], inverted: head[6] === 1,
      low: head[7], high: head[8], rowMm: head[9], colMm: head[10],
      measurable: head[11] === 1, bytes: buffer.byteLength,
      unit: more.unit, sides: more.sides, regions: more.regions || [], reduced: more.reduced,
      areas: Boolean(more.areas), position: more.position || null, thickness: more.thickness || null,
      samples: color ? new Uint8Array(buffer, from) : new Uint16Array(buffer, from),
    };
  }

  // Of what the panels want, the nearest to what is seen.
  function next() {
    const wanted = panels.map((panel) => ({ panel, ...panel.next() })).filter(({ name }) => name);
    return wanted.reduce((best, one) => (best && best.away <= one.away ? best : one), null);
  }

  // A request without an answer is made again: after a while, longer each time,
  // or when the person moves.
  const RETRIES = 10, LONGEST_WAIT = 20 * 1000;
  let failures = 0;
  let retry = 0;
  let over = false;       // the person has closed the viewer

  async function get() {
    if (busy || over) return;
    busy = true;
    clearTimeout(retry);
    let wanted;
    try {
      for (wanted = next(); wanted; wanted = next()) {
        const { name } = wanted;
        wanted.panel.asks(name);
        const isOver = name.startsWith("f/");
        const answer = await fetch(isOver ? name : "i/" + name);
        keep(name, answer.ok ? decode(await answer.arrayBuffer(), isOver) : null);
        // The page may be saying that the viewer is closed.
        if (failures) window.viewerIsAlive();
        failures = 0;
        for (const panel of [...panels]) panel.arrived(name);
      }
    } catch (error) {
      if (wanted) wanted.panel.lost(wanted.name);
      if (!over) window.viewerIsAlive();
      if (failures < RETRIES) {
        retry = setTimeout(get, Math.min(1000 * 2 ** failures, LONGEST_WAIT));
        failures++;
      }
    }
    busy = false;
  }

  return {
    get,
    add: (panel) => { panels.push(panel); },
    remove(panel) {
      if (panels.includes(panel)) panels.splice(panels.indexOf(panel), 1);
    },
    has: (name) => kept.has(name),
    image: (name) => kept.get(name),
    // The most recent ones are the last to go.
    use(name, image) {
      kept.delete(name);
      kept.set(name, image);
    },
    // How many like this one fit in half of what is kept, for each panel.
    room: (image) => Math.floor(KEPT_BYTES / image.bytes / 2 / panels.length),
    // The person moves: it is worth trying again.
    hurry() { failures = 0; },
    close() {
      over = true;
      clearTimeout(retry);
    },
  };
};
