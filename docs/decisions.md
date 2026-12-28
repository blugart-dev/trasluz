# Decisions

This document records the technical decisions behind Trasluz. It is organised
by topic rather than by chronology. Those of the study doctor are in
[decisions-doctor.md](decisions-doctor.md), those of the viewer in
[decisions-viewer.md](decisions-viewer.md), and those of its three planes, its
fusion and what leaves it in [decisions-planes.md](decisions-planes.md).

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
  server. What two of them need is below both and in one place: who the images are
  of (`src/identity.rs`) and what may be shown (`src/privacy.rs`).
- All test DICOM files are generated while the tests run. The only binary fixtures
  are compressed streams of synthetic pictures (`tests/fixtures`), with the programs
  that make them in `tools/oracle`. There is no patient data in the repository.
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
- Frames of the JPEG families (`jpeg/mod.rs`): with an offset table, each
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
  coordinate/tile/code-block counts fail with clear errors. A packet takes a
  byte at least, so a tile with more packets than bytes is refused before any
  is looked for; past 65,536, there may be one precinct for each 64 samples and
  one code-block for each 8. A packet looks only at the code-blocks that it can
  change, or thousands of empty layers would never end. A tile QCD or COD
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
- **A file is read twice**: first what it says, and its pixels when they are wanted,
  which with a disc may be minutes later. The first time its digest is kept
  (`volume/source.rs`), and what is read later has to have the same one. Otherwise, with
  another disc in the drive, the pixels of one person would go with the place and the
  number of another. All that reads a file again does it this way: the slices of every
  command and of MCP, the comparison of copies, the previews of the report and the
  images of the viewer. To compare the UIDs would not be enough: a program that takes
  the names out may write the same ones for everybody.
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
  - Some scanners and archives send a slice again as another image, with its own
    `SOPInstanceUID` and `InstanceNumber`. It is a copy when the pixels, the place,
    the scale, the grouping attributes and the `AcquisitionTime` are the same
    (`ContentTime` may differ, as it says when each was written), but only if one
    image is left in each place once all of these are dropped. If not, the series has
    several moments, and slices that are equal in them, such as the blank ones,
    belong to each.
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
  every gap is an integer multiple of it, otherwise the median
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
  - `trasluz pet-volume <dir> --series UID --voxel x,y,z | --point x,y,z --radius MM [--percent N | --suv N]`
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
  directories, and write warnings to stderr, one per line. All failures exit with 1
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
  Portuguese and Italian. The last four are marked as beta in the README and in
  [cli.md](cli.md#languages) until a native speaker reviews them.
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

## MCP server

- The MCP server is read-only, stdio-based, newline-delimited JSON-RPC 2.0,
  implemented with `serde_json` only. Supported protocol versions are negotiated
  from the advertised list, falling back to the latest.
- Tools are `list_series`, `list_studies`, `render_slice`, `render_mip`,
  `probe_voxel`, `region_statistics`, `volume_extrema`, `line_profile`,
  `pet_volume`, and `doctor`.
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
  - Patient name, ID, birth date and accession number are not fields of any
    answer, with any option. Untrusted text is left out, not rewritten.
  - Study/series free-text descriptions are omitted by default and exposed only
    with `--show-free-text`. They are then as the files have them, with nothing
    redacted: they may repeat a name or a number of the patient.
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
- Values of a volume and along a line:
  - `volume_extrema` scans the whole volume or an exclusive voxel box and
    reports min/max values with voxel and patient coordinates.
  - `line_profile` samples between voxel or patient-mm endpoints with optional
    `step_mm`/`samples`, trilinear values, cumulative distance, patient
    coordinates, nearest voxels, and total length. Endpoints and all samples are
    bounds-checked on all three axes.
- A ball of a PET (`pet_volume`, and `trasluz pet-volume`):
  - The numbers come from `voi.rs`, that of the viewer, through `viewer/measure.rs`. A second
    way to work them out, with a `Volume`, would sooner or later give others.
  - So the folder is checked first: whether the SUV is sure is known from all the files of a
    series. That is slow, and the server keeps the last check, without its pixels, while
    nothing changes in the folder nor in those inside it.
  - The middle and the highest voxel are told as `probe` does, whose slices may be in another
    order than those of the check. They are matched by their place in the patient, and if they
    are not the same ones there is no number.
  - A reason without what the files have written: the time of an injection or a weight go
    to the viewer, which does not leave the computer, and not here.
- Render metadata includes screen edges, image-to-voxel/patient mapping,
  warnings, and optional shear fields. Long formulas and slice-origin arrays
  are emitted only with `detail=true`, except information required to interpret
  shear-corrected mappings.
- Memory limits for MCP images and caches are configurable through the server
  entry points and environment variables documented in
  [mcp.md](mcp.md).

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
  that expand to a lot. `tests/memory/`, `tests/memory_many.rs` and
  `tests/memory_viewer.rs` count it in the tests.
- `tests/hostile` tries broken files. The cases come from a seed, so a number is
  enough to repeat one, and they run in programs apart: one that panics in any
  thread, ends all of a sudden, takes too much memory or does not end is told by
  its number. How many are tried is fixed, and not for how long, so that a slow
  computer tries the same; the three minutes that a case may take are only to know
  that it does not end. The stack is that of Windows, the smallest one. Other tests
  there check that good files get to the end of each part, or the harness would try
  only the door.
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
- MCP leaves out the texts of the files by an allow-list and does not look for names in
  them; burned-in pixel text is outside its scope.
