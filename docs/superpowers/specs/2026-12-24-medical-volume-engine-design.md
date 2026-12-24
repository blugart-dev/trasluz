# Medical Volume Engine (voxel) — Design

## Intent

Build a small, dependable Rust medical-volume engine that reads Part 10 DICOM
image series from disk, assembles them with physically faithful geometry,
renders canonical reslices/MIPs as deterministic grayscale PNGs, and exposes
the same capabilities through a library crate and the exact `voxel` CLI
contract. The value is engineering quality: correct geometry, clear refusal of
unrepresentable data, and no panics on malformed input.

## Goals

- Parse Explicit VR Little Endian, Implicit VR Little Endian, and RLE Lossless
  Part 10 files, including defined/undefined-length sequences and encapsulated
  RLE Pixel Data.
- Assemble series by SeriesInstanceUID, ordered geometrically along the slice
  normal, with per-slice rescale, signed/unsigned samples, duplicate/tilt
  refusal, and missing-slice warnings that preserve real slice positions.
- Render axial/coronal/sagittal slices and MIPs at square output pixels sized
  to the smallest spacing, with radiological orientation and physical aspect.
- Implement the exact CLI, JSON shapes, deterministic 8-bit grayscale PNG,
  non-zero error exits with stderr diagnostics.
- Ship synthetic, generated tests, README, not-a-medical-device notice, and
  MIT OR Apache-2.0 licensing.

## Non-goals / anti-goals

- Not a medical device; not for diagnosis or treatment.
- No network, GPU, DICOM networking, DICOMDIR handling, color/ultrasound,
  compressed syntaxes other than RLE, enhanced multi-frame functional groups,
  or oblique/non-axial reslicing in v1.
- Never silently drop duplicates, ignore tilt, compress a missing-slice gap,
  reorder by filename/InstanceNumber, panic, or produce non-deterministic PNGs.

## Constraints

- Rust edition 2024, offline builds, only `png`, `serde`, `serde_json`.
- No DICOM or imaging crates; parser/geometry/RLE are local code.
- No git commands. Headless: decisions are made and recorded in
  `docs/decisions.md`.
- Tests generate only synthetic DICOM data.

## Approaches Considered

1. **Native-index 2D slicing** (fast, simple): assume standard axial IOP and
   slice each native array directly, flipping rows/columns for known
   orientation flags. Rejected because it quietly misrenders flips/swaps and
   makes non-uniform slice positions hard to preserve.
2. **Resample the whole volume to an isotropic canonical grid at load time**:
   simple rendering, but expensive, loses native probe precision, and makes
   missing-slice gaps ambiguous.
3. **Patient-space sampling from native slices (chosen)**: keep raw native
   samples and real slice positions; validate orientation, tilt, duplicates
   and gaps at assembly; render output pixels by mapping canonical patient
   coordinates through inverse geometry with clamped trilinear sampling.
   Slightly more math, but one consistent geometry model for orientation,
   aspect ratio, gaps, reslicing, MIP, and probe. MIP loops over native depth
   planes and takes the max of rescaled samples.

## Design Summary

- **Parser**: strict 128-byte preamble + `DICM`; group 0002 explicit; dispatch
  on TransferSyntaxUID; structural sequence skipping with depth cap 64;
  bounds-checked cursor; RLE fragments + Basic Offset Table decoding with
  bounded allocations; typed errors.
- **Volume**: require consistent orientation/spacing/dimensions/modality;
  reject duplicates and in-plane drift (gantry tilt); orient axial normal
  superiorly and sort ascending; detect gaps against nominal z spacing and
  warn while keeping actual z positions; store per-slice raw `i32` pixels and
  slope/intercept.
- **Render**: output spacing `s = min(z,y,x)`; grids cover voxel-footprint
  extents with dimensions `ceil(extent/s)`; canonical screen axes (axial:
  right-on-left, anterior-up; coronal: right-on-left, superior-up; sagittal:
  anterior-on-left, superior-up); clamped trilinear sampling; window/level;
  deterministic 8-bit grayscale PNG.
- **CLI**: thin, strict argument parser; exact JSON shapes; errors to stderr
  with non-zero exit.

Detailed rules, tolerances, and trade-offs are in `docs/decisions.md`.

## What Is Left to the Builder

Everything in implementation: module structure, exact public signatures,
test fixtures and synthetic DICOM builders, pixel/RLE edge handling, and
rendering tests. The implementation plan is
`docs/superpowers/plans/2026-12-24-medical-volume-engine-plan.md`.
