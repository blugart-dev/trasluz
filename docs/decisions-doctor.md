# Decisions: the study doctor (health check)

The rest of the decisions are in [decisions.md](decisions.md).

- Motivation: a person who received a CD/USB/download may not be able to open
  it or know what is inside. The doctor's output is deliberately plain-language
  and actionable, not a diagnostic or viewer replacement.
- The reader is someone with a disc and no terminal. A false alarm sends them
  back to the clinic for nothing, so a finding counts against the copy only if
  the copy is at fault. That is the severity model (`defect`, `notice`,
  `info`); the verdict, the colours and the request text all follow from it.
- Without studies there is nothing to keep: no report is saved and no page is
  opened, unless a file was asked for. The window says what to give instead, and
  that is all.
- Red is only for what cannot be used: a copy, or a series in it. A finding takes
  the colour of what it is about, so a defect in a series that can be used is
  amber. `tone` in `html.rs` decides for the report, the viewer and the console,
  and there is a symbol with each colour. The console of Windows gets `√` and `×`,
  as its fonts may lack `✔` and `✖`.
- Whose each series is (`analyze/patients.rs`). Putting two people together is
  worse than keeping one apart, so when in doubt they are apart and the doubt is
  told, in the label ("may be the same person as patient 1 or 2") and as a notice.
  - Between studies, two are one patient only if the name or the number is the
    same and nothing differs. To be born on the same day is not enough. A name
    alone and a number alone do not contradict each other, but are not joined.
  - A doubt is settled only within a study, which is of one person. What is
    settled there does not join the people of two other studies: a series
    without a number in the first does not make its patient that of the second.
  - Who may be either of two people is neither.
  - Series that say nothing are of the patient of their study, if it has only one.
    Several studies in which nobody is named may be of several people: that is
    told too.
  - Numbers go by the order of the files. With over 200 identities only the equal
    ones are joined, and all the others are told as a doubt.
- Whose the reports, PDF, models and annotations are (`analyze/objects.rs`) is judged as
  whose the images are. It is as serious: who gets the copy has the papers of somebody
  else, or lacks their own. So another person is a defect, and is asked for again.
  - It has codes of its own, because the images may all be of one person: the text of
    `multiple_patients` would be false, and the viewer would doubt images that are right.
  - Each one is compared with the images of its study, or with all if its study has none
    here or they say nothing. With several patients, it is of the one that it is most like.
  - An image that says only a name does not make one with that name and another number
    and birth date the same person: all the images that may be of one patient count.
  - What is of nobody and of no study, as a protocol, is not told. Nor is anything
    without images: there is nothing to compare it with.
- A doubt about whose the images are is always among the reasons, also behind a
  defect, and next to each series of its study. Whose they are goes before any
  other reason: nothing else matters if they are of another person. The other
  notices of a copy with defects are one click away, and counted in the console.
- Findings name the series by its number in the report, which is also that of the
  viewer. The request text does not: it goes to who has other numbers.
- How to see the images begins with this program. Others are named for 3D, which
  it does not do, and for looking at them only when it cannot show some.
- What Trasluz cannot read is not a defect of the copy: unsupported formats give
  a notice, and the `unchecked` verdict if nothing opens.
- Inputs:
  - Folders are walked in sorted order without following links or junctions.
    A `DICOMDIR` as input means its folder, also when deciding where the
    report may be saved. On Windows the folder is opened in its verbatim form:
    names such as `NUL` or `IM0030.` are ordinary files on a disc.
  - ZIP files are read from disk entry by entry. The whole central directory is
    walked, not the number of entries it claims, so nothing is skipped in
    silence. Limits: 100,000 entries, 512 MiB per file, and 2 GiB or 20 times
    the archive in total. Entries that share bytes are refused. Finding out
    what an entry is never reads more than 64 KiB of it.
  - Entries of over 16 MiB that shrank more than 16 times are not inflated
    whole. What the parser needs is copied, as the entry is read, to a small
    file that is judged in its place. Pixels keep their place in a sector, as
    lost sectors are found by it, and what is broken is left broken in the same
    way. The CRC still covers all. In a damaged file, what comes after the
    damage is not looked at, so the report may not know its study. A deflated
    file that a ZIP makes so much smaller is refused: nobody deflates twice.
- Work:
  - Every file is read once and every frame decoded, on all cores. All workers
    hold together at most 256 MiB of files, or the decode budget if lower,
    besides the limits of every command. A larger file is processed alone.
  - Images that grow over 100 times when decoded are nearly flat. Those of one
    check are decoded up to 2 GiB; the rest are reported as too large to
    check, a notice. It keeps a tiny file from taking minutes.
- Findings:
  - What a non-DICOM file should have been is decided from its name, its first
    132 bytes, the `DICOMDIR` and its neighbours (`analyze/files.rs`). With an
    index, an unlisted odd file away from the images belongs to the viewer;
    without one, so does an odd file in a program folder (`jre`, `lib`…) or
    with no number in its name when the images have one.
  - Folders of operating systems and version control (`System Volume
    Information`, `$RECYCLE.BIN`, `.fseventsd`, `.git`…) are not part of the
    copy: they are not opened, at any depth, in folders and in ZIP files.
  - Spacing is judged from slice positions with a 5 % tolerance (`mm` values
    are written rounded), not from the stricter warning of the volume engine.
  - `DERIVED` alone also marks originals that were compressed or filtered; only
    `DERIVED\SECONDARY`, projections and reformats are derived series. If a
    study has nothing else, its largest secondary stack is the one for 3D:
    some machines label their main scan that way.
  - One differing identity field may be a spelling or a hospital number; two
    are another person. If only the number differs it is a notice as well, although
    a person in two hospitals gets it: where names were taken out, or are common,
    the number is all that tells two people apart. Only names of fields are
    reported.
  - What programs write to fill a place says nothing of anyone: "Anonymous" and
    the like in six languages, only zeros or X, and the dates 0001, 1800 and 1900
    on 1 January. Two nameless people of whom only one thing is known, and
    differs, are a doubt and not two: who takes the names out may change the rest.
  - A name with an empty alphabetic group is read from the others (`=王^小`). Two
    names with the same letters and other characters are a doubt.
  - A name with all the words of the other ("García", "García López") may be
    the same person, unless the birth date says otherwise: a notice.
  - Names are read in the character set of the file (0008,0005). Bytes that are
    valid UTF-8 are UTF-8 whatever it says, and Latin-1 is assumed when it says
    nothing: both mistakes are common, and dropping the name made two people
    look like one. Accents do not count. Names in two scripts, or in one of the
    multi-byte Asian sets that Trasluz does not read, are never called different
    from a Latin name; two of them are still compared with each other.
  - Findings of the same kind in more than three series are told as one line.
  - "Damaged" is for what was whole once. A file whose class is that of an image and
    has no pixels, size, depth, spacing or position has nothing to show that it
    ever was: it says that it is an image and has none (`no_image_inside`). It is
    still a defect, counts as an image that does not open and is asked for, as
    the clinic is who can tell. Any of those elements, a tail of zeros or a cut
    make it damaged as before.
  - The class of an object is read from its header too, which survives more
    damage. An index of a disc (`1.2.840.10008.1.3.10`) is never an image,
    whatever its name; other damaged objects (`damaged_objects`) are a defect of
    the copy and not an image less.
  - A document inside a DICOM file (PDF, CDA, STL, OBJ, MTL) is not an image, and lacks
    none: the report of many hospitals comes so. The list of classes of the
    standard that are not images is `NOT_IMAGES` in `parser/metadata.rs`. One that is
    not there, and has no pixels, would be told as an image that is missing.
  - If a damaged image does not say its series, that is said: a finding without
    a place looks like an oversight.
- Files that bend the standard (`parser/repair.rs`). A file is not damaged
  because its writer was careless, and another copy would be the same.
  - Only the doctor forgives, and only after the strict reading failed: no
    file header (a bare data set), a data set with implicit VR under a transfer
    syntax that has explicit VR, no `Modality`, no `SeriesInstanceUID`,
    `HighBit` apart from `BitsStored - 1`, `PixelSpacing` 0, less than a frame
    and 64 KiB of surplus pixel bytes. It is a notice, as other programs, and
    the rest of Trasluz, reject these files.
  - A file that begins at group 0002 lost its first bytes: that is damage.
  - A gap of zeros among the data elements is an error everywhere. Implicit VR
    took it for empty elements, and what was there vanished without a word.
    Zeros after the pixels are padding.
- Missing images (`analyze/numbers.rs`). Where slices have positions, the
  distances decide. `InstanceNumber` is for what they cannot see: radiographs,
  whole phases, every other slice.
  - It is a notice, never a defect: hospitals discard images. It does not ask
    for another copy.
  - Not a hole: slices that touch, numbers held by another series that shares
    the count or by a file that does not open, blocks that start at a round
    number (1001), and numbers that are not a count.
  - Even steps (4, 8, 12) are only information if the slices are contiguous.
  - In studies of over 1000 series, which series share a count is not looked
    for: every one would have to be compared with all the others.
    Of the 48 numbered series of the public studies, 3 have holes, all complete
    or known subsets; none gets a notice.
- Lost data (`analyze/lost.rs`). An image that opens is not an intact image:
  a copy that was interrupted, or read from a bad disc, has zeros where data
  should be, and DICOM has no checksum to tell.
  - Zeros are also what black is made of, so a run of 512 or more zero bytes
    in plain samples counts only with other evidence: both ends at multiples
    of 512 bytes of the file in an image with no other black areas, or
    neighbouring slices on both sides with content exactly there.
  - A band of 8 rows or more from side to side, with image above and below, is
    enough if a quarter of it has content in both neighbours: nothing in a body
    leaves that. From the top, as from the bottom, it takes content all over in both
    neighbours, as pictures do have black rows there. From the bottom it also takes a
    fifth of the image, and from the top a twentieth: in 51 healthy public folders,
    as they are and upside down, not one slice came near any limit, down to 1/64.
    A loss is told by its end at the end of a row, so it is not noticed where the
    picture goes on with zeros of its own, as the air of an MR or a PET.
  - In a file whose pixels and rows begin at multiples of 512 bytes, every row ends
    where a disc cuts, and the black side of a picture does too. Zeros with only
    one end inside a row are no evidence in pictures without a place in the body,
    which are compared with the moment before and after. A sector lost up to the end
    of a row of those is not noticed.
  - In compressed data long runs of zeros do not happen, so ends at sectors
    are enough. Huffman-coded JPEG can write a flat area as zeros: there the
    ends must be at multiples of 2048 bytes.
  - A blank slice between others with content is a defect in a 3D volume.
  - Images that open but are all blank are of no use, and the verdict is
    `unusable`. It says that they open and are blank, not that they do not open:
    whoever receives the request would open them and see no error.
  - Not noticed, and the report says so: losses where the image was black
    anyway, in the first and last slices or in loose images with black areas,
    in deflated files, and any data replaced by something other than zeros.
  - `tools/oracle/doctor_damage.py` measures how much is noticed. Any change
    to the rules must keep `doctor_public.py` free of false alarms.
- Hounsfield units. A CT without `RescaleSlope` and `RescaleIntercept` (missing or
  empty) opens with its stored values: a notice, and no presets of soft tissue or
  lungs in the viewer. So is a slice with another slope or intercept than most.
  They are not defects: the image can be seen, and some scanners do change the
  scale of each slice, but nobody should measure there without knowing.
- Slices of one volume with different `FrameOfReferenceUID` get a notice.
- A copy with only objects that are not images (segmentations, doses, plans,
  reports) is `unchecked` and not `unusable`: nothing says that it is bad, and nobody
  should ask for another one because of it.
- Previews: the middle slice, then others, until one shows contrast; the
  file's window, or percentiles if that shows nothing. No picture is better
  than a black square. The previews of all the series of a file are made in one
  reading of it: an enhanced file may hold hundreds.
- Privacy: the MCP allow-list applies: no descriptions, file names or paths
  unless `--show-free-text`; the identity fields never, but free text may
  repeat them, and the report says so.
  - Some machines write the patient's number inside UIDs. The command replaces
    them (`uids_replaced` in the JSON) and the HTML leaves them out. The MCP
    tool keeps the valid ones: `list_series` shows them and the other tools
    ask for them.
- `schema_version` 2 of the JSON adds `verdict_code`, `status_code`,
  `role_code`, `kind_code`, issue `code` and `severity`, `what_to_do` and
  `how_to_view`. `patients`, and `patient` in each series, came later without
  another version: they are only there when there are several. So did
  `file_issues` at the top, for the files that belong to no series, and the codes
  about whose the reports are.
- The report shows whole the first three studies. Of the others, what they are and
  how many series they have, and these one click away: a heading with nothing
  below looked like an empty study. That it has images of the patient is said only
  if it has them.
- MCP:
  - The read-only `doctor` tool accepts a confined folder or relative `.zip`
    path (or opaque folder id) plus `lang` (`en` by default), applies the
    server's privacy mode, runs the same library check, and returns the JSON
    report as text content. Previews (`include_thumbnails`) and `html_report`
    (`include_html`) only if asked: of a study of 23 images they were 66,000 of
    70,500 characters, and a model pays for each one and reads none.
- Several copies in one command (`cli/batch.rs`):
  - A line of JSON for each copy, as soon as it is checked, and the table too: what
    was done is not lost if the rest is stopped. Their files are created before the
    first check.
  - The path is in the table, as who asked wrote it, and not in the JSON, which may
    go further: a folder may be called as a person. `copy` joins them.
  - No previews, and no page of each one: `--out` is refused.
  - One that cannot be checked does not stop the others.
  - The exit code is the worst, from worse to better: 3, 1, 2, 5, 4, 6 and 0. An unusable
    study is above all: a path with a typing mistake in the same command hid it, and it
    is what this is run for. What each copy had is in the JSON and in the table, and the
    count of each kind at the end, in the console.
  - The table is RFC 4180 in UTF-8. A relative path that begins with `=`, `+`, `-` or
    `@` is written with `./`: it is the same place, and not a formula. After each
    semicolon or tab of a path, by which many spreadsheets split a table, there is a
    `'`: that path is not the same, and `copy` says which it was.
  - Several paths that joined with spaces are one that exists are that one, without
    its quotes: it says so instead of looking for its pieces.
- `series` runs the whole check to give each series the number that the check gives
  it (`series_id`). The number depends on whose each series is and on what opens, so
  there is no cheaper way to be sure that it is the same; a number of its own would
  be another thing to confuse. A series is matched by its UID, with the mark of its
  part if it was split. If the UID is there twice, it has no number.
