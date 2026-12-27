Synthetic colour streams written by `tools/oracle/make_color_vectors.py`. Each `.bin` has a `.raw` with the RGB bytes that an independent decoder gives, row by row: libjpeg-turbo for `dct_*`, the original pixels for `lossless_*` (checked with libjpeg-turbo), and CharLS for `jls_*`. All must match exactly.

`index.txt` has a line per stream: name, transfer syntax, rows, columns and the PhotometricInterpretation of the file, which in some of them contradicts the stream on purpose.

`j2k_rgb12.j2k` is JPEG 2000 with 12 bits per colour, in 16-bit little-endian samples in its `.raw`, checked with OpenJPEG.

**Where they come from.** Every picture is a formula with noise from a fixed seed: there is nothing here of a patient, a scanner or a picture of others. The script encodes them with libjpeg-turbo, CharLS and OpenJPEG (through Pillow and `imagecodecs`) or by itself, and makes all of these files again byte for byte (last tried with imagecodecs 2026.11.11, Pillow 13.0.0 and numpy 2.5.5). They have the licence of the repository, MIT or Apache-2.0.
