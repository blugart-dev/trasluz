Tests on real public studies found these (same rules as TASK.md: test-first with a failing test per item, no git, offline, no new crates, headless; small edits, never a whole large file in one reply). The theme: one oddity must never take down a whole series, and never produce a silently wrong result.

1. A multi-valued WindowCenter/WindowWidth (valid DICOM, common: CT colonography, NLST, Philips CT) makes every image fail. Use the first pair.
2. A malformed optional display value (a GE PET with a bad WindowCenter rejects all 275 images): ignore it and warn. Apply this to every value that is not needed for pixels or geometry.
3. A presentation state, Raw Data or other non-image object sharing the SeriesInstanceUID rejects the whole series (a Philips export: 0 of 544 images). Skip just that object.
4. One duplicated slice (identical pixels and position) rejects a whole PET series: drop the exact duplicate and warn. Differing pixels at one position must still never be merged.
5. A series with images of different sizes (an MPR export) is rejected whole: split by size.
6. A real GE head CT with 4 mm and 7 mm slice intervals is rejected: assemble at true positions and warn.
7. Siemens mosaic images (DTI, fMRI) are shown as a tiled 2D image with no warning. Unpack them into volumes using the Siemens CSA header if you can do it correctly (geometry included); otherwise skip with a clear reason.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
