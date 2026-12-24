An independent check used files written by a standard DICOM library and public sample files. Results to fix (same rules as TASK.md: test-first, no git, offline, no new crates, headless).

1. Public sample CT_small.dcm, and any conformant Explicit VR or RLE file, is rejected:
   `DICOM parse error: unexpected VR UI for tag (0020,000E)`
   Then audit every VR expectation against DICOM PS3.6, and make the test fixtures write standard VRs, since they did not catch this.
2. A folder with a good axial series plus a 2-file localizer (two orientations in one series) fails completely:
   `geometry error: inconsistent ImageOrientationPatient across slices in series`
3. A folder with a good series plus one non-image object (a structured report, no PixelData) fails completely:
   `DICOM parse error: missing PixelData (7FE0,0010)`

Decision for 2 and 3: one unusable file or series must never hide the good ones. `voxel series` keeps its current JSON fields and adds a top-level "skipped": [{"file" or "uid", "reason"}]; nothing is silently dropped. Selecting a skipped series with slice/mip/probe fails with its reason. Keep refusing to distort geometry. Think about what else a real hospital CD folder contains (DICOMDIR, colour secondary captures, compressed syntaxes you do not support) and apply the same rule.
Finish with cargo test and clippy passing; record decisions in docs/decisions.md and update the README.
