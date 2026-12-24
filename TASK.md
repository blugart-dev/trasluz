Build a small medical-volume engine in Rust from scratch, in this folder. The point is engineering quality. You run headless: nobody can answer, so decide, and record decisions in docs/decisions.md. Use your superpowers skills (spec, plan, test-first); do not wait for approvals. Do not run git. Dependencies already fetched: png, serde, serde_json (build with --offline; add no other crates). No DICOM or imaging crates: the parser and geometry are ours.

v1 scope:
- Library crate + binary `voxel`.
- DICOM Part 10 parser: explicit and implicit VR little endian, sequences with defined and undefined length, RLE Lossless. Any other transfer syntax: clear error. Never panic on malformed, truncated or hostile input.
- Volume assembly: group by SeriesInstanceUID, order by position along the slice normal (not by filename or InstanceNumber), rescale slope/intercept, signed/unsigned pixels, detect duplicate or missing slices and gantry tilt (refuse or report, never silently distort).
- Rendering on CPU: axial/coronal/sagittal reslices with correct physical aspect and orientation, window/level, MIP. Deterministic PNG.
- CLI (exact contract):
  voxel series <dir>            -> JSON {"series":[{"uid","modality","rows","cols","slices","spacing_mm":[z,y,x],"warnings":[]}]}
  voxel slice <dir> --series UID --plane axial|coronal|sagittal --index N --window C,W --out f.png
  voxel mip <dir> --series UID --plane P --window C,W --out f.png
  voxel probe <dir> --series UID --voxel x,y,z -> JSON {"value": <rescaled>, "patient_mm":[x,y,z]}
  Axial index 0 is the most inferior slice; images use radiological convention (patient right on screen left, anterior or superior up). PNG is 8-bit grayscale, resampled so pixels are square at the smallest spacing. Errors: non-zero exit, message on stderr.
- README with a clear "not a medical device" notice, licence MIT OR Apache-2.0.
Only synthetic test data that your tests generate. Finish with cargo test and cargo clippy passing, and state honestly what is not covered.