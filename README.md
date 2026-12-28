# Trasluz

**Check and look at a copy of medical images, on your own computer.**

You were given a disc, a folder or a ZIP with a CT, an MR, a PET, an ultrasound or an X-ray.
Trasluz opens every image, says in plain words whether the copy is good, and shows the images
in your browser. It is one program with nothing to install, and the images never leave your
computer.

> [!WARNING]
> **Trasluz is not a medical device.** It is not approved, certified or validated for any
> clinical use. Do not use it for diagnosis, treatment or any medical decision. What it shows
> and measures can be wrong. For anything about your health, ask your doctor.

![Axial, coronal and sagittal slices of a chest CT](docs/images/ct-three-planes.png)

*Three planes of a public chest CT, written by `trasluz slice`. Data: LIDC-IDRI, The Cancer
Imaging Archive, [CC BY 3.0](https://creativecommons.org/licenses/by/3.0/).
[Source and changes](docs/images/README.md).*

## Status

**Beta** (0.1.0-beta.9). Anything may change from one version to the next.

- **No clinician has tried it.** The way it measures, above all in a PET, has not been
  reviewed by a specialist.
- **It was written largely with AI assistance.** AI agents, mainly Claude, wrote most of the
  code, the tests and these documents, directed by the maintainer. Do not assume that a person
  has checked every line.
- It has automated tests on synthetic files, also on thousands of broken ones, and its image
  decoders were compared with OpenJPEG, libjpeg-turbo and CharLS (`tools/oracle`). It was
  also tried on public studies.
  That is not a validation.
- **The page has been tried in Chrome and Edge on Windows**, which share an engine, and in
  Firefox only headless, with Playwright. It has not been tried in Safari or on a real phone or
  tablet. The tests of the page run in Node, without a browser.
- It speaks English, Spanish, French, German, Portuguese and Italian. **No native speaker has
  reviewed the last four.**

## What it does

- **Checks a copy**: files that are damaged, cut or missing, slices that are not there, and
  images of more than one person. It writes a report, and the text to ask for another copy if
  this one is bad.
- **Shows the images** in the browser: brightness and contrast, zoom, clips, two series side by
  side, three planes, a PET in colour over a CT, and approximate measurements.
  [All that the viewer has](docs/viewer.md).
- **Works from a terminal**: slices as PNG, NIfTI export, the elements of a file, and JSON for
  scripts. [The command line](docs/cli.md).
- **Serves AI agents** with a read-only MCP server. [The MCP server](docs/mcp.md).

What it is not: a PACS, a validator of the DICOM standard, or a tool to take the patient out of
the files. It never changes the copy.

## Download and use it

1. Get the file for your computer from the
   [releases](https://github.com/blugart-dev/trasluz/releases). Its name has the version:
   - Windows: `trasluz-0.1.0-beta.9-windows-x64.exe`, which is the program itself.
   - Macs with an Apple chip: `trasluz-0.1.0-beta.9-macos-arm64.zip`.
   - Linux: `trasluz-0.1.0-beta.9-linux-x64.tar.gz`.

   On a Mac or on Linux, open it: the program is `trasluz`, in the folder that comes out.
2. **Windows:** drop the disc, folder or ZIP on the icon of the program.
   **Mac:** double-click the program, drop the folder on the window that opens, and press Enter.
   **Linux:** in a terminal, `./trasluz` and the folder.
3. The images open in your browser, with the report one click away.

**Your computer will warn you**, because the program is not signed. Go on only if you downloaded
it from the page above.

- **Windows** says "Windows protected your PC": choose *More info* and then *Run anyway*. With
  Smart App Control on, Windows does not let it open.
- **macOS** says it cannot check the program: close the message, open *System Settings → Privacy
  & Security*, and choose *Open Anyway* near the end.
- To check the download, compare it with its `.sha256` file: `certutil -hashfile FILE SHA256` on
  Windows, `shasum -a 256 FILE` on the others.

### No images at hand?

The chest CT of the picture above is of LIDC-IDRI, a public collection of The Cancer Imaging
Archive without the identity of the patients: <https://doi.org/10.7937/K9/TCIA.2015.LO9QL9SX>.
Its series is in [docs/images/README.md](docs/images/README.md). The collection is large, so get
only one patient, and read its licence before you publish anything of it. Trasluz has no images
of its own: its tests make synthetic ones.

### Privacy

- The viewer is a small web server that only your computer can reach (`127.0.0.1`), at an
  address with a secret that is new each time. It loads nothing from the internet.
- **The report has images of the patient.** It is saved in your own user folder, and whoever
  gets it sees them. Names, numbers and birth dates of the files are not written in it.
- **A name that is part of the picture stays there**, as in many ultrasounds. Look before you
  share a report or a saved view.

## Command line

```text
trasluz <folder, disc or ZIP>                  check it and show the images
trasluz doctor <folder, disc or ZIP>           only check it: JSON and a report
trasluz series <dir>                           list the series, as JSON
trasluz slice | mip <dir> --series UID ...     a slice, or the highest values, as PNG
trasluz probe <dir> --series UID --voxel x,y,z the value at a voxel
trasluz pet-volume <dir> --series UID ...      SUV and volume of a ball of a PET
trasluz nifti <dir> --series UID --out f.nii.gz
trasluz nifti <dir> --all --out <folder>
trasluz tags <file>                            the elements of a file
trasluz mcp <dir>                              the MCP server
trasluz help
```

Here `trasluz` is the program, wherever it is. The one that you downloaded for Windows has a longer
name: write that, or give the file the name `trasluz.exe`. From its folder, for the disc in drive D:

```text
.\trasluz-0.1.0-beta.9-windows-x64.exe doctor D:\
```

On a Mac or on Linux, from the folder that came out, it is `./trasluz doctor` and the folder.

The exit code of `doctor` is its verdict, so a script can trust it. Options, JSON and exit codes
are in [docs/cli.md](docs/cli.md).

## MCP server for AI agents

`trasluz mcp <dir>` is a read-only [Model Context Protocol](https://modelcontextprotocol.io)
server over stdio, confined to that folder. Many clients take something like this:

```json
{"mcpServers": {"trasluz": {"command": "/path/to/trasluz", "args": ["mcp", "/path/to/studies"]}}}
```

> [!CAUTION]
> **What the agent sees goes to the provider of its model**, images included. Names and
> descriptions of the files are left out unless you ask for them, but not what is written inside
> the pictures. Use only public or properly de-identified studies, unless the model runs on a
> computer that you trust.

The tools, their limits and what they never say are in [docs/mcp.md](docs/mcp.md).

## Build

With a recent stable Rust (edition 2024). [Node.js](https://nodejs.org) is needed for the tests
of the page, and not for the program.

```text
cargo build --release
cargo test
```

The program is `target/release/trasluz`. It is also a library crate, whose interface is not
stable. Its only direct dependencies are `png`, `serde` and `serde_json`: the DICOM parser and the
decoders are its own.

## Limits

The main ones. The whole list is in [docs/formats.md](docs/formats.md#what-is-not-covered).

- **An image that opens may still not be intact**, and a whole series that is missing cannot be
  noticed: nothing in the files says so.
- It reads uncompressed, deflated, RLE, JPEG, JPEG Lossless, JPEG-LS and JPEG 2000 files. It does
  not read videos (MPEG, H.264), JPEG XL or High-Throughput JPEG 2000.
- Three planes go along the slices and straight across them, not at any angle. There is no 3D
  view.
- Two series are never aligned by their content. A PET goes over a CT only where the scanner says
  that both are in the same place, and nobody notices there if the patient moved.
- SUV is by body weight only, and is as right as the dose, times and weight that somebody typed.
- There are no programs for Macs with an Intel chip.

## Documents

| | |
| --- | --- |
| [Viewer](docs/viewer.md) | what happens when a copy is dropped, and all that the page has |
| [Command line](docs/cli.md) | commands, JSON, exit codes and languages |
| [MCP server](docs/mcp.md) | tools, privacy and limits |
| [Formats, geometry and limits](docs/formats.md) | what is read, how it is placed, and what is not covered |
| [Architecture](docs/architecture.md) | how the code is laid out |
| [Decisions](docs/decisions.md) | why it does things as it does |
| [Changes](CHANGELOG.md) | by version |

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md). **Never attach images, reports or data of a patient to an
issue or a pull request**, not even your own: they are public, and stay so. Vulnerabilities go
[in private](SECURITY.md).

## Licence

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), as you prefer. The notices of what it includes
from others are in [THIRD-PARTY-LICENSES.txt](THIRD-PARTY-LICENSES.txt), and the pictures of the
documentation have [their own](docs/images/README.md).
