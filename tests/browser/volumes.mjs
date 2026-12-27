// What the checks of the volumes of a PET share: to draw a ball, and to read
// what the page says and draws of it.
import assert from "node:assert";
import { Page, STAGE } from "./browser.mjs";

export async function open(name, tab) {
  const page = new Page("", tab);
  await page.settle();
  await to(page, name);
  return page;
}
export async function to(page, name) {
  const option = page.series.options.find((one) => one.dataset.about?.startsWith(name) && !one.value.endsWith("-all"));
  assert(option, "no " + name);
  await page.choose(option.value);
  page.size = await page.image();
}
// From the middle of a ball to a point of its side, in pixels of the image.
export async function ball(page, [x1, y1, x2, y2], size = page.size) {
  if (page.$("volume").attributes["aria-pressed"] !== "true") page.click("volume");
  const spot = (x, y) => page.over([x / size.width, y / size.height]);
  page.drag(spot(x1, y1), spot(x2, y2));
  await page.settle();
}
export const listed = (page) => page.$("volumes-list").children.map((one) => one.children[0].textContent);
export const tags = (page) => page.$("tags").children.map((one) => one.textContent);
export const outline = (page) => page.$("outlines").children[1].attributes.d;
// The sides of the balls themselves, in pixels of the image: middle and radii.
export function sides(page, image) {
  const { box } = page, svg = page.$("balls");
  const path = svg.children[1].attributes.d ?? "";
  assert.equal(svg.classList.has("drawn"), path !== "");
  assert.equal(svg.children[0].attributes.d ?? "", path);
  const [wide, high] = [image.width / box.width, image.height / box.height];
  return [...path.matchAll(/M(\S+) (\S+)A(\S+) (\S+) 0 1 0 (\S+) (\S+?)A[^Z]+Z/g)].map((found) => {
    const [x1, y, across, down, x2] = found.slice(1).map(Number);
    return { x: ((x1 + x2) / 2 - box.left + STAGE.left) * wide, y: (y - box.top + STAGE.top) * high, across: across * wide, down: down * high };
  });
}
// The pixels inside an outline: those with an odd number of upright sides at
// their left.
export function filled(page, image) {
  const { box } = page, found = [];
  const across = (x) => (x - box.left + STAGE.left) / box.width * image.width;
  const down = (y) => (y - box.top + STAGE.top) / box.height * image.height;
  const sides = [...outline(page).matchAll(/M(\S+) (\S+)V([\d.e-]+)/g)].map(([, x, from, to]) =>
    [across(Number(x)), down(Number(from)), down(Number(to))]);
  for (let y = 0; y < image.height; y++) {
    for (let x = 0; x < image.width; x++) {
      const left = sides.filter(([at, from, to]) => at < x + 0.5 && from < y + 0.5 && to > y + 0.5);
      if (left.length % 2) found.push([y, x].join());
    }
  }
  return found;
}
export const close = (got, expected, what) => assert(Math.abs(got - expected) < 1e-3, `${what}: ${got} and not ${expected}`);
export const said = (value, digits) => value.toLocaleString("es", { minimumFractionDigits: digits, maximumFractionDigits: digits });
export const asked = (page) => page.requests.filter((route) => route.startsWith("v/"));

// Where the images of a series are, or those of one of its cuts: a corner of each
// one, how far its rows go and how far its columns, in mm of the patient.
export const places = async (page, series) => JSON.parse(new TextDecoder().decode(await (await page.fetch("p/" + series)).arrayBuffer()));
const dot = (a, b) => a.reduce((sum, one, i) => sum + one * b[i], 0);
const cross = (a, b) => [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
// That of a point of an image, in pixels of it.
export const placeOf = (plane, image, x, y) =>
  [0, 1, 2].map((i) => plane[i] + x / image.width * plane[3 + i] + y / image.height * plane[6 + i]);
// And the other way: which image a place is in, and its row and column there.
export function pixelOf(planes, image, place) {
  const far = planes.map((plane) => {
    const normal = cross(plane.slice(3, 6), plane.slice(6, 9));
    return Math.abs(dot(normal, place.map((one, i) => one - plane[i])) / Math.hypot(...normal));
  });
  const at = far.indexOf(Math.min(...far)), plane = planes[at], way = place.map((one, i) => one - plane[i]);
  const [x, y] = [plane.slice(3, 6), plane.slice(6, 9)].map((side) => dot(way, side) / dot(side, side));
  return [at, Math.floor(y * image.height), Math.floor(x * image.width)];
}
// The ball that an address asks for.
export function ballOf(route) {
  const [, series, x, y, z, radius, rule] = route.split("/");
  return { series, center: [x, y, z].map(Number), radius: Number(radius), rule };
}
export function sameBall(got, series, center, radius, what) {
  assert.equal(got.series, series, what);
  for (const [one, other] of [...got.center.map((one, i) => [one, center[i]]), [got.radius, radius]]) {
    assert(Math.abs(one - other) < 0.002, `${what}: ${JSON.stringify(got)} and not ${center} ${radius}`);
  }
}

// What the program says of the last ball that was asked for.
export async function known(page) {
  const answer = await page.fetch(asked(page).at(-1));
  return JSON.parse(new TextDecoder().decode(await answer.arrayBuffer()));
}
