# Security

## Report it in private

**Do not open a public issue for a vulnerability.** Use the private form of GitHub:
[Report a vulnerability](https://github.com/blugart-dev/trasluz/security/advisories/new), which is
also in the *Security* tab of the repository. Only the maintainers and you see it.

**Never attach files, images or reports of a patient, not even there.** Describe the file, or make
a synthetic one that does the same.

Say which version and system, what happens, and how to see it happen. This is a small project
without a paid team: there is no promised time for an answer, and no reward. Please give us a
reasonable time to correct it before telling others.

## What counts

- A file, a folder or a ZIP that makes the program run code, write where it should not, or use memory
  without limit.
- Another page, program or computer that gets the images from the viewer without its address.
- The MCP server reading outside its folder, or writing anything.
- Data of the patient where the program says that there is none: the report, the JSON of `doctor`,
  the default answers of the MCP server, the covered values of `tags`, or the name of a saved file.
- Images of two people shown or saved as if they were of one.

A wrong value, measurement or side of the body is as serious, but it can go in a public issue if it
can be told without data of a patient.

## What is known, and is not a vulnerability

- Names written inside the pictures are not detected nor covered.
- Whoever has the address of the viewer can see the images while it is open. So can the extensions
  of the browser and other programs of the same user.
- `--show-free-text` shows what the files say, on purpose.
- The programs are not signed.

## Versions

Only the latest one gets corrections. It is a beta.
