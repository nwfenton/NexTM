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
/// Android keeps downloads and documents, else the Downloads folder in the home
/// folder (never the home folder itself, where a saved file could be a program's
/// start-up file).
fn shared_folders() -> Vec<PathBuf> {
    if cfg!(target_os = "android") {
        ["/storage/emulated/0/Download", "/storage/emulated/0/Documents", "/sdcard/Download"]
            .into_iter()
            .map(PathBuf::from)
            .collect()
    } else {
        let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(|| ".".into());
        vec![home.join("Downloads")]
    }
}

/// A file name that is safe to create in a folder of our choosing, made from a name
/// a package supplies: only the last part of any path, no characters Windows or
/// Linux refuse, no leading dot (so no hidden or start-up files such as `.bashrc`),
/// no trailing dot or space, no reserved Windows device names, and never empty.
/// The extension is kept, and long names are cut in the stem.
pub fn safe_leaf(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    // A drive prefix such as `C:` is not part of the name.
    let last = match last.as_bytes() {
        [d, b':', ..] if d.is_ascii_alphabetic() => &last[2..],
        _ => last,
    };
    let cleaned: String = last
        .chars()
        .map(|c| if c.is_control() || "<>:\"|?*".contains(c) { '_' } else { c })
        .collect();
    let cleaned = cleaned.trim_start_matches(['.', ' ']).trim_end_matches(['.', ' ']);
    let (stem, ext) = match cleaned.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.len() <= 12 => (s, Some(e)),
        _ => (cleaned, None),
    };
    let mut stem: String = stem.chars().take(120).collect();
    if stem.is_empty() {
        stem = "file".to_string();
    }
    let device = stem.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&device.as_str())
        || (device.len() == 4
            && (device.starts_with("COM") || device.starts_with("LPT"))
            && device.ends_with(|c: char| c.is_ascii_digit() && c != '0'));
    if reserved {
        stem.insert(0, '_');
    }
    match ext {
        Some(e) => format!("{stem}.{e}"),
        None => stem,
    }
}

/// Creates a new file called `name` (made safe) in `dir`, never touching one already
/// there: when the name is taken it tries "name (2).ext", "name (3).ext" and so on.
/// Returns the path written.
pub fn save_new(dir: &std::path::Path, name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    use std::io::Write;
    let leaf = safe_leaf(name);
    let (stem, ext) = match leaf.rsplit_once('.') {
        Some((s, e)) => (s.to_string(), format!(".{e}")),
        None => (leaf.clone(), String::new()),
    };
    for n in 1..1000 {
        let candidate = if n == 1 { leaf.clone() } else { format!("{stem} ({n}){ext}") };
        let file = dir.join(candidate);
        // `create_new` fails if anything, a link included, is already there.
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
            Ok(mut f) => {
                f.write_all(bytes)?;
                return Ok(file);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::new(std::io::ErrorKind::AlreadyExists, "too many files with that name"))
}

/// Writes `bytes` as `name` in the first shared folder that accepts it, making the
/// folder if need be, and never over a file that is already there. The error says
/// why each one refused.
pub fn save_shared(name: &str, bytes: &[u8]) -> Result<PathBuf, String> {
    let mut why = Vec::new();
    for dir in shared_folders() {
        let done = std::fs::create_dir_all(&dir).and_then(|()| save_new(&dir, name, bytes));
        match done {
            Ok(file) => return Ok(file),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nextm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn saving_an_existing_name_leaves_the_original_intact() {
        let dir = scratch("keep");
        std::fs::write(dir.join("report.pdf"), b"mine").unwrap();
        let saved = save_new(&dir, "report.pdf", b"theirs").unwrap();
        assert_eq!(std::fs::read(dir.join("report.pdf")).unwrap(), b"mine");
        assert_eq!(saved.file_name().unwrap(), "report (2).pdf");
        let third = save_new(&dir, "report.pdf", b"more").unwrap();
        assert_eq!(third.file_name().unwrap(), "report (3).pdf");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_package_file_called_bashrc_cannot_be_made_in_the_folder_as_it_is() {
        let dir = scratch("dot");
        std::fs::write(dir.join(".bashrc"), b"mine").unwrap();
        for hostile in [".bashrc", "../.bashrc", "..", ".", "", "/etc/passwd", "C:name.pdf", "a/b/..\\.profile"] {
            let saved = save_new(&dir, hostile, b"x").unwrap();
            assert_eq!(saved.parent().unwrap(), dir, "{hostile:?} left the folder");
            assert!(!saved.file_name().unwrap().to_string_lossy().starts_with('.'), "{hostile:?}");
        }
        assert_eq!(std::fs::read(dir.join(".bashrc")).unwrap(), b"mine");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn safe_names_keep_what_is_fine_and_fix_what_is_not() {
        assert_eq!(safe_leaf("figure-5.pdf"), "figure-5.pdf");
        assert_eq!(safe_leaf("wp/Fig 1 (a).svg"), "Fig 1 (a).svg");
        assert_eq!(safe_leaf("a<b*c?.txt"), "a_b_c_.txt");
        assert_eq!(safe_leaf("CON.txt"), "_CON.txt");
        assert_eq!(safe_leaf("bad. "), "bad");
        let long = format!("{}.pdf", "x".repeat(300));
        assert!(safe_leaf(&long).ends_with(".pdf"), "the extension survives a long name");
    }
}
