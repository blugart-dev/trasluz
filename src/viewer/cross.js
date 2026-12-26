// One series in three planes, with a cross that is the same point of the body in
// all of them: where the lines of the other two images meet.
//
// Of what is given, `panels` are the three, the first one with the slices of the
// series, and `planes` has where the images are.
window.threePlanes = function (given) {
  "use strict";
  const { panels, planes } = given;
  const [first, ...others] = panels;
  const { spot, through } = window.planeMath;

  // What the program says of a series that can be cut: the plane of its slices,
  // and for each of the others its name, how many images it has and its plane.
  const cuts = (option) => JSON.parse(option.dataset.planes || "null");

  return {
    can: (option) => cuts(option) !== null,

    // The series of the first panel, cut for the other two.
    show() {
      const [own, ...rest] = cuts(first.option);
      first.label(own);
      others.forEach((panel, i) => {
        const [value, count, name] = rest[i];
        const option = first.option.cloneNode(true);
        for (const of of ["gaps", "planes", "clips"]) delete option.dataset[of];
        option.dataset.count = count;
        option.value = value;
        panel.only(option);
        panel.label(name);
        panel.adopt(first.settings);
      });
    },

    // The cross goes to a point of one of the images, given as parts of its width
    // and its height. That image stays, and the other two go there.
    take(panel, [across, down]) {
      const plane = planes.at(panel.name || "");
      if (!plane) return;
      const point = spot(plane, across, down);
      for (const other of panels) {
        if (other === panel) continue;
        const stack = planes.of(other.series);
        if (stack && stack.length) other.follow(through(stack, point, other.at));
      }
    },
  };
};

// Which pixels of an image have nothing, from the rectangles that say it: left,
// top, right and bottom. Null if all have something.
window.emptyPixels = function (width, height, rectangles) {
  "use strict";
  if (!rectangles.length) return null;
  const empty = new Uint8Array(width * height);
  for (const [left, top, right, bottom] of rectangles) {
    for (let y = top; y < bottom; y++) empty.fill(1, y * width + left, y * width + right);
  }
  return empty;
};
