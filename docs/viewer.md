# The viewer

What it does when a copy is dropped on it, and all that the page of the images has.
**Trasluz is not a medical device: not for diagnosis, treatment or any medical decision.**

## Check a disc, folder or ZIP without a terminal

Drop it on the icon of `trasluz.exe`. The program opens every image, saves a
report and shows the images in the browser, with the report one click away. If
no image opens, or there is nothing in them, it opens the report. If there are no
studies, it says what to give it instead, and saves nothing. A double click
on the icon explains this and waits for something to be dropped on the window.
There, Enter with nothing explains it again, and a second time in a row closes it.

- The report goes to the user's own folder, never to the disc or folder being
  checked: `%LOCALAPPDATA%\trasluz` on Windows,
  `~/Library/Application Support/trasluz` on macOS, `$XDG_DATA_HOME/trasluz` or
  `~/.local/share/trasluz` on Linux, in a folder named in the language of the
  report (`reports`, `informes`, `rapports`…). It contains images of the patient.
- Nothing is changed in the copy and nothing is sent over the internet.
- The window says how good the copy is and up to three reasons; whose the images
  are goes first. It stays open while the images are being looked at, or until
  Enter is pressed, so errors can be read. `NO_COLOR` leaves it without colours.
- Texts are in the language of the system, if it is one of [those there
  are](cli.md#languages), or else in English.
- `TRASLUZ_NO_BROWSER=1` only saves the report. `TRASLUZ_NO_BROWSER=address`
  shows the images too, but leaves it to you to open the address it writes.

## The images

The page shows every image that opens, series by series: with the wheel, the
arrow keys, the slider, or a finger. It changes brightness and contrast, with
ready-made ones for CT (soft tissue, lungs, mediastinum, bones, brain, liver). **It is not a
medical device, and the images it shows are not enough for a diagnosis.**

- At the top, how good the copy is and why. If it is not clear whose the images
  are, that is always there, whatever else is wrong.
- It opens at the series with most to see: one to go through before a single image,
  and what came from the machine before what was computed from it or only served to
  plan. The studies with such a series go first in the list.
- The single images of a study, if there are two or more, are one entry of the list,
  to go through them like the slices of a series. Above each one is which series it
  is, and the links of the report lead to it. Brightness, zoom and distances do not
  pass from one to the next, as they are different images.
- If the copy may have images of more than one person, the series are grouped as
  "Patient 1 · Study 1", "Patient 2 · Study 2"…, and the one of the image is
  always next to it, with a colour. It never says who they are. If it cannot
  tell whether two are the same person, it says that too ("Patient 2 (may be the
  same person as patient 1)"). It only knows what the files say: two people with
  the same name and nothing else that differs look like one.
- Where slices are missing, or do not open, the slider has an orange mark, and the
  image says what is missing there when one gets to that point or goes past it.
  A file that does not open is placed by its number, if the numbers of the series
  follow its order; if not, only the list of problems tells of it.
- Clips have a button to play and pause, which is also the space bar, and a speed
  from a quarter to twice. They go as fast as the file says; if it does not say
  it, at 20 images a second, and the page tells so. Going to another image by hand
  pauses them. A clip is a file with several images and no positions, of
  ultrasound, angiography and others; in CT, MR, PET and nuclear medicine, only if
  it has a speed.
- PET with 10 slices or more, taken across the body, has a view of all of them at
  once, from the front and from the side: the highest value along each line. A click on
  it goes to the slice at that height. It
  cannot be measured, as things at different depths are together.
- Above the image, the description of the series and the date of the study, as the
  files say them. **People write names there at times**: they are only in this page,
  not in the report, nor in what `doctor --json` and the MCP server give.
- At the edges of the image, towards where the patient is: `R` right, `L` left, `A`
  front, `P` back, `H` head and `F` feet. With two letters or three if it leans more
  than ten degrees, the main one first. There are none if the file does not say it,
  or if it is of an animal on four legs.
- The width and the level of the window are numbers that can be typed. The right
  button of the mouse changes them too: to the sides the width, up and down the
  level. There is a button to see white as black.
- In a corner, the value under the pointer: `HU` in a CT that says its scale,
  `SUVbw` or `Bq/ml` in a PET, and in the others the value of the file, without unit. One
  under 0.1, as in a map of diffusion in mm²/s, has its first three figures: 0.000888. In
  HU and SUV the decimals are always the same.
- PET opens from 0 to 7 SUV. **SUV** (by body weight) is only computed if the files
  leave no doubt: in Bq/ml, corrected for attenuation and decay to the start of the
  series or to the injection, with one dose, its hour, its half-life and the weight,
  and times that fit together. In the counts of Philips (`CNTS`), only if its private
  scale to SUV and the one worked out from the dose agree within 2 %. If not, it is
  not shown, and the page says why: which datum is missing, or which ones do not fit, by
  their names in the standard (`PatientWeight`, `DecayFactor`…) and with their values. It
  is as right as the dose, the hours and the weight that somebody typed.
- Zoom: the `+` and `−` buttons or keys, the wheel with Ctrl (or ⌘), two fingers,
  or a double click; `0` or its button shows the whole image again. A large
  image is moved by dragging it or with Shift and the arrow keys; while measuring,
  with the keys, the middle button or two fingers. The wheel alone, the arrow keys
  alone and the slider always change the image. The zoom stays from one image to the next, to compare the same place.
- Full screen, where the browser has it (not on an iPhone).
- Measuring in millimetres is only offered for slices of CT, MR, PET and
  nuclear medicine that say where they are in the patient, and in the parts of an
  ultrasound that are of the body and say their scale. Not for radiographs,
  mammograms, angiography, scout views, derived images or slices
  that do not fit together: their scale is missing, or is not the one inside
  the body. Nor for an ultrasound that was made smaller after it was calibrated,
  if it can be told: its parts go out of the image. A measurement begins and ends in one
  part: beyond it, or through another one, the line has no number, the page says why, and
  nothing stays. While measuring, dragging never changes the image.
- Distances, and angles between two lines, of which both values are given (35° and
  145°). They are approximate, the same at any zoom, and written next to the line.
- Areas: an ellipse or a rectangle has the mean, the deviation (of all its pixels, not
  of a sample), the lowest and the highest value, the size and how many pixels there
  are, as the MCP tool `region_statistics` gives them: a pixel is inside if its middle
  is. **They are of one slice**: the highest SUV there is not that of the lesion, which
  goes on in others and has the next tool. In a radiograph there are values and no size,
  and in a colour image a size and no values. Not where the image is shown reduced (over
  4096 pixels), nor in the view of a whole PET.
- **PET volume**: a ball, dragged from the middle of the spot outwards, with its radius
  written next to it meanwhile. A dashed violet line shows it in every slice and plane that
  it crosses, whatever is counted. A solid green one goes around what is counted of it: all
  the ball, or what reaches a part of its highest SUV (41 % unless another one is written)
  or an SUV.
  - With the tool on, dragging the middle of a ball moves it along the image, and dragging
    its side makes it larger or smaller, in any slice or plane that it crosses. To begin
    another one there, begin it a little further away and move it.
  - **Count in all** is for all of them, to compare them, and for the next ones. Each one may
    then have its own threshold next to its numbers, and the first list says that they are
    not alike.
  - In three planes the cross goes to its SUVmax by itself after drawing it (not after moving
    it), unless another thing is done before the numbers come. In one plane the slice stays,
    as somebody is looking at it. A button of each ball goes to its highest value at any
    time.
  - It also works **on a CT or an MR with the PET over it**. The numbers are of the PET, with
    its own voxels, and are the same as on the PET alone: the ball is a place of the patient.
    What is drawn on one is seen on the other. The CT gives no number.
  - **Volume** (ml): of the voxels that are counted, whole, if their middle is in the ball.
    With a threshold it is the **MTV**. Voxels that reach it and are apart from the rest
    are counted too, and the page says in how many parts it all is.
  - **SUVmax** and **SUVmean** of those voxels, and **TLG** (g), which is SUVmean × MTV.
  - **SUVpeak**: the highest mean of a ball of 1 ml (12.4 mm across) with its middle in the
    middle of one of the counted voxels. It has everything around it, counted or not, and a
    voxel that is only partly inside counts by that part. So next to something brighter it
    can be more than the SUVmax, and then the page says so. Programs differ in all of
    this: compare a SUVpeak only with others worked out in the same way.
  - If what is counted reaches the edge of the ball and goes on outside, the page says so.
    **What shines in the ball is counted, healthy or not**: a bladder too.
  - Only in a PET with SUV and with all its slices at the same distance. There is no number
    if the ball goes out of the images or a slice is missing inside, nor a SUVpeak if its
    ball would, or if there are so many voxels (some litres) that it would take too long.
    A ball has two million voxels at the most: 9 litres with those of 1.65 mm.
  - `trasluz pet-volume` and the tool `pet_volume` of the MCP server give the same numbers
    for the same ball.
- Each image keeps all that was measured on it, with a list to delete one or all. It is
  still there after going to another image or to the report, and is lost when the tab
  is closed. Nothing is written in the copy.
- **Save this view** makes a PNG of what is seen of the image in use: its zoom, what was
  measured, the letters of the sides, the plane, the window, the PET over it, and "Not for
  diagnosis". It does not say whose it is: the description of the series and the date are
  written only if a box is ticked, once for each series, and never go in the name of the
  file (`trasluz-1-cor-34.png`: series, plane and image). **A name written inside the
  image itself, as in many ultrasounds, stays there**: look at it before sending it. The
  browser saves it where it saves downloads. It is not a DICOM object.
- At the bottom right of a slice, where it is and how thick. `H 123.5 mm` is 123.5 mm
  towards the head from the point that the scanner took as its origin, straight across
  the slice. That point means nothing in the body: it is of use to compare slices of
  the same study.
- Two series side by side, or one above the other on a narrow screen, with **Compare two
  series**. Each one has its measurements, its window written on it, and whose it is and
  from when next to it. The tools and the keys are those of the one with a border: the
  last that was touched.
  - **A millimetre is as long in both**, or a lesion would look larger only because the
    scanner took a smaller field. They are enlarged together, around the same point of the
    body if both are told from one, and if not by as many millimetres each. With the
    button **Same scale** each one goes alone, and the page says all the time how much
    larger one is. It cannot be if one of them cannot be measured, and it says so.
  - **Same window** puts the width and the level of one in the other, and keeps them so. It
    is off to begin with, and is only there if both have the same unit (HU, SUV, Bq/ml) or
    are the same series. If not, the page says that their greys cannot be compared.
  - **Two different people are not shown side by side**, nor a series that mixes several,
    nor two that could not be compared. If it is not certain that both are of the same
    person, the page says so all the time. It only knows what the files say.
  - Two series of one study move together if the scanner gives the position of both from
    the same point and their slices are parallel, give or take 5 degrees. Each slice goes
    with the nearest one of the other, and the page says if it is not of the same place.
    **If the patient moved in between, it does not know it.**
  - In any other case each one moves alone. A person can find the same place in both and
    pair them by hand: from there they advance the same millimetres, and the page says
    all the time that it was done by hand. It never works out by itself where one goes
    over the other, and does not adjust for a patient who breathed, turned or grew.
  - Between slices in different directions, of the same study and point, a dashed line
    shows where the one of the other image goes through.
- **Three planes** of one series, for the slices of CT, MR, PET and nuclear medicine: its
  slices and two cuts across them, axial, coronal and sagittal. Clicking or dragging on
  any of them takes the cross to a point, and the other two go there. Window, value under
  the pointer, measurements and areas work in all of them. The slices have the large
  place, and a button gives it to the plane in use.
  - Nothing is made up between two slices: each row of a cut is a slice of the files, and
    the distance between them is always written on it. A detail or a measurement across
    the slices is no finer than that.
  - Where a slice is missing there is a band of stripes. If more than one in ten is
    missing, or they are not at even distances, there are no three planes.
  - The whole series is in memory meanwhile: about 70 MB for 133 slices of 512 x 512, and
    500 MB for 1000.
- **A PET in colour over a CT** or an MR, in one image or in the three planes, with how
  much colour there is and the value that is white, and its scale always in sight.
  - Only of the same study and with the same point of reference: where the scanner says
    that both are. Nothing is moved to make them fit. **Breathing moves the diaphragm
    between the two**, so a lesion of the liver may be seen in the lung; and a patient who
    moved is not noticed. The page says so all the time.
  - Under the pointer there are the two values: that of the CT and that of the PET, which
    is the one of its nearest voxel, as in the file. The colour is smooth between voxels,
    and it is not to be read as a number.
  - Where the PET did not get, or a slice of it is missing, there is no colour, and the
    page says which of the two it is: it is not that nothing was taken up there. If only
    a part of the image is without PET, that part has blue stripes. The same goes in the
    view that is saved.
  - An area is of the image in grey, and a PET volume is of the PET.
- It is a small web server inside the program that only this computer can
  reach (`127.0.0.1`): a phone cannot open it. Its address has a secret, new
  each time, and requests with another `Host` are refused, so other web pages
  cannot read the images. It loads nothing from the internet, and writes only
  a small file next to the report that takes the browser to the address, which
  it deletes when it ends. If the window is closed before that, the file stays
  there, one for each time; its address no longer leads anywhere.
- It only shows the files it has checked. If the disc is changed for another
  one, it says that the images cannot be read.
- Whoever has the address can see the images while they are open. It stays in
  the history of the browser, but is of no use later. Browser extensions that
  may read any page can read this one, and so can other programs of the same
  user.
- It ends with its button, about three minutes after the page is closed, or
  after half an hour without touching it. Closing the window ends it at once.
- Images larger than 4096 pixels on a side are shown reduced, by whole pixels.
