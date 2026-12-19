<p align="center">
  <img src="assets/banner.svg" alt="NexTM: Find it. Fix it. Roll out." width="100%">
</p>

<h3 align="center"><em>A fast reader for Army technical manuals in <code>.iads</code> packages,<br>with a search that answers while you type.</em></h3>

<p align="center">
  <img alt="Licence: MIT" src="https://img.shields.io/badge/licence-MIT-0B3A8C?style=flat-square">
  <img alt="All of its own code is Rust" src="https://img.shields.io/badge/code-Rust-C8102E?style=flat-square">
  <img alt="Windows, Linux, Android" src="https://img.shields.io/badge/runs_on-Windows%20%C2%B7%20Linux%20%C2%B7%20Android-071E4A?style=flat-square">
</p>

NexTM opens technical manuals delivered as `.iads` files and shows their pages,
drawings, PDFs and videos in one window. All of its own code is Rust (see
[Is it pure Rust?](#is-it-pure-rust)). It runs on
Windows, Linux and Android from the same code. Downloads for each are on the
[Releases page](https://github.com/nwfenton/NexTM/releases), and you can also
[build it from source](#getting-nextm). It was built for one reason:
searching a large manual should take a moment, not several minutes, and you
should be able to narrow a search before you run it.

## Speed: 300 ms instead of 4 minutes

On the same computer, with the same large manual, a search for the word
**"the"** (found in more than 13,000 documents) takes:

| Reader | Time for the search |
|---|---|
| IADS4 (the original reader) | almost **4 minutes** |
| **NexTM** | **about 300 milliseconds** |

That is roughly **800 times faster**, on the hardest kind of search: a very
common word that matches a huge number of pages. Results appear as you type, so
you rarely wait at all. This is a single measurement by the project owner on one
machine, not a formal benchmark; your times will vary with the manual and the
computer.

> **Technical manuals are not part of this project.** Manuals are
> export-controlled. This repository contains no manual, no piece of one and no
> picture of one, and you must not add any. The practice manual built into the
> program is made up.

## What it does

* **Fast search.** Results appear as you type, and a search that took almost
  four minutes in the original reader takes about 300 ms (see above). Narrow them with the work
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
  watermark on every sheet, the work package number, the date printed, and a
  reminder to destroy the copy after use. **Print Screen** makes a one-sheet PDF
  of the window.
* **Viewer-standard touches.** Change bars beside what the manual's current change
  altered (on screen and in print), table headings that stay in view, followed
  links that turn purple, a list of figures and of tables, a pop-up meaning for
  abbreviations, and **Restore Initial View**. See the statement below.
* **Keyboard control.** Everything can be done without a mouse. Press F1.
* **Made for touch too.** A Touch interface with large buttons, a drawer, a tab
  page, a pull-out notes tab, a press-and-hold menu that works on the word under
  your finger, finger scrolling and pinch zoom, and NexTM's own file list on
  Android. Every version can switch between Touch and Desktop (View → Interface);
  Android starts on Touch, a computer on Desktop.
* **Your manuals are only read.** NexTM never changes a manual file. Its own
  data (history, notes, search indexes) is kept in your user folder.

## Getting NexTM

You can download a release or build NexTM yourself from source.

### Download a release (Windows, Linux, Android)

Releases are on the **[Releases page](https://github.com/nwfenton/NexTM/releases)**:

| System | What to download |
|---|---|
| Windows | `NexTM-windows-x64.zip`. Unzip it and run `NexTM.exe`. |
| Linux (x86-64) | `NexTM-1.1.0-linux-x86_64.tar.gz`, with its `.sha256` checksum file. The install steps are in the release notes. |
| Android | `NexTM-android-arm64.apk`. Open it on the device to install (allow installs from the app you open it with; see section 13 of the [User Manual](docs/USER_MANUAL.md)). |

The Windows and Android downloads are the newest version (1.3.2). The Linux
package is still 1.1.0; the Linux build of the current code has not been
repackaged yet.

### Build from source

NexTM builds from the same code on every system.

1. Install Rust from <https://rustup.rs>.
2. Get the code (`git clone https://github.com/nwfenton/NexTM.git`).
3. In the project folder, run `cargo build --release`.
4. Run `target/release/NexTM` (`NexTM.exe` on Windows).

Building for Linux and Android is in the [development guide](docs/DEVELOPMENT.md).

### What has been tested

| System | State |
|---|---|
| Windows | Built and tested; the current version is 1.3.2. |
| Android | Builds and is signed. The owner has tested it thoroughly on a Hotwav TAB R9 Pro tablet, with excellent results. Made for tablets first, phones second; phones are not yet tested. |
| Linux | Version 1.1.0 download available for x86-64 Linux. Builds, passes all tests and runs. Little hands-on use so far. |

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
| [User Manual](docs/USER_MANUAL.md) | Using NexTM: every part of the window, searching, printing, notes, keyboard, the Touch interface and Android. |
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

### Is it pure Rust?

All of NexTM's own code is Rust: there is no C, C++, Java, Kotlin or script
source in the project, and `unsafe` appears in only two places (a Windows
network-drive check and the Android hand-off). The libraries that read and draw
PDF, SVG, pictures, MP4 video, fonts and spreadsheets are Rust libraries.

It is not "pure Rust all the way down", though. The program draws through
OpenGL and needs the system's graphics driver and windowing. It calls the
operating system for the file box (Windows), for opening a file in another
program, and, on Android, for the file list and keyboard through Android's own
framework. Building for Windows links a ready-made icon resource, and the
Android package is made with Google's SDK and NDK tools.

## Status

This is version **1.3.2**. Known limits:

* **Military viewer standard.** NexTM follows the 40051E viewer functionality and
  display rules for the features listed in the Release Notes, with two exceptions:
  it has no deficiency or improvement reporting (including DA Form 2028), and no
  automated logistics (parts requisitions, fault status reporting, supply links).
  It is not an authorised or compliant viewer; IADS remains the only authorised
  Army viewer. Content a manual marks as deleted is not yet hidden or flagged.

* Android has been tested thoroughly on one tablet (Hotwav TAB R9 Pro, held sideways)
  but not on other devices or phones; the screen turns with the device (held
  upright, the drawing sits above the text), which the owner reports works on that
  tablet. Linux builds, passes its
  tests and starts (checked on version 1.1.0), but has had little hands-on use.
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
