# Changes

Versions follow [Semantic Versioning](https://semver.org). While they start
with `0.`, anything may change from one to the next.

## Not released yet

- The images of two people cannot be confused: series are grouped by patient and
  study ("Patient 1", "Patient 2", never a name), in the report and next to each
  image. The JSON of `doctor` has `patients`, and `patient` in each series, when
  there are several.
- The viewer says at the top what is wrong and not only that something is. It has
  zoom, moving by dragging, and full screen, and distances are exact at any zoom.
- In the viewer, the image and all its controls fit the window of a laptop or a
  tablet, and the distance is written next to the line that measures it.
- An enlarged image moves with Shift and the arrows. A click no longer replaces a
  distance with "0.0 mm", and enlarging with two fingers keeps it. After choosing a
  series or changing the brightness with the mouse, the arrows go through the images.
- Findings say of which series they are ("Series 3 (MR of the head…)").
- Red is only for what cannot be used; what can be used with problems is amber. The
  same in the console, which has colours now, the report and the viewer.
- To see the images, the report offers this program first, and others for 3D or for
  what it cannot show.
- In the window of a double click, Enter with nothing repeats what to do, and twice
  closes it, instead of answering with a command.
- A finger that goes through the images no longer stops at one that cannot be read,
  the buttons of a CT show which one is on, and the page says when an image is on
  its way.
- On a busy computer, the viewer no longer sends its own page away before having
  listened to it, when another program fills it with connections.
- The advice for 3D no longer names a mark that no series has.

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
