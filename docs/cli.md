# The command line

**Trasluz is not a medical device: not for diagnosis, treatment or any medical decision.**

## Commands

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
trasluz doctor <folder, disc or ZIP> [--out report.html] [--json | --json-out report.json] [--no-thumbnails] [--show-free-text]
trasluz doctor <copy> <copy>... [--csv checks.csv] [--json-out checks.jsonl] [--show-free-text]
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
| `1` | it could not be done: wrong options, or something that cannot be read; `nifti --all`: some file was already there or could not be written, or the images were changed meanwhile |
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

- A series with several moments is several ones in `trasluz series`, and each is measured
  apart, as in the viewer.
- **They are the numbers of the viewer** for the same ball: one part of the program works
  them out for both, and [the viewer](viewer.md#the-images) says how. They are written without rounding.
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
- **The file gets its name when it is whole.** Until then it is next to it as
  `trasluz-….part`, so an order that is stopped leaves the one that was there as it was.
  A `.part` that stays may be deleted. With `--force` there has to be room for both. If that
  name was a link, it is one no more, and what it led to is not touched. On Linux and macOS it
  keeps who could read it; on Windows it gets the permissions of its folder.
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
studies in it, `series-3` may be another one.

**Files that were saved before stay**, unless `--force` replaces those of the same name,
**and may be of another person**: nothing in their names says it. `earlier_files` lists those
with names like these that were in the folder and are not of this time, and stderr
says how many there are. They are never deleted. Use an empty folder for each patient.

```json
{"saved":[{"series_id":"series-1","file":"series-1.nii.gz","size":[512,512,90],"...":"..."}],
 "refused":[{"series_id":"series-2","code":"uneven","message":"...","earlier_file":true}],
 "earlier_files":["series-2.nii.gz"],"skipped_files":0}
```

- Each one of `saved` has the same as when it is saved alone, and the file is the same byte
  for byte. While it goes on, the names of those that are done go to stderr.
- `code` of `refused` is the same in every language: `no_volume` (a single image, colour,
  ultrasound...), `uneven` (a slice is missing or out of place), `too_large`, `tilted` (it
  waits for `--tilt`), `no_philips_scale`, `already_there`, `cannot_write`, `several_people`,
  `changed` (its files are not the ones that were there at the beginning: there may be
  another disc) and `unusable` (its files do not make a series, or cannot be read).
  `message` is in the language of `--lang`. With `earlier_file` there is a file with that
  number in the folder, `.nii` or `.nii.gz`: it is one of before, and may be of another series.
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
HTML report to `--out`, or to [the user's folder](viewer.md#check-a-disc-folder-or-zip-without-a-terminal), whose path is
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
| `defect` | the copy is bad | truncated, corrupt or blank images; files that say they are images and have none inside; damaged files of other kinds, such as reports; images that open but lost a part (zeros where there was data); slices missing between others; files the `DICOMDIR` names that are absent; more than one patient; a report of another patient than the images |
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
  In CT, MR, PET and NM it is a notice that Trasluz finds none.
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
- Reports, PDF, 3D models, segmentations and plans in DICOM files are compared with the
  images of their study or, if it has none here, with all of them. One of another person
  is a defect (`objects_of_another_patient`), and a doubt is a notice
  (`objects_identity_unclear`): some field differs, or it is of a study without images
  here and does not say whose it is. If the images of its study are here, `issues` and
  `file_issues` of that study have it, and its `identity_inconsistent` is true, also
  when all its images are of one person; otherwise it is in those at the top. They are
  not counted in `non_image_objects`, which are the normal ones. `patients` is only
  of the images.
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
