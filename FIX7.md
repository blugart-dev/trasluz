An independent review and tests on 12 more public studies found these defects. Fix them all (same rules as TASK.md: test-first with a failing test per item, no git, offline, no new crates, headless). Never give a silently wrong result: when something cannot be handled, say so clearly.

High
1. A file of the selected series that cannot be read (locked, I/O error) is silently dropped: `mip` exits 0 with a wrong picture and `probe` reports fewer slices. It must fail or be reported, never assembled partially.
2. MCP downscaled images lose small bright objects: a single bright voxel in 1024x1024 gives max 255 in the CLI MIP and 64 in `render_mip` at 768. Compute at native resolution, then downscale preserving the MIP maximum; downscaled slices must not alias.
3. MONOCHROME1 renders inverted.
4. Circle statistics report area pi*r^2 even when the circle is clipped by the image; area must match the pixels measured.
5. A zero-length optional value (InstanceNumber, SliceThickness, SpacingBetweenSlices, RescaleSlope/Intercept) makes the whole series disappear. Empty means absent.
6. Valid oblique stacks are refused as gantry tilt because ImagePositionPatient is rounded (a real GE coronal MR: 0.0012 mm offset, pixel 0.47 mm; synthetic 20 degrees with 2 decimals: 0.009 mm). Tolerance must be proportionate to pixel size and rounding; real shear stays refused.

Medium
7. A real GE PET with gaps 3.27 (261), 3.29 (4) and 3.19 (1) reports z spacing 3.19 and 265 warnings. The nominal spacing must be the typical gap, and warnings aggregated.
8. Modality LUT Sequence is ignored (wrong values) and PALETTE COLOR is shown as grayscale. Skip with a reason unless you implement them correctly.
9. SliceThickness=0 or negative SpacingBetweenSlices refuses the whole series although positions are enough; ignore the hint and warn.
10. Legal UN encodings are rejected: a known tag written as UN, and a private UN element with undefined length.
11. MCP: nothing lets an agent map a position on the returned image to voxel coordinates (flips, downscaling; prone patients get the mirrored spot). Give that mapping in render metadata or accept image coordinates.
12. MCP cache goes stale when the folder changes, and memory has no total bound (16.8 MB of RLE on disk used 2.27 GB). Revalidate; set a volume and cache budget with a clear error.
13. `slice` and `mip` over missing slices carry no warning (CLI stderr, MCP metadata).
14. A single series holding a 3-plane localizer is refused with a message about SpacingBetweenSlices; name the real reason (mixed orientations). Enhanced multiframe is refused as "missing PixelSpacing"; say it is not supported.

Finish with cargo test and clippy passing; update README and docs/decisions.md.
