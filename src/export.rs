//! Printable copies (PDF) and saving files.

use std::path::PathBuf;

use crate::doc::Page;
use crate::manual::Manual;
use crate::store::PrintOptions;

/// `name` with anything a file name cannot hold replaced.
pub fn file_safe(name: &str) -> String {
    name.chars()
        .map(|c| if c.is_ascii_alphanumeric() || "-_.&".contains(c) { c } else { '_' })
        .take(80)
        .collect()
}

/// Where copies handed to other programs are kept; emptied at each start.
pub fn handed_over_dir() -> PathBuf {
    std::env::temp_dir().join("nextm").join("open")
}

/// A printable copy of a page, as a PDF file.
pub fn pdf(
    manual: &Manual,
    page: &Page,
    title: &str,
    print: &PrintOptions,
) -> Result<PathBuf, String> {
    let bytes = crate::printout::pdf(manual, page, title, print)?;
    let dir = handed_over_dir();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let clean: String = title
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || c == '-' { c } else { '_' })
        .take(60)
        .collect();
    // An earlier copy may still be open in the reader, which holds on to it.
    let mut failed = String::new();
    for n in 1..10 {
        let name = if n == 1 { format!("{clean}.pdf") } else { format!("{clean}-{n}.pdf") };
        let file = dir.join(name);
        match std::fs::write(&file, &bytes) {
            Ok(()) => return Ok(file),
            Err(e) => failed = e.to_string(),
        }
    }
    Err(failed)
}

/// Save a copy where the person chooses. `None` if they cancelled.
pub fn save_bytes(name: &str, bytes: &[u8]) -> Result<Option<PathBuf>, String> {
    save_as("Save", name, "All files", "*", bytes)
}

/// The same, with the dialog's title and the kind of file it offers. Systems
/// without a save dialog use the downloads or home folder.
#[cfg_attr(not(windows), allow(unused_variables))]
pub fn save_as(
    title: &str,
    name: &str,
    kind: &str,
    extension: &str,
    bytes: &[u8],
) -> Result<Option<PathBuf>, String> {
    #[cfg(windows)]
    let file = rfd::FileDialog::new()
        .set_title(title)
        .set_file_name(name)
        .add_filter(kind, &[extension])
        .save_file();
    #[cfg(not(windows))]
    let file = {
        let dir = if cfg!(target_os = "android") {
            PathBuf::from("/storage/emulated/0/Download")
        } else {
            std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| ".".into())
        };
        Some(dir.join(name))
    };
    match file {
        Some(f) => {
            std::fs::write(&f, bytes).map_err(|e| e.to_string())?;
            Ok(Some(f))
        }
        None => Ok(None),
    }
}
