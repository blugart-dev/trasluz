Next: Enhanced multi-frame objects (same rules as TASK.md: test-first, no git, offline, no new crates, headless): Enhanced CT, Enhanced MR (also MR with several dimensions) and Enhanced PET, in every transfer syntax already supported.

- Read geometry, rescale and window from the Shared and Per-Frame Functional Groups Sequences (PS3.3): PixelMeasures, PlanePosition, PlaneOrientation, PixelValueTransformation, FrameVOILUT; per-frame overrides shared.
- One file may hold several volumes (different echo, phase, b-value, orientation, type): split them into separately selectable series using the dimension information and geometry, with stable ids and a description of what distinguishes each. Never mix them into one volume.
- Classic series that interleave several volumes at the same positions (multi-echo, diffusion, dynamic) should be split the same way instead of refused as duplicates.
- Legacy multi-frame without positions (ultrasound, XA): skip with a clear reason.
- Bounded memory with many frames; hostile sequences never panic or blow up.
- Output for existing classic series stays byte-identical.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
