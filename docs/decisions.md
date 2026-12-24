# Decision Log

This file records every consequential decision made while building `voxel` v1.
The work was done headless, so decisions were made without waiting for approval.
Where the task allows a choice ("refuse or report"), the choice and its
consequence are stated explicitly.

## D1 — Crate layout and dependencies

- The package is both a library crate (`voxel`) and a binary (`voxel`).
- The only dependencies are the three already fetched: `png`, `serde`,
  `serde_json`. No DICOM, imaging, error-derive, CLI, or temporary-file crates
  are added.
- The library is split by responsibility:
  - `src/error.rs`: one public error type with clear categories.
  - `src/dicom/`: Part 10 parser, transfer-syntax dispatch, RLE/PackBits.
  - `src/volume.rs`: directory loading, series grouping, geometry, assembly,
    probe.
  - `src/render.rs`: reslicing, MIP, window/level, PNG encoding.
  - `src/cli.rs`: argument parsing, command execution, JSON output.
  - `src/main.rs`: thin process wrapper controlling exit code and stderr.
- Tests live in `tests/` and generate all DICOM bytes at run time. No binary
  patient/test data is stored in the repository.

## D2 — Part 10 format and transfer syntaxes

- A file must have a 128-byte preamble followed by the ASCII magic `DICM`.
  Missing magic or truncation is a parse error, never a panic.
- File Meta Information (group `0002`) is always parsed as Explicit VR Little
  Endian, as required by Part 10. The dataset uses the syntax named by
  `(0002,0010) TransferSyntaxUID`.
- Exactly three transfer syntax UIDs are accepted:
  - `1.2.840.10008.1.2` — Implicit VR Little Endian
  - `1.2.840.10008.1.2.1` — Explicit VR Little Endian
  - `1.2.840.10008.1.2.5` — RLE Lossless
- Any other transfer syntax (JPEG, JPEG-LS, JPEG 2000, Deflated, Big Endian,
  etc.) fails with a clear unsupported-transfer-syntax error naming the UID.
- RLE Lossless uses Explicit VR Little Endian for its dataset and encapsulated
  (undefined-length) Pixel Data. Defined-length Pixel Data under RLE is
  rejected; encapsulated Pixel Data under either uncompressed syntax is
  rejected.

## D3 — Sequences and malformed input

- Standard Explicit VR sequence (`SQ`) elements are parsed structurally for
  both defined and undefined lengths. Items may have defined or undefined
  length, and sequences may nest.
- In Implicit VR, a defined-length element whose tag is not one of the
  metadata/pixel tags we need is skipped as opaque bytes; this is the only
  sound choice without a data dictionary. Undefined-length elements are
  validated as sequences using the item/delimitation rules.
- Sequence recursion is capped at 64 levels; deeper nesting is an error rather
  than a stack overflow.
- Every read is bounds-checked with checked arithmetic. Declared lengths are
  never trusted for allocation. Pixel dimensions and decompressed sample
  counts are bounded before allocation. The decoded sample limit is
  16,777,216 samples per file, `NumberOfFrames` is limited to 65,535, and
  encapsulated RLE fragment count is limited to 65,536.
- Malformed/truncated/hostile input returns `Err`; it never panics.
- DICOM element/VR encodings used by the parser: long explicit VRs (`OB`,
  `OD`, `OF`, `OL`, `OV`, `OW`, `SQ`, `SV`, `UC`, `UN`, `UR`, `UT`, `UV`) use
  the 2 reserved bytes + 4-byte length form; all other valid two-letter VRs
  use the 2-byte length form. Unknown/invalid VR byte pairs are errors.

## D4 — Pixel formats and frames

- Grayscale single-sample data is supported (`SamplesPerPixel == 1`). Color
  and multi-sample pixel data are rejected with a clear error.
- `BitsAllocated` must be 8 or 16. `BitsStored <= BitsAllocated` and
  `HighBit == BitsStored - 1` are enforced. Unsigned samples are masked to
  `BitsStored` bits; signed samples are masked and sign-extended from bit
  `BitsStored - 1`. `PixelRepresentation` defaults to 0 only if absent.
- Parsed samples are stored as `i32` raw values; rescale slope (default 1) and
  intercept (default 0) are stored per image/slice as finite `f64`s.
- `NumberOfFrames` defaults to 1. The parser supports multi-frame uncompressed
  and RLE pixel data and exposes all frames. Volume assembly accepts only
  single-frame files; a multi-frame file in a series is rejected with a clear
  error rather than silently treated as one slice. Enhanced multi-frame
  per-frame geometry is out of v1 scope. `NumberOfFrames` above 65,535 is
  rejected by the parser.
- Uncompressed Pixel Data may have one trailing even-length pad byte beyond
  the exact expected sample bytes. Any other length mismatch is an error.

## D5 — RLE Lossless

- The Basic Offset Table is parsed and validated. Empty BOT allows one
  fragment per frame for multi-frame, or concatenation of all fragments for a
  single frame. Non-empty BOT must have one offset per frame, in increasing
  order, each pointing at a fragment item start.
- At most 65,536 fragments are accepted, bounding allocation on hostile input.
- Fragments belonging to one frame are concatenated before RLE decoding.
- Each frame starts with the 64-byte, 16-entry little-endian `u32` header.
  For grayscale, the segment count must be 1 for 8-bit and 2 for 16-bit data;
  segment offsets must be ascending, inside the frame, and after the header.
- Segment byte order for 16-bit data follows DICOM: most-significant byte
  segment first, least-significant byte segment second.
- PackBits decoding: `0..=127` copies `n+1` literals, `129..=255` repeats the
  next byte `257-n` times, `128` is a no-op. Overrun, underrun, or truncation
  is an error. Trailing padding after the expected segment output is ignored.

## D6 — Directory scanning, grouping, and skipped entries

Superseded and clarified by D18 after the independent check; current rules:

- `<dir>` is read non-recursively. Regular files are read in sorted file name
  order only so processing and reporting are deterministic. Ordering of slices
  never depends on file names.
- No file or series is allowed to hide usable ones. Every unusable regular file
  or subdirectory is recorded as a file-level skipped entry
  `{"file":"<base name>","reason":"..."}` and scanning continues. This covers
  unreadable/non-DICOM files, malformed/truncated DICOM files, non-image DICOM
  objects (`DICOMDIR`, structured reports, etc.), colour/multi-sample
  secondary captures, unsupported transfer syntaxes, and non-regular
  directory entries (subdirectories are not traversed).
- Parsed images are grouped by `SeriesInstanceUID` in ascending UID order.
  Each group is assembled independently. If assembly refuses a group
  (inconsistent orientation such as a mixed localizer, gantry tilt,
  duplicates, inconsistent spacing/dimensions/modality, multi-frame, etc.),
  that group is recorded as a series-level skipped entry
  `{"uid":"...","reason":"..."}` and the remaining groups still load. The
  geometry refusal rules are unchanged: skipped series are never distorted to
  make them fit.
- If a skipped file's SeriesInstanceUID can be recovered and it matches a
  parsed image group, the whole group is skipped as incomplete (the file
  entry plus a series-level UID entry are reported). Partial series are never
  assembled.
- `voxel series` always emits top-level `{"series":[...],"skipped":[...]}`.
  File-level entries come first sorted by file name, then series-level entries
  sorted by UID. An empty directory succeeds with `{"series":[],"skipped":[]}`;
  a readable directory containing only unusable files also succeeds with
  `"series":[]` and the skipped entries. A missing/unreadable directory is an
  error.
- Selecting a skipped UID with `slice`/`mip`/`probe` exits non-zero with stderr
  saying the series was skipped and including its reason. Selecting a usable
  series works even when other files/series in the directory were skipped.
  Selecting an unknown UID reports not found.
- Best-effort SeriesInstanceUID extraction for skipped files scans the top
  level of Explicit VR Little Endian (including compressed syntaxes, whose
  datasets use Explicit VR LE) or Implicit VR Little Endian datasets. It is
  bounds-checked like the main parser. Big Endian and Deflated datasets are
  not UID-scanned, so those skipped files are still listed by file name but
  cannot be mapped to a selectable UID.

## D7 — Geometry, ordering, duplicates, missing slices, tilt

- Inputs required for assembly: non-empty Series Instance UID and Modality,
  Rows, Columns, Pixel Data, PixelSpacing (two positive finite values),
  ImagePositionPatient (three finite values), ImageOrientationPatient (six
  finite values), BitsAllocated, and PixelRepresentation (or default 0).
- Orientation row and column direction cosines must be unit length and
  orthogonal within `1e-4`; normal is `cross(row_dir, col_dir)`.
- All slices in a series must share orientation within `1e-4` per component.
- The three native volume axes (columns/row_dir, rows/col_dir, slices/normal)
  are assigned one-to-one to the closest patient axes (see D9). The slice
  ordering normal is oriented toward the positive direction of the patient
  axis assigned to the slice axis: +Z for axial stacks (so axial/probe slice
  index 0 is most inferior), +Y for coronal stacks (most anterior), +X for
  sagittal stacks (most patient-right), and the assigned positive patient axis
  for oblique stacks. Sorting is ascending projection along that oriented
  normal.
- Slice positions are projections of ImagePositionPatient onto the ordering
  normal, sorted ascending. Filenames and InstanceNumber are ignored.
- Duplicate detection: two slices whose projected positions differ by less
  than `1e-4 mm` are a duplicate-slice error (`spacing`/position printed).
- Gantry tilt / shear refusal: after removing each slice's normal component,
  its in-plane origin must match the first slice within `1e-3 mm`. A larger
  in-plane offset is refused with an error naming gantry tilt / non-orthogonal
  slice stack. This prevents silently stacking sheared slices into a
  rectangular grid.
- In-plane spacing must be identical across slices within relative tolerance
  `1e-3` and absolute `1e-4 mm`; otherwise the series is refused.
- Missing-slice detection uses a nominal z spacing:
  - If `SpacingBetweenSlices` (0018,0088) is present, positive, finite, and
    every actual gap is an integer multiple of it (within relative `1e-3`),
    that value is nominal.
  - Otherwise, if there are at least two slices, nominal z spacing is the
    smallest positive gap between consecutive sorted slices.
  - Otherwise (one slice), nominal z spacing is `SpacingBetweenSlices`, then
    `SliceThickness` if positive/finite, then `1.0 mm`.
- If a gap exceeds nominal by more than tolerance, or is not an integer
  multiple of nominal, a warning is reported in `warnings`. Missing slices
  are **reported, not refused**. Actual slice positions (`z_positions_mm`) are
  stored for every slice and used for probing, MIP ray depth, and z-axis
  interpolation, so the gap is preserved geometrically rather than compressed.
- Only gaps between present slices can be detected from positions. Missing
  leading or trailing slices (before the first or after the last present
  slice) are outside the measured range and are not detectable without
  additional acquisition metadata; v1 does not claim to recover them.
- Optional `SpacingBetweenSlices` / `SliceThickness` values must be positive
  and finite and consistent across slices; an invalid or conflicting hint is a
  geometry error rather than a silently ignored inconsistency.
- Tilt warning (D20): compute the maximum angle between each volume axis and
  its assigned patient axis. If that maximum exceeds 0.5 degrees (with a
  `1e-6` degree tolerance), append
  `volume is tilted <angle to 3 decimals> degrees from the patient axes (maximum axis deviation exceeds the 0.5 degree threshold)`
  to the series `warnings`. Missing/non-uniform spacing warnings come first,
  then the tilt warning. Tilted volumes are never refused by `series`; they
  remain assembled and renderable.
- Duplicate slices and gantry tilt are **refused** (non-zero exit, stderr
  message). A duplicate cannot be removed without guessing which data is
  authoritative; a sheared stack cannot be rendered without choosing an
  interpolation model.
- `spacing_mm` in JSON is `[z, y, x]` where z is nominal slice spacing, y is
  PixelSpacing[0] (row spacing), and x is PixelSpacing[1] (column spacing).

## D8 — Probe semantics

- `--voxel x,y,z` uses integer zero-based indices: x = column (`0..cols`),
  y = row (`0..rows`), z = ordered slice index (`0..slices`). Slices are
  ordered along the canonical oriented slice normal (D7): z=0 is the minimum
  patient coordinate along the assigned patient axis (most inferior for axial
  stacks, most anterior for coronal stacks, most patient-right for sagittal
  stacks).
- `value` = raw sample at that voxel scaled by that slice's own slope and
  intercept, as `f64` (`raw * slope + intercept`), with `-0.0` normalized to
  `0.0`.
- `patient_mm` = `IPP_first + x*col_spacing*row_dir + y*row_spacing*col_dir +
  z_positions[z]*ordering_normal`. This is a patient-coordinate position in
  millimetres in the DICOM LPS frame (x left, y posterior, z superior).

## D9 — Rendering arbitrary orientations along volume axes (D20)

- **Supported orientations:** every orthonormal `row_dir`/`col_dir`/`normal`
  basis is renderable: axial, sagittal, and coronal acquisitions, small tilts,
  and fully oblique orientations. Non-orthonormal bases are still rejected as
  geometry errors at assembly (and render validates a manual `Volume`).
- **Axis assignment:** each native volume axis (I=columns/row_dir,
  J=rows/col_dir, K=slices/normal) is assigned one-to-one to a patient axis
  (X, Y, Z) by maximizing the sum of absolute dot products over all six
  permutations. Exact or near ties (within `1e-12` in the score) choose the
  lexicographically first permutation of patient assignments for axes
  [I,J,K]; this makes the 45-degree boundary deterministic (for a 45-degree
  rotation about Z, I→X and J→Y win over the swapped assignment).
- **Plane selection:** `axial`/`coronal`/`sagittal` mean the volume plane
  closest to that patient plane. The plane's normal volume axis is the axis
  assigned to patient Z / Y / X respectively; the two remaining volume axes
  span the image. Reslicing stays on these native volume axes: no rotation
  into patient space and no extra rotation interpolation.
- **Screen orientation:** flipped/transposed from native axes so that the
  existing radiological convention holds:
  - axial: screen columns increase along patient +X (patient right on screen
    left), screen rows increase along patient +Y (anterior top);
  - coronal: screen columns increase along +X, screen rows increase along -Z
    (superior top);
  - sagittal: screen columns increase along +Y (anterior left, posterior
    right), screen rows increase along -Z (superior top).
  Screen horizontal/vertical use the volume axes assigned to those patient
  axes, with sign flips when the native axis runs opposite the desired screen
  direction.
- **Slice index semantics (canonical anatomical order):**
  - `axial` index 0 = minimum patient Z (most inferior); increases toward +Z.
  - `coronal` index 0 = minimum patient Y (most anterior); increases toward
    +Y (posterior).
  - `sagittal` index 0 = minimum patient X (most patient-right); increases
    toward +X (patient-left).
  - For each plane the index range is `0..count` of the selected normal volume
    axis, which may be `slices`, `rows`, or `cols` depending on the
    acquisition. If that native axis runs opposite the patient axis, canonical
    index `i` maps to native index `count-1-i`. Pre-existing standard axial
    series render identically; this stated rule also defines flipped and
    non-axial acquisitions.
- **MIP:** same plane grids/orientation/indices as `slice`; projects along the
  selected volume normal axis over its native plane centers (z positions for
  the slices axis, uniform centers for columns/rows), takes the maximum
  rescaled value, then windows it.

## D10 — Resampling grid and interpolation

- The output pixel spacing `s` is the smallest positive nominal spacing among
  the three native volume axis spacings (`dx=spacing_mm[2]`,
  `dy=spacing_mm[1]`, `dz=spacing_mm[0]`). Every output pixel is square with
  physical side exactly `s` mm, in every plane, preserving physical aspect for
  anisotropic voxels.
- Output grids run along the two native volume axes spanning the selected
  plane. Each axis extent is its voxel-footprint extent: `count * spacing` for
  uniform columns/rows, and actual extreme slice positions plus half nominal
  spacing at each end for the slices axis (so missing gaps remain gaps).
  Output dimension along a screen axis is `ceil(extent / s - 1e-9)`, at least
  1; screen pixel centers start half a pixel inside the native footprint and
  step by `s` in the screen direction (reversed for negative screen sign).
- Coordinate mapping is directly in native volume-axis millimetres relative to
  the first voxel center: `coord_I/dx`, `coord_J/dy`, and actual
  `z_positions_mm` for K. No patient-space rotation is applied before
  sampling. Interpolation is clamped trilinear sampling of per-slice rescaled
  values, with actual slice positions used for non-uniform K and edge
  replication outside extents. Native-grid-aligned samples reproduce native
  values exactly; a tilted acquisition therefore produces the same native
  resampling as its un-tilted native-axis equivalent rather than an extra
  rotation interpolation.
- Missing-slice gaps remain real physical gaps in K extents and are
  interpolated across actual slice positions.
- To keep hostile/anisotropic input from exhausting memory, rendered images
  are limited to 16384 pixels per dimension and 33,554,432 pixels total; larger
  requests fail with a clear render error.

## D11 — Window/level and PNG

- `--window C,W` requires finite `C` and finite `W > 0`.
- Let `low = C - W/2`, `high = C + W/2`. For rescaled value `v`:
  - `v <= low` -> 0
  - `v >= high` -> 255
  - otherwise `round((v - low) / W * 255)` (round half away from zero),
    clamped to `0..=255`.
- MIP takes the maximum rescaled value first and windows that maximum.
- PNG output is 8-bit grayscale (`ColorType::Grayscale`, `BitDepth::Eight`),
  no ancillary metadata, deterministic for the same input and dependency
  version. Encoding the same image twice produces identical bytes.

## D12 — CLI contract

- Commands and flags match the task contract exactly:
  - `voxel series <dir>`
  - `voxel slice <dir> --series UID --plane axial|coronal|sagittal --index N --window C,W --out f.png`
  - `voxel mip <dir> --series UID --plane P --window C,W --out f.png`
  - `voxel probe <dir> --series UID --voxel x,y,z`
- Flags may be given in any order after `<dir>`; both `--flag value` and
  `--flag=value` are accepted. Missing, duplicate, unknown, or invalid options
  are usage errors.
- `series` writes compact JSON with exactly the contract fields in order plus
  the top-level skipped list:
  `{"series":[{"uid","modality","rows","cols","slices","spacing_mm":[z,y,x],"warnings":[]}],"skipped":[]}`
  followed by a newline (see D18).
- `probe` writes `{"value":<number>,"patient_mm":[x,y,z]}` followed by a
  newline.
- `slice` and `mip` write only the PNG to `--out` and nothing to stdout on
  success. They do not create missing parent directories.
- All failures exit non-zero with a diagnostic on stderr. No stack traces or
  panics are exposed for bad input.

## D13 — Documentation and licence

- README carries a prominent "Not a medical device" notice, build/usage
  instructions, supported scope, exact conventions, and honest limitations
  ("What is not covered").
- Package licence is `MIT OR Apache-2.0`; both `LICENSE-MIT` and
  `LICENSE-APACHE` are included.
- Documentation and tests are built offline (`cargo ... --offline`).

## D14 — Process constraints

- Per the task instruction, no git commands are run. The implementation plan
  is tracked in `docs/superpowers/plans/2026-12-24-medical-volume-engine-plan.md`;
  task checkboxes and rulings/decisions are recorded here and in the plan.
- Implementation follows test-first development: behavior tests are written
  and observed failing before the corresponding production code is added.
- Synthetic DICOM fixtures are generated by test helpers only.

## D15 — Final implementation rulings during execution

- Directory files that are not valid grayscale image objects are reported as
  skipped entries instead of aborted or silently ignored; good series remain
  available. See D6/D18 for the superseding policy.
- Reslicing is no longer restricted to axis-aligned axial stacks; D20
  supersedes this bullet and defines general volume-axis reslicing for any
  orthonormal orientation.
- A single-slice series has no inferable gap; nominal z spacing falls back in
  order to `SpacingBetweenSlices`, `SliceThickness`, then `1.0 mm` (D7).
- `series` on an empty directory succeeds with `{"series":[],"skipped":[]}`; a
  directory containing only non-DICOM/unusable files also succeeds with an
  empty series list and populated `skipped` entries.
- No git commands were run. Plan checkboxes and this decision log are the
  process record instead of commits.

## D16 — Initial verification record (2026-12-24; superseded by D19)

- `cargo test --offline` passed: 57 integration tests across CLI (7), parser
  (12), RLE (6), sequences (7), rendering (12), and volume assembly (13);
  0 failed, 0 ignored.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- Tests were run after the final documentation/formatting changes; no git
  commands were executed at any point.

## D17 — DICOM PS3.6 VR audit and fixture correction

The independent check rejected conformant Explicit VR/RLE files because
`(0020,000E) SeriesInstanceUID` is `UI` in DICOM PS3.6, while the parser
expected `LO` and the synthetic test helper emitted `LO`. The fixture helper
was changed to emit `UI`; the parser was changed to require `UI`; a regression
test now confirms `LO` for `(0020,000E)` is rejected. Every explicit VR
expectation in `src/dicom/parser.rs` was then audited against PS3.6:

| Tag | Name | PS3.6 VR | Parser / fixture |
|---|---|---|---|
| (0002,0010) | Transfer Syntax UID | UI | requires/accepted UI |
| (0008,0060) | Modality | CS | requires/accepted CS |
| (0020,000E) | Series Instance UID | UI | **corrected from LO to UI**; fixture now UI |
| (0020,0013) | Instance Number | IS | requires/accepted IS |
| (0020,0032) | Image Position (Patient) | DS | requires/accepted DS |
| (0020,0037) | Image Orientation (Patient) | DS | requires/accepted DS |
| (0028,0002) | Samples per Pixel | US | requires/accepted US |
| (0028,0008) | Number of Frames | IS | requires/accepted IS |
| (0028,0010) | Rows | US | requires/accepted US |
| (0028,0011) | Columns | US | requires/accepted US |
| (0028,0030) | Pixel Spacing | DS | requires/accepted DS |
| (0028,0100) | Bits Allocated | US | requires/accepted US |
| (0028,0101) | Bits Stored | US | requires/accepted US |
| (0028,0102) | High Bit | US | requires/accepted US |
| (0028,0103) | Pixel Representation | US | requires/accepted US |
| (0028,1052) | Rescale Intercept | DS | requires/accepted DS |
| (0028,1053) | Rescale Slope | DS | requires/accepted DS |
| (0018,0050) | Slice Thickness | DS | requires/accepted DS |
| (0018,0088) | Spacing Between Slices | DS | requires/accepted DS |
| (7FE0,0010) | Pixel Data | OB or OW | accepts both OB and OW |

- All other explicit-VR tags in fixtures now use standard PS3.6 VRs as well
  (for example the `DICOMDIR`-like fixture uses SOP Class UID/SOP Instance UID
  `UI` and File Set ID `CS`).
- The valid explicit VR set covers PS3.6's full list, including `OB`, `OD`,
  `OF`, `OL`, `OV`, `OW`, `SQ`, `SV`, `UC`, `UN`, `UR`, `UT`, `UV`; unknown
  tags with any valid standard VR are skipped.

## D18 — Skipped entries, real hospital-CD folders, and selection errors

- Discovery of findings 2 and 3: directory loading previously aborted the whole
  scan on the first parse or assembly error. The directory scanner now treats
  per-file and per-series failures as data to report, not as a reason to hide
  usable series.
- File-level failures become `{"file": "<base name>", "reason": "..."}`:
  - non-`DICM` files (including PNG output files written beside DICOM files),
  - unreadable files and subdirectories/non-regular entries,
  - truncated/malformed Part 10 files,
  - non-image DICOM objects such as structured reports and `DICOMDIR` (missing
    `PixelData` is reported specifically as not a supported image object),
  - colour/multi-sample secondary captures (reason names `SamplesPerPixel` and
    color/grayscale),
  - unsupported transfer syntaxes such as JPEG (reason names "transfer syntax"
    and the UID).
- Series-level failures (a parsed group that cannot be assembled without
  distorting geometry) become `{"uid": "...", "reason": "..."}`; e.g. a
  two-file localizer with two orientations in one series, duplicate slices,
  gantry tilt, spacing/dimension/modality inconsistency, or multi-frame.
- Ordering is deterministic: file-level skipped entries sorted by file name,
  then series-level skipped entries sorted by UID. `skipped` is always
  present as a top-level member alongside `series`.
- `slice`/`mip`/`probe` select a good series even when other files/series were
  skipped. Selecting a skipped UID fails with non-zero exit and stderr
  `series '<uid>' was skipped: <reason>`; for file-level skips whose UID was
  recovered, the reason is prefixed with the file name and the original
  reason. Selecting an unknown UID still reports not found. No JSON or PNG is
  written on failure.
- If a skipped file's recovered UID matches parsed image files, the group is
  skipped as incomplete rather than assembling geometry from a potentially
  missing slice.
- What real hospital CD folders can contain is covered by this policy:
  `DICOMDIR` is not interpreted and is reported skipped; subdirectories are
  not traversed and are reported skipped; structured reports, colour secondary
  captures, and unsupported compressed syntaxes are reported skipped; the good
  CT/MR grayscale series still list and render by UID.

## D19 — Verification record after independent-check fixes (2026-12-24)

- `cargo test --offline` passed: 63 integration tests across CLI (12), parser
  (13), RLE (6), sequences (7), rendering (12), and volume assembly (13);
  0 failed, 0 ignored.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used. The parser-level VR
  regression was observed RED (`unexpected VR UI for tag (0020,000E)`) before
  the fix; the skip-reporting/selection tests were observed RED against the old
  strict directory loader before the new behavior was implemented.

## D20 — Arbitrary orthonormal orientations and tilt warnings (2026-12-24)

- **Blocking finding:** real MR studies with `ImageOrientationPatient` such as
  `[1, -0.002, 0, 0.002, 1, 0]` (~0.1 degree head turn) listed correctly but
  `slice`/`mip` refused them because `render.rs` required the normal to be +Z
  and row/column directions to be exactly patient-axis aligned, and sampled in
  patient coordinates. Sagittal/coronal acquisitions hit the same restriction.
- **Root-cause fix:** rendering was rewritten to resample along the volume's
  own orthogonal axes. The three native axes are assigned one-to-one to the
  closest patient axes (maximum total |dot product|; lexicographic tie-break
  near 45 degrees); `axial`/`coronal`/`sagittal` select the volume plane whose
  normal axis is assigned to patient Z/Y/X. Output grids use native axes,
  flipped/transposed to the radiological screen convention, with no rotation
  into patient space and thus no extra rotation interpolation.
- **Canonical ordering:** assembly orients the slice normal toward the positive
  assigned patient axis, so native slices are canonically ordered (axial stacks
  still 0 = most inferior). Plane indices follow the canonical rule in D9:
  axial 0 = most inferior (min Z), coronal 0 = most anterior (min Y), sagittal
  0 = most patient-right (min X), increasing along +Z/+Y/+X. The displayed
  index range is the count of the selected normal volume axis.
- **Tilt warning:** series compute max angular deviation between volume axes
  and assigned patient axes; >0.5 degrees (plus `1e-6` degree tolerance) emits
  a warning containing the angle in degrees to three decimals (D7). A 0.1
  degree study does not warn; 0.4 does not; 0.6, 2, 30, and 45-degree cases do,
  tested via library and CLI `series` JSON.
- **Invariants preserved:** pixels remain square at the smallest native spacing
  with physical aspect in all planes for anisotropic voxels; MIP projects
  along the selected volume normal axis on the same grid; gantry tilt/shear
  and duplicate slices remain refused; non-orthonormal orientations refused;
  standard axis-aligned axial rendering output remains byte-identical
  (existing tests unchanged). D9/D10 supersede the previous axis-aligned-only
  rendering rules.
- **Failing tests first:** new tests for the reported 0.1-degree MR IOP, fully
  oblique and 45-degree ties, sagittal and coronal acquisitions (all planes and
  MIPs), flipped-IOP coronal/sagittal index-0 rules, anisotropic sagittal
  acquisition extents, tilt-warning threshold/angle, and CLI tilted
  slice/mip/series were observed RED against the old renderer before
  implementation.

## D21 — Verification record after volume-axis rendering (2026-12-24)

- `cargo test --offline` passed: 73 integration tests across CLI (13), parser
  (13), RLE (6), sequences (7), rendering (18), and volume assembly (16);
  0 failed, 0 ignored.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.
