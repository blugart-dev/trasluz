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
export const close = (got, expected, what) => assert(Math.abs(got - expected) < 1e-3, `${what}: ${got} and not ${expected}`);
export const said = (value, digits) => value.toLocaleString("es", { minimumFractionDigits: digits, maximumFractionDigits: digits });
export const asked = (page) => page.requests.filter((route) => route.startsWith("v/"));

// What the program says of the last ball that was asked for.
export async function known(page) {
  const answer = await page.fetch(asked(page).at(-1));
  return JSON.parse(new TextDecoder().decode(await answer.arrayBuffer()));
}
