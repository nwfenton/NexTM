# NexTM

**A fast reader for Army technical manuals in `.iads` packages, with a search that answers while you type.**

NexTM opens technical manuals delivered as `.iads` files and shows their pages,
drawings, PDFs and videos in one window. It is written in pure Rust and runs on
Windows, with Linux and Android builds from the same code. It was built for one
reason: searching a large manual should take a moment, not several minutes, and
you should be able to narrow a search before you run it.

> **Technical manuals are not part of this project.** Manuals are
> export-controlled. This repository contains no manual, no piece of one and no
> picture of one, and you must not add any. The practice manual built into the
> program is made up.

## What it does

* **Fast search.** Results appear as you type. Narrow them with the work
  package type, a section of the manual, or **More filters**; search only one
  section by right-clicking it in the contents; use quotes for exact phrases.
* **Reads the whole manual.** Pages, tables, warnings and cautions, parts lists,
  troubleshooting trees (one question at a time, with undo), maintenance
  allocation charts, and configurations that hide what does not apply to your
  equipment.
* **Drawings that work.** CGM, SVG, Windows metafiles, `.pic` drawings, raster
  pictures, PDF and MP4 video. Clickable boxes on a drawing lead to the page or
  part they name; zoom, pan, turn, and step through sheets.
* **Tabs, history, notes.** Several pages open at once; a history list; notes
  you can import and export as Excel files.
* **Parts cart and spreadsheets.** Collect parts as you read and export them, or
  save a page's parts list as an Excel file.
* **Print to PDF.** Makes a PDF of the page with its control marking and
  watermark on every sheet.
* **Keyboard control.** Everything can be done without a mouse. Press F1.
* **Made for touch too.** Large buttons, pinch zoom on drawings, and NexTM's own
  file list on Android.
* **Your manuals are only read.** NexTM never changes a manual file. Its own
  data (history, notes, search indexes) is kept in your user folder.

## Getting NexTM

NexTM is built from source; there are no download packages yet.

1. Install Rust from <https://rustup.rs>.
2. Get the code (`git clone https://github.com/nwfenton/NexTM.git`).
3. In the project folder, run `cargo build --release`.
4. Run `target/release/NexTM` (`NexTM.exe` on Windows).

Building for Linux and Android, and what has been tried on each, is in the
[development guide](docs/DEVELOPMENT.md).

| System | State |
|---|---|
| Windows | Built and tested. |
| Android | Builds and is signed; **never run on a real device yet.** Made for tablets first, phones second. |
| Linux | Builds are expected to work; **not tried.** |

## Quick start

1. Start NexTM. A made-up practice manual is listed so you can try things out.
2. Choose **Add a manual…** (or drop `.iads` files on the window) to add yours.
   The first opening of a manual prepares its search index; after that it opens
   at once.
3. Click a manual to open it. Use the contents at the left, or type in the
   search box at the top right.
4. Click a link or a drawing's green box to follow it. Right-click for more
   choices, such as opening in a new tab.

The full guide is the **[User Manual](docs/USER_MANUAL.md)**, also inside the
program under **Help → User Manual**.

## Documentation

| Document | For |
|---|---|
| [User Manual](docs/USER_MANUAL.md) | Using NexTM: every part of the window, searching, printing, notes, keyboard, Android. |
| [Development guide](docs/DEVELOPMENT.md) | Building, a map of the code, how it is commented, tests and releases. |
| [Governance](GOVERNANCE.md) | Who decides what, how changes are made, and the rules about manuals and data. |
| [MECHANICS.md](MECHANICS.md) | The rules and numbers taken from the original reader, with where each was found. |

## How it is put together

A single Cargo package: a library, `nextm_core`, that holds everything, and a
thin program that starts it (Android loads the library directly). In short:

* `package`, `xml`, `dataset`, `doc`, `walk`, `titles` read a manual and turn
  its XML into pages;
* `manual`, `search`, `store` build the search index and remember your data;
* `media/` draws CGM, WMF/EMF, `.pic`, SVG, raster, PDF and video;
* `ui/` is the window, built with [egui](https://github.com/emilk/egui) and
  eframe.

Every file and function carries a comment, and each file starts with a short
description of its purpose, so you can read the code from the top. The
[development guide](docs/DEVELOPMENT.md) has the full map.

## Status

This is version **1.2.0**. Known limits:

* The Android build has been tried on one tablet only (held sideways; portrait and phones come later), and Linux has not been tried.
* NexTM does not run automated diagnostics (they need test equipment on the
  vehicle) or open the original reader's author tools.
* How it behaves against the running original has not been measured. It was
  rebuilt from evidence of how the original looks and works.

## Contributing

Please read the [governance document](GOVERNANCE.md) first. In short: open an
issue before a large change, keep comments true, run `cargo test` before sending
a change, and **never include a manual or anything made from one** in an issue,
change or screenshot.

## Security

If you find a problem that could expose manual contents or data, do not
describe it in a public issue. Follow the steps in [GOVERNANCE.md](GOVERNANCE.md).

## Licence

The code is released under the [MIT License](LICENSE), Copyright (c) 2026 Nathan
Fenton. The name **NexTM** and its icon (the kanji 捷, *shō*, with two swept lines)
are reserved by the owner and are not covered by that licence; see
[TRADEMARKS.md](TRADEMARKS.md). The Rust libraries NexTM is built with keep their
own licences (listed in `Cargo.lock`).
