# Contributing

Thank you for looking at Trasluz.

## Never send data of a patient

**Do not attach medical images, reports, screenshots or files of a patient to an issue, a pull
request or a commit. Not even your own, and not even if you think that they are anonymous.**

Everything here is public. It is copied and indexed within minutes, and deleting it later does not
take it back. A DICOM file has names, numbers and dates in many places, a picture may have them
written inside, and a face can be rebuilt from a scan of a head. The report of Trasluz has images
too.

Send this instead:

- The version, the system, and what you did, in words.
- The text of the message. Take out names, paths and UIDs: a folder may be called as a person.
- The list of `trasluz tags <file>`, **without** `--show-free-text`. It covers what it does not
  know, but read it whole before sending it: a number of the patient typed in a field for numbers
  is seen.
- A synthetic file that shows the same, or the name and the identifier of a public study.

If you see data of a patient here, do not quote it nor copy it. Say where it is, without saying what
it says, through the [private form](SECURITY.md).

## Reporting a problem

Use the forms of the issues. For a vulnerability, or a way in which the program shows who a
patient is, follow [SECURITY.md](SECURITY.md).

Corrections of the French, German, Portuguese and Italian texts are very welcome: nobody who
speaks them has reviewed them. They are in `src/i18n`.

## Changing the code

Open an issue before a large change. [Architecture](docs/architecture.md) says where each thing
is, and [Decisions](docs/decisions.md) why it is so.

You need a recent stable Rust and Node.js. These have to pass, as in the CI:

```text
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

- **Tests.** A correction comes with a test that fails without it. Tests write their own DICOM
  files while they run (`tests/common`).
- **Reading files.** If you change what reads them, try many broken ones too: the first lines of
  `tests/hostile/main.rs` say how.
- **Fixtures.** Only synthetic ones, with the program that makes them in `tools/oracle`.
- **Dependencies.** No new ones without talking about it first. If they change,
  `THIRD-PARTY-LICENSES.txt` has to change too.
- **Doubt is said.** If something cannot be read, placed or measured for sure, the program refuses
  or warns. It never guesses in silence.
- **Privacy.** A new text of a file is covered unless it is known to be harmless.
- **Texts for people** are in the six languages, or it does not compile. Say which ones you wrote
  without speaking the language.
- **AI assistance** is fine, and much of this project was made with it. Say so in the pull request.
  You answer for what you send: read it and test it.

The scripts of `tools/oracle` compare the decoders with other programs. They need Python with
`numpy`, `Pillow`, `imagecodecs` and, some of them, `pydicom`. The CI does not run them.

## Licence of what you send

Unless you say otherwise, what you send for inclusion is under MIT and Apache-2.0, as the rest,
without other conditions. Send only what you may license so.

## Conduct

The project follows the [code of conduct](CODE_OF_CONDUCT.md).
