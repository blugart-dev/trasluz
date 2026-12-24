A third review found these (same rules as TASK.md: test-first, no git, offline, no new crates, headless; small edits).

1. `line_profile` returns values for points outside the volume along the slice axis (z silently clamped to the first/last slice). Reject, as x and y do.
2. Listings leak patient names and IDs: study/series descriptions are passed through as they are, and detail=true shows file paths. Treat all free text as untrusted: remove any occurrence of the file's own patient name parts, patient ID, accession number and birth date; show free text only when the server is started with an explicit flag (default off, but keep useful safe descriptors such as modality, sequence attributes and b-value); never expose file names that contain them.
3. A series found with recursive=true does not say which directory it is in, so it cannot be opened from the listing.
4. The duplicate filter drops blank slices belonging to different time points (volumes of 4,3,3 instead of 4,4,4), and it ignores in-plane position (drops a slice 200 mm away in x as "identical position"). A duplicate is only one with identical pixels, full position, orientation and acquisition/temporal identifiers.
5. Siemens mosaic: when slice spacing or order has to be assumed because data is missing, refuse or say so in the warning.
6. Scanning reads each whole file before checking it is DICOM (a 1.5 GB stray file costs 1.5 GB of RAM). Check the preamble first and bound the size.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
