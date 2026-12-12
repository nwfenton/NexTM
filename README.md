# NexTM

A reader for Army technical manuals in `.iads` packages, written in Rust, with
a search that answers while you type.

## Version

This is NexTM 1.0.0. The number is set in one place (`Cargo.toml`) and shown
in the About box. Changes are tracked with git; build output and the Android
package are not kept in it. Technical manuals are never part of this folder:
do not add one, a piece of one, or a picture of one.

On a phone the menu bar is kept below the status bar (a spacer at the top).
Android is the same project as the Windows program, not a copy: only the
start-up code and this spacer differ.

## Using it

* Start the program and choose **Add a manual…**, or drop `.iads` files on it.
* A made-up practice manual is listed on first start so you can try things out.
  Removing it from the list is permanent.
* The first opening of a manual prepares its search index (seconds to under a
  minute). After that it opens right away.
* Type in the box at the top right to search. Narrow with the chips (work
  package type), **Look in** (section, page, all manuals) and **More filters**.
* Green boxes on a drawing can be clicked: they lead to another page or drawing,
  or to the entry for that item number. Clicking an item or figure reference in
  the text lights it up on the drawing.
* A page with a note shows it in a tray at the side; ">>" closes the tray and
  the tray button in the page's title bar brings it back.
* The drawing pane stays shut when a page opens and while you scroll the text.
  A click opens it: on a figure link, an item number, a picture in the text, or
  a link to a picture or PDF. It then keeps the drawing it shows until you pick
  another (a link, an item number, or the sheet buttons). No click opens a
  separate window; that is a choice in the right-click list.
* Right-click a link or a picture (in the text or in the pane) for: open in the
  side pane, open in a new pop-out window (pictures), open in a new tab (a
  link opens exactly as a click on it would, so a page is read, not shown as
  raw XML), and Properties (name, type, sizes, path inside the manual, and
  whether the file reads and draws).
* A link to a figure, a sheet of one, or a line in another package opens that
  package, shows the sheet in the side pane and lights the line.
* Resting the pointer on a link or picture shows where it is in the manual,
  as `package:///folder/file`.
* The window a figure pops out into has its own sheet buttons. Sheets are
  called by the numbers the manual gives them ("Sheet 17 of 30"), so a link to
  sheet 17 shows sheet 17.
* **Notes** tab → the share button imports notes from an Excel file, or exports
  the notes of the open manual (all of them or one category). The files have the
  same columns as the original reader's.
* **Collapse all** in the Contents panel closes every branch.
* Right-click a search result or a contents entry to open it in a new tab (a
  middle click or Ctrl+click does the same).
* Ctrl+F marks what you type wherever it appears on the page, even part of a
  word; the match you are on is orange, and F3 or Enter moves to the next one.
* A troubleshooting page leads you through: answer a question and the next step
  appears, with **UNDO** to take it back. **Show all steps** writes the whole
  page out, each answer saying which step it goes to, and **Start over** clears
  your answers. Searching the page shows every step. Answers are kept until you
  close NexTM.
* NexTM cannot run automated diagnostics, which need test equipment on the
  vehicle. Where a test offers both, use **Manual Diagnostics**.
* In a parts list, the up arrow opens the next higher assembly and the down arrow
  the part's own breakdown.
* Once you add a part, a cart with a count appears at the right of the toolbar.
  Click it to change quantities, remove lines, clear it or export it.
* The green spreadsheet button on a parts page saves that work package's parts
  list as an Excel file named after the work package.
* A link to a PDF inside the manual opens it beside the text (Ctrl+click opens
  it in a new tab). **Open in external viewer** hands a copy to your PDF
  program; the copy is kept in your temporary folder until the reader next
  starts.
* The red **PDF** button at the top of a page (also the printer button, Ctrl+P
  and File → Print) makes a PDF of the page and opens it in your PDF program,
  where you print it. File → Print Options sets the paper and which way up. The
  page's control marking and the manual's watermark are on every sheet. A page
  with very many drawings takes a few seconds. The copy is kept in your
  temporary folder until the reader next starts.
* An item number ending in "+" is drawn on more than one sheet: click it to
  choose which.
* Everything works from the keyboard. Tab and Shift+Tab move between controls,
  Enter presses, Esc closes, F6 moves between parts of the window, and the
  arrows, Page Up/Down, Space, Home and End scroll. F1 lists all the keys.
* Your manual files are only read, never changed. History, notes and indexes
  are kept in your user folder (`%APPDATA%\NexTM` on Windows). What the earlier
  version saved is copied there on first start; the old folder is left alone.

## Building

| System | Command | State |
|---|---|---|
| Windows | `cargo build --release` | built and tested |
| Linux | `cargo build --release` (on the Linux machine) | not tried |
| Android | `cargo apk build --release` (needs the Android SDK, NDK and `cargo-apk`) | builds and is signed; never run on a device |

The keyboard controls have only been tried on Windows. Opening a PDF in another
program is not expected to work on Android yet.

### Android file for sideloading

`dist/NexTM-android-arm64.apk` is a 64-bit ARM build (Android 8.0 or newer),
signed with a key made for this purpose. With USB debugging on and the phone
connected: `adb install -r dist/NexTM-android-arm64.apk`. The program has not
been run on a phone yet. Copy your `.iads` files to the phone and use **Add a
manual…**: NexTM's own file list opens at the Downloads folder, with buttons for
Internal storage, Documents and any memory card, a switch to show every file,
and large touch buttons. If Android has not yet allowed NexTM to see files, the
list says so and has an **Allow access to files** button that opens the system
page for it (Android 11 and newer: "All files access"; Android 10 and older: a
permission box). It checks again when you come back.

To rebuild it, install Rust's `aarch64-linux-android` target, the Android SDK
(platform 34, build tools 34.0.0, NDK 26.3.11579264) and `cargo-apk`, set
`ANDROID_HOME`, `ANDROID_NDK_ROOT` and `JAVA_HOME`, point
`CARGO_APK_RELEASE_KEYSTORE` and `CARGO_APK_RELEASE_KEYSTORE_PASSWORD` at a
signing key, then run `cargo apk build --release`. The file comes out in
`target/release/apk`. `cargo-apk` 0.10 prints a panic ("Bin is not compatible
with Cdylib") after the file is already made and signed; it can be ignored.

Android still needs checking after it first runs: allowing the app to read your
manual files, and that the on-screen keyboard types into the search box.

## Icons

`assets/icon-256.png` is the window icon. `packaging/windows` holds the icon
built into the `.exe`, `packaging/linux` the icons and menu entry to copy into
`/usr/share` or `~/.local/share`, and `packaging/android` the launcher and
notification pictures (`play-store-512.png` is for a store listing).

## Where things are

`package.rs` reads `.iads` files, `doc.rs` turns manual XML into pages,
`manual.rs` and `search.rs` index and search, `notes_file.rs` reads and writes
the note spreadsheets, `sheets.rs` writes the parts spreadsheets, `media/` draws CGM, SVG, Windows metafiles (WMF and EMF), `.pic` drawings (a picture with numbers and arrows over it), raster, PDF and video, `ui/` is
the window. `MECHANICS.md` records how the original behaves.
