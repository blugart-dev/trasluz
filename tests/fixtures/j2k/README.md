Synthetic vectors encoded by OpenJPEG. `.raw` holds OpenJPEG's decoded samples: little-endian, row-major, components interleaved. Lossless cases (01-09, 12) must match exactly; 10-11 within 1 (both have 8 bits; deeper lossy samples can differ more, see `docs/decisions.md`).

`30_*` are streams that Trasluz once decoded wrongly or refused, written by `tools/oracle/make_vectors.py`; `30_index.txt` gives the largest difference allowed for each.

**Where they come from.** `01_*` to `20_*` are written by `tools/oracle/make_first_vectors.py`; `13_*` to `20_*` have no `.raw`, as their samples are `(x + 2y) mod 256`. Every picture is a formula, some with noise from a fixed seed: there is nothing here of a patient, a scanner or a picture of others. The two scripts make all of these files again byte for byte (last tried with OpenJPEG 2.5.4 in imagecodecs 2026.11.11 and Pillow 13.0.0, and numpy 2.5.5). They have the licence of the repository, MIT or Apache-2.0.
