<!--
🛑 NEVER ATTACH DATA OF A PATIENT: no images, DICOM files, reports or screenshots of a study, not
even your own, neither here nor in a commit. This is public, and deleting it does not take it back.
A vulnerability goes in private: see SECURITY.md.
-->

## What changes, and why


## Before sending it

- [ ] **There is no data of any patient** here nor in any commit. New fixtures are synthetic, and the
      program that makes them is in `tools/oracle`.
- [ ] `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings` and
      `cargo test --locked` pass.
- [ ] A correction has a test that fails without it.
- [ ] The documents and `CHANGELOG.md` say what changes for who uses it.
- [ ] I may license this as MIT and Apache-2.0. If AI wrote part of it, I say so above, and I have
      read it and tested it.
