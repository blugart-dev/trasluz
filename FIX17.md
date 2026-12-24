Last small round (same rules as TASK.md: test-first, no git, offline, no new crates, headless; small edits).

1. UIDs and Modality are emitted unvalidated, so free text in them reaches the output. Emit them only if they have valid DICOM syntax (UID: digits and dots, max 64; modality: known code form); otherwise a stable hash-based replacement that every tool accepts.
2. A series split across two folders opens as partial volumes without warning: warn.
3. A truncated file in one folder hides the same series of another folder from the listing although it can be opened: listing and opening must agree.
4. A cached folder id follows a junction created later and can read outside the root: re-check confinement on every use.
5. Folder ids are an unsalted hash of the folder name, so a guessed name can be confirmed: salt them per server run.
6. Add common BodyPartExamined terms missing from the allow-list (CSPINE, LSPINE, TSPINE, HEADNECK and the rest of the standard list).
Finish with cargo test and clippy passing; update README and docs/decisions.md.
