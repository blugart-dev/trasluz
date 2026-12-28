# Decisions: the viewer

The rest of the decisions are in [decisions.md](decisions.md).

Three planes, and what follows from them, are in [decisions-planes.md](decisions-planes.md).

- After a drop, the images; `trasluz doctor` still writes only the report. The
  same report is a page of the viewer with links to each series. The page of the
  images begins with the verdict of the copy and its reasons.
- The list of series (`choices.rs`). A disc has dozens of series of one image,
  that plan the others or were computed from them, and what one looks for was lost
  among them.
  - The single images of one study and patient are one entry, last. Never of
    two: whose they are matters more than a short list. One alone stays as it
    was, and so does what was more than one image: a clip, or a series that lost
    the others, where being one is the news.
  - The page has nothing new to go through them: it is a series whose image N is
    the only one of another. What suits one says nothing of the next, so each is
    seen as it was. They have no order in the body, so it begins at the first.
  - The address of a series of a group, which the report has, leads to its image.
    That of the group has a `g`, not to be taken for a series.
  - It opens at the first volume that the report recommends. Without one: series
    without order, others, derived, single images, single derived, those to plan
    and blank ones; the longest of its kind. The patients keep their order, and
    in each one the studies with something to go through are first.
- Whose the image is goes in a bar next to it, inside what fills the screen, with
  one of four colours that no verdict has. The list of series says it too, as a
  closed list does not show its groups.
- The image and everything used with it fit the window without scrolling: laptops
  with the bars of the browser and tablets. On a window wider than tall the
  controls go on the right, as height is what is missing. There the images have
  all the height of the window, whatever the controls take: these go up and down
  on their own if they do not fit, and long texts have a limit and their own
  scroll. The room for the bar is always kept, or the images would change of size
  with each tool. On a tall one the image takes the height that is left, and the
  help begins below. On a phone the page scrolls; on its side, the image stays.
- What is wrong with the chosen series is next to the list, before the tools, as
  they may be longer than the window, also in full screen. What the reasons of the
  verdict already say of that series is hidden there while they are in sight, and
  not in full screen, where they are not. Findings told for many series at once do
  not count as said: they have no numbers.
- Images are counted in one way: those that open, and of how many if not all do.
  Only the text for the clinic has the total alone, as it asks for all of them.
- Gaps (`analyze/gaps.rs`) are marked between two images, not on one. The distance
  between slices says where some are missing. A file that does not open has no
  position that can be trusted, and goes by its number if those of the series only
  go up or only go down, and if it is of a single stack; if there is no room for it
  there, it is not marked. What only the numbers of the images suggest, as those
  that the hospital discarded, is not marked either: it would point at a place
  where perhaps nothing is missing.
- The message of a gap is said on the images at both sides, and to who goes past
  it in one step, as with the slider. Not while a clip goes round: it would blink.
- Clips: images of one file without a position. In a CT, MR, PET or gamma camera
  many images in a file are slices or angles, unless the file has a speed. The
  speed is `RecommendedDisplayFrameRate`, `CineRate`, `FrameTime` or the mean of
  `FrameTimeVector`, in this order: how to show it goes before how it was taken.
  Values out of 0.1 to 1000 a second are as if they were not there. 20 a second is
  a guess and is told as one.
- A clip goes by the clock and not by the pictures of the screen: a slow computer
  misses images and does not slow the heart down. It waits for those that have not
  arrived, so the first time round may be slower. It is played only when asked,
  as movement that starts alone cannot be avoided by who is upset by it.
- A PET has a view of the whole, as one slice says little to who is not a doctor:
  the highest value along lines from front to back and from side to side. It takes
  only the maxima of each slice, one after another, so it needs no memory for the
  volume; for the same reason it does not use `render_mip`, which would load it.
  It does not turn: that would need all of it, or many more pictures. Not in a CT,
  where the bones and the table hide the rest, nor in slices that lean. White is
  the value of the hundredth part that shines the most, as the bladder would leave
  all the rest dark. The text next to it says that healthy organs shine. A click goes to
  the slice of that row, which the page has for each one; in which of its points what
  shines is cannot be told from one view, and it does not say it.
- What is measured is written on the image, next to the line: who measures looks
  there. It goes above the line, or where it fits whole, off it and off the other
  readings, and further from a finger, which would cover it. How to measure is said
  next to the buttons until there is one, and not over the image: in a small one it covered
  the letters of the sides. Why it cannot be done there is said over the image, where one looks.
- **The letters of the sides are never under another text**: without them the left may be taken for
  the right. All that is said over an image is in one grid (`#over` in `viewer.css`), where no
  text has a place of its own over another, so it does not depend on how long each one is in
  each language. It goes by the size of each image and not of the window. Where there is no
  height for everything, the texts of the corners are cut, with dots, and the letters stay at their
  edges. What is measured and the names of the balls go where the letters leave room.
- A press that does not move measures nothing, and so does a second finger. A
  measurement belongs to one image and stays there: only its points are kept, in the
  `sessionStorage` of the tab, and what they say is worked out again from the pixels.
  No value of the patient is written anywhere, and they go with the tab. The page
  says in a list all that there is, with the number that each one has on the image.
- An angle has its two values, `35° / 145°`: with two lines and no order, which of them
  is meant depends on what is measured, and one alone may be the wrong one. The angle
  is of the body and not of the picture, as pixels may not be square.
- An area counts the pixels whose middle is inside, and the deviation is that of all of
  them: as `region_statistics`, or two tools of the same program would give two
  numbers. The page works it out from the values that it already has.
  - Of one slice, and it says it next to the maximum: the SUVmax of a report is of the
    whole lesion.
  - Not in an image that is reduced, as its pixels are means and the highest one would
    be too low; nor in the view of a whole PET, which is not a slice.
  - In an ultrasound, only if the rectangle around it has no other scale inside, not
    even in a corner. In a radiograph, values without size, as with distances.
- A volume of a PET (`voi.rs`) is worked out by the program and not by the page, which has
  one slice at a time. There is no standard of how to do it, so each choice is told:
  - **A ball and a threshold**, as it is what the guidelines ask for and what can be
    checked: the same ball and the same rule give the same number to anybody. 41 % is that
    of the EANM for tumours, and is only what the page starts with.
  - A voxel is counted whole if its middle is inside, as in an area. In the edges that is
    too much in some and too little in others, and it is what makes the volume be a number of
    voxels, which can be counted by hand.
  - All that reaches the threshold counts, also if it is apart. To take only the part with
    the highest value would leave out a piece of a lesion with a dead middle, without a word;
    now the number of parts is told, and they are outlined.
  - **The SUVpeak goes with the counted voxels and not only with the highest one**, as in
    PERCIST: the ball of 1 ml with the most uptake may be around another. Its middle is that
    of a voxel, as with finer steps the values would have to be interpolated. It has the
    part of each voxel that is inside: exact along the rows, and by 40 × 40 lines in the other
    two directions. With whole voxels, of which only a few dozen fit, it would jump.
  - It takes what is around the threshold too. A mean of only what was counted would be higher,
    and higher still with a higher threshold: a peak that says the threshold is no peak.
  - With a slice missing inside, or a piece out of what was scanned, there is no number: it
    would be of a smaller ball. The SUVpeak is missed on its own, if only its ball goes out.
  - "It may go on outside" is told if a voxel next to a counted one, out of the ball, would
    also be counted. Without it, a ball that is too small gives a small volume that looks right.
  - SUV and places have the same conditions as anywhere else in the page (`Unit::Suv`,
    `usable_grid`). If they are not met the button is off, and says why.
  - **The ball is drawn wherever it goes through an image, whatever its numbers are**, and
    also if there are none. A first version outlined only what was counted: in a real PET it
    was in slices that were not on the screen, and there were numbers of nothing that could
    be seen. The page works it out from the places of the images, without waiting for the
    program. It is dashed and of another colour, as in a small ball both lines nearly touch.
  - In three planes the cross goes to the highest value after drawing it, as that is where
    something is counted. Not if a person does anything before the answer comes. With one
    image there is no cross, and changing the slice that somebody has just drawn on would be
    a surprise: there it is a button.
  - A ball is a place of the patient and a radius, in mm, and not a pixel of the image where
    it was drawn: it can be moved along any plane, and its middle may be between two slices.
  - It is taken by its middle or by its side, which is nothing new to learn, and only with the
    tool on: without it dragging goes through the images. From a slice that does not go
    through its middle it moves along that slice, and its side there is where the hand
    leaves it. The cross does not go after it, as who moves it is looking at that place.
  - The threshold is one for all until somebody wants another for one of them. Then the list
    for all says that they are not alike: with one of the two there, some number would be
    read with the wrong threshold.
  - Only the middle, the radius and the rule of each one are kept, in the `sessionStorage` of
    the tab.
- The place of a slice is its distance to the origin along the line across it, with the
  letters of where that is: the same in slices that lean, where the `z` of the corner
  says little. In an animal, a sign and no letters. The thickness is `SliceThickness`
  as it is, which is not the distance between slices.
- Two series side by side (`link.js`). The danger is to take two people for one, or two
  places for the same, so nothing is guessed.
  - Two patients are not shown together, and the second image is not even asked for.
    `patients.rs` already says who may be who: if nothing is against it the page warns
    all the time, next to the images; if something is, or there were too many people to
    compare them, it refuses. A series that mixes people is always refused. To refuse
    one person written in two ways is a nuisance; the other mistake is not.
  - They move together by themselves only with the same `FrameOfReferenceUID` **in one
    study**. The same UID in two studies is not trusted: the person got up in between.
    The UID says which copy it is, so the page has numbers.
  - The slices have to be parallel within 5 degrees: some machines write nearly the same
    direction with other decimals, and a head leans that much between two series. More
    than that is another cut of the body. Up to 30 degrees a person may pair them.
  - Each slice goes with the nearest to its middle. Further than half a step and half a
    millimetre, the page says how far it is, as there is no slice of that place.
  - By hand, from two slices that a person chose, the same millimetres towards the same
    side of the body. Another series, and it is forgotten. The page says it is by hand
    and which slices. No alignment by the content of the images: it would be wrong at
    times without anybody seeing it.
  - The line where one goes through the other needs the same point too. It is drawn only
    as far as both images reach, and not with less than 10 degrees between them, where
    it would move a lot for nothing. It has another colour than what is measured, and
    dashes.
  - If the answer with the places does not come, each one moves alone.
  - A millimetre is as long in both (`match.js`), and it is so from the beginning: each one
    as large as it fitted made a lesion larger by the field of the scanner, with nothing
    to see it by. The scale is the one with which both fit whole, so the smaller field
    leaves black around. Zoom is then one for the two; if not, the first turn of the
    wheel would undo it.
  - Enlarged, they have the same point of the body in the middle if the scanner tells both
    from one. If not, one moves as many millimetres as the other, from where each was:
    who puts them one next to the other by hand keeps it. Slices in other directions only
    share the size.
  - What cannot be measured has no known size: it is said, and each one fits alone. Without
    the same scale, the page has how much larger one is, in the colour of a warning.
  - The same window is not the default, as each series has its own, and it is not offered
    between two units: 0 to 7 SUV next to 0 to 26,000 Bq/ml says nothing by eye. Values
    without unit, as those of an MR, are only comparable with those of the same series.
  - One series may be on both sides: two windows of the same slice are of use.
  - Images are still read one at a time. With 512 x 512 slices the two take 5 ms, and
    4 ms if they are asked for at once. What was slow is two series in one file each,
    which pushed each other out of memory: the last two files are kept, up to 128 MiB
    each, and a larger one alone.
- Zoom is a size and a place of the picture, never a change of its pixels. Points
  are measured from where the browser says that the picture is, so the scale is
  the same at any zoom, and a line stays on its two points. A pointer that leaves
  the frame measures to its edge, not to a place nobody sees. It goes up to 8
  times, or to 4 points of the screen for each one of the image.
- The wheel alone always changes the image, also when it is enlarged: with Ctrl it
  is the zoom, as in maps. Dragging moves an enlarged image, as there it is what a
  hand expects. Shift and the arrows do it without a mouse, and while measuring.
  After choosing a series or moving a slider with the mouse, the keys are for the
  images again; with the keyboard they stay where they were. The page takes for itself the gestures on the image; outside it,
  those of the browser make the whole page larger.
- A page in the browser and not a window of its own: no dependencies, and the
  same on the three systems. It is served and not written in a file because a
  study does not fit in one, and because nothing may be left on the disc.
- Listens on `127.0.0.1` only, on a port that the system chooses. So a phone
  cannot reach it: opening it to the network would send images of a patient
  unencrypted. The page does fit a small screen and works with touch.
- Three doors for a request, in this order: a well-formed `GET` head, a `Host`
  that is exactly the address (another web page can make its own name point to
  `127.0.0.1`, but not change this), and a secret of 128 bits from the random
  numbers of the system (`BCryptGenRandom` or `/dev/urandom`), compared in
  constant time. Without random numbers there is no viewer, only the report.
- The browser is started with a private file next to the report that leads to
  the address, and not with the address: on a computer with several users, the
  others can see what a program is started with. The file is deleted at the end;
  if the window is closed before, it stays, and leads nowhere. There is no
  cookie in exchange for the secret: `127.0.0.1` shares them between ports, so
  any other local server the browser visits would get it.
- Answers say not to be stored, framed, guessed, or read from other origins.
  The policy of the page allows nothing from outside and no script inside the
  page. The one of the report is that of its file, which has its script inside.
- `127.0.0.1` shares cookies between ports: the heads of requests may be as
  long as 32 KiB because of those of other programs. The viewer has none.
- One connection, one request, one thread, 32 at most. When it is full, the
  oldest one that has not said the secret goes out, but not before having been
  listened to for 50 ms (a busy computer takes a while to begin): another
  program of this computer could otherwise fill it and keep the page out until
  the viewer ended for lack of news. Images are read and
  decoded one at a time, and at most two wait to be sent. Answers are written
  in pieces of 64 KiB: Windows takes a larger one whole into its own memory.
- The program ends when the page says so or stops talking: it says something
  every 20 seconds, hidden pages once a minute, and three minutes without news
  are the end. Time asleep does not count. Only requests with the secret keep
  it open. There is no message when a page closes, as going to the report
  looks the same.
- Files are read again when their image is asked for, and only shown if they are
  the same bytes that were checked: with another disc in the drive, files with
  the same names would be of another study, or person. If not, the image cannot
  be read.
- A deflated file of many frames is inflated once, whole, and kept in memory
  while its images are looked at, up to 512 MiB: from the start each time, the
  last frame took as long as all of them.
- What is sent is the stored values with their scale, and the page applies the
  window: brightness and contrast change without asking again.
- Measuring needs the slices to have a position and to form a stack, or to be
  only one, and to be of a scanner that reconstructs planes in the patient.
  `PixelSpacing` in a radiograph may be that of the detector, larger than
  the body by an unknown amount. When in doubt, it cannot be measured.
- An ultrasound is measured in its regions (`0018,6011`) of tissue whose two axes are
  in centimetres. A line has to stay in the region where it began: beyond it, there is no
  number. It used to stop at the edge, and gave that of a line that nobody drew, with
  an end that depended on how fast the hand went. Where two overlap with
  different scales, it cannot be known which one is seen, and there is none. If a
  region goes out of the image, none is used: a public file of 320 x 240 has one that
  ends at 595, as it was made smaller and its calibration was not. It would measure
  half of what there is, which is worse than nothing.
- While measuring, a drag is never a change of image, also where it cannot be
  measured: it was, and in a clip one lost the frame that was looked for.
- Descriptions and dates are free text that may say who somebody is. The viewer is
  the images, which say more, and goes nowhere: it shows them. The report is made to
  be sent, and the JSON and MCP go to other programs: they do not have them. The
  `Album` that takes them to the viewer is not part of the report.
- The sides of the patient come from `ImageOrientationPatient`, and without a
  position, from `PatientOrientation`. A part under ten degrees is not said: almost
  every scan leans a little. Nothing is supposed: without them there are no letters,
  nor for quadrupeds (`0010,2210`), where they mean something else.
- HU only in a CT whose files say how to get them, and whose `RescaleType`, if it is
  there, is `HU`. If one slice does not, none has a unit.
- SUV (`analyze/units.rs`) is `value * weight / dose at the time of reference`. It
  follows the recommendations of the QIBA for the general case, and refuses all that
  they solve by guessing.
  - `Units` is `BQML`, corrected with `ATTN` and `DECY`, one radiopharmaceutical, its
    dose, half-life and hour, and the weight, within what is possible. A dose in MBq,
    as some write it, is out of it. `GML` is already SUV, if its type is by weight.
  - `DecayCorrection` `START` is to the beginning of the series, if no image is from
    before it: programs that make a series again write another hour there. `ADMIN` is
    to the injection. `NONE` has none.
  - `DecayFactor` must be the one of those hours, within 1 %. In more than half of
    the slices, and not in all: in a public GE study those where two places of the
    bed meet have the hour of one and the factor of the other.
  - The same factor in the whole series, or none. Values of different doses under
    one scale would be compared by eye.
  - Philips writes counts (`CNTS`) and two private scales: to SUV (`7053,1000`) and
    to Bq/ml (`7053,1009`). The first is used only if the second one, with the dose,
    the hours and the weight of the public fields, gives the same within 2 %, in
    every slice. Neither is documented by who writes them in a way that can be
    trusted alone. `DecayFactor` is not looked at there: in the public study it is 1
    in every slice, which its own hours deny, and the scales are not made with it.
    In that study both ways are at most 0.52 % apart.
  - **Without it, the page says which datum it is** (`NoUptake`, `viewer/uptake.rs`): the
    first one that stops the sum, in words and by its keyword, with the values that do
    not fit. That "some datum" was not right could not be put right by anybody. Only
    numbers, hours and short codes of the file go in it.
- PET opens from 0 to 7 SUV, a usual window, where the liver is grey and a lesion
  that shines is not lost in white. Without SUV, white is 7 times the mean of the
  body, which is about 1 by definition, but not over the thousandth part that shines
  the most. With the window that its files ask for, a seventh of what is seen of a
  public GE study was all white.
- The value under the pointer is that of the file, not the one of the screen. Of a
  reduced image it is a mean, and has a `≈`.
- A value has two decimals at most, or none if the file only has whole ones, and one more
  for a mean. Under 0.1, without a known unit, it has as many as its first three figures
  need: with two, all of a map of diffusion in mm²/s was "0 ± 0", also in the saved
  picture. It is never finer than a hundredth of a step of the file, or what is lost in a
  sum of values around zero would look like a mean.
- Pixels are drawn with their proportion in every image, also in the previews of
  the report: from `PixelSpacing`, `ImagerPixelSpacing` or `PixelAspectRatio`,
  in that order. Without a position it is only a proportion, and nothing can be
  measured. One of over 100 to 1 is ignored.
- The same window for all the slices of a stack: if each had its own, the
  brightness would jump. It is the middle one of those of five slices, dark and
  light ends apart, as one slice may ask for something odd. One each for loose
  images. The windows of a CT are not offered for colour images: they have no
  densities.
- While an image is on its way, the previous one is dimmed: it is not the one
  of the number. If it does not arrive, it is asked for again after 1, 2, 4, 8,
  16 and then 20 seconds, ten times, and at once if the person moves.
- The page keeps the place in each series in the `sessionStorage` of its tab, to
  find it when coming back from the report. Nothing else is kept.
- The page is tested by Node with a small imitation of a browser, in
  `tests/browser`: no dependencies, and the runners of the CI have it.
  It does not test how the page looks: where the texts are is made up there. Buttons without effect are `aria-disabled`
  and not `disabled`: some browsers send the keys of a disabled one nowhere.
