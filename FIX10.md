Next: the compressed syntaxes still refused and common in PACS exports, written by us (same rules as TASK.md: test-first, no git, offline, no new crates, headless; small edits, never a whole large file in one reply).

1. JPEG baseline and extended (1.2.840.10008.1.2.4.50 and .51): sequential DCT, Huffman, 8 and 12 bits, grayscale, restart markers, fragments. Use an accurate IDCT comparable to libjpeg's so values differ by at most 1 from libjpeg.
2. JPEG-LS (.80 lossless, .81 near-lossless), grayscale, ITU-T T.87, 2-16 bits.
3. Also Deflated Explicit VR LE only if it needs no new crate; otherwise leave it.
Lossy images must be labelled: `series` and render metadata warn that the data was lossy compressed (also honour LossyImageCompression). Colour stays skipped with a reason. Hostile input: bounded, never panic or loop. Same memory limits. Existing output byte-identical. Finish with cargo test and clippy passing; update README and docs/decisions.md.
