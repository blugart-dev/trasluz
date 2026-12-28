# Changes

Versions follow [Semantic Versioning](https://semver.org). While they start
with `0.`, anything may change from one to the next.

## 0.1.0-beta.9

Faults that public studies of other makers showed, the reports of somebody else, and what was
over the images in a narrow window. None changes the images themselves.

- **A report of another person among the images was not noticed.** The patient of the reports,
  PDF, 3D models, segmentations and plans in DICOM files is now compared with that of the images,
  by the rules that the images have. Another person is a defect (`objects_of_another_patient`,
  exit code 2) and a doubt is a notice (`objects_identity_unclear`). It is said how many files
  they are and which fields differ, never what they say. `file_issues` has which ones they are,
  and `identity_inconsistent` of their study is true.
- The number of a report of somebody else no longer hides that an image is missing.
- **A healthy tomosynthesis was said to have lost a part of its data.** Where every row of an
  image ends at a sector of the disc, a black background up to the end of the row looked like a
  lost sector. In clips and other images without an order, a hole that reaches the end of a row
  and begins inside it no longer counts.
- **A PDF or a 3D model inside a DICOM file was counted as an image that is broken.** The report
  of many hospitals comes so. It is now a file that is not an image, as other reports and
  annotations are, and the check no longer asks for another copy because of it.
- **Slices that the scanner or the archive sent twice, with another number, made a series that did
  not exist**, sometimes with a warning of missing slices, and `nifti --all` saved it. They
  are now copies: one stays, and `duplicate_slices` says how many there were. Slices that are
  equal in several moments of a scan, as the blank ones, still belong to each of them.
- An image whose pixels are decimal numbers, as a parametric map, is said to be of a kind that
  Trasluz cannot read, and not corrupt.
- **Trasluz says that it finds no position in the body**, and not that the images have none. A
  reconstructed SPECT, and the mosaics of United Imaging, keep it where it does not look yet.
- `series` says that a radiograph has no place in the patient. It called it a parse error.
- A file whose data are not written in the way that its header says, and that other programs open,
  is one that does not follow the standard, and not a corrupt one.
- **The letters of the sides of the patient are never under another text.** How to use a tool,
  the numbers in the corners, the window and what was measured could cover them, above all
  in a narrow window. How to use a tool is now said next to its button, and not over the image.
  In very small images what does not fit in the corners ends in dots. A view that is saved has
  each text where the screen has it.
- With three planes or two series in a window some 800 pixels wide, the slider of the slices has a
  row of its own: there were 30 pixels left for it. What is said of two series takes less
  height there.
- The page no longer asks for the place of the view of a whole PET, which has none: it was an
  error 404 in the console of the browser, and nothing else.
- The README says in which browsers the page has been tried, the real names of the files to
  download, and where there is a public study to try it with.

## 0.1.0-beta.8

- **`nifti --all` could save the pixels of one person with the place and the name of file of
  another**, if the disc or the folder was changed while it worked and the names of the
  files were the same. Now every command, the MCP server and the previews of the report
  check that a file that is read again is the one of before. If it is not, nothing is
  done with it, the message says so, and in the JSON of `nifti --all` its code is
  `changed`, with exit code 1.
- **`nifti --all` says which files of its folder are of another time.** With `--force` over the
  series of another person, those that the new one does not have stayed there, and
  nothing said it. Now `earlier_files` has them, each refusal says with `earlier_file` if
  there is one with its name, and the console counts them. They are not deleted.
- **`pet-volume` and `pet_volume` measure a PET with several moments**, each one apart, with the
  numbers of the viewer. They refused it with a reason that was not true.
- `pet_volume` says that the series is to be put in a folder of its own when a folder further
  in has the same slices with other values. It asked for a PET with SUV, which it was.
- **`nifti --force` keeps the file of before until the new one is whole.** If it was stopped
  meanwhile, both were lost. Now it is written with another name and gets its own at the
  end. If the name was a hard link to another file, as an image of the study, it was
  written there too, and now it is not.
- **The box of a threshold does not keep a value that is not used.** With one that cannot be,
  as 150 %, it stayed there next to the numbers of the one before.
- **A JPEG 2000 image of a few KB could take up to 750 MB, or hours**, if it said that it had
  millions of layers, precincts or code-blocks. What it says is now held against its bytes
  and its pixels before anything is done.
- A JPEG 2000 image whose last part does not say its length, which it may do, did not open
  if its size was odd: there is a byte of padding after it.
- The viewer could stay open for ever after its page was closed, if the system had no
  network ports left at that moment.
- Every part that reads files, the viewer and the MCP server are now tried with thousands of
  broken files and requests in each run of the tests (`tests/hostile`), and with as many as
  wanted by hand.

## 0.1.0-beta.7

- The README is now short, and its detail is in `docs`: the [viewer](docs/viewer.md), the
  [command line](docs/cli.md), the [MCP server](docs/mcp.md) and the
  [formats and limits](docs/formats.md).
- `THIRD-PARTY-LICENSES.txt` has the notices of the Independent JPEG Group and of the Rust
  standard library, which were missing.
- **`trasluz nifti <dir> --all --out <folder>`** saves all the series of a folder at once, with
  the numbers of the check as their names and nothing of the patient. The JSON says which
  ones were saved, and why the others were not. It does not replace files without `--force`.
- **The balls of a PET can be moved and changed after drawing them**: with the tool on, drag
  the middle to move one and its side to make it larger or smaller, in any plane. Each one
  may have its own threshold, and one list is still for all of them.
- **A PET volume can be drawn on the CT with the PET over it**, and is the same one there and
  on the PET alone, with the same numbers.
- **`trasluz pet-volume`, and `pet_volume` in the MCP server**, measure a ball of a PET with
  the numbers of the viewer: volume, SUVmax and its voxel, SUVmean, SUVpeak and TLG, of all
  the ball or from a threshold on. If there is no number, they say why.
- **A very large ball in a PET does not use up the memory.** In a series of 400 x 400 x 400
  voxels one of 40 cm took 2 GB, which could end the program, and the planes waited
  for it some 18 seconds. Now a ball may have up to some two million voxels, the page
  says it if it has more, and the images do not wait.
- If the SUVpeak is higher than the SUVmax, the page says why next to it: its ball of 1 ml
  takes in uptake from outside the one that was drawn.
- A volume or a TLG under 0.1 has its first three figures, and not "0.00 ml".
- A threshold as low as 0.0004 is used as it is written: it was rounded to nothing, and
  the page said that it could not be worked out.

## 0.1.0-beta.6

- **`trasluz nifti` does not replace a file that is already there** unless `--force` is
  given: it exits with 1 and does not touch it. **It did before, without a word**: scripts
  that write over the same name have to add `--force`.
- **PET volume** in the viewer: a ball through all the slices, or what in it reaches a part
  of its highest SUV or an SUV. It gives the volume (MTV) in ml, SUVmax, SUVmean, SUVpeak
  and TLG. The ball is seen in every slice and plane that it crosses, with what is counted
  of it outlined apart, and its radius is told while it is drawn. In three planes the cross
  then goes to its SUVmax, and a button goes there at any time. Only in a PET with SUV and
  with its slices at even distances; if a slice is missing inside the ball, or the ball goes
  out of the images, there is no number. The README says how each one is worked out: there
  is more than one way, and other programs may give other numbers.
- **`trasluz nifti` saves `.nii.gz`** if the name in `--out` ends so, with a compressor of
  its own. Inside is the same file as in `.nii`.

## 0.1.0-beta.5

- **Images of two people are never put together as a volume.** With the same series UID in
  their files, `series`, `slice`, `mip`, `probe`, `nifti` and the MCP server made one of
  the two, without a word and with exit code 0; `doctor` and the viewer did not. Now that
  series is refused and the reason is in `skipped`. If whose they are is in doubt, there
  is a warning that says which data differ, and not what they are. **NIfTI files made
  with an earlier version from a folder with more than one person should be made again.**
- A series with slices of two studies, or with two points of reference
  (`FrameOfReferenceUID`), has a warning in all the commands and in the MCP server, and
  not only in `doctor`.
- The viewer does not write a small value as "0": in a map of diffusion in mm²/s or of
  perfusion, the mean, the deviation and the value under the pointer have their first three
  figures. HU and SUV are as they were.
- With a PET over a CT, the page says where there is no PET, and whether a slice of it is
  missing or it does not get that far: before, it looked as if nothing was taken up there.
  If only a part of the image is without it, that part has blue stripes. It is so in the
  three planes and in the view that is saved.
- `tags` covers some names of people that are also of a scanner or of a filter, such as
  Galan or Ko. The model `Galan 3T` is covered with them.
- `tags` reads a deflated file in pieces: one of 3 MB made it take 2 GB, and now 8 MB. A
  value over 1 MB is only counted, and what comes before any damage is listed.

## 0.1.0-beta.4

- The exit code of `doctor` says its verdict: 0 for `ok` and `notice`, 2 `problem`, 3
  `unusable`, 4 `unchecked`, 5 `no_studies`; 1 is for what could not be done. **It was
  always 0 before**: scripts that took any other code for a failure have to change.
- When the verdict is `ok` or `notice` and some series has slices that do not make a whole
  volume, that code is 6. `series` and `nifti` do not take them, and it was 0. Each series
  of the JSON says it in `volume_code`: `complete`, `incomplete`, `nonstandard`, `failed`
  or `not_expected`. The verdict, which is for people, is the same.
- `doctor` says why some images do not go together, and that a `RescaleSlope` of 0 makes
  all the values of an image one.
- `series`, `slice`, `mip` and `probe` look in the folders inside, as `doctor` and the
  viewer do, and take a series in several folders as one. `series` exits with 5 if
  there is none to list. Given a ZIP, they say what to do with it.
- JPEG 2000 with one more byte at its end, which the standard asks for, is no longer
  taken for damaged (`US1_J2KR` of pydicom among others). Nor are deflated files that
  end as a gzip file.
- A CT that does not say how to get Hounsfield units, or not the same way in every
  slice, has a notice. So do slices with different points of reference.
- The same series twice, compressed and not, or with its positions rounded, is one
  series with its duplicates, and not images without order or missing slices.
- `series` and `doctor` agree on when the spacing is uneven.
- The MCP tool `doctor` no longer sends previews nor the HTML report unless asked with
  `include_thumbnails` and `include_html`. **Clients that read `html_report` or
  `thumbnail_data_uri` have to ask for them**: they were nearly all of the answer.
- `doctor --no-thumbnails` leaves the previews out of the JSON and of the page.
  `doctor --json` without a file writes the JSON to stdout and saves no report.
- `doctor` takes several copies: a line of JSON for each one, with its number and
  without its path, and with `--csv` a table with path, verdict and counts. The exit
  code is that of the worst, and an unusable study is worse than a path that is not
  there: from worse to better, 3, 1, 2, 5, 4, 6 and 0. At the end the console says how
  many there are of each.
- `series` gives each series the `series_id` that `doctor` gives it, as the UIDs of the
  report are others on purpose.
- A copy with only segmentations, doses, plans or reports is `unchecked`, not
  `unusable`, and no text to ask for another one is offered.
- A black band across a slice, where the slices next to it have content, is lost data
  also in the middle, and at the top from a twentieth of the image.
- The viewer has what a professional looks for first: the description of the series
  and the date of the study, the sides of the patient at the edges of the image, the
  width and level of the window as numbers (typed, or with the right button of the
  mouse), windows for brain and liver, black on white, and the value under the
  pointer in HU, SUV, Bq/ml or as it is in the file. Descriptions and dates may say
  who somebody is: they are only in the viewer, not in the report, JSON or MCP.
- PET opens from 0 to 7 SUV if its files leave no doubt of how to compute it, and if
  not with a like window. Before, some opened with the liver all white. Those of
  Philips in counts have SUV if its two private scales and the dose agree.
- A PET without SUV says which datum is missing, or which ones do not fit, by its name in
  the standard and with its values.
- An ultrasound can be measured where it says its scale. If the hand leaves it, the line
  has no number and the page says why.
- The viewer keeps several measurements in each image, with a list to delete them, until
  its tab is closed. Besides distances, there are angles, and areas (ellipse and
  rectangle) with mean, deviation, minimum, maximum, size and number of pixels, in HU
  or SUV if the image has them, and always of that slice only.
- Next to the number of the image, where the slice is and how thick. A window for the
  mediastinum.
- Two series side by side in the viewer. They move together if the scanner tells their
  position from the same point, or from two slices that a person pairs by hand; the page
  says which of the two it is, and never aligns them by itself. A line shows where the
  slice of one goes through the other. Two different people are not shown side by side,
  and when that is not certain the page says so.
- Side by side, a millimetre is as long in both images, and they are enlarged together. A
  button lets each one be alone, and then the page says how much larger one is. Another
  one puts the same width and level in both, if their values are in the same unit.
- While measuring, dragging no longer changes the image, also if it cannot be measured.
- Three planes in the viewer: the slices of a series and two cuts across them, with a cross
  that is the same point in the three. Every value is one of the files, nothing is made up
  between slices, and where one is missing there are stripes. Any of the three can have
  the large place.
- A click on the view of a whole PET goes to the slice at that height.
- A PET in colour over a CT or an MR, also in the three planes, only where the scanner
  says that both are in the same place. It is never moved to fit, and the page says that
  breathing does move the body. Under the pointer there are the two values of the files.
- What is seen of an image can be saved as a PNG, with its measurements, its window and "Not
  for diagnosis". It does not say whose it is, unless a person asks for the description and
  the date.
- The images of the viewer and what goes through them fit in the window of a laptop, also
  with two series, three planes or a PET: only the panel of tools goes up and down.
- `trasluz nifti` saves a series as a NIfTI-1 file, with the values of the files and the
  place of each voxel in the patient. It refuses one with missing slices, as that file could
  not tell it.
- It refuses the slices of a tilted scanner too, until somebody says what to do with them:
  `--tilt resample` moves each one within its plane, with its values interpolated, and
  `--tilt matrix` leaves the voxels as they are, in a file that ITK does not open.
- An MR of Philips has two scales, and the values are those of the standard one. A warning
  says that there is another, and `nifti --scale philips` saves that one.
- `trasluz tags` lists the elements of a DICOM file. What may say who the patient is, or is
  not known, is covered unless asked for with `--show-free-text`.

## 0.1.0-beta.3

- The list of series of the viewer is short: the single images of a study (those to
  plan, computed ones, X-rays) are one entry to go through, after the real series. It
  opens at the most useful one, and not at the first.
- A file that says it is an image and has none inside is told as that, and not as a
  damaged image. Damaged files that are not images are no longer counted as images,
  and the index of a disc with another name is not one.
- When a damaged image does not say its series, the report says so, and which file it
  is in the technical details. The JSON has them in `file_issues`.
- In copies with many studies, those after the third no longer look empty: a line
  opens their series.
- With one image, the texts talk of one image, and not of going through them. The
  report says that it has images of the patient only if it has them.
- Clips (ultrasound, angiography and any file with images that follow each other in
  time) can be played: a button or the space bar, at the speed that the file says, or
  at 20 images a second, saying so, if it does not. From a quarter of that speed to
  twice. Measuring, zoom and the keys work as always; moving by hand pauses it.
- Where slices are missing, or are there and do not open, there is a mark on the
  slider, and the image says it when the person gets there or goes past it.
- A damaged file that is one of the slices is not counted as a missing slice too.
- The viewer says each problem once, and not again under the controls. When some
  images do not open, all the texts say the same: "56 of 57 images".
- A folder without studies: the program says so and what to give it instead. It does
  not save a report "with images of the patient" nor open the browser.
- The report no longer has the button to see the images twice in a row.
- PET: a view of all the slices at once, from the front and from the side. It is of
  the highest values, and says that what shines is not always bad.
- Images of files with many of them open several times faster.

## 0.1.0-beta.2
- Whose each image is: series are grouped by patient and study ("Patient 1",
  "Patient 2", never a name), in the report and next to each image. The JSON of
  `doctor` has `patients`, and `patient` in each series, when there are or may be
  several.
- When it is not clear whether the images are of one person or of two, Trasluz
  says so instead of taking them for one: anonymised copies with two numbers, the
  same name and birth date with two numbers, only the birth date in common, or
  studies that do not say whose they are. Someone with a number in each hospital
  will see this notice too. It goes by what the files say: two people with the same
  name and nothing that differs still look like one.
- That doubt is always in sight, in the console and the viewer, also when something
  else is worse. Images of more than one person are the first reason given.
- Names written only in Chinese, Japanese or Korean characters are compared.
- The viewer says at the top what is wrong and not only that something is. It has
  zoom, moving by dragging, and full screen, and a distance is the same at any zoom.
- In the viewer, the image and all its controls fit the window of a laptop or a
  tablet, and the distance is written next to the line that measures it.
- An enlarged image moves with Shift and the arrows. A click no longer replaces a
  distance with "0.0 mm", and enlarging with two fingers keeps it. After choosing a
  series or changing the brightness with the mouse, the arrows go through the images.
- Findings say of which series they are ("Series 3 (MR of the head…)").
- Red is only for what cannot be used; what can be used with problems is amber. The
  same in the console, which has colours now, the report and the viewer.
- To see the images, the report offers this program first, and others for 3D or for
  what it cannot show.
- In the window of a double click, Enter with nothing repeats what to do, and twice
  closes it, instead of answering with a command.
- A finger that goes through the images no longer stops at one that cannot be read,
  the buttons of a CT show which one is on, and the page says when an image is on
  its way.
- On a busy computer, the viewer no longer sends its own page away before having
  listened to it, when another program fills it with connections.
- The advice for 3D no longer names a mark that no series has.
- No command lets the texts of a copy give orders to the console, such as clearing
  it or turning a text around.

## 0.1.0-beta.1

The first version to download. **Not a medical device: do not use it for
diagnosis or treatment.** It is a beta: please report what goes wrong, without
sending images or data of any patient.

What it does:

- Checks a copy of medical images (a disc, a folder or a ZIP): opens every
  image, says in plain words what is inside and what is wrong, and writes the
  text to ask for another copy if this one is bad.
- Shows every image in the browser of the same computer, with brightness,
  contrast, and approximate distances where the scale can be trusted. Nothing is
  sent over the internet and nothing is changed in the copy.
- Speaks English and Spanish. French, German, Portuguese and Italian are in
  **beta**: no native speaker has reviewed them.
- For developers: a command line to list, slice, project and probe volumes, a
  Rust library, and a read-only MCP server.

What to know:

- The programs are not signed: Windows and macOS warn before opening them. The
  README says what to do.
- For Windows and Linux on x64, and for Macs with an Apple chip. Not for Macs
  with an Intel one.
- An image that opens may still not be intact, and a whole missing series cannot
  be noticed. The report says so too.
