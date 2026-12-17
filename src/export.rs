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

/// The beginning of the name of each run's own folder for copies handed to other programs.
const HANDED_OVER_PREFIX: &str = "nextm-open-";

/// Where copies handed to other programs are kept. Each run makes a folder of its
/// own with a random name, readable only by its owner, in the user's private
/// runtime folder (`XDG_RUNTIME_DIR`) where there is one, else the temporary folder.
/// Because the name cannot be guessed, another local user cannot set the folder up
/// beforehand; because it is the run's own, another running copy of NexTM never
/// deletes it. On Android it sits in the app's private storage.
pub fn handed_over_dir() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        handed_over_base().join(format!("{HANDED_OVER_PREFIX}{}-{:016x}", std::process::id(), random_u64()))
    })
    .clone()
}

/// The folder the runs' own folders are made in.
fn handed_over_base() -> PathBuf {
    SCRATCH
        .get()
        .cloned()
        .or_else(|| std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|p| p.is_dir()))
        .unwrap_or_else(std::env::temp_dir)
}

/// Makes this run's folder for handed-over copies (owner-only) the first time one is
/// wanted, and returns it. The name is random, so it cannot already exist unless it
/// is ours; if something is there that is not a folder, that is an error, not a reason
/// to write elsewhere.
pub fn prepare_handed_over_dir() -> std::io::Result<PathBuf> {
    let dir = handed_over_dir();
    if !dir.is_dir() {
        make_private_dir(&dir)?;
    }
    Ok(dir)
}

/// Removes the folders that runs which are over left behind. Called once at start-up.
pub fn sweep_old_handed_over() {
    sweep_handed_over(&handed_over_base());
}

/// A number nobody can guess: the system seeds the standard hasher randomly.
fn random_u64() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new().build_hasher().finish()
}

/// Makes `dir`, failing if it already exists, readable only by its owner where the
/// system has such a thing.
fn make_private_dir(dir: &std::path::Path) -> std::io::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(false);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent)?;
    }
    builder.create(dir)
}

/// Whether a folder left in `base` by an earlier run can be removed: its name says
/// which run made it. Where the system can say whether that run is still going it is
/// kept while it is; elsewhere a folder is left for a day first.
fn is_stale(name: &str, age: std::time::Duration, running: impl Fn(u32) -> Option<bool>) -> bool {
    let Some(rest) = name.strip_prefix(HANDED_OVER_PREFIX) else { return false };
    let pid = rest.split('-').next().and_then(|p| p.parse::<u32>().ok());
    match pid.and_then(&running) {
        Some(alive) => !alive,
        None => age > std::time::Duration::from_secs(24 * 3600),
    }
}

/// Removes folders of runs that are over from `base`. Only folders made by this
/// program (by their name) and, on Unix, owned by this user are touched.
fn sweep_handed_over(base: &std::path::Path) {
    let Ok(entries) = std::fs::read_dir(base) else { return };
    let running = |pid: u32| -> Option<bool> {
        if cfg!(target_os = "linux") {
            Some(std::path::Path::new(&format!("/proc/{pid}")).exists())
        } else {
            None
        }
    };
    #[cfg(unix)]
    let uid = own_uid(base);
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Ok(meta) = entry.metadata() else { continue };
        // Links are never followed, and only real folders are removed.
        if !meta.is_dir() || entry.file_type().map_or(true, |t| t.is_symlink()) {
            continue;
        }
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::uid(&meta) != uid {
            continue;
        }
        let age = meta.modified().ok().and_then(|m| m.elapsed().ok()).unwrap_or_default();
        if is_stale(&name, age, running) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The user id that owns the files we make, found from a folder of ours.
#[cfg(unix)]
fn own_uid(base: &std::path::Path) -> u32 {
    let probe = base.join(format!(".nextm-uid-{}-{:016x}", std::process::id(), random_u64()));
    let uid = make_private_dir(&probe)
        .ok()
        .and_then(|()| std::fs::metadata(&probe).ok())
        .map(|m| std::os::unix::fs::MetadataExt::uid(&m));
    let _ = std::fs::remove_dir(&probe);
    uid.unwrap_or(u32::MAX)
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

/// Gives `copy` the Windows "downloaded from the internet" mark (Mark of the Web, the
/// `Zone.Identifier` stream) that `source` carries, so that Windows warns before a file
/// taken from a downloaded package is run or opened, as it would for the package
/// itself. Does nothing where the system has no such mark, or the source has none.
pub fn carry_mark(source: &std::path::Path, copy: &std::path::Path) {
    #[cfg(windows)]
    {
        let stream = |p: &std::path::Path| format!("{}:Zone.Identifier", p.display());
        if let Ok(mark) = std::fs::read(stream(source)) {
            let _ = std::fs::write(stream(copy), mark);
        }
    }
    #[cfg(not(windows))]
    let _ = (source, copy);
}

/// Puts a copy of a package file in this run's folder for other programs, under a
/// safe version of its name (see `safe_leaf`: the name is the package's to choose, so
/// `C:name.pdf` or `..\x` must not take it out of the folder), never over a copy
/// already there. Returns where it was put.
pub fn hand_over(name: &str, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let dir = prepare_handed_over_dir()?;
    save_new(&dir, name, bytes)
}

/// A printable copy of a page, as a PDF file.
pub fn pdf(
    manual: &Manual,
    page: &Page,
    title: &str,
    print: &PrintOptions,
) -> Result<PathBuf, String> {
    let bytes = crate::printout::pdf(manual, page, title, print)?;
    let made = pdf_file(&bytes, title)?;
    carry_mark(&manual.pkg.file, &made);
    Ok(made)
}

/// A printable copy of what is on the screen: the picture `rgb` (`w` by `h`), with the
/// marking and watermark. Saved where page PDFs go, and carries the package's mark.
pub fn screen_pdf(
    manual: Option<&Manual>,
    marking: &str,
    title: &str,
    rgb: Vec<u8>,
    w: u32,
    h: u32,
    print: &PrintOptions,
) -> Result<PathBuf, String> {
    let bytes = crate::printout::screen_pdf(manual, marking, title, rgb, w, h, print)?;
    let made = pdf_file(&bytes, &format!("screen-{title}"))?;
    if let Some(m) = manual {
        carry_mark(&m.pkg.file, &made);
    }
    Ok(made)
}

/// Writes the bytes of a printable copy into the handed-over folder, under a name made
/// from the page title.
fn pdf_file(bytes: &[u8], title: &str) -> Result<PathBuf, String> {
    let dir = prepare_handed_over_dir().map_err(|e| e.to_string())?;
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
        match std::fs::write(&file, bytes) {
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
    // The name is often a package's own: only its safe form is offered or used.
    let name = &safe_leaf(name);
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
    fn the_handed_over_folder_has_a_random_name_of_its_own() {
        let dir = handed_over_dir();
        let name = dir.file_name().unwrap().to_string_lossy().to_string();
        let expected = format!("{HANDED_OVER_PREFIX}{}-", std::process::id());
        assert!(name.starts_with(&expected), "{name}");
        // The random part is 16 hex digits, so it cannot be set up in advance.
        assert_eq!(name.len(), expected.len() + 16, "{name}");
        assert!(!dir.exists() || dir.is_dir());
        assert_eq!(prepare_handed_over_dir().unwrap(), dir);
        assert!(dir.is_dir());
        assert_eq!(dir, handed_over_dir(), "the same folder for the whole run");
    }

    #[test]
    fn a_folder_made_for_a_name_that_exists_is_refused() {
        let dir = scratch("taken");
        assert!(make_private_dir(&dir).is_err(), "an existing folder is never reused");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn only_folders_of_runs_that_are_over_are_swept() {
        let day = std::time::Duration::from_secs(25 * 3600);
        let fresh = std::time::Duration::from_secs(5);
        let unknown = |_: u32| None;
        // Where the system cannot say, age decides.
        assert!(is_stale("nextm-open-123-abcd", day, unknown));
        assert!(!is_stale("nextm-open-123-abcd", fresh, unknown));
        // Where it can, a running copy's folder is kept however old it is.
        assert!(!is_stale("nextm-open-123-abcd", day, |_| Some(true)));
        assert!(is_stale("nextm-open-123-abcd", fresh, |_| Some(false)));
        // Anything else in the folder is not ours to remove.
        assert!(!is_stale("photos", day, |_| Some(false)));
    }

    #[cfg(windows)]
    #[test]
    fn the_downloaded_from_the_internet_mark_is_carried_to_a_copy() {
        let dir = scratch("motw");
        let (source, copy, plain) = (dir.join("a.iads"), dir.join("a.pdf"), dir.join("b.pdf"));
        for f in [&source, &copy, &plain] {
            std::fs::write(f, b"x").unwrap();
        }
        let stream = |p: &std::path::Path| format!("{}:Zone.Identifier", p.display());
        let mark = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        if std::fs::write(stream(&source), mark).is_err() {
            eprintln!("skipped: streams cannot be made in this folder");
            // Not an NTFS folder: streams cannot be made here.
            return;
        }
        carry_mark(&source, &copy);
        assert_eq!(std::fs::read(stream(&copy)).unwrap(), mark);
        // A source with no mark gives none.
        carry_mark(&plain, &copy);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_package_file_name_cannot_take_a_handed_over_copy_out_of_its_folder() {
        let folder = handed_over_dir();
        for hostile in ["C:evil.pdf", "..\\..\\evil.pdf", "../evil.pdf", "con.pdf", "a:b.pdf", "x/..", "figure 1.pdf"] {
            let made = hand_over(hostile, b"x").unwrap();
            assert_eq!(made.parent().unwrap(), folder, "{hostile:?} left the folder: {made:?}");
            let _ = std::fs::remove_file(made);
        }
        // The same name twice gives two files, not one overwritten.
        let first = hand_over("same.pdf", b"1").unwrap();
        let second = hand_over("same.pdf", b"2").unwrap();
        assert_ne!(first, second);
        assert_eq!(std::fs::read(&first).unwrap(), b"1");
        let _ = std::fs::remove_file(first);
        let _ = std::fs::remove_file(second);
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
