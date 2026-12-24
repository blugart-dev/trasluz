An AI agent used `voxel mcp` on real studies (433 calls). Fix what got in its way (same rules as TASK.md: test-first, no git, offline, no new crates, headless; small edits). Existing CLI output stays byte-identical unless an item says otherwise.

1. Image pixels are not voxels (a 200x200 PET is returned at 272x272) and using image coordinates silently gave 27 instead of 76695. Let probe and region tools accept image coordinates together with the render they refer to (plane, index, size), and return the voxel used.
2. Automatic windows are poor: PET MIP almost white, b800 diffusion saturated. Base the automatic window on the data actually shown (robust percentiles that ignore background) and report it.
3. Missing tools: the maximum/minimum of a volume or box with its voxel and patient position (took 264 calls), and a line profile between two points (62 calls), with distances in mm.
4. Discovery: list studies/series recursively under a directory, with study and series description, body part, date-free and with no patient identifiers, paginated and compact.
5. Siemens mosaic DTI has b-values and directions in the files but they are not reported; volumes of any split series must be ordered by time/b-value, not arbitrarily.
6. Responses are bloated (renders repeat every slice position; list_series reached 33 KB): compact by default, detail on request.
7. Index error says 0..133 when the maximum is 132; circles outside the image are clipped silently; add an optional crop/zoom to renders.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
