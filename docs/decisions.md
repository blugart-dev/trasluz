# Decisions

This document records the technical decisions behind Trasluz. It is organised
by topic rather than by chronology.

## Scope, crate layout, and dependencies

- The package is both a library crate (`trasluz`) and a binary (`trasluz`).
  The product is called Trasluz. It was called voxel before: neither the old
  `VOXEL_*` variables nor the old folder of reports are looked at.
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
- Trasluz is not a medical device. Licence is `MIT OR Apache-2.0`.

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
  inflater (no zlib/gzip header and no compression crate). A single trailing
  zero pad byte for DICOM even-length padding is accepted, and so is the end of a
  gzip file (a checksum and the size), if the size is the one that came out: it is
  in a public file, whose image is whole. Anything else there is damage.
- A deflated data set is never held whole: 1.5 MB can hold 1.5 GB of a private
  element. It is read once from start to end (`parser/reduce.rs`). Only the
  elements that the parser uses are kept, the rest is checked and forgotten,
  and pixels go frame by frame to who asked for them. The output is still
  limited to the decode budget, which now bounds the time, not the memory.
  - What is kept is limited: 64 KiB per value (16 MiB for CSA headers and
    palettes), 4096 elements outside of frames, and 256 MiB with the memory
    that the parser needs for them. Going over is a limit of Trasluz, not damage.
  - Files of many threads share 256 MiB: each reserves 8 MiB, and starts again
    with the whole if that is not enough, as only files with tens of thousands
    of frames need more.
  - The same 256 MiB are for files that are not deflated. Their frames and the
    elements in them are counted first (`parser/cost.rs`), and those that need
    over 4 MiB wait: a ZIP makes 65,535 empty frames as small as deflating does.
  - Sizes are checked before the pixels are read, so pixels that the image has
    no place for are never inflated.
  - Elements that describe the image must come before PixelData, as the
    standard says. A deflated file with them after it is refused.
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
  encapsulated fragments, and `67,108,864` samples per frame (8192 x 8192;
  large mammograms have 28 million).
- Going over one of these limits says nothing against the file. Such errors are
  built with `Error::over_limit`, and the study check reports them as "may be
  fine", never as damage. Limits that only a damaged file can reach (sequence
  depth, sizes that the file cannot hold) stay plain parse errors.
- Total decode memory is configurable (default 2 GiB) through
  `TRASLUZ_DECODE_MEMORY_MB` (with the documented aliases) or the explicit-budget
  parser API. Budget errors are reported as parse errors and become skipped
  entries during directory scans.

- Limits shared by all threads are in `limits.rs`. Threads wait in gates, always
  in the same order (files of the doctor, inflating, decoding), so they cannot
  block each other. One item is always let in, even if larger than the limit.
- Decoding is limited to 768 MiB for all threads and every command, or the
  budget if lower. It counts the measured working memory and the frame handed
  over: 14 bytes per sample in JPEG 2000, 10 in the other codecs, 4 without
  compression.
- What is kept of every file of a folder (frame descriptions, texts, palettes)
  can be far larger than a compressed file. If it is over 10 times the size of
  its file, it counts towards 64 MiB for the whole folder; the files after that
  are skipped. Real images never come near. Of files that do not open, names
  and identifiers of over 1 KiB are not kept, and reasons are cut at 1000 bytes.
  What they say of themselves counts towards the same 64 MiB if it is over
  1 KiB; past the limit, texts of over 64 bytes are forgotten, not the file.
- A file has at most 100 different warnings, and a text element 256 values.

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
    The same holds in RLE, JPEG and JPEG-LS, except that a palette in a lossy
    JPEG syntax is refused: an index that is off by one is another color.
    JPEG 2000 color accepts `RGB`, `YBR_FULL`, `YBR_RCT`, and `YBR_ICT` with
    three full-resolution components and 8–16-bit unsigned samples. Over 8 bits
    the parser keeps them as they are, and volumes, probes and previews scale
    them to 8 with a warning, because clamping would whiten them; inverse
    RCT/ICT produces RGB, and non-MCT `YBR_FULL` applies DICOM YCbCr-to-RGB
    conversion after level-shift/clamping.
  - Color data may lack patient geometry. Missing `PixelSpacing`,
    `ImagePositionPatient`, or `ImageOrientationPatient` is accepted for color
    and yields a slice-only series (axial/native frames) that is marked
    non-measurable; burned-in text/annotations are possible and every color
    image carries a warning saying so.
  - Color images have patient geometry only when every frame has its own
    position on one line, with one orientation and spacing. A cine whose
    frames share a position is a slice-only series: spreading them along the
    normal would invent millimetres. The shape of its pixels is still used.
  - Without positions, images go by `InstanceNumber`; file names of an exam
    copied to disc say nothing. Images of another size, and grayscale slices in
    the same series, are separate groups with derived UIDs.
  - A file that cannot be read makes a series of slices unusable, because the
    gap would distort it. Pictures have no such geometry, so the others are
    kept and a warning counts the missing files.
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
  - Color uses one segment per channel, always plane by plane; the planar
    configuration of the header says nothing about it.
- Frames of the JPEG families (`jpeg_frames.rs`): with an offset table, each
  offset is a frame. Without one, the fragments that begin like a JPEG stream
  are the frame starts if there are as many as frames; otherwise the streams
  are walked one after another.
- A frame is decoded on its own, and its error is its own: the doctor counts
  the damaged frames of a cine and shows the rest.
- JPEG Lossless Process 14/SV1 supports SOF3 streams with one component, or
  three without subsampling, interleaved or in separate scans, defined/undefined predictors and point transforms as permitted by
  the two syntaxes, Huffman decoding, restart markers, multi-frame streams, and
  arbitrary fragment assembly.
- JPEG Baseline/Extended Sequential DCT supports one component at 8/12 bits, or
  three at 8 bits with any whole subsampling, in one or several scans,
  SOF0/SOF1, DQT/DHT/DRI/SOS validation, restart intervals, multi-frame
  streams, and BOT/no-BOT fragment assembly. It uses an integer ISLOW IDCT
  matching libjpeg conventions; unsupported progressive, arithmetic, lossless,
  or hierarchical streams are rejected.
  - Chroma is enlarged like libjpeg does by default (triangle filter for 2:1),
    and YCbCr becomes RGB with its integer tables, so the pixels are the same
    as those of libjpeg-turbo and not merely close.
  - Many files say `RGB` over a YCbCr stream or the opposite. The stream
    decides: a JFIF marker or subsampled chroma mean YCbCr, a whole Adobe
    marker says which, and component ids `R`, `G`, `B` mean RGB. Only a stream
    that says nothing is read as the DICOM header says.
- JPEG-LS supports one component of precision 2–16, or three of 8 bits in the
  interleave modes none, line and sample, for `.80`
  (lossless) and `.81` (near-lossless), LOCO-I regular and run modes, adaptive
  Golomb-Rice coding, `0xFF` escaping, LSE type-1 overrides, multi-frame
  streams, and BOT/no-BOT assembly. The color transforms of the HP encoder
  (`mrfx`), mapping/palette tables, point transforms, DNL zero-height frames, and nonzero restart
  intervals are rejected.
- JPEG 2000 supports raw codestreams and JP2 wrappers, tiles and tile-parts,
  all five progression orders, precincts, multiple layers, code-block style
  flags (including selective bypass, termination, context reset, vertical
  causal context, predictable termination, and segmentation symbols),
  reversible 5/3 and irreversible 9/7 wavelets, RCT/ICT, 1 and 3 components,
  8–16-bit signed/unsigned samples, and fragmented/multi-frame BOT assembly.
  Code-blocks are decoded in parallel with `std::thread::scope` bounded by
  available parallelism; malformed marker/packet/bitplane counts,
  unsupported ROI/POC/packed-packet/subsampling/Part 2 markers, and excessive
  coordinate/tile/code-block counts fail with clear errors. A tile QCD or COD
  overrides the main QCC or COC, whatever the order of the markers. Lossy 9/7
  coefficients are reconstructed at the midpoint; `.91` streams and
  `LossyImageCompression=01` add a volume warning.
- libjpeg-turbo, CharLS and pydicom are the references for colour pixels.
  `tools/oracle/make_color_vectors.py` writes the vectors of
  `tests/fixtures/color`, `color_fuzz.py` compares random cines and damages
  them, and `color_public.py` compares the public files that pydicom carries.
- OpenJPEG is the reference for JPEG 2000 pixels. `tools/oracle` compares
  random streams and keeps the cases that once failed as test vectors. Lossless
  output must be identical. Lossy output may differ, because OpenJPEG rounds
  the wavelet constant 2/K, and more so the deeper the samples: in some 6700
  random and full-contrast streams, at most 1 unit up to 14 bits, 2 in 15 and
  6 in 16. With OpenJPEG's constant in Trasluz, no difference was over 1. Values
  seen are not a proven bound: `j2k_fuzz.py` allows 1 up to 13 bits, 2 in 14,
  4 in 15 and 8 in 16.
- Lossy transfer syntaxes (`.50`, `.51`, `.81`, `.91`) and `LossyImageCompression`
  tag value `01` add a volume warning that reconstructed values are
  approximate. Lossless syntaxes warn only when tagged `01`; invalid non-empty
  tag values are parse errors.
- Color frames are stored compactly as RGB `u16` channel values in the selected
  frame cache and in slice-only color volumes; memory budgets account for the
  three channels.

## Directory scanning and skipped entries

- The library (`scan_directory`) and MCP scan one folder: regular files in sorted
  name order are processed; subdirectories are represented as skipped entries and
  not traversed. Slice ordering never depends on file names.
- The commands `series`, `slice`, `mip` and `probe` also go into the folders inside
  and take a series that is spread over several as one, as the doctor and the viewer
  do: discs are like that, and an empty list for a good disc is a wrong answer. A
  folder inside that cannot be read is a skipped entry. MCP stays as it was: its
  listings say in which folder each series is.
- One `SeriesInstanceUID` is not enough to put images together: a program that takes the
  names out may write the same one in all. Every volume is made in
  `assemble_series_groups`, and there images of two people are refused, also when they
  would make two volumes: nothing in a NIfTI or a PNG would say whose each one is.
  There is one comparison, that of `doctor`, so that no two commands disagree.
  - A doubt (one person with the numbers of two hospitals, for example), two studies or
    two points of reference are a warning, and not a refusal: `doctor` takes them for
    notices, and some good copies have them. It never says the values, only which
    data differ.
  - MCP leaves the other warnings out of a listing without `detail`, and not these.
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
- `trasluz series` always emits `{"series":[...],"skipped":[...]}`. File entries
  come first sorted by file name, followed by series entries sorted by UID.
  An empty or all-unusable readable directory gives an empty series list and exit
  code 5; a missing/unreadable directory is an error.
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
  attributes, and identical pixel digest) are dropped with a warning. The first
  file is the one that stays.
  - Digests are of the pixels as they are stored, which is cheap. When two files
    are of the same `SOPInstanceUID`, or of the same number and place, and are stored
    in different ways, their pixels are decoded and compared
    (`volume/copies.rs`): the same series with and without compression is one.
  - Two files of one `SOPInstanceUID` with the same pixels are the same image even
    if a program rounded its positions or changed its times. With other pixels it is
    not known which one is right, and the series is refused as before.
  - Differing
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
  - `trasluz series <dir>`
  - `trasluz slice <dir> --series UID --plane P --index N --window C,W --out f.png`
  - `trasluz mip <dir> --series UID --plane P --window C,W --out f.png`
  - `trasluz probe <dir> --series UID --voxel x,y,z`
  - `trasluz <path>` checks it and opens the report (a file dropped on the
    program); `trasluz` alone explains this and reads a path.
  - `trasluz doctor <path> [--out report.html] [--json-out report.json] [--show-free-text]`
  - `trasluz mcp <dir> ...` starts the stdio server.
  - `trasluz help` explains them. `--lang` is accepted anywhere in all.
- Flags may appear in any order after `<dir>` and accept `--flag value` or
  `--flag=value`. Missing, duplicate, unknown, or invalid options are usage
  errors.
- `series` writes compact JSON with `uid`, `modality`, `rows`, `cols`,
  `slices`, `spacing_mm`, `warnings`, optional `description`, and skipped
  entries. `probe` writes `{"value":...,"patient_mm":[x,y,z]}`.
- `slice`/`mip` write only the PNG to `--out`, create no missing parent
  directories, and write JSON warnings to stderr. All failures exit with 1
  and a diagnostic on stderr, and no panic text.
- The exit code of `doctor` is its verdict (0 `ok` and `notice`, 2 `problem`, 3
  `unusable`, 4 `unchecked`, 5 `no_studies`): who runs it from a script reads that
  first, and a zero for a bad copy is taken for a good one. A notice is not a
  failure. 1 is only for what could not be done, so that they are not confused.
  - 6 is for a copy that is well and has slices that do not make a whole volume
    (`volume_code`, and `is_missed` says which ones). A person can look at them, and so
    the verdict is `ok` or `notice`; a script that goes on with `nifti` would have
    stopped there, after a zero. It goes after the verdict: a worse one is not hidden.
  - An ultrasound, a radiograph or the images to plan a scan are no volume by their
    nature, and do not count. If any of them did, nobody would look at the code.
  Started by hand it is always 0. `cli::run_for_code` gives it to other programs;
  `cli::run` keeps its signature.
- Volume assembly enforces the configured total decode/volume memory budget so
  multi-file series exceeding it are rejected before rendering.
- `doctor` writes compact JSON to stdout (or `--json-out`) and the
  self-contained HTML report to `--out`. Without `--out` it goes to the user's
  data folder, readable only by its owner on Unix, and never inside the input.
- A first argument that is not a command but looks like a path is a dropped
  file. Several are refused rather than checking only one of them.
- The window waits for Enter only when a person started the program by hand
  and stdin is a terminal, so scripts never hang.
- Enter with nothing, in the window of a double click, repeats what to do; twice
  in a row is the end. Never a command: who sees it has no terminal. An input
  that ends without giving anything is still a failure, for scripts.
- Errors are finished sentences in the chosen language (`Error::Localized`),
  without an `error:` label. What the parser or the geometry say about a file
  is quoted in English after a translated sentence: it is the same text as in
  the JSON, it is for whoever repairs the file, and there are hundreds.
- No command writes to the console a control character or a mark of writing
  direction that comes from a copy: they could clear the screen, change its title
  or turn a text around. They become `U+FFFD`, or an escape in the JSON of stdout.
  It is done where things are written (`harmless` in `cli/tone.rs`), not where
  they are read, so that a new message is covered too. Files written with
  `--json-out` have what the copy says.

## Languages

- The texts for people are in English, Spanish, French, German, Brazilian
  Portuguese and Italian. The last four are marked as beta in the README until
  a native speaker reviews them.
- A catalogue is a struct with one field per text and no default, and each
  language a `static` of it. Texts with data are functions from the data to
  the text, written with a macro in which a placeholder that is missing or
  unknown does not compile. Nothing is looked up by name while running, and
  there is no fallback text: English is a fallback only for the language.
- A text is a whole sentence. Joining pieces is limited to lists, a label and
  its text, and the reasons after "for the dentist or the technician", which
  the grammar of the six languages allows.
- Plurals: one form for 1 and another for the rest, except in French and
  Portuguese, where 0 is singular too. Adding a language with more forms means
  changing `Plural`.
- Numbers: `1,300` and `0.5` in English, `1.300` and `0,5` in German,
  Portuguese and Italian, `1300`, `10 000` and `0,5` in Spanish, `1 300` and
  `0,5` in French, with spaces that do not break. The JSON has numbers as numbers.
- Catalogues hold plain text. Only `html.rs` makes HTML, and it escapes every
  text, translated or not. Which texts of the files may appear is decided
  before choosing words, so privacy does not depend on the language;
  `tests/languages.rs` checks both in all six.
- Medical terms are the ones patients see on their papers (*scanner* in French,
  *TAC* in Italian, *tomografia* in Portuguese), not the DICOM ones.
- The language of Windows is the one of its windows, not the regional format.
  Elsewhere the environment decides, as for other command-line programs; an
  application opened from the macOS Finder has none, so the system is asked.
- MCP is for programs and models: one language, English, for descriptions,
  errors and defaults. Only the report can be asked for in another.

## Study doctor (health check)

- Motivation: a person who received a CD/USB/download may not be able to open
  it or know what is inside. The doctor's output is deliberately plain-language
  and actionable, not a diagnostic or viewer replacement.
- The reader is someone with a disc and no terminal. A false alarm sends them
  back to the clinic for nothing, so a finding counts against the copy only if
  the copy is at fault. That is the severity model (`defect`, `notice`,
  `info`); the verdict, the colours and the request text all follow from it.
- Without studies there is nothing to keep: no report is saved and no page is
  opened, unless a file was asked for. The window says what to give instead, and
  that is all.
- Red is only for what cannot be used: a copy, or a series in it. A finding takes
  the colour of what it is about, so a defect in a series that can be used is
  amber. `tone` in `html.rs` decides for the report, the viewer and the console,
  and there is a symbol with each colour. The console of Windows gets `√` and `×`,
  as its fonts may lack `✔` and `✖`.
- Whose each series is (`analyze/patients.rs`). Putting two people together is
  worse than keeping one apart, so when in doubt they are apart and the doubt is
  told, in the label ("may be the same person as patient 1 or 2") and as a notice.
  - Between studies, two are one patient only if the name or the number is the
    same and nothing differs. To be born on the same day is not enough. A name
    alone and a number alone do not contradict each other, but are not joined.
  - A doubt is settled only within a study, which is of one person. What is
    settled there does not join the people of two other studies: a series
    without a number in the first does not make its patient that of the second.
  - Who may be either of two people is neither.
  - Series that say nothing are of the patient of their study, if it has only one.
    Several studies in which nobody is named may be of several people: that is
    told too.
  - Numbers go by the order of the files. With over 200 identities only the equal
    ones are joined, and all the others are told as a doubt.
- A doubt about whose the images are is always among the reasons, also behind a
  defect, and next to each series of its study. Whose they are goes before any
  other reason: nothing else matters if they are of another person. The other
  notices of a copy with defects are one click away, and counted in the console.
- Findings name the series by its number in the report, which is also that of the
  viewer. The request text does not: it goes to who has other numbers.
- How to see the images begins with this program. Others are named for 3D, which
  it does not do, and for looking at them only when it cannot show some.
- What Trasluz cannot read is not a defect of the copy: unsupported formats give
  a notice, and the `unchecked` verdict if nothing opens.
- Inputs:
  - Folders are walked in sorted order without following links or junctions.
    A `DICOMDIR` as input means its folder, also when deciding where the
    report may be saved. On Windows the folder is opened in its verbatim form:
    names such as `NUL` or `IM0030.` are ordinary files on a disc.
  - ZIP files are read from disk entry by entry. The whole central directory is
    walked, not the number of entries it claims, so nothing is skipped in
    silence. Limits: 100,000 entries, 512 MiB per file, and 2 GiB or 20 times
    the archive in total. Entries that share bytes are refused. Finding out
    what an entry is never reads more than 64 KiB of it.
  - Entries of over 16 MiB that shrank more than 16 times are not inflated
    whole. What the parser needs is copied, as the entry is read, to a small
    file that is judged in its place. Pixels keep their place in a sector, as
    lost sectors are found by it, and what is broken is left broken in the same
    way. The CRC still covers all. In a damaged file, what comes after the
    damage is not looked at, so the report may not know its study. A deflated
    file that a ZIP makes so much smaller is refused: nobody deflates twice.
- Work:
  - Every file is read once and every frame decoded, on all cores. All workers
    hold together at most 256 MiB of files, or the decode budget if lower,
    besides the limits of every command. A larger file is processed alone.
  - Images that grow over 100 times when decoded are nearly flat. Those of one
    check are decoded up to 2 GiB; the rest are reported as too large to
    check, a notice. It keeps a tiny file from taking minutes.
- Findings:
  - What a non-DICOM file should have been is decided from its name, its first
    132 bytes, the `DICOMDIR` and its neighbours (`analyze/files.rs`). With an
    index, an unlisted odd file away from the images belongs to the viewer;
    without one, so does an odd file in a program folder (`jre`, `lib`…) or
    with no number in its name when the images have one.
  - Folders of operating systems and version control (`System Volume
    Information`, `$RECYCLE.BIN`, `.fseventsd`, `.git`…) are not part of the
    copy: they are not opened, at any depth, in folders and in ZIP files.
  - Spacing is judged from slice positions with a 5 % tolerance (`mm` values
    are written rounded), not from the stricter warning of the volume engine.
  - `DERIVED` alone also marks originals that were compressed or filtered; only
    `DERIVED\SECONDARY`, projections and reformats are derived series. If a
    study has nothing else, its largest secondary stack is the one for 3D:
    some machines label their main scan that way.
  - One differing identity field may be a spelling or a hospital number; two
    are another person. If only the number differs it is a notice as well, although
    a person in two hospitals gets it: where names were taken out, or are common,
    the number is all that tells two people apart. Only names of fields are
    reported.
  - What programs write to fill a place says nothing of anyone: "Anonymous" and
    the like in six languages, only zeros or X, and the dates 0001, 1800 and 1900
    on 1 January. Two nameless people of whom only one thing is known, and
    differs, are a doubt and not two: who takes the names out may change the rest.
  - A name with an empty alphabetic group is read from the others (`=王^小`). Two
    names with the same letters and other characters are a doubt.
  - A name with all the words of the other ("García", "García López") may be
    the same person, unless the birth date says otherwise: a notice.
  - Names are read in the character set of the file (0008,0005). Bytes that are
    valid UTF-8 are UTF-8 whatever it says, and Latin-1 is assumed when it says
    nothing: both mistakes are common, and dropping the name made two people
    look like one. Accents do not count. Names in two scripts, or in one of the
    multi-byte Asian sets that Trasluz does not read, are never called different
    from a Latin name; two of them are still compared with each other.
  - Findings of the same kind in more than three series are told as one line.
  - "Damaged" is for what was whole once. A file whose class is that of an image and
    has no pixels, size, depth, spacing or position has nothing to show that it
    ever was: it says that it is an image and has none (`no_image_inside`). It is
    still a defect, counts as an image that does not open and is asked for, as
    the clinic is who can tell. Any of those elements, a tail of zeros or a cut
    make it damaged as before.
  - The class of an object is read from its header too, which survives more
    damage. An index of a disc (`1.2.840.10008.1.3.10`) is never an image,
    whatever its name; other damaged objects (`damaged_objects`) are a defect of
    the copy and not an image less.
  - If a damaged image does not say its series, that is said: a finding without
    a place looks like an oversight.
- Files that bend the standard (`parser/repair.rs`). A file is not damaged
  because its writer was careless, and another copy would be the same.
  - Only the doctor forgives, and only after the strict reading failed: no
    file header (a bare data set), no `Modality`, no `SeriesInstanceUID`,
    `HighBit` apart from `BitsStored - 1`, `PixelSpacing` 0, less than a frame
    and 64 KiB of surplus pixel bytes. It is a notice, as other programs, and
    the rest of Trasluz, reject these files.
  - A file that begins at group 0002 lost its first bytes: that is damage.
  - A gap of zeros among the data elements is an error everywhere. Implicit VR
    took it for empty elements, and what was there vanished without a word.
    Zeros after the pixels are padding.
- Missing images (`analyze/numbers.rs`). Where slices have positions, the
  distances decide. `InstanceNumber` is for what they cannot see: radiographs,
  whole phases, every other slice.
  - It is a notice, never a defect: hospitals discard images. It does not ask
    for another copy.
  - Not a hole: slices that touch, numbers held by another series that shares
    the count or by a file that does not open, blocks that start at a round
    number (1001), and numbers that are not a count.
  - Even steps (4, 8, 12) are only information if the slices are contiguous.
  - In studies of over 1000 series, which series share a count is not looked
    for: every one would have to be compared with all the others.
    Of the 48 numbered series of the public studies, 3 have holes, all complete
    or known subsets; none gets a notice.
- Lost data (`analyze/lost.rs`). An image that opens is not an intact image:
  a copy that was interrupted, or read from a bad disc, has zeros where data
  should be, and DICOM has no checksum to tell.
  - Zeros are also what black is made of, so a run of 512 or more zero bytes
    in plain samples counts only with other evidence: both ends at multiples
    of 512 bytes of the file in an image with no other black areas, or
    neighbouring slices on both sides with content exactly there.
  - A band of 8 rows or more from side to side, with image above and below, is
    enough if a quarter of it has content in both neighbours: nothing in a body
    leaves that. From the top, as from the bottom, it takes content all over in both
    neighbours, as pictures do have black rows there. From the bottom it also takes a
    fifth of the image, and from the top a twentieth: in 51 healthy public folders,
    as they are and upside down, not one slice came near any limit, down to 1/64.
    A loss is told by its end at the end of a row, so it is not noticed where the
    picture goes on with zeros of its own, as the air of an MR or a PET.
  - In compressed data long runs of zeros do not happen, so ends at sectors
    are enough. Huffman-coded JPEG can write a flat area as zeros: there the
    ends must be at multiples of 2048 bytes.
  - A blank slice between others with content is a defect in a 3D volume.
  - Images that open but are all blank are of no use, and the verdict is
    `unusable`. It says that they open and are blank, not that they do not open:
    whoever receives the request would open them and see no error.
  - Not noticed, and the report says so: losses where the image was black
    anyway, in the first and last slices or in loose images with black areas,
    in deflated files, and any data replaced by something other than zeros.
  - `tools/oracle/doctor_damage.py` measures how much is noticed. Any change
    to the rules must keep `doctor_public.py` free of false alarms.
- Hounsfield units. A CT without `RescaleSlope` and `RescaleIntercept` (missing or
  empty) opens with its stored values: a notice, and no presets of soft tissue or
  lungs in the viewer. So is a slice with another slope or intercept than most.
  They are not defects: the image can be seen, and some scanners do change the
  scale of each slice, but nobody should measure there without knowing.
- Slices of one volume with different `FrameOfReferenceUID` get a notice.
- A copy with only objects that are not images (segmentations, doses, plans,
  reports) is `unchecked` and not `unusable`: nothing says that it is bad, and nobody
  should ask for another one because of it.
- Previews: the middle slice, then others, until one shows contrast; the
  file's window, or percentiles if that shows nothing. No picture is better
  than a black square. The previews of all the series of a file are made in one
  reading of it: an enhanced file may hold hundreds.
- Privacy: the MCP allow-list applies: no descriptions, file names or paths
  unless `--show-free-text`; the identity fields never, but free text may
  repeat them, and the report says so.
  - Some machines write the patient's number inside UIDs. The command replaces
    them (`uids_replaced` in the JSON) and the HTML leaves them out. The MCP
    tool keeps the valid ones: `list_series` shows them and the other tools
    ask for them.
- `schema_version` 2 of the JSON adds `verdict_code`, `status_code`,
  `role_code`, `kind_code`, issue `code` and `severity`, `what_to_do` and
  `how_to_view`. `patients`, and `patient` in each series, came later without
  another version: they are only there when there are several. So did
  `file_issues` at the top, for the files that belong to no series.
- The report shows whole the first three studies. Of the others, what they are and
  how many series they have, and these one click away: a heading with nothing
  below looked like an empty study. That it has images of the patient is said only
  if it has them.
- MCP:
  - The read-only `doctor` tool accepts a confined folder or relative `.zip`
    path (or opaque folder id) plus `lang` (`en` by default), applies the
    server's privacy mode, runs the same library check, and returns the JSON
    report as text content. Previews (`include_thumbnails`) and `html_report`
    (`include_html`) only if asked: of a study of 23 images they were 66,000 of
    70,500 characters, and a model pays for each one and reads none.
- Several copies in one command (`cli/batch.rs`):
  - A line of JSON for each copy, as soon as it is checked, and the table too: what
    was done is not lost if the rest is stopped. Their files are created before the
    first check.
  - The path is in the table, as who asked wrote it, and not in the JSON, which may
    go further: a folder may be called as a person. `copy` joins them.
  - No previews, and no page of each one: `--out` is refused.
  - One that cannot be checked does not stop the others.
  - The exit code is the worst, from worse to better: 3, 1, 2, 5, 4, 6 and 0. An unusable
    study is above all: a path with a typing mistake in the same command hid it, and it
    is what this is run for. What each copy had is in the JSON and in the table, and the
    count of each kind at the end, in the console.
  - The table is RFC 4180 in UTF-8. A relative path that begins with `=`, `+`, `-` or
    `@` is written with `./`: it is the same place, and not a formula. After each
    semicolon or tab of a path, by which many spreadsheets split a table, there is a
    `'`: that path is not the same, and `copy` says which it was.
  - Several paths that joined with spaces are one that exists are that one, without
    its quotes: it says so instead of looking for its pieces.
- `series` runs the whole check to give each series the number that the check gives
  it (`series_id`). The number depends on whose each series is and on what opens, so
  there is no cheaper way to be sure that it is the same; a number of its own would
  be another thing to confuse. A series is matched by its UID, with the mark of its
  part if it was split. If the UID is there twice, it has no number.

## Viewer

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
  over the image until there is one.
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
  It does not test how the page looks. Buttons without effect are `aria-disabled`
  and not `disabled`: some browsers send the keys of a disabled one nowhere.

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
- `tools/oracle/doctor_perf.py` measures the doctor on a synthetic study, and
  `tools/oracle/inflate_bombs.py` the memory of every command with small files
  that expand to a lot. `tests/memory.rs`, `tests/memory_many.rs` and
  `tests/memory_viewer.rs` count it in the tests.
- Rendering, scanning, and MCP caches enforce explicit dimension, file-size,
  memory, and cache limits to keep hostile or large inputs bounded.

## Known limitations

- Not a medical device; no clinical validation or coverage-guided fuzzing.
- The viewer reduces images over 4096 pixels per side, shows no annotations or
  shutters, and measures only with a pointer, not with the keyboard.
- No DICOM networking or transfer syntaxes beyond those listed above. The
  doctor reads a DICOMDIR index only to audit referenced/missing/unreferenced
  media files; selected-series commands and MCP tools do not use DICOMDIR for
  selection.
- Grayscale multi-frame files without a position per frame (some ultrasound and
  angiography) are read by the doctor, but not by `series`, `slice` or MCP.
- `slice` and MCP validate every frame of a file before showing one, so a cine
  with a truncated frame is refused whole there.
- Memory follows what an image says to need, up to the budgets: a small file
  with one flat image of 512 MiB, or a series of 2 GiB, still takes that.
  `parse_dicom` returns every frame, so a program that calls it from many
  threads must limit them itself.
- Time still follows what a deflated file expands to, up to the budget: some
  seconds per command for a file with 200 million empty elements.
- The doctor does not read password-protected or split ZIP files, or methods
  other than stored and DEFLATE. Its previews may show text that is part of the
  image. It cannot prove that a study is complete.
- Color support covers 8-bit RGB/YBR in every listed syntax, 9–16 bits in
  JPEG 2000, and 8/16-bit PALETTE COLOR indices; 16-bit RGB/YBR in the others,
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
