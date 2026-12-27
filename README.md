# Trasluz

**Trasluz: check your medical images.**

> **NOT A MEDICAL DEVICE.** This software is a small engineering exercise for
> research and educational use only. It is not cleared, approved, certified, or
> validated for clinical use, diagnosis, treatment, or any medical decision.
> Do not use it for patient care. Output can be wrong, incomplete, or
> misleading, especially for data outside the supported scope below.

Trasluz is a small Rust medical-volume engine: a DICOM Part 10 parser,
geometry-aware series assembly (including enhanced multi-frame functional
groups, Siemens mosaic unpacking, and multi-volume splitting), CPU
axial/coronal/sagittal reslicing and MIP, window/level display, voxel probing,
deterministic 8-bit grayscale/RGB PNG output, color image viewing (RGB, YBR,
PALETTE COLOR), a study health check (`trasluz doctor`) for folders, DICOMDIR
media and ZIP copies, a list of the elements of a file, NIfTI-1 export, and a
read-only MCP stdio server. It is both a library
crate (`trasluz`) and a command-line binary (`trasluz`).

No DICOM or imaging crates are used. The only dependencies are `png`, `serde`,
and `serde_json`. Tests generate synthetic DICOM bytes at run time; no clinical
or patient data is included.

## Download and use it

For anyone with a disc, a folder or a ZIP of medical images. There is nothing to
install.

1. Download the file for your computer from the
   [releases](https://github.com/blugart-dev/voxel-core/releases) page:
   `windows-x64.exe`, `macos-arm64.zip` (Macs with an Apple chip) or
   `linux-x64.tar.gz`. On a Mac or on Linux, open it to get the program.
2. **Windows:** drop the disc, folder or ZIP on the icon of the program.
   **Mac:** double-click the program, drop the folder on the window that opens,
   and press Enter. **Linux:** in a terminal, `./trasluz` and the folder.
3. The images open in your browser, with a report on whether the copy is good.
   Nothing leaves your computer.

**Your computer will warn you.** The program is not signed, as that costs money
every year, so Windows and macOS cannot tell who made it. Only go on if you
downloaded it from the page above:

- **Windows** says "Windows protected your PC": choose *More info* and then *Run
  anyway*. With Smart App Control on, Windows does not let it open.
- **macOS** says it cannot check the program: close the message, open *System
  Settings → Privacy & Security*, and choose *Open Anyway* near the end.
- To make sure that the download is the right one, compare it with its `.sha256`
  file: `certutil -hashfile FILE SHA256` on Windows, `shasum -a 256 FILE` on the
  others.

**It is not a medical device.** It does not say anything about your health, and
the images it shows are not enough for a diagnosis: ask your doctor.

It speaks the language of your computer if it is one of six: English, Spanish,
French, German, Portuguese or Italian. The last four are in **beta**: no native
speaker has reviewed them, and they may have mistakes.

## Build and test

Offline, using the dependencies already fetched:

```text
cargo build --offline
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
```

The binary is `target/debug/trasluz` after `cargo build --offline`.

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
  are](#languages), or else in English.
- `TRASLUZ_NO_BROWSER=1` only saves the report. `TRASLUZ_NO_BROWSER=address`
  shows the images too, but leaves it to you to open the address it writes.

### The images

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

## Languages

| `--lang` | | |
| --- | --- | --- |
| `en` | English | |
| `es` | Spanish | |
| `fr` | French | **beta** |
| `de` | German | **beta** |
| `pt` | Portuguese (Brazil) | **beta** |
| `it` | Italian | **beta** |

**Beta** means that no native speaker has reviewed the texts. If one is odd or
unclear, trust the English or the Spanish one, and please report it.

- The report, the messages and errors of the program and `trasluz help` are in
  these languages, with their plurals and number formats. The one of the
  system is chosen: the display language of Windows; `LC_ALL`, `LC_MESSAGES`
  or `LANG` elsewhere, and on macOS without them, the preferred languages. If
  there is no match, English. `--lang` goes before that, anywhere in the
  command.
- The same in every language: names of commands and options, JSON keys and
  codes (`verdict_code`, `severity`, `code`, `kind_code`…), and everything the
  MCP server says, except a report asked for in another language. The texts
  inside the JSON of `doctor` do change: programs should read the codes, or
  give `--lang`.
- Also in English everywhere: the exact technical reason why a file cannot be
  read, and the warnings of a series (after a translated label), as they are
  in the JSON.

## CLI contract

```text
trasluz series <dir>
trasluz slice <dir> --series UID --plane axial|coronal|sagittal --index N --window C,W --out f.png
trasluz mip <dir> --series UID --plane P --window C,W --out f.png
trasluz probe <dir> --series UID --voxel x,y,z
trasluz pet-volume <dir> --series UID --voxel x,y,z | --point x,y,z --radius MM [--percent N | --suv N]
trasluz nifti <dir> --series UID --out f.nii[.gz] [--tilt resample|matrix] [--scale philips] [--force]
trasluz nifti <dir> --all --out <folder> [--as nii.gz|nii] [--tilt ...] [--scale ...] [--force]
trasluz tags <file> [--show-free-text]
trasluz <folder, disc or ZIP>
trasluz doctor <folder, disc or ZIP> [--out report.html] [--json-out report.json] [--show-free-text]
trasluz mcp <root-dir> [--max-size N] [--max-volume-mb N] [--max-cache-mb N] [--show-free-text]
trasluz help
```

All accept `--lang en|es|fr|de|pt|it` ([languages](#languages)).

Flags may be given in any order after `<dir>`, as `--flag value` or
`--flag=value`. Missing, duplicate, unknown, or invalid options are errors.
What could not be done exits with 1, a diagnostic on stderr and no partial JSON, PNG or
NIfTI. `slice`, `mip` and `nifti` do not create missing parent directories for `--out`.
`slice` and `mip` replace a file that is there; `nifti` only does with `--force`.

| Exit code | |
| --- | --- |
| `0` | done; for `doctor`, the verdict is `ok` or `notice` |
| `1` | it could not be done: wrong options, or something that cannot be read; `nifti --all`: some file was already there or could not be written |
| `2` | `doctor`: `problem` |
| `3` | `doctor`: `unusable` |
| `4` | `doctor`: `unchecked` |
| `5` | `doctor`: `no_studies`; `series`: no series can be listed; `nifti --all`: none was saved |
| `6` | `doctor`: `ok` or `notice`, but some series has slices that do not make a whole volume; `nifti --all`: some series was not saved, other than those that are no volume by their nature |

With several copies it is the worst one (see `doctor`). With 2 to 6 the JSON and the
report are written as always, and so is that of `nifti --all` when it is 1 for a file. Dropping a copy on the
program ends with 0 whatever it has: it is for people.

`series`, `slice`, `mip`, `probe`, `pet-volume` and `nifti` read folders. A ZIP has to be unpacked first,
or checked whole with `doctor`.

### `trasluz series <dir>`

Writes compact JSON (one line, trailing newline):

```json
{"series":[{"uid":"...","modality":"CT","rows":512,"cols":512,"slices":100,"spacing_mm":[2.0,0.7,0.7],"warnings":[],"series_id":"series-1"}],"skipped":[]}
```

- Scans `<dir>` and the folders inside, and groups images by `SeriesInstanceUID`
  wherever they are, as `doctor` and the viewer do. Series are listed in ascending
  UID order; the files of `skipped` have their path from `<dir>`. `spacing_mm` is `[z, y, x]`: nominal
  slice spacing, row spacing, column spacing. Nominal z spacing uses a
  consistent positive `SpacingBetweenSlices` hint, otherwise the median actual
  gap; true slice positions are always used for geometry.
- Nothing is silently dropped. `skipped` is always present:
  - File-level entries `{"file":"name","reason":"..."}` cover non-DICOM files,
    unreadable files, malformed/truncated DICOM, non-image DICOM objects
    (`DICOMDIR`, structured reports, etc.), invalid palette LUTs, unsupported
 transfer syntaxes, invalid JPEG/JPEG-LS/JPEG Lossless/JPEG 2000 streams, unsupported
    photometric interpretations, Modality LUT Sequence, oversized files,
    deflated files over the limits, links, and folders that cannot be read.
  - Series-level entries `{"uid":"...","reason":"..."}` cover parsed series
    refused during assembly (irregular offsets that do not fit one gantry-tilt
    shear, differing duplicate slices, inconsistent geometry/modality, legacy
    multi-frame without per-frame positions, etc.).
  - Unreadable files prevent any parsed series from that directory being
    presented as complete. A skipped malformed file whose UID can be recovered
    and matches parsed images makes that whole series skipped as incomplete;
    non-image objects sharing the UID do not poison the image series.
- If a source series contains several volumes (multi-echo, diffusion,
  dynamic/phase passes, mixed orientations, different image sizes, enhanced
  dimensions), it is split into separately selectable volumes. Each gets a
  stable derived UID `<original-uid>#<16-hex-hash>` and an optional
  `description`. A single-volume series keeps its original UID and omits
  `description`. Selecting the original UID of a split series reports the
  derived UIDs.
- Splitting is geometry-first: unique positions with one consistent orientation
  stay one volume regardless of slice-varying attributes. Exact duplicate
  slices (identical pixels, however they are compressed, full 3-D position within
  0.01 mm, orientation, geometry, and, unless they have the same
  `SOPInstanceUID`, acquisition/temporal identity including `InstanceNumber`,
  `AcquisitionNumber`/`AcquisitionTime`, `ContentTime`, temporal fields, and
  echo/diffusion/inversion descriptors) are dropped with a warning. Differing
  pixels at the same position are never merged; true duplicates are refused.
  Dynamic pass assignment never reorders by `AcquisitionTime`/`ContentTime`
  (out-of-order or midnight-crossing times cannot swap slices between passes);
  those fields only distinguish duplicate identity.
- `series` validates metadata and payload structure without reconstructing
  pixels. Full entropy decoding errors surface lazily when `slice`/`mip`/
  `probe` decode the needed frames.
- Missing slices and non-uniform spacing are reported in `warnings` with real
  slice positions preserved (gaps are not compressed). Gaps within 5 % of the
  nominal one only "vary slightly", as for `doctor`.
- A CT that does not say `RescaleSlope` and `RescaleIntercept`, or has another in
  some slices, has a warning: its values may not be Hounsfield units. Invalid or conflicting
  spacing hints are ignored with a warning. A series tilted more than 0.5
  degrees from patient axes gets a tilt warning; a linear in-plane shear
  (gantry tilt) gets a signed tilt/shear warning. So does an MR of Philips whose private
  scale gives other values than the one of the standard (see `nifti`).
- Images of two people are never put together, though they have one
  `SeriesInstanceUID`, whichever folders they are in. That series goes to `skipped`
  with its reason, and `slice`, `mip`, `probe`, `pet-volume` and `nifti` refuse it. People are told
  apart as `doctor` does it. If it only may be so, or the images are of two studies or
  have different points of reference (`FrameOfReferenceUID`), the volume is made and
  has a warning, also in `probe`.
- A nonexistent/non-directory `<dir>` is an error. An empty or all-unusable
  readable directory gives `"series":[]`, appropriate `skipped` and exit code 5.
- The UIDs are the real ones. `doctor` replaces them, as they may hold a number of
  the patient: with `--show-free-text` it writes the same ones as `series`.
- `series_id` is the one that `doctor` gives to the same series of the same folder,
  in the JSON, the report and the viewer: what they have in common without showing a
  UID. To know it the whole check is run. It is not there if it cannot be told for
  sure which one it is. It is of the folder as it is now: with other files the
  numbers may be others.
- Non-image objects and single-volume/split details follow the rules above;
  real hospital folders with junk files still expose good series.

### `trasluz slice ...` and `trasluz mip ...`

Write an 8-bit grayscale PNG for grayscale series, or an 8-bit RGB PNG for
color series, to `--out`; nothing is written to stdout on success. Volume
warnings (missing slices, tilt, lossy compression, burned-in text, no
geometry, etc.) go to stderr, one per line, after the word for "warning". For color images,
`slice` renders RGB frames without windowing (the required `--window` value is
validated but ignored) and `mip` is refused as a gray-only operation.

- Each native volume axis (columns, rows, slices) is assigned one-to-one to the
  closest patient axis by maximum total absolute dot product; near/exact
  45-degree ties use the lexicographically first assignment (columns→X,
  rows→Y, slices→Z).
- `axial`/`coronal`/`sagittal` select the volume plane whose normal is assigned
  to patient Z/Y/X. Planes stay on native volume axes (no patient-space
  rotation interpolation) with radiological screen orientation: axial patient
  right on left/anterior top; coronal right on left/superior top; sagittal
  anterior left/superior top.
- Canonical index 0 is the minimum patient coordinate along the plane normal:
  axial most inferior (`min Z`), coronal most anterior (`min Y`), sagittal most
  patient-right (`min X`); indices increase superior/posterior/patient-left.
  The index range is the selected normal axis length; out-of-range errors state
  the inclusive maximum.
- `--window C,W` maps linear: `low=C-W/2`, `high=C+W/2`, values `<=low` to 0,
  `>=high` to 255, otherwise `round((v-low)/W*255)`. `MONOCHROME1` is inverted
  after windowing. MIP takes the maximum rescaled value along each ray, then
  windows it.
- Output pixels are square at the smallest positive nominal spacing among
  `[z,y,x]`, covering the physical voxel footprint, with clamped trilinear
  interpolation in native volume coordinates. Gantry-tilted volumes keep
  native axial slices untouched; coronal/sagittal/MIP views are shear-corrected
  by in-plane interpolation in a virtual unsheared grid, with outside-data
  masked as background rather than extrapolated.
- PNG output has no ancillary metadata and is deterministic for the same input
  and dependency version. Render dimensions are capped at 16,384 per side and
  33,554,432 pixels total.

### `trasluz probe ...`

Writes JSON `{"value":115.0,"patient_mm":[10.5,20.75,7.0]}`.

- `--voxel x,y,z` uses zero-based integer indices (x column, y row, z ordered
  slice). `value` is raw sample × that slice's `RescaleSlope` +
  `RescaleIntercept` (with `-0.0` normalized to `0.0`). `patient_mm` is LPS mm
  relative to the first sorted slice's position using actual slice positions;
  for a tilted stack it includes that slice's true in-plane drift.
- For color images, probe returns the RGB channel values instead of a scalar:
  the JSON includes `channels`/`channel_values`/`rgb`/`values` (and `value`)
  as `[r,g,b]`, plus `photometric_interpretation`, `geometry_available`, and
  `voxel`. `patient_mm` is present only when the color series has DICOM
  geometry; geometry-less color series are never presented as measurable
  volumes. MIP, region statistics, volume extrema, line profiles, and scalar
  probing are refused for color images with a clear gray-only reason.

### `trasluz pet-volume ...`

Measures a ball of a PET through all its slices, and writes JSON (here in several lines):

```json
{"unit":"SUVbw","center_mm":[2.34375,2.34375,-531.42999267578],"radius_mm":15.0,
 "counted_from_suv":1.0692011992730566,"voxels":111,"volume_ml":7.975414966310023,
 "suv_max":2.607807803105016,"suv_mean":1.460823129814504,"suv_peak":2.146447685811882,
 "tlg_g":11.650670652654444,
 "max":{"voxel":{"x":66,"y":65,"z":133},"patient_mm":[11.71875,7.03125,-531.3899917602495]},
 "parts":1,"goes_on_outside":true,"warnings":[]}
```

- **They are the numbers of the viewer** for the same ball: one part of the program works
  them out for both, and [the viewer](#the-images) says how. They are written without rounding.
- The middle is a voxel, as those of `probe` (`--voxel`), or a place of the patient in LPS mm
  (`--point`), which need not be the middle of a voxel. `--radius` is in mm, up to 1000.
  Numbers have a point for their decimals in every language.
- All the ball is counted, or what reaches a part of its highest SUV (`--percent 41`) or an
  SUV (`--suv 2.5`). `counted_from_suv` is that threshold, or `null`.
- `max.voxel` may be given to `probe`, whose value is that of the file, not in SUV. Its
  `patient_mm` may be some hundredths of a millimetre from that of `probe`: here the slices
  are taken as evenly spaced.
- `suv_peak` is `null` if its ball goes out of the images or needs a slice that is missing,
  or if there are too many voxels. It may be more than `suv_max`: it takes in what is next to
  the ball.
- `goes_on_outside` says that what is counted reaches the edge of the ball and goes on: the
  volume could be larger. **What shines in the ball is counted, healthy or not.**
- Without a number there is no JSON, and it exits with 1 and says why: the ball goes out of
  the images, a slice is missing inside, nothing reaches the threshold, or the series is not a
  PET whose files leave no doubt of its SUV.
- **It checks the whole folder each time**, as the viewer does before it opens: give it one
  with little more than the study. Not for a diagnosis nor to decide a treatment.

### `trasluz nifti ...`

Saves a grayscale series as one NIfTI-1 file for the programs of neuroimaging (`.nii`, or
`.nii.gz` to have it compressed: the name in `--out` says which), and writes to stdout what it has: `size`, `spacing_mm`,
`datatype`, `scl_slope`, `scl_inter`, `values`, `affine`, `straight`, `gantry_tilt_deg` if
it was tilted, `resampled`, `fill_value` if it was, `largest_error_mm` and `warnings`.

- **A file that is already there is not replaced**: it exits with 1, says so and does not
  touch it. `--force` replaces it. It takes no value.
- **Place.** The voxels are in the order of `probe` (column, row, slice) and `affine`
  takes them to millimetres towards the right, the front and the head, as NIfTI wants.
  DICOM, and `probe`, count towards the left and the back: x and y have the other sign.
- **Values.** The stored ones, with the `RescaleSlope` and `RescaleIntercept` of the
  files as the scale. If each slice has its own, as in many PET, they are worked out as
  `float32`. So a CT is in HU and a PET in Bq/ml or counts, not in SUV.
- **An MR of Philips has two scales.** The one of the standard, `RescaleSlope` and
  `RescaleIntercept`, gives the values of the console, and is the one used here and in the
  rest of the program. The private one, `(2005,100E)` and `(2005,100D)`, gives those that
  the maker calls floating point: (stored value − `(2005,100D)`) / `(2005,100E)`. If they
  differ a warning says so. `--scale philips` saves the second ones, with `"values":"philips"`,
  and is refused if some slice does not have them or its two scales do not agree on
  where zero is. Each slice goes with its own scale.
- **With a tilted scanner it is refused** until it is said what to do, as no file of this
  kind has the slices as they were and opens everywhere:
  - `--tilt resample` moves each slice within its plane until they are one on top of
    another. Its values are interpolated between neighbours of the same slice, as
    `float32`, the image grows to hold them all, and where nothing was acquired there is
    `fill_value`, which is the lowest one.
  - `--tilt matrix` leaves the voxels as they were and only the matrix (`sform`) leans.
    There is no quaternion (`qform_code` 0), which cannot say it: `"straight":false`.
    **ITK does not open it**, nor do the programs that read with it; others may show it leaning.
- NIfTI has one distance for all slices. If one is missing, or is more than 5 % of a step
  from its place, the series is refused: nothing is made up to fill it.
  `largest_error_mm` is how far the worst one is from where the matrix puts it.
- One volume for each file: each moment, echo or direction of diffusion is a series of
  its own in `trasluz series`. There are no `.bval` and `.bvec`.
- `.nii.gz` has the same file inside, byte for byte, and takes about half of the room (from
  a tenth to three quarters in public series), little more than with `gzip -6`. The same
  images always give the same file: it says neither its name nor the date.
- The file has nothing of the patient in its header. **But from a scan of a head the face
  can be rebuilt**, and a name written in the pixels stays there.
- The places and values have been compared with a reader written apart, not with those of
  dcm2niix, which turns the rows the other way: the same point has another index there.

#### `trasluz nifti <dir> --all --out <folder>`

Saves every series of the folder that can be a NIfTI file, one after another, as
`series-1.nii.gz`, `series-2.nii.gz`... in `<folder>`, which is made if it is not there (not
those before it). `--as nii` saves them without compressing. `--tilt`, `--scale` and
`--force` are for all of them. `--series` cannot be given too.

The names have the number that the check, `trasluz series` and the viewer give to each
series, and nothing of the patient, of the files or of their folders; `other-1`... is one
that the check does not have. **The number is that of this folder as it is now**: with more
studies in it, `series-3` may be another one. Files that were saved before stay, unless
`--force` replaces those of the same name.

```json
{"saved":[{"series_id":"series-1","file":"series-1.nii.gz","size":[512,512,90],"...":"..."}],
 "refused":[{"series_id":"series-2","code":"uneven","message":"..."}],
 "skipped_files":0}
```

- Each one of `saved` has the same as when it is saved alone, and the file is the same byte
  for byte. While it goes on, the names of those that are done go to stderr.
- `code` of `refused` is the same in every language: `no_volume` (a single image, colour,
  ultrasound...), `uneven` (a slice is missing or out of place), `too_large`, `tilted` (it
  waits for `--tilt`), `no_philips_scale`, `already_there`, `cannot_write`, `several_people`
  and `unusable` (its files do not make a series, or cannot be read). `message` is in the
  language of `--lang`.
- `skipped_files` counts the files that are of no image. `doctor` says which ones.
- Neither UIDs nor what the files say are in the JSON or in stderr.

### `trasluz tags <file>`

Lists the elements of one DICOM file, compressed or not, in their order, with those of its
sequences further in:

```text
(0008,0060) CS Modality: CT
(0008,1140) SQ ReferencedImageSequence:
  1.
    (0008,1155) UI ReferencedSOPInstanceUID: <covered>
(0010,0010) PN PatientName: <covered>
(0028,0010) US Rows: 512
(7FE0,0010) OW PixelData: <524288 bytes>
```

- What may say who, when or where is `<covered>`, and so is **all that is not known not to**:
  private elements, those that the program has no name for, free text, dates, UIDs that
  are not of the standard, and any other text with a word that is not of a list of those
  of the standard and of the scanners (so the model of an unknown one is covered too).
  How many there are goes to stderr.
- A number is seen as it is where a number goes, such as in `SeriesNumber`.
- `--show-free-text` shows all of it, **with the name of the patient**, unlike in `doctor`.
- Of binary values, only their size. Long texts and lists are cut, with their length.
- Of a damaged file, what is before the damage, and exit code 1.
- It says what is there, and not whether it follows the standard: that is for a validator.
  It does not take the patient out of a file.

### `trasluz doctor <folder, disc or ZIP>...`

Checks a received copy: opens and decodes every image of a folder (scanned
recursively, links not followed), a disc, its `DICOMDIR` or a ZIP, and says in
plain words what is inside and what is wrong.

Writes compact JSON to stdout, or to `--json-out FILE`, and a self-contained
HTML report to `--out`, or to the user's folder described above, whose path is
then printed on stderr. Without studies, only `--out` writes it. When stdout is a terminal a short summary is printed
instead of the JSON. Progress goes to stderr. Failures exit with 1, write no
JSON, and are explained in one sentence in the chosen language.

- `--json` without a file after it writes the JSON to stdout, also on a terminal, and
  saves no report unless there is an `--out`.
- `--no-thumbnails` leaves the previews out of the JSON and of the page: they are
  images of the patient, and most of the length.

With several copies, or with `--csv FILE`, it checks them one after another:

```text
trasluz doctor D:\ copies/a copies/b.zip --csv checks.csv --json-out checks.jsonl
```

- One line of JSON for each copy, as soon as it is checked: `copy`, which is its place
  in the command from 1, and the same as with one, without previews. If it could not
  be checked, `copy` and `error`, with a `code` that is the same in every language and
  a `message`. Paths are not in it, as a folder may be called as a person.
- The table has `copy`, `path` (**as it was written, with the names it has**, and a `'`
  after each semicolon, so that a spreadsheet does not take the rest for a formula),
  `verdict`, `exit_code`, `studies`, `series`, `usable_series`, `images`,
  `open_images`, `defects`, `notices` (findings of each kind, wherever they are) and
  `error`. It is UTF-8, with commas, as RFC 4180 says.
- The exit code is that of the worst copy. From worse to better: `3`, `1`, `2`, `5`,
  `4`, `6` and `0`. So a `1` says that some path could not be checked and that none of
  the others is unusable. At the end stderr has how many there are of each. One that
  cannot be checked does not stop the others.
- There is no page of each one: `--out` is for one copy.

Every finding has a severity, and the verdict (`verdict_code`) follows from the
worst one:

| `severity` | Meaning | Examples |
| --- | --- | --- |
| `defect` | the copy is bad | truncated, corrupt or blank images; files that say they are images and have none inside; damaged files of other kinds, such as reports; images that open but lost a part (zeros where there was data); slices missing between others; files the `DICOMDIR` names that are absent; more than one patient |
| `notice` | worth knowing | lossy compression; a format Trasluz cannot read; patient data that may be of one person or of two; images that do not form one ordered series; a CT that does not say how to get Hounsfield units, or not the same way in every slice; slices with different points of reference; only files that are not images; images missing from the `DICOMDIR` |
| `info` | normal | identical duplicates, also if one is compressed or has its positions rounded; tilted scanner; reports among the images; blank slices at the ends |

| `verdict_code` | Exit code | |
| --- | --- | --- |
| `ok` | 0 or 6 | no problems found in what can be checked |
| `notice` | 0 or 6 | usable, with notices only |
| `problem` | 2 | usable, with defects |
| `unusable` | 3 | nothing opens, or all that opens is blank, because the copy is bad |
| `unchecked` | 4 | nothing opens, but the reason may be Trasluz and not the copy; or there are only segmentations, doses, plans or reports, which it does not check |
| `no_studies` | 5 | nothing here looks like a study; the report says only that, and what to give instead |

The console, the report and the viewer use the same colours, always with a
symbol: green ✔ for `ok`, blue i for `notice`, amber ! for `problem` and
`unchecked`, and red ✖ only for what cannot be used (`unusable`).

- An image that opens may still not be intact: DICOM has no checksum. The
  check looks for the gaps of zeros that interrupted copies and bad discs
  leave, and for black bands across a slice whose neighbours have content there, and the report says next to the verdict what it cannot see: gaps
  where the image was black anyway, and data replaced by other data.
- `role_code` says what each series is for: `primary_volume`, `localizer`,
  `derived`, `single_image`, `color`, `separate_images`, `unordered`, `blank`
  (its images open and have nothing in them) or `unusable` (they do not open).
- `volume_code` says whether its slices make a volume, which is what `series` and `nifti`
  want: `complete`; `incomplete` (some slice is missing, does not open or lost a part);
  `nonstandard` (they do here, but break the standard, and the other commands refuse
  them); `failed` (they are slices and do not make one); or `not_expected` (images that
  are none by their nature, as those of an ultrasound). **`usable` is another thing**: that
  they can be looked at. With `incomplete`, `nonstandard` or `failed` in some series the
  exit code is 6, if the verdict would give 0. `summary.series_without_volume_count` has
  how many there are.
- `request_text`, the message to ask for another copy, is empty unless there is
  a defect. It has blanks for the name and date, and no patient data.
- A file that says it is an image and has neither pixels nor anything that describes
  one (`no_image_inside`) is not called damaged: it may be whole, but the image is
  not there. If it describes an image and has no pixels, ends in zeros or is cut, it
  is damaged. An index of a disc with another name is not an image either.
- A damaged image that does not say its series is told apart, with those words.
  Which file it is goes in the technical details and, in the JSON, in `file_issues`.
- Files without extension, or listed in the `DICOMDIR`, that are empty, cut,
  zeroed or unrecognizable count as damaged images. Viewers, manuals, licences
  and system files do not count against the copy, and system folders such as
  `System Volume Information` or `.fseventsd` are not opened.
- Radiographs and other images without a position in the patient are healthy.
  In CT, MR, PET and NM a missing position is a notice.
- Slice gaps within 5 % of the nominal one are even. Missing slices at either
  end of a series cannot be noticed. One whose file is in the copy and does not
  open is not missing: it is counted once, as damaged.
- Patients are compared by name, ID and birth date, ignoring case, accents and
  word order. What only fills a place ("Anonymous", `19000101`) does not count.
  Values are never written, only which fields differ.
- Two people are a defect (`multiple_patients`). A doubt is a notice
  (`identity_unclear`): the same name and birth date with two IDs, only the
  birth date in common, or several studies that do not say whose they are. One
  person with a number in each hospital gets it too, as nothing in the files
  tells them from two people.
- If there is more than one, or may be, `patients` lists them (`number`,
  `kind_code` and `label`) and each series has the number of its own in `patient`.
  `kind_code` is `patient`, `not_stated` for images that do not say whose they
  are, or `several` for a series that mixes people. With one patient, neither key
  is there.
- What the console shows is without control characters and marks that change the
  order of the text, which a copy could use to give it orders. In the JSON written
  to stdout they are escapes (`\u009b`), which mean the same to a program.
- What is said of a series has its number in the report and the viewer. The text
  to ask for another copy does not: the clinic has other numbers.
- ZIP: stored and DEFLATE entries, ZIP64 included, are read from disk one at a
  time and checked against their CRC. Password-protected, split and other
  methods are explained. Nothing is extracted. A ZIP inside the copy is pointed
  out, not checked.

The HTML has the verdict, what is wrong, what to do (only when something is
wrong), how to see the images (here first, and with other programs for 3D or for
what Trasluz cannot show), and one section per study with the most useful series
first and the rest folded. After the third study, each one says what it is and has
its series behind "See the 4 series". Previews come from the middle slice, or
another if that one shows nothing. It is not a medical device and gives no
medical interpretation; the JSON always says that completeness is unknown.

By default the report omits descriptions, file names, paths, raw DICOMDIR
references, UIDs (which may contain a patient number; the JSON has replacements
and says so in `uids_replaced`), invalid modalities and raw parser details.
Modality codes and allow-listed body parts remain visible (body parts are shown
with plain-language names). The name, ID and birth date fields are never
emitted, even with `--show-free-text` (aliases `--expose-free-text`, `--allow-free-text`,
`--include-free-text`, `--free-text`, `--show-real-text`,
`--show-private-text`, `--show-paths`), which shows the other free text,
paths and UIDs as they are: these may repeat the name. Thumbnails are rendered from pixels and may contain burned-in text.

## MCP server (AI agents)

`trasluz mcp <root-dir> [--max-size N] [--max-volume-mb N] [--max-cache-mb N] [--show-free-text]`
runs a headless, read-only Model Context Protocol server over stdio using
newline-delimited JSON-RPC 2.0. It uses `serde_json` only, no network, and no
extra crates. `TRASLUZ_MCP_MAX_VOLUME_MB` and `TRASLUZ_MCP_MAX_CACHE_MB` set budget
defaults.

Supported methods: `initialize` (versions `2025-11-25`, `2025-06-18`,
`2025-03-26`, `2024-11-05`), `notifications/initialized`, `ping`, `tools/list`,
and `tools/call`. Protocol and tool errors are returned without terminating the
server.

### Privacy and directory handling

Default MCP responses emit **no string taken from DICOM file contents or the
file system**, except an allow-list: valid DICOM UIDs, valid DICOM modality
codes, and fixed enumerated/numeric attributes (dimensions, spacing, b-values,
diffusion gradient components, allow-listed standard BodyPartExamined terms
such as `CSPINE`, `LSPINE`, `TSPINE`, `HEADNECK`, `BRAIN`, `CHEST`, `HEART`,
`LIVER`, `SPINE`, `KNEE`, and the rest of the standard list; window/preset/
source names, planes, shapes, patient directions, fixed formulas, and numeric
values). Specifically:

- Study, series, and split `description` fields are omitted by default.
- A UID is emitted as-is only when it has DICOM UID syntax (non-empty digits
  and dots, at most 64 characters); a modality is emitted as-is only when it is
  a known DICOM modality code. Otherwise a stable per-run hash-based
  replacement is emitted: UID replacements use valid numeric UID syntax and
  modality replacements use a known modality code form. Every tool accepts the
  UID replacements as `series_uid` (including for skipped-series selection
  errors); replacements are stable for the server run.
- File names are omitted from skipped entries, warnings, and errors.
- Folder names and host paths never appear in default responses, including
  errors, warnings, and skipped entries.
- Skipped entries in default mode carry a fixed safe reason category (and UID
  when applicable, sanitized by the same rule), not the raw parser message.
- The parser does not expose PatientName, PatientID, PatientBirthDate, or
  AccessionNumber as response fields or identifiers; they are not emitted even
  when the flag below is on.
- Images can still contain burned-in pixel text (see warning below).

Folders are identified by opaque ids of the form `dir-<16 hex>`: a salted hash
of the root-relative folder path (including the root) using a random
per-server-run salt. Ids are stable within one server run, change on the next run (so a
guessed folder name cannot be confirmed), and are not portable across runs. The
default `directory` fields in `list_series`/`list_studies` responses are these
ids, and **every tool accepts them as `directory`**. Explicit relative paths
provided by the caller are also accepted. Path confinement is enforced on
every use, including cached ids: absolute paths, `..`, NUL bytes, and symbolic
links/reparse points (including a junction created at a cached folder path
after it was listed) are rejected; resolution must stay under `<root-dir>`.

Recursive discovery (`list_series` with `recursive=true`, and `list_studies`
which is recursive by default) groups and assembles series **per folder**.
Each listing entry therefore corresponds to one folder whose `directory` id
opens with the same slice count it announced; a series split across folders is
reported as separate per-folder entries instead of an unopenable combined
count. Such a per-folder partial volume carries a warning that the series is
split across multiple folders (also included in render metadata and in
probe/region/extrema/line results when warnings are non-empty). Images of two
people in one folder are never one volume: the series is skipped, with its
reason. When it is not certain that they are of one person, study and point of
reference, the warning is there also without `detail`. Truncated,
malformed, or unreadable files only affect assembly of series in their own
folder, so a bad file in one folder never hides the same series in another
folder that opens cleanly. Discovery does not follow links; `list_series` is
flat by default.

> **Privacy warning — what the agent sees goes to the model provider.**
> Returned images are renderings of DICOM pixels and **may contain burned-in
> patient text, names, dates, or other identifiers**. Results go to the model
> provider; use only public studies or studies properly de-identified for that
> provider's policies (including burned-in text), unless the model runs locally
> on a trusted machine.
>
> **`--show-free-text` disables the default allow-list filter** (aliases:
> `--expose-free-text`, `--allow-free-text`, `--include-free-text`,
> `--free-text`, `--show-real-text`, `--show-private-text`, `--show-paths`).
> It exposes real DICOM descriptions, split descriptions, file names, folder
> paths, raw UIDs/modality values, and raw skipped/error/warning details as-is,
> **with no name/identifier rewriting or redaction**. Descriptions, paths, file
> names, invalid UID/modality values, and malformed field details may contain
> patient identifiers or other sensitive text. Only enable it when returning
> such text is permitted.

### Tools

All tools accept optional `directory` (opaque folder id or explicit relative
path, default `.`). Selected-series tools (`slice`/`mip`/`probe`/render/probe/
region/extrema/line/PET volume) load the folder they are given (flat). Scanning checks the
132-byte Part 10 preamble first and bounds files at 512 MiB before reading the
rest.

| Tool | Arguments | Result |
|---|---|---|
| `list_series` | `directory?`, `recursive?`, `limit?`/`page_size?`, `offset?`/`page?`, `detail?` | Compact JSON `{directory, series:[...], total, offset, limit, has_more, next_offset, skipped_count}`. Series entries include `uid,directory,modality,rows,cols,slices,spacing_mm,warnings`, allow-listed `body_part`, `study_uid`, `b_value`/`diffusion_b_value`, `diffusion_gradient_orientation`/`diffusion_gradient`; descriptions are omitted unless `--show-free-text`. `detail=true` adds `skipped`. Metadata only; never decodes pixels |
| `list_studies` | `directory?`, `recursive?` (default true), `limit?` (default 50), `offset?`/`page?`, `page_size?`, `detail?` | Paginated JSON grouped by `study_uid` with allow-listed `body_part` and `series` entries carrying `uid`, `directory`, `modality`, dimensions/spacing, b-value/gradient. Descriptions are omitted unless `--show-free-text`; default skips from the same safe policy. `detail=true` adds warnings and skipped entries |
| `doctor` | `directory?` (folder or relative `.zip` path/opaque directory id, default `.`), `lang?` (`en` default, or `es`, `fr`, `de`, `pt`, `it`), `include_thumbnails?`, `include_html?` (both `false` by default) | Same check and JSON schema as `trasluz doctor`, without previews unless `include_thumbnails`. With `include_html`, also `html_report` (the self-contained HTML string, over 30,000 characters). Decodes every image. If the input cannot be checked, the error says why, in English and without paths. Uses the same privacy allow-list and never emits patient identity values |
| `render_slice` | `directory?`, `series_uid`, `plane` (`axial`/`coronal`/`sagittal`), `index`, `window?`, `max_size?`, `crop?`, `zoom?`, `detail?` | Grayscale or RGB PNG `image` content plus compact JSON text (`detail=true` for verbose mapping/formulas). Color renders set `color=true`, `measurable=false`, `photometric_interpretation`, and `geometry_available`; geometry-less color series are viewable slice by slice on the axial plane only |
| `render_mip` | `directory?`, `series_uid`, `plane`, `window?`, `max_size?`, `crop?`, `zoom?`, `detail?` | Grayscale PNG `image` content plus compact JSON text (`index` is `null`); refused for color images as a gray-only operation |
| `probe_voxel` | `directory?`, `series_uid`, native `x`,`y`,`z` **or** rendered-image `x`/`y` (or `column`/`row`) with render reference (`plane`,`index`,`size`, optional `max_size`/`crop`/`zoom`), `detail?` | JSON `{value, patient_mm, voxel:{x,y,z}, voxel_xyz:[x,y,z]}` in rescaled units/LPS mm (plus `warnings` when non-empty); image coordinates map through render geometry to nearest native voxel. Color probes return RGB channel arrays (`channels`, aliases, and `value`) and report `patient_mm` only when geometry exists |
| `region_statistics` | `directory?`, `series_uid`, native `slice` **or** rendered-image `plane`,`index`,`size`, `shape` (`rectangle`/`circle`), rectangle `x,y,width,height` (or `x0,y0,x1,y1`), circle `center_x,center_y` + `radius` or `radius_mm`, `detail?` | JSON with `min`, `max`, `mean`, population `standard_deviation`/`std_dev`, `count`, `area_mm2`, `pixel_spacing_mm`, mapped `voxel` region (plus `warnings` when non-empty). Circles leaving slice/image bounds are rejected, never clipped |
| `volume_extrema` | `directory?`, `series_uid`, optional `box` (`{x0,y0,z0,x1,y1,z1}` exclusive, `{x,y,z,width,height,depth}`, array, or comma string), `detail?` | JSON `{min:{value,voxel,patient_mm}, max:{...}, count, box}` (plus `warnings` when non-empty) |
| `line_profile` | `directory?`, `series_uid`, `start`/`end` (voxel `{x,y,z}`, `[x,y,z]`, `{patient_mm:[...]}`, or string) or `start_mm`/`end_mm`, optional `step_mm?` or `samples?`, `detail?` | JSON with endpoints, `length_mm`, `step_mm`, and `samples:[{distance_mm, patient_mm, voxel, value}]` sampled in patient millimetres (plus `warnings` when non-empty). Out-of-volume points on any axis are rejected, not clamped |
| `pet_volume` | `directory?`, `series_uid`, `x`,`y`,`z` (voxel, as in `probe_voxel`) **or** `center_mm` (`[x,y,z]`, LPS), `radius_mm`, `threshold_percent?` or `threshold_suv?`, `detail?` | The JSON of [`trasluz pet-volume`](#trasluz-pet-volume-), always with `warnings`: the numbers of the viewer for a ball of a PET. The error says why there are none. The first call for a folder checks all of it, with the folders inside it; the check is kept until a file changes. If those have more slices of the series it is refused, as the other tools do not see them |

`region_statistics`, `volume_extrema`, and `line_profile` are gray-only and
refuse color series with a clear reason. `list_series`/`list_studies` entries
for color series include `color`, `photometric_interpretation`,
`measurable:false`, `geometry_available`, and the burned-in-text warning;
geometry-less color series report `spacing_mm:[0,0,0]` rather than invented
physical spacing.

Render JSON text (compact by default) includes `plane`, `index`, `width`,
`height`, `size`, `mm_per_pixel`, `window` (`center`, `width`, `source` =
`explicit`/`preset`/`modality_default`/`auto`, plus `name`/`preset`/`modality`
as applicable), `screen_edges` with patient direction and DICOM code, volume
`warnings`, and `image_mapping` (`column_axis`/`row_axis`/`normal_axis`,
directions, `origin_voxel`, voxel/axis/patient steps, `origin_patient_mm`,
`pixel_axis_spacing_mm`, `voxel_affine_exact`, `normal_projection`,
`fixed_normal_voxel_index`). `detail=true` adds `slice_positions_mm`,
`pixel_center_convention`, formulas, screen edge codes, patient directions,
and (for tilted volumes) `slice_origins_mm`; gantry-tilted mapping also reports
`gantry_tilt_deg`, `shear_slope_mm_per_mm`, `shear_corrected`,
`slice_drift_mm`, and `background_outside_data`. For image pixel `(col,row)`
(integer coordinates are pixel centers): `voxel = origin_voxel +
col*column_step_voxel + row*row_step_voxel` when `voxel_affine_exact`; otherwise
use `origin_axis_mm`, axis steps, and `slice_positions_mm` (for shear-corrected
views, apply each slice's `slice_drift_mm` as documented in the formula fields).
Optional `crop` and `zoom` describe the returned grid in `image_mapping` and
`mm_per_pixel`.

Window presets are CT Hounsfield presets (case-insensitive; `soft_tissue`/
`soft tissue` accepted): `lung` -600/1500, `soft-tissue` 40/400, `bone`
400/1800, `brain` 40/80. They are rejected for non-CT modalities; explicit
`C,W` works for every modality. With no window, CT defaults to `soft-tissue`
(`modality_default`); non-CT derives an `auto` window from the displayed
values of the requested view, ignoring a dominant repeated background cluster,
using the 2nd/98th percentiles with linear interpolation (degenerate width
becomes 1.0; large views use a deterministic subsample capped near 1,000,000
values). Auto windows are cached per view.

Images are capped at **768 px by default** (`max_size` or `--max-size`,
1..=16384). Rendering computes full native resolution then downsamples: MIP
uses max-preserving footprint pooling, slices use area-weighted averaging. The
reported `mm_per_pixel` matches the returned grid. CLI rendering is unaffected
and byte-pinned.

Region statistics operate on a native sorted slice in rescaled units; rectangle
coordinates are 0-based native pixel indices, `radius` is pixels, `radius_mm`
is physical, `area_mm2` is measured pixel area `count*dx*dy`, and standard
deviation is population SD. Image-coordinate regions map through
`image_mapping` when the render normal is the native slice axis (for example
axial renders of axial stacks); circles outside bounds are rejected.

Loaded volumes are cached per `(directory, series_uid)` (including per-view
auto windows) and revalidated against directory names, sizes, and modification
times on every call. Decoded-volume and total-cache memory budgets default to
512 MiB and 1024 MiB (`--max-volume-mb`, `--max-cache-mb`, and environment
aliases); exceeding a budget returns a clear error before decoding, and the
least-recently-used volume is evicted when the cache is full. The server writes
nothing to disk, makes no network calls, and serves a single stdio client with
no authentication/TLS. It has no write tool.

## Enhanced multi-frame, multi-volume, and Siemens mosaics

- Enhanced CT/MR/PET multi-frame objects are supported across all supported
  transfer syntaxes. `SharedFunctionalGroupsSequence` and
  `PerFrameFunctionalGroupsSequence` are merged field by field (per-frame
  overrides shared; top-level descriptors are fallback) for pixel measures,
  plane position/orientation, rescale, frame VOI window metadata, dimension
  values, stack/temporal content, MR echo/diffusion/frame type, and PET timing.
  Per-frame geometry, rescale, and window apply independently to probing,
  reslicing, and MIP; functional-group item count must match `NumberOfFrames`.
- Legacy multi-frame files without per-frame positions (for example
  multi-frame ultrasound/XA) are skipped with a clear unsupported reason;
  color multi-frame images (for example ultrasound/secondary capture) without
  geometry are accepted as slice-only color series, in every supported
  transfer syntax. Color images follow `InstanceNumber`, or their positions
  when each has its own; those of different sizes, or mixed with grayscale
  slices, become separate groups. A file that cannot be read does not hide the
  other pictures of its series, and a warning counts it. Classic grayscale
  multi-frame files with only top-level geometry are refused by volume
  assembly.
- Splitting is geometry-first as described for `series`. Candidates are
  expanded per frame and split only when they cannot form one volume (duplicate
  positions, differing orientations, or differing image dimensions). The
  coarsest distinguishing attribute set is chosen from non-spatial dimension
  values, orientation, dimensions, frame/image type, echo, b-value/gradient,
  inversion/trigger/frame-reference times, acquisition/temporal/phase/stack
  identifiers, temporal order, and so on. Derived UIDs are stable hashes;
  descriptions list only differing selected fields. Split volumes are ordered
  deterministically by diffusion b-value, temporal keys, echo/inversion, and
  gradient direction.
- Siemens mosaic images are detected from `ImageType`/CSA/private count and
  unpacked into one logical 3-D volume using Siemens row-major tiles, the
  whole-mosaic-corner origin shift, and slice spacing from
  `SpacingBetweenSlices`, CSA, or `SliceThickness` (in that order). CSA
  `SliceNormalVector` sign determines progression and must align with DICOM
  orientation. Missing assumptions are warned; unusable/ambiguous mosaics are
  skipped with a clear reason. CSA `ASCCONV`/`MrPhoenixProtocol` text and
  rectangular/overlapping tile layouts are not supported.
- Hostile input is bounded: sequence depth 64, 65,535 frames, 67,108,864
  samples per frame (8192 x 8192 in grayscale), 2,048 functional-group
  elements and 256 sequences per item, 16 nested sequence items, 256
  dimension indices, and configurable
  decoded-memory budget (default 2 GiB via `TRASLUZ_DECODE_MEMORY_MB` and
  aliases, also `parse_dicom_with_memory_limit`). Color
  RGB channels are bounded by the same memory budget. Deflated files are read
  in pieces: whatever they expand to, only the image takes memory. Files that
  describe tens of thousands of frames wait for each other. Compact
  16-bit raw slice storage and frame-selective decoding avoid decoding
  unneeded frames.
- JPEG Lossless supports SOF3 with one component, or three of the same size
  in one or several scans, precision 2-16, predictors 1-7, point transform, aligned restart intervals, `FF00` stuffing, category
  16, multi-frame and fragmented streams with or without BOT. JPEG
  Baseline/Extended supports SOF0/SOF1 8/12-bit Huffman streams with one
  component, or 8-bit ones with three in any whole subsampling and one or
  several scans, with DQT/DHT, restarts, non-multiple-of-8 dimensions, fragmentation,
  BOT/no-BOT, and the IDCT, chroma upsampling and color conversion of
  libjpeg. Whether the stream holds RGB or YCbCr is read from the stream
  itself, and from the DICOM header only if it does not say. JPEG-LS supports
  one component, or three in any interleave mode, LOCO-I lossless/near-lossless, precision 2-16, MED and run
  modes, Golomb-Rice coding, LSE type-1 overrides, multi-frame/fragments/BOT.
  JPEG 2000 (`.90` lossless, `.91` lossy) supports raw codestreams and JP2
  wrappers, tiles/tile-parts, all five progression orders, precincts,
  code-block style flags, reversible 5/3 and irreversible 9/7 wavelets,
  RCT/ICT, 1 and 3 components at 8-16 bits signed/unsigned, multiple layers,
  and fragmented/multi-frame BOT assembly. Code-blocks decode in parallel with
  `std::thread::scope`; unsupported Part 1 features (ROI, POC, packed packet
  headers, component subsampling, Part 2) are refused clearly. Lossless streams
  match OpenJPEG exactly; lossy ones differ by 1 unit at most up to 14 bits, 2
  in 15 and 6 in 16 in the streams compared, because OpenJPEG rounds a
  constant. See `tools/oracle` for the comparison.
  Unsupported modes, malformed tables/markers,
  truncation, dimension mismatches, and trailing junk are rejected clearly;
  lossy syntaxes and `LossyImageCompression=01` add a warning.

## Geometry, rendering, and formats

- **Transfer syntaxes:** Explicit VR Little Endian, Implicit VR Little Endian,
  Explicit VR Big Endian (`.2`), Encapsulated Uncompressed Explicit VR Little
  Endian (`.98`), Deflated Explicit VR Little Endian (`.99`, local RFC 1951
  inflater that works in pieces), RLE Lossless, JPEG Baseline (`.50`), JPEG
  Extended Sequential (`.51`), JPEG-LS Lossless (`.80`), JPEG-LS Near-Lossless
  (`.81`), JPEG Lossless Process 14 (`.57`), JPEG Lossless SV1 (`.70`), and
  JPEG 2000 lossless (`.90`) / JPEG 2000 (`.91`). Any other syntax is rejected
  with its UID.
- **Parser:** bounds-checked Part 10 preamble/meta handling, defined and
  undefined-length explicit/implicit sequences, legal `UN` known tags decoded
  by tag, explicit-private undefined `UN` parsed as implicit sequence,
  PS3.6 VR expectations, and optional display/metadata tolerance (malformed
  optional values become deduplicated warnings; required pixel/geometry values
  fail strictly). Zero-length optional `InstanceNumber`, slice hints, and
  rescale values mean absent. Multi-valued `WindowCenter`/`WindowWidth` use the
  first pair.
- **Pixels:** single-sample grayscale, 8/16-bit allocated, stored/high-bit
  validation, signed/unsigned, per-slice rescale, `MONOCHROME1`/`MONOCHROME2`;
  color `RGB`, `YBR_FULL`, `YBR_FULL_422`, and `PALETTE COLOR` (8-bit unsigned
  RGB/YBR, uncompressed or in any supported compression, planar
  configuration 0/1; JPEG 2000 color additionally accepts
  `YBR_RCT`/`YBR_ICT` and 9-16 bits, scaled to 8 with a warning; palette LUT descriptors/data with 8- or
  16-bit entries; single and multi-frame; color frames normalized to RGB)
  with a burned-in-text warning; other photometrics, palette LUTs missing
  data or in lossy JPEG, signed color, 16-bit RGB/YBR outside JPEG 2000, and Modality LUT Sequence
  are refused with clear reasons. Color series without DICOM geometry are
  viewable slice by slice and marked non-measurable; gray-only operations
  (MIP, region/extrema/line statistics, scalar probe/value) refuse color.
  Geometry-less color series are restricted to native axial slices and are
  never given invented spacing or patient coordinates. Uncompressed PixelData
  length is validated exactly (except one trailing structural pad byte);
  encapsulated uncompressed fragments are BOT-grouped and length-validated;
  RLE MSB-first 16-bit segments and PackBits follow DICOM.
- **Ordering/geometry:** slices are sorted by both required `ImagePositionPatient`
  projection onto the oriented slice normal (positive assigned patient axis:
  +Z axial, +Y coronal, +X sagittal, or assigned oblique axis), never by file
  name or `InstanceNumber`. Orientation must be unit/orthogonal within `1e-4`;
  orientations must match; positions within 0.01 mm are the same slice location.
  Uniform in-plane spacing/orientation/modality are enforced. Slice origins
  that fit one linear in-plane shear are modeled as gantry tilt (warned and
  corrected for non-native planes); irregular offsets are refused.
- **Tilt warnings:** axes more than 0.5 degrees from assigned patient axes
  warn with the angle to three decimals; linear shear warns with signed and
  magnitude tilt and drift slope. A missing-slice/non-uniform warning precedes
  tilt warnings.
- **Resampling/window/PNG:** square output pixels at minimum positive nominal
  spacing, footprint extents (`ceil(extent/s)`), clamped trilinear sampling in
  native axis coordinates using actual slice positions, no extra rotation
  interpolation for tilts, gantry shear correction in virtual grid for
  non-native planes/MIP with outside-data background, `MONOCHROME1` inversion
  after windowing, deterministic 8-bit grayscale or RGB PNG with no ancillary
  chunks.

## Performance

`tests/perf.rs` contains ignored synthetic release timing tests:

```text
cargo test --release --offline --test perf -- --ignored --nocapture
```

`series` is metadata-only, selected-series loading/JPEG decoding and rendering
are parallelized with `std::thread::scope`, native-axis sampling positions are
precomputed, and unselected series are not decoded. Output byte identity across
planes/orientations is pinned in `tests/render_pin.rs` and CLI PNG pin tests.
See the performance and resource-bounds decisions in `docs/decisions.md`.

## What is not covered (honest limitations)

- **No clinical validation or regulatory clearance.** No real clinical DICOM
  files, scanners, or patient data were included or tested; all tests use
  generated synthetic files. Lossy compressed values are approximations and
  must not be treated as quantitative measurements; compression method/ratio
  metadata beyond the warning is not surfaced.
- **Unsupported encodings/formats:** other compressed syntaxes,
  16-bit RGB/YBR outside JPEG 2000, signed color, palette color in lossy
  JPEG or JPEG-LS,
  segmented palette LUTs, 1-bit/32-bit/float pixels, Modality LUT Sequence,
  pixel padding, VOI LUT data (per-frame window center/width is metadata only),
  and presentation LUTs. JPEG DCT arithmetic/progressive/hierarchical/
  differential modes, 12-bit color, fractional subsampling, and DNL
  zero-height frames are unsupported; JPEG-LS nonzero DRI, color transforms
  (`mrfx`), mapping/palette LSE types, point transform, and DNL frames are
  unsupported. `slice`/`probe` and the MCP tools refuse a whole file when the
  structure of one of its frames is broken; `trasluz doctor` reads the others.
  Burned-in text in color/ultrasound/secondary-capture pixels is possible and
  is never interpreted or redacted.
- **DICOM structure:** `trasluz doctor` reads `DICOMDIR` indexes to audit missing
  and unreferenced files, but `series`/`slice`/`mip`/`probe` still do not use
  `DICOMDIR` for selection (`DICOMDIR` is reported skipped). The doctor's folder/ZIP input and the
  other commands are recursive and link-safe; MCP tools load the folder they
  are given. MCP recursive discovery traverses directories without following
  links and groups/assembles per folder. The
  doctor does not read password-protected or split ZIP files, or methods other
  than stored and DEFLATE.
  There are no network services, cross-patient grouping, private-tag
  dictionaries, or dictionary-based interpretation of
  defined-length implicit VR sequences (skipped opaquely, sufficient for needed
  tags). Structured reports, colour captures, and other non-image objects are
  skipped and reported. Files over 512 MiB are skipped before payload read;
  non-DICOM stray files are rejected after the first 132 bytes.
  Text is read in UTF-8, the single-byte ISO 8859 sets, Thai and half-width
  Japanese; characters of other sets (GB18030, KS X 1001, JIS X 0208) are shown
  as `�`.
  Doctor's identity comparison covers only the documented identity attributes;
  it can report inconsistency but cannot prove a study is complete, and
  thumbnails may contain unredacted burned-in text.
- **Geometry:** any orthonormal orientation is renderable along volume axes;
  reslicing does not perform patient-space oblique interpolation or a plane
  strictly between volume axes. Near 45-degree axis ties use the documented
  lexicographic rule. Linear gantry shear is modeled; irregular offsets, slice
  thickness/overlap, irregular gaps beyond the nominal-spacing heuristic, and
  slice-to-slice motion are not. Duplicate/near-duplicate slices without
  distinguishing attributes are refused, except identical duplicates dropped
  with a warning. Missing slices are interpolated across physical gaps, not
  reconstructed; uniformly sparse/single-slice stacks cannot reveal missing
  slices, and missing leading/trailing slices are undetectable. Siemens mosaic
  geometry must come from top-level DICOM/CSA fields as above; CSA text
  geometry, custom layouts, and ambiguous stored multi-frame mosaics are skipped.
- **Viewer:** three planes along the slices and straight across them, not at any angle,
  nor curved, nor thick. A PET goes over a CT only where the scanner says, and is never
  moved by hand nor by content. Two series side by side are never aligned by their
  content, so those of two dates are only paired by hand, and nobody turns one to
  fit the other. Distances, angles and areas cannot be moved, and all measurements are lost
  when the tab is closed, except in the pictures that were saved; those are of one image
  each. The volumes of a PET are balls with a threshold: they cannot be painted by hand nor
  exported. SUV by body weight only: no SUL, and no threshold
  from the liver. An ultrasound made smaller whose calibrated parts still fit in the image
  cannot be told from a good one.
- **Rendering:** no GPU, volume rendering, curved/oblique reformatting,
  alternative kernels, CLI window presets/auto window, annotations, or scale
  overlays. Gantry shear correction is a single linear shear model, pixels
  outside acquired footprints are background, and native axial slices are
  never shear-resampled. `voxel_affine_exact` is false for shear-corrected
  views; use the documented per-slice drift fallback.
- **Robustness/privacy:** tests cover every-prefix truncation, random bytes,
  deep nesting, oversized declarations, malformed RLE/JPEG/JPEG-LS/JPEG 2000, hostile
  functional groups, and memory limits, and `tools/oracle` mutates JPEG 2000
  streams and colour RLE/JPEG/JPEG-LS cines, but there is no coverage-guided fuzzing, formal verification, sanitizer run, 32-bit test, or multi-machine benchmark.
  Memory limits are caps on what the images need; only compressed data that
  no image needs is streamed. Default MCP mode avoids file-content
  and file-system strings by allow-list (not by text rewriting): invalid UIDs
  and modality values are replaced by stable per-run hash tokens, folder ids
  are salted per run, and cached folder ids are re-confined on every use. The
  `--show-free-text` flag exposes real descriptions/paths/file names, raw
  UIDs/modality, and raw error/warning details with no redaction; burned-in
  pixel text is never redacted.

## Licence

Licensed under either of MIT (`LICENSE-MIT`) or Apache License, Version 2.0
(`LICENSE-APACHE`) at your option (`MIT OR Apache-2.0`).
