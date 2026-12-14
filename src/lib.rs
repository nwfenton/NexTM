//! NexTM: a fast reader for technical manuals in `.iads` packages.
//! Everything here is Rust and shared by the Windows, Linux and Android builds.

// ---- The program's parts, one module each ----

/// The manual's description file: its contents tree and its configuration choices.
pub mod dataset;
/// Turns manual XML into blocks to draw.
pub mod doc;
/// Saves a page as HTML.
pub mod export;
/// An opened manual and its search index.
pub mod manual;
/// Pictures, drawings, PDFs and video.
pub mod media;
/// Reading and writing the notes spreadsheet.
pub mod notes_file;
/// Reading an `.iads` package file.
pub mod package;
/// The practice manual that is made for first-time users.
pub mod practice;
/// Printing a page as a PDF.
pub mod printout;
/// Searching the index.
pub mod search;
/// Writing the parts spreadsheets.
pub mod sheets;
/// The few calls NexTM makes to Android itself (file access).
#[cfg(target_os = "android")]
pub mod android;
/// What is remembered between runs.
pub mod store;
/// How titles in the contents list are made up.
pub mod titles;
/// The windows, panels and dialogs.
pub mod ui;
/// Guided troubleshooting: what shows, given the answers.
pub mod walk;
/// A small forgiving XML reader.
pub mod xml;

/// Entry point of the Android app.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android::init(app.vm_as_ptr(), app.activity_as_ptr());
    android::keep_window_still();
    // The system's temporary folder is not open to an app: work files go in its own.
    if let Some(dir) = app.internal_data_path() {
        export::set_scratch_dir(dir.join("cache"));
    }
    // The status bar covers the top of the window. Keep the menu bar below
    // it: the space the system reports, and never less than a usual bar.
    let density = app.config().density().map_or(2.75, |d| d as f32 / 160.0).max(1.0);
    let reported = app.content_rect().top.max(0) as f32 / density;
    let options = ui::Options {
        data_dir: app.internal_data_path(),
        top_inset: reported.max(ui::MIN_STATUS_BAR),
        ..Default::default()
    };
    let native = eframe::NativeOptions { android_app: Some(app), ..Default::default() };
    if let Err(e) = ui::run(options, native) {
        eprintln!("NexTM could not start: {e}");
    }
}
