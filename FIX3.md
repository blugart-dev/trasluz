Next: JPEG Lossless, the most common compression on hospital CDs (same rules as TASK.md: test-first, no git, offline, no new crates, headless).

Add transfer syntaxes 1.2.840.10008.1.2.4.57 and 1.2.840.10008.1.2.4.70 (ITU-T T.81 lossless, Huffman), written by us:
- predictors 1-7, precision 2-16 bits, single component, point transform, restart markers, 0xFF00 stuffing, frames split across several fragments, with or without a Basic Offset Table, the category-16 difference.
- Colour or multi-component streams: skipped with a clear reason.
- Hostile input: bounded allocation, never panic, never loop; bad Huffman tables, truncated scans and dimension mismatches between the JPEG frame header and the DICOM header are errors.
Then measure `series`, `slice` and `mip` on a generated 512x512x300 series in release mode, record the timings in docs/decisions.md, and remove any obvious waste you find (for example work repeated per series or decoding files that are not needed) without adding dependencies.
Finish with cargo test and clippy passing; update README and docs/decisions.md.
