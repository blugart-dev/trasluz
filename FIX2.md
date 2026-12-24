Real public studies from a hospital archive show a blocking limitation (same rules as TASK.md: test-first, no git, offline, no new crates, headless).

A real T1 brain MR with ImageOrientationPatient [1, -0.002, 0, 0.002, 1, 0] (head turned by about 0.1 degrees) lists correctly but `slice` and `mip` refuse it: "oblique or non-axial orientation is not supported for rendering". Practically every MR is tilted, and many are acquired sagittally or coronally.

Required: `slice`/`mip` work for ANY orthonormal orientation (axial, sagittal or coronal acquisitions, small tilts, fully oblique) without inventing geometry:
- Reslice along the volume's own axes (no rotation into patient space, so no extra interpolation). Each of the three volume axes is assigned to the patient axis it is closest to (a one-to-one assignment, also near 45 degrees); `axial`/`coronal`/`sagittal` mean the volume plane closest to that patient plane, flipped/transposed so the existing radiological screen convention holds.
- Index 0 keeps meaning: axial = most inferior; coronal and sagittal: state the rule and test it for flipped and non-axial acquisitions. Do not change what an already-supported axial series renders.
- Pixels stay square with correct physical aspect for anisotropic voxels in every plane.
- When the volume is tilted more than about 0.5 degrees from the patient axes, `series` says so in that series' `warnings`, with the angle.
- Gantry tilt / sheared stacks and duplicates stay refused.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
