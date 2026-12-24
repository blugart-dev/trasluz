Next: support gantry-tilted CT, today refused (same rules as TASK.md: test-first, no git, offline, no new crates, headless). Routine head CT uses it: e.g. tilt 22 degrees (GE) and -21.5 degrees (Toshiba), in-plane offset about 2 mm per slice.

- Assemble sheared stacks (slice origins drift along an in-plane axis, same orientation) without distorting geometry.
- Native axial slices stay the acquired pixels, untouched. `probe` patient_mm and any screen-to-voxel mapping must be the true position of each voxel on its own slice. ROI statistics stay on acquired pixels.
- Coronal, sagittal and MIP views must be corrected for the shear (interpolate in-plane; say so), with pixels outside the acquired data shown as background and never counted as data, and the extent large enough that nothing is cropped.
- `series` and render metadata warn with the tilt angle. Index rules stay as documented.
- Irregular offsets that no single shear explains stay refused; variable slice spacing combined with tilt must still be placed at true positions.
- Output for non-tilted series must stay byte-identical.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
