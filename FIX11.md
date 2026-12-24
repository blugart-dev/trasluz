A second independent review found these defects (same rules as TASK.md: test-first with a failing test per item, no git, offline, no new crates, headless; small edits, never a whole large file in one reply). Never give a silently wrong result.

1. Gantry-tilt: coronal/sagittal slices along the drift axis cannot reach part of the volume (anatomy visible in the MIP is out of index range). The index range must cover the whole sheared extent.
2. Two time points whose positions differ by less than 0.01 mm are merged into one alternating volume with 0.001 mm spacing. Treat such positions as the same and split.
3. Dynamic series are shattered: 2 phases x 6 slices with a per-image TriggerTime gives 12 one-slice volumes; 2 passes x 2 beds x 4 slices with AcquisitionNumber per bed and pass gives 4 volumes of 4 instead of 2 of 8. Use position and temporal order to find which pass each image belongs to.
4. Hostile: a 1.1 MB file (20000 frames, 60000-byte StackID in the shared group) makes `series` use 3.5 GB; strings must not be copied per frame and everything must fit the budget.
5. Hostile: splitting cost explodes with many dimensions (800 frames x 128 dimensions: 100 s). Bound it.
6. A classic 3-plane localizer in one series is refused; split it by orientation.
7. The documented screen-to-voxel fallback is wrong for shear-corrected views (ignores per-slice drift).
8. Codestream precision above BitsStored is silently masked (JPEG-LS and Lossless): refuse or keep the values.
9. JPEG-LS lossless with MAXVAL other than 2^n-1 decodes wrongly without error: reduce modulo MAXVAL+1 as T.87 says.
10. MCP cache never evicts: once full every new volume fails. Evict least recently used.
11. The CLI has no total memory bound (only per file): apply the volume budget there too.
12. Wrong tags: DimensionDescriptionLabel is (0020,9421); CardiacCyclePosition is (0018,9236). Check every tag constant against PS3.6.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
