//! Reader for `.iads` packages.
//!
//! Layout: optional "PK" marker, an XML manifest ending at the first zero byte,
//! then every file gzip-compressed and stored back to back in manifest order.
//! See MECHANICS.md ("Package format").

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use crate::xml;

/// What a package says about itself in its header: weapon system, dataset id, date and so on.
#[derive(Clone, Debug, Default)]
pub struct PackageInfo {
    pub weapon_system: String,
    pub dataset_id: String,
    pub pub_date: String,
    pub revision: String,
}

/// One file of the package: its path, where its bytes start in the package file, and sizes.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Path as written in the manifest, with `/` separators.
    pub path: String,
    pub offset: u64,
    pub compressed: u64,
    pub uncompressed: u64,
    pub is_dataset: bool,
}

/// An opened package: the file, its description and the list of its files.
pub struct Package {
    pub file: PathBuf,
    pub info: PackageInfo,
    pub entries: Vec<Entry>,
    lookup: HashMap<String, usize>,
}

/// An error for damaged package data.
fn bad(msg: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.into())
}

/// Lower-case, `/`-separated, with `.` and `..` resolved.
pub fn normalize(path: &str) -> String {
    let path = path.trim().replace('\\', "/");
    let path = path.strip_prefix("package:///").unwrap_or(&path);
    let mut parts: Vec<&str> = Vec::new();
    for p in path.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            p => parts.push(p),
        }
    }
    parts.join("/").to_lowercase()
}

/// The folder part of a path.
pub fn parent_dir(path: &str) -> &str {
    path.rfind('/').map(|i| &path[..i]).unwrap_or("")
}

/// The file name part of a path.
pub fn file_name(path: &str) -> &str {
    path.rsplit(['/', '\\']).next().unwrap_or(path)
}

/// The lower-case extension of a path (empty if none).
pub fn extension(path: &str) -> String {
    file_name(path)
        .rsplit_once('.')
        .map(|(_, e)| e.to_ascii_lowercase())
        .unwrap_or_default()
}

impl Package {
    /// Opens a package file and reads its list of files (the file contents are read on demand).
    pub fn open(file: &Path) -> io::Result<Package> {
        let mut f = File::open(file)?;
        let total = f.metadata()?.len();
        let mut head = Vec::new();
        let mut buf = vec![0u8; 64 * 1024];
        loop {
            let n = f.read(&mut buf)?;
            if n == 0 {
                return Err(bad("This is not an .iads package (no contents list found)."));
            }
            if let Some(p) = buf[..n].iter().position(|&b| b == 0) {
                head.extend_from_slice(&buf[..p]);
                break;
            }
            head.extend_from_slice(&buf[..n]);
            if head.len() > 256 * 1024 * 1024 {
                return Err(bad("This is not an .iads package (contents list is too large)."));
            }
        }
        let base = head.len() as u64 + 1;
        let body: &[u8] = if head.starts_with(b"PK") { &head[2..] } else { &head };
        // The original reader repairs a misspelled tag found in some packages.
        let text = xml::decode(body).replace("Revsion>", "Revision>");
        let doc = xml::parse(&text, &|_| None);
        let root = &doc.root;
        if root.name != "Package" {
            return Err(bad("This is not an .iads package (contents list is missing)."));
        }
        let info = PackageInfo {
            weapon_system: root.child_text("WeaponSystem"),
            dataset_id: root.child_text("DatasetId"),
            pub_date: root.child_text("PubDate"),
            revision: root.child_text("Revision"),
        };
        let mut entries = Vec::new();
        let mut offset = base;
        if let Some(files) = root.child("Files") {
            for pf in files.elements().filter(|e| e.name == "PackageFile") {
                let compressed: u64 = pf
                    .child_text("CompressedLength")
                    .parse()
                    .map_err(|_| bad("Damaged contents list (file length missing)."))?;
                entries.push(Entry {
                    path: pf.child_text("RelativeFilepath").replace('\\', "/"),
                    offset,
                    compressed,
                    uncompressed: pf.child_text("UncompressedLength").parse().unwrap_or(0),
                    is_dataset: pf.child_text("IsDatasetFile") == "true",
                });
                offset += compressed;
            }
        }
        // A "locked" package carries five extra zero bytes at the end.
        if total != offset && total != offset + 5 {
            return Err(bad(
                "Package file cannot be opened. It is either incomplete or corrupt.",
            ));
        }
        let lookup = entries
            .iter()
            .enumerate()
            .map(|(i, e)| (normalize(&e.path), i))
            .collect();
        Ok(Package { file: file.to_path_buf(), info, entries, lookup })
    }

    /// The index of the file at a path.
    pub fn find(&self, path: &str) -> Option<usize> {
        self.lookup.get(&normalize(path)).copied()
    }

    /// Resolve `rel` as written inside the file `from` (a normalized path).
    pub fn resolve(&self, from: &str, rel: &str) -> Option<usize> {
        let rel_n = rel.replace('\\', "/");
        let joined = format!("{}/{}", parent_dir(from), rel_n);
        if let Some(i) = self.find(&joined) {
            return Some(i);
        }
        if let Some(i) = self.find(&rel_n) {
            return Some(i);
        }
        // Some manuals use paths that climb too far or not far enough:
        // fall back to the longest matching tail.
        let want = normalize(rel_n.trim_start_matches(['.', '/']));
        if want.is_empty() {
            return None;
        }
        let tail = format!("/{want}");
        let from_top = parent_dir(from).split('/').next().unwrap_or("");
        let mut best = None;
        for (i, e) in self.entries.iter().enumerate() {
            let n = normalize(&e.path);
            if n.ends_with(&tail) {
                if n.starts_with(from_top) {
                    return Some(i);
                }
                best.get_or_insert(i);
            }
        }
        best
    }

    /// The contents of a file, unpacked.
    pub fn read(&self, index: usize) -> io::Result<Vec<u8>> {
        self.read_with(index, false)
    }

    /// Like `read`, but a file whose packed copy stops early gives what came
    /// out before it stopped: enough for most of a picture.
    pub fn read_partial(&self, index: usize) -> io::Result<Vec<u8>> {
        self.read_with(index, true)
    }

    /// Reads a file's bytes; with `partial`, a damaged copy gives what could be read.
    fn read_with(&self, index: usize, partial: bool) -> io::Result<Vec<u8>> {
        let e = self.entries.get(index).ok_or_else(|| bad("No such file"))?;
        let mut f = File::open(&self.file)?;
        f.seek(SeekFrom::Start(e.offset))?;
        let mut raw = vec![0u8; e.compressed as usize];
        f.read_exact(&mut raw)?;
        // The size in the contents list is only a hint.
        let mut out = Vec::with_capacity(e.uncompressed.min(64 << 20) as usize);
        match flate2::read::GzDecoder::new(&raw[..]).read_to_end(&mut out) {
            Err(e) if !(partial && !out.is_empty()) => Err(e),
            _ => Ok(out),
        }
    }

    /// The contents of the file at a path, if it is there and reads.
    pub fn read_path(&self, path: &str) -> Option<Vec<u8>> {
        self.read(self.find(path)?).ok()
    }
}
