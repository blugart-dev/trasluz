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
  - `src/dicom/`: Part 10 parser, transfer-syntax dispatch, RLE/PackBits,
    JPEG Lossless (SOF3) decoding.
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
- Nine transfer syntax UIDs are accepted (the first five were initial; D41/D42
  added JPEG DCT and JPEG-LS):
  - `1.2.840.10008.1.2` — Implicit VR Little Endian
  - `1.2.840.10008.1.2.1` — Explicit VR Little Endian
  - `1.2.840.10008.1.2.5` — RLE Lossless
  - `1.2.840.10008.1.2.4.50` — JPEG Baseline (8-bit, SOF0)
  - `1.2.840.10008.1.2.4.51` — JPEG Extended Sequential (8/12-bit, SOF1)
  - `1.2.840.10008.1.2.4.80` — JPEG-LS Lossless
  - `1.2.840.10008.1.2.4.81` — JPEG-LS Near-Lossless
  - `1.2.840.10008.1.2.4.57` — JPEG Lossless Process 14
  - `1.2.840.10008.1.2.4.70` — JPEG Lossless Selection Value 1
- Any other transfer syntax (JPEG 2000, Deflated Explicit VR, Big Endian,
  etc.) fails with a clear unsupported-transfer-syntax error naming the UID.
  JPEG Lossless details are in D22; JPEG DCT/JPEG-LS in D41/D42 and lossy
  labels in D43.
- RLE Lossless uses Explicit VR Little Endian for its dataset and encapsulated
  (undefined-length) Pixel Data. Defined-length Pixel Data under RLE is
  rejected; encapsulated Pixel Data under either uncompressed syntax is
  rejected. JPEG Lossless, JPEG Baseline/Extended, and JPEG-LS likewise require
  encapsulated undefined-length Pixel Data; defined-length data under those
  compressed syntaxes is rejected.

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
  RLE, and JPEG Lossless pixel data and exposes all frames. Volume assembly
  accepts only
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
- **Update (D23):** `voxel series` uses a metadata-only scan that structurally
  validates payloads without reconstructing samples; `slice`/`mip`/`probe`
  reuse the metadata scan to choose and fully decode only the selected series
  and, where possible, only the needed native slice(s). The skipped-entry
  contract and selection-error messages are unchanged.
  - **Update (D41–D43):** JPEG Baseline/Extended, JPEG-LS lossless/near-lossless
    are now also supported; Deflated Explicit VR remains unsupported.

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
  - unsupported transfer syntaxes such as JPEG 2000 or Deflated Explicit VR
    (reason names "transfer syntax" and the UID). JPEG Lossless (D22), JPEG
    Baseline/Extended, and JPEG-LS (D41–D43) are supported; invalid headers/
    tables/dimensions/colour/missing-EOI are skipped with the underlying
    parse/unsupported reason.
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

## D22 — JPEG Lossless Process 14 / SV1 (2026-12-24)

- **Scope:** ITU-T T.81 lossless Huffman (SOF3) decoding for DICOM transfer
  syntaxes `1.2.840.10008.1.2.4.57` and `.70`. Both UIDs use the same decoder
  (predictors 1-7 accepted for both; Selection Value 1 files commonly use
  predictor 1, but accepting all valid predictors is tolerant and harmless).
  Baseline DCT, arithmetic, hierarchical, progressive/differential, and other
  JPEG processes are rejected by the lossless-syntax decoder with a clear
  unsupported/parse reason (separate DCT and JPEG-LS decoders are covered by
  D41/D42).
- **Supported codestream features:** single component with 1x1 sampling,
  precision 2..=16 bits, predictors 1-7, point transform `Al < P`, restart
  intervals whose MCU count is a multiple of the row width (single 1x1
  component => MCU = 1 sample), reset of prediction at each restart interval
  with RST0..RST7 cycling, and `0xFF00` entropy byte stuffing. Reconstructed
  differences use modulo-2^16 arithmetic; category 16 has no extra bits and
  adds 32,768 (equivalent to -32,768 mod 2^16), matching Table H.2.
- **Boundary prediction:** first sample of a scan/restart interval uses
  `1 << (P - Pt - 1)`; the rest of the first row of an interval uses the
  horizontal predictor (Ra) regardless of selected predictor; the first
  column of subsequent rows uses Rb; remaining samples use the selected
  predictor. Point transform shifts reconstructed transformed samples left by
  `Al` and masks to 16 bits.
- **DICOM sample mapping:** the JPEG stream precision does not have to equal
  DICOM `BitsStored`. After lossless reconstruction the existing DICOM
  mask/sign-extension rule (`BitsStored`, `HighBit`, `PixelRepresentation`) is
  applied. This covers real-world files with P=16 codestreams carrying 12-bit
  signed stored samples. `P > BitsAllocated` is rejected as inconsistent.
- **Frame and fragment assembly:** encapsulated undefined-length Pixel Data is
  parsed with the existing BOT/fragment bounds (max 65,536 fragments). Empty
  BOT concatenates fragments and splits sequential JPEG streams by parsing
  SOI..EOI for the expected frame count; non-empty BOT requires one entry per
  frame, first offset 0, strictly increasing entries each pointing at a
  fragment item start, and decodes each grouped frame as exactly one stream.
  Frames may be split across arbitrary fragments; trailing zero/FF padding
  after EOI is accepted, while extra frames or non-padding trailing bytes are
  errors. Multi-frame single-component bitstreams are exposed by the parser;
  volume assembly still refuses multi-frame files as before.
- **Colour/multi-component:** DICOM `SamplesPerPixel != 1` is rejected by the
  common image validation (reason names `SamplesPerPixel` and color/
  grayscale). JPEG SOF3 with `Nf != 1` or SOS with multiple components returns
  `Error::Unsupported` naming multi-component/color and "not supported"; in a
  directory scan this becomes a skipped file entry with that reason.
- **Hostile input / Huffman validation:** DHT validates class/id, code-count
  truncation, empty tables, >256 symbols, code-space oversubscription, and
  lossless DC symbols outside 0..=16 (AC tables are structurally validated
  and ignored). Missing tables, invalid Huffman codes, malformed segment
  lengths, truncated markers/scans, missing/wrong restart markers, predictor
  outside 1..=7, `Al >= P`, precision outside 2..=16, sampling other than
  1x1, dimension mismatch between SOF3 and DICOM Rows/Columns, malformed BOT
  entries, and trailing garbage are errors, never panics or loops. Allocation
  remains bounded by existing pixel/frame/fragment caps. All-ones codewords
  are accepted when canonical code space allows them.
- **Structural metadata validation (performance):** `parse_dicom_metadata`
  validates all metadata, uncompressed pixel length, RLE non-empty fragments,
  and JPEG Lossless headers/tables/dimensions/colour/BOT/fragment mapping and
  scans to a well-formed EOI without reconstructing samples. `voxel series`
  uses this for speed. Full Huffman decoding (and any entropy-code-level error
  not visible from structure) happens when `slice`/`mip`/`probe` decode the
  needed frames. Full `parse_dicom` always performs complete decoding; every
  hostile JPEG test exercises `parse_dicom`.
- **Test-first evidence:** the independent synthetic encoder in
  `tests/common/jpeg.rs` and 11 tests in `tests/dicom_jpeg.rs` were added and
  observed failing (`0 passed; 11 failed`) before the production decoder and
  transfer-syntax integration were implemented. Tests cover predictors 1-7,
  precisions 2-16, both UIDs, signed/Pt/BitsStored combinations, category 16,
  FF00 stuffing, restart cycling/reset, BOT and no-BOT fragmented multi-frame,
  colour/multi-component rejection, bad/missing/truncated DHT, invalid codes,
  every truncated prefix, dimension/header/scan validation, malformed restart
  markers/BOT, and no panics.

## D23 — Performance cleanup and release measurements (2026-12-24)

- **Workload:** `tests/perf.rs` (ignored by default) generates 300 synthetic
  512x512 slices (78,643,200 samples) as a 12-bit JPEG Lossless Process 14 CT
  series with the test encoder, then times the release binary for `series`,
  `slice --plane axial --index 150`, and `mip --plane axial`. All test data is
  generated at run time; nothing is committed. Reproduce with:
  `cargo test --release --offline --test perf -- --ignored --nocapture`.
- **Host:** Windows x86_64 (`rustc 1.98.1`, Intel64 Family 6 Model 167,
  16 logical processors), shared machine whose background load varied (the
  test's own synthetic generation time varied 1.6-7.8 s across runs, so host
  load is not constant). Timings are wall-clock from the integration test.
- **Baseline (before this cleanup, full scan/decode for every command):**
  `series` 10.748 s, `slice` 6.788 s, `mip` 12.389 s.
- **Optimized representative runs:**
  - Faster-load run (generation 1.634 s): `series` 0.138 s, `slice` 0.124 s,
    `mip` 3.604 s.
  - Moderate-load run (generation 2.585 s): `series` 0.131 s, `slice`
    0.216 s, `mip` 4.499 s.
  - Under heavy background contention (generation ~4.7-4.9 s) timings rose to
    roughly `series` 0.8-1.0 s, `slice` 1.0-1.2 s, `mip` 18-21 s; this tracks
    host load, not a code path change. The relative improvements are
    nevertheless clear: `series` avoids all pixel decoding, `slice` decodes
    one native slice instead of 300, and `mip` avoids the previous redundant
    resampling work and bit-by-bit Huffman loop.
- **Obvious waste removed:**
  1. Split parser validation from pixel decoding (`parse_dicom_metadata`);
     `series` now validates metadata and JPEG payload structure without
     reconstructing samples.
  2. Directory metadata scan groups series once and records source file paths
     per ordered native slice; `slice`/`mip`/`probe` fully decode only the
     selected series instead of every series and file in the folder.
  3. `slice` and `probe` with the slices axis as plane normal load/decode only
     the selected native slice (other slices are left unloaded); cross-plane
     slices and MIP load all selected-series slices as required. `Volume`
     validation allows unloaded empty slices, and sampling skips zero-weight
     interpolation neighbours so it never touches unloaded slices when aligned.
  4. JPEG Huffman decoding uses an 8-bit prefix lookup table with fallback
     bit-by-bit for codes >8 bits or near marker boundaries; bit-buffer
     loading/consuming is inlined.
  5. MIP loops depth-slices outermost so each native slice is streamed once
     and maxima are updated in an output buffer; `sample_native` has aligned/
     zero-fraction fast paths avoiding redundant neighbor fetches.
- **Remaining cost:** MIP necessarily decodes all 300 frames (78.6M samples)
  and evaluates 78.6M depth samples; its run remains slower than single-slice
  work. No new dependencies were added.

## D24 — Verification record after JPEG Lossless and performance cleanup

- `cargo test --offline` passed: 85 integration tests across CLI (14), JPEG
  Lossless (11), parser (13), RLE (6), sequences (7), rendering (18), and
  volume assembly (16); 0 failed, 1 ignored (the opt-in release performance
  measurement in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D25 — Parallel loading/rendering, native-axis sampling, and 512x512x133 CT MIP speed (2026-12-24)

- **Goal and rules:** make repeated coronal/sagittal MIP roughly ten times
  faster on a real-scale 512x512x133 CT with JPEG Lossless, using only
  `std::thread` and existing crates, with byte-identical output for every
  plane and orientation. No production code was changed before the output pin
  tests and the baseline profile were recorded.
- **Pin tests first (`tests/render_pin.rs`, `tests/cli.rs`):**
  - `render_outputs_are_pinned_across_planes_and_orientations` pins 54
    FNV-1a-64 digests of rendered bytes/dimensions: 6 synthetic orientation
    fixtures (standard anisotropic non-uniform-z axial stack, flipped-IOP axial
    stack, coronal acquisition, sagittal acquisition, 30-degree oblique stack,
    and 45-degree assignment tie), each with axial/coronal/sagittal first and
    last slices plus MIP, using varied per-slice rescale slope/intercept and a
    non-identity window.
  - `large_mip_outputs_are_pinned_before_parallel_changes` adds 6 large MIP
    digests (32x32x20 standard and oblique stacks) that exercise the parallel
    work path.
  - `cli_png_bytes_are_pinned_for_all_planes_and_orientations` pins 12 raw PNG
    byte digests from the CLI for standard and oblique JPEG Lossless series
    across all three planes, slice and MIP.
  - All pin tables were captured from the pre-optimization implementation
    (placeholder runs observed RED, pinned tables observed GREEN) and remained
    byte-identical after every optimization.
- **Baseline profile first:** synthetic 512x512x133 12-bit JPEG Lossless P14
  CT series, 0.8 mm in-plane spacing, 1.5 mm slice spacing (253.5 mm z extent;
  coronal/sagittal MIP output 512x250), release build, Windows x86_64 Intel64,
  16 logical CPUs. `tests/perf.rs::profile_512x512x133_ct_coronal_sagittal`
  measured:

  | Phase | Baseline |
  |---|---:|
  | Synthetic series generation (for context only) | 1.501 s |
  | `series` metadata scan + metadata assembly | 0.160 s |
  | Raw file reads (133 slices) | 0.026 s |
  | Sequential DICOM parse + JPEG decode | 0.648 s |
  | Full assembly including sample clone | 0.042 s |
  | `render_mip` coronal (512x250, depth 512) | 4.451 s |
  | `render_mip` sagittal (512x250, depth 512) | 9.314 s |
  | Whole CLI `mip coronal` | 5.536 s |
  | Whole CLI `mip sagittal` | 13.635 s |

  Rendering accounted for roughly 80-97% of the whole command wall time;
  sequential reading/decoding/assembly was about 0.7 s and metadata scanning
  about 0.16 s. Sagittal was worse than coronal because the old general
  per-sample sampler recomputed divisions, clamps, floors and z
  `partition_point` for every pixel/depth sample while striding poorly through
  memory.
- **Changes implemented:**
  1. **Native-axis direct sampling with exact arithmetic preservation:** for
     each plane, screen axis coordinates and depth coordinates are converted
     once to precomputed native-axis `AxisSample { index0, index1, fraction }`
     values using the same divisions, NaN handling, clamping, floor/min and
     non-uniform-z `partition_point`/fraction arithmetic as the old
     `sample_native`. A direct `sample_axes` evaluates the same trilinear
     combination and rescale expression in the same branch/order, including
     the tiny non-zero fractions that floating-point coordinate division can
     produce; no geometry work is redone per pixel or per depth sample. The
     loaded-slice fast path indexes raw samples directly; the unloaded
     metadata-volume fallback keeps the old zero-sample behaviour.
  2. **Parallel rendering with `std::thread::scope`:** output rows are split
     into disjoint row chunks across `available_parallelism()` threads when
     the MIP work exceeds a small threshold (10,000 depth samples). Each
     thread writes disjoint output pixels, so results are deterministic; no
     shared mutable state or cross-thread reduction is used. MIP loops use
     precomputed axis roles per plane/axis permutation.
  3. **Parallel loading/decoding:** a scoped `parallel_map` worker helper
     processes selected-series files concurrently (read + `parse_dicom` +
     JPEG decode), preserves input-order slice placement and first-error
     determinism, and moves decoded sample vectors into the volume instead of
     cloning them. Directory metadata/full scanning uses the same per-file
     parallel map while preserving sorted, deterministic `files`/`skipped`
     ordering and UID skip reasons.
  4. **No unselected-series decoding:** `load_selected_series_metadata` now
     scans candidate files with the bounds-checked `extract_series_uid` fast
     path and only parses metadata/assembles files whose recovered UID matches
     the requested series. Unselected series are not decoded, structurally
     validated, or assembled for `slice`/`mip`/`probe`; the `series` command
     retains its full metadata-only structural validation of the directory.
  5. **Assembly:** selected-series metadata assembly still happens before
     pixel loading; pixel slices are inserted into the already ordered native
     slice table.
- **After timings on the same synthetic profile workload (final runs):**

  | Measurement | After run A | After run B |
  |---|---:|---:|
  | `series` metadata scan + assembly | 0.030 s | 0.024 s |
  | Raw reads | 0.017 s | 0.017 s |
  | Sequential parse+decode (profile reference only; CLI now parallel) | 0.358 s | 0.362 s |
  | `render_mip` coronal | 0.145 s | 0.160 s |
  | `render_mip` sagittal | 0.103 s | 0.110 s |
  | Whole CLI `mip coronal` | 0.281 s | 0.356 s |
  | Whole CLI `mip sagittal` | 0.214 s | 0.213 s |

  Whole-command speedups versus the baseline profile: coronal 5.536 s ->
  0.281-0.356 s (~15-20x), sagittal 13.635 s -> 0.213-0.214 s (~64x).
  Rendering itself dropped from 4.451 s to 0.145-0.160 s (coronal) and from
  9.314 s to 0.103-0.110 s (sagittal). Remaining coronal CLI time is now
  roughly balanced among parallel load/decode, metadata scan, direct render
  and process/PNG overhead; sagittal is slightly below coronal/within host
  variance. Shared-host load still varies between runs, so these are
  representative measured runs rather than a hard guarantee on other
  hardware.
- **Output equivalence:** all 54 orientation/plane pin hashes, 6 large MIP pin
  hashes and 12 CLI PNG byte hashes stayed green through the change. Tests
  were run with `cargo test --offline`, `cargo clippy --offline --all-targets
  -- -D warnings` and `cargo fmt --check`.
- **Honest limitations:** timings are from a synthetic series and this
  machine; parallel scaling depends on available cores and disk cache. The
  direct sampler deliberately reproduces the old floating-point arithmetic
  (including tiny fractions) rather than snapping aligned coordinates, to
  guarantee byte-identical PNGs; this leaves some branch overhead compared
  with a mathematically idealized aligned path. Pin coverage spans six
  representative orientation/spacing fixtures plus CLI standard/oblique
  series, not exhaustive random volumes. Rendering still uses CPU trilinear
  sampling and PNG encoding; no GPU or libjpeg dependency is used.

## D26 — Verification record after parallel rendering and loading (2026-12-24)

- `cargo test --offline` passed: 88 integration tests across CLI (15), JPEG
  Lossless (11), parser (13), RLE (6), sequences (7), rendering (18), render
  pinning (2), and volume assembly (16); 0 failed, 2 ignored (the opt-in
  release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D27 — Read-only MCP stdio server (2026-12-24)

- **Entry point / transport:** `voxel mcp <root-dir> [--max-size N]` runs a
  single-client stdio MCP server using newline-delimited JSON-RPC 2.0 (one
  compact JSON object per line). Only protocol responses are written to
  stdout; startup diagnostics go to stderr via the existing CLI error path.
  Inbound lines are capped at 8 MiB (oversized line -> JSON-RPC parse error,
  then continue). JSON-RPC batching arrays are rejected with invalid request
  `-32600`, consistent with the current MCP specification removing batching.
- **Protocol support:** implemented with `serde_json` only:
  - `initialize` negotiates `protocolVersion` against supported versions
    `2025-11-25`, `2025-06-18`, `2025-03-26`, and `2024-11-05` (echoes a
    supported requested version, otherwise returns latest `2025-11-25`), and
    returns `capabilities: {tools:{}}`, `serverInfo {name:"voxel", title,
    version}`, and a privacy/usage `instructions` string.
  - `notifications/initialized` and all other JSON-RPC notifications produce no
    output; `ping` returns `{}`.
  - `tools/list` returns the five tool definitions with JSON Schema object
    input schemas, descriptions, titles, and read-only annotations
    (`readOnlyHint: true`, `destructiveHint: false`, `idempotentHint: true`,
    `openWorldHint: false`). Canonical tool names are `list_series`,
    `render_slice`, `render_mip`, `probe_voxel`, and `region_statistics`;
    common dash/camel aliases are also accepted by `tools/call`.
  - Protocol errors use JSON-RPC codes `-32700` parse, `-32600` invalid
    request, `-32601` method not found, and `-32602` invalid params (missing/
    wrong-type tool arguments, invalid enum/window, unknown tool). Operational
    tool failures (path confinement, missing series, render/region errors) are
    returned as normal MCP tool results with `isError: true` and text content.
    Malformed lines/requests never terminate the server; EOF exits cleanly.
- **Tools and result contracts:**
  - `list_series {directory?}` -> text JSON
    `{directory, series:[SeriesSummary], skipped:[SkippedEntry]}` from the
    existing metadata-only scan (never decodes pixels). Skipped files/series
    and their reasons are preserved.
  - `render_slice {directory?, series_uid, plane, index, window?/window_preset?
    /window_center+window_width?, max_size?}` and
    `render_mip {directory?, series_uid, plane, window?... , max_size?}` return
    MCP content: an `image` item (`mimeType: "image/png"`, standard base64 of
    in-memory PNG) plus a `text` item containing JSON metadata with `plane`,
    `index` (integer for slice, `null` for MIP), `width`, `height`,
    `size:{width,height}`, `mm_per_pixel`, `window`, structured `screen_edges`
    (patient direction name + DICOM edge code R/L/A/P/S/I),
    `screen_edge_codes`, and `patient_directions`. Patient directions are
    derived from the actual volume axis assignment, axis sign, and screen
    signs, so flipped/oblique/coronal/sagittal acquisitions are described
    correctly.
  - `probe_voxel {directory?, series_uid, x, y, z}` (also accepts `voxel:
    "x,y,z"`) -> text JSON `{value, patient_mm}` in rescaled units / LPS mm.
  - `region_statistics {directory?, series_uid, slice, shape, ...}` computes
    min, max, mean, population standard deviation (`standard_deviation` and
    alias `std_dev`), count, and `area_mm2` in rescaled units on a native
    sorted slice. Rectangles use 0-based pixel indices `x,y,width,height` or
    `x0,y0,x1,y1`, must fit inside slice dimensions, and have area
    `width*height*dx*dy`. Circles use pixel centers `center_x,center_y` with
    either pixel `radius` (sample pixels inside pixel-space circle; area
    `pi*r^2*dx*dy`) or physical `radius_mm` (sample physical distance using
    `dx,dy`; area `pi*r_mm^2`). Output also includes `pixel_spacing_mm`.
- **Windows:** named presets `lung` (-600/1500), `soft-tissue` (40/400),
  `bone` (400/1800), `brain` (40/80); names are case-insensitive and
  `soft_tissue`/`soft tissue` are accepted. Explicit `C,W` string, window
  object `{center,width}`/`{preset}`, or `window_center`+`window_width` are
  accepted. With no window supplied, the default is chosen by modality: CT
  (and other non-MR modalities) -> `soft-tissue`, MR -> `brain`. The response
  reports `window.source` (`explicit`/`preset`/`modality_default`),
  `name`/`preset`, and `modality` for defaults.
- **Image size cap:** default 768 px on the long side, configurable per call
  (`max_size`, 1..=16384) or server default (`--max-size` / `--max-image-size`).
  Instead of post-resizing an already windowed PNG, new crate-internal
  `render_slice_capped`/`render_mip_capped` compute a coarser square pixel
  size `s'` via the existing geometry/extent/`output_dim` rules until both
  output dimensions are <= max_size, then sample directly at `s'`.
  `mm_per_pixel` is the exact `s'` used for the returned PNG; base images
  within the cap take the original uncapped path. Existing public
  `render_slice`/`render_mip` and CLI paths are unchanged, and all render/CLI
  byte pins remain green.
- **Confinement / read-only / privacy:** root is canonicalized and checked as
  a directory at startup. `directory` arguments are parsed as relative paths:
  `..`, root/prefix components (absolute paths, Windows drive/UNC paths), NUL
  bytes, and any symbolic link or reparse point in any component are rejected;
  each component is checked with `symlink_metadata` (including Windows
  `FILE_ATTRIBUTE_REPARSE_POINT`), the final path must be a directory, and its
  canonical path must start with the canonical root. Directory scanning is
  flat and existing symlink entries are not followed. No MCP code writes files
  or uses the network. The parser only reads the image/series tags already
  supported; responses/errors never include PatientName, PatientID, or
  PatientBirthDate. A sentinel-tag test verifies those strings are absent from
  list/render/probe/region responses and errors (burned-in pixel text and
  filenames are not automatically redacted; README warns explicitly that
  images/results go to the model provider).
- **Caching / unselected series:** `McpServer` caches fully decoded `Volume`s
  in `HashMap<(canonical directory, series_uid), Volume>`. First use loads
  all slices for that UID via the existing selected-series parallel loader;
  subsequent render/probe/region calls use the cached volume without reading
  or decoding files (tested by deleting a source slice after the first call
  and repeating probe/render successfully). Selected-series discovery filters
  by `extract_series_uid` before parsing/assembling, so unselected series are
  never decoded or structurally payload-validated for MCP volume tools.
- **Test-first evidence:** `tests/mcp.rs` (5 integration tests) was written
  first and observed failing before the command/implementation existed. It
  covers initialize/version negotiation, notifications having no response,
  ping, malformed JSON/invalid request/unknown method/unknown tool/missing
  arguments/error recovery, tool schemas and annotations, list_series with
  skipped reasons, patient-field non-disclosure, render slice/MIP PNG pixels
  and metadata, all plane edge directions, window presets/defaults including
  MR, image capping and server `--max-size`, probe, rectangle/circle/radius_mm
  region stats with rescale and area, path traversal/absolute/link refusal,
  cache behavior, and no files written beside inputs.
- **Limitations:** single stdio client, no authentication/TLS, no MCP
  resources/prompts/subscriptions/logging, no write or network tools, no
  outputSchema/structuredContent (content items carry image + JSON text), no
  built-in de-identification/OCR redaction of burned-in text or filename
  sanitization, unbounded in-memory cache for process lifetime, population
  standard deviation only, MR default window is a heuristic (`brain`), and
  window presets are conventional adult CT values rather than
  clinically validated settings.

## D28 — Verification record after MCP server (2026-12-24)

- `cargo test --offline` passed: 93 integration tests across CLI (15), MCP
  (5), JPEG Lossless (11), parser (13), RLE (6), sequences (7), rendering
  (18), render pinning (2), and volume assembly (16); 0 failed, 2 ignored
  (opt-in release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D29 — MCP defect fixes: non-CT auto window and host-path sanitization (2026-12-24)

- **Defect 1 — non-CT default window:** driving `voxel mcp` with a real T1 MR
  (values 0-1853) produced the CT `brain` preset (C=40, W=80), saturating the
  image. CT presets are Hounsfield values and are not meaningful for other
  modalities.
  - For non-CT series, the default window is now derived from the loaded
    volume's own rescaled values: 2nd and 98th percentiles (linear
    interpolation between order statistics), center `(p2+p98)/2`, width
    `p98-p2`, robust to extreme outliers; degenerate zero width is clamped to
    1.0. To bound memory/time on large volumes, >1,000,000 samples use a
    deterministic evenly spaced subsample capped at ~1,000,000 values. The
    result is reported as `window.source = "auto"`, `name`/`preset = "auto"`,
    and includes the series `modality`, and is cached alongside the loaded
    volume in `CachedVolume` so repeated calls stay fast.
  - CT (modality `CT`, case-insensitive trimmed) with no window still defaults
    to the CT `soft-tissue` preset (`source: "modality_default"`).
  - The CT Hounsfield preset names (`lung`, `soft-tissue`, `bone`, `brain`)
    are now rejected for any non-CT series with a JSON-RPC invalid-params
    (`-32602`) message naming the preset, that it is a CT Hounsfield preset,
    and the series modality, directing the caller to explicit `C,W` or auto.
    Explicit numeric windows remain allowed for all modalities.
  - Tests added first (`mcp_non_ct_auto_window_ignores_outliers_and_rejects_ct_presets`)
    and observed RED (old response was `modality_default`/`brain` 40/80)
    before implementing. The test verifies robust 2/98 percentile center/width
    against independently computed quantiles despite 60,000-valued outliers,
    non-saturated PNG pixels, repeated-call stability, preset rejection for all
    four names, and explicit-window success.
- **Defect 2 — absolute host path leakage:** tool errors such as unknown
  series included the canonical absolute directory (`\\?\C:\Users\...\root\ct`).
  - Added `McpServer::sanitize_text`/`sanitize_value`: every tool result and
    JSON-RPC error message is scrubbed so occurrences of the canonical root
    path (and its Windows verbatim-prefix-stripped form) are replaced with
    `.`, rewriting paths under the root as relative paths and removing
    anything at or above the root. Image `data` base64 is skipped during value
    scrubbing so PNG bytes are never altered. `list_series` payloads are
    scrubbed before JSON serialization (so escaped path strings are caught),
    and tool error/result text is scrubbed again at the protocol boundary.
    JSON-RPC `id` values are echoed verbatim as required by the protocol.
  - Confinement behavior is unchanged (relative paths only; `..`, absolute/
    prefix/root components, NUL, and symlinks/reparse points rejected; canonical
    prefix check), but no response can now reveal the host root or its
    ancestors.
  - Tests added first (`mcp_errors_and_results_never_leak_paths_above_root`)
    and observed RED (unknown-series error contained the canonical root path)
    before implementing. The test covers unknown-series errors for
    render_slice/render_mip/probe_voxel/region_statistics, directory errors,
    out-of-range index errors, and successful render/probe/list_series
    responses, checking raw root, canonical root, parent path, and Windows
    verbatim-path needles are absent while useful relative/UID context remains.
- **Documentation:** README MCP window/preset/auto behavior and path
  sanitization updated; this decision supersedes the MR-default-brain wording
  in D27.

## D30 — Verification record after MCP defect fixes (2026-12-24)

- `cargo test --offline` passed: 95 integration tests across CLI (15), MCP
  (7), JPEG Lossless (11), parser (13), RLE (6), sequences (7), rendering
  (18), render pinning (2), and volume assembly (16); 0 failed, 2 ignored
  (opt-in release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D31 — Independent-review defect fixes across parser, geometry, rendering, CLI, and MCP (2026-12-24)

All 14 items were driven by failing regression tests added before the fixes
(observed RED in the relevant test binaries, then GREEN). No behavior is
silently guessed: unreadable/unassemblable data fails or is reported, and
unsupported encodings are refused with clear reasons.

1. **Unreadable selected-series files:** the specialized selected-series scan
   now treats any regular file `fs::read` I/O error as a fatal selection error
   (naming the file and refusing partial assembly), because its UID cannot be
   checked. Directory scans record the file-level skip and also refuse to
   assemble any parsed series from that directory as complete (series-level
   skipped with the unreadable-file reason). Tests lock a selected slice and
   require `mip`/`probe` to exit non-zero with no output/partial picture.
2. **MCP downscale quality:** capped MCP rendering now renders the full native
   image first and, when the long side exceeds the cap, downsamples in memory:
   MIP uses footprint **max pooling** (preserving small bright objects), and
   slices use weighted **area averaging** (anti-aliased, no point-sampling
   aliasing). The target grid still comes from the capped square-spacing
   geometry, so `mm_per_pixel` matches the returned PNG. Tests pin a single
   bright voxel in 1024x1024 retaining max 255 at `max_size=768` and a 4x4 ->
   3x3 slice area result (143, not point-sampled).
3. **MONOCHROME1:** parser now reads `(0028,0004) PhotometricInterpretation`
   (default MONOCHROME2 when absent/empty), stores `monochrome1` on parsed
   images/volumes (mixed polarities in one series are refused), and render
   inverts the final windowed display byte (`255 - level`) for slices and MIPs
   (stored max is still taken before inversion for MIP). Tests cover MONOCHROME1
   slice and MIP pixels; MONOCHROME2 paths and existing pins remain unchanged.
4. **Circle statistics area:** `area_mm2` is now always the measured pixel area
   `count * dx * dy` (rectangle, pixel-radius circle, and `radius_mm` circle),
   including circles clipped by the slice border. Tests updated/added for
   inside, `radius_mm`, and corner-clipped circles (`count=6`, area 36 mm2).
5. **Zero-length optional values:** empty/whitespace values for `InstanceNumber`
   (`IS`) and `SliceThickness`, `SpacingBetweenSlices`, `RescaleSlope`,
   `RescaleIntercept` (`DS`) are treated as absent (defaults/None) in both
   Explicit and Implicit VR. Tests parse and assemble a file with all five empty.
6. **Oblique/rounded stack tolerance:** in-plane drift tolerance is now
   `max(1e-3 mm, 0.03 * min(pixel_spacing), 0.01 mm rounding allowance)` so
   rounded real stacks (2-decimal 20-degree oblique, GE coronal MR
   0.0012 mm on 0.47 mm pixels) assemble while real shear (e.g. 0.4 mm on
   0.47 mm pixels and existing 1 mm gantry-tilt fixture) remains refused.
7. **Typical slice gap and aggregated warnings:** when `SpacingBetweenSlices` is
   absent or inconsistent, nominal z spacing is the median actual gap (PET
   gaps 3.27/3.29/3.19 -> 3.27). Missing-slice warnings aggregate when multiple
   gaps exist; non-uniform spacing deviations produce one aggregate warning
   (count, gap range, nominal). The 267-slice PET fixture now reports 3.27 and
   one warning instead of 3.19 and 265 warnings. Because nominal z changes for
   non-uniform synthetic stacks, the six non-uniform `axial_flipped_iop`
   coronal/sagittal render-pin hashes were intentionally updated to the
   corrected geometry; uniform/CLI PNG pins stayed byte-identical.
8. **Modality LUT / PALETTE COLOR:** parser detects `(0028,3000) Modality LUT
   Sequence` presence and row/photo values other than MONOCHROME1/2, returning
   `Error::Unsupported` with clear reasons; directory scans skip those files
   with those reasons and selecting their UID fails as skipped. Tests cover
   parser and CLI.
9. **Non-positive slice hints:** non-positive/non-finite `SliceThickness` or
   `SpacingBetweenSlices` entries are ignored (positive consistent remaining
   hints may still be used) with a warning; slice positions remain the source
   of geometry. Tests cover both invalid hint types and expected spacing from
   positions.
10. **Legal UN encodings:** `expect_vr` accepts `UN` for known tags and decodes
    the value according to the tag (including PixelData); explicit private `UN`
    with undefined length is parsed/validated as an Implicit VR Little Endian
    sequence in both top-level and nested skip paths. Tests cover known
    metadata/PixelData as `UN` and a private undefined-length `UN` sequence.
11. **MCP image-to-voxel mapping:** render metadata now includes comprehensive
    `image_mapping`: pixel-center convention, returned width/height/mm per
    pixel, screen axes and direction signs, fixed normal projection mode/index,
    fractional `origin_voxel`/`column_step_voxel`/`row_step_voxel`,
    `origin_axis_mm`/steps, patient-space affine origin/steps, native pixel
    spacing, and `slice_positions_mm` (with `voxel_affine_exact` false when a
    non-uniform slice stack is a screen axis). Tests pin a prone-like flipped
    anisotropic, downscaled slice (`row_dir=-X`, 4x4 output): axes, directions,
    origins and steps including patient-space mapping.
12. **MCP cache revalidation and memory budgets:** each cache lookup computes a
    deterministic directory fingerprint (entry names, kinds, sizes,
    modification timestamps); any change removes/reloads the entry instead of
    serving stale data (tested by in-place content update and slice removal;
    old delete-keeps-cache expectation was replaced). Decoded-volume memory is
    estimated as `rows*cols*slices*4` before decoding and checked against a
    per-volume budget (default 512 MiB) and total cache budget (default
    1024 MiB); `--max-volume-mb`, `--max-cache-mb`, and
    `VOXEL_MCP_MAX_VOLUME_MB`/`VOXEL_MCP_MAX_CACHE_MB` configure them. Budget
    violations return clear tool errors before allocation; cache accounting
    subtracts invalidated entries. Tests exercise per-volume and cache-limit
    errors and successful cache retention of another volume.
13. **Missing-slice warnings:** CLI `slice` and `mip` now write every volume
    warning (`warning: ...`) to stderr after successful rendering; MCP render
    metadata text includes a top-level `warnings` array. Tests verify both
    paths report missing-slice warnings while still producing the PNG.
14. **Clear refusal reasons:** optional spacing-hint consistency is checked
    after cross-slice orientation consistency, and the orientation error now
    says “mixed orientations across slices” (3-plane localizer reports this, not
    SpacingBetweenSlices). Enhanced multi-frame objects (per-frame/shared
    functional groups or multiframe without top-level geometry) return an
    explicit `Error::Unsupported` enhanced-multiframe message instead of
    “missing PixelSpacing”; parser test covers it.

- **Documentation:** README updated for all behaviors, MCP mapping/cap/budgets/
  revalidation, per-modality windows, warnings, and honest limitations;
  `docs/decisions.md` D31 supersedes earlier circle-area, cap-resampling,
  gap-spacing, and cache-staleness statements where applicable.

## D32 — Verification record after independent-review defect fixes (2026-12-24)

- `cargo test --offline` passed: 112 integration tests across CLI (18), MCP
  (11), JPEG Lossless (11), parser (18), RLE (6), sequences (7), rendering
  (19), render pinning (2), and volume assembly (20); 0 failed, 2 ignored
  (opt-in release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D33 — Gantry-tilted CT / sheared stack support (2026-12-24)

Previously any in-plane slice-origin drift beyond the rounding tolerance was
refused. Routine head CT uses gantry tilt (for example GE 22 degrees and
Toshiba -21.5 degrees, about 2 mm in-plane offset per slice), so linear
in-plane shear is now modeled explicitly. Tests were written first and observed
RED before implementation.

- **Assembly/detection (`src/volume.rs`):** after sorting by true normal
  projection, each slice's actual origin is decomposed in the common
  orthonormal basis `(row_dir, col_dir, normal)` into normal position
  `z_positions_mm` and in-plane drift `(drift_row, drift_col)`. When maximum
  drift exceeds the existing pixel/rounding tolerance (`max(1e-3 mm,
  0.03*min(pixel_spacing), 0.01 mm)`), a least-squares single-shear slope
  through the first slice is fitted (`drift = slope * z`). If any slice
  residual exceeds that tolerance, assembly fails as irregular offsets (no
  single gantry-tilt shear). Small in-tolerance residual stacks take the
  original non-tilted path, preserving all existing output bytes and pins.
- **True positions:** `Volume` stores a `GantryTilt` with signed angle,
  magnitude, slope in `[row_dir, col_dir]` mm/mm, actual per-slice drifts, and
  actual sorted ImagePositionPatient origins. `probe.patient_mm` for a tilted
  stack is the true slice origin plus native in-plane voxel offsets. Variable
  slice spacing with tilt is fitted/positioned using true normal positions
  (never compressed to index spacing); missing/non-uniform warnings continue
  to work alongside the tilt warning.
- **Tilt warnings:** a linear shear appends a warning such as
  `gantry tilt 22.000 degrees (magnitude 22.000 degrees): slice origins drift
  in-plane at 0.400 mm per mm along the slice normal; axial slices remain
  acquired pixels, coronal/sagittal/MIP views are shear-corrected by in-plane
  interpolation`. The signed angle follows the dominant drift component along
  row_dir/col_dir; both signed and magnitude values are printed to three
  decimals. `series` summaries, CLI `slice`/`mip` stderr, and MCP render
  metadata `warnings` all carry it automatically from volume warnings.
- **Native acquired slices:** axial slices (plane normal = native slice axis K)
  keep the original acquired-grid rendering path unchanged: no in-plane shear
  resampling, no background masking, and pixel values are acquired pixels
  (windowed as usual). Probe values and ROI statistics likewise stay on
  untouched native slices.
- **Shear-corrected views (`src/render.rs`):** for tilted stacks, coronal,
  sagittal, and all MIP views use a virtual unsheared grid. Each sampled point
  `(I,J,K)` corresponds to acquired slice `k` at raw coordinates
  `((I - drift_row[k])/dx, (J - drift_col[k])/dy)` with bilinear in-plane
  interpolation; an in-plane footprint check (`[-0.5, count-0.5]`) rejects
  points outside acquired data. Coronal/sagittal vertical interpolation across
  true normal positions uses available valid slices; MIP skips invalid samples
  entirely (never treats background as a value and never clamps outside data
  into the max). Output footprint bounds along I/J are the union of all shifted
  acquired slice footprints (`min/max drift + count*spacing`), so nothing is
  cropped; MIP depth coordinates along a sheared in-plane normal span the union
  of shifted slice centers. Outside-data pixels are background `0`; MONOCHROME1
  inversion/windowing is not applied to background. Native axial slice output
  sizes/grids and canonical plane index rules/ranges remain as documented;
  axial/coronal/sagittal ordering and screen orientation rules are unchanged.
  Non-tilted volumes take the original render functions byte-for-byte.
- **Mapping (`src/render.rs`, `src/mcp.rs`):** native tilted axial slice
  mapping keeps acquired voxel indices and adds that slice's actual drift to
  patient mapping (`origin_patient_mm` is the true pixel patient position).
  Tilted render metadata additionally includes `gantry_tilt_deg`,
  `shear_slope_mm_per_mm`, `shear_corrected`, `slice_drift_mm`,
  `slice_origins_mm`, and `background_outside_data` (only when tilted, so
  non-tilted metadata JSON stays unchanged). Corrected views map through the
  virtual grid with `voxel_affine_exact: false` to flag the slice-dependent
  raw-voxel conversion.
- **Tests added/updated:** volume assembly/probe/true positions for positive and
  negative shear, variable spacing with tilt, irregular offsets refused, and the
  previous 2-slice "real shear refused" test updated to distinguish linear
  shear (accepted) from irregular offsets (refused); render tests for untouched
  native axial slices, shear-corrected sagittal/coronal in-plane interpolation
  along both axes, background masking, MIP gap masking/no clamping, and
  corrected coronal/sagittal MIPs; CLI series/probe/axial slice/MIP/coronal/
  sagittal warnings and output extent tests; MCP tilt warning, true probe
  patient positions, and axial per-slice mapping test.

## D34 — Verification record after gantry-tilt support (2026-12-24)

- `cargo test --offline` passed: 122 integration tests across CLI (19), MCP
  (12), JPEG Lossless (11), parser (18), RLE (6), sequences (7), rendering
  (24), render pinning (2), and volume assembly (23); 0 failed, 2 ignored
  (opt-in release perf/profile tests).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- Non-tilted render pins and CLI PNG pins stayed byte-identical. No new
  dependencies and no git commands were used.

## D35 — Enhanced multi-frame objects, functional groups, and volume splitting (2026-12-24)

- **Scope:** Enhanced CT, MR (including multiple dimensions), and PET
  multi-frame objects are supported in all five transfer syntaxes already
  supported (Explicit/Implicit VR Little Endian, RLE Lossless, JPEG Lossless
  Process 14 and SV1). The failing tests in `tests/enhanced.rs` were finished
  first and observed failing before implementation.
- **Functional-group parsing (`src/dicom/parser.rs`):** top-level
  `SharedFunctionalGroupsSequence` `(5200,9229)`,
  `PerFrameFunctionalGroupsSequence` `(5200,9230)`,
  `DimensionIndexSequence` `(0020,9222)`, and
  `DimensionOrganizationSequence` `(0020,9221)` are parsed structurally for
  defined and undefined lengths, Explicit and Implicit VR, with the existing
  sequence depth limit (64) and checked bounds. Inside functional groups the
  parser reads PixelMeasures `(0028,9110)`, PlanePosition `(0020,9113)`,
  PlaneOrientation `(0020,9116)`, PixelValueTransformation `(0028,9145)`,
  FrameVOILUT `(0028,9132)`, FrameContent `(0020,9111)`, MR Echo `(0018,9114)`,
  MR Diffusion `(0018,9117)`, and MR Image Frame Type `(0018,9226)`, plus the
  corresponding top-level classic descriptors (echo, echo numbers, diffusion
  b-value/gradient, acquisition/temporal position, inversion/trigger/frame
  reference/phase cardiac fields, frame/image type). Shared values are applied
  first and per-frame values override them field by field; top-level fields
  are the lowest-priority fallback. Each frame gets one `FrameMetadata`
  (geometry, pixel spacing, slice thickness/spacing hints, rescale,
  window/level, dimension values, stack/in-stack/temporal, MR/PET descriptors).
  The per-frame functional-group item count must equal `NumberOfFrames`
  (default 1); mismatches return `Error::Unsupported` naming frames and items.
- **Legacy multi-frame without per-frame geometry:** a multi-frame object with
  no functional groups and missing top-level position/orientation/pixel
  spacing (for example multi-frame ultrasound or XA) fails with an explicit
  unsupported multi-frame-without-positions reason; directory scans report it
  as a skipped file. Classic multi-frame files with only top-level geometry
  still parse but remain refused by volume assembly (existing behavior).
- **Bounded/hostile input:** limits are `MAX_FRAMES = 65_535`,
  `MAX_DECODED_SAMPLES = 16_777_216`, `MAX_FG_ELEMENTS_PER_ITEM = 2048`,
  `MAX_FG_SEQUENCES_PER_ITEM = 256`, nested functional-group sequence items
  at most 16, dimension indices at most 256, and sequence nesting depth 64;
  all reads use checked bounds and prefix truncation is tested without
  panics. Metadata-only scans parse functional groups and frame metadata
  without reconstructing samples.
- **Volume splitting (`src/volume.rs`):** candidates are expanded per frame
  for enhanced objects and grouped by a deterministic `VolumeKey`:
  non-spatial dimension index values (slice/in-stack dimensions excluded),
  orientation (for enhanced frames only), frame/image type, echo/effective
  echo/echo numbers, diffusion b-value/gradient, inversion/trigger/frame
  reference/cardiac phase, acquisition/temporal identifiers, stack ID, and
  other per-frame descriptors. Slice position is never a split key. Classic
  interleaved multi-echo, diffusion, and dynamic/phase series split through
  the same descriptors. Classic files are intentionally not split on
  orientation so mixed-orientation localizers remain refused as before.
  Single-result series keep their original UID and omit `description`
  (classic output stays byte-identical). Series producing multiple volumes get
  stable derived UIDs `<original>#<fnv1a64-hex>` and an optional JSON
  `description` listing only the fields that vary between volumes. Selecting a
  split volume decodes only the file/frame mappings for that volume; selecting
  the original UID of a split series reports the derived UIDs to choose from.
  Each split volume uses per-frame geometry, rescale, positions, and frame
  samples (metadata-only volumes keep empty samples until selected).
- **Test corrections during completion:** two mistakes in the previously
  written `tests/enhanced.rs` were corrected: the enhanced-CT probe expected
  raw sample 10 instead of the row-major index-4 sample 14 (expected value is
  now `14*2+10 = 38`), and the dynamic-phase fixture wrote its files to the
  diffusion directory instead of `dynamic_dir`. The file also disables
  dead-code warnings for its unused helper/constants so clippy `-D warnings`
  passes.
- **Documentation:** README updated for functional groups, splitting rules,
  derived IDs/descriptions, legacy multi-frame skip, bounds, and honest
  limitations (per-frame VOI window is metadata only; VOI LUT data/padding are
  not applied).

## D36 — Verification record after enhanced multi-frame support (2026-12-24)

- `cargo test --offline` passed: 131 integration tests across CLI (19), JPEG
  Lossless (11), parser (18), RLE (6), sequences (7), enhanced (9), MCP (12),
  rendering (24), render pinning (2), and volume assembly (23); 0 failed, 2
  ignored (opt-in release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D37 — Classic/enhanced splitting by geometry first; functional-group VR audit (2026-12-24)

- **Defect 1 — classic splitting regression:** D35 grouped every classic series
  by all descriptor attributes, so ordinary single volumes whose attributes
  vary per slice (whole-body PET `AcquisitionNumber`/`FrameReferenceTime`, a
  gantry-tilted head CT acquisition counter) were shattered into one-slice
  pieces. The new rule checks geometry first: if all candidates share one
  orientation (within the existing tolerance) and have unique positions along
  the oriented slice normal (spacing > `1e-4 mm`), the series stays one volume
  with its original `SeriesInstanceUID`, regardless of any other attributes.
  Splitting is attempted only when the candidates cannot be one volume
  (duplicate positions or inconsistent orientations). Attributes that merely
  vary from slice to slice therefore never split a volume. The enhanced path
  uses the same geometry-first check, with orientation included as an enhanced
  geometry descriptor so enhanced files with mixed orientations still split
  when valid unique-position volumes result; classic mixed-orientation
  localizers remain refused as before.
- **Choosing split attributes:** when splitting is required, all varying
  descriptor labels are partitioned first and labels are greedily removed while
  every resulting group remains a valid single volume (consistent orientation
  and unique positions). Each removal chooses the partition with the fewest
  groups, then prefers removing the lower-priority label, yielding the coarsest
  irredundant attribute set instead of all varying attributes. Thus a
  multi-echo series with a per-slice acquisition counter or frame reference
  time splits into its echo volumes, not one volume per slice; a series with
  two independently varying volume dimensions keeps the combined attributes
  needed to separate them. Descriptions and derived UIDs are computed from the
  selected labels only, so they stay stable and descriptive.
- **Defect 2 — functional-group VR audit:** `EffectiveEchoTime` `(0018,9082)`
  is PS3.6 VR `FD` (binary double), not `DS` text; standard-library enhanced
  MR files were rejected with `EffectiveEchoTime contains invalid decimal
  string`. The parser now uses VR-specific decoders and checks explicit VR for
  every functional-group/top-level descriptor it reads:
  - `EffectiveEchoTime` `(0018,9082)`: `FD` 8-byte little-endian f64.
  - `DiffusionBValue` `(0018,9087)`: `FD` 8-byte f64.
  - `DiffusionGradientOrientation` `(0018,9089)`: `FD` three 8-byte f64.
  - `FrameReferenceTime` `(0054,1300)`, `EchoTime` `(0018,0081)`,
    `InversionTime` `(0018,0082)`, `TriggerTime` `(0018,1060)`,
    `RescaleSlope`/`RescaleIntercept`, `WindowCenter`/`WindowWidth`, pixel
    spacing/position/orientation, slice thickness/spacing: `DS` text.
  - `DimensionIndexValues` `(0020,9157)`, `InStackPositionNumber`
    `(0020,9057)`, `TemporalPositionIndex` `(0020,9128)`: `UL` 4-byte values.
  - `AcquisitionNumber` `(0020,0012)`, `TemporalPositionIdentifier`
    `(0020,0100)`, `EchoNumbers` `(0018,0086)`: `IS` text.
  - `StackID` `(0020,9056)`: `SH`; `FrameType` `(0008,9007)` / `ImageType`
    `(0008,0008)` / `CardiacCyclePosition` `(0018,9236)`: `CS`;
    `SeriesDescription` `(0008,103E)` / `DimensionDescriptionLabel`
    `(0020,9421)`: `LO`; dimension pointers `(0020,9165)`/`(0020,9167)`: `AT`;
    dimension organization UID `(0020,9164)`: `UI`.
  The earlier generic `decode_f64_value` also misinterpreted any 4-byte `DS`
  string (such as `"100 "`) as an `FL` float; VR-specific decoding removes
  that class of error. Empty optional `FD` values decode as absent; wrong
  lengths and wrong explicit VRs are parse errors.
- **Fixtures:** `tests/enhanced.rs` now writes `EffectiveEchoTime` as `FD`
  (8-byte little-endian f64) in `mr_echo`, matching DICOM PS3.6; all other
  enhanced functional-group fixtures already used standard VRs (`DS`, `UL`,
  `IS`, `SH`, `CS`, `LO`, `AT`, `UI`, `FD`, `SQ`).
- **Tests written first and observed RED:** new regression tests cover classic
  PET-like unique positions with varying `AcquisitionNumber`/
  `FrameReferenceTime` staying one original-UID volume; a tilted classic stack
  with varying acquisition numbers staying one volume; classic multi-echo
  splitting choosing echo over per-slice acquisition/frame-reference
  attributes; enhanced MR `EffectiveEchoTime` `FD` parsing in
  Explicit/Implicit/RLE; and enhanced frames with unique positions and
  slice-varying echo time staying one volume.
- **Documentation:** README updated with the geometry-first, coarsest-attribute
  splitting rule and the PS3.6 functional-group VR table.

## D38 — Verification record after splitting/VR fixes (2026-12-24)

- `cargo test --offline` passed: 136 integration tests across CLI (19), JPEG
  Lossless (11), parser (18), RLE (6), sequences (7), enhanced (14), MCP (12),
  rendering (24), render pinning (2), and volume assembly (23); 0 failed, 2
  ignored (opt-in release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D39 — Decode memory budget, per-frame bound, compact samples, selective frame decoding (2026-12-24)

- **Defect:** the old fixed total limit of 16,777,216 decoded samples per file
  rejected ordinary enhanced multi-frame studies such as a 133-frame 512x512
  CT (`34,865,152` samples). The limit combined hostile-input protection with
  a value too small for real enhanced multi-frame objects.
- **New decode limits:** the fixed hard limit is now **per frame**
  (`MAX_SAMPLES_PER_FRAME = 16_777_216`, i.e. 4096x4096), alongside
  `MAX_FRAMES = 65_535`. Total decoded output is bounded by a configurable
  memory budget with default `DEFAULT_DECODE_MEMORY_BUDGET_BYTES = 2 GiB`
  (`2,147,483,648` bytes). Configuration is via environment variable
  `VOXEL_DECODE_MEMORY_MB` (MiB; aliases `VOXEL_MAX_DECODE_MB`,
  `VOXEL_DECODE_MEMORY_BUDGET_MB`, `VOXEL_DECODE_BUDGET_MB`,
  `VOXEL_MAX_MEMORY_MB` are also accepted). The library exposes
  `parse_dicom_with_memory_limit(data, bytes)` for an explicit per-call budget,
  and `DEFAULT_DECODE_MEMORY_BUDGET_BYTES` as a public constant. Budget/limit
  errors are `Error::Parse` messages containing `memory budget limit` /
  `per-frame safety limit` so directory scans report them as skipped entries.
- **Budget checked before allocation against actual file content:** during
  validation the declared sample requirement is computed at 2 bytes per
  compact raw sample plus `size_of::<FrameMetadata>()` per declared frame and
  checked against the budget before resolving per-frame metadata or allocating
  sample vectors. `parse_dicom` additionally checks the 4-byte-per-sample
  public `Vec<i32>` output requirement against the same budget before
  allocating frames. Defined-length uncompressed PixelData is no longer copied
  into `RawFields`: the parser records its `(offset, len)` range, validates its
  actual byte length directly against the input slice (`validate_uncompressed_pixel_data`),
  and decodes directly from that range; hostile declarations therefore fail
  against the bytes the file actually contains before any sample allocation.
  Encapsulated RLE/JPEG payloads are likewise bounded by the same declared
  budget and per-frame bound before decoding samples.
- **Avoid decoding unneeded frames:** new internal
  `parse_dicom_selected_frames(data, requested_frame_indices)` returns metadata
  plus only the requested frames in compact form. It decodes only requested
  indices:
  - uncompressed frames are read directly from their slice of PixelData;
  - RLE selected decoding groups/validates fragments/BOT once and PackBits
    decodes only requested frames;
  - JPEG Lossless selected decoding uses BOT ranges directly, or for an empty
    BOT scans unrequested streams structurally without reconstructing samples
    and Huffman-decodes only requested streams.
  The selected-series loader now maps each native slice to `(path, frame_index)`
  and decodes only the requested native frame(s): `slice`/`probe`/region work
  decodes one frame, MIP decodes only frames belonging to the selected volume,
  and corrupt/unneeded frames in an enhanced file do not block another
  requested frame (regression test corrupts an unrequested RLE frame and still
  probes frame 0). Metadata-only `series` scans still never reconstruct
  samples. Full `scan_directory`/`load_volumes` now also uses metadata grouping
  followed by compact selected-frame loading for all slices instead of holding
  every decoded image in 32-bit sample form at once.
- **Lower memory per decoded sample:** assembled `Volume` `SliceData.raw` now
  stores compact 16-bit raw samples (2 bytes/sample) plus a `signed` flag
  instead of 4-byte `i32` values (8-bit/16-bit signed and unsigned values are
  preserved exactly by packing signed values as `i16` bits and unsigned values
  as `u16` bits). Rendering, probing, MCP auto-window and region statistics
  decode through `SliceData` helpers; all render/CLI PNG pins stayed
  byte-identical. The public parser `Frame.samples` remains `Vec<i32>` for API
  compatibility; full public parsing is budget-checked at 4 bytes/sample, while
  the CLI/MCP selected pipeline and assembled volumes use the 2-byte compact
  representation. MCP's separate volume/cache budget estimate remains a
  conservative 4-byte-per-sample estimate (existing configurable budgets and
  tests unchanged).
- **Tests:** first, a RED regression test built a 65-frame 512x512 enhanced CT
  (`17,039,360` samples, above the old 16,777,216 cap) and asserted `series`
  lists it, `probe` succeeds on a frame, and a separate RED test verified
  `VOXEL_DECODE_MEMORY_MB=1` rejects a 3-frame 512x512 file with a memory
  budget/limit skip reason. An additional regression test covers selective RLE
  frame decoding with a corrupt unrequested frame. All were GREEN after the
  implementation.
- **Documentation:** README updated with the per-frame limit, default and
  configurable total memory budget, compact storage, frame-selective decoding,
  and explicit-budget API.

## D40 — Verification record after decode memory/selective-frame fixes (2026-12-24)

- `cargo test --offline` passed: 139 integration tests across CLI (19), JPEG
  Lossless (11), parser (18), RLE (6), sequences (7), enhanced (17), MCP (12),
  rendering (24), render pinning (2), and volume assembly (23); 0 failed, 2
  ignored (opt-in release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D41 — JPEG Baseline / Extended Sequential DCT (2026-12-24)

- **Scope:** ITU-T T.81 sequential DCT Huffman decoding for DICOM transfer
  syntaxes `1.2.840.10008.1.2.4.50` (Baseline, SOF0, 8-bit) and
  `1.2.840.10008.1.2.4.51` (Extended Sequential, SOF1, 8 or 12-bit).
  Decoder lives in `src/dicom/jpeg_dct.rs`, written from scratch with no
  libjpeg dependency.
- **Supported codestream features:** single component with 1x1 sampling, DQT
  with 8- or 16-bit quantization values (natural/zigzag mapping validated),
  canonical DC/AC DHT tables (oversubscription, symbol counts, truncation,
  invalid AC symbols, and DC symbol range checked), sequential DRI restart
  intervals with DC predictor reset and RST0..RST7 cycling, non-multiple-of-8
  dimensions cropped from 8x8 MCUs, multi-frame bitstreams,
  frames split across arbitrary fragments with trailing zero/FF padding, and
  encapsulated Pixel Data with or without a Basic Offset Table (BOT entry
  count, offsets, and strictly increasing fragment starts validated).
- **IDCT accuracy:** implemented the accurate integer ISLOW algorithm using
  the same fixed-point constants (`CONST_BITS=13`, `PASS1_BITS=2` for 8-bit
  and `1` for 12-bit) and descale/range-clamp behaviour as libjpeg. Synthetic
  tests compare every decoded pixel to an independent direct floating-point
  IDCT of the quantized coefficients and require difference <=1 (flat 8/12-bit
  blocks exact). During development, Pillow/libjpeg 8-bit baseline streams
  decoded pixel-for-pixel identically (max diff 0); the 12-bit path follows
  the same libjpeg ISLOW algorithm.
- **DICOM mapping:** frame dimensions are checked against Rows/Columns;
  precision must match the transfer syntax (`.50` 8-bit SOF0, `.51` SOF1
  8/12-bit) and not exceed BitsAllocated. Decoded samples are masked/sign
  extended through the existing `BitsStored`/`HighBit`/`PixelRepresentation`
  rule, preserving signed and sub-bitsample behaviour.
- **Rejections/limits:** color/multi-component and non-1x1 sampling are
  rejected clearly; progressive (SOF2/CA), arithmetic (DAC/SOF9), lossless
  (SOF3/etc.), hierarchical/differential, unsupported markers, malformed
  DQT/DHT/DRI/SOS, multiple scans, dimension mismatches, bad restart markers,
  missing EOI, trailing junk, and defined-length Pixel Data under a JPEG
  transfer syntax are errors. Coefficient/DC predictors and dequantized values
  are bounded so hostile bitstreams cannot overflow/panic/loop. Metadata-only
  `series` validation parses headers/tables/fragments and scans entropy to EOI
  without reconstructing samples; selected-frame decoding scans unrequested
  no-BOT streams structurally and decodes only requested frames. The existing
  per-frame sample cap, fragment cap, and configured decode-memory budget apply.
- **Test-first evidence:** independent synthetic DCT encoder/reference IDCT
  (`tests/common/jpeg_dct.rs`) and `tests/dicom_jpeg_dct.rs` were written and
  observed failing (7 failed) before the decoder existed/integrated. Coverage
  includes 8/12-bit baseline/extended, non-multiple dimensions, restart marker
  cycling/reset, signed/sub-bitsample storage, BOT/no-BOT fragmented
  multi-frame, truncation at every prefix, malformed tables/headers/dimensions,
  and rejected progressive/arithmetic/colour modes.

## D42 — JPEG-LS Lossless / Near-Lossless (2026-12-24)

- **Scope:** ITU-T T.87 JPEG-LS decoding for DICOM transfer syntaxes
  `1.2.840.10008.1.2.4.80` (lossless) and `.81` (near-lossless), implemented
  from scratch in `src/dicom/jpeg_ls.rs`.
- **Supported codestream features:** single-component grayscale, precision
  2..=16 bits, precision <= BitsAllocated, SOF55 dimensions matched to DICOM
  Rows/Columns, SOS NEAR parameter (`.80` requires NEAR=0; `.81` allows
  near-lossless NEAR and reconstructs values with T.87 clamping/modulo),
  LOCO-I MED regular mode, run mode with `RUNindex`/run interruption and
  RST-free line boundaries, adaptive Golomb-Rice coding with T.87
  `qbpp`/`limit`/escape handling, boundaries including first-row/last2
  handling, context A/B/C/N state update/reset, `0xFF` + 7-bit escaping, LSE
  type-1 coding parameter overrides (zero fields mean T.87 defaults;
  MAXVAL/T1/T2/T3/RESET validated), multi-frame bitstreams, frames split over
  fragments, and BOT/no-BOT encapsulated assembly with the same BOT checks as
  the other JPEG decoders. Decoded samples are masked/sign-extended via the
  existing DICOM `BitsStored`/`HighBit`/`PixelRepresentation` rule.
- **External validation:** development cross-checks against ffmpeg's JPEG-LS
  encoder/decoder for 8-bit and 16-bit streams, lossless and near-lossless
  (NEAR=1, 2) matched exactly (all pixels equal), including run mode, 0xFF
  escaping, and 16-bit signed patterns. Repository tests use an independent
  synthetic T.87 encoder (`tests/common/jpeg_ls.rs`).
- **Rejections/limits:** color/multi-component and non-1x1 sampling rejected;
  mapping table selectors, palette/mapping LSE types 2/3, oversize LSE type 4,
  line/sample interleaving, point transform, DNL zero-height frames, and
  nonzero DRI restart intervals are rejected with clear unsupported/parse
  reasons (DRI zero disables restarts and is accepted; DRI payload lengths
  2/3/4 are parsed). Invalid thresholds/reset/MAXVAL/NEAR, malformed markers,
  truncated scans, invalid Golomb/run codes, zero-bit exhaustion, bad BOTs,
  and trailing junk error without panic or loop. Metadata-only validation
  checks headers/LSE/SOS parameters and EOI-terminated scans; selected-frame
  BOT decoding decodes only requested frames, and no-BOT unrequested streams
  are scanned structurally. Existing per-frame/fragment/decode-memory limits
  apply unchanged.
- **Test-first evidence:** `tests/common/jpeg_ls.rs` and
  `tests/dicom_jpeg_ls.rs` were written before the decoder and include
  precision 2-16 exact roundtrips, near-lossless error bound checks, run mode,
  FF escaping, fragments/BOT, signed storage, LSE/options, truncation at every
  prefix, and hostile headers. The initial targeted test run stopped at the
  DCT test binary's failures before JPEG-LS ran, so its separate initial RED
  output was not logged; the tests were authored before implementation and
  were observed failing on bugs during development before the final green run.

## D43 — Lossy compression labelling and Deflated decision (2026-12-24)

- **Lossy labels:** transfer syntaxes JPEG Baseline (`.50`), JPEG Extended
  Sequential (`.51`), and JPEG-LS Near-Lossless (`.81`) are classified as
  lossy. Volume assembly adds one warning for any series containing them:
  `image data was lossy compressed (<syntax name> transfer syntax <uid>, ...);
  reconstructed pixel values are approximate`. Because warnings live on the
  assembled `Volume`, the label automatically appears in `voxel series` JSON
  `warnings`, CLI `slice`/`mip` stderr `warning:` lines, and MCP render
  metadata `warnings`; no existing lossless output bytes changed.
- **LossyImageCompression:** parser reads `(0028,2110)` CS (`00`/`01`, with
  `1` tolerated). `01` adds the same lossy-compressed warning even under a
  lossless syntax (e.g. Explicit VR/Implicit VR/JPEG Lossless/JPEG-LS
  lossless); `00` adds no lossy warning; other non-empty values are parse
  errors; empty/duplicate handling follows other metadata tags. When both a
  lossy transfer syntax and tag 01 are present, one warning names both.
  JPEG-LS `.80` is lossless and only warns if tagged `01`.
- **Deflated Explicit VR Little Endian (`1.2.840.10008.1.2.1.99`):** left
  unsupported. The only permitted crates are `png`, `serde`, and `serde_json`;
  no zlib/DEFLATE crate is available to depend on and adding a crate is
  forbidden, so a hand-written inflater was not added. It continues to fail
  with a clear unsupported transfer-syntax error and is not UID-scanned.
- **Tests written first:** `tests/lossy.rs`, the DCT/JPEG-LS warning cases, and
  MCP metadata/list-series lossy warning test cover lossy syntax warnings,
  tag `01`/`00`, CLI `series`/slice stderr, and MCP metadata warnings;
  `tests/dicom_jpeg_dct.rs` / `tests/dicom_jpeg_ls.rs` cover colour/multi-
  component rejections (skipped with reason in directory scans).

## D44 — Verification record after JPEG DCT/JPEG-LS and lossy labels (2026-12-24)

- `cargo test --offline` passed: 157 integration tests across CLI (19), JPEG
  Lossless (11), JPEG DCT (7), JPEG-LS (8), parser (18), RLE (6), sequences
  (7), enhanced (17), lossy labels (2), MCP (13), rendering (24), render
  pinning (2), and volume assembly (23); 0 failed, 2 ignored (opt-in release
  performance/profile tests in `tests/perf.rs`). Doc-tests passed.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used. Existing render/CLI byte
  pins remained green, so previously supported output is byte-identical.
- External oracle validation during development (not a repository dependency
  and not part of the test suite): Pillow/libjpeg 8-bit baseline streams
  matched within 0 levels; ffmpeg JPEG-LS 8/16-bit lossless and near-lossless
  (NEAR=1,2) streams matched pixel-for-pixel.
- **Honest coverage limits:** JPEG DCT 12-bit accuracy is tested against a
  direct floating-point IDCT (<=1 level) and follows libjpeg ISLOW, but no
  12-bit libjpeg reference was available for a direct oracle comparison.
  JPEG-LS nonzero restart intervals, interleaving, LSE palette/mapping tables,
  point transform, and DNL frames are explicitly unsupported/rejected;
  Deflated Explicit VR is also left unsupported. Lossy syntaxes warn but do
  not expose compression ratio/method metadata. All tests use synthetic data;
  no fuzzing campaign or clinical validation was performed.

## D45 — Second independent-review defect fixes (2026-12-24)

All twelve items were addressed test-first with synthetic fixtures; each new
regression test was observed failing before its fix (or, for the hostile
many-dimension/string tests, tests were added alongside the splitting/memory
work and verified against the bounded implementation). No new crates, network,
or git commands were used. Where this section conflicts with earlier wording,
it supersedes it.

1. **Gantry-tilt slice index range:** for shear-corrected planes whose normal
   is the in-plane drift axis (`I`/`J` for sagittal/coronal), the canonical
   normal plane count is now `output_dim(virtual_extent, s)` rather than the
   native row/column count, and virtual plane centers are sampled from the
   union footprint bounds (`lower + (i+0.5)s` or `upper - (i+0.5)s` according
   to orientation). Coronal/sagittal slices therefore reach the whole sheared
   extent while native axial slice indices remain the sorted acquired slices.
   Regression test: `review2_sheared_slice_index_range_covers_drift_axis_extent`.
2. **Near-duplicate positions:** the slice-position identity tolerance is now
   `0.01 mm` (was `1e-4 mm`) for duplicate detection and group validity. Two
   time points whose positions differ by less than 0.01 mm are treated as the
   same slice location and split when distinguishing attributes exist (and are
   refused as duplicates otherwise), instead of being merged with ~0.001 mm
   spacing. Regression test:
   `review2_positions_within_hundredth_mm_are_same_slice_and_split`.
3. **Dynamic/pass volume splitting:** when a series cannot be one volume,
   candidates at each position cluster (0.01 mm) are ordered by temporal keys
   (`TriggerTime`, `FrameReferenceTime`, numeric `AcquisitionNumber`,
   `TemporalPositionIdentifier`, `TemporalPositionIndex`, `InstanceNumber`)
   and the occurrence rank at each position assigns the pass. A temporal plan
   is chosen when it yields fewer valid volumes than the attribute plan and
   requires non-equal temporal keys at repeated positions (so true duplicates
   with no temporal information are still refused). 2 phases x 6 slices with
   per-image `TriggerTime` now yields 2 volumes of 6, and 2 passes x 2 beds x
   4 slices with per-bed/pass `AcquisitionNumber` yields 2 volumes of 8.
   Regression tests: `review2_dynamic_per_image_trigger_time_splits_by_temporal_order`,
   `review2_two_passes_across_two_beds_join_by_position_and_temporal_order`.
4. **Hostile shared strings/budget:** metadata strings in `FrameMetadata` and
   functional groups are reference-counted (`Arc<str>` / `Arc<[String]>`)
   instead of owned `String` clones per frame; split feature values are also
   `Arc<str>`, feature construction is skipped when the series is already one
   valid volume, and the decode-memory budget now includes per-frame metadata
   (with a factor of two for assembly clones), functional-group structures,
   dimension-value vectors, and string payloads. The 1.1 MB synthetic file
   with 20,000 frames and a 60,000-byte shared `StackID` completes `series` in
   well under a second without per-frame string copies; per-frame unique
   string payloads over budget are rejected as skipped memory-budget entries.
   Regression tests: `review2_shared_large_stack_id_is_not_copied_per_frame`,
   `review2_metadata_memory_budget_accounts_for_string_payloads`.
5. **Bounded splitting cost:** split search now converts features to integer
   columns, partitions with 128-bit value hashes (with exact collision
   verification), collapses equivalent partition columns in one pass, and
   updates feature signatures incrementally on removal. The 800-frame x
   128-dimension hostile fixture completes in well under the bound instead of
   quadratic string/BTreeMap cloning. Regression test:
   `review2_many_dimensions_split_cost_is_bounded`.
6. **Classic 3-plane localizer:** orientation is now a candidate feature for
   classic as well as enhanced series, so a classic localizer with differing
   orientations splits into one selectable volume per orientation (description
   contains `orientation`) instead of being refused as mixed orientations.
   The public `assemble_series` error for multiple volumes mentions orientation;
   the CLI localizer test was updated to assert the split and original-UID
   selection error. Regression test:
   `review2_classic_three_plane_localizer_splits_by_orientation`.
7. **Shear-corrected screen-to-voxel fallback:** metadata and README now state
   the exact fallback: compute `virtual_mm` from `origin_axis_mm` and screen
   steps, locate the native slice index/weight from `slice_positions_mm`, then
   convert to acquired raw indices with
   `(virtual_mm[I] - slice_drift_mm[k][0]) / pixel_axis_spacing_mm.x` and
   `(virtual_mm[J] - slice_drift_mm[k][1]) / pixel_axis_spacing_mm.y` before
   blending. `image_mapping.voxel_formula` and `shear_fallback_formula` carry
   this formula for shear-corrected views. Regression test:
   `review2_shear_corrected_mapping_documents_per_slice_drift_fallback`.
8. **Codestream precision above BitsStored:** JPEG Lossless and JPEG-LS now
   decode using `max(BitsStored, codestream precision)` for sample masking and
   sign extension, so precision-12 values in a BitsStored-8 image are preserved
   instead of silently truncated. Existing real-world P=16/BitsStored=12
   behavior remains compatible. Regression tests:
   `lossless_precision_above_bits_stored_is_refused_or_preserves_values`,
   `jpegls_precision_above_bits_stored_is_refused_or_preserves_values`.
9. **JPEG-LS non-power-of-two MAXVAL:** lossless reconstruction now reduces
   modulo `MAXVAL + 1` per T.87, and near-lossless reconstruction no longer
   uses a bitwise AND with a non-all-ones MAXVAL. Regression test with LSE
   MAXVAL=200 and extended synthetic encoder:
   `jpegls_lossless_non_power_of_two_maxval_reduces_modulo_maxval_plus_one`.
10. **MCP cache eviction:** cached volumes track a monotonic `last_used`
    counter; each hit updates it and a new volume evicts the least recently
    used entries until it fits the total cache budget. Oversized individual
    volumes still return a clear per-volume or cache budget error.
    Regression tests: updated cache-budget test and
    `review2_mcp_cache_evicts_least_recently_used_volume`.
11. **CLI total memory bound:** assembled volumes are checked against the
    configured decode-memory budget (`VOXEL_DECODE_MEMORY_MB` and aliases) using
    compact sample bytes plus slice metadata in `assemble_series_groups`, so
    `series`/`slice`/`mip`/`probe` reject a multi-file series whose total
    exceeds the budget even when each file is individually under it. Regression
    test: `review2_cli_applies_total_volume_memory_budget`.
12. **PS3.6 tag audit:** corrected `DimensionDescriptionLabel` to `(0020,9421)`
    (was `(0020,9438)`) and `CardiacCyclePosition` to `(0018,9236)` (was
    `(0018,9116)`), and updated the dimension-label fixture constant. Every tag
    constant in `src/dicom/parser.rs` was rechecked against PS3.6 (file meta
    TransferSyntaxUID, modality/series/instance/position/orientation/pixel
    modules, window/rescale/spacing/slice tags, frame/echo/inversion/trigger/
    diffusion/effective-echo descriptors, acquisition/temporal/stack/in-stack/
    dimension tags, PET FrameReferenceTime, functional-group sequence tags and
    inner pointer/VR expectations); no other mismatches were found. Regression
    tests: `review2_cardiac_cycle_position_uses_ps36_tag_0018_9236`,
    `dimension_description_label_uses_ps36_tag_0020_9421`.

## D46 — Verification record after second independent-review fixes (2026-12-24)

- `cargo test --offline` passed: 173 integration tests across CLI (19),
  JPEG Lossless (12), JPEG DCT (7), JPEG-LS (10), parser (18), RLE (6),
  sequences (7), enhanced (21), lossy labels (2), MCP (15), rendering (25),
  render pinning (2), review2 (6), and volume assembly (23); 0 failed, 2
  ignored (opt-in release performance/profile tests in `tests/perf.rs`).
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies and no git commands were used.

## D47 — Public-study robustness: per-item isolation, exact duplicates, size
## splitting, mixed spacing, and Siemens mosaics (2026-12-24)

The theme was "one oddity must never take down a whole series, and never
produce a silently wrong result." Tests were added first in `tests/fix12.rs`
and observed failing before each corresponding implementation (the initial
run was `0 passed; 3 failed` for items 1-3, then `3 passed; 3 failed` for
items 4-6, then `6 passed; 3 failed` for item 7, and all nine passed after
implementation). No crates were added, everything is offline, and no git
commands were run.

1. **Multi-valued WindowCenter/WindowWidth:** VM 1-n window tags (common in
   CT colonography, NLST and Philips CT) previously failed because the DS
   decoder required exactly one value. Top-level and per-frame functional-group
   `WindowCenter`/`WindowWidth` now decode via `decode_optional_ds_first`,
   taking the first value of the backslash-separated list (the first
   center/width pair).
2. **Malformed optional/display metadata:** parsing now distinguishes values
   needed for pixels or geometry from optional metadata. Optional/display
   values (window/level, InstanceNumber, SeriesDescription, echo/effective
   echo/echo numbers, inversion/trigger/frame-reference times,
   diffusion b-value/gradient, acquisition/temporal identifiers, stack ID,
   in-stack/temporal positions, dimension index values and dimension
   descriptors, frame/image type, cardiac cycle position,
   LossyImageCompression, and SliceThickness/SpacingBetweenSlices hints) that
   are malformed are ignored and reported as deduplicated `Volume` warnings
   (visible in `series` JSON, CLI `slice`/`mip` stderr, and MCP metadata).
   Required pixel/geometry values (SeriesInstanceUID, Modality, Rows/Columns,
   PixelSpacing, ImagePositionPatient, ImageOrientationPatient, bit layout,
   photometric interpretation, rescale slope/intercept, PixelData, and
   transition syntax/structure errors) remain strict errors.
3. **Non-image objects sharing a SeriesInstanceUID:** added `Error::NotImage`
   for well-formed DICOM non-image objects (known presentation-state, Raw
   Data, registration/segmentation, structured-report, radiotherapy, and other
   non-image SOP classes, or objects with no image module/geometry, with
   missing PixelData). Directory scans report them as file-level skipped
   entries only; they no longer enter the series-poisoning UID map and do not
   prevent real images sharing their UID from listing, rendering, or probing.
   Selection ignores non-image objects when image files exist; if a UID has
   only non-image object(s), selecting it still fails with the skipped reason
   (preserving the existing structured-report selection contract). Malformed
   or truncated image files whose UID is readable still poison the series as
   before.
4. **Exact duplicate slices:** the parser computes a deterministic 128-bit
   pixel-content digest per frame (uncompressed frame bytes with pixel-format
   parameters; single-frame compressed fragment payload with syntax/format;
   per-tile digests for uncompressed mosaics). Before splitting/assembly,
   candidates at the same position (within 0.01 mm) with the same geometry,
   modality, polarity, spacing, rescale values, identity/grouping features,
   and identical pixel digest are deduplicated: the later copy is dropped and
   a `dropped duplicate slice ... (identical pixels and position)` warning is
   added. Differing pixels at the same position are never merged: they still
   fail as duplicates or split only when real distinguishing temporal/echo/
   dimension attributes exist. Duplicate pruning is bucketed by digest and is
   linear for the common distinct-pixel case.
5. **Different image sizes (MPR exports):** candidate splitting now includes a
   `dimensions=<rows>x<cols>` feature, and group validity requires matching
   rows/columns as well as consistent orientation and unique positions. A
   series mixing image sizes now splits into one volume per size with stable
   derived UIDs and a dimensions description instead of being refused whole.
   Equal-size behavior and existing derived-UID output are unchanged.
6. **Mixed 4 mm / 7 mm slice intervals (GE head CT):** conflicting
   `SpacingBetweenSlices` or `SliceThickness` hints across slices are no longer
   geometry errors. The conflicting hint is ignored with an explicit
   `inconsistent ... hint ... using true slice positions` warning, and
   assembly continues from the actual slice positions with non-uniform spacing
   warnings as appropriate. Invalid/non-positive hints remain ignored with a
   warning; true slice positions stay authoritative.
7. **Siemens mosaic images:** added a bounds-checked Siemens CSA Image/Series
   Header Info `(0029,1010)`/`(0029,1020)` parser (CSA1 and CSA2 `SV10`, with
   item-padding fallback and printable tag-name validation) in
   `src/dicom/csa.rs`, extracting `NumberOfImagesInMosaic`, optional
   `SliceNormalVector`, and slice-spacing/thickness fields. Private
   `(0019,100A)` supplies a fallback count (text or US/binary, including
   implicit VR), and disagreement between CSA and private counts is refused
   rather than guessed. Mosaics are detected from `ImageType` containing
   `MOSAIC` or a count > 1. Standard single-frame mosaics are unpacked using
   `grid = ceil(sqrt(N))` (stored rows/columns must divide evenly), Siemens
   row-major tile order, and a logical frame per tile with per-slice
   `ImagePositionPatient = first_IPP + index * spacing * slice_normal`
   (CSA `SliceNormalVector` sign honored when aligned with the DICOM
   orientation normal; spacing from DICOM SpacingBetweenSlices, CSA spacing,
   SliceThickness, or CSA thickness). Unpacked frames flow through the normal
   enhanced-frame candidate/splitting/selected-frame pipeline, including
   compact selected-frame decoding by extracting the requested tile(s), and
   add a `Siemens mosaic image unpacked into N slices...` warning. Missing or
   malformed CSA/count, indivisible grids, unavailable slice spacing,
   nonzero-spacing failures, and stored multi-frame mosaics are skipped with a
   clear `Siemens mosaic` reason instead of displaying a tiled 2D image.
   Limitations: the CSA `ASCCONV`/`MrPhoenixProtocol` text block is not
   interpreted; geometry must come from top-level DICOM tags or the parsed CSA
   fields above. Rectangular/custom tile layouts and ambiguous multi-frame
   mosaics are refused rather than guessed.

## D48 — Verification record after public-study robustness fixes (2026-12-24)

- `cargo test --offline` passed: 182 integration tests across CLI (19), fix12
  (9), JPEG Lossless (12), JPEG DCT (7), JPEG-LS (10), parser (18), RLE (6),
  sequences (7), enhanced (21), lossy labels (2), MCP (15), rendering (25),
  render pinning (2), review2 (6), and volume assembly (23); 0 failed, 2
  ignored (opt-in release performance/profile tests). Doc-tests passed.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies, no network, and no git commands were used. All tests
  use synthetic DICOM bytes generated at run time; no real patient data was
  added to the repository. The Siemens mosaic implementation was not validated
  against clinical files in this repository, and CSA ASCCONV-only geometry
  remains out of scope (such mosaics are skipped with a clear reason).

## D49 — dcm2niix/Philips checks: Siemens mosaic origin and private-SOP skips (2026-12-24)

Tests were extended first in `tests/fix12.rs` and observed failing before the
fixes (`private_sop_class_object_without_pixel_data_is_skipped_on_its_own`,
`siemens_mosaic_origin_shift_and_csa_slice_normal_order`, and the updated
Siemens-style expectations in
`siemens_mosaic_unpacks_into_volume_with_geometry`). No crates, network, or git
commands were used.

1. **Siemens mosaic in-plane origin:** Siemens writes the mosaic
   `ImagePositionPatient` for the corner of the whole stored mosaic as if it
   were one huge slice, centered on the true slice field of view. The true
   in-plane origin of every tile is therefore shifted from that IPP by
   `((mosaic_cols - tile_cols)/2, (mosaic_rows - tile_rows)/2)` pixels along
   the row/column directions: `(mosaic_cols - tile_cols)/2 * PixelSpacing[1]`
   along `ImageOrientationPatient` row direction, and
   `(mosaic_rows - tile_rows)/2 * PixelSpacing[0]` along column direction.
   The real 896x896 mosaic of 128x128 tiles at 1.71875 mm/pixel gives
   384 * 1.71875 = 660 mm offset on both in-plane axes. `MosaicSpec` now stores
   this `first_tile_origin`, and every logical frame origin is
   `first_tile_origin + slice_index * slice_spacing * slice_normal`.
   Fixtures now encode IPP the Siemens way (whole-mosaic corner), including an
   anisotropic PixelSpacing case that verifies row/column axis mapping.
   **Slice order/normal against CSA:** CSA `SliceNormalVector` (when present)
   must align with the DICOM `ImageOrientationPatient` slice normal within an
   absolute dot product of 0.9; an inconsistent vector is refused with a clear
   reason instead of silently reordering. Its sign determines the progression
   direction from tile 0 (fixture with `SliceNormalVector = [0,0,-1]` verifies
   reversed physical slice order and canonical axial sorting).
2. **Private-SOP / missing-PixelData isolation:** any fully parsed object
   without PixelData whose SOP Class UID is not a standard image SOP class
   (including private UIDs such as Philips
   `1.3.46.670589.11.0.0.12.2`), or with no SOP Class UID and no image
   module/modality, now returns `Error::NotImage` and is skipped on its own as
   a file-level entry. It no longer enters the series-poisoning UID map, even
   if it carries image-like Rows/Columns/PixelSpacing attributes under the
   shared SeriesInstanceUID. Standard image SOP classes missing PixelData and
   structurally malformed/truncated image files still fail as before; selecting
   a UID that contains only non-image objects still reports the skipped reason.
   The missing-PixelData classification now runs before optional/format
   validation so unrelated non-image attributes cannot turn it into a parse
   failure.

README documentation was updated for the Siemens origin shift, CSA normal
validation, and private-SOP non-image skipping.

## D50 — Verification record after dcm2niix/Philips fixes (2026-12-24)

- `cargo test --offline` passed: 184 integration tests across CLI (19), fix12
  (11), JPEG Lossless (12), JPEG DCT (7), JPEG-LS (10), parser (18), RLE (6),
  sequences (7), enhanced (21), lossy labels (2), MCP (15), rendering (25),
  render pinning (2), review2 (6), and volume assembly (23); 0 failed, 2
  ignored (opt-in release performance/profile tests). Doc-tests passed.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies, no network, and no git commands were used. Tests use
  synthetic DICOM fixtures; the 896x896/128 real-scale shift is verified by the
  documented formula and anisotropic/smaller synthetic fixtures rather than a
  checked-in clinical file. CSA `ASCCONV`/`MrPhoenixProtocol` text geometry
  remains out of scope (mosaics requiring it are skipped clearly).

## D51 — Real-study MCP usability fixes (2026-12-25)

Tests were added first in `tests/mcp_fixes.rs` and observed failing (`0 passed;
7 failed`) before implementation. No crates were added, all commands stayed
offline, and no git commands were run. CLI command output (JSON and PNG bytes)
was kept byte-identical apart from the requested out-of-range index error text;
the new behavior is in the MCP server (plus the shared index error message).

1. **Image pixels versus voxels:** MCP `probe_voxel` and `region_statistics`
   now accept rendered-image pixel coordinates together with the render
   reference (`plane`, `index`, `size`, with optional `max_size`/`crop`/`zoom`;
   aliases include `column`/`row`, `image_x`/`image_y`, nested `image`/`render`,
   and `WxH`/array/object sizes). The server reconstructs the render geometry
   by matching the requested image size, maps the pixel through
   `image_mapping` (affine voxel mapping when exact, patient-space inverse
   fallback otherwise), and returns the native voxel actually used
   (`voxel: {x,y,z}` and `voxel_xyz` for probe; mapped native region in `voxel`
   for region). Probe rounds to the nearest native voxel; image-coordinate
   region statistics map the rectangle/circle onto a native slice and return a
   clear tool error for non-native-slice-normal planes such as coronal/sagittal
   renders rather than guessing a 3D statistic. Existing native voxel/slice
   calls remain accepted.
2. **Automatic windows:** non-CT auto windows are now computed per requested
   view from the rescaled values actually displayed (slice reslice or MIP
   projection, crop/zoom included), not from the whole volume. A repeated
   background cluster (usually zero-filled air/background, or a dominant low
   constant value) is ignored before taking the 2nd/98th percentiles; the
   response reports `background_ignored` and `sample_count`. PET MIPs and high-b
   diffusion no longer clip to white; per-view windows are cached with the
   loaded volume. The robust percentile calculation still uses linear
   interpolation between order statistics and degenerate zero width becomes
   1.0.
3. **Missing tools:** added MCP `volume_extrema` (whole volume or
   `x0,y0,z0..x1,y1,z1` exclusive box; returns min and max with `value`,
   `voxel`, and `patient_mm`) and `line_profile` (start/end voxel or patient-mm
   points, optional `step_mm` or `samples`; trilinear sampling with cumulative
   `distance_mm`, `patient_mm`, nearest `voxel`, value, and total `length_mm`).
   Both use cached loaded volumes.
4. **Discovery:** added recursive metadata scanning for MCP discovery.
   `list_studies` groups volumes recursively by `StudyInstanceUID` with study
   and series descriptions, body part, dimensions/spacing, split descriptions,
   and diffusion fields; `list_series` also accepts `recursive=true`. Both are
   paginated (`limit`/`page_size`, `offset`/`page`, `total`, `has_more`,
   `next_offset`) and compact by default. Study/series dates and patient
   identifiers are not parsed into responses; recursive traversal refuses
   symbolic links/reparse points. CLI `series` and selected-series loading
   remain flat as before.
5. **Siemens mosaic DTI:** the CSA parser now extracts diffusion `B_value`
   and `DiffusionGradientDirection` (with common aliases) and the parser uses
   them as fallbacks to top-level diffusion tags. These values flow into
   mosaic/volume metadata, split descriptions, and MCP discovery (`b_value`/
   `diffusion_b_value`, `diffusion_gradient_orientation`/`diffusion_gradient`).
   All split volumes are now ordered deterministically by b-value, temporal
   keys, echo/inversion time, gradient direction, and feature text instead of
   arbitrary directory order; derived UIDs remain stable because they are
   hash-based on the distinguishing features, not order.
6. **Compact responses / detail:** render metadata is compact by default:
   `slice_positions_mm`, long formula strings, `pixel_center_convention`,
   `screen_edge_codes`, `patient_directions`, and `slice_origins_mm` are emitted
   only with `detail=true` (shear-corrected views still include the
   `slice_drift_mm` and shear fallback formula required to interpret the
   mapping). `list_series`/`list_studies` omit the full `skipped` array by
   default and report `skipped_count`; `detail=true` restores it (and warnings
   in discovery). Existing render mapping fields needed for direct use remain.
7. **Index bounds, circles, crop/zoom:** render index errors now state the
   inclusive maximum (`0..132` for 133 slices), and related native-slice bounds
   messages follow the same convention. `region_statistics` rejects circles
   whose extent leaves the native slice or rendered image instead of silently
   clipping. Render tools accept optional `crop` (pixel rectangle
   `{x,y,width,height}`, `{x,y,x1,y1}`, array, or string) and `zoom` (positive
   magnification), with output capped by `max_size`; `mm_per_pixel` and
   `image_mapping` describe the cropped/zoomed grid and `crop`/`zoom` are
   reported when non-default.

Limitations: automatic background rejection is a deterministic repeated-value
heuristic, not a trained background segmentation; image-coordinate region
statistics supports renders whose normal is the native slice axis; line
profile sampling is trilinear interpolation on native voxel data and does not
attempt to model partial-volume physics; recursive discovery is read-only and
does not follow links.

## D52 — Verification record after real-study MCP fixes (2026-12-25)

- `cargo test --offline` passed: 191 integration tests across CLI (19), JPEG
  Lossless (12), JPEG DCT (7), JPEG-LS (10), parser (18), RLE (6), sequences
  (7), enhanced (21), fix12 (11), lossy labels (2), MCP (15), MCP fixes (7),
  rendering (25), render pinning (2), review2 (6), and volume assembly (23);
  0 failed, 2 ignored (opt-in release performance tests). Doc-tests passed.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- No new dependencies, no network, and no git commands were used. All tests
  generate synthetic DICOM bytes; no patient data or clinical files were added.

## D53 — Third review: privacy, duplicate identity, scanning bounds, and MCP
## correctness (2026-12-25)

Tests were added first in `tests/review3.rs` and observed failing (`0 passed;
7 failed`) before implementation. No crates were added, all work stayed
offline, and no git commands were run. The existing `tests/fix12.rs` duplicate
fixture was updated to keep the same InstanceNumber when testing a true exact
duplicate, because InstanceNumber is now part of temporal identity.

1. **`line_profile` slice-axis bounds:** the endpoint and every interpolated
   sample are now checked against the full volume bounds on x, y, and z,
   including the patient-space projection along the slice normal; points
   outside the slice range are rejected instead of being clamped to the first
   or last slice.
2. **Listings privacy:** the parser records PatientName (split into name
   parts), PatientID, AccessionNumber, and PatientBirthDate solely for
   redaction (never emitting the raw attributes); skipped/malformed files use a
   bounds-checked best-effort extractor for the same fields. MCP responses
   accumulate these identifiers as redaction tokens and remove them
   case-insensitively from all untrusted text. Study/series free-text
   descriptions are omitted by default and shown only when the server is
   started with an explicit flag (`--show-free-text`, with aliases); even then
   identifiers are redacted. Useful safe descriptors (modality, split/sequence
   attributes, b-value, dimensions, body part) remain. Skipped file paths are
   sanitized, and any file path containing a redaction token is replaced with
   `[redacted]` so filenames containing identifiers are never exposed.
3. **Recursive series directory:** volumes now carry their source directory,
   and `list_series`/`list_studies` report each series' server-root-relative
   `directory` so a recursive listing result can be passed directly to
   render/probe/region tools.
4. **Duplicate criteria:** exact-duplicate pruning now requires identical
   full 3-D ImagePositionPatient (within 0.01 mm), identical pixels, same
   orientation/geometry/rescale/spacing, and identical acquisition/temporal
   identifiers (including InstanceNumber, AcquisitionNumber, AcquisitionTime,
   ContentTime, TemporalPositionIdentifier/Index, TriggerTime,
   FrameReferenceTime, CardiacCyclePosition, echo/diffusion/inversion attrs).
   Blank slices at different time points are no longer collapsed into 4/3/3
   volumes, and slices 200 mm apart in-plane are not treated as the same
   position. Parser support for AcquisitionTime/ContentTime was added and those
   strings participate in temporal splitting/ordering.
5. **Siemens mosaic assumptions:** when spacing comes from SliceThickness
   because SpacingBetweenSlices/CSA spacing are absent, or when slice order
   comes from the ImageOrientationPatient normal because CSA
   SliceNormalVector is absent, explicit `assumed` warnings are added to the
   volume warnings. Missing spacing still refuses unpacking.
6. **Preamble-first bounded scanning:** directory/selected-series scanning now
   opens each file, reads at most the first 132 bytes to verify the DICM magic,
   rejects non-DICOM files immediately without reading the rest, and enforces a
   512 MiB maximum DICOM file size (checked via metadata and a bounded read)
   before allocating/reading the payload. Oversized files are reported as
   skipped with a clear size-limit reason while other good series still load.

Limitations: redaction is token-based (identifier strings and PN name parts)
and does not attempt DICOM PS3.15 profile conformance beyond these fields;
burned-in pixel text remains the caller's responsibility. The 512 MiB file
size bound is fixed for now (synthetic and typical compressed/uncompressed
series are far below it). Directory reporting uses the first source file's
parent if a split series somehow spans multiple directories; normal series all
live in one directory so the reported path can be opened directly.

## D54 — Verification record after third review fixes (2026-12-25)

- `cargo test --offline` passed: 198 integration tests across CLI (19), JPEG
  Lossless (12), JPEG DCT (7), JPEG-LS (10), parser (18), RLE (6), sequences
  (7), enhanced (21), fix12 (11), lossy labels (2), MCP (15), MCP fixes (7),
  rendering (25), render pinning (2), review2 (6), third-review fixes (7), and
  volume assembly (23); 0 failed, 2 ignored (opt-in release performance tests).
  Doc-tests passed.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies, no network, and no git commands were used. All tests
  generate synthetic DICOM bytes; no patient data or clinical files were added.

## D55 — Closing-review fixes: pass assignment, allow-listed MCP privacy,
## folder ids, and per-folder recursive listings (2026-12-25)

Tests were added first in `tests/review4.rs` and observed failing before the
fixes: dynamic phase slices were reported mixed as `[0, 110, 20]` with
`temporal_pass=1`; the default MCP response leaked `Clinic`, a malformed
optional warning value, and `[redacted]`-corrupted UIDs; and recursive listing
announced `folderA` with 8 slices while opening that folder returned 4. No
crates, network, or git commands were used. Earlier decisions superseded here:
D53's token rewriting/redaction and time-based pass ordering, and D53's
single-source-directory wording for recursive listings.

1. **Dynamic pass assignment:** removed `AcquisitionTime` and `ContentTime`
   from `temporal_key`, `split_order_key`, `candidate_features`, and the
   attribute priority, restoring the D45/ff3c401 occurrence-rank pass
   assignment based on trigger/frame-reference/acquisition-number/temporal
   identifiers/instance number. Out-of-order or midnight-crossing times can no
   longer swap slices between phases. The parser fields and duplicate identity
   check still compare `AcquisitionTime`/`ContentTime` (explicitly in
   `exact_duplicate_equal`), so blank/different-time-point slices are still not
   collapsed as exact duplicates. Regression tests cover unsorted
   AcquisitionTime and cross-midnight ContentTime dynamic series, and that
   differing ContentTime values are not dropped as duplicates.
2. **Privacy without text rewriting:** removed all identifier token redaction
   and `sanitize_text`/`sanitize_value` rewriting (and the parser's
   PatientName/PatientID/PatientBirthDate/AccessionNumber extraction) that
   could leak Latin-1/case-varied names, corrupt UIDs/modality/JSON keys (for
   example PatientID `826`), and missed folder/file names. By default MCP
   outputs only an allow-list: UIDs, modality, fixed enumerated/numeric
   attributes (dimensions, spacing, b-value/gradient, allow-listed canonical
   DICOM body parts, window/plane/shape/direction enums, fixed formulas, and
   numbers). Descriptions (study/series/split) are omitted, skipped entries
   omit file names and use fixed safe reason categories, malformed optional
   warning details are reduced to the fixed field-name warning, selected-series
   loading uses a private error path with no file/folder names or raw parser
   text, and default errors contain no filesystem paths. Default list responses
   refer to every folder (including root) by a deterministic opaque stable id
   `dir-<16 hex>` hashed from the root-relative folder path; every MCP tool
   accepts these ids as `directory`, and explicit caller-relative paths remain
   accepted and confined as before. `--show-free-text` (and aliases including
   `--show-real-text`/`--show-paths`) turns real text and paths on with no
   rewriting: raw descriptions, relative folder paths, skipped file paths,
   warnings, and public loader error details. README carries a clear warning
   that this flag may expose PHI.
3. **Listing/opening agreement across folders:** recursive directory scans now
   group and assemble series per parent folder (keyed by UID + source folder),
   so each listed entry's `directory` opens with the same slice count the
   listing announced. A series split across two folders is listed as separate
   per-folder entries instead of a combined 8-slice entry pointing at only one
   folder. Regression test splits an 8-slice series across two folders and
   verifies each entry opens with matching slices and works for probing.
4. **README:** rewrote the README concisely against current behavior, fixed the
   redaction/`directory` claims (default allow-list, opaque ids, explicit paths,
   flag warning), removed the obsolete statement that enhanced multi-frame is
   rejected, and condensed rambling performance/enhanced/limitation sections
   while keeping the medical-device notice and license.

## D56 — Verification record after closing-review fixes (2026-12-25)

- `cargo test --offline` passed: 202 integration tests across all test files
  (including 4 new `review4` tests); 0 failed, 2 ignored (opt-in release
  performance/profile tests in `tests/perf.rs`). Doc-tests passed.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies, no network, and no git commands were used. All tests
  generate synthetic DICOM bytes and temporary directories only.

## D57 — Last small review round: identifier validation, folder warnings,
## folder-scoped failures, confinement recheck, salted ids, body parts
## (2026-12-25)

Tests were added first in `tests/review5.rs` and all six were observed failing
before the fixes (invalid UIDs/modality leaked verbatim, split-folder entries
had empty warnings, a truncated file in one folder hid the same series in
another folder, a cached folder id followed a newly created junction and read
outside the root, folder ids were identical across server runs, and standard
body-part terms such as `COCHLEA`/`CSPINE` were omitted). No crates, network,
or git commands were used.

1. **UID and modality validation:** default MCP output now emits a UID only if
   it has valid DICOM UID syntax (non-empty digits/dots components, no empty
   components, length <=64) and a modality only if it is a known DICOM modality
   code. Invalid values (including skipped-series `uid`s and split-derived UIDs
   containing `#`) are replaced by a stable per-server-run hash token: UID
   replacements use valid numeric UID syntax (`2.25.<hash>`) and modality
   replacements use a known modality code from a deterministic hash-selected
   pool. Replacements are cached in per-server maps and every MCP tool accepts
   a replacement `series_uid` (including skipped-series selection errors and
   derived/split volumes) by resolving back to the raw value internally; private
   loader errors report the replacement rather than raw free text. With
   `--show-free-text`, raw real values are emitted as before.
2. **Split-folder partial warning:** MCP scans and selected-series loads share
   a warning helper that checks whether any other folder under the root
   contains a file with the same base SeriesInstanceUID (ignoring a `#hash`
   suffix). When true, a fixed warning is added: `series is split across
   multiple folders: this volume contains only the files in one folder and may
   be partial`. It appears in recursive/flat `list_series`/`list_studies`
   warnings and render metadata, and non-empty warnings are also included in
   `probe_voxel`, `region_statistics`, `volume_extrema`, and `line_profile`
   JSON results.
3. **Folder-scoped truncation/unusable files:** recursive scanning keys
   per-file skip reasons, non-image reasons, and unreadable-file poisoning by
   `(SeriesInstanceUID, source directory)` instead of global UID. A truncated or
   unreadable file in one folder now only makes series incomplete in that
   folder; the same series in another folder remains listed and opens with the
   same slice count. File-level skipped entries are still reported, and the
   DirectoryScan skip-reason map drops UIDs that did produce a usable volume.
4. **Confinement recheck for cached folder ids:** every resolution of a cached
   folder id now re-walks the relative components from the canonical root,
   rejects any symbolic link/reparse point/junction (including one created at
   the cached path after listing), verifies canonical containment under the root,
   and invalidates the cached id on failure. Explicit paths retain the same
   per-use checks.
5. **Salted folder ids:** each MCP server run generates a random salt (time,
   PID, atomic counter, stack address mixed with `mix64`). Folder ids are now
   `dir-<16 hex>` hashes of `(salt, root-relative path)`, stable within a run
   and different across runs, so a guessed folder name cannot confirm an id.
   Ids from another run are rejected while explicit caller paths still work.
6. **BodyPartExamined allow-list:** expanded the default canonical uppercase
   allow-list to cover the standard DICOM defined terms, including the missing
   `CSPINE`, `LSPINE`, `TSPINE`, `HEADNECK`, `COCHLEA`, `CORNEA`, `ILIAC`,
   `JAW`, `MANDIBLE`, `MASTOID`, `MAXILLA`, `NOSE`, `ORBIT`, `OVARY`,
   `PANCREAS`, `PAROTID`, `PENIS`, `PITUITARY`, `RADIUS`, `RIB`, `SPLEEN`,
   `STERNUM`, `TIBIA`, `ULNA`, `VAGINA`, and `WHOLEBODY` alongside existing
   terms. Unknown/free-text body parts remain omitted unless
   `--show-free-text` is set.

README was updated for identifier replacements, salted per-run folder ids,
per-use confinement rechecks, split-folder partial warnings, folder-scoped
file failures, expanded body-part terms, and warning fields on selected tools.

## D58 — Verification record after last small review round (2026-12-25)

- `cargo test --offline` passed: 208 integration tests across all test files
  (including 6 new `review5` tests); 0 failed, 2 ignored (opt-in release
  performance/profile tests in `tests/perf.rs`). Doc-tests passed.
- `cargo clippy --offline --all-targets -- -D warnings` passed with no
  warnings.
- `cargo fmt --check` passed.
- No new dependencies, no network, and no git commands were used. All tests
  generate synthetic DICOM bytes and temporary directories only.
