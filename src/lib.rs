//! NexTM: a fast reader for technical manuals in `.iads` packages.
//! Everything here is Rust and shared by the Windows, Linux and Android builds.

pub mod dataset;
pub mod doc;
pub mod export;
pub mod manual;
pub mod media;
pub mod notes_file;
pub mod package;
pub mod practice;
pub mod printout;
pub mod search;
pub mod sheets;
#[cfg(target_os = "android")]
pub mod android;
pub mod store;
pub mod titles;
pub mod ui;
pub mod walk;
pub mod xml;

/// Entry point of the Android app.
#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    android::init(app.vm_as_ptr(), app.activity_as_ptr());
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
