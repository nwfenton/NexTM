# NexTM development guide

For people who build, change or review NexTM. If you only want to read manuals,
see the [User Manual](USER_MANUAL.md) (also inside the program, under
**Help → User Manual**).

## 1. Building

| System | Command | State |
|---|---|---|
| Windows | `cargo build --release` | built and tested |
| Linux | `cargo build --release` (on the Linux machine) | builds, all tests pass, starts; little hands-on use |
| Android | `cargo apk build --release` (needs the Android SDK, NDK and `cargo-apk`) | builds and is signed; tested thoroughly on a Hotwav TAB R9 Pro tablet |

* Install Rust from <https://rustup.rs>. The project builds with the stable toolchain.
* `cargo build` makes a debug build (about two minutes; it is optimised, so it
  is quick to run). A release build takes about six minutes.
* `cargo test` runs the checks (about ten seconds). Please run it before every
  commit; all of them should pass.
* The program is `NexTM` (`target/release/NexTM.exe` on Windows). Give it one or
  more `.iads` paths to open them, or none to open the library. Other options
  are listed at the top of `src/main.rs` (for example `--data-dir DIR` to keep
  settings in a separate folder, which is how to try things without touching
  your own library).

### Linux

Install the usual windowing libraries first (X11 or Wayland, plus `libxkbcommon`
and `libgl`). `packaging/linux` holds the icons and a menu entry to copy into
`/usr/share` or `~/.local/share`. The Linux build compiles, passes `cargo test` and starts (checked on x86-64);
it has had little hands-on use.

### Android

NexTM for Android is the same project as the Windows program, not a copy: only
the start-up code (`src/android.rs`, the entry point in `src/lib.rs`) and a
spacer under the status bar differ. Its own file list (in `ui/dialogs.rs`)
replaces the system file box.

To make the file:

1. Install Rust's `aarch64-linux-android` target (`rustup target add aarch64-linux-android`).
2. Install the Android SDK (platform 34, build tools 34.0.0, NDK 26.3.11579264)
   and `cargo-apk` (`cargo install cargo-apk`).
3. Set `ANDROID_HOME`, `ANDROID_NDK_ROOT` and `JAVA_HOME`.
4. Point `CARGO_APK_RELEASE_KEYSTORE` and `CARGO_APK_RELEASE_KEYSTORE_PASSWORD`
   at a signing key you made (never commit it; `.gitignore` already excludes
   `*.keystore` and `*.jks`).
5. Run `cargo apk build --release`. The file comes out in `target/release/apk`.

Notes:

* `cargo-apk` 0.10 prints a panic ("Bin is not compatible with Cdylib") after
  the file is already made and signed. It can be ignored.
* `cargo-apk` takes the version from `Cargo.toml`; do not add `version_name`
  or `version_code` to the Android metadata.
* Delete the old `NexTM.apk` before building, or you may copy a stale file.
* To sideload: with USB debugging on, `adb install -r NexTM-android-arm64.apk`.
  It is a 64-bit ARM build for Android 8.0 or newer.
* The owner has tested the Android build thoroughly on a Hotwav TAB R9 Pro tablet with
  excellent results. Other devices and phones are untested. Opening a PDF in
  another program is not expected to work on Android yet.

### Icons

`assets/icon-256.png` is the window icon. `packaging/windows` holds the icon
built into the `.exe`, `packaging/linux` the icons and menu entry,
and `packaging/android` the launcher and notification pictures
(`play-store-512.png` is for a store listing).

## 2. Where things are

The code is in one Cargo package: a library (`nextm_core`) that holds
everything, and a thin program (`src/main.rs`) that starts it. Android loads
the library directly.

### Reading and understanding a manual

| File | What it does |
|---|---|
| `package.rs` | Opens a `.iads` package (a zip-like container) and lists and reads the files inside. |
| `xml.rs` | A small, forgiving XML reader, including the shared-text (entity) expansion manuals rely on. |
| `dataset.rs` | The manual's own description: title, configurations, table of contents. |
| `doc.rs` | Turns one manual XML page into blocks (paragraphs, tables, warnings, figures, steps) that can be drawn and printed. The biggest file. |
| `walk.rs` | The troubleshooting walk-through: one question at a time, undo, show all steps. |
| `titles.rs` | Contents-list names and work-package numbering, following the original's rules. |
| `sheets.rs` | Writes the parts list as an Excel file. |
| `notes_file.rs` | Reads and writes the notes spreadsheet. |
| `export.rs` | Printable copies (PDF) and saving files. |
| `practice.rs` | The made-up practice manual built into the program. |

### Indexing and searching

| File | What it does |
|---|---|
| `manual.rs` | Prepares a manual: builds the search index on first opening and saves it, and loads it afterwards. |
| `search.rs` | The search itself: words, quotes, filters, ranking, and searching one section. |
| `store.rs` | Everything NexTM remembers between runs (library, history, notes, settings) and where it is kept. |

### Drawings, PDFs and video (`media/`)

| File | What it does |
|---|---|
| `media/mod.rs` | Decides how to draw each kind of file and keeps drawing off the main thread. |
| `media/cgm.rs` | CGM vector drawings. |
| `media/wmf.rs` | Windows metafiles (WMF and EMF). |
| `media/picdraw.rs` | `.pic` drawings: a picture with numbers and arrows laid over it. |
| `media/spots.rs` | The clickable boxes on a drawing. |
| `media/video.rs` | MP4 video. |

### The window (`ui/`)

| File | What it does |
|---|---|
| `ui/mod.rs` | The `App`: tabs, panels, the frame loop, and what happens on each action. |
| `ui/menus.rs` | The File, Edit, View and Help menus. |
| `ui/library.rs` | The library of manuals shown at start-up. |
| `ui/panels.rs` | The left panels: contents, history, notes, search. |
| `ui/page.rs` | Draws a page of a manual and handles clicks on it. |
| `ui/viewer.rs` | The drawing, PDF and video pane. |
| `ui/dialogs.rs` | Pop-up windows, including NexTM's own file list. |
| `ui/touch.rs` | The Touch layout (Android's default, and a choice on every system): top and bottom bars, drawer, notes tab and drawer, page of tabs, sheet, start page, library, settings. Draws from the same `App` state as the Desktop layout; see below. |
| `ui/manual_view.rs` | Shows the built-in user manual. |
| `ui/keys.rs` | Keyboard control: which part of the window has focus and what the keys do. |
| `ui/theme.rs` | Colours, fonts, icons, pop-up list style. |
| `ui/clicks.rs` | Tests that drive the window as a person would (test-only). |
| `printout.rs` | Makes the PDF of a page. |
| `android.rs` | Android-only calls (access to files, the keyboard's height). |

#### Two layouts, one program

`App::ui` in `ui/mod.rs` draws either the Desktop layout (menu bar, toolbar, tab
strip, side panel, status line) or, when `App::is_touch()`, `touch::frame`. Both read
the same state (`tabs`, `store`, `search`, `notes`, `manuals`) and call the same
code for pages, panels and dialogs, so switching loses nothing. Rules for keeping
it that way:

* Every version offers the switch (View → Interface, User Settings). `App::is_touch()`
  decides: Android and `--touch` start on Touch; a computer starts on Desktop until
  the person picks Touch (`store.interface_chosen`).
* The choice is `store.desktop_interface` (false = Touch), saved with the other
  settings, and changed with `touch::set_interface`.
* Shared drawing code that must differ in Touch (row height, the callout colour of
  a drawing, find bar placement) asks `theme::touch()`. It is set once per frame and
  is per-thread, so tests that run side by side do not disturb each other.
* Colour comes only from `theme.rs`; layout code names constants.
* Pictures of tabs (`touch.rs`) are taken from the screen, kept as textures in
  memory, and never written to disk (manuals can be controlled material).
* The soft keyboard does not resize the window. `android::keyboard_height` reports
  how tall it is, and the find bar and dialogs are lifted above it.
* To look at the Touch layout on a computer, use `--touch` with `--size 1506x941`
  and `--screen home|library|tabs|settings|sheet|help|notes-tray|release-notes|figure|figure-full`, then
  `--screenshot FILE.png`, on the practice manual or a public demo manual only.

`MECHANICS.md` (and the matching `mechanics.json`) records how the original
reader behaves: the rules and numbers NexTM follows, with where each was found.

## 3. How the code is commented

The comments are meant for a reader new to the project.

* **Every file** starts with a `//!` paragraph saying what it is for.
* **Every function, type and module** has a `///` comment saying what it does,
  in plain words, and anything that is not obvious (what it returns, what it
  assumes).
* **Sections** inside a file are marked with a banner:
  `// ---- Title ----`, with a blank line before and after.
* **Paragraphs** of steps inside a long function, and the arms of a big
  `match`, have a short `//` comment saying what they do and why.

When you change code, keep the comment beside it true. A comment that says
something the code no longer does is worse than none.

## 4. Tests

* Unit tests sit at the bottom of the file they test, in `#[cfg(test)] mod tests`.
* `ui/clicks.rs` holds tests that open the window in a test rig, click buttons
  by name and check what happened. They are the best place to see how the
  window is meant to work. Add one for any new button or dialog.
* Tests must not use real manuals. Use the practice manual or small made-up
  data written into a temporary folder.

## 5. Version and releases

* The version is set in one place, `Cargo.toml`, and is shown in the About box.
  It is `MAJOR.MINOR.PATCH`, counted as the owner has set out: the **last digit**
  for format corrections and minor bug fixes; the **second digit** for new
  features and widespread changes to the interface; the **first digit** for new
  major capabilities.
* A release is a commit that changes the version (`Cargo.toml`, `Cargo.lock` and
  the version in the README's Status section), a matching entry in the
  **Release Notes** box (`ui/dialogs.rs`), and one GitHub release for each system,
  tagged `android-vMAJOR.MINOR.PATCH` (with `NexTM-android-arm64.apk`) and
  `windows-vMAJOR.MINOR.PATCH` (with `NexTM-windows-x64.zip`); Linux uses
  `linux-v…`. The first tag of all is `v1.0.0`.
* Build output, the Android file and signing keys are never committed; the files
  are attached to the GitHub releases instead.
* GitHub's **immutable releases** setting is on for the repository: once a release
  is published its files cannot be added or changed, and a tag name that a release
  has used can never be used again. So make each release as a **draft**, attach
  every file, check it, and only then publish. (1.3.1 is tagged `…-v1.3.1-r2`
  because its first, empty releases burned the plain names.)

## 6. Untrusted input and its limits

Every `.iads` package and every imported notes spreadsheet is treated as untrusted. The
limits below were set by a security review; keep them when you change the code nearby, and
write a test for any new input the program reads.

| Where | Limit | Why |
|---|---|---|
| `package.rs` | One packed file may not unpack to more than 1 GiB (the largest real file seen is a 330 MB video); file lengths are added with overflow checks. | Hostile or damaged packages must not use all the memory. |
| `xml.rs` | Text made by entities (and included entity files) is limited to 16 MB per page; nesting is capped at 200 and entity depth at 4; text that stops inside a tag is read, not crashed on. | "Billion laughs" pages. |
| `media/mod.rs` | A raster (PCX, CALS, partial PNG) may have at most 64 million pixels; sizes are worked out in 64 bits. | Small headers that claim huge pictures. |
| `media/video.rs` | Sample positions and frame sizes are checked for overflow. | 32-bit phones and hostile MP4s. |
| `notes_file.rs` | All parts of a spreadsheet together may unpack to at most 128 MB. | Zip bombs. |
| `export.rs` | Names from a package go through `safe_leaf`; saving never overwrites (`save_new`); copies handed to other programs live in a private, randomly named folder per run; Windows copies keep the package's Mark of the Web. | A package must not choose where, or over what, files are written. |
| `store.rs` | The all-users workspace pointer is only followed if it is a full path on this computer; cover pictures are kept only under picture extensions. | Shared PCs. |

Known gap: a standard user on a shared Windows PC can still point the all-users workspace at
another local folder. Closing it needs an administrator-only setting.

## 7. Keep manuals out of the repository

Technical manuals are export-controlled. Do not commit a manual, a piece of
one, an index made from one, or a picture of one (including screenshots made
while testing). `.gitignore` excludes `*.iads`, `screenshots/` and `checks/`,
but it cannot see inside other files: look before you commit.
