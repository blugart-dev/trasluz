# MCP server (AI agents)

`trasluz mcp <root-dir> [--max-size N] [--max-volume-mb N] [--max-cache-mb N] [--show-free-text]`
runs a headless, read-only Model Context Protocol server over stdio using
newline-delimited JSON-RPC 2.0. It uses `serde_json` only, no network, and no
extra crates. `TRASLUZ_MCP_MAX_VOLUME_MB` and `TRASLUZ_MCP_MAX_CACHE_MB` set budget
defaults.

Supported methods: `initialize` (versions `2025-11-25`, `2025-06-18`,
`2025-03-26`, `2024-11-05`), `notifications/initialized`, `ping`, `tools/list`,
and `tools/call`. Protocol and tool errors are returned without terminating the
server.

## Privacy and directory handling

Default MCP responses emit **no string taken from DICOM file contents or the
file system**, except an allow-list: valid DICOM UIDs, valid DICOM modality
codes, and fixed enumerated/numeric attributes (dimensions, spacing, b-values,
diffusion gradient components, allow-listed standard BodyPartExamined terms
such as `CSPINE`, `LSPINE`, `TSPINE`, `HEADNECK`, `BRAIN`, `CHEST`, `HEART`,
`LIVER`, `SPINE`, `KNEE`, and the rest of the standard list; window/preset/
source names, planes, shapes, patient directions, fixed formulas, and numeric
values). Specifically:

- Study, series, and split `description` fields are omitted by default.
- A UID is emitted as-is only when it has DICOM UID syntax (non-empty digits
  and dots, at most 64 characters); a modality is emitted as-is only when it is
  a known DICOM modality code. Otherwise a stable per-run hash-based
  replacement is emitted: UID replacements use valid numeric UID syntax and
  modality replacements use a known modality code form. Every tool accepts the
  UID replacements as `series_uid` (including for skipped-series selection
  errors); replacements are stable for the server run.
- File names are omitted from skipped entries, warnings, and errors.
- Folder names and host paths never appear in default responses, including
  errors, warnings, and skipped entries.
- Skipped entries in default mode carry a fixed safe reason category (and UID
  when applicable, sanitized by the same rule), not the raw parser message.
- The parser does not expose PatientName, PatientID, PatientBirthDate, or
  AccessionNumber as response fields or identifiers; they are not emitted even
  when the flag below is on.
- Images can still contain burned-in pixel text (see warning below).

Folders are identified by opaque ids of the form `dir-<16 hex>`: a salted hash
of the root-relative folder path (including the root) using a random
per-server-run salt. Ids are stable within one server run, change on the next run (so a
guessed folder name cannot be confirmed), and are not portable across runs. The
default `directory` fields in `list_series`/`list_studies` responses are these
ids, and **every tool accepts them as `directory`**. Explicit relative paths
provided by the caller are also accepted. Path confinement is enforced on
every use, including cached ids: absolute paths, `..`, NUL bytes, and symbolic
links/reparse points (including a junction created at a cached folder path
after it was listed) are rejected; resolution must stay under `<root-dir>`.

Recursive discovery (`list_series` with `recursive=true`, and `list_studies`
which is recursive by default) groups and assembles series **per folder**.
Each listing entry therefore corresponds to one folder whose `directory` id
opens with the same slice count it announced; a series split across folders is
reported as separate per-folder entries instead of an unopenable combined
count. Such a per-folder partial volume carries a warning that the series is
split across multiple folders (also included in render metadata and in
probe/region/extrema/line results when warnings are non-empty). Images of two
people in one folder are never one volume: the series is skipped, with its
reason. When it is not certain that they are of one person, study and point of
reference, the warning is there also without `detail`. Truncated,
malformed, or unreadable files only affect assembly of series in their own
folder, so a bad file in one folder never hides the same series in another
folder that opens cleanly. Discovery does not follow links; `list_series` is
flat by default.

> **Privacy warning — what the agent sees goes to the model provider.**
> Returned images are renderings of DICOM pixels and **may contain burned-in
> patient text, names, dates, or other identifiers**. Results go to the model
> provider; use only public studies or studies properly de-identified for that
> provider's policies (including burned-in text), unless the model runs locally
> on a trusted machine.
>
> **`--show-free-text` disables the default allow-list filter** (aliases:
> `--expose-free-text`, `--allow-free-text`, `--include-free-text`,
> `--free-text`, `--show-real-text`, `--show-private-text`, `--show-paths`).
> It exposes real DICOM descriptions, split descriptions, file names, folder
> paths, raw UIDs/modality values, and raw skipped/error/warning details as-is,
> **with no name/identifier rewriting or redaction**. Descriptions, paths, file
> names, invalid UID/modality values, and malformed field details may contain
> patient identifiers or other sensitive text. Only enable it when returning
> such text is permitted.

## Tools

All tools accept optional `directory` (opaque folder id or explicit relative
path, default `.`). Selected-series tools (`slice`/`mip`/`probe`/render/probe/
region/extrema/line/PET volume) load the folder they are given (flat). Scanning checks the
132-byte Part 10 preamble first and bounds files at 512 MiB before reading the
rest.

| Tool | Arguments | Result |
|---|---|---|
| `list_series` | `directory?`, `recursive?`, `limit?`/`page_size?`, `offset?`/`page?`, `detail?` | Compact JSON `{directory, series:[...], total, offset, limit, has_more, next_offset, skipped_count}`. Series entries include `uid,directory,modality,rows,cols,slices,spacing_mm,warnings`, allow-listed `body_part`, `study_uid`, `b_value`/`diffusion_b_value`, `diffusion_gradient_orientation`/`diffusion_gradient`; descriptions are omitted unless `--show-free-text`. `detail=true` adds `skipped`. Metadata only; never decodes pixels |
| `list_studies` | `directory?`, `recursive?` (default true), `limit?` (default 50), `offset?`/`page?`, `page_size?`, `detail?` | Paginated JSON grouped by `study_uid` with allow-listed `body_part` and `series` entries carrying `uid`, `directory`, `modality`, dimensions/spacing, b-value/gradient. Descriptions are omitted unless `--show-free-text`; default skips from the same safe policy. `detail=true` adds warnings and skipped entries |
| `doctor` | `directory?` (folder or relative `.zip` path/opaque directory id, default `.`), `lang?` (`en` default, or `es`, `fr`, `de`, `pt`, `it`), `include_thumbnails?`, `include_html?` (both `false` by default) | Same check and JSON schema as `trasluz doctor`, without previews unless `include_thumbnails`. With `include_html`, also `html_report` (the self-contained HTML string, over 30,000 characters). Decodes every image. If the input cannot be checked, the error says why, in English and without paths. Uses the same privacy allow-list and never emits patient identity values |
| `render_slice` | `directory?`, `series_uid`, `plane` (`axial`/`coronal`/`sagittal`), `index`, `window?`, `max_size?`, `crop?`, `zoom?`, `detail?` | Grayscale or RGB PNG `image` content plus compact JSON text (`detail=true` for verbose mapping/formulas). Color renders set `color=true`, `measurable=false`, `photometric_interpretation`, and `geometry_available`; geometry-less color series are viewable slice by slice on the axial plane only |
| `render_mip` | `directory?`, `series_uid`, `plane`, `window?`, `max_size?`, `crop?`, `zoom?`, `detail?` | Grayscale PNG `image` content plus compact JSON text (`index` is `null`); refused for color images as a gray-only operation |
| `probe_voxel` | `directory?`, `series_uid`, native `x`,`y`,`z` **or** rendered-image `x`/`y` (or `column`/`row`) with render reference (`plane`,`index`,`size`, optional `max_size`/`crop`/`zoom`), `detail?` | JSON `{value, patient_mm, voxel:{x,y,z}, voxel_xyz:[x,y,z]}` in rescaled units/LPS mm (plus `warnings` when non-empty); image coordinates map through render geometry to nearest native voxel. Color probes return RGB channel arrays (`channels`, aliases, and `value`) and report `patient_mm` only when geometry exists |
| `region_statistics` | `directory?`, `series_uid`, native `slice` **or** rendered-image `plane`,`index`,`size`, `shape` (`rectangle`/`circle`), rectangle `x,y,width,height` (or `x0,y0,x1,y1`), circle `center_x,center_y` + `radius` or `radius_mm`, `detail?` | JSON with `min`, `max`, `mean`, population `standard_deviation`/`std_dev`, `count`, `area_mm2`, `pixel_spacing_mm`, mapped `voxel` region (plus `warnings` when non-empty). Circles leaving slice/image bounds are rejected, never clipped |
| `volume_extrema` | `directory?`, `series_uid`, optional `box` (`{x0,y0,z0,x1,y1,z1}` exclusive, `{x,y,z,width,height,depth}`, array, or comma string), `detail?` | JSON `{min:{value,voxel,patient_mm}, max:{...}, count, box}` (plus `warnings` when non-empty) |
| `line_profile` | `directory?`, `series_uid`, `start`/`end` (voxel `{x,y,z}`, `[x,y,z]`, `{patient_mm:[...]}`, or string) or `start_mm`/`end_mm`, optional `step_mm?` or `samples?`, `detail?` | JSON with endpoints, `length_mm`, `step_mm`, and `samples:[{distance_mm, patient_mm, voxel, value}]` sampled in patient millimetres (plus `warnings` when non-empty). Out-of-volume points on any axis are rejected, not clamped |
| `pet_volume` | `directory?`, `series_uid`, `x`,`y`,`z` (voxel, as in `probe_voxel`) **or** `center_mm` (`[x,y,z]`, LPS), `radius_mm`, `threshold_percent?` or `threshold_suv?`, `detail?` | The JSON of [`trasluz pet-volume`](cli.md#trasluz-pet-volume-), always with `warnings`: the numbers of the viewer for a ball of a PET. The error says why there are none. The first call for a folder checks all of it, with the folders inside it; the check is kept until a file changes. If those have more slices of the series it is refused, as the other tools do not see them |

`region_statistics`, `volume_extrema`, and `line_profile` are gray-only and
refuse color series with a clear reason. `list_series`/`list_studies` entries
for color series include `color`, `photometric_interpretation`,
`measurable:false`, `geometry_available`, and the burned-in-text warning;
geometry-less color series report `spacing_mm:[0,0,0]` rather than invented
physical spacing.

Render JSON text (compact by default) includes `plane`, `index`, `width`,
`height`, `size`, `mm_per_pixel`, `window` (`center`, `width`, `source` =
`explicit`/`preset`/`modality_default`/`auto`, plus `name`/`preset`/`modality`
as applicable), `screen_edges` with patient direction and DICOM code, volume
`warnings`, and `image_mapping` (`column_axis`/`row_axis`/`normal_axis`,
directions, `origin_voxel`, voxel/axis/patient steps, `origin_patient_mm`,
`pixel_axis_spacing_mm`, `voxel_affine_exact`, `normal_projection`,
`fixed_normal_voxel_index`). `detail=true` adds `slice_positions_mm`,
`pixel_center_convention`, formulas, screen edge codes, patient directions,
and (for tilted volumes) `slice_origins_mm`; gantry-tilted mapping also reports
`gantry_tilt_deg`, `shear_slope_mm_per_mm`, `shear_corrected`,
`slice_drift_mm`, and `background_outside_data`. For image pixel `(col,row)`
(integer coordinates are pixel centers): `voxel = origin_voxel +
col*column_step_voxel + row*row_step_voxel` when `voxel_affine_exact`; otherwise
use `origin_axis_mm`, axis steps, and `slice_positions_mm` (for shear-corrected
views, apply each slice's `slice_drift_mm` as documented in the formula fields).
Optional `crop` and `zoom` describe the returned grid in `image_mapping` and
`mm_per_pixel`.

Window presets are CT Hounsfield presets (case-insensitive; `soft_tissue`/
`soft tissue` accepted): `lung` -600/1500, `soft-tissue` 40/400, `bone`
400/1800, `brain` 40/80. They are rejected for non-CT modalities; explicit
`C,W` works for every modality. With no window, CT defaults to `soft-tissue`
(`modality_default`); non-CT derives an `auto` window from the displayed
values of the requested view, ignoring a dominant repeated background cluster,
using the 2nd/98th percentiles with linear interpolation (degenerate width
becomes 1.0; large views use a deterministic subsample capped near 1,000,000
values). Auto windows are cached per view.

Images are capped at **768 px by default** (`max_size` or `--max-size`,
1..=16384). Rendering computes full native resolution then downsamples: MIP
uses max-preserving footprint pooling, slices use area-weighted averaging. The
reported `mm_per_pixel` matches the returned grid. CLI rendering is unaffected
and byte-pinned.

Region statistics operate on a native sorted slice in rescaled units; rectangle
coordinates are 0-based native pixel indices, `radius` is pixels, `radius_mm`
is physical, `area_mm2` is measured pixel area `count*dx*dy`, and standard
deviation is population SD. Image-coordinate regions map through
`image_mapping` when the render normal is the native slice axis (for example
axial renders of axial stacks); circles outside bounds are rejected.

Loaded volumes are cached per `(directory, series_uid)` (including per-view
auto windows) and revalidated against directory names, sizes, and modification
times on every call. Decoded-volume and total-cache memory budgets default to
512 MiB and 1024 MiB (`--max-volume-mb`, `--max-cache-mb`, and environment
aliases); exceeding a budget returns a clear error before decoding, and the
least-recently-used volume is evicted when the cache is full. The server writes
nothing to disk, makes no network calls, and serves a single stdio client with
no authentication/TLS. It has no write tool.
