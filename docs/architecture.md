# Architecture

Trasluz is a small Rust library and CLI for reading Part 10 DICOM grayscale and
color images, assembling grayscale images into geometrically faithful volumes,
viewing color series slice by slice, probing voxels/channels, and rendering
deterministic CPU reslices, MIPs, and grayscale or RGB PNGs. It is not a
medical device.

## Module layout

The crate keeps a small public façade while splitting implementation details
into focused modules.

### DICOM input

- `src/dicom/mod.rs` re-exports the parser and decoder API.
- `src/dicom/parser/` splits the Part 10 parser by responsibility:
  - `mod.rs` declares modules and re-exports the parser API.
  - `tags.rs` defines DICOM tags, limits, and byte-order helpers.
  - `types.rs` defines public image/frame/palette metadata and internal parsed
    structures.
  - `primitives.rs` contains bounded reads, explicit/implicit headers, text and
    numeric value decoders, and File Meta transfer-syntax parsing.
  - `elements.rs` parses defined-length elements, including color photometric,
    planar configuration, and palette LUT attributes.
  - `pixel_data.rs` parses defined and encapsulated Pixel Data plus datasets.
  - `sequences.rs` and `functional_groups.rs` parse/skip sequences, functional
    groups, and dimension index items.
  - `mosaic.rs` detects and unpacks Siemens mosaics.
  - `palette.rs` reads the colours of images that store them in a table.
  - `details.rs` reads what is only needed to put a value next to a pixel or to
    tell copies apart: dates, units, the dose of a PET, the regions of an ultrasound.
  - `philips.rs` reads the private scale of an MR of Philips.
  - `metadata.rs` resolves frame metadata, non-image checks, warnings, and
    pixel digests.
  - `validate.rs` validates image fields, pixel layouts, geometry requirements,
    palettes, and memory budgets.
  - `decode.rs` reconstructs grayscale or RGB frames from uncompressed and
    compressed payloads, including selected frames.
  - `reduce.rs` reads compressed data sets from start to end and keeps only
    what the parser uses: deflated files, and large entries of a ZIP.
  - `cost.rs` counts what the parser will take for the other data sets, so that
    large ones wait for each other.
  - `api.rs` implements the public parse/read entry points and best-effort UID
    extraction.
  - `dump.rs` goes through all the elements of a file, one after another, for
    `trasluz tags`.
  - `charset.rs` reads names and descriptions in the character set that the
    file declares.
  - `repair.rs` lets the study doctor read files that do not follow the
    standard but are not damaged.
  - `summary.rs` scans top-level reporting tags best-effort from failed or
    unusable Part 10 files for the study doctor, without exposing identity
    values.
  - `dicomdir.rs` parses the DICOMDIR Directory Record Sequence into referenced
    file IDs for media auditing (patient identity records are ignored).
- `src/dicom/deflate.rs` implements a raw RFC 1951 DEFLATE inflater that gives
  its output in pieces and holds little more than a window of it.
- `src/limits.rs` has the memory limits that all threads share.
- `src/dicom/uncompressed_encap.rs` assembles frames from Encapsulated
  Uncompressed Explicit VR Little Endian fragments and Basic Offset Tables.
- `src/dicom/rle.rs` decodes RLE Lossless/PackBits data.
- `src/dicom/jpeg_frames.rs` finds the frames of JPEG, JPEG Lossless and
  JPEG-LS files among their fragments and hands each to its decoder.
- `src/dicom/jpeg_lossless.rs` decodes JPEG Lossless Process 14/SV1 streams.
- `src/dicom/jpeg_dct.rs` decodes JPEG Baseline and Extended Sequential streams.
- `src/dicom/jpeg_ls.rs` decodes JPEG-LS lossless and near-lossless streams.
- `src/dicom/jpeg2000/` implements the ITU-T T.800 Part 1 decoder: marker/JP2
  parsing (`markers.rs`, `jp2.rs`, `codestream.rs`), packet/tag-tree parsing
  (`packet.rs`, `packet_bits.rs`), MQ/raw tier-1 code-block decoding (`tier1.rs`,
  `mq.rs`), inverse 5/3 and 9/7 DWT (`dwt.rs`), quantization/component geometry
  (`geometry.rs`), and tile/component/RCT/ICT assembly with parallel code-block
  workers (`decoder.rs`).
- `src/dicom/csa.rs` reads the Siemens CSA header fields used for mosaic
  geometry and diffusion metadata.

### Volume assembly and analysis

- `src/volume.rs` defines the shared volume types (`Volume`, `SliceData`,
  `GantryTilt`, `SeriesSummary`, `SkippedEntry`, `DirectoryScan`) and public
  re-exports.
- `src/volume/geometry.rs` validates orientation and spacing, assigns native
  axes to patient axes, and holds shared geometry helpers.
- `src/volume/candidates.rs` expands classic and enhanced images into slice
  candidates and extracts grouping features.
- `src/volume/grouping.rs` decides whether candidates form one volume or must
  be split, including temporal ordering.
- `src/volume/copies.rs` finds the same image in several files, also when one is
  compressed or has its positions rounded.
- `src/volume/mixed.rs` refuses the images of two people, and warns of those that may
  not be of one person, study and point of reference. It compares them with
  `src/doctor/analyze/identity.rs`, as the check does.
- `src/volume/philips.rs` says if that scale gives other values than the one of the
  standard, and whether it can be trusted.
- `src/volume/color.rs` groups and orders color images, with or without a
  position in the body.
- `src/volume/assemble.rs` validates a group, builds a `Volume`, enforces the
  memory budget, and exposes `assemble_series`.
- `src/volume/directory.rs` scans directories with bounded, link-safe IO and
  reports skipped entries without hiding usable series.
- `src/volume/folders.rs` lists what a folder has inside, without following links,
  and what of it could not be read.
- `src/volume/selected.rs` loads metadata for a selected series and decodes only
  the requested native frames.

### Rendering

- `src/render.rs` defines public rendering types (`Plane`, `Window`,
  `RenderedImage`), shared geometry/metadata structures, and re-exports.
- `src/render/geometry.rs` prepares plane geometry, canonical plane indexing,
  and screen direction metadata.
- `src/render/mapping.rs` builds image-to-voxel/patient mappings, applies
  crop/zoom and size caps, and downscales rendered images.
- `src/render/sampling.rs` performs native-axis trilinear sampling, shear-
  corrected virtual-grid sampling, slice rendering, and MIP accumulation.
- `src/render/color.rs` renders color slices from RGB channel volumes.
- `src/render/pipeline.rs` provides the public and capped render entry points
  and samples displayed values for automatic windowing.
- `src/render/png.rs` encodes deterministic 8-bit grayscale or RGB PNG bytes.
- `src/nifti.rs` writes a volume as a NIfTI-1 file: its matrix, its quaternion and its
  values. `src/nifti/place.rs` works out where its voxels are, and `src/nifti/upright.rs`
  moves the slices of a tilted scanner if it is asked for.

### CLI and MCP

- `src/cli.rs` finds the command, runs CLI operations, and writes JSON/PNG
  output. `src/cli/options.rs` parses their options and `src/cli/messages.rs`
  has the choice of language, the help and errors in words.
- `src/cli/batch.rs` checks several copies, and writes a line of JSON and a row of a table
  for each one.
- `src/cli/tags.rs` lists the elements of a file, and covers what may say who the patient
  is. `src/cli/tags/names.rs` has the names of the elements, and which may be seen.
- `src/cli/doctor.rs` runs the study check from a terminal or by hand (dropped
  paths, double click), and decides where the report goes. `src/cli/tone.rs` has
  the colours of the console, and takes out what a copy could order to it.
- `src/mcp.rs` defines shared MCP protocol/session types and public server entry
  points.
- `src/mcp/protocol.rs` handles JSON-RPC framing, responses, and base64 tool
  payloads.
- `src/mcp/server.rs` runs stdio transport, dispatches requests and tools, and
  validates server limits.
- `src/mcp/session.rs` manages root confinement, salted directory IDs, UID and
  modality tokenization, directory fingerprints, and the volume cache.
- `src/mcp/presentation.rs` formats tool schemas, render metadata, listings,
  and privacy-filtered JSON.
- `src/mcp/geometry.rs` maps between voxels, patient millimetres, rendered
  image pixels, and region shapes.
- `src/mcp/windows.rs` implements presets, automatic windowing, and per-view
  window selection/caching.
- `src/mcp/tools.rs` implements the read-only tools (`list_series`,
  `list_studies`, `render_slice`, `render_mip`, `probe_voxel`,
  `region_statistics`, `volume_extrema`, `line_profile`).
- `src/mcp/args.rs`, `args_render.rs`, `args_probe.rs`, and `args_line.rs`
  parse and validate tool arguments.
- `src/doctor.rs` defines the study check: options, privacy, progress, `Severity`, `Status`, the report types and the entry points
  `diagnose_path` and `render_html_report`.
  - `problem.rs`: inputs that cannot be checked, in words.
  - `media.rs`: the files of a folder, disc or ZIP; `zip.rs` reads the archive.
  - `analyze/mod.rs`: from files to report. `scan.rs` reads and decodes in
    parallel, `files.rs` classifies what is not DICOM, `failures.rs` what does
    not open, `lost.rs` finds parts of images that the copy lost,
    `media_checks.rs` checks the ZIP and the `DICOMDIR`, `numbers.rs` looks for
    missing image numbers, `places.rs` where each image is in the patient, `grid.rs`
    whether they fill a block that can be cut in other directions, `identity.rs`
    compares patients, `patients.rs` says which of them each series is of,
    `stacks.rs` makes sets of the images of a series and
    `series.rs` describes them. `gaps.rs` finds where images are missing, and
    `views.rs` what is a clip and what can be seen as a whole. `units.rs` says in
    what the values are, and computes the SUV.
  - `album.rs`: what the viewer needs of a series.
  - `thumbnail.rs`: previews. `report.rs`: verdict, advice and request text.
    `html.rs`: the page.
- `src/viewer.rs` is the page with all the images: its server, its threads and
  when it ends. `crowd.rs` knows who is connected and makes room for the page,
  `http.rs` reads requests and writes answers, `token.rs` makes the secret of
  the address, `images.rs` reads one image at a time and prepares it,
  `sides.rs` finds towards where the patient is and where a slice is,
  `overall.rs` makes the two pictures of a whole PET, `solid.rs` has whole series in
  memory, `cuts.rs` cuts them across their slices and `fusion.rs` finds a PET at the
  pixels of an image of another series, and
  `page.rs` writes the page, `parts.rs` what it has for one image, `choices.rs` its
  list of series, and `uptake.rs` why a PET has no SUV. The second image and the third one have the same parts with `-b` and
  `-c` at the end of their names, and `parts.rs` makes the style be for all. The scripts and
  `viewer.css` are inside the program. `viewer.js` is the page, `panel.js` one image
  with its series, zoom and pointer, and `loader.js` gets the images. With two,
  `link.js` says if they may be together and how they move, `match.js` gives them one
  scale and, if it is wanted, one window, and `planes.js` has where
  the images are (`p/<series>`, from `places.rs`) and its mathematics. With a series in
  three planes, `cross.js` takes the images to one point. `fusion.js` gives its colour to
  a PET over an image, and `saver.js` saves what is seen as a PNG. Of a panel are
  `grey.js` (the window), `ruler.js` (the tools to measure, and the value under the
  pointer) and `cine.js` (which plays clips). `measures.js` keeps the measurements and
  writes what they say, and `roi.js` has their mathematics. `alive.js` tells the
  program that the page is still there. An image is sent as 13 `f64`
  (the last one is the length of what follows), a JSON with its unit, sides,
  calibrated parts, place and thickness, filled up to 8 bytes, and the samples. A cut is
  sent in the same way (`i/<series>-cor/<n>`), with the distance between slices and where
  there is nothing. A PET over an image (`f/<pet>/<image>`) has, after the same numbers,
  an `f32` of each pixel with the value of the file, which is not a number where there is
  none, and a `u16` with the one of the colour. Its JSON says if there is none somewhere
  because a slice of the PET is missing (`gap`). The
  doctor gives it an
  `Album` per series: the images that open,
  in order, what their files were, whether they can be measured, its unit, its clips and
  its gaps. `tests/viewer_*.mjs` run the scripts of the page in Node, with the
  small imitation of a browser of `tests/browser`.
- `src/mcp/doctor.rs` exposes the same check as the read-only `doctor` tool;
  `src/mcp/session.rs` additionally resolves confined folder or `.zip` input
  paths for it.

### Languages

- `src/i18n.rs` defines `Language`: the one of the system, plurals, numbers and
  lists.
- `src/i18n/catalog.rs` says which texts there are, as structs without defaults.
  `catalog/viewer.rs` has those of the viewer.
  `en.rs`, `es.rs`, `fr.rs`, `de.rs`, `pt.rs` and `it.rs` each fill them in one
  `static`, so a missing text does not compile.
- `src/i18n/os.rs` asks Windows, the environment or macOS for the languages of
  the user.

To add a language: a module, a variant of `Language`, and what the compiler
then asks for. `tests/languages.rs` has the list of those to compare.

## Data flow

1. Files are parsed into `DicomImage` values with typed metadata and frames;
   color frames are normalized to interleaved RGB channels.
2. Directory scans group images by series, split mixed series, validate
   geometry, and assemble `Volume` values while recording skipped entries.
3. Selected-series loading decodes only the frames needed by a request. Color
   series without geometry become slice-only volumes that are viewable frame by
   frame but never presented as measurable volumes.
4. Rendering maps canonical plane coordinates through native volume axes,
   samples rescaled values, windows them, and optionally encodes PNG.
5. CLI and MCP formatting expose the same library results; MCP additionally
   applies privacy filtering, opaque directory IDs, and cache limits.
6. The doctor lists the copy, reads and decodes every file once, compares it
   with the `DICOMDIR`, assembles series from metadata, grades the findings and
   derives verdict, advice and HTML from the same `DoctorReport`. MCP runs the
   same check and returns its JSON, with previews and `html_report` if asked.

## Invariants

- Malformed or hostile input returns a typed error; it never panics.
- Pixel and geometry data are never silently distorted: unrepresentable
  geometry is refused, while missing slices, lossy compression, and gantry tilt
  are reported as warnings.
- Geometry is validated against patient coordinates while resampling remains on
  native volume axes; slice positions are preserved rather than compressed.
- Rendering is deterministic for the same input and dependency versions.
- Memory, image dimension, file size, recursion depth, and cache usage are
  bounded. Memory follows what the images need, not what a compressed file
  expands to.
- Tests generate synthetic DICOM bytes and cover parser, geometry, rendering,
  CLI, and MCP behaviour. Detailed technical rules and trade-offs live in
  `docs/decisions.md`.
