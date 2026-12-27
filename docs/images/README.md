# Pictures of the documentation

Only synthetic images, or public ones whose licence allows them to be published again. **Never
images of a patient that somebody sent.** The licence of Trasluz (MIT or Apache-2.0) does not
cover the pictures below: they keep the one of their source.

## `ct-three-planes.png`

A chest CT of the public collection LIDC-IDRI, which was published without the identity of the
patients, under [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).

> Armato III, S. G., McLennan, G., Bidaut, L., et al. (2015). *Data From LIDC-IDRI*. The Cancer
> Imaging Archive. <https://doi.org/10.7937/K9/TCIA.2015.LO9QL9SX>

Series `1.3.6.1.4.1.14519.5.2.1.6279.6001.179049373636438705059720603192`.

Changes: each part is what this command wrote, with `axial` 70, `coronal` 250 and `sagittal` 180.
Then they were made of the same height and put side by side.

```text
trasluz slice <dir> --series <UID> --plane <plane> --index <N> --window 40,400 --out f.png
```

The authors of the data have nothing to do with Trasluz and do not endorse it.
