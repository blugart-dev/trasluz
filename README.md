# voxel

> **NOT A MEDICAL DEVICE.** This software is a small engineering exercise for
> research and educational use only. It is not cleared, approved, certified, or
> validated for clinical use, diagnosis, treatment, or any medical decision.
> Do not use it for patient care. Output can be wrong, incomplete, or
> misleading, especially for data outside the supported scope below.

`voxel` is a small Rust medical-volume engine built from scratch: a DICOM
Part 10 parser (Explicit/Implicit VR Little Endian, RLE Lossless, and JPEG
Lossless Process 14 / Selection Value 1), geometry-aware series assembly, CPU
axial/coronal/sagittal reslicing and MIP, window/level display, voxel probing,
and deterministic 8-bit grayscale PNG output. It is both a library crate
(`voxel`) and a command-line binary (`voxel`).

No DICOM or imaging crates are used. The only dependencies are `png`, `serde`,
and `serde_json`. All repository tests generate synthetic DICOM bytes at run
time; no clinical or patient data is included.

## Build and test

The project builds offline with the dependencies already fetched:

```text
cargo build --offline
cargo test --offline
cargo clippy --offline --all-targets -- -D warnings
```

The binary is `target/debug/voxel` after `cargo build --offline` (use
`--release` for a release build).

## CLI contract

```text
voxel series <dir>
voxel slice <dir> --series UID --plane axial|coronal|sagittal --index N --window C,W --out f.png
voxel mip <dir> --series UID --plane P --window C,W --out f.png
voxel probe <dir> --series UID --voxel x,y,z
voxel mcp <root-dir> [--max-size N]
```

### `voxel series <dir>`

Writes compact JSON to stdout:

```json
{"series":[{"uid":"...","modality":"CT","rows":512,"cols":512,"slices":100,"spacing_mm":[2.0,0.7,0.7],"warnings":[]}],"skipped":[]}
```

- `spacing_mm` is `[z, y, x]` in millimetres: nominal slice spacing, row
  spacing (`PixelSpacing[0]`), column spacing (`PixelSpacing[1]`).
- Series are grouped by `SeriesInstanceUID` and listed in ascending UID order.
- `skipped` is always present and nothing is silently dropped. Every unusable
  file or series is reported while all usable series are still listed:
  - File-level entries have the form `{"file":"name","reason":"..."}` and cover
    non-DICOM files (including PNG outputs written beside the DICOM files),
    unreadable files, malformed/truncated DICOM files, non-image DICOM objects
    such as structured reports or `DICOMDIR`, colour/multi-sample secondary
    captures, unsupported transfer syntaxes, and JPEG Lossless files whose
    frame header, Huffman tables, dimensions, colour components, or EOI
    structure are invalid.
  - Series-level entries have the form `{"uid":"...","reason":"..."}` and cover
    parsed series refused during assembly for geometry/format reasons
    (inconsistent orientation such as a mixed localizer, gantry tilt,
    duplicates, inconsistent spacing/dimensions/modality, multi-frame, etc.).
  - `file` is the base file name inside `<dir>`. File-level entries are ordered
    by file name, followed by series-level entries ordered by UID. Directory
    entries (subdirectories) are reported as skipped files because scanning is
    non-recursive.
- A skipped file whose `SeriesInstanceUID` can be read is still associated with
  that UID, so selecting it with `slice`/`mip`/`probe` fails with its skip
  reason. If a skipped file claims the same UID as parsed image files, the
  whole series is skipped as incomplete (reported as both the file entry and a
  UID entry) rather than assembling partial geometry.
- `series` validates image metadata and pixel payload structure without
  reconstructing pixels, so it is fast even for large series. For JPEG
  Lossless this checks frame headers, dimensions, precision, predictors,
  Huffman tables, point transform, restart interval alignment, fragment/BOT
  mapping, colour/multi-component constraints, and the presence of a
  well-formed EOI-terminated scan. Full Huffman entropy decoding (and any
  sample-level error it reveals) happens lazily when `slice`/`mip`/`probe`
  actually decodes the selected slice(s).
- A nonexistent or non-directory `<dir>` is an error. An empty directory prints
  `{"series":[],"skipped":[]}`. A readable directory containing only unusable
  files still succeeds and reports `"series":[]` plus the skipped entries.
- Missing slices are reported in `warnings`; actual slice positions are kept
  for geometry, so gaps are not compressed.
- A series whose orientation departs from the patient axes by more than
  0.5 degrees gets a tilt warning in `warnings`, including the angle in
  degrees (maximum angular deviation of any volume axis from its assigned
  patient axis). Tilted series still assemble and render normally.

### `voxel slice ...`

Renders one volume-axis-aligned reslice to an 8-bit grayscale PNG at `--out`.
Nothing is written to stdout on success.

- Each of the three native volume axes (columns, rows, slices) is assigned
  one-to-one to the patient axis it is closest to by maximum total absolute
  dot product. Near/exact 45-degree ties use the lexicographically first
  assignment (columns→X, rows→Y, slices→Z considered first).
- `axial`, `coronal`, and `sagittal` select the volume plane closest to that
  patient plane: the plane normal is the volume axis assigned to patient Z,
  Y, or X respectively. The displayed plane is flipped/transposed from its
  native grid as needed to preserve the radiological screen convention; it is
  never rotated into patient space and receives no extra rotation
  interpolation.
- Slice index order is canonical along the positive patient axis for each
  plane: `axial` index 0 is the most inferior plane (minimum patient Z),
  `coronal` index 0 is the most anterior plane (minimum patient Y), and
  `sagittal` index 0 is the most patient-right plane (minimum patient X).
  Indices then increase toward superior / posterior / patient-left. The index
  range is the length of the selected volume normal axis (`0..slices` for a
  native axial stack).
- `--window C,W` uses a linear window centered at `C` with width `W > 0`:
  `low = C - W/2`, `high = C + W/2`. Values at or below `low` map to 0,
  values at or above `high` map to 255, and interior values map linearly to
  `round((v - low) / W * 255)`.

### `voxel mip ...`

Maximum-intensity projection using the same plane grids, plane selection, and
orientation as `slice`, projecting along the selected volume normal axis (the
axis assigned to patient Z/Y/X for axial/coronal/sagittal). The maximum
rescaled value along each ray is windowed and written as an 8-bit grayscale
PNG. Nothing is written to stdout on success.

### `voxel probe ...`

Writes JSON:

```json
{"value":115.0,"patient_mm":[10.5,20.75,7.0]}
```

- `x,y,z` are zero-based integer indices: `x` column (`0..cols`), `y` row
  (`0..rows`), `z` ordered slice (`0..slices`). Slices are ordered along the
  slice normal oriented toward the positive direction of the patient axis
  assigned to the slice axis, so for axial stacks z=0 is most inferior; for
  native sagittal/coronal stacks it is the minimum-X/minimum-Y slice.
- `value` is the raw sample multiplied by that slice's `RescaleSlope` plus
  `RescaleIntercept`.
- `patient_mm` is in DICOM patient coordinates (LPS: X left, Y posterior,
  Z superior), relative to the first sorted slice's `ImagePositionPatient`
  and using the actual slice positions along the slice normal.

### Errors

Every failure exits non-zero and writes a diagnostic to stderr; errors do not
write partial JSON or a PNG. Flags may be given in any order after `<dir>`,
and both `--flag value` and `--flag=value` are accepted. Missing, duplicate,
unknown, or invalid options are errors. `slice`/`mip` do not create missing
parent directories for `--out`. `series` failures are directory-level errors
(missing/unreadable `<dir>`, invalid options); unusable content inside a
readable directory is reported in `skipped` instead. Selecting a skipped
series with `slice`/`mip`/`probe` exits non-zero with stderr containing
`skipped` and that series' reason; selecting an unknown UID reports that it
was not found. Unusable files or series never prevent a good series in the
same directory from being selected or rendered.

## MCP server (AI agents)

`voxel mcp <root-dir> [--max-size N]` runs a headless, read-only Model Context
Protocol server over stdio. Messages are newline-delimited JSON-RPC 2.0 (one
compact JSON object per line on stdin/stdout; diagnostics only on startup go
to stderr). It is written with `serde_json` only and uses no network or extra
crates.

Supported MCP methods: `initialize` (negotiates current/older protocol versions
`2025-11-25`, `2025-06-18`, `2025-03-26`, `2024-11-05`), the
`notifications/initialized` notification, `ping`, `tools/list`, and
`tools/call`. JSON-RPC parse/invalid-request/method/params errors and
tool-execution errors (`isError: true`) are returned without terminating the
server.

### Registering it in an MCP client

Add `voxel` to the client's local stdio MCP server configuration (the exact
file/key name varies by client; the common `mcpServers` shape is shown):

```json
{
  "mcpServers": {
    "voxel": {
      "command": "/absolute/path/to/voxel",
      "args": ["mcp", "/absolute/path/to/dicom-root"]
    }
  }
}
```

On Windows use the absolute path to `voxel.exe`. Add `"--max-size", "768"` to
`args` if you want a server-wide default other than 768 pixels; individual
render calls can also pass `max_size`.

> **Privacy warning — what the agent sees goes to the model provider.**
> Images returned by this server are PNG renderings of the DICOM pixels and
> **may contain burned-in patient text, names, dates, or other identifiers**.
> Metadata, skipped-file entries, and error messages may also reveal study
> information. When using a remote/hosted model provider, those images and
> results are transmitted to that provider. Use this server only with public
> studies or studies that have been properly de-identified for the provider's
> policies (including burned-in pixel text), unless the model runs locally on
> a trusted machine. The server omits PatientName/PatientID/PatientBirthDate
> DICOM attributes from its own responses, but it does **not** redact
> burned-in text inside pixels or sanitize filenames.

### Tools

All tools accept an optional `directory` path relative to `<root-dir>`
(default `"."`). Directory paths must stay under `<root-dir>`: absolute paths,
`..`, and symbolic links/reparse points anywhere in the path are rejected.
Scanning is flat (subdirectories are reported skipped, not traversed).

| Tool | Arguments | Result |
|---|---|---|
| `list_series` | `directory?` | JSON text `{directory, series:[{uid,modality,rows,cols,slices,spacing_mm,warnings}], skipped:[{file|uid,reason}]}`; metadata only, never decodes pixels |
| `render_slice` | `directory?`, `series_uid`, `plane` (`axial`/`coronal`/`sagittal`), `index`, `window?`, `max_size?` | PNG `image` content plus JSON text |
| `render_mip` | `directory?`, `series_uid`, `plane`, `window?`, `max_size?` | PNG `image` content plus JSON text (`index` is `null`) |
| `probe_voxel` | `directory?`, `series_uid`, `x`, `y`, `z` | JSON text `{value, patient_mm}` in rescaled units / LPS mm |
| `region_statistics` | `directory?`, `series_uid`, `slice`, `shape` (`rectangle`/`circle`), rectangle `x,y,width,height` (or `x0,y0,x1,y1`), circle `center_x,center_y` and `radius` (pixels) or `radius_mm` | JSON text with `min`, `max`, `mean`, population `standard_deviation` (also `std_dev`), `count`, `area_mm2`, and `pixel_spacing_mm` |

Render JSON text includes:

- `plane`, `index` (integer for slice, `null` for MIP), `width`, `height`,
  `size: {width,height}`, and `mm_per_pixel` (matches the returned PNG);
- `window: {center,width,source}` where `source` is `explicit`, `preset`,
  `modality_default` (CT default), or `auto` (non-CT default); presets/defaults
  also include `name`/`preset` (and `modality` for defaults);
- `screen_edges`: `{left,right,top,bottom}` each with patient direction
  (`patient-right`, `patient-left`, `anterior`, `posterior`, `superior`,
  `inferior`) and DICOM orientation code (`R`, `L`, `A`, `P`, `S`, `I`), plus
  `screen_edge_codes` and `patient_directions` shorthand maps.

Window names (case-insensitive; `soft_tissue`/`soft tissue` accepted):

| Preset | Center | Width |
|---|---:|---:|
| `lung` | -600 | 1500 |
| `soft-tissue` | 40 | 400 |
| `bone` | 400 | 1800 |
| `brain` | 40 | 80 |

The four named presets are CT Hounsfield presets and are valid only for CT
series; requesting one (`window`, `window_preset`, or object preset) for a
non-CT series is rejected with a clear invalid-params message naming the
preset, CT, and the series modality. Explicit `C,W` is accepted for every
modality in `window` or via `window_center`/`window_width`.

With no window: CT defaults to `soft-tissue` (`modality_default`, name
`soft-tissue`). Any non-CT modality derives an `auto` window from the volume's
own rescaled values: the 2nd and 98th percentiles (linear interpolation between
order statistics), center `(p2 + p98) / 2`, width `p98 - p2`, ignoring extreme
outliers; degenerate zero width becomes 1.0. Volumes larger than 1,000,000
samples use a deterministic evenly spaced subsample of at most ~1,000,000
values to bound memory/time. The response reports `source: "auto"`,
`name`/`preset: "auto"`, and the series `modality`; the result is cached with
the loaded volume.

Images are capped on the long side at **768 px by default** (`max_size` per
call, or `--max-size N` at server startup; valid 1..=16384). When capping is
needed the renderer samples at a coarser square pixel size rather than
post-resizing, so the reported `mm_per_pixel` exactly matches the returned PNG
pixel grid. Existing `slice`/`mip` CLI output is unaffected (its uncapped path
remains byte-identical, verified by pin tests).

Region statistics are computed on a native (sorted-slice) slice in rescaled
units. Rectangle coordinates are 0-based native pixel indices `(x=column,
y=row)`; circle centers use the same pixel coordinates, `radius` is in pixels
(area `π r² dx dy`), and `radius_mm` selects a physically circular region
(area `π r_mm²`). Standard deviation is the population standard deviation
(divide by count). Regions selecting no pixels or exceeding slice bounds
return a tool error.

Loaded volumes are cached in memory per `(directory, series_uid)` for the
process lifetime (including the derived auto window), so repeated
render/probe/region calls do not re-read or re-decode files. The server writes
nothing to disk and makes no network calls. It does not read or expose
PatientName, PatientID, or PatientBirthDate tags; all responses avoid them.
Every MCP error and result is sanitized so host filesystem paths at or above
`<root-dir>` (including Windows `\\?\` verbatim paths) never appear; paths under
the root are rewritten relative (rooted at `.`). MCP sessions are single stdio
clients; there is no authentication, TLS, or write tool.

## Geometry and rendering conventions

- **Part 10 formats:** Explicit VR Little Endian
  (`1.2.840.10008.1.2.1`), Implicit VR Little Endian (`1.2.840.10008.1.2`),
  RLE Lossless (`1.2.840.10008.1.2.5`), JPEG Lossless Non-Hierarchical
  Process 14 (`1.2.840.10008.1.2.4.57`), and JPEG Lossless Non-Hierarchical,
  First-Order Prediction / Selection Value 1 (`1.2.840.10008.1.2.4.70`). Any
  other transfer syntax is rejected with an error naming the UID (and reported
  in `skipped` when scanning a directory).
- **VR validation:** Explicit VR expectations are audited against DICOM
  PS3.6 (for example `SeriesInstanceUID` is `UI`, not `LO`; see
  `docs/decisions.md` D17 for the full tag/VR table). Synthetic test fixtures
  write standard VRs. Unknown tags with any valid standard VR are skipped.
- **Sequences:** Explicit VR sequences with defined and undefined length,
  nested sequences, and defined/undefined-length items are validated and
  skipped. Implicit VR undefined-length sequences are validated; defined-length
  unknown Implicit VR elements are skipped opaquely.
- **Pixels:** grayscale single-sample (`SamplesPerPixel == 1`), `BitsAllocated`
  8 or 16, `BitsStored <= BitsAllocated`, `HighBit == BitsStored - 1`,
  unsigned and signed (`PixelRepresentation` 0/1), per-slice rescale
  slope/intercept. RLE follows MSB-first 16-bit segment order and PackBits.
- **JPEG Lossless:** ITU-T T.81 lossless Huffman (SOF3) only, written in-house.
  Supported: single component, precision 2-16 bits, predictors 1-7, point
  transform, restart intervals aligned to whole MCU rows with predictor reset
  and RST0..RST7 cycling, `0xFF00` byte stuffing, category-16 differences with
  no extra bits and modulo-2^16 reconstruction, multi-frame bitstreams,
  frames split across fragments, and encapsulated Pixel Data with or without a
  Basic Offset Table. Decoded stream samples are then masked/sign-extended
  according to DICOM `BitsStored`/`HighBit`/`PixelRepresentation` (including
  real-world P=16 codestreams carrying 12-bit stored samples). Colour or
  multi-component frames are rejected/skipped with a clear reason; baseline
  DCT, arithmetic, hierarchical, and other JPEG processes are rejected.
- **Ordering:** slices are sorted by their projection onto the slice normal
  (`cross(row_dir, col_dir)`), never by filename or `InstanceNumber`. The
  ordering normal is oriented toward the positive direction of the patient
  axis closest to the slice axis (superior +Z for axial stacks, +Y for
  coronal stacks, +X for sagittal stacks; oblique stacks follow the assigned
  patient axis). Duplicate slices and in-plane drift (gantry tilt / sheared
  stack) are refused; inconsistent geometry, spacing, dimensions, orientation,
  or modality are refused.
- **Gaps:** missing slices are warned about (using `SpacingBetweenSlices` as a
  hint when consistent, otherwise the smallest actual gap). Real slice
  positions are preserved for probing and interpolation; the missing gap is
  not collapsed.
- **Tilt warning:** compute the maximum angle between the three volume axes
  and their assigned patient axes. If that maximum exceeds 0.5 degrees (with a
  small `1e-6` degree tolerance), append a warning containing the angle to
  three decimal places, for example:
  `volume is tilted 2.000 degrees from the patient axes (maximum axis
  deviation exceeds the 0.5 degree threshold)`.
- **Screen orientation:** radiological convention, independent of sign flips
  or 90-degree in-plane axis swaps in `ImageOrientationPatient`, and independent
  of whether the volume was acquired axially, sagittally, coronally, or
  obliquely:
  - axial: patient right on screen left, anterior at the top;
  - coronal: patient right on screen left, superior at the top;
  - sagittal: anterior on screen left, superior at the top.
- **Resampling:** output pixel spacing is the smallest positive nominal
  spacing among `[z, y, x]`, so pixels are square with correct physical aspect
  for anisotropic voxels in every plane. Output grids run along the volume's
  own axes and cover voxel-footprint extents (`count * spacing`, with actual
  slice extremes plus half nominal spacing), using
  `ceil(extent / smallest_spacing)` pixels per axis. Sampling is clamped
  trilinear interpolation of per-slice rescaled values in native volume-axis
  coordinates, using actual slice positions for non-uniform z; missing-slice
  gaps are interpolated across their real physical span. Native-grid-aligned
  output samples reproduce native values exactly, and a small tilt does not
  add a rotation interpolation.
- **PNG:** 8-bit grayscale, no ancillary metadata, deterministic bytes for the
  same input and dependency version. Rendered images are capped at 16384
  pixels per dimension and 33,554,432 pixels total.

## Decisions and project records

- `docs/decisions.md` — authoritative decision log, tolerances, refusals, and
  safety limits.
- `docs/superpowers/specs/2026-12-24-medical-volume-engine-design.md` — design
  and approaches considered.
- `docs/superpowers/plans/2026-12-24-medical-volume-engine-plan.md` — TDD
  implementation plan and checkboxes.

## Performance

The ignored integration tests in `tests/perf.rs` generate synthetic JPEG
Lossless (Process 14) CT series and time the release binary; they include a
512x512x133 anisotropic CT profile (0.8 mm in-plane, 1.5 mm slice spacing) and
a 512x512x300 axial series:

```text
cargo test --release --offline --test perf -- --ignored --nocapture
```

Measured on Windows x86_64 (`rustc 1.98.1`, Intel64 16 logical CPUs; shared-host
load varied noticeably between runs). Final 512x512x133 coronal/sagittal MIP
timings from the phase profiler:

| Command | Before parallel/direct-render cleanup | After |
|---|---:|---:|
| `voxel series <dir>` metadata scan + assembly | 0.160 s | 0.024–0.030 s |
| parse + JPEG decode (sequential reference; CLI now parallel) | 0.648 s | ~0.1 s in CLI |
| `render_mip` coronal (512x250) | 4.451 s | 0.145–0.160 s |
| `render_mip` sagittal (512x250) | 9.314 s | 0.103–0.110 s |
| whole CLI `mip --plane coronal` | 5.536 s | 0.281–0.356 s (~15–20x) |
| whole CLI `mip --plane sagittal` | 13.635 s | 0.213–0.214 s (~64x) |

See `docs/decisions.md` D22–D26 for the full run records and optimizations.
In short: `series` is metadata-only; selected-series loading/JPEG decoding and
rendering are parallelized with `std::thread::scope`; rendering precomputes
native-axis sampling positions and evaluates the same trilinear arithmetic
directly per voxel instead of redoing geometry per pixel/depth sample; and
`slice`/`mip`/`probe` never decode unselected series. Output byte identity
across planes/orientations is pinned by hashes in `tests/render_pin.rs` and
the CLI PNG pin test.

## What is not covered (honest limitations)

- **No clinical validation and no regulatory clearance.** This is not a
  medical device. No real clinical DICOM files, scanners, or patient data were
  included or tested here; all repository tests use generated synthetic files
  written with standard DICOM VRs.
- **Other transfer syntaxes:** baseline JPEG, JPEG-LS, JPEG 2000, Deflated
  Explicit VR, Big Endian, or other compressed syntaxes. JPEG Lossless
  Process 14 / SV1 and RLE Lossless are the supported
  encapsulations; baseline JPEG, JPEG arithmetic coding, hierarchical/
  progressive/differential lossless processes, and multi-scan/multi-component
  JPEG are not supported. In directory scans unsupported files are reported
  as skipped file entries with a reason naming the transfer syntax; a skipped
  file's `SeriesInstanceUID` is recovered for selection-error reporting when
  its dataset uses Explicit VR Little Endian (the norm for compressed
  syntaxes), but Big Endian and Deflated datasets are not UID-scanned.
- **Pixel formats:** no color/multi-sample data, no ultrasound, no 1-bit or
  32-bit pixels, no 32-bit float pixels, and no `PhotometricInterpretation`
  handling (for example `MONOCHROME1` is not inverted; raw stored values are
  used). No pixel padding values, modality LUTs, VOI LUTs, or presentation
  LUTs. JPEG Lossless supports only single-component SOF3 streams; colour or
  multi-component streams are skipped with a clear reason.
- **Multi-frame:** the parser decodes multi-frame uncompressed and RLE pixel
  data, but volume assembly refuses files with more than one frame. Enhanced
  multi-frame objects with per-frame functional groups are not supported.
- **DICOM structure:** `DICOMDIR` is not interpreted (it is reported as a
  skipped file), there is no recursive directory traversal (subdirectories are
  reported as skipped file entries), no network services, no grouping across
  studies/patients, no deflated data sets, no private-tag dictionaries, and no
  support for Implicit VR sequences with defined length that require
  dictionary-based interpretation (they are skipped opaquely, which is
  sufficient for the tags needed here). Structured reports, colour secondary
  captures, and other non-grayscale-image objects are skipped and reported,
  not converted.
- **Geometry:** any orthonormal orientation is supported for `slice`/`mip`,
  including small tilts, fully oblique volumes, and sagittal/coronal
  acquisitions. Reslicing stays along the volume's own axes; it does not
  perform a patient-space rotation interpolation to produce a plane strictly
  between volume axes. Near 45-degree axis-assignment ties use the documented
  lexicographic rule. Gantry tilt is refused, not corrected. Duplicate slices
  are refused, not resolved. In directory scans these series-level refusals
  appear in `skipped` with the UID and reason, and selecting that UID fails
  with the same reason. Missing slices are warned about and interpolated
  across, not reconstructed; a uniformly sparse or single-slice stack cannot
  reveal missing slices without a spacing hint, and missing leading or
  trailing slices outside the present slice positions are not detectable.
  Slice thickness/overlap, irregular acquisition gaps beyond the
  nominal-spacing heuristic, and slice-to-slice motion are not modeled.
- **Rendering:** no GPU, no patient-space oblique/curved reformatting, no volume
  rendering, no anti-aliasing, no alternative interpolation kernels (clamped
  trilinear only), no window presets, and no annotation/scale overlays.
- **Robustness scope:** malformed inputs are bounds-checked and tests include
  every-prefix truncation, random bytes, deep nesting, oversized declarations,
  malformed RLE/JPEG, bad JPEG Huffman tables, truncated JPEG scans, JPEG/DICOM
  dimension mismatches, and extreme dimensions. There has been no exhaustive
  fuzzing campaign, formal verification, sanitizer run, 32-bit-platform test,
  or benchmark across many machines. Memory limits are fixed caps, not
  streaming; the release timings above are from one synthetic series and a
  shared host, not a general performance guarantee.

## Licence

Licensed under either of

- MIT license (`LICENSE-MIT`)
- Apache License, Version 2.0 (`LICENSE-APACHE`)

at your option (`MIT OR Apache-2.0`).
