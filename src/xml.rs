//! A small, forgiving XML reader for technical-manual files. It understands the
//! parts of a DTD that these manuals rely on: entity declarations that name
//! graphic files, text entities, and included entity files.

use std::collections::HashMap;

// ---- The tree a page is read into ----

/// One piece of content inside an element: a nested element or a run of text.
#[derive(Debug, Clone)]
pub enum Node {
    Elem(Elem),
    Text(String),
}

/// An element: its tag name, its attributes in the order written, and what it holds.
#[derive(Debug, Clone, Default)]
pub struct Elem {
    pub name: String,
    pub attrs: Vec<(String, String)>,
    pub children: Vec<Node>,
}

impl Elem {
    /// The value of the attribute with this name, if the element has one.
    pub fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|a| a.0 == name).map(|a| a.1.as_str())
    }
    /// The child elements only (text between them is skipped), in order.
    pub fn elements(&self) -> impl Iterator<Item = &Elem> {
        self.children.iter().filter_map(|n| match n {
            Node::Elem(e) => Some(e),
            Node::Text(_) => None,
        })
    }
    /// The first child element with this name.
    pub fn child(&self, name: &str) -> Option<&Elem> {
        self.elements().find(|e| e.name == name)
    }
    /// Text of the first child element with this name, trimmed.
    pub fn child_text(&self, name: &str) -> String {
        self.child(name).map(|e| e.text()).unwrap_or_default()
    }
    /// All text below this element with whitespace collapsed.
    pub fn text(&self) -> String {
        let mut s = String::new();
        self.collect_text(&mut s);
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    /// Adds all the text below this element, children included, to `out`.
    fn collect_text(&self, out: &mut String) {
        for c in &self.children {
            match c {
                Node::Text(t) => out.push_str(t),
                Node::Elem(e) => {
                    e.collect_text(out);
                    out.push(' ');
                }
            }
        }
    }
    /// True if the element itself (not only its children) holds some non-blank text.
    pub fn has_direct_text(&self) -> bool {
        self.children
            .iter()
            .any(|n| matches!(n, Node::Text(t) if !t.trim().is_empty()))
    }
    /// First element with this name anywhere below (depth first).
    pub fn find(&self, name: &str) -> Option<&Elem> {
        for e in self.elements() {
            if e.name == name {
                return Some(e);
            }
            if let Some(f) = e.find(name) {
                return Some(f);
            }
        }
        None
    }
}

// ---- Reading the bytes of a file ----

/// What a read produces: the root element, and the picture names the page declares.
pub struct Doc {
    pub root: Elem,
    /// External entities (graphic names) to the file path they point at.
    pub entities: HashMap<String, String>,
}

/// Decode bytes using the encoding the XML declaration or byte-order mark names.
pub fn decode(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(&bytes[3..]).into_owned();
    }
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        let le = bytes[0] == 0xFF;
        let units: Vec<u16> = bytes[2..]
            .chunks_exact(2)
            .map(|c| {
                if le {
                    u16::from_le_bytes([c[0], c[1]])
                } else {
                    u16::from_be_bytes([c[0], c[1]])
                }
            })
            .collect();
        return String::from_utf16_lossy(&units);
    }
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(120)]).to_ascii_lowercase();
    let latin = head.contains("iso-8859-1") || head.contains("windows-1252");
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        Err(_) if latin || !head.contains("utf-8") => {
            bytes.iter().map(|&b| cp1252(b)).collect()
        }
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The character that byte `b` stands for in Windows-1252, which older manuals use.
fn cp1252(b: u8) -> char {
    // Windows-1252 differs from Latin-1 only in 0x80 to 0x9F; these are those 32 characters.
    const HIGH: [char; 32] = [
        '€', ' ', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', ' ', 'Ž', ' ', ' ', '‘',
        '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', ' ', 'ž', 'Ÿ',
    ];
    if (0x80..0xA0).contains(&b) {
        HIGH[(b - 0x80) as usize]
    } else {
        b as char
    }
}

// ---- Entities (`&name;`) ----

/// The text for a built-in entity name such as `amp` or `deg`; `None` if it is not known.
fn named_entity(name: &str) -> Option<&'static str> {
    Some(match name {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "apos" => "'",
        "nbsp" => "\u{a0}",
        "deg" => "°",
        "plusmn" | "pm" => "±",
        "times" => "×",
        "divide" => "÷",
        "mdash" => "—",
        "ndash" => "–",
        "hyphen" => "-",
        "minus" => "−",
        "reg" => "®",
        "copy" => "©",
        "trade" => "™",
        "ldquo" => "“",
        "rdquo" => "”",
        "lsquo" => "‘",
        "rsquo" => "’",
        "bull" => "•",
        "micro" => "µ",
        "mu" => "μ",
        "Omega" | "ohm" => "Ω",
        "Delta" => "Δ",
        "pi" => "π",
        "le" => "≤",
        "ge" => "≥",
        "ne" => "≠",
        "sect" => "§",
        "para" => "¶",
        "hellip" => "…",
        "middot" => "·",
        "prime" => "′",
        "Prime" => "″",
        "rarr" => "→",
        "larr" => "←",
        "uarr" => "↑",
        "darr" => "↓",
        "frac12" => "½",
        "frac14" => "¼",
        "frac34" => "¾",
        "sup1" => "¹",
        "sup2" => "²",
        "sup3" => "³",
        "check" => "✓",
        "squ" => "□",
        "squf" => "■",
        "emsp" => "\u{2003}",
        "ensp" => "\u{2002}",
        "thinsp" => "\u{2009}",
        "cent" => "¢",
        "pound" => "£",
        "acute" => "´",
        "iexcl" => "¡",
        "eacute" => "é",
        _ => return LONG_LIST.iter().find(|(n, _)| *n == name).map(|(_, v)| *v),
    })
}

/// More names a manual may use: Greek letters (the HTML names such as `Sigma`, `alpha`
/// and `beta`, and the older `sgr`/`Sgr` style), arrows, mathematical signs, and the
/// accented letters of Western European languages. Checked after the short list above.
const LONG_LIST: &[(&str, &str)] = &[
    // Greek capitals.
    ("Alpha", "Α"), ("Beta", "Β"), ("Gamma", "Γ"), ("Epsilon", "Ε"), ("Zeta", "Ζ"),
    ("Eta", "Η"), ("Theta", "Θ"), ("Iota", "Ι"), ("Kappa", "Κ"), ("Lambda", "Λ"),
    ("Mu", "Μ"), ("Nu", "Ν"), ("Xi", "Ξ"), ("Omicron", "Ο"), ("Pi", "Π"), ("Rho", "Ρ"),
    ("Sigma", "Σ"), ("Tau", "Τ"), ("Upsilon", "Υ"), ("Phi", "Φ"), ("Chi", "Χ"), ("Psi", "Ψ"),
    // Greek small letters.
    ("alpha", "α"), ("beta", "β"), ("gamma", "γ"), ("delta", "δ"), ("epsilon", "ε"),
    ("zeta", "ζ"), ("eta", "η"), ("theta", "θ"), ("iota", "ι"), ("kappa", "κ"),
    ("lambda", "λ"), ("nu", "ν"), ("xi", "ξ"), ("omicron", "ο"), ("rho", "ρ"),
    ("sigmaf", "ς"), ("sigma", "σ"), ("tau", "τ"), ("upsilon", "υ"), ("phi", "φ"),
    ("chi", "χ"), ("psi", "ψ"), ("omega", "ω"), ("thetasym", "ϑ"), ("upsih", "ϒ"),
    ("piv", "ϖ"), ("epsi", "ε"), ("epsiv", "ε"), ("thetav", "ϑ"), ("phiv", "ϕ"),
    ("phis", "φ"), ("sigmav", "ς"), ("rhov", "ϱ"), ("kappav", "ϰ"),
    // The older Greek names: `agr` is alpha, `Agr` is Alpha, and so on.
    ("agr", "α"), ("bgr", "β"), ("ggr", "γ"), ("dgr", "δ"), ("egr", "ε"), ("zgr", "ζ"),
    ("eegr", "η"), ("thgr", "θ"), ("igr", "ι"), ("kgr", "κ"), ("lgr", "λ"), ("mgr", "μ"),
    ("ngr", "ν"), ("xgr", "ξ"), ("ogr", "ο"), ("pgr", "π"), ("rgr", "ρ"), ("sgr", "σ"),
    ("tgr", "τ"), ("ugr", "υ"), ("phgr", "φ"), ("khgr", "χ"), ("psgr", "ψ"), ("ohgr", "ω"),
    ("Agr", "Α"), ("Bgr", "Β"), ("Ggr", "Γ"), ("Dgr", "Δ"), ("Egr", "Ε"), ("Zgr", "Ζ"),
    ("EEgr", "Η"), ("THgr", "Θ"), ("Igr", "Ι"), ("Kgr", "Κ"), ("Lgr", "Λ"), ("Mgr", "Μ"),
    ("Ngr", "Ν"), ("Xgr", "Ξ"), ("Ogr", "Ο"), ("Pgr", "Π"), ("Rgr", "Ρ"), ("Sgr", "Σ"),
    ("Tgr", "Τ"), ("Ugr", "Υ"), ("PHgr", "Φ"), ("KHgr", "Χ"), ("PSgr", "Ψ"), ("OHgr", "Ω"),
    // Signs and arrows.
    ("plus", "+"), ("dash", "-"), ("harr", "↔"), ("lArr", "⇐"), ("rArr", "⇒"), ("hArr", "⇔"),
    ("uArr", "⇑"), ("dArr", "⇓"), ("crarr", "↵"), ("lowast", "∗"), ("radic", "√"),
    ("infin", "∞"), ("asymp", "≈"), ("equiv", "≡"), ("sum", "∑"), ("prod", "∏"),
    ("part", "∂"), ("nabla", "∇"), ("int", "∫"), ("there4", "∴"), ("sim", "∼"),
    ("cong", "≅"), ("prop", "∝"), ("perp", "⊥"), ("ang", "∠"), ("and", "∧"), ("or", "∨"),
    ("cap", "∩"), ("cup", "∪"), ("sub", "⊂"), ("sup", "⊃"), ("sube", "⊆"), ("supe", "⊇"),
    ("empty", "∅"), ("isin", "∈"), ("notin", "∉"), ("forall", "∀"), ("exist", "∃"),
    ("lang", "⟨"), ("rang", "⟩"), ("laquo", "«"), ("raquo", "»"), ("lsaquo", "‹"),
    ("rsaquo", "›"), ("sbquo", "‚"), ("bdquo", "„"), ("dagger", "†"), ("Dagger", "‡"),
    ("permil", "‰"), ("euro", "€"), ("yen", "¥"), ("curren", "¤"), ("brvbar", "¦"),
    ("ordm", "º"), ("ordf", "ª"), ("macr", "¯"), ("uml", "¨"), ("cedil", "¸"),
    ("shy", "\u{ad}"), ("circ", "ˆ"), ("tilde", "˜"), ("fnof", "ƒ"), ("oline", "‾"),
    ("frasl", "⁄"), ("loz", "◊"), ("spades", "♠"), ("clubs", "♣"), ("hearts", "♥"),
    ("diams", "♦"), ("hearts", "♥"), ("not", "¬"), ("frac13", "⅓"), ("frac23", "⅔"),
    ("frac18", "⅛"), ("frac38", "⅜"), ("frac58", "⅝"), ("frac78", "⅞"),
    // Accented letters.
    ("Agrave", "À"), ("Aacute", "Á"), ("Acirc", "Â"), ("Atilde", "Ã"), ("Auml", "Ä"),
    ("Aring", "Å"), ("AElig", "Æ"), ("Ccedil", "Ç"), ("Egrave", "È"), ("Eacute", "É"),
    ("Ecirc", "Ê"), ("Euml", "Ë"), ("Igrave", "Ì"), ("Iacute", "Í"), ("Icirc", "Î"),
    ("Iuml", "Ï"), ("ETH", "Ð"), ("Ntilde", "Ñ"), ("Ograve", "Ò"), ("Oacute", "Ó"),
    ("Ocirc", "Ô"), ("Otilde", "Õ"), ("Ouml", "Ö"), ("Oslash", "Ø"), ("Ugrave", "Ù"),
    ("Uacute", "Ú"), ("Ucirc", "Û"), ("Uuml", "Ü"), ("Yacute", "Ý"), ("THORN", "Þ"),
    ("szlig", "ß"), ("agrave", "à"), ("aacute", "á"), ("acirc", "â"), ("atilde", "ã"),
    ("auml", "ä"), ("aring", "å"), ("aelig", "æ"), ("ccedil", "ç"), ("egrave", "è"),
    ("ecirc", "ê"), ("euml", "ë"), ("igrave", "ì"), ("iacute", "í"), ("icirc", "î"),
    ("iuml", "ï"), ("eth", "ð"), ("ntilde", "ñ"), ("ograve", "ò"), ("oacute", "ó"),
    ("ocirc", "ô"), ("otilde", "õ"), ("ouml", "ö"), ("oslash", "ø"), ("ugrave", "ù"),
    ("uacute", "ú"), ("ucirc", "û"), ("uuml", "ü"), ("yacute", "ý"), ("thorn", "þ"),
    ("yuml", "ÿ"), ("iquest", "¿"),
];

/// Writes `s` to `out` with every `&...;` replaced: numbers, built-in names, then the
/// page's own text entities (which may use each other, up to a few levels deep). Unknown
/// names are kept as written.
fn unescape(s: &str, dtd: &Dtd, out: &mut String, depth: u8) {
    let mut rest = s;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        rest = &rest[amp..];
        let semi = rest.bytes().take(48).position(|b| b == b';');
        let Some(semi) = semi else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..semi];
        if let Some(num) = name.strip_prefix('#') {
            let code = match num.strip_prefix(['x', 'X']) {
                Some(h) => u32::from_str_radix(h, 16).ok(),
                None => num.parse().ok(),
            };
            if let Some(c) = code.and_then(char::from_u32) {
                out.push(c);
            }
        } else if let Some(v) = named_entity(name) {
            out.push_str(v);
        } else if let Some(v) = dtd.texts.get(name) {
            // Each use is charged to the page's allowance, so names that hold names that
            // hold names cannot grow into more text than a page could ever need.
            if depth < 4 && dtd.charge(v.len()) {
                unescape(v, dtd, out, depth + 1);
            }
        } else {
            out.push_str(&rest[..=semi]);
        }
        rest = &rest[semi + 1..];
    }
    out.push_str(rest);
}

// ---- The DTD (declarations at the top of a page) ----

/// What a page's `<!DOCTYPE ...>` declares: files an entity names, text entities, and
/// parameter entities (`%name;`) that pull in further declaration files.
#[derive(Clone)]
struct Dtd {
    external: HashMap<String, String>,
    texts: HashMap<String, String>,
    params: HashMap<String, String>,
    /// What is left of the page's allowance of text made by entities (shared with the
    /// files it includes).
    budget: std::rc::Rc<std::cell::Cell<usize>>,
}

/// The most text that the entities of one page (and the files it includes) may make
/// between them: 16 MB. A real page uses a few kilobytes.
const EXPANSION_BUDGET: usize = 16 << 20;

impl Default for Dtd {
    fn default() -> Dtd {
        Dtd {
            external: HashMap::new(),
            texts: HashMap::new(),
            params: HashMap::new(),
            budget: std::rc::Rc::new(std::cell::Cell::new(EXPANSION_BUDGET)),
        }
    }
}

impl Dtd {
    /// Takes `n` bytes (at least one) from the allowance; false, taking nothing, if
    /// there is not enough left.
    fn charge(&self, n: usize) -> bool {
        let n = n.max(1);
        match self.budget.get().checked_sub(n) {
            Some(left) => {
                self.budget.set(left);
                true
            }
            None => false,
        }
    }
}

/// Splits a quoted string off the front of `s`: returns (the text inside, the rest).
fn quoted(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start();
    let q = s.chars().next()?;
    if q != '"' && q != '\'' {
        return None;
    }
    let end = s[1..].find(q)? + 1;
    Some((&s[1..end], &s[end + 1..]))
}

impl Dtd {
    /// Reads declarations from `src`, following `%name;` includes through `load`.
    /// `depth` stops runaway includes.
    fn read(&mut self, src: &str, load: &dyn Fn(&str) -> Option<Vec<u8>>, depth: u8) {
        let mut i = 0;
        let b = src.as_bytes();
        while i < b.len() {
            if src[i..].starts_with("<!--") {
                i = src[i + 4..].find("-->").map(|e| i + 4 + e + 3).unwrap_or(b.len());
            } else if src[i..].starts_with("<!ENTITY") {
                // Find the closing '>' outside quotes.
                let mut j = i + 8;
                let mut q = 0u8;
                while j < b.len() {
                    let c = b[j];
                    if q != 0 {
                        if c == q {
                            q = 0;
                        }
                    } else if c == b'"' || c == b'\'' {
                        q = c;
                    } else if c == b'>' {
                        break;
                    }
                    j += 1;
                }
                self.declare(&src[i + 8..j.min(b.len())]);
                i = j + 1;
            } else if b[i] == b'%' {
                let end = src[i..].find(';').filter(|&e| e < 64);
                if let Some(e) = end {
                    let name = &src[i + 1..i + e];
                    if depth < 3 {
                        if let Some(path) = self.params.get(name).cloned() {
                            if let Some(bytes) = load(&path) {
                                let text = decode(&bytes);
                                self.read(&text, load, depth + 1);
                            }
                        }
                    }
                    i += e + 1;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
                while i < b.len() && !src.is_char_boundary(i) {
                    i += 1;
                }
            }
        }
    }

    /// Records one `<!ENTITY ...>` declaration: a file (SYSTEM/PUBLIC), or a text value.
    fn declare(&mut self, decl: &str) {
        let mut d = decl.trim_start();
        let param = d.starts_with('%');
        if param {
            d = d[1..].trim_start();
        }
        let Some(sp) = d.find(char::is_whitespace) else { return };
        let (name, rest) = d.split_at(sp);
        let rest = rest.trim_start();
        let path = if let Some(r) = rest.strip_prefix("SYSTEM") {
            quoted(r).map(|q| q.0)
        } else if let Some(r) = rest.strip_prefix("PUBLIC") {
            quoted(r).and_then(|(_, r)| quoted(r)).map(|q| q.0)
        } else {
            if let Some((v, _)) = quoted(rest) {
                if !param {
                    self.texts.entry(name.to_string()).or_insert_with(|| v.to_string());
                }
            }
            return;
        };
        let Some(path) = path else { return };
        let table = if param { &mut self.params } else { &mut self.external };
        table.entry(name.to_string()).or_insert_with(|| path.to_string());
    }
}

/// Parse `src`. `load` fetches included entity files by the path written in the DTD.

// ---- The parser ----

pub fn parse(src: &str, load: &dyn Fn(&str) -> Option<Vec<u8>>) -> Doc {
    parse_inner(src, load, Dtd::default(), 0)
}

/// Files an included entity may hold as text (the others are pictures, named
/// in attributes and never written into the text).
fn is_text_entity(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or(path);
    match name.rsplit_once('.') {
        Some((_, ext)) => matches!(
            ext.to_ascii_lowercase().as_str(),
            "ent" | "xml" | "sgm" | "sgml" | "txt" | "frag"
        ),
        None => true,
    }
}

/// Text that writes `&name;` for an included file reads as that file's content.
fn text_nodes(
    text: &str,
    dtd: &Dtd,
    load: &dyn Fn(&str) -> Option<Vec<u8>>,
    depth: u8,
) -> Vec<Node> {
    let mut nodes = Vec::new();
    let mut plain = String::new();
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        let tail = &rest[amp..];
        let semi = tail.bytes().take(48).position(|b| b == b';');
        let name = semi.map(|s| &tail[1..s]);
        let path = name
            .filter(|n| !dtd.texts.contains_key(*n) && named_entity(n).is_none())
            .and_then(|n| dtd.external.get(n))
            .filter(|p| is_text_entity(p));
        let fragment = match path {
            Some(p) if depth < 4 => load(p).filter(|b| dtd.charge(b.len())),
            _ => None,
        };
        let Some(bytes) = fragment else {
            // Not an included file: leave it for the ordinary entity rules.
            let upto = semi.map(|s| amp + s + 1).unwrap_or(amp + 1);
            unescape(&rest[..upto], &dtd, &mut plain, 0);
            rest = &rest[upto..];
            continue;
        };
        unescape(&rest[..amp], &dtd, &mut plain, 0);
        if !plain.is_empty() {
            nodes.push(Node::Text(std::mem::take(&mut plain)));
        }
        let wrapped = format!("<fragment>{}</fragment>", decode(&bytes));
        let sub = parse_inner(&wrapped, load, dtd.clone(), depth + 1);
        nodes.extend(sub.root.children);
        rest = &tail[semi.unwrap() + 1..];
    }
    unescape(rest, &dtd, &mut plain, 0);
    if !plain.is_empty() {
        nodes.push(Node::Text(plain));
    }
    nodes
}

/// The parser proper. Walks the text once, keeping a stack of the elements still open.
/// It never fails: damaged input gives as much of a tree as can be read.
fn parse_inner(src: &str, load: &dyn Fn(&str) -> Option<Vec<u8>>, base: Dtd, depth: u8) -> Doc {
    let mut dtd = base;
    let mut stack: Vec<Elem> = vec![Elem::default()];
    let b = src.as_bytes();
    let mut i = 0;
    while i < b.len() {
        // Text between tags: added to the open element with entities expanded.
        if b[i] != b'<' {
            let end = src[i..].find('<').map(|e| i + e).unwrap_or(b.len());
            if stack.len() > 1 {
                for n in text_nodes(&src[i..end], &dtd, load, depth) {
                    match n {
                        Node::Text(t) => push_text(stack.last_mut().unwrap(), t),
                        other => stack.last_mut().unwrap().children.push(other),
                    }
                }
            }
            i = end;
            continue;
        }
        let rest = &src[i..];
        // A comment: skipped.
        if rest.starts_with("<!--") {
            i += rest[4..].find("-->").map(|e| e + 7).unwrap_or(rest.len());
        // A CDATA section: kept as plain text.
        } else if rest.starts_with("<![CDATA[") {
            let end = rest[9..].find("]]>").unwrap_or(rest.len() - 9);
            if let Some(top) = stack.last_mut() {
                push_text(top, rest[9..9 + end].to_string());
            }
            i += 9 + end + 3;
        // The DOCTYPE: skipped, but its inner declarations are read for entities.
        } else if rest.starts_with("<!DOCTYPE") {
            // Skip to the matching '>' keeping the internal subset.
            let bytes = rest.as_bytes();
            let mut j = 9;
            let mut q = 0u8;
            let mut sub_start = 0;
            let mut sub_end = 0;
            let mut in_sub = false;
            while j < bytes.len() {
                let c = bytes[j];
                if q != 0 {
                    if c == q {
                        q = 0;
                    }
                } else if in_sub && bytes[j..].starts_with(b"<!--") {
                    j += rest[j + 4..].find("-->").map(|e| e + 6).unwrap_or(0);
                } else if c == b'"' || c == b'\'' {
                    q = c;
                } else if c == b'[' {
                    in_sub = true;
                    sub_start = j + 1;
                } else if c == b']' {
                    in_sub = false;
                    sub_end = j;
                } else if c == b'>' && !in_sub {
                    break;
                }
                j += 1;
            }
            if sub_end > sub_start {
                dtd.read(&rest[sub_start..sub_end], load, 0);
            }
            i += j + 1;
        // A processing instruction (`<?...?>`): skipped.
        } else if rest.starts_with("<?") {
            i += rest.find("?>").map(|e| e + 2).unwrap_or(rest.len());
        // Any other `<!...>` declaration: skipped.
        } else if rest.starts_with("<!") {
            i += rest.find('>').map(|e| e + 1).unwrap_or(rest.len());
        // An end tag: closes the matching open element (and any left open inside it).
        } else if rest.starts_with("</") {
            // Text that stops inside an end tag has no `>`: the tag runs to the end.
            let end = rest.find('>').unwrap_or(rest.len());
            let name = rest[2..end].trim();
            if let Some(pos) = stack.iter().rposition(|e| e.name == name) {
                if pos > 0 {
                    while stack.len() > pos {
                        let e = stack.pop().unwrap();
                        stack.last_mut().unwrap().children.push(Node::Elem(e));
                    }
                }
            }
            i += (end + 1).min(rest.len());
        } else {
            // Start tag.
            let bytes = rest.as_bytes();
            let mut j = 1;
            while j < bytes.len()
                && !bytes[j].is_ascii_whitespace()
                && bytes[j] != b'>'
                && bytes[j] != b'/'
            {
                j += 1;
            }
            if j == 1 {
                push_text(stack.last_mut().unwrap(), "<".into());
                i += 1;
                continue;
            }
            let mut elem = Elem { name: rest[1..j].to_string(), ..Default::default() };
            let mut empty = false;
            loop {
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j >= bytes.len() {
                    break;
                }
                if bytes[j] == b'>' {
                    j += 1;
                    break;
                }
                if bytes[j] == b'/' {
                    empty = true;
                    j += 1;
                    continue;
                }
                let start = j;
                while j < bytes.len()
                    && bytes[j] != b'='
                    && bytes[j] != b'>'
                    && bytes[j] != b'/'
                    && !bytes[j].is_ascii_whitespace()
                {
                    j += 1;
                }
                if j == start {
                    j += 1;
                    continue;
                }
                let name = &rest[start..j];
                while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                    j += 1;
                }
                if j < bytes.len() && bytes[j] == b'=' {
                    j += 1;
                    while j < bytes.len() && bytes[j].is_ascii_whitespace() {
                        j += 1;
                    }
                    if j < bytes.len() && (bytes[j] == b'"' || bytes[j] == b'\'') {
                        let q = bytes[j];
                        let vs = j + 1;
                        let mut ve = vs;
                        while ve < bytes.len() && bytes[ve] != q {
                            ve += 1;
                        }
                        let mut v = String::new();
                        unescape(&rest[vs..ve], &dtd, &mut v, 0);
                        elem.attrs.push((name.to_string(), v));
                        j = (ve + 1).min(bytes.len());
                    }
                }
            }
            if empty {
                stack.last_mut().unwrap().children.push(Node::Elem(elem));
            } else {
                stack.push(elem);
            }
            // Very deep nesting only happens in damaged files.
            if stack.len() > 200 {
                let e = stack.pop().unwrap();
                stack.last_mut().unwrap().children.push(Node::Elem(e));
            }
            i += j;
        }
        while i < b.len() && !src.is_char_boundary(i) {
            i += 1;
        }
    }
    // Anything still open at the end of the file is closed.
    while stack.len() > 1 {
        let e = stack.pop().unwrap();
        stack.last_mut().unwrap().children.push(Node::Elem(e));
    }
    let top = stack.pop().unwrap();
    // The first element is the root.
    let root = top
        .children
        .into_iter()
        .find_map(|n| match n {
            Node::Elem(e) => Some(e),
            _ => None,
        })
        .unwrap_or_default();
    Doc { root, entities: dtd.external }
}

/// Adds text to an element, joining it to the text just before so there is one run.
fn push_text(elem: &mut Elem, text: String) {
    if let Some(Node::Text(t)) = elem.children.last_mut() {
        t.push_str(&text);
    } else {
        elem.children.push(Node::Text(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text_of(e: &Elem) -> String {
        e.text()
    }

    #[test]
    fn an_included_file_written_in_the_text_reads_as_its_content() {
        let page = r#"<?xml version="1.0"?>
<!DOCTYPE doc [
<!ENTITY w1 SYSTEM "..\entities\w1.ent">
<!ENTITY pic SYSTEM "..\graphics\a.cgm">
]>
<doc><warning id="a">&w1; </warning><para>Fish &amp; chips</para></doc>"#;
        let load = |path: &str| -> Option<Vec<u8>> {
            path.ends_with("w1.ent").then(|| {
                b"<icon-set boardno=\"pic\" /><trim.para>Remove\nrings.</trim.para>".to_vec()
            })
        };
        let doc = parse(page, &load);
        let warning = doc.root.find("warning").expect("warning");
        let para = warning.find("trim.para").expect("the included text is in the warning");
        assert_eq!(text_of(para), "Remove rings.");
        // Its picture name still resolves through the page's own declarations.
        assert!(warning.find("icon-set").and_then(|i| i.attr("boardno")).is_some());
        assert!(doc.entities.contains_key("pic"));
        assert_eq!(text_of(doc.root.find("para").unwrap()), "Fish & chips");
    }

    #[test]
    fn greek_letters_and_signs_are_written_out() {
        let doc = parse(
            "<d><p>&Sigma;P and &Delta;T &alpha; &beta; &Alpha; &sgr; &plus; &dash; &harr;</p></d>",
            &|_| None,
        );
        let text = text_of(doc.root.find("p").unwrap());
        assert_eq!(text, "ΣP and ΔT α β Α σ + - ↔");
        // Names in the contents list are written as attributes.
        let doc = parse("<d><tocEntry title=\"&Sigma;F and &beta;\"/></d>", &|_| None);
        assert_eq!(doc.root.find("tocEntry").unwrap().attr("title"), Some("ΣF and β"));
    }

    #[test]
    fn a_page_of_nested_entities_cannot_expand_without_limit() {
        // Each name is ten of the one before: `&a3;` is 100 000 letters. A few thousand of
        // them would be hundreds of millions.
        let mut dtd = format!("<!ENTITY a0 \"{}\">", "abcdefghij".repeat(10));
        for n in 1..4 {
            dtd.push_str(&format!("<!ENTITY a{n} \"{}\">", format!("&a{};", n - 1).repeat(10)));
        }
        let page = format!("<!DOCTYPE d [{dtd}]><d><p>{}</p></d>", "&a3;".repeat(3000));
        let started = std::time::Instant::now();
        let doc = parse(&page, &|_| None);
        let text = text_of(doc.root.find("p").unwrap());
        assert!(text.len() <= 64 << 20, "{} bytes", text.len());
        assert!(started.elapsed().as_secs() < 20, "took {:?}", started.elapsed());
        // Ordinary use of the same names is untouched.
        let small = parse(&format!("<!DOCTYPE d [{dtd}]><d><p>&a2;</p></d>"), &|_| None);
        assert_eq!(text_of(small.root.find("p").unwrap()).len(), 10_000);
    }

    #[test]
    fn xml_that_ends_inside_an_end_tag_is_read_not_crashed_on() {
        for src in ["<a>text</", "<a>text</é", "<a><b>x</b></", "</", "<a></a></", "<a>x</b"] {
            let doc = parse(src, &|_| None);
            let _ = doc.root.text();
        }
        let doc = parse("<a>text</", &|_| None);
        assert_eq!(text_of(&doc.root), "text");
    }

    #[test]
    fn a_missing_included_file_leaves_the_page_readable() {
        let page = "<!DOCTYPE d [<!ENTITY w1 SYSTEM \"w1.ent\">]><d><p>a &w1; b</p></d>";
        let doc = parse(page, &|_| None);
        assert!(text_of(doc.root.find("p").unwrap()).starts_with("a "));
    }
}
