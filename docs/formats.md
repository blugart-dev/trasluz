# Formats, geometry and limits

**Trasluz is not a medical device: not for diagnosis, treatment or any medical decision.**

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
See the performance and resource-bounds decisions in [decisions.md](decisions.md).

## What is not covered

- **No clinical validation or regulatory clearance.** The tests of the repository use
  only generated synthetic files. The program was also tried on public de-identified
  studies, which are not included, and never next to a scanner nor in a clinic. Lossy compressed values are approximations and
  must not be treated as quantitative measurements; compression method/ratio
  metadata beyond the warning is not surfaced.
- **Whose the reports are, without images to compare them with.** The check compares the
  patient of the DICOM files that are not images with that of the images. In a copy with only
  reports it says nothing of whose they are, nor of a PDF that is not inside a DICOM file, nor
  of the names in the `DICOMDIR`. It does not read what a report says inside. With 200 or
  more different identities among the images, the reports are not compared.
- **Positions kept elsewhere.** A reconstructed SPECT says where it lies inside
  `DetectorInformationSequence` (0054,0022), and the mosaics of United Imaging in
  private elements. They are not read: these images are seen one by one, without 3D,
  and the check says that Trasluz finds no position, not that there is none.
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
  streams and colour RLE/JPEG/JPEG-LS cines. `tests/hostile` spoils files of every kind,
  the requests to the viewer and the messages to the MCP server, thousands of each in
  every run of the tests and as many as wanted by hand. It does not follow which code
  has been reached: there is no coverage-guided fuzzing, formal verification, sanitizer run, 32-bit test, or multi-machine benchmark.
  Memory limits are caps on what the images need; only compressed data that
  no image needs is streamed. Default MCP mode avoids file-content
  and file-system strings by allow-list (not by text rewriting): invalid UIDs
  and modality values are replaced by stable per-run hash tokens, folder ids
  are salted per run, and cached folder ids are re-confined on every use. The
  `--show-free-text` flag exposes real descriptions/paths/file names, raw
  UIDs/modality, and raw error/warning details with no redaction; burned-in
  pixel text is never redacted.
