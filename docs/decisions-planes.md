# Decisions: planes, fusion and what leaves the program

The rest of the decisions of the viewer are in [decisions-viewer.md](decisions-viewer.md).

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
- The slices have the large place and a button gives it to another plane (`enlarge` in
  `viewer.js`, and the grid of `viewer.css`): a body from head to feet in half the height
  of the window is two hundred pixels wide.
- Not done: planes at any angle, curved ones, and thick ones.

## A PET over a CT

- **Only by the place that the scanner gives.** Both have the same `Frame of Reference
  UID`, one in all their slices, are of the same study, and have a grid (above). Nothing
  aligns them by content nor by hand: an error of a registration looks as good as a
  right one. The page only offers it (`data-over`) if they are of one patient for sure.
- What nobody can know here is whether the body was in the same place: the CT takes
  seconds and the PET minutes of breathing. The warning is on the page while the PET is
  over, and cannot be closed.
- **Two values for each pixel** (`fusion.rs`). The one under the pointer is that of the
  nearest voxel of the PET, as it is in the file, times the factor of the SUV. The colour
  is of the eight around (trilinear), as with 5 mm voxels over 1 mm pixels the squares
  would be seen and not the lesion. The two may differ a lot at a border, and only the
  first one is written.
- The value is taken at the middle of each pixel of the CT, through the point of the
  patient (`Canvas`), and not by the ratio between the sizes of the two images: that is
  what moves everything by half a voxel. `a_spot_is_where_it_is` finds a point that
  shines within a tenth of a voxel in the three planes.
- Up to half a voxel out of the first and the last one, the PET is still there; further,
  nothing. If the nearest slice is missing there is nothing either, and one that is
  missing does not count for the colour of its neighbours.
- **No colour because there is no PET is not no colour because nothing was taken up**, and
  they look the same. So an image without any PET says it next to the scale, and why: a
  slice is missing (`gap`, which the program knows and the pixels do not say), or the PET
  does not get that far. One with a part of it has stripes over the rest. They are thin
  and blue, with the image seen between them, as it is there: those of a missing slice of
  the series itself are brown and hide all. An image with no PET at all has no stripes,
  as they would only cover it.
- The slices of the PET are taken as evenly spaced. Those of a scanner may be some
  hundredths of a millimetre away from that, and up to a tenth of a step is let through.
- Colour from black through red and yellow to white (`fusion.js`), from 0 to the high end
  of the window of the PET, which is 7 SUV if it has SUV. Under a quarter of it the colour
  fades away, for the CT to be seen where there is little. The scale is on the image.
- An area is of the image in grey, not of the PET. **A volume is of the PET**, also when it
  is drawn on the CT: the page sends the place in the patient, and the program counts the
  voxels of the PET as if it were alone. So there is one number for one ball, whatever it
  was drawn on, and the colour, which is smoothed, is never what is counted.
- What is counted is outlined over the CT with the voxels of the PET as they are, in steps:
  a pixel of the CT is inside if the nearest voxel of the PET is counted, which is the same
  rule as that of the value under the pointer.
- Not over another PET, nor over what has no grid. A gamma camera is not offered: its
  values are counts, without a unit for the scale.
- The whole PET is in memory, and in the three planes the CT too. If the two do not fit
  within the limit only one is kept, and going from one to the other takes longer.

## A view that is saved

- It is the first thing that leaves the viewer, so by itself it says nothing of the
  patient (`saver.js`): not the description, nor the date, nor "Patient 1". People write
  names in the description, so it takes a tick, which goes away with another series. The
  name of the file never has any of it, as it is seen where the image is not.
- What the pixels themselves say cannot be known here, and is said next to the button, all
  the time and not only for an ultrasound: a scan of paper may be in any series.
- The page draws it, in a canvas, from what is on the screen. The program writes no file
  and has no new address: the browser saves it as any download.
- **Only what is seen**: while the image of the number, or the PET over it, has not come,
  the button does nothing. Otherwise a picture might have the number of one slice and the
  pixels of another.
- It is as large as the image on the screen or, if there are more pixels in the file, as
  sharp as they are, up to 4096. An enlarged one has what is in sight.
- "Not for diagnosis", the window, and for a PET its scale, where there is none of it and
  the warning of the breathing are part of the picture: once sent, there is no page around
  it to say so.
- Not done: DICOM objects (SR, GSPS, secondary capture). They would go into an archive as
  if a device had made them, and would have to say whose they are.

## NIfTI

- **The signs are the risk**: with one wrong, left and right are swapped and the image
  looks as good as before. The voxels are not moved nor turned (`nifti.rs`); only the
  first two rows of the matrix change their sign, from left and back to right and front.
  The tests put a point in the patient and look for it in the file, in six ways of lying.
- dcm2niix turns the rows, so that they go from the feet or the back up. Both files are
  right, as each one has its matrix. To do the same would be one more place to go wrong,
  and the index of a voxel would not be that of `probe`.
- The matrix has the real step from one slice to the next, from the first to the last one.
  The quaternion is only written if the three axes are at right angles, as what it says
  would be another place.
- **A tilted scanner is a question and not a default** (`Unfit::Tilted`). A matrix that
  leans is right by the standard, and ITK refuses to read it: "ITK only supports
  orthonormal direction cosines". To straighten the slices makes values up. Neither is
  done in silence: `--tilt matrix` or `--tilt resample`, and the JSON says which.
  - `resample` (`nifti/upright.rs`) moves each slice only within its plane, with the two
    or four neighbours of the same slice. Between slices nothing is interpolated. Out of
    what was acquired there is the lowest value of the series, never a zero, which in a CT
    is water. A stack that would need over 16 times its pixels is refused.
  - A drift of less than what the decimals of the file can tell is not a tilt.
- **The two scales of Philips** (`volume/philips.rs`). The standard one is the rule: it is
  what other programs show, and what the rest of the program says. The private one is
  offered and never supposed, as which one is wanted depends on what for; and only if both
  have the zero at the same stored value, give or take half of one, in every slice. It is
  read in each frame of an Enhanced file too. Each slice has its own scale: dcm2niix
  takes that of one for all of them, and in a public series with several it gives other
  numbers.
- The quaternion has three of its four numbers, with 7 digits. In half a turn, which is the
  usual way of lying in a scanner seen from NIfTI, the other one comes out as up to 0.0005
  and not 0: up to some 0.1 mm at the far end of a body. That is of the format. The matrix
  does not have it.
- **A missing slice is a refusal** and not a warning. The file would be read without the
  warning, by a program that takes all slices as even. The limit is 5 % of a step, as for
  uneven spacing in `doctor`.
- The stored values and one scale if that is enough, as nothing is lost; if not, `float32`,
  which has all the digits that 16 bits can give.
- Not SUV: it depends on what somebody typed (weight, dose), and the file has no place to
  say how it was worked out.
- The description says the program and nothing else. Not the date, the series nor the
  place, that a person would not look for there.
- `nifti` does not replace a file without `--force`. It is looked at before reading the
  series, not to waste minutes, and the file is opened as a new one, so another program that
  makes it in between does not lose it either. `slice` and `mip` go on replacing theirs:
  scripts count on it, and a PNG is made again in a second.
- `nifti --all` goes on when a series cannot be saved: who exports a folder wants the rest,
  and the JSON says what is missing. A series of a single image or in colour is no failure
  of anybody, and gives 0; one with a slice missing gives 6, so that a script notices. A
  file that was already there gives 1, before all that: it is the same as with one series.
  - The names are `series-N`, that are already in the report and the page. The description
    of a series would be more useful and may have the name of the patient typed in it.
  - It says neither UIDs nor paths: that JSON is what somebody pastes to ask for help.
- `.nii.gz` has a compressor of its own (`gzip/squeeze.rs`): the standard library has none,
  and that of `png` is not offered by it. Blocks without compression would also be a right
  file, but as large as the other one, and nobody asks for that name to get that.
  - Each piece of 1 MiB is compressed alone, so that they can be done at the same time. It
    only loses what the beginning of one repeats of the one before. The pieces are the same
    with any number of threads, and so is the file.
  - Each block is written in the smallest of three ways: with repetitions, only with codes
    for each byte, or as it is. Images with noise have few repetitions, and a short one may
    take more than its bytes. Those of three bytes are not looked for: the search is simpler,
    and in eight public series the size is within two points in a hundred of that of `gzip -6`.
  - No name and no date in its header: the name may be that of a person.
  - The name of the file says which one it is. An option could be at odds with it, and then
    the programs that go by the name would not open it.
- Not done: several volumes in a file, the gradients of diffusion, segmentations.

## The elements of a file

- **What is not known is covered.** `names.rs` says of each element whether it may be seen;
  one that is not there may not. A list of what to hide would let through the first element
  that nobody thought of.
- That an element may be seen is not enough: somebody may write a name in a field that is
  for a code, and `GARCIA` looks as a code does. A text is seen if all its words are of a
  list (`words.rs`), that has no usual names of people, and it has few digits and none that
  look like a date. Of a list of values, each one apart. What it costs is that a good text
  that is not in the list is covered: a new model of a scanner, for one.
- Numbers are only seen to be numbers. One of a patient, typed as the number of a series,
  would be seen.
- UIDs may have a number of the patient or the time inside, so only those of the standard
  (`1.2.840.10008`) are seen.
- `--show-free-text` shows all, with the name. In `doctor` the same option does not, as a
  report has no use for it; who looks at the elements of a file may be looking for that.
- It reads by itself (`dump.rs`) and not through the parser, which stops at what it does not
  need: what a damaged file has before the damage is what one wants to see.
- A deflated file is read in pieces, as 3 MB of one may be 3 GB. A value over 1 MB is only
  counted, which is all that is said of those that are not a text.
- A value may have orders for the terminal in it: they are taken out, as in `doctor`.
- Not done: to say whether a file follows the standard, and to take the patient out of it.
  Both need to be complete to be of use, and there are tools for that.
