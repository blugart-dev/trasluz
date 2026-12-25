# Decisions

This document records the technical decisions behind `voxel`. It is organised
by topic rather than by chronology.

## Scope, crate layout, and dependencies

- The package is both a library crate (`voxel`) and a binary (`voxel`).
- Dependencies are limited to `png`, `serde`, and `serde_json`; DICOM parsing,
  compression decoders, geometry, and rendering are local code.
- `src/error.rs` exposes one public `Error` enum with categories for I/O,
  parsing, unsupported input, non-image objects, geometry, rendering, and
  usage errors.
- `src/dicom` owns Part 10 parsing and pixel decoding, `src/volume` owns
  scanning/grouping/geometry/assembly/probing, `src/render` owns reslicing,
  MIP, windowing, and PNG encoding, `src/doctor` owns the study health check
  (folder/DICOMDIR/ZIP input, localized report, thumbnails, request text),
  `src/cli.rs` owns the command line, and `src/mcp` owns the read-only stdio
  server.
- All test DICOM data is generated synthetically at run time; no patient data
  or binary fixtures are stored in the repository.
- `voxel` is not a medical device. Licence is `MIT OR Apache-2.0`.

## DICOM Part 10 parsing and transfer syntaxes

- A file must contain a 128-byte preamble followed by the ASCII magic `DICM`.
  Missing magic or truncation is a parse error, never a panic.
- File Meta Information (group `0002`) is always parsed as Explicit VR Little
  Endian. The dataset uses the transfer syntax named by `(0002,0010)`.
- Supported transfer syntaxes:
  - `1.2.840.10008.1.2` — Implicit VR Little Endian
  - `1.2.840.10008.1.2.1` — Explicit VR Little Endian
  - `1.2.840.10008.1.2.1.98` — Encapsulated Uncompressed Explicit VR Little Endian
  - `1.2.840.10008.1.2.1.99` — Deflated Explicit VR Little Endian
  - `1.2.840.10008.1.2.2` — Explicit VR Big Endian
  - `1.2.840.10008.1.2.5` — RLE Lossless
  - `1.2.840.10008.1.2.4.50` — JPEG Baseline (SOF0, 8-bit)
  - `1.2.840.10008.1.2.4.51` — JPEG Extended Sequential (SOF1, 8/12-bit)
  - `1.2.840.10008.1.2.4.57` — JPEG Lossless Process 14
  - `1.2.840.10008.1.2.4.70` — JPEG Lossless Selection Value 1
  - `1.2.840.10008.1.2.4.80` — JPEG-LS Lossless
  - `1.2.840.10008.1.2.4.81` — JPEG-LS Near-Lossless
  - `1.2.840.10008.1.2.4.90` — JPEG 2000 Lossless
  - `1.2.840.10008.1.2.4.91` — JPEG 2000 (lossy)
- Other syntaxes fail with an
  unsupported-transfer-syntax error naming the UID.
- Explicit VR Big Endian keeps File Meta Information Explicit VR Little Endian
  while tags, lengths, and numeric values in the dataset use big-endian byte
  order (including 16-bit pixel words). Encapsulated Pixel Data is rejected
  under Big Endian.
- Deflated Explicit VR Little Endian uses a local RFC 1951 raw DEFLATE
  inflater (no zlib/gzip header and no compression crate). Inflation output is
  bounded by the configured decode memory budget before allocation/copying, so
  deflate bombs fail as parse errors instead of exhausting memory. A single
  trailing zero pad byte for DICOM even-length padding is accepted.
- Encapsulated Uncompressed Explicit VR Little Endian requires encapsulated
  undefined-length Pixel Data. Its Basic Offset Table maps frames to fragments
  (empty BOT supports one fragment per frame; single-frame may span fragments);
  each frame's concatenated uncompressed bytes are validated against the
  expected stored length (allowing one odd-length pad byte) and decoded with
  little-endian samples.
- RLE and JPEG transfer syntaxes require encapsulated, undefined-length Pixel
  Data. Defined-length Pixel Data under those syntaxes is rejected;
  encapsulated Pixel Data under uncompressed syntaxes (except Encapsulated
  Uncompressed `.98`) is rejected.
- Explicit VR long forms use the two reserved bytes plus 4-byte length for
  `OB`, `OD`, `OF`, `OL`, `OV`, `OW`, `SQ`, `SV`, `UC`, `UN`, `UR`, `UT`, and
  `UV`; other valid two-letter VRs use the 2-byte length form. Invalid VRs are
  errors.
- Tag constants and VR expectations follow DICOM PS3.6. In particular,
  `DimensionDescriptionLabel` is `(0020,9421)`, `CardiacCyclePosition` is
  `(0018,9236)`, and `SeriesInstanceUID` uses VR `UI`.

## Sequences, malformed input, and limits

- Explicit VR `SQ` elements are parsed structurally with defined or undefined
  lengths, including nested and mixed items.
- In Implicit VR, unknown defined-length elements are skipped as opaque bytes;
  undefined-length elements are validated using sequence item/delimitation
  rules.
- Sequence recursion is capped at 64 levels.
- Every read is bounds-checked; declared lengths are never trusted for
  allocation. Malformed or truncated input returns `Err`.
- Limits include `64` sequence levels, `65,535` declared frames, `65,536`
  encapsulated fragments, and `16,777,216` samples per frame.
- Total decode memory is configurable (default 2 GiB) through
  `VOXEL_DECODE_MEMORY_MB` (with the documented aliases) or the explicit-budget
  parser API. Budget errors are reported as parse errors and become skipped
  entries during directory scans.

## Pixel formats, frames, and compression

- Grayscale (`MONOCHROME1`/`MONOCHROME2`, single sample) and color images are
  supported. Color photometric interpretations are `RGB`, `YBR_FULL`,
  `YBR_FULL_422`, and `PALETTE COLOR`, with planar configuration 0 or 1 for
  RGB/YBR_FULL and planar 0/1 handled for 422 as well. Color frames are
  normalized to interleaved 8-bit RGB channels for rendering/probing:
  - RGB channels pass through; planar 0 is interleaved and planar 1 is separate
    channel planes.
  - `YBR_FULL` uses full-resolution Cb/Cr; `YBR_FULL_422` stores horizontal
    pairs of Y values with shared Cb/Cr (interleaved `Y1,Y2,Cb,Cr` for planar
    0; subsampled chroma planes for planar 1). DICOM YCbCr-to-RGB coefficients
    are applied with rounding/clamping.
  - `PALETTE COLOR` maps indices through the Red/Green/Blue Palette Color
    Lookup Table descriptors/data (8 or 16 bits per entry, 8- or 16-bit
    palette indices). Missing/incomplete palette LUTs are refused clearly.
  - RGB/YBR color requires `SamplesPerPixel=3`, 8-bit unsigned samples, and
    `PlanarConfiguration` 0/1; `PALETTE COLOR` requires `SamplesPerPixel=1`.
    JPEG/RLE/JPEG-LS/JPEG Lossless color streams remain unsupported. JPEG 2000
    color accepts `RGB`, `YBR_FULL`, `YBR_RCT`, and `YBR_ICT` with three
    full-resolution components and 8–16-bit signed or unsigned samples; inverse
    RCT/ICT produces RGB, and non-MCT `YBR_FULL` applies DICOM YCbCr-to-RGB
    conversion after level-shift/clamping.
  - Color data may lack patient geometry. Missing `PixelSpacing`,
    `ImagePositionPatient`, or `ImageOrientationPatient` is accepted for color
    and yields a slice-only series (axial/native frames) that is marked
    non-measurable; burned-in text/annotations are possible and every color
    image carries a warning saying so.
- All color series are viewable slice by slice as RGB PNGs. MIP, region
  statistics, volume extrema, line profiles, and scalar rescaled values are
  gray-only operations and are refused for color with clear reasons. Probing a
  color voxel returns the three RGB channel values (CLI/MCP JSON includes
  `channels` and channel aliases); patient millimetres are only reported when
  geometry exists.
- `BitsAllocated` must be 8 or 16, with `BitsStored <= BitsAllocated` and
  `HighBit == BitsStored - 1`. Unsigned values are masked to `BitsStored`;
  signed values are masked and sign-extended from bit `BitsStored - 1`.
- Parsed samples expose `i32` raw values; rescale slope (default 1) and
  intercept (default 0) are stored per frame/slice as finite `f64`s.
- `NumberOfFrames` defaults to 1. Volume assembly accepts only single-frame
  images; multi-frame objects are handled through enhanced functional groups
  or rejected clearly.
- Uncompressed Pixel Data may include one trailing even-length pad byte; any
  other length mismatch is an error.
- Assembled volumes store compact 16-bit raw samples plus a signedness flag,
  preserving 8-bit and 16-bit signed/unsigned values exactly while halving
  volume memory. The public parser frame representation remains `Vec<i32>`.
- Selected-series loading decodes only the requested native frame(s). Enhanced
  multi-frame objects map each native slice to `(path, frame_index)` so corrupt
  unrequested frames do not block another requested frame.
- RLE Lossless:
  - Basic Offset Table is validated; an empty BOT allows one fragment per
    multi-frame frame or all fragments concatenated for a single frame.
  - Each frame starts with the 16-entry little-endian segment header; 8-bit
    uses one segment and 16-bit uses two segments in most-significant-byte then
    least-significant-byte order.
  - PackBits supports literal runs, repeat runs, and no-op `128`; overrun,
    underrun, and truncation are errors.
- JPEG Lossless Process 14/SV1 supports single-component grayscale SOF3
  streams, defined/undefined predictors and point transforms as permitted by
  the two syntaxes, Huffman decoding, restart markers, multi-frame streams, and
  arbitrary fragment assembly.
- JPEG Baseline/Extended Sequential DCT supports single-component 1x1 sampling,
  8/12-bit SOF0/SOF1, DQT/DHT/DRI/SOS validation, restart intervals, multi-frame
  streams, and BOT/no-BOT fragment assembly. It uses an integer ISLOW IDCT
  matching libjpeg conventions; unsupported progressive, arithmetic, lossless,
  color, hierarchical, or multi-scan streams are rejected.
- JPEG-LS supports single-component grayscale precision 2–16 for `.80`
  (lossless) and `.81` (near-lossless), LOCO-I regular and run modes, adaptive
  Golomb-Rice coding, `0xFF` escaping, LSE type-1 overrides, multi-frame
  streams, and BOT/no-BOT assembly. Unsupported interleaving, mapping/palette
  tables, point transforms, DNL zero-height frames, and nonzero restart
  intervals are rejected.
- JPEG 2000 supports raw codestreams and JP2 wrappers, tiles and tile-parts,
  all five progression orders, precincts, multiple layers, code-block style
  flags (including selective bypass, termination, context reset, vertical
  causal context, predictable termination, and segmentation symbols),
  reversible 5/3 and irreversible 9/7 wavelets, RCT/ICT, 1 and 3 components,
  8–16-bit signed/unsigned samples, and fragmented/multi-frame BOT assembly.
  Code-blocks are decoded in parallel with `std::thread::scope` bounded by
  available parallelism; malformed marker/packet/bitplane counts,
  unsupported ROI/POC/packed-packet/Part 2 MCT markers, and excessive
  coordinate/tile/code-block counts fail with clear errors. Lossy 9/7
  reconstruction uses the standard midpoint truncation behavior; `.91`
  streams and `LossyImageCompression=01` add a volume warning.
- Lossy transfer syntaxes (`.50`, `.51`, `.81`, `.91`) and `LossyImageCompression`
  tag value `01` add a volume warning that reconstructed values are
  approximate. Lossless syntaxes warn only when tagged `01`; invalid non-empty
  tag values are parse errors.
- Color frames are stored compactly as RGB `u16` channel values in the selected
  frame cache and in slice-only color volumes; memory budgets account for the
  three channels.

## Directory scanning and skipped entries

- Directory scans are flat by default: regular files in sorted name order are
  processed; subdirectories are represented as skipped entries and not
  traversed. Slice ordering never depends on file names.
- Before reading a file payload, scanning verifies the 132-byte preamble/magic
  and enforces a 512 MiB maximum DICOM file size. Symbolic links and Windows
  reparse points are not followed.
- Unusable regular files or malformed objects are reported as file-level
  skipped entries and do not hide usable files. Parsed images are grouped by
  `SeriesInstanceUID` in ascending UID order and assembled independently.
- A refused group is reported as a series-level skipped entry. If a skipped
  file's readable UID matches a parsed group, that group is reported incomplete
  and is not assembled as a partial series.
- Non-image DICOM objects (structured reports, presentation states, Raw Data,
  private non-image SOP classes, and objects without Pixel Data) produce
  `Error::NotImage` and file-level skips only. They do not poison real images
  sharing their SeriesInstanceUID.
- `voxel series` always emits `{"series":[...],"skipped":[...]}`. File entries
  come first sorted by file name, followed by series entries sorted by UID.
  An empty or all-unusable readable directory succeeds with an empty series
  list; a missing/unreadable directory is an error.
- Selecting a skipped UID fails with the recorded reason; selecting an unknown
  UID fails as not found. Usable series remain selectable when other entries
  are skipped.
- Metadata-only scanning structurally validates payloads without reconstructing
  samples so `series` and MCP discovery remain bounded.

## Geometry, ordering, and volume splitting

- Required assembly inputs are non-empty Series Instance UID and Modality,
  Rows/Columns, Pixel Data, positive finite PixelSpacing, finite
  ImagePositionPatient and ImageOrientationPatient, bit layout, and pixel
  representation (default unsigned).
- Orientation row and column direction cosines must be unit length and
  orthogonal within `1e-4`; the normal is `cross(row_dir, col_dir)`. All slices
  in a volume must share orientation within `1e-4` per component.
- Native axes (I=columns/row_dir, J=rows/col_dir, K=slices/normal) are assigned
  one-to-one to patient axes by maximizing the sum of absolute dot products
  over the six permutations. Near ties within `1e-12` choose the
  lexicographically first assignment, making 45-degree boundaries deterministic.
- The ordering normal is oriented toward the positive assigned patient axis
  (`+Z` axial, `+Y` coronal, `+X` sagittal). Slices are sorted ascending by
  projection of ImagePositionPatient onto that normal.
- Slice identity uses a full 3-D position tolerance of `0.01 mm`. Exact
  duplicate slices (same position, geometry, rescale, identity/grouping
  attributes, and identical pixel digest) are dropped with a warning. Differing
  pixels at the same position are never merged; they are refused unless real
  distinguishing attributes allow splitting.
- In-plane spacing must agree across slices within relative `1e-3` and
  absolute `1e-4 mm`.
- Linear gantry-tilt/shear stacks are supported. Per-slice origins are
  decomposed into the ordering normal and in-plane `(row, col)` drift; a
  least-squares single-shear slope is fitted. Residuals beyond the in-plane
  tolerance are refused as irregular offsets.
- Nominal z spacing uses a consistent positive `SpacingBetweenSlices` hint when
  every gap is an integer multiple of it, otherwise the smallest positive
  actual gap for multi-slice stacks, or `SpacingBetweenSlices` then
  `SliceThickness` then `1.0 mm` for a single slice. Gaps are reported as
  warnings and preserved geometrically using actual `z_positions_mm`.
- Invalid, non-positive, or conflicting spacing/thickness hints are ignored
  with a warning rather than refusing the series; `SpacingBetweenSlices` and
  `SliceThickness` remain advisory and actual positions are authoritative.
- A maximum axis deviation from the assigned patient axes above 0.5 degrees
  (with `1e-6` degree tolerance) appends a tilt warning. Tilted volumes remain
  assembled and renderable.
- `spacing_mm` in JSON is `[z, y, x]`: nominal slice spacing, row spacing
  (PixelSpacing[0]), and column spacing (PixelSpacing[1]).
- Splitting:
  - Candidate grouping considers orientation, dimensions, and distinguishing
    attributes such as echo, inversion, diffusion, temporal/pass identifiers,
    stack/dimension indices, and frame/image type. Spatial dimensions take
    priority over slice-varying attributes.
  - When repeated positions remain, temporal keys (`TriggerTime`,
    `FrameReferenceTime`, numeric `AcquisitionNumber`,
    `TemporalPositionIdentifier`/`Index`, `InstanceNumber`, acquisition/content
    times, cardiac cycle position) order occurrences into passes when they yield
    fewer valid volumes and are not equal.
  - Split volumes receive stable hash-based derived UIDs and descriptions of
    their distinguishing features, ordered deterministically by temporal keys,
    echo/inversion time, b-value, gradient direction, and feature text.
- Siemens mosaics:
  - Mosaics are detected from `ImageType` containing `MOSAIC` or a mosaic count
    greater than one. CSA Image/Series Header Info and private `(0019,100A)`
    provide tiled count fallback and optional slice normal/spacing fields;
    conflicting counts are refused.
  - Tiles are unpacked in row-major order with square `ceil(sqrt(N))` grids
    (stored dimensions must divide evenly). The mosaic `ImagePositionPatient`
    is treated as the whole-mosaic corner; tile origin is shifted by half the
    difference between mosaic and tile dimensions along row/column directions.
  - CSA `SliceNormalVector`, when present, must align with the DICOM orientation
    normal within absolute dot product 0.9 and determines slice progression
    direction. Missing CSA geometry is skipped with a clear reason; assuming
    spacing from `SliceThickness` or slice order from the DICOM normal emits an
    explicit assumption warning.
  - CSA diffusion `B_value` and `DiffusionGradientDirection` fall back to
    top-level diffusion metadata when needed.

## Probe and voxel semantics

- `--voxel x,y,z` uses zero-based integer indices: x=column, y=row, z=ordered
  slice index. Slice 0 is the minimum patient coordinate along the assigned
  positive axis (most inferior axial, most anterior coronal, most
  patient-right sagittal).
- `value` is the raw sample rescaled by that slice's own slope and intercept as
  `f64`, with `-0.0` normalised to `0.0`.
- `patient_mm` is the DICOM LPS position of the voxel center. For tilted stacks
  it uses the slice's actual origin and drift.

## Rendering geometry and resampling

- All orthonormal bases are renderable: axial, coronal, sagittal, small tilts,
  and fully oblique acquisitions. Non-orthonormal bases are rejected during
  volume validation and manual-volume rendering.
- `axial`, `coronal`, and `sagittal` select the native volume plane closest to
  the corresponding patient plane. Reslicing stays on native volume axes; there
  is no extra rotation into patient space.
- Screen orientation follows radiological convention:
  - axial: columns along `+X` (patient right on screen left), rows along `+Y`
    (anterior at top);
  - coronal: columns along `+X`, rows along `-Z` (superior at top);
  - sagittal: columns along `+Y` (anterior at left), rows along `-Z` (superior
    at top).
- Slice index 0 is the minimum patient coordinate along the plane normal;
  indices increase along the positive patient axis, reversing native index
  order when the native axis runs opposite that patient axis. The index range
  is the count of the selected normal volume axis.
- Output pixel spacing is the smallest native axis spacing. Output grids align
  with native axes and use square physical pixels, preserving aspect ratio for
  anisotropic voxels.
- Coordinate mapping uses native-axis millimetres relative to the first voxel
  center, with `ceil(extent / s - 1e-9)` output dimensions and half-pixel
  centers. Normal-axis sampling uses actual slice positions. Interpolation is
  clamped trilinear sampling of per-slice rescaled values.
- Missing-slice gaps remain physical gaps in the output extent and are
  interpolated across actual slice positions.
- MIP projects along the selected normal axis using native plane centers,
  takes the maximum rescaled value before windowing, and uses the same grids,
  orientation, and index rules as slices.
- Gantry-tilt/shear rendering:
  - Native axial slices remain acquired pixels with no in-plane shear
    resampling or background masking.
  - Coronal, sagittal, and MIP views use a virtual unsheared grid. Each sample
    maps to acquired slice `k` at `((I - drift_row[k]) / dx, (J -
    drift_col[k]) / dy)` with bilinear in-plane interpolation; points outside
    the acquired footprint are background `0`.
  - Footprint bounds along I/J are the union of all shifted slice footprints;
    MIP skips invalid samples instead of treating background as data.
  - Shear-corrected views report `voxel_affine_exact: false` and include shear
    metadata when tilted.
- Image limits are 16,384 pixels per dimension and 33,554,432 pixels total.
- Render view options support crop/zoom; output remains capped by `max_size`.
- Index errors report inclusive maximum bounds consistently.

## Windowing, PNG, and automatic windows

- `C,W` requires finite `C` and finite `W > 0`. With `low = C - W/2` and
  `high = C + W/2`, values at or below `low` map to `0`, values at or above
  `high` map to `255`, and interior values map to half-away-from-zero
  `round((v - low) / W * 255)`.
- `MONOCHROME1` inverts windowed values after leveling; background masking for
  shear-corrected outside-data pixels is not windowed.
- PNG output is deterministic 8-bit grayscale with no ancillary metadata.
- MCP automatic windows for non-CT data are computed from the rescaled values
  actually displayed by the requested view, with a repeated background cluster
  ignored before taking 2nd/98th percentiles. Cache keys include plane, index,
  MIP flag, size, crop, and zoom.

## CLI contract

- Commands:
  - `voxel series <dir>`
  - `voxel slice <dir> --series UID --plane P --index N --window C,W --out f.png`
  - `voxel mip <dir> --series UID --plane P --window C,W --out f.png`
  - `voxel probe <dir> --series UID --voxel x,y,z`
  - `voxel doctor <path> [--lang es|en] [--out report.html] [--json-out report.json] [--show-free-text]`
  - `voxel mcp <dir> ...` starts the stdio server.
- Flags may appear in any order after `<dir>` and accept `--flag value` or
  `--flag=value`. Missing, duplicate, unknown, or invalid options are usage
  errors.
- `series` writes compact JSON with `uid`, `modality`, `rows`, `cols`,
  `slices`, `spacing_mm`, `warnings`, optional `description`, and skipped
  entries. `probe` writes `{"value":...,"patient_mm":[x,y,z]}`.
- `slice`/`mip` write only the PNG to `--out`, create no missing parent
  directories, and write JSON warnings to stderr. All failures exit non-zero
  with a diagnostic on stderr and no panic text.
- Volume assembly enforces the configured total decode/volume memory budget so
  multi-file series exceeding it are rejected before rendering.
- `doctor` writes compact JSON to stdout (or `--json-out`) and the
  self-contained HTML report to `--out` (default
  `voxel-doctor-report.html` in the working directory). `--lang` defaults to
  `es`; invalid languages/options are usage errors. The input may be a folder
  or `.zip` path.

## Study doctor (health check)

- Motivation: a person who received a CD/USB/download may not be able to open
  it or know what is inside. The doctor's output is deliberately plain-language
  and actionable, not a diagnostic or viewer replacement.
- Inputs:
  - Folders are walked recursively in sorted order without following symbolic
    links or Windows reparse points, with file/depth limits.
  - ZIP archives are read entirely in memory with the local RFC 1951 inflater.
    Archive bytes, entry count, per-entry declared size and total declared
    uncompressed bytes are bounded; entry inflation is bounded by both declared
    size and the 512 MiB DICOM cap and checked against its CRC. Encrypted,
    multi-disk, ZIP64 and non-stored/DEFLATE methods are refused/reported;
    unsafe paths (absolute, drive-letter, NUL, `..`) are blocked and never
    extracted to disk.
  - When a `DICOMDIR` is present its Directory Record Sequence is parsed for
    `ReferencedFileID` entries. Resolved paths must remain relative to the
    media root; missing references and present-but-unreferenced files are
    listed separately. DICOMDIR itself is excluded from study series/non-DICOM
    counts. Patient identity records are ignored.
- Findings:
  - Files are parsed metadata-only, grouped by StudyInstanceUID and
    SeriesInstanceUID, and assembled metadata-only for geometry/spacing checks.
    Truncated, corrupt, unsupported compression/feature, non-image DICOM,
    no-geometry, oversized and unreadable files are classified and associated
    with their recoverable study/series where possible.
  - Series with a few failed/truncated files are still usable when the readable
    images assemble; they are reported as "usable with problems" with counts of
    images that open and a 3D-impact notice. Only a series with no readable
    images (or an unassemblable geometry) is "cannot be used". Non-image DICOM
    objects sharing a series UID do not poison an otherwise valid image series.
  - Missing slices between observed positions are recomputed from the volume's
    nominal spacing and actual slice positions; non-uniform spacing, dropped
    identical duplicates, refused duplicate positions, irregular in-plane
    offsets, tilt, gantry tilt and lossy compression are reported separately.
  - Unsupported compression is reported by language-localized human-readable
    transfer syntax name (for example "JPEG 2000 Parte 2"/"JPEG 2000 Part 2",
    JPEG-LS, RLE) plus the numeric UID when no name is known.
  - Patient identity inconsistency within a study compares non-empty
    PatientName, PatientID, PatientBirthDate and AccessionNumber values (and
    series UIDs appearing under multiple studies). Only the conflicting field
    names/counts are reported; identity values are never emitted in JSON, HTML,
    request text, issue messages, or even with free-text mode.
  - Non-DICOM content is reported only for viewer/executable files, PDFs and
    JPEGs; other stray files are ignored by the doctor report.
- 3D recommendation:
  - Usable grayscale series with geometry and more than one image are
    `primary_volume` and `use_for_3d=true`; series with localizer/scout or
    derived/MPR/MIP image type/description are excluded with a plain reason;
    single-image, colour/slice-only and unusable series are likewise excluded.
    The best candidate is `preferred_for_3d` and ordered deterministically by
    fewer spacing/duplicate issues, then series/study order.
- Verdict levels and report layout:
  - Top-level, per-study and per-series status uses three plain levels:
    complete-as-far-as-can-be-known, usable-with-problems, and cannot-be-used.
    Any known missing/irregular/duplicate slices, bad files, unsupported
    compression, missing geometry, identity inconsistency, or DICOMDIR problem
    on otherwise usable data yields usable-with-problems.
  - HTML order is optimized for a non-expert phone reader: one-line disclaimer,
    one-sentence verdict, what-is-wrong, what-to-do (ready-to-send request text
    with a copy button), what-is-inside (one card per series with plain name
    and thumbnail), collapsed technical details (UIDs, DICOMDIR, ZIP, counts),
    then short disclaimers. Empty sections and zero counters are omitted.
  - Series cards use plain names composed from modality and allow-listed body
    part (for example "TAC de tórax" / "CT of the chest").
- Output and privacy:
  - JSON is the source of truth; HTML is generated from the same report and
    embeds responsive CSS and per-series PNG thumbnails as data URIs with no
    external assets/network. Thumbnails decode the first readable image of a
    series and always carry the burned-in-text warning.
  - Default output applies the same allow-list privacy policy as MCP: no
    descriptions, file names, paths, raw DICOMDIR references, invalid
    UIDs/modalities or raw parser details; valid DICOM UIDs/modality codes and
    allow-listed body parts remain. `--show-free-text` exposes the other free
    text/paths (never identity values) and is available in both CLI and MCP
    server modes.
  - Both `--lang es` (default) and `--lang en` localize report prose, labels,
    categories, roles, statuses, plain series names, disclaimers, why-not
    messages and the ready-to-send request text. Internal codes and other
    language's strings are not emitted in human-facing values or messages.
  - The report always carries the completeness caveat and short legal/privacy/
    thumbnail disclaimers; it never claims the study is complete and provides
    no medical interpretation. The request text asks the issuing centre for a
    correct, complete copy listing the actual structural problems without
    patient data.
- MCP:
  - The read-only `doctor` tool accepts a confined folder or relative `.zip`
    path (or opaque folder id) plus `lang` (`es` default/`en`), applies the
    server's privacy mode, runs the same library check, and returns the JSON
    report plus `html_report` as text content.

## MCP server

- The MCP server is read-only, stdio-based, newline-delimited JSON-RPC 2.0,
  implemented with `serde_json` only. Supported protocol versions are negotiated
  from the advertised list, falling back to the latest.
- Tools are `list_series`, `list_studies`, `render_slice`, `render_mip`,
  `probe_voxel`, `region_statistics`, `volume_extrema`, `line_profile`, and
  `doctor`.
- Root confinement:
  - Server root is canonicalized; paths are confined to it and reject absolute
    paths, `..`, NULs, symlinks, and Windows reparse points.
  - Cached folder IDs are revalidated for confinement and directory
    fingerprints on reuse.
  - Responses never reveal host paths above the root.
- Directory IDs are opaque salted `dir-<hex>` tokens unique per server run.
  Current-session IDs work across all tools and repeated listings; IDs from a
  previous run are rejected. Explicit relative paths remain accepted.
- UIDs and modalities are validated; invalid values are replaced with stable
  tool-usable tokens so listings and selection remain functional. Standard
  DICOM modality codes and body-part terms are allow-listed; unknown free text
  is omitted or tokenized.
- Privacy:
  - Patient name/ID/birth date and accession number are redaction tokens and
    are never emitted directly. Untrusted text is filtered and skipped file
    paths are sanitized.
  - Study/series free-text descriptions are omitted by default and exposed only
    with `--show-free-text` (identifiers still redacted).
  - Safe structural descriptors (modality, dimensions, spacing, split
    attributes, b-value, body-part allow-list) remain available.
  - Skipped entries carry safe reason categories by default and omit file names;
    `detail=true` exposes safe entries only.
- Listings:
  - `list_series` supports recursive metadata scanning; `list_studies` groups
    recursively by StudyInstanceUID with pagination (`limit`/`page_size`,
    `offset`/`page`, `total`, `has_more`, `next_offset`).
  - Split series across folders produce partial-volume warnings; listings and
    opening the listed directory agree. Recursive discovery does not follow
    links.
  - Responses are compact by default; `detail=true` restores verbose fields.
- Caching:
  - Volume cache entries are fingerprinted and revalidated; least-recently-used
    entries are evicted to stay within configured cache limits. Oversized
    individual volumes return clear budget errors.
  - Images/probes reuse cached volumes; auto windows are cached per view.
- Image coordinates:
  - `probe_voxel` and `region_statistics` accept native voxel/slice inputs or
    rendered-image pixel coordinates with render reference options. Mapping
    returns the native voxel actually used.
  - Region statistics support rectangles and circles; circles whose extent
    leaves the slice/image are rejected instead of clipped. Area is computed
    from sampled pixels and reported with mm counts.
  - Image-coordinate region statistics require a render whose normal is the
    native slice axis.
- Missing tools:
  - `volume_extrema` scans the whole volume or an exclusive voxel box and
    reports min/max values with voxel and patient coordinates.
  - `line_profile` samples between voxel or patient-mm endpoints with optional
    `step_mm`/`samples`, trilinear values, cumulative distance, patient
    coordinates, nearest voxels, and total length. Endpoints and all samples are
    bounds-checked on all three axes.
- Render metadata includes screen edges, image-to-voxel/patient mapping,
  warnings, and optional shear fields. Long formulas and slice-origin arrays
  are emitted only with `detail=true`, except information required to interpret
  shear-corrected mappings.
- Memory limits for MCP images and caches are configurable through the server
  entry points and environment variables documented in the README.

## Performance and resource bounds

- Directory processing and row rendering parallelize above workload thresholds
  using standard-library threads, with deterministic output independent of
  scheduling.
- Image decoding uses compact per-frame buffers and selective frame decoding;
  metadata scans avoid reconstructing samples.
- Split search converts candidate features to integer columns and uses hashed
  partitions with exact collision verification, avoiding quadratic cloning on
  high-dimension inputs.
- Metadata strings and split feature values are shared via reference counting
  to avoid per-frame copies on large enhanced objects.
- Rendering, scanning, and MCP caches enforce explicit dimension, file-size,
  memory, and cache limits to keep hostile or large inputs bounded.

## Known limitations

- Not a medical device; no clinical validation or fuzzing campaign is included.
- No DICOM networking or transfer syntaxes beyond those listed above. The
  doctor reads a DICOMDIR index only to audit referenced/missing/unreferenced
  media files; selected-series commands and MCP tools do not use DICOMDIR for
  selection. Color streams inside RLE/JPEG/JPEG-LS/JPEG Lossless remain
  unsupported.
- Doctor ZIP input supports standard single-disk stored/DEFLATE archives only
  (no encrypted, multi-disk or ZIP64 archives); thumbnails use the first
  readable image per series and may contain burned-in text. Doctor identity
  checks only cover the documented identity attributes and cannot prove a
  study is complete.
- Color support covers uncompressed `.2`/`.98`/`.99`/Explicit/Implicit syntaxes
  and 8-bit RGB/YBR plus 8/16-bit PALETTE COLOR indices; 16-bit RGB/YBR,
  signed color, segmented palette LUTs, color MIP/reslicing measurements, and
  color volume measurements are not supported. Color series without geometry
  are slice-only and marked non-measurable; burned-in pixel text is not
  interpreted or redacted.
- Siemens CSA geometry beyond the parsed header fields (for example ASCCONV
  text blocks) is not interpreted; mosaics requiring it are skipped clearly.
- Missing leading/trailing slices outside the observed range cannot be inferred
  from image positions alone.
- MCP automatic background rejection is a deterministic repeated-value heuristic,
  and line-profile values are trilinear samples rather than partial-volume
  modelling.
- MCP redaction is token-based for the documented identifiers; burned-in pixel
  text is outside its scope.
