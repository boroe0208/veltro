//! The search path only touches prepared, in-memory application metadata.
use std::{cmp::Reverse, ops::Range, path::PathBuf};

use nucleo_matcher::{
    Config, Matcher, Utf32Str, chars,
    pattern::{Atom, AtomKind, CaseMatching, Normalization},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    File(PathBuf),
    #[cfg_attr(not(windows), allow(dead_code))]
    AppsFolder(String),
}

#[derive(Debug, Clone)]
pub struct Application {
    pub name: String,
    pub target: Target,
    #[cfg(not(windows))]
    pub description: String,
    pub aliases: Vec<String>,
    // Only used for showing the containing folder. Always launch the original link.
    #[cfg(windows)]
    pub resolved: Option<PathBuf>,
}

impl Application {
    // Windows already stores the display path in the launch target.
    pub fn description(&self) -> std::borrow::Cow<'_, str> {
        #[cfg(windows)]
        match &self.target {
            Target::File(path) => path.to_string_lossy(),
            Target::AppsFolder(id) if id.contains('!') => "Packaged application".into(),
            Target::AppsFolder(_) => "Windows application".into(),
        }
        #[cfg(not(windows))]
        self.description.as_str().into()
    }
}

struct Entry {
    app: Application,
    unicode: Option<Box<[char]>>,
    lower: Box<str>,
    initials: Box<str>,
    word_starts: u64,
}

impl Entry {
    fn new(mut app: Application) -> Self {
        let lower = app.name.to_lowercase();
        let mut initials = String::new();
        let mut prev = ' ';
        let mut word_starts = 0;
        for (pos, c) in app.name.char_indices() {
            if c.is_alphanumeric()
                && (!prev.is_alphanumeric() || (prev.is_lowercase() && c.is_uppercase()))
            {
                if c.is_ascii() {
                    initials.push(c.to_ascii_lowercase());
                } else {
                    initials.extend(c.to_lowercase());
                }
                // The first word already gets the stronger name-prefix bonus.
                if pos != 0 && !prev.is_alphanumeric() && c.is_ascii() {
                    word_starts |= letter_bit(c.to_ascii_lowercase() as u8);
                }
            }
            prev = c;
        }
        for alias in &mut app.aliases {
            if alias.is_ascii() {
                alias.make_ascii_lowercase();
            } else {
                *alias = alias.to_lowercase();
            }
        }
        app.aliases.retain(|a| !a.is_empty() && a != &lower);
        app.aliases.sort_unstable();
        app.aliases.dedup();
        app.aliases.shrink_to_fit();
        let unicode = (!app.name.is_ascii()).then(|| chars::graphemes(&app.name).collect());
        Self {
            app,
            unicode,
            lower: lower.into_boxed_str(),
            initials: initials.into_boxed_str(),
            word_starts,
        }
    }

    fn name(&self) -> Utf32Str<'_> {
        match &self.unicode {
            Some(name) => Utf32Str::Unicode(name),
            None => Utf32Str::Ascii(self.app.name.as_bytes()),
        }
    }

    fn mask(&self) -> u64 {
        let mut mask = letter_mask(&self.lower);
        if let Some(name) = &self.unicode {
            // ASCII needles may match accented or case-folded graphemes.
            mask |= letter_mask(&self.initials);
            for &c in name.iter().filter(|c| !c.is_ascii()) {
                let folded = chars::to_lower_case(chars::normalize(c));
                if folded.is_ascii() {
                    mask |= letter_bit(folded as u8);
                }
            }
        }
        self.app
            .aliases
            .iter()
            .fold(mask, |bits, alias| bits | letter_mask(alias))
    }

    fn word_prefix(&self, query: &str) -> bool {
        if self.unicode.is_some() {
            return self
                .lower
                .split(|c: char| !c.is_alphanumeric())
                .any(|word| word.starts_with(query));
        }
        self.word_starts & letter_bit(query.as_bytes()[0]) != 0
            && self
                .lower
                .as_bytes()
                .split(|c| !c.is_ascii_alphanumeric())
                .any(|word| word.starts_with(query.as_bytes()))
    }

    fn score(&self, query: &str, atom: &Atom, matcher: &mut Matcher) -> Option<u32> {
        let fuzzy = atom.score(self.name(), matcher);
        if fuzzy.is_none()
            && self.unicode.is_none()
            && self.app.aliases.is_empty()
            && matches!(atom.needle_text(), Utf32Str::Ascii(_))
        {
            return None;
        }
        let bonus = if self.lower.as_ref() == query {
            10000
        } else if self.app.aliases.iter().any(|a| a == query) {
            8000
        } else if self.initials.as_ref() == query && query.len() > 1 {
            7000
        } else if self.lower.starts_with(query) {
            5000
        } else if self.word_prefix(query) {
            4000
        } else if self.initials.starts_with(query) {
            3000
        } else if query.len() > 1 && self.app.aliases.iter().any(|a| a.starts_with(query)) {
            2000
        } else {
            fuzzy?;
            0
        };
        Some(bonus + u32::from(fuzzy.unwrap_or_default()))
    }
}

// A missing bit rules out a candidate. Collisions only cost a matcher call.
fn letter_bit(byte: u8) -> u64 {
    1u64 << (byte & 63)
}

fn letter_mask(text: &str) -> u64 {
    text.bytes().fold(0, |bits, byte| bits | letter_bit(byte))
}

#[derive(Default)]
pub struct Hit {
    pub id: usize,
    pub highlights: Vec<Range<usize>>,
}

pub struct Index {
    entries: Vec<Entry>,
    masks: Vec<u64>,
    matcher: Option<Matcher>,
    atom: Option<Atom>,
    positions: Vec<u32>,
    scores: Vec<(Reverse<u32>, u32, usize)>,
    ranked: usize,
}

impl Default for Index {
    fn default() -> Self {
        Self::new(Vec::new())
    }
}

impl Index {
    pub fn new(apps: Vec<Application>) -> Self {
        let mut entries: Vec<_> = apps.into_iter().map(Entry::new).collect();
        entries.sort_by(|a, b| {
            a.lower
                .cmp(&b.lower)
                .then_with(|| a.app.description().cmp(&b.app.description()))
        });
        Self {
            masks: entries.iter().map(Entry::mask).collect(),
            atom: None,
            positions: Vec::new(),
            entries,
            matcher: None,
            scores: Vec::new(),
            ranked: 0,
        }
    }

    pub fn app(&self, id: usize) -> &Application {
        &self.entries[id].app
    }

    pub fn match_count(&self) -> usize {
        self.scores.len()
    }

    pub fn search(&mut self, query: &str) {
        self.scores.clear();
        self.ranked = 0;
        self.atom = None;
        let query = query.trim();
        if query.is_empty() || self.entries.is_empty() {
            return;
        }
        let lower = query.to_lowercase();
        let required = letter_mask(&lower);
        // Treat the entire query literally, including operators such as ! and ^.
        let atom = Atom::new(
            query,
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
            false,
        );
        let matcher = self
            .matcher
            .get_or_insert_with(|| Matcher::new(Config::DEFAULT));
        // Scan the compact masks first, touching full entries only for candidates.
        let mut consider = |id: usize| {
            let entry = &self.entries[id];
            if let Some(score) = entry.score(&lower, &atom, matcher) {
                self.scores
                    .push((Reverse(score), entry.lower.len() as u32, id));
            }
        };
        if query.is_ascii() {
            for (id, &mask) in self.masks.iter().enumerate() {
                if mask & required == required {
                    consider(id);
                }
            }
        } else {
            // Smart normalization can match Unicode needles across byte boundaries.
            for (id, &mask) in self.masks.iter().enumerate() {
                if mask & required == required || self.entries[id].unicode.is_some() {
                    consider(id);
                }
            }
        }
        self.atom = Some(atom);
    }

    // Partition just once for the visible prefix. Grow geometrically when the
    // user scrolls, leaving previously displayed ranks in their original order.
    fn rank_through(&mut self, end: usize) {
        if end <= self.ranked {
            return;
        }
        let target = end.max(16).max(self.ranked * 2).min(self.scores.len());
        let remaining = &mut self.scores[self.ranked..];
        let count = target - self.ranked;
        if count < remaining.len() {
            remaining.select_nth_unstable(count);
        }
        remaining[..count].sort_unstable();
        self.ranked = target;
    }

    /// Keep every rank navigable but only materialize the visible rows.
    pub fn page(&mut self, first: usize, limit: usize, rows: &mut Vec<Hit>) {
        let len = self.scores.len().saturating_sub(first).min(limit);
        rows.resize_with(len, Hit::default);
        if len == 0 {
            return;
        }
        self.rank_through(first + len);
        let Some(atom) = &self.atom else { return };
        let matcher = self
            .matcher
            .get_or_insert_with(|| Matcher::new(Config::DEFAULT));
        for (hit, &(_, _, id)) in rows.iter_mut().zip(self.scores.iter().skip(first)) {
            hit.id = id;
            hit.highlights.clear();
            let entry = &self.entries[id];
            let positions = &mut self.positions;
            positions.clear();
            atom.indices(entry.name(), matcher, positions);
            if entry.unicode.is_none() {
                hit.highlights
                    .extend(positions.iter().map(|&i| i as usize..i as usize + 1));
                continue;
            }
            // nucleo indices count graphemes. GPUI expects UTF-8 byte ranges.
            let mut iter = positions.iter().peekable();
            for (i, (start, g)) in entry.app.name.grapheme_indices(true).enumerate() {
                if iter.peek().is_none() {
                    break;
                }
                if iter.next_if_eq(&&(i as u32)).is_some() {
                    hit.highlights.push(start..start + g.len());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(name: &str) -> Application {
        Application {
            name: name.into(),
            target: Target::File(name.into()),
            #[cfg(not(windows))]
            description: String::new(),
            aliases: vec![],
            #[cfg(windows)]
            resolved: None,
        }
    }

    #[test]
    fn ranks_names_initials_and_aliases() {
        let mut terminal = app("Terminal");
        terminal.aliases.push("wt".into());
        let mut index = Index::new(vec![
            app("Widget Tester"),
            app("Visual Studio Code"),
            app("Google Chrome"),
            app("Notepad"),
            app("PowerShell"),
            terminal,
            app("Chrome Canary"),
            app("Chrome"),
        ]);
        let mut hits = Vec::new();
        for (q, want) in [
            ("vsc", "Visual Studio Code"),
            (" WT ", "Terminal"),
            ("np", "Notepad"),
            ("ps", "PowerShell"),
            ("Chrome", "Chrome"),
            ("chr", "Chrome"),
        ] {
            index.search(q);
            index.page(0, 7, &mut hits);
            assert_eq!(index.app(hits[0].id).name, want);
        }
        assert!(hits.iter().any(|h| index.app(h.id).name == "Google Chrome"));
        for q in [" ", "!unknown"] {
            index.search(q);
            index.page(0, 7, &mut hits);
            assert!(hits.is_empty());
        }
    }

    #[test]
    fn preserves_unicode_offsets_and_all_pages() {
        let mut index = Index::new((0..20).map(|i| app(&format!("Éditeur 🦀 {i}"))).collect());
        index.search("é🦀");
        assert_eq!(index.match_count(), 20);
        let mut hits = Vec::new();
        index.page(0, 7, &mut hits);
        assert_eq!(hits.len(), 7);
        let first = hits[0].id;
        index.page(19, 7, &mut hits);
        assert_eq!(hits.len(), 1);
        assert_ne!(first, hits[0].id);
        assert_eq!(hits[0].highlights, [0..2, 9..13]);
    }

    #[test]
    fn word_boundaries_and_paging_preserve_the_selected_app() {
        let mut index = Index::new(vec![
            app("Xray"),
            app("A-Xray"),
            app("Axray"),
            app("Z Xray"),
        ]);
        let mut rows = Vec::new();
        index.search("xr");
        index.page(0, 2, &mut rows);
        assert_eq!(index.app(rows[0].id).name, "Xray");
        assert_eq!(index.app(rows[1].id).name, "Z Xray");
        let selected = rows[1].id;
        index.page(1, 3, &mut rows);
        assert_eq!(rows[0].id, selected);
        assert_eq!(rows[0].highlights, [2..3, 3..4]);
        assert_eq!(index.app(rows[1].id).name, "A-Xray");
        assert_eq!(index.app(rows[2].id).name, "Axray");
        index.page(4, 3, &mut rows);
        assert!(rows.is_empty());
    }

    #[test]
    fn lazy_ranking_matches_a_full_sort_for_any_page_order() {
        let mut index = Index::new(
            (0..1200)
                .rev()
                .map(|i| {
                    app(&format!(
                        "{} Item {i}",
                        ["A", "Alpha", "Delta", "Beta", "Γάμμα"][i % 5]
                    ))
                })
                .collect(),
        );
        let mut hits = Vec::new();
        for query in ["a", "Item", "A1", "Γ", "missing", "it"] {
            index.search(query);
            let mut expected = index.scores.clone();
            expected.sort_unstable();
            for start in [0, 9, 10, 7, 32, 66, 50, 143, 499, 1, 1194, 1200, 0] {
                index.page(start, 8, &mut hits);
                assert!(
                    hits.iter().map(|hit| hit.id).eq(expected
                        .iter()
                        .skip(start)
                        .take(8)
                        .map(|rank| rank.2)),
                    "{query} at {start}"
                );
            }
        }
    }

    #[test]
    fn defers_matcher_allocation_until_first_non_empty_search() {
        let empty = Index::default();
        assert!(empty.matcher.is_none());

        let mut index = Index::new(vec![app("Notepad")]);
        assert!(index.matcher.is_none());

        index.search("   ");
        assert!(index.matcher.is_none());

        index.search("np");
        assert!(index.matcher.is_some());
        assert_eq!(index.match_count(), 1);
    }

    #[test]
    fn filtered_search_preserves_all_ranks_and_aliases() {
        let mut terminal = app("Terminal");
        terminal.aliases = vec!["wt".into(), "console".into(), "端末".into()];
        let mut index = Index::new(vec![
            app("Éditeur"),
            app("Øresund"),
            app("ſcope"),
            app("İstanbul"),
            app("o\u{308}ffice"),
            app("Ångström"),
            app("Editor"),
            app("PowerShell"),
            app("Data-Viewer"),
            app("Visual Studio Code"),
            app("工具"),
            app("A+B"),
            terminal,
        ]);
        let mut page = Vec::new();
        for query in [
            "e", "Ed", "wt", "con", "端末", "ps", "vie", "d-v", "vsc", "工具", "+", "no-such",
            "oresund", "scope", "ist", "off", "ang", "Ång", "i",
        ] {
            index.search(query);
            let filtered = index.scores.clone();
            let masks = std::mem::replace(&mut index.masks, vec![u64::MAX; index.entries.len()]);
            index.search(query);
            index.masks = masks;
            assert_eq!(filtered, index.scores, "{query}");
            index.page(0, 3, &mut page);
            if query == "wt" || query == "端末" {
                assert_eq!(index.app(page[0].id).name, "Terminal");
                assert!(page[0].highlights.is_empty());
            }
        }
    }

    #[test]
    #[ignore = "release timing check"]
    fn ten_thousand_entries() {
        let mut index = Index::new(
            (0..10_000)
                .map(|i| app(&format!("Visual Studio Code Tool {i}")))
                .collect(),
        );
        let mut hits = Vec::new();
        for q in ["v", "vsc", "tool 123", "nomatch"] {
            let start = std::time::Instant::now();
            for _ in 0..20 {
                index.search(q);
                index.page(0, 7, &mut hits);
                std::hint::black_box(&hits);
            }
            eprintln!("{q} {:?}", start.elapsed() / 20);
        }
    }

    #[test]
    #[ignore = "release timing check"]
    fn mixed_ten_thousand_entries() {
        let names = [
            "Visual Studio Code",
            "Windows Terminal",
            "Notepad",
            "PowerShell",
            "Google Chrome",
            "Calculator",
            "Paint",
            "Microsoft Word",
            "Settings",
            "File Explorer",
            "Steam",
            "Discord",
            "Mozilla Firefox",
            "Adobe Acrobat Reader",
            "Éditeur",
            "メモ帳",
        ];
        let mut index = Index::new(
            (0..10_000)
                .map(|i| {
                    let mut entry = app(&format!("{} {}", names[i % names.len()], i));
                    if i % names.len() == 1 {
                        entry.aliases.push("wt".into());
                    }
                    entry
                })
                .collect(),
        );
        let queries = [
            "v", "vs", "vsc", "n", "no", "not", "note", "notepad", "w", "wt", "c", "ch", "chr",
            "ps", "excel", "code", "word", "fire", "é", "メモ",
        ];
        let mut hits = Vec::new();
        let mut times = Vec::new();
        let mut checksum = 0usize;
        for _ in 0..11 {
            let start = std::time::Instant::now();
            for query in queries {
                index.search(query);
                index.page(0, 7, &mut hits);
                let count = index.match_count();
                checksum = checksum.wrapping_mul(31).wrapping_add(count);
                for hit in hits.iter().take(7) {
                    checksum = checksum
                        .wrapping_mul(31)
                        .wrapping_add(hit.id + hit.highlights.len());
                }
                std::hint::black_box(&hits);
            }
            times.push(start.elapsed().as_nanos() / queries.len() as u128);
        }
        times.sort_unstable();
        eprintln!(
            "mixed (median ns/query) {} checksum {checksum}",
            times[times.len() / 2]
        );
    }
}
