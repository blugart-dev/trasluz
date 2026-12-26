# Decisions: planes, fusion and what leaves the viewer

The rest of the decisions of the viewer are in [decisions.md](decisions.md#viewer).

## Three planes

- **No value is made up.** A cut across the slices (`cuts.rs`) has one row for each
  slice, with the values of the files as they are stored, and the browser stretches it
  to its size in the body. Without tilt it is the same numbers in another order. `slice
  --plane`, which makes a picture to be looked at and interpolates between slices, is
  another thing: here the value under the pointer, the areas and the window are those of
  the files.
- The planes are those of the slices and the two straight across them, and not those of
  the patient: in slices that lean, a plane of the patient would need values between
  others. They have the name of the nearest one of the patient, and the letters of the
  sides say how much they lean (`HP`).
- With the scanner tilted, each slice is moved by whole pixels, so it may be half a
  pixel (a quarter of a millimetre in a head) off. Taking the mean of two neighbours
  would put it in its place and would blur it, and its values would be of nobody.
- They are seen as is usual: the head up, the left of the patient on the right, and from
  the side, the back on the right. The slices themselves stay as the files have them.
- **Where a slice is missing there are stripes** (`missing`), with no value under the
  pointer, and an area does not count it. The same for one that does not open. Where the
  tilted scanner did not get (`outside`) there is nothing.
- It is offered (`analyze/grid.rs`) only if every slice has its place without a doubt: a
  stack of CT, MR, PET or gamma camera, with one point of reference, 8 slices or more,
  all at a whole number of steps, none more than a tenth of a step from its place, and
  with one in ten missing at most. If not, the page says so. A series of several moments
  or kinds is already several stacks, one for each.
- Measuring across the slices is allowed, because a professional knows what it is worth
  if it is told: the distance between slices is written on the image all the time.
- One scale for a whole cut: if the slices have different ones, as in many PET, the cut
  has its own, with 65535 steps between its lowest and its highest value. The error is
  half a step at most.
- **Memory.** All the slices are in memory, 2 bytes for each value: 70 MB in 133 slices
  of 512 x 512, and 1000 of them 500 MB. From 500 MB on the page says it. Over the limit
  of the decoder (2 GiB, or what `TRASLUZ_DECODE_MEMORY_MB` says) it is not offered. The
  program does not know how much memory there is: if there is none, there is no picture,
  and the program goes on. When the page leaves the three planes it says so (`rest`) and
  the memory is given back. Up to four files are read at once.
- The digest of each file is compared when the series is read, as for any image. After
  that the cuts come from memory: if the disc is changed, what is seen is still what was
  checked. Read again, it says that it cannot.
- **The cross** is where the lines of the other two images meet. It is not kept apart: it
  is always the images that are on the screen, so it cannot be in one place and the
  images in another. The image that is touched stays and the other two go to the nearest
  slice, also from a band of stripes.
- In three planes, dragging takes the cross and does not go through the images nor move
  an enlarged one: that is done with the wheel, and with the middle button or two
  fingers.
- The window and the tool are one for the three, as they are one series. Zoom is of each
  one.
- Not done: planes at any angle, curved ones, and thick ones.
