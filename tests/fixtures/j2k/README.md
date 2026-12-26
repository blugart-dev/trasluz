Synthetic vectors encoded by OpenJPEG. `.raw` holds OpenJPEG's decoded samples: little-endian, row-major, components interleaved. Lossless cases (01-09, 12) must match exactly; 10-11 within 1 (both have 8 bits; deeper lossy samples can differ more, see `docs/decisions.md`).

`30_*` are streams that Trasluz once decoded wrongly or refused, written by `tools/oracle/make_vectors.py`; `30_index.txt` gives the largest difference allowed for each.
