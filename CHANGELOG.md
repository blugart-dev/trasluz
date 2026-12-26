# Changes

Versions follow [Semantic Versioning](https://semver.org). While they start
with `0.`, anything may change from one to the next.

## 0.1.0-beta.1

The first version to download. **Not a medical device: do not use it for
diagnosis or treatment.** It is a beta: please report what goes wrong, without
sending images or data of any patient.

What it does:

- Checks a copy of medical images (a disc, a folder or a ZIP): opens every
  image, says in plain words what is inside and what is wrong, and writes the
  text to ask for another copy if this one is bad.
- Shows every image in the browser of the same computer, with brightness,
  contrast, and approximate distances where the scale can be trusted. Nothing is
  sent over the internet and nothing is changed in the copy.
- Speaks English and Spanish. French, German, Portuguese and Italian are in
  **beta**: no native speaker has reviewed them.
- For developers: a command line to list, slice, project and probe volumes, a
  Rust library, and a read-only MCP server.

What to know:

- The programs are not signed: Windows and macOS warn before opening them. The
  README says what to do.
- For Windows and Linux on x64, and for Macs with an Apple chip. Not for Macs
  with an Intel one.
- An image that opens may still not be intact, and a whole missing series cannot
  be noticed. The report says so too.
