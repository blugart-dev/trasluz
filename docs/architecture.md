# Architecture

Trasluz is a small Rust library and CLI for reading Part 10 DICOM grayscale and
color images, assembling grayscale images into geometrically faithful volumes,
viewing color series slice by slice, probing voxels/channels, and rendering
deterministic CPU reslices, MIPs, and grayscale or RGB PNGs. It is not a
medical device.

## Module layout

The crate keeps a small public façade while splitting implementation details
into focused modules.

What depends on what goes one way: `dicom` knows nothing of the rest; `volume` uses
`dicom`; `render` and `nifti` use `volume`; the check (`doctor`) uses `volume` and
`dicom`; the viewer uses the check; and `cli` and `mcp` use them all.

### What several of them need

- `src/identity.rs` compares who the images are of, without ever printing it. The volumes
  refuse and the check warns by the same comparison.
- `src/privacy.rs` says what may be shown of what the files say, and covers the rest with a
  digest that changes in each run. The check, `trasluz tags` and the MCP server ask it.
- `src/hash.rs` has the short digests, and `src/base64.rs` writes pictures inside a text.
- `src/limits.rs` has the memory limits that all threads share.
- `src/testing.rs` has a small study for the tests that are inside the program.

### DICOM input

- `src/dicom/mod.rs` re-exports the parser and decoder API.
- `src/dicom/parser/` splits the Part 10 parser by responsibility:
  - `mod.rs` declares modules and re-exports the parser API.
  - `tags.rs` defines DICOM tags, limits, and byte-order helpers.
  - `types.rs` defines public image/frame/palette metadata and internal parsed
    structures. `scale.rs` turns stored samples into real values.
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
- `src/dicom/uncompressed_encap.rs` assembles frames from Encapsulated
  Uncompressed Explicit VR Little Endian fragments and Basic Offset Tables.
- `src/dicom/rle.rs` decodes RLE Lossless/PackBits data.
- `src/dicom/jpeg/mod.rs` finds the frames of JPEG, JPEG Lossless and
  JPEG-LS files among their fragments and hands each to its decoder.
  - `stream.rs` reads what the three have in common, markers and segments, and says
    of which decoder an error is. `huffman.rs` has the tables and the bits of the
    first two.
  - `dct.rs` decodes JPEG Baseline and Extended Sequential streams: `dct/headers.rs`
    reads their segments, `dct/idct.rs` turns coefficients into samples and
    `dct/colour.rs` makes the pixels of the image.
  - `lossless.rs` decodes JPEG Lossless Process 14/SV1 streams.
  - `ls.rs` decodes JPEG-LS lossless and near-lossless streams: `ls/headers.rs` reads
    their segments, `ls/bits.rs` their bits, and `ls/state.rs` has the contexts.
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
  `src/identity.rs`, as the check does.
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
- `src/volume/source.rs` reads a file, and reads it again only if it is the same one.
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
  values. `src/nifti/saving.rs` puts the file in its place once it is whole,
  `src/nifti/place.rs` works out where its voxels are, and `src/nifti/upright.rs`
  moves the slices of a tilted scanner if it is asked for.
- `src/gzip.rs` writes a gzip file, several pieces at a time, and `src/gzip/squeeze.rs`
  has its DEFLATE. `src/crc.rs` is the CRC-32 of it and of the ZIP.

### CLI and MCP

- `src/cli.rs` finds the command, runs CLI operations, and writes JSON/PNG
  output. `src/cli/options.rs` parses their options and `src/cli/messages.rs`
  has the choice of language, the help and errors in words.
- `src/cli/batch.rs` checks several copies, and writes a line of JSON and a row of a table
  for each one.
- `src/cli/nifti.rs` saves one series as NIfTI, or all those of a folder.
- `src/cli/pet.rs` measures a ball of a PET, as `src/mcp/pet.rs` does for the server: both
  ask `src/viewer/measure.rs`.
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
- `src/mcp/session.rs` manages root confinement, opaque directory IDs, UID and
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
- `src/mcp/doctor.rs` exposes the same check as the read-only `doctor` tool;
  `src/mcp/session.rs` additionally resolves confined folder or `.zip` input
  paths for it.

### The study check

`src/doctor.rs` defines its options, its progress, `Severity`, `Status`, the types of the
report and the entry points `diagnose_path` and `render_html_report`. In `src/doctor/`:

- `media.rs` has the files of a folder, disc or ZIP; `zip.rs` reads the archive, and
  `problem.rs` says in words which inputs cannot be checked.
- `analyze/mod.rs` goes from files to report. Of the copy as a whole: `scan.rs` reads and
  decodes in parallel, `files.rs` classifies what is not DICOM, `failures.rs` what does not
  open, `lost.rs` finds parts of images that the copy lost, and `media_checks.rs` checks
  the ZIP and the `DICOMDIR`.
- Of each series: `patients.rs` says whose it is, `stacks.rs` makes sets of its images and
  `series.rs` describes them. `numbers.rs` looks for missing image numbers and `gaps.rs`
  finds where images are missing. `places.rs` says where each image is in the patient,
  `grid.rs` whether they fill a block that can be cut in other directions, and `views.rs`
  what is a clip and what can be seen as a whole. `units.rs` says in what the values are,
  and computes the SUV.
- `album.rs` is what the viewer needs of a series: the images that open, in order, what
  their files were, whether they can be measured, its unit, its clips and its gaps.
- `thumbnail.rs` makes the previews, `report.rs` the verdict, the advice and the text to
  ask for another copy, and `html.rs` the page.

### The viewer

`src/viewer.rs` is the page with all the images: its server, its threads and when it
ends. In `src/viewer/`, in Rust:

- `crowd.rs` knows who is connected and makes room for the page, `http.rs` reads requests
  and writes answers, and `token.rs` makes the secret of the address.
- `images.rs` finds what a route asks for, reads one image at a time and prepares it.
  `solid.rs` has whole series in memory: `cuts.rs` cuts them across their slices and
  `fusion.rs` finds a PET at the pixels of an image of another series. `overall.rs` makes
  the two pictures of a whole PET, and `voi.rs` measures what there is in a ball of it.
  `measure.rs` gives those numbers to the commands and to the MCP server.
- `sides.rs` finds towards where the patient is and where a slice is, and `places.rs`
  where all the images of a series are.
- `page.rs` writes the page, `parts.rs` what it has for one image, `choices.rs` its list
  of series, and `uptake.rs` why a PET has no SUV. The second image and the third one have
  the same parts with `-b` and `-c` at the end of their names, and `parts.rs` makes the
  style be for all.
- `scripts.rs` has the list of the scripts, which the page and the server use. They and
  `viewer.css` are inside the program.

And the scripts:

- `viewer.js` is the page, `loader.js` gets the images, `alive.js` tells the program that
  the page is still there, and `common.js` has what several of them need.
- `panel.js` is one image with its series. Of a panel are `framing.js` (its zoom, and what
  part of it is seen), `hands.js` (the pointer, the wheel and the keys), `grey.js` (the
  window), `ruler.js` (the tools to measure, and the value under the pointer), `cine.js`
  (which plays clips), `fusion.js` (which gives its colour to a PET over an image) and
  `saver.js` (which saves what is seen as a PNG).
- `measures.js` keeps the measurements and writes what they say, and `roi.js` has their
  mathematics. `voi.js` keeps the balls of a PET, asks the program for their numbers and
  draws them, with the paths of `outline.js`: a page has one slice at a time, and a volume
  needs all. `outline.js` also finds which pixels of a CT are over what is counted of the
  PET.
- With two images, `link.js` says if they may be together and how they move, and
  `match.js` gives them one scale and, if it is wanted, one window. `planes.js` has where
  the images are, and its mathematics. With a series in three planes, `cross.js` takes the
  images to one point.

What the server sends, besides the page:

- An image (`i/<series>/<n>`): 13 `f64` (the last one is the length of what follows), a
  JSON with its unit, sides, calibrated parts, place and thickness, filled up to 8 bytes,
  and the samples.
- A cut (`i/<series>-cor/<n>`): the same, with the distance between slices and where there
  is nothing.
- A PET over an image (`f/<pet>/<image>`): after the same numbers, an `f32` of each pixel
  with the value of the file, which is not a number where there is none, and a `u16` with
  the one of the colour. Its JSON says if there is none somewhere because a slice of the
  PET is missing (`gap`).
- Where the images of a series are (`p/<series>`).
- What there is in a ball of a PET (`v/<series>/<x>/<y>/<z>/<radius>/<rule>`, in mm of the
  patient): its numbers, where the highest value is, and which pixels of each slice and cut
  are counted.

`tests/viewer_*.mjs` run the scripts of the page in Node, with the small imitation of a
browser of `tests/browser`.

### Languages

- `src/i18n.rs` defines `Language`: the one of the system, plurals, numbers and
  lists.
- `src/i18n/catalog.rs` says which texts there are, as structs without defaults.
  `catalog/viewer.rs` has those of the viewer, which each language has in a file of its
  own too (`es/viewer.rs`).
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

- Malformed or hostile input returns a typed error; it never panics
  (`tests/hostile`).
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
  `docs/decisions.md` and the files that it names.
