# voxel

> **NOT A MEDICAL DEVICE.** This software is a small engineering exercise for
> research and educational use only. It is not cleared, approved, certified, or
> validated for clinical use, diagnosis, treatment, or any medical decision.
> Do not use it for patient care. Output can be wrong, incomplete, or
> misleading, especially for data outside the supported scope below.

`voxel` is a small Rust medical-volume engine built from scratch: a DICOM
Part 10 parser (Explicit/Implicit VR Little Endian, RLE Lossless, JPEG
Baseline / Extended Sequential DCT, JPEG-LS lossless / near-lossless, and JPEG
Lossless Process 14 / Selection Value 1), geometry-aware series assembly
including enhanced multi-frame CT/MR/PET functional groups, Siemens mosaic
unpacking, and multi-volume splitting, CPU axial/coronal/sagittal reslicing and MIP, window/level display,
voxel probing, and deterministic 8-bit grayscale PNG output. It is both a
library crate (`voxel`) and a command-line binary (`voxel`).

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
voxel mcp <root-dir> [--max-size N] [--max-volume-mb N] [--max-cache-mb N] [--show-free-text]
```

### `voxel series <dir>`

Writes compact JSON to stdout:

```json
{"series":[{"uid":"...","modality":"CT","rows":512,"cols":512,"slices":100,"spacing_mm":[2.0,0.7,0.7],"warnings":[]}],"skipped":[]}
```

- `spacing_mm` is `[z, y, x]` in millimetres: nominal slice spacing, row
  spacing (`PixelSpacing[0]`), column spacing (`PixelSpacing[1]`). The nominal
  z spacing is `SpacingBetweenSlices` when consistent with the slice positions,
  otherwise the typical (median) actual gap; deviations are warned about in
  aggregated warnings rather than one warning per gap.
- Series are grouped by `SeriesInstanceUID` and listed in ascending UID order.
- A source series that contains several volumes (for example enhanced MR with
  multiple echoes/b-values/dimensions, or classic series that interleave
  multi-echo, diffusion, dynamic phases, or a classic 3-plane localizer with
  different orientations at the same slice positions) is split into separately
  selectable volumes instead of being mixed or refused as duplicate slices. A
  series whose slices already have one consistent
  orientation and unique positions is kept as one volume with its original
  SeriesInstanceUID regardless of slice-varying attributes. Each split volume
  gets a stable derived UID
  `<original-uid>#<16-hex-hash>` and an optional JSON `description` field
  naming the distinguishing fields (echo, b-value, phase/acquisition,
  orientation, frame type, non-spatial dimension values, temporal pass, and so
  on). A series
  that produces only one volume keeps its original UID and omits `description`,
  so existing classic output stays byte-identical. Selecting the original UID
  of a split series reports that it was split and lists the selectable derived
  UIDs.
- `skipped` is always present and nothing is silently dropped. Every unusable
  file or series is reported while all usable series are still listed:
   - File-level entries have the form `{"file":"name","reason":"..."}` and cover
     non-DICOM files (including PNG outputs written beside the DICOM files),
     unreadable files, malformed/truncated DICOM files, non-image DICOM objects
     such as structured reports or `DICOMDIR`, colour/multi-sample secondary
     captures, unsupported transfer syntaxes, and JPEG/JPEG-LS files whose
     headers, tables, dimensions, colour components, or EOI structure are
     invalid. Photometric values other than MONOCHROME1/
     MONOCHROME2 (e.g. `PALETTE COLOR`) and images with a Modality LUT Sequence
     are skipped with clear unsupported reasons.
     Non-image DICOM objects (for example Grayscale Softcopy Presentation
     State, Raw Data Storage, structured reports, or objects with a private
     SOP Class UID) that share a `SeriesInstanceUID` with real images are
     skipped individually as file-level entries and never poison the image
     series. Any fully parsed object without PixelData that is not a standard
     image SOP class is classified this way, whatever its SOP class; malformed
     or truncated image files are still treated as incomplete-series members.
   - Series-level entries have the form `{"uid":"...","reason":"..."}` and cover
     parsed series refused during assembly for geometry/format reasons
     (irregular in-plane offsets that do not fit a single gantry-tilt shear,
     differing duplicate slices within 0.01 mm with no distinguishing volume
     dimension, inconsistent spacing/modality, classic multi-frame files
     without per-frame
     geometry, etc.). Legacy multi-frame objects without per-frame positions
     (for example multi-frame ultrasound or XA) are skipped with a clear
     unsupported multi-frame-without-positions reason. Enhanced multi-frame
     objects with Shared/Per-Frame Functional Groups are supported (see
     below).
  - `file` is the base file name inside `<dir>`. File-level entries are ordered
    by file name, followed by series-level entries ordered by UID. Directory
    entries (subdirectories) are reported as skipped files because scanning is
    non-recursive.
- If any regular file in a directory cannot be read (I/O error, locked file),
  its UID cannot be checked. `series` therefore refuses to present any parsed
  series from that directory as complete (the parsed series are reported as
  series-level skipped with the unreadable-file reason), and selected-series
  commands (`slice`/`mip`/`probe`/MCP volume tools) fail with a clear error
  instead of assembling a partial volume.
- A skipped malformed/unusable image file whose `SeriesInstanceUID` can be read
  is associated with that UID, so selecting it with `slice`/`mip`/`probe` fails
  with its skip reason. If such a file claims the same UID as parsed image
  files, the whole series is skipped as incomplete (reported as both the file
  entry and a UID entry) rather than assembling partial geometry. Non-image
  DICOM objects sharing that UID are skipped individually and do not make the
  image series incomplete.
- `series` validates image metadata and pixel payload structure without
  reconstructing pixels, so it is fast even for large series. For JPEG
  Lossless this checks frame headers, dimensions, precision, predictors,
  Huffman tables, point transform, restart interval alignment, fragment/BOT
  mapping, colour/multi-component constraints, and the presence of a
  well-formed EOI-terminated scan. For JPEG Baseline/Extended it checks the
  SOF0/SOF1 header, precision/process match, dimensions, quantization and
  Huffman tables, restart markers, colour/sampling constraints, fragment/BOT
  mapping, and EOI-terminated scans. For JPEG-LS it checks SOF55, precision,
  dimensions, LSE type-1 parameters, SOS NEAR/interleaving constraints, and
  EOI-terminated scans. Full entropy decoding (and any sample-level error it
  reveals) happens lazily when `slice`/`mip`/`probe` actually decodes the
  selected slice(s).
- A nonexistent or non-directory `<dir>` is an error. An empty directory prints
  `{"series":[],"skipped":[]}`. A readable directory containing only unusable
  files still succeeds and reports `"series":[]` plus the skipped entries.
- Missing slices are reported in `warnings`; actual slice positions are kept
  for geometry, so gaps are not compressed. Non-uniform spacing warnings are
  aggregated (one summary warning for many gaps); invalid non-positive
  `SliceThickness`/`SpacingBetweenSlices` hints, and hints that disagree across
  slices (for example a GE head CT with mixed 4 mm and 7 mm slice intervals),
  are ignored with a warning and assembly uses the true slice positions.
- A series whose orientation departs from the patient axes by more than
  0.5 degrees gets a tilt warning in `warnings`, including the angle in
  degrees (maximum angular deviation of any volume axis from its assigned
  patient axis). Tilted series still assemble and render normally.

### `voxel slice ...`

Renders one volume-axis-aligned reslice to an 8-bit grayscale PNG at `--out`.
Nothing is written to stdout on success. Any volume warnings (for example
missing slices) are written to stderr as `warning: ...` lines; `mip` does the
same.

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
  native axial stack). Out-of-range index errors state the inclusive maximum
  (for example `0..132` when the maximum valid index is 132, not `0..133`).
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
  and using the actual slice positions along the slice normal. For a sheared
  (gantry-tilted) stack, `patient_mm` is the voxel's true position on its own
  acquired slice, including that slice's in-plane origin drift.
- MCP `probe_voxel` additionally accepts rendered-image pixel coordinates
  (`x`/`y` or `column`/`row`) together with the render reference (`plane`,
  `index`, `size`, optionally `max_size`/`crop`/`zoom`). It maps the image pixel
  through the render's `image_mapping` to the nearest native voxel and returns
  that voxel in `voxel: {x,y,z}` (and `voxel_xyz: [x,y,z]`), so a resampled PNG
  pixel is never silently treated as a raw voxel index. The CLI probe contract
  is unchanged.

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

`voxel mcp <root-dir> [--max-size N] [--max-volume-mb N] [--max-cache-mb N] [--show-free-text]`
runs a headless, read-only Model Context Protocol server over stdio. Messages
are newline-delimited JSON-RPC 2.0 (one compact JSON object per line on
stdin/stdout; diagnostics only on startup go to stderr). It is written with
`serde_json` only and uses no network or extra crates. `VOXEL_MCP_MAX_VOLUME_MB`
and `VOXEL_MCP_MAX_CACHE_MB` are also accepted as defaults.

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
render calls can also pass `max_size`. Add `--max-volume-mb` (default 512) or
`--max-cache-mb` (default 1024) to set decoded-volume and total-cache memory
budgets; exceeding either returns a clear tool error before decoding/inserting
the volume.

> **Privacy warning — what the agent sees goes to the model provider.**
> Images returned by this server are PNG renderings of the DICOM pixels and
> **may contain burned-in patient text, names, dates, or other identifiers**.
> Metadata, skipped-file entries, and error messages may also reveal study
> information. When using a remote/hosted model provider, those images and
> results are transmitted to that provider. Use this server only with public
> studies or studies that have been properly de-identified for the provider's
> policies (including burned-in pixel text), unless the model runs locally on
> a trusted machine. The server omits PatientName/PatientID/PatientBirthDate
> DICOM attributes from its own responses. Study/series descriptions and other
> untrusted free-text fields are omitted by default; start the server with
> `--show-free-text` to include them after removing occurrences of the file's
> patient-name parts, patient ID, accession number, and birth date. Returned
> filenames/paths are sanitized the same way, and file names containing those
> identifiers are replaced with `[redacted]`. The server still does **not**
> redact burned-in text inside returned pixels.

### Tools

All tools accept an optional `directory` path relative to `<root-dir>`
(default `"."`). Directory paths must stay under `<root-dir>`: absolute paths,
`..`, and symbolic links/reparse points anywhere in the path are rejected.
Scanning checks the 132-byte Part 10 preamble first and bounds files at 512 MiB
before reading the rest, so oversized or non-DICOM stray files are skipped
without loading them into memory. Scanning is flat by default (subdirectories
are reported skipped, not traversed). `list_series` accepts `recursive=true`,
and `list_studies` traverses recursively by default; recursive traversal does
not follow symbolic links or reparse points. Each series entry reports the
server-root-relative `directory` containing its files so it can be passed
directly to render/probe/region tools. Selected-series tools
(`slice`/`mip`/`probe`/render/probe/region) load the directory they are given.

| Tool | Arguments | Result |
|---|---|---|
| `list_series` | `directory?`, `recursive?`, `limit?`/`page_size?`, `offset?`/`page?`, `detail?` | Compact JSON text `{directory, series:[...], total, offset, limit, has_more, next_offset, skipped_count}`; series entries include `uid,directory,modality,rows,cols,slices,spacing_mm,warnings` plus available `description` (split/sequence attributes), `study_uid`, `body_part`, `b_value`, `diffusion_gradient_orientation`. `series_description`/`study_description` free text is omitted unless the server was started with `--show-free-text`, and then identifiers are redacted. `detail=true` adds the `skipped` array (filenames sanitized/redacted) and verbose metadata. Metadata only; never decodes pixels |
| `list_studies` | `directory?`, `recursive?` (default true), `limit?` (default 50), `offset?`/`page?`, `page_size?`, `detail?` | Paginated compact JSON text grouped by `study_uid` with `body_part`, and `series` entries carrying `uid`, `directory`, `modality`, `body_part`, dimensions/spacing, split/sequence descriptions, and diffusion b-values/directions. Study/series free-text descriptions are omitted unless started with `--show-free-text`, then identifiers are redacted. No dates or patient identifiers are returned; `detail=true` adds warnings and sanitized skipped entries |
| `render_slice` | `directory?`, `series_uid`, `plane` (`axial`/`coronal`/`sagittal`), `index`, `window?`, `max_size?`, `crop?`, `zoom?`, `detail?` | PNG `image` content plus compact JSON text (use `detail=true` for verbose mapping arrays/formulas) |
| `render_mip` | `directory?`, `series_uid`, `plane`, `window?`, `max_size?`, `crop?`, `zoom?`, `detail?` | PNG `image` content plus compact JSON text (`index` is `null`) |
| `probe_voxel` | `directory?`, `series_uid`, native `x`, `y`, `z` **or** rendered-image `x`/`y` (or `column`/`row`) with the render's `plane`, `index`, `size` (`{width,height}`, `[width,height]`, or `"WxH"`), optionally `max_size`/`crop`/`zoom`, `detail?` | JSON text `{value, patient_mm, voxel:{x,y,z}, voxel_xyz:[x,y,z]}` in rescaled units / LPS mm; image coordinates are mapped through the render geometry to the nearest native voxel |
| `region_statistics` | `directory?`, `series_uid`, native `slice` **or** rendered-image `plane`, `index`, `size`, `shape` (`rectangle`/`circle`), rectangle `x,y,width,height` (or `x0,y0,x1,y1`), circle `center_x,center_y` and `radius` (pixels) or `radius_mm`, `detail?` | JSON text with `min`, `max`, `mean`, population `standard_deviation` (also `std_dev`), `count`, `area_mm2`, `pixel_spacing_mm`, and `voxel` (the mapped native voxel region). Image coordinates map to the native slice for renders whose normal is the native slice axis (for example axial renders of axial stacks). Circles extending outside the slice or image are rejected, never silently clipped |
| `volume_extrema` | `directory?`, `series_uid`, optional `box` (`{x0,y0,z0,x1,y1,z1}` with `x1/y1/z1` exclusive, `{x,y,z,width,height,depth}`, `[x0,y0,z0,x1,y1,z1]`, or comma string), `detail?` | JSON text `{min:{value,voxel:{x,y,z},patient_mm}, max:{...}, count, box}` for the whole volume or box |
| `line_profile` | `directory?`, `series_uid`, `start`/`end` (`{x,y,z}` voxel indices, `[x,y,z]`, `{patient_mm:[x,y,z]}`, or strings), or `start_mm`/`end_mm`, optional `step_mm?` or `samples?`, `detail?` | JSON text with `start`, `end`, `length_mm`, `step_mm`, and `samples:[{distance_mm, patient_mm, voxel:{x,y,z}, value}]` sampled along the straight line in patient millimetres. Points outside the volume on any axis, including the slice axis, are rejected rather than clamped |

Render JSON text is compact by default and includes:

- `plane`, `index` (integer for slice, `null` for MIP), `width`, `height`,
  `size: {width,height}`, and `mm_per_pixel` (matches the returned PNG);
- `window: {center,width,source}` where `source` is `explicit`, `preset`,
  `modality_default` (CT default), or `auto` (non-CT default); presets/defaults
  also include `name`/`preset` (and `modality` for defaults); automatic windows
  also report `background_ignored` and `sample_count`;
- `screen_edges`: `{left,right,top,bottom}` each with patient direction
  (`patient-right`, `patient-left`, `anterior`, `posterior`, `superior`,
  `inferior`) and DICOM orientation code (`R`, `L`, `A`, `P`, `S`, `I`);
- `warnings`: volume warnings such as missing slices;
- `image_mapping`: pixel-center-to-voxel/patient mapping for the returned image,
  including `width`, `height`, `column_axis`/`row_axis`/`normal_axis` (`x`,`y`,`z`),
  `column_direction`/`row_direction` (screen flips), `origin_voxel`,
  `column_step_voxel`, `row_step_voxel`, `origin_axis_mm`, mm steps,
  `origin_patient_mm`, patient steps, `fixed_normal_voxel_index`,
  `normal_projection` (`slice`/`mip`), `voxel_affine_exact`,
  and `pixel_axis_spacing_mm`. For a returned image pixel
  `(col,row)` (integer coordinates are pixel centers):
  `voxel = origin_voxel + col*column_step_voxel + row*row_step_voxel` and
  `patient_mm = origin_patient_mm + col*column_step_patient_mm +
  row*row_step_patient_mm`. When `voxel_affine_exact` is false (a non-uniform
  slice stack used as a screen axis), map through `origin_axis_mm`/steps and
  `slice_positions_mm` from `detail=true` instead. Detail responses also add
  `slice_positions_mm`, `pixel_center_convention`, the formula strings,
  `screen_edge_codes`, and `patient_directions`; gantry-tilted detail adds
  `slice_origins_mm`. For gantry-tilted volumes, additional fields
  describe the shear: `gantry_tilt_deg`, `shear_slope_mm_per_mm`,
  `shear_corrected` (false for native axial slices, true for corrected
  coronal/sagittal/MIP views), `slice_drift_mm`, `slice_origins_mm`, and
  `background_outside_data`. Native axial slice mapping maps image pixels to
  acquired voxel indices and reports true patient positions including that
  slice's drift. Corrected views map through the shear-corrected virtual grid;
  `voxel_affine_exact` is false there because converting virtual coordinates
  back to acquired raw voxels involves the slice-dependent shear. For
  shear-corrected views the exact screen-to-acquired-voxel fallback (also
  returned in `image_mapping.voxel_formula` and
  `image_mapping.shear_fallback_formula`) is: compute
  `virtual_mm = origin_axis_mm + col*column_step_mm + row*row_step_mm`, locate
  the native slice index `k` (and interpolation weight) from `virtual_mm` along
  the slice axis using `slice_positions_mm`, then for each bracketing slice `k`
  compute `acquired_i = (virtual_mm[I] - slice_drift_mm[k][0]) /
  pixel_axis_spacing_mm.x` and `acquired_j = (virtual_mm[J] -
  slice_drift_mm[k][1]) / pixel_axis_spacing_mm.y`, and blend acquired samples
  by the slice weight. Ignoring `slice_drift_mm` maps to the wrong acquired
  voxels.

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
own rescaled values **actually displayed for the requested view** (the resliced
slice or the MIP projection, including any crop/zoom): a repeated background
cluster (for example zero-filled air/background in PET/MR or a dominant low
constant value) is ignored, then the 2nd and 98th percentiles of the remaining
displayed values (linear interpolation between order statistics) give center
`(p2 + p98) / 2`, width `p98 - p2`; degenerate zero width becomes 1.0. This
keeps PET MIPs and high-b diffusion from clipping to white, and slice versus
MIP views report their own windows. Views larger than 1,000,000 output pixels
use a deterministic evenly spaced subsample of at most ~1,000,000 values to
bound memory/time. The response reports `source: "auto"`, `name`/`preset:
"auto"`, the series `modality`, `background_ignored`, and `sample_count`; the
result is cached per view with the loaded volume.

Images are capped on the long side at **768 px by default** (`max_size` per
call, or `--max-size N` at server startup; valid 1..=16384). Rendering is
always computed at native full resolution first, then downscaled when needed:
MIP uses max-preserving footprint pooling so small bright objects never vanish,
and slices use area-weighted averaging (anti-aliased, not point-sampled). The
reported `mm_per_pixel` matches the returned image grid. Existing `slice`/`mip`
CLI output is unaffected (its uncapped path remains byte-identical).

Region statistics are computed on a native (sorted-slice) slice in rescaled
units. Rectangle coordinates are 0-based native pixel indices `(x=column,
y=row)`; circle centers use the same pixel coordinates, `radius` is in pixels
(`radius_mm` selects a physically circular region). `area_mm2` is always the
measured pixel area `count * dx * dy`. A circle whose
extent (center ± radius in x or y) leaves the native slice or rendered image
bounds is rejected with a tool error rather than silently clipped. Standard
deviation is the population standard deviation (divide by count). Regions
selecting no pixels or exceeding slice bounds return a tool error. When
rendered-image coordinates are supplied (`plane`, `index`, `size`), the
rectangle/circle is mapped through the render's `image_mapping` onto the native
slice (supported when the render normal is the native slice axis, e.g. axial
renders of axial stacks) and the response includes the mapped native `voxel`
region; circles are also checked against the rendered image bounds.

Loaded volumes are cached in memory per `(directory, series_uid)` (including
per-view derived auto windows), so repeated render/probe/region calls avoid
re-reading and re-decoding files. The cache is revalidated against the
directory (names, sizes, modification times) on every call: changes or
removals invalidate and reload the volume instead of serving stale data.
Decoded-volume memory is bounded per volume and in total (defaults 512 MiB and
1024 MiB; configurable as above), returning a clear budget error before
decoding an overly large individual volume. When the total cache is full, the
least recently used volume is evicted to make room for a new volume instead of
failing every subsequent load. The server writes nothing to disk and makes no
network calls. It does not read or expose
PatientName, PatientID, or PatientBirthDate tags; all responses avoid them.
Every MCP error and result is sanitized so host filesystem paths at or above
`<root-dir>` (including Windows `\\?\` verbatim paths) never appear; paths under
the root are rewritten relative (rooted at `.`). MCP sessions are single stdio
clients; there is no authentication, TLS, or write tool.

## Enhanced multi-frame and multi-volume series

- Enhanced CT, MR, and PET multi-frame objects are parsed for every supported
  transfer syntax (Explicit/Implicit VR Little Endian, RLE Lossless, JPEG
  Baseline/Extended, JPEG-LS, and JPEG Lossless Process 14 / SV1).
  `SharedFunctionalGroupsSequence` `(5200,9229)`
  is parsed once and `PerFrameFunctionalGroupsSequence` `(5200,9230)` per
  frame, merging shared values first and letting per-frame values override
  them field by field. `DimensionIndexSequence` `(0020,9222)` and
  `DimensionOrganizationSequence` `(0020,9221)` describe the per-frame
  dimension indices.
- Functional group sequences read into per-frame metadata:
  - `PixelMeasuresSequence` `(0028,9110)`: `PixelSpacing`, `SliceThickness`,
    `SpacingBetweenSlices`.
  - `PlanePositionSequence` `(0020,9113)`: `ImagePositionPatient`.
  - `PlaneOrientationSequence` `(0020,9116)`: `ImageOrientationPatient`.
  - `PixelValueTransformationSequence` `(0028,9145)`: `RescaleSlope`,
    `RescaleIntercept`.
  - `FrameVOILUTSequence` `(0028,9132)`: `WindowCenter`, `WindowWidth`
    (exposed as per-frame window metadata; CLI `--window` and MCP
    preset/auto-window selection are unchanged).
  - `FrameContentSequence` `(0020,9111)` (dimension index values, stack ID,
    in-stack position, temporal position), MR echo/diffusion/frame-type
    sequences, and the corresponding top-level classic descriptors.
- Functional-group attributes are decoded using their DICOM PS3.6 VRs: for
  example `EffectiveEchoTime` `(0018,9082)`, `DiffusionBValue` `(0018,9087)`,
  and `DiffusionGradientOrientation` `(0018,9089)` are binary `FD` doubles;
  `FrameReferenceTime` is `DS`; stack/temporal/position counters are `UL`;
  acquisition/temporal identifiers are `IS`. Explicit VR is checked against
  the expected VR (legal `UN` remains accepted). Tag constants are audited
  against PS3.6, including `DimensionDescriptionLabel` `(0020,9421)` and
  `CardiacCyclePosition` `(0018,9236)`.
- Per-frame geometry, rescale, and window are used for each frame independently:
  probing, reslicing, and MIP apply the correct frame's slope/intercept and
  position. The parser exposes one `FrameMetadata` entry per frame and
  validates the `PerFrameFunctionalGroupsSequence` item count against
  `NumberOfFrames`; a mismatch is a clear parse/unsupported error.
- A series is split only when it cannot be one volume: several slices share the
  same position (slice locations within 0.01 mm are treated as the same
  position), orientations differ, or image dimensions differ (for example an
  MPR export mixing image sizes is split by `dimensions=rowsxcols`). If every
  slice has a unique position and consistent orientation, slice-varying
  attributes (`AcquisitionNumber`, `FrameReferenceTime`, etc.) never split the
  volume. When splitting is required, the coarsest distinguishing attribute
  set is chosen from non-spatial dimension index values (excluding
  slice/in-stack dimensions), orientation, frame/image
  type, echo, b-value and diffusion gradient, inversion/trigger/frame-reference
  times, acquisition/temporal/phase identifiers, and stack ID, preferring
  attributes that yield unique positions with fewer volumes (so a per-slice
  acquisition counter does not shatter multi-echo volumes). When temporal
  attributes vary per image (for example a different `TriggerTime` on every
  image, or `AcquisitionNumber` changing per pass and bed), candidates are
  ordered by position and temporal keys and the occurrence rank at each
  position identifies the pass; 2 phases x 6 slices stay 2 volumes of 6 and
  2 passes x 2 beds x 4 slices become 2 volumes of 8. The split search uses
  integer feature columns/hashing and is bounded, so hostile many-dimension
  input (800 frames x 128 dimensions) stays fast. Split UIDs are
  stable `<original-uid>#<16-hex-hash>` and each split volume carries a
  `description` of the selected distinguishing fields. Classic series that
  interleave multi-echo, diffusion, or dynamic/phase volumes at the same slice
  positions are split the same way, and classic 3-plane localizers with
  different orientations in one series split into one volume per orientation
  (with `orientation` in the description). True duplicate slices within
  0.01 mm with no distinguishing attribute are still refused, except that an
  exact duplicate (identical pixels, full 3-D ImagePositionPatient within
  0.01 mm, orientation, geometry, and acquisition/temporal identifiers such as
  InstanceNumber, AcquisitionNumber/AcquisitionTime, temporal position, trigger
  or frame-reference time) is dropped with a warning before splitting/assembly;
  differing pixels at the same position are never merged. Slices at the same
  normal projection but a different in-plane position are never treated as
  duplicates.
- Legacy multi-frame files without per-frame positions (for example
  multi-frame ultrasound or XA) are rejected/skipped with a clear
  multi-frame-without-positions unsupported reason instead of being guessed
  into a volume. Classic multi-frame files with only top-level geometry are
  likewise refused by volume assembly.
- Hostile functional group input is bounded and never panics: sequence
  nesting is capped at 64 levels, per-frame count at 65,535, functional-group
  items at 2,048 elements / 256 sequences, nested functional-group sequence
  items at 16, dimension indices at 256, and single-frame samples at
  16,777,216 (a tight per-frame limit). Decoded output is bounded by a
  configurable memory budget: default 2 GiB, set via
  `VOXEL_DECODE_MEMORY_MB` (MiB; also accepted aliases `VOXEL_MAX_DECODE_MB`,
  `VOXEL_DECODE_MEMORY_BUDGET_MB`, `VOXEL_DECODE_BUDGET_MB`,
  `VOXEL_MAX_MEMORY_MB`). The budget accounts for the declared decoded raw
  samples at 2 bytes each, per-frame metadata, dimension-value vectors, and
  string payloads such as a shared `StackID`; shared strings are
  reference-counted rather than copied per frame, so a small file with many
  frames and a long shared string stays bounded. The budget is checked before
  allocating sample/frame buffers and is also enforced as a total assembled
  volume budget across all files of a selected series (for `voxel series`,
  `slice`, `mip`, and `probe`), not only per file. The public full-image
  parser also checks the
  larger `Vec<i32>` output requirement. The library exposes
  `parse_dicom_with_memory_limit(data, bytes)` for an explicit per-call budget.
  Uncompressed PixelData is validated against its actual byte length in the
  input (without copying or allocating the pixel payload).
- Memory per decoded sample is kept low: assembled `Volume` slices store raw
  values compactly in 16 bits per sample (2 bytes, with a signed flag) instead
  of 32-bit integers. Metadata-only directory scans and `series` never decode
  pixel samples. Selected-series `slice`/`probe`/region work decodes only the
  requested frame(s): uncompressed frames are extracted directly, RLE/JPEG/
  JPEG-LS decoders support selected-frame decoding without reconstructing unrequested
  frames (for JPEG without a BOT, unrequested streams are only structurally
  scanned), and MIP decodes only the frames belonging to the selected volume.
  Corrupt/unneeded frames in an enhanced file therefore do not block another
  requested frame, and full library directory scans also assemble volumes from
  compact selected-frame loading rather than holding all decoded images in
  32-bit form simultaneously.

## Siemens mosaic images

- Classic Siemens mosaic images (commonly single-frame DTI/fMRI objects with
  `ImageType` containing `MOSAIC`) are detected from `ImageType` or the CSA /
  private `NumberOfImagesInMosaic` metadata and unpacked into one logical
  3D volume instead of being shown as a tiled 2D image.
- The Siemens CSA Image/Series Header Info `(0029,1010)`/`(0029,1020)` parser
  (CSA1 and CSA2 `SV10`) is bounds-checked and extracts
  `NumberOfImagesInMosaic`, optional `SliceNormalVector`, and slice-spacing/
  thickness fields, plus diffusion `B_value` (aliases such as `BValue`/
  `DiffusionBValue`) and `DiffusionGradientDirection` (aliases such as
  `DiffusionGradientOrientation`) when present; standard top-level
  `DiffusionBValue`/`DiffusionGradientOrientation` tags are also used.
  Private tag `(0019,100A)` supplies a fallback count. If both counts are
  present they must agree.
- DTI b-values and gradient directions are propagated from each mosaic file's
  frame metadata to the assembled volume, included in split-volume
  `description` strings, and reported in MCP `list_series`/`list_studies`
  entries as `b_value`/`diffusion_b_value` and
  `diffusion_gradient_orientation`/`diffusion_gradient`. Split volumes of any
  series are ordered deterministically by diffusion b-value, then temporal
  (trigger/frame-reference/acquisition/temporal-position/echo/inversion) keys,
  then gradient direction, instead of by filename or arbitrary directory
  order.
- Tile geometry uses `grid = ceil(sqrt(NumberOfImagesInMosaic))`, requires the
  stored rows/columns to divide evenly into square tiles, and extracts tiles
  in Siemens row-major order. Siemens writes the mosaic
  `ImagePositionPatient` at the corner of the whole stored mosaic interpreted
  as one huge slice, so the true in-plane origin of every tile is offset from
  it by `((mosaic_cols - tile_cols)/2, (mosaic_rows - tile_rows)/2)` pixels
  along the row/column directions (using `PixelSpacing[1]` for columns/row
  direction and `PixelSpacing[0]` for rows/column direction). Each tile then
  becomes a logical frame with
  `ImagePositionPatient = true_tile_origin + slice_index * slice_spacing * slice_normal`.
  A CSA `SliceNormalVector` determines the slice progression sign and must be
  aligned with the DICOM orientation normal; an inconsistent vector is refused
  rather than silently reordered. The original in-plane `PixelSpacing` and
  `ImageOrientationPatient` are preserved. Slice spacing comes from
  `SpacingBetweenSlices`, CSA spacing, `SliceThickness`, or CSA thickness, in
  that order. Unpacking adds one `Siemens mosaic image unpacked into N
  slices...` volume warning.
- A mosaic that cannot be unpacked correctly is skipped with a clear reason
  naming `Siemens mosaic` and the missing/invalid CSA or geometry field (for
  example missing `NumberOfImagesInMosaic`, a non-divisible tile grid, missing
  slice spacing, or an unsupported multi-frame stored mosaic); it is never
  silently presented as a tiled 2D image.
- When slice spacing must be assumed from `SliceThickness` because
  `SpacingBetweenSlices` and CSA slice spacing are missing, or when slice order
  must be assumed along the `ImageOrientationPatient` normal because CSA
  `SliceNormalVector` is missing, unpacking still proceeds only with an
  explicit volume warning saying which value was assumed from which fallback;
  if no spacing source exists at all the mosaic is refused.
- Limitation: the CSA `ASCCONV` / `MrPhoenixProtocol` text block is not
  interpreted, so geometry must be available from the top-level DICOM tags or
  the parsed CSA tags above; non-standard rectangular/overlapping mosaic tile
  layouts are rejected rather than guessed.

## Geometry and rendering conventions

- **Part 10 formats:** Explicit VR Little Endian
  (`1.2.840.10008.1.2.1`), Implicit VR Little Endian (`1.2.840.10008.1.2`),
  RLE Lossless (`1.2.840.10008.1.2.5`), JPEG Baseline
  (`1.2.840.10008.1.2.4.50`), JPEG Extended Sequential
  (`1.2.840.10008.1.2.4.51`), JPEG-LS Lossless
  (`1.2.840.10008.1.2.4.80`), JPEG-LS Near-Lossless
  (`1.2.840.10008.1.2.4.81`), JPEG Lossless Non-Hierarchical Process 14
  (`1.2.840.10008.1.2.4.57`), and JPEG Lossless Non-Hierarchical, First-Order
  Prediction / Selection Value 1 (`1.2.840.10008.1.2.4.70`). Any other
  transfer syntax is rejected with an error naming the UID (and reported in
  `skipped` when scanning a directory).
- **VR validation:** Explicit VR expectations are audited against DICOM
  PS3.6 (for example `SeriesInstanceUID` is `UI`, not `LO`; see
  `docs/decisions.md` D17 for the full tag/VR table). Synthetic test fixtures
  write standard VRs. Known tags written with legal VR `UN` are decoded
  according to the tag, and zero-length optional values (`InstanceNumber`,
  `SliceThickness`, `SpacingBetweenSlices`, `RescaleSlope`/`RescaleIntercept`)
  mean absent. Unknown tags with any valid standard VR are skipped.
- **Optional/display metadata tolerance:** values not needed for pixels or
  geometry are never allowed to reject a whole series. Multi-valued
  `WindowCenter`/`WindowWidth` (VM 1-n, common in CT colonography, NLST and
  Philips CT) use the first pair (both top-level and per-frame functional
  groups). Malformed optional display, grouping, or hint values (for example a
  bad `WindowCenter` in a GE PET, malformed echo/temporal/trigger/acquisition
  descriptors, `InstanceNumber`, `SeriesDescription`, or slice-spacing hints)
  are ignored and reported as deduplicated volume warnings; required pixel and
  geometry values (UIDs, Modality, Rows/Columns, PixelSpacing, positions,
  orientation, bit layout, photometric interpretation, rescale, PixelData)
  remain strict parse errors.
- **Sequences:** Explicit VR sequences with defined and undefined length,
  nested sequences, and defined/undefined-length items are validated and
  skipped. Implicit VR undefined-length sequences are validated; defined-length
  unknown Implicit VR elements are skipped opaquely. Legal private `UN`
  elements with undefined length are parsed/validated as Implicit VR Little
  Endian sequences.
- **Pixels:** grayscale single-sample (`SamplesPerPixel == 1`), `BitsAllocated`
  8 or 16, `BitsStored <= BitsAllocated`, `HighBit == BitsStored - 1`,
  unsigned and signed (`PixelRepresentation` 0/1), per-slice rescale
  slope/intercept. `PhotometricInterpretation` `MONOCHROME1` is displayed
  inverted after windowing; `MONOCHROME2` (and absent/empty) is normal.
  `PALETTE COLOR`, RGB/YBR and other photometric values are rejected with a
  clear unsupported reason, as are images containing a Modality LUT Sequence
  (we do not silently report un-LUTed values). RLE follows MSB-first 16-bit
  segment order and PackBits.
- **JPEG Lossless:** ITU-T T.81 lossless Huffman (SOF3) only, written in-house.
  Supported: single component, precision 2-16 bits, predictors 1-7, point
  transform, restart intervals aligned to whole MCU rows with predictor reset
  and RST0..RST7 cycling, `0xFF00` byte stuffing, category-16 differences with
  no extra bits and modulo-2^16 reconstruction, multi-frame bitstreams,
  frames split across fragments, and encapsulated Pixel Data with or without a
  Basic Offset Table. Decoded stream samples are then masked/sign-extended
  according to DICOM `BitsStored`/`HighBit`/`PixelRepresentation` (including
  real-world P=16 codestreams carrying 12-bit stored samples); when the
  codestream precision is above `BitsStored`, values are kept at codestream
  precision rather than silently masked. Colour or
  multi-component frames are rejected/skipped with a clear reason; baseline
  DCT, arithmetic, hierarchical, and other JPEG processes are rejected by the
  lossless syntax decoder.
- **JPEG Baseline and Extended Sequential DCT:** `.50` baseline (SOF0, 8-bit)
  and `.51` extended sequential (SOF1, 8- or 12-bit), Huffman-coded sequential
  DCT, written in-house with no libjpeg dependency. Supported: single
  component with 1x1 sampling, DQT (8- or 16-bit values) and DC/AC DHT tables,
  restart intervals (DRI) with DC predictor reset and RST0..RST7 cycling,
  non-multiple-of-8 dimensions cropped from 8x8 MCUs, multi-frame bitstreams,
  frames split across arbitrary fragments, and encapsulated Pixel Data with or
  without a Basic Offset Table. The IDCT uses the same fixed-point constants
  and descaling as libjpeg's accurate ISLOW implementation; synthetic tests
  compare it with a direct floating-point IDCT within ±1, and development
  cross-checks against Pillow/libjpeg 8-bit streams matched pixel-for-pixel.
  Decoded samples are masked/sign-extended per DICOM
  `BitsStored`/`HighBit`/`PixelRepresentation`. Colour/multi-component,
  subsampled, progressive, arithmetic, hierarchical/differential, and other
  non-sequential Huffman processes are rejected with clear reasons.
- **JPEG-LS:** ITU-T T.87 LOCO-I lossless (`.80`) and near-lossless (`.81`),
  written in-house. Supported: single-component grayscale, precision 2-16
  bits, MED prediction / regular mode, run mode with `RUNindex` and run
  interruption coding, adaptive Golomb-Rice coding with the T.87 `limit`/`qbpp`
  parameters, `0xFF` 7-bit bitstream escaping, SOS NEAR parameter (`.80`
  requires NEAR=0; `.81` reconstructs near-lossless values), LSE type-1 coding
  parameter overrides (zero fields use T.87 defaults), non-default MAXVAL
  reduced modulo MAXVAL+1 as specified by T.87, multi-frame bitstreams,
  frames split across fragments, and encapsulated Pixel Data with or without a
  Basic Offset Table. Development cross-checks against ffmpeg's JPEG-LS
  encoder/decoder for 8-bit and 16-bit, lossless and near-lossless (NEAR=1,2)
  streams matched exactly. Colour/multi-component, subsampling, interleaving,
  mapping/palette LSE types, point transform, DNL zero-height frames, and
  nonzero DRI restart intervals are rejected with clear reasons. As with JPEG
  Lossless, codestream precision above `BitsStored` preserves the codestream
  values instead of masking them.
- **Lossy compression labelling:** images using JPEG Baseline (`.50`), JPEG
  Extended Sequential (`.51`), or JPEG-LS Near-Lossless (`.81`) add a volume
  warning such as
  `image data was lossy compressed (JPEG Baseline transfer syntax 1.2.840.10008.1.2.4.50); reconstructed pixel values are approximate`.
  The same warning is emitted when `(0028,2110) LossyImageCompression` is `01`
  even under a lossless syntax; `00` adds no lossy warning and other values
  are parse errors. Volume warnings flow into `voxel series` JSON, CLI
  `slice`/`mip` stderr, and MCP render metadata `warnings`.
- **Ordering:** slices are sorted by their projection onto the slice normal
  (`cross(row_dir, col_dir)`), never by filename or `InstanceNumber`. The
  ordering normal is oriented toward the positive direction of the patient
  axis closest to the slice axis (superior +Z for axial stacks, +Y for
  coronal stacks, +X for sagittal stacks; oblique stacks follow the assigned
  patient axis). Duplicate slices and real in-plane drift (gantry tilt /
  sheared stack) are supported when all slice origins fit a single linear
  in-plane drift versus true slice-normal position. The drift tolerance is
  proportional to pixel size and coordinate rounding (3% of the smaller pixel
  spacing with a 0.01 mm rounding allowance), so rounded valid oblique/GE
  stacks assemble. Irregular offsets that no single shear explains are
  refused with a clear gantry-tilt/shear error. Inconsistent geometry,
  spacing, orientation, or modality are refused unless the
  series can be split into valid dimension/orientation/distinguishing-attribute
  volumes
  (a classic 3-plane localizer splits by orientation instead of being
  refused as a mixed-orientation series). Slice positions within 0.01 mm are
  treated as the same position for duplicate detection and splitting; true
  duplicates with no distinguishing attribute are refused, except exact
  duplicates (identical pixels, full 3-D position, orientation, geometry, and
  acquisition/temporal identifiers) which are dropped with a warning. Differing
  pixels at one position are never merged. Enhanced
  multi-frame objects with per-frame/shared
  functional groups are rejected with an explicit multi-frame-not-supported
  reason rather than “missing PixelSpacing”.
- **Gaps:** the nominal slice spacing uses `SpacingBetweenSlices` when
  consistent with the actual slice positions, otherwise the typical (median)
  actual gap. Invalid non-positive `SliceThickness`/`SpacingBetweenSlices`
  hints, and hints that conflict across slices, are ignored with a warning.
  Missing slices and non-uniform spacing are
  warned about with aggregated summary warnings for multiple gaps. Real slice
  positions are preserved for probing and interpolation; the missing gap is
  not collapsed. `slice`/`mip` print volume warnings to stderr, and MCP render
  metadata includes them in `warnings`.
- **Tilt warnings:** compute the maximum angle between the three volume axes
  and their assigned patient axes. If that maximum exceeds 0.5 degrees (with a
  small `1e-6` degree tolerance), append a warning containing the angle to
  three decimal places, for example:
  `volume is tilted 2.000 degrees from the patient axes (maximum axis
  deviation exceeds the 0.5 degree threshold)`. A linear in-plane slice-origin
  drift (gantry tilt) additionally adds a warning with the signed angle and
  its magnitude to three decimal places, for example
  `gantry tilt 22.000 degrees (magnitude 22.000 degrees): slice origins drift
  in-plane at 0.400 mm per mm along the slice normal; axial slices remain
  acquired pixels, coronal/sagittal/MIP views are shear-corrected by in-plane
  interpolation`. Both `series` and MCP render metadata include these
  warnings; CLI `slice`/`mip` write them to stderr.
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
  - **Native axial (acquired) slices** stay untouched: no shear resampling or
    data masking is applied, so their pixels are the acquired pixels (same as
    an unsheared volume).
  - **Gantry-tilted coronal, sagittal, and MIP views** are corrected by
    resampling each slice in-plane (bilinear interpolation) in a virtual
    unsheared volume grid, using the actual per-slice in-plane drift and true
    slice-normal positions (so variable slice spacing combined with tilt stays
    at true positions). Output extents cover the union of shifted acquired
    footprints so no data is cropped. Points outside every acquired slice's
    in-plane footprint are shown as background `0` and are never treated as
    data (MIP maxima skip invalid samples instead of clamping/using
    background). For planes whose normal is the in-plane drift axis, the
  coronal/sagittal slice index range is the virtual grid extent covering the
    whole sheared footprint (not the smaller native row/column count), and
    slices sample virtual plane centers aligned with the corrected grid;
    canonical ordering and screen orientation rules stay as documented.
    Native axial slice indices remain the sorted acquired slices.
  - `probe` values and ROI statistics always use the untouched acquired native
  slices; `probe.patient_mm` and oblique/native-slice mappings include the
  true per-slice origin drift. Non-tilted volumes take the original
  rendering path and remain byte-identical, verified by pin tests.
- Optional `crop` (pixel rectangle in the uncropped rendered image) and `zoom`
  (positive magnification factor; output pixel spacing is reduced accordingly,
  still capped by `max_size`) crop/zoom the returned PNG; `image_mapping` and
  `mm_per_pixel` describe the cropped/zoomed grid so image-coordinate probe and
  region calls can refer to it (pass the same `crop`/`zoom` and render `size`).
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
- **Other transfer syntaxes:** JPEG 2000, Deflated Explicit VR Little Endian
  (`1.2.840.10008.1.2.1.99`), Big Endian, and other compressed syntaxes remain
  unsupported. Deflated Explicit VR was left out because no DEFLATE/zlib crate
  is among the permitted dependencies and no new crates may be added; a
  hand-written inflater was out of scope, so it is rejected with the usual
  unsupported-transfer-syntax reason. JPEG DCT arithmetic/progressive/
  hierarchical/differential modes, multi-scan/multi-component streams, and
  DNL-defined zero-height frames are not supported; JPEG-LS restart intervals
  (nonzero DRI), mapping/palette LSE tables, line/sample interleaving, point
  transform, and DNL zero-height frames are not supported. In directory scans
  unsupported files are reported as skipped file entries with a reason naming
  the transfer syntax; a skipped file's `SeriesInstanceUID` is recovered for
  selection-error reporting when its dataset uses Explicit VR Little Endian
  (the norm for compressed syntaxes), but Big Endian and Deflated datasets are
  not UID-scanned.
- **Pixel formats:** no color/multi-sample data, no ultrasound, no 1-bit or
  32-bit pixels, no 32-bit float pixels. `MONOCHROME1` and `MONOCHROME2` are
  supported; `PALETTE COLOR`, RGB/YBR and other photometric values are refused
  with a clear reason. Modality LUT Sequence is refused (not silently ignored);
  pixel padding values, VOI LUT data (the FrameVOILUT window center/width is
  read as metadata only), and presentation LUTs are not implemented. All JPEG
  decoders support only single-component grayscale streams; colour or
  multi-component streams are skipped with a clear reason. Lossy JPEG/
  JPEG-LS decoded values are approximations and must not be treated as
  quantitative measurements; no lossy-compression method/ratio metadata is
  surfaced beyond the warning.
- **Multi-frame:** enhanced multi-frame CT/MR/PET objects with shared and
  per-frame functional groups are assembled frame-by-frame and split into
  separate selectable volumes when their dimensions/geometry differ; legacy
  multi-frame objects without per-frame positions (ultrasound/XA) are skipped
  with a clear reason, and classic multi-frame files with only top-level
  geometry are refused by volume assembly. The parser exposes at most 65,535
  frames, at most 16,777,216 samples per individual frame, and a
  configurable total decoded-memory budget (default 2 GiB at 2 bytes per
  compact raw sample plus per-frame metadata and metadata string payloads; see
  the limits above). The same budget bounds the total assembled volume across
  all files in a CLI `series`/`slice`/`mip`/`probe` selection. A file or
  volume whose required memory exceeds the configured budget is rejected with
  a clear budget/limit error before allocation; increase
  `VOXEL_DECODE_MEMORY_MB` if a legitimate very large study needs more.
- **DICOM structure:** `DICOMDIR` is not interpreted (it is reported as a
  skipped file), CLI directory scans and selected-series loading are
  non-recursive (subdirectories are reported as skipped file entries for CLI
  `series`); MCP discovery (`list_studies` and `list_series` with
  `recursive=true`) traverses subdirectories without following links, but
  selecting a series still requires the `directory` containing its files.
  There are no network services, no grouping across patients, no deflated data
  sets, no private-tag dictionaries, and no support for Implicit VR sequences
  with defined length that require
  dictionary-based interpretation (they are skipped opaquely, which is
  sufficient for the tags needed here). Structured reports, colour secondary
  captures, and other non-grayscale-image objects are skipped and reported,
  not converted. Files larger than 512 MiB are skipped before reading their
  payload; the preamble is always checked first so non-DICOM stray files are
  rejected after only the first 132 bytes. Free-text study/series descriptions
  are not exposed by MCP callers unless the server is started with
  `--show-free-text` (and are still identifier-redacted).
- **Geometry:** any orthonormal orientation is supported for `slice`/`mip`,
  including small tilts, fully oblique volumes, and sagittal/coronal
  acquisitions. Reslicing stays along the volume's own axes; it does not
  perform a patient-space rotation interpolation to produce a plane strictly
  between volume axes. Near 45-degree axis-assignment ties use the documented
  lexicographic rule. A gantry-tilted stack encoded as linear in-plane drift
  of slice origins with consistent orientation is supported (warned with tilt
  angle, with corrected coronal/sagittal/MIP views); irregular offsets that no
  single shear explains are refused, not corrected. Duplicate slices
  (within 0.01 mm, with no distinguishing attribute) are refused, not
  resolved, unless they have identical pixels and position (dropped with a
  warning); differing pixels at the same position are never merged. Slices
  with temporal/dimension differences split into separate volumes, and
  different image sizes split by dimensions. In directory scans these
  series-level refusals
  appear in `skipped` with the UID and reason, and selecting that UID fails
  with the same reason. Missing slices are warned about and interpolated
  across, not reconstructed; a uniformly sparse or single-slice stack cannot
  reveal missing slices without a spacing hint, and missing leading or
  trailing slices outside the present slice positions are not detectable.
  Slice thickness/overlap, irregular acquisition gaps beyond the
  nominal-spacing heuristic, and slice-to-slice motion are not modeled.
  Siemens mosaic support is limited to standard single-frame row-major square
  tile mosaics with a usable `NumberOfImagesInMosaic` and slice spacing from
  top-level DICOM/CSA tags; CSA `ASCCONV` geometry, rectangular/overlapping
  custom layouts, and ambiguous stored multi-frame mosaics are skipped with a
  clear reason rather than guessed.
- **Rendering:** no GPU, no patient-space oblique/curved reformatting, no volume
  rendering, no alternative interpolation kernels (clamped trilinear for
  native rendering, bilinear in-plane interpolation for gantry-shear
  correction; MCP downscaling adds area-weighted slice averaging and
  max-preserving MIP pooling), no window presets in the CLI (MCP has named
  presets and auto windowing), and no annotation/scale overlays. Gantry-tilt
  correction models a single linear shear of slice origins with consistent
  orientation; it is not a general non-affine motion correction, and pixels
  outside acquired slice footprints are background rather than extrapolated
  data. Native axial slices are never shear-resampled. Shear-corrected
  screen-to-voxel fallback mapping requires the per-slice drift formula
  documented in the MCP mapping section; `voxel_affine_exact` is false there.
- **Robustness scope:** malformed inputs are bounds-checked and tests include
  every-prefix truncation, random bytes, deep nesting, oversized declarations,
  malformed RLE/JPEG/JPEG-LS, bad JPEG Huffman tables and DQT/DHT/LSE/SOS
  segments, truncated JPEG/JPEG-LS scans, JPEG/JPEG-LS vs DICOM dimension
  mismatches, extreme dimensions, hostile/mismatched functional-group
  sequences, and enhanced-file prefix truncation. The existing per-frame,
  fragment-count, and configured decode-memory limits apply to the new
  compressed syntaxes too. There has been no exhaustive
  fuzzing campaign, formal verification, sanitizer run, 32-bit-platform test,
  or benchmark across many machines. Memory limits are fixed caps, not
  streaming; the release timings above are from one synthetic series and a
  shared host, not a general performance guarantee.

## Licence

Licensed under either of

- MIT license (`LICENSE-MIT`)
- Apache License, Version 2.0 (`LICENSE-APACHE`)

at your option (`MIT OR Apache-2.0`).
