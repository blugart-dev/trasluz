Synthetic colour streams written by `tools/oracle/make_color_vectors.py`. Each `.bin` has a `.raw` with the RGB bytes that an independent decoder gives, row by row: libjpeg-turbo for `dct_*`, the original pixels for `lossless_*` (checked with libjpeg-turbo), and CharLS for `jls_*`. All must match exactly.

`index.txt` has a line per stream: name, transfer syntax, rows, columns and the PhotometricInterpretation of the file, which in some of them contradicts the stream on purpose.
