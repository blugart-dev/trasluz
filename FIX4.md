Next: speed (same rules as TASK.md: test-first, no git, offline, no new crates, headless). std::thread only.

Measured on this PC with a real 512x512x133 CT, release build, whole command: `mip --plane coronal` about 4-9 s and `mip --plane sagittal` 8-13 s; JPEG Lossless is included in those runs. A viewer or an AI agent calling this repeatedly needs about ten times better.

- Profile first and write down where the time goes (loading, decoding, assembly, rendering).
- Fix the main costs: parallel loading/decoding and parallel rendering, sampling native voxels directly instead of redoing general geometry per pixel and per depth sample, and no decoding of series that were not asked for.
- Output must stay byte-identical to the current output for every plane and orientation: add tests that pin this before changing anything.
- Record before/after timings in docs/decisions.md. Finish with cargo test and clippy passing.
