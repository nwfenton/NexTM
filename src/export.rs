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

// ---- Where files are put ----

/// A folder of the program's own for working files, set where the system's
/// temporary folder cannot be used (Android's is not open to an app).
static SCRATCH: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();

/// Names the folder to use for working files instead of the system's temporary one.
pub fn set_scratch_dir(dir: PathBuf) {
    let _ = SCRATCH.set(dir);
}

/// Where copies handed to other programs are kept; emptied at each start.
pub fn handed_over_dir() -> PathBuf {
    SCRATCH.get().cloned().unwrap_or_else(std::env::temp_dir).join("nextm").join("open")
}

/// The folders a person can reach with their file manager, best first: where
/// Android keeps downloads and documents, else the home folder.
fn shared_folders() -> Vec<PathBuf> {
    if cfg!(target_os = "android") {
        ["/storage/emulated/0/Download", "/storage/emulated/0/Documents", "/sdcard/Download"]
            .into_iter()
            .map(PathBuf::from)
            .collect()
    } else {
        vec![std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| ".".into())]
    }
}

/// Writes `bytes` as `name` in the first shared folder that accepts it, making the
/// folder if need be. The error says why each one refused.
pub fn save_shared(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let mut why = Vec::new();
    for dir in shared_folders() {
        let file = dir.join(name);
        let done = std::fs::create_dir_all(&dir).and_then(|()| std::fs::write(&file, bytes));
        match done {
            Ok(()) => return Ok(file),
            Err(e) => why.push(format!("{}: {e}", dir.display())),
        }
    }
    let hint = if cfg!(target_os = "android") {
        " Allow NexTM to use files in Android's settings (All files access), then try again."
    } else {
        ""
    };
    Err(format!("{}.{hint}", why.join("; ")))
}

/// Copies a file made for handing over into a shared folder, where the person's own
/// apps can open it. For systems that cannot open one program's file in another.
pub fn share_copy(file: &std::path::Path) -> Result<PathBuf, String> {
    let name = file.file_name().and_then(|n| n.to_str()).unwrap_or("NexTM.pdf");
    let bytes = std::fs::read(file).map_err(|e| e.to_string())?;
    save_shared(name, &bytes)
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
    return save_shared(name, bytes).map(Some);
    #[cfg(windows)]
    match file {
        Some(f) => {
            std::fs::write(&f, bytes).map_err(|e| e.to_string())?;
            Ok(Some(f))
        }
        None => Ok(None),
    }
}
