//! Search over a prepared index. Match rules follow the original reader
//! (see MECHANICS.md, "Search"): case-insensitive; words shorter than four
//! characters must match a whole word; longer words may match inside a word; a
//! quoted search is a phrase. Added here: "all words" matching, and limits by
//! section, work-package type, maintenance level, kind of text and
//! configuration that are applied before searching.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use memchr::memmem;

use crate::manual::{kind, Index};

pub const SHORT_WORD: usize = 4;
/// Words shown before and after a match in a preview.
pub const SNIPPET_WORDS: usize = 15;
const MAX_SNIPPETS: usize = 10;
/// A page's score is its whole-term matches times this, plus its other matches.
const FULL_HIT_WEIGHT: u32 = 10_000;

// ---- Search terms and limits ----

/// How the words of a search combine: all of them, any of them, or as an exact phrase.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    AllWords,
    AnyWord,
    Phrase,
}

/// A search: its text, mode, and the limits that narrow it (kind of text, section, level, category).
#[derive(Debug, Clone, Default)]
pub struct Query {
    pub text: String,
    pub mode: Mode,
    /// Bit per `kind`; 0 means every kind.
    pub kinds: u16,
    /// Bit per work-package category; 0 means every category.
    pub categories: u16,
    /// Maintenance level; empty means any.
    pub level: String,
    /// Only these documents (section, work package or configuration limit).
    pub docs: Option<HashSet<u32>>,
}

/// A short preview of a match: the block, kind and text, with the matched ranges.
#[derive(Debug, Clone)]
pub struct Snippet {
    pub block: u32,
    pub kind: u8,
    pub text: String,
    pub marks: Vec<Range<usize>>,
}

/// One page that matched: its score and how many matches it holds.
#[derive(Debug, Clone)]
pub struct DocHit {
    pub doc: u32,
    pub score: u32,
    pub count: u32,
    pub snippets: Vec<Snippet>,
}

/// The outcome of a search: pages best first, previews, and counts per category for the limit buttons.
#[derive(Debug, Default)]
pub struct Results {
    pub hits: Vec<DocHit>,
    /// Matching documents per category, ignoring the category limit.
    pub by_category: [u32; 9],
    pub total_matches: u32,
}

/// The words (or the phrase) a query looks for, lower-cased.
pub fn terms(text: &str, mode: Mode) -> (Vec<String>, bool) {
    let t = text.trim();
    let quoted = t.len() > 1 && t.starts_with('"') && t.ends_with('"');
    let cleaned = t.replace('"', " ").to_ascii_lowercase();
    let mut words: Vec<String> = Vec::new();
    for w in cleaned.split_whitespace() {
        if !words.iter().any(|x| x == w) || quoted || mode == Mode::Phrase {
            words.push(w.to_string());
        }
    }
    (words, quoted || mode == Mode::Phrase)
}

// ---- Matching ----

/// True for letters, digits, underscore and non-ASCII bytes (the parts of a word).
fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b >= 0x80
}

/// True if a match sits between word boundaries.
fn bounded(hay: &[u8], at: usize, len: usize) -> bool {
    (at == 0 || !is_word(hay[at - 1])) && (at + len >= hay.len() || !is_word(hay[at + len]))
}

/// Positions of one word.
fn find_word(hay: &[u8], word: &str, mut hit: impl FnMut(usize, usize)) {
    let needle = word.as_bytes();
    let whole = word.chars().count() < SHORT_WORD;
    for at in memmem::find_iter(hay, needle) {
        if !whole || bounded(hay, at, needle.len()) {
            hit(at, needle.len());
        }
    }
}

/// Positions of a phrase: whole words, with any amount of space between them.
fn find_phrase(hay: &[u8], words: &[String], mut hit: impl FnMut(usize, usize)) {
    let Some(first) = words.first() else { return };
    'next: for at in memmem::find_iter(hay, first.as_bytes()) {
        let mut end = at + first.len();
        for w in &words[1..] {
            while end < hay.len() && hay[end] == b' ' {
                end += 1;
            }
            if !hay[end..].starts_with(w.as_bytes()) {
                continue 'next;
            }
            end += w.len();
        }
        if bounded(hay, at, end - at) {
            hit(at, end - at);
        }
    }
}

/// Match ranges inside one piece of text (used to highlight pages).
pub fn highlight(text: &str, words: &[String], phrase: bool) -> Vec<Range<usize>> {
    let lower = text.to_ascii_lowercase();
    let mut marks = Vec::new();
    if phrase {
        find_phrase(lower.as_bytes(), words, |a, n| marks.push(a..a + n));
    } else {
        for w in words {
            find_word(lower.as_bytes(), w, |a, n| marks.push(a..a + n));
        }
    }
    merge(marks)
}

/// Joins overlapping or touching match ranges.
fn merge(mut marks: Vec<Range<usize>>) -> Vec<Range<usize>> {
    marks.sort_by_key(|r| r.start);
    let mut out: Vec<Range<usize>> = Vec::with_capacity(marks.len());
    for m in marks {
        match out.last_mut() {
            Some(l) if m.start <= l.end => l.end = l.end.max(m.end),
            _ => out.push(m),
        }
    }
    out
}

/// Cuts a preview around the first match, with some words either side.
fn snippet(text: &str, marks: &[Range<usize>]) -> (String, Vec<Range<usize>>) {
    let first = marks.first().map(|m| m.start).unwrap_or(0);
    let mut start = 0;
    let mut spaces = 0;
    for (i, c) in text[..first].char_indices().rev() {
        if c == ' ' {
            spaces += 1;
            if spaces > SNIPPET_WORDS {
                start = i + 1;
                break;
            }
        }
    }
    let mut end = text.len();
    spaces = 0;
    for (i, c) in text[first..].char_indices() {
        if c == ' ' {
            spaces += 1;
            if spaces > SNIPPET_WORDS {
                end = first + i;
                break;
            }
        }
    }
    let lead = if start > 0 { "… " } else { "" };
    let tail = if end < text.len() { " …" } else { "" };
    let out = format!("{lead}{}{tail}", &text[start..end]);
    let marks = marks
        .iter()
        .filter(|m| m.start >= start && m.end <= end)
        .map(|m| m.start - start + lead.len()..m.end - start + lead.len())
        .collect();
    (out, marks)
}

// ---- Running a search ----

/// Runs a search over the index: finds the matches, applies the limits, scores each page and lists them.
pub fn run(index: &Index, query: &Query) -> Results {
    let (words, phrase) = terms(&query.text, query.mode);
    let mut results = Results::default();
    if words.is_empty() || (words.len() == 1 && words[0].len() < 2) {
        return results;
    }
    let hay = index.lower.as_bytes();
    let segs = &index.segments;
    let allowed = |s: usize| {
        let seg = &segs[s];
        let d = &index.docs[seg.doc as usize];
        (query.kinds == 0 || query.kinds & (1 << seg.kind) != 0)
            && (query.level.is_empty() || d.level == query.level)
            && query.docs.as_ref().is_none_or(|set| set.contains(&seg.doc))
    };
    let segment_at = |at: usize| {
        let s = segs.partition_point(|s| s.start as usize <= at);
        (s > 0 && allowed(s - 1)).then(|| (s - 1) as u32)
    };
    // segment -> what was found in it
    let mut found: HashMap<u32, Found> = HashMap::new();

    // Whole-term matches: every word, in order, as whole words.
    let mut full: Vec<(usize, usize)> = Vec::new();
    let (term, _) = terms(&query.text, Mode::Phrase);
    find_phrase(hay, &term, |at, n| full.push((at, at + n)));
    for &(at, _) in &full {
        if let Some(s) = segment_at(at) {
            let e = found.entry(s).or_default();
            e.full += 1;
            if phrase {
                e.mask |= 1;
            }
        }
    }
    // Other matches: single words that are not part of a whole-term match.
    if !phrase {
        for (bit, w) in words.iter().enumerate() {
            find_word(hay, w, |at, n| {
                let Some(s) = segment_at(at) else { return };
                let e = found.entry(s).or_default();
                e.mask |= 1 << bit.min(63);
                let before = full.partition_point(|f| f.0 <= at);
                if before == 0 || at + n > full[before - 1].1 {
                    e.partial += 1;
                }
            });
        }
    }

    let want: u64 = if phrase { 1 } else { (1u64 << words.len().min(63)) - 1 };
    let mut order: Vec<u32> = found.keys().copied().collect();
    order.sort_unstable();
    let mut i = 0;
    while i < order.len() {
        let doc = segs[order[i] as usize].doc;
        let mut j = i;
        let (mut mask, mut whole, mut partial) = (0u64, 0u32, 0u32);
        while j < order.len() && segs[order[j] as usize].doc == doc {
            let f = &found[&order[j]];
            mask |= f.mask;
            whole += f.full;
            partial += f.partial;
            j += 1;
        }
        let list = &order[i..j];
        i = j;
        if !phrase && query.mode == Mode::AllWords && mask != want {
            continue;
        }
        let cat = index.docs[doc as usize].category as usize;
        results.by_category[cat.min(8)] += 1;
        if query.categories != 0 && query.categories & (1 << cat) == 0 {
            continue;
        }
        // Previews: passages holding the whole term first, then page order.
        let mut ranked: Vec<u32> = list.to_vec();
        ranked.sort_by_key(|s| (found[s].full == 0, *s));
        let mut snippets: Vec<Snippet> = Vec::new();
        for s in ranked.iter().map(|&s| &segs[s as usize]) {
            if snippets.len() == MAX_SNIPPETS {
                break;
            }
            if s.kind == kind::TITLE {
                continue;
            }
            let text = index.segment_text(s);
            let marks = highlight(text, &words, phrase);
            let (text, marks) = snippet(text, &marks);
            // The same warning is often repeated: show it once.
            if !snippets.iter().any(|x| x.text == text) {
                snippets.push(Snippet { block: s.block, kind: s.kind, text, marks });
            }
        }
        let count = whole + partial;
        let score = whole.saturating_mul(FULL_HIT_WEIGHT).saturating_add(partial);
        results.total_matches += count;
        results.hits.push(DocHit { doc, score, count, snippets });
    }
    results.hits.sort_by(|a, b| b.score.cmp(&a.score).then(a.doc.cmp(&b.doc)));
    results
}

/// What one page has so far: which words were seen and how many whole and partial matches.
#[derive(Default)]
struct Found {
    /// Bit per search word seen.
    mask: u64,
    full: u32,
    partial: u32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::manual::{DocMeta, Segment};

    /// An index with one passage per page.
    fn index(pages: &[&str]) -> Index {
        let mut ix = Index::default();
        for (doc, text) in pages.iter().enumerate() {
            ix.docs.push(DocMeta::default());
            ix.segments.push(Segment {
                doc: doc as u32,
                block: 0,
                kind: kind::TEXT,
                start: ix.text.len() as u32,
                len: text.len() as u32,
            });
            ix.text.push_str(text);
            ix.text.push('\n');
        }
        ix.lower = ix.text.to_ascii_lowercase();
        ix
    }

    fn search(ix: &Index, text: &str, mode: Mode) -> Results {
        run(ix, &Query { text: text.into(), mode, ..Default::default() })
    }

    #[test]
    fn whole_term_matches_outrank_any_number_of_others() {
        let ix = index(&["pumps pumping pumped pumps", "one pump here"]);
        let hits = search(&ix, "pump", Mode::AllWords).hits;
        assert_eq!((hits[0].doc, hits[0].score), (1, 10_000));
        assert_eq!((hits[1].doc, hits[1].score), (0, 4));
    }

    #[test]
    fn words_inside_a_whole_term_match_are_not_counted_twice() {
        let ix = index(&["hydraulic pump and another pump"]);
        let hits = search(&ix, "hydraulic pump", Mode::AllWords).hits;
        assert_eq!((hits[0].score, hits[0].count), (10_001, 2));
    }

    #[test]
    fn short_words_must_be_whole() {
        let ix = index(&["carpet", "the rp is loaded", "rp_1"]);
        let hits = search(&ix, "rp", Mode::AllWords).hits;
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].doc, 1);
    }

    #[test]
    fn previews_keep_fifteen_words_each_side() {
        let words: Vec<String> = (0..60).map(|i| format!("w{i:02}")).collect();
        let text = words.join(" ").replace("w30", "needle");
        let ix = index(&[&text]);
        let s = &search(&ix, "needle", Mode::AllWords).hits[0].snippets[0];
        assert!(s.text.starts_with("… w15 "), "{}", s.text);
        assert!(s.text.ends_with(" w45 …"), "{}", s.text);
    }
}
