//! Desktop start-up.
//!
//! NexTM [MANUAL.iads ...] [--data-dir DIR] [--doc "WP 0002"]
//!       [--search WORDS] [--panel toc|search|notes|history|none]
//!       [--find WORDS] [--library] [--menu File|Edit|View|Help]
//!       [--size WxH] [--screenshot FILE.png]
//!       [--touch] [--screen home|library|tabs|settings|sheet|help]

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// The program file carries the product's name.
#![allow(non_snake_case)]

use std::path::PathBuf;

use nextm_core::ui::{self, Options};

/// Starts the program: reads the command line (a manual to open, a data folder, picture-taking options) and opens the window.
fn main() {
    let mut options = Options::default();
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy().to_string();
        let mut value = || args.next();
        match text.as_str() {
            "--screenshot" => options.screenshot = value().map(PathBuf::from),
            "--data-dir" => options.data_dir = value().map(PathBuf::from),
            "--doc" => options.doc = value().map(|v| v.to_string_lossy().to_string()),
            "--search" => options.search = value().map(|v| v.to_string_lossy().to_string()),
            "--panel" => options.panel = value().map(|v| v.to_string_lossy().to_string()),
            "--library" => options.library_only = true,
            "--menu" => options.menu = value().map(|v| v.to_string_lossy().to_string()),
            "--size" => {
                options.size = value().and_then(|v| {
                    let text = v.to_string_lossy().to_string();
                    let (w, h) = text.split_once('x')?;
                    Some([w.parse().ok()?, h.parse().ok()?])
                })
            }
            "--find" => options.find = value().map(|v| v.to_string_lossy().to_string()),
            "--touch" => options.touch = true,
            "--screen" => options.screen = value().map(|v| v.to_string_lossy().to_string()),
            _ if text.starts_with("--") => eprintln!("unknown option {text}"),
            _ => options.open.push(PathBuf::from(arg)),
        }
    }
    if options.screenshot.is_some() && options.data_dir.is_none() && !options.open.is_empty() {
        // Test pictures must not change the person's own library.
        options.data_dir = Some(std::env::temp_dir().join("nextm-test"));
    }
    if let Err(e) = ui::run(options, Default::default()) {
        eprintln!("NexTM could not start: {e}");
        std::process::exit(1);
    }
}
