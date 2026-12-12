//! The search path only touches prepared, in-memory application metadata.
use std::{cmp::Reverse, ops::Range, path::PathBuf};

use nucleo_matcher::{
    Config, Matcher, Utf32String,
    pattern::{Atom, AtomKind, CaseMatching, Normalization},
};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Target {
    File(PathBuf),
    AppsFolder(String),
}

#[derive(Debug, Clone)]
pub struct Application {
    pub name: String,
    pub target: Target,
    pub description: String,
    pub aliases: Vec<String>,
    // Only used for showing the containing folder. Always launch the original link.
    pub resolved: Option<PathBuf>,
}

struct Entry {
    app: Application,
    name: Utf32String,
    lower: String,
    initials: String,
}

impl Entry {
    fn new(mut app: Application) -> Self {
        let lower = app.name.to_lowercase();
        let mut initials = String::new();
        let mut prev = ' ';
        for c in app.name.chars() {
            if c.is_alphanumeric()
                && (!prev.is_alphanumeric() || (prev.is_lowercase() && c.is_uppercase()))
            {
                initials.extend(c.to_lowercase());
            }
            prev = c;
        }
        for alias in &mut app.aliases {
            *alias = alias.to_lowercase();
        }
        app.aliases.retain(|a| !a.is_empty() && a != &lower);
        app.aliases.sort_unstable();
        app.aliases.dedup();
        let name = Utf32String::from(app.name.as_str());
        Self {
            app,
            name,
            lower,
            initials,
        }
    }

    fn score(&self, query: &str, atom: &Atom, matcher: &mut Matcher) -> Option<u32> {
        let exact_alias = self.app.aliases.iter().any(|a| a == query);
        let prefix_alias = self.app.aliases.iter().any(|a| a.starts_with(query));
        let fuzzy = atom.score(self.name.slice(..), matcher);
        let bonus = if self.lower == query {
            10000
        } else if exact_alias {
            8000
        } else if self.initials == query && query.len() > 1 {
            7000
        } else if self.lower.starts_with(query) {
            5000
        } else if self
            .lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|word| word.starts_with(query))
        {
            4000
        } else if self.initials.starts_with(query) {
            3000
        } else if prefix_alias && query.len() > 1 {
            2000
        } else {
            fuzzy?;
            0
        };
        Some(bonus + u32::from(fuzzy.unwrap_or_default()))
    }
}

pub struct Hit {
    pub id: usize,
    pub highlights: Vec<Range<usize>>,
}

pub struct Index {
    entries: Vec<Entry>,
    matcher: Matcher,
    scores: Vec<(Reverse<u32>, usize, usize)>,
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
                .then_with(|| a.app.description.cmp(&b.app.description))
        });
        Self {
            entries,
            matcher: Matcher::new(Config::DEFAULT),
            scores: Vec::new(),
        }
    }

    pub fn app(&self, id: usize) -> &Application {
        &self.entries[id].app
    }

    pub fn search(&mut self, query: &str) -> Vec<Hit> {
        let query = query.trim();
        if query.is_empty() {
            return vec![];
        }
        let lower = query.to_lowercase();
        // Literal fuzzy input. Operators such as ! and ^ have no special meaning.
        let atom = Atom::new(
            query,
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
            false,
        );
        self.scores.clear();
        for (id, entry) in self.entries.iter().enumerate() {
            if let Some(score) = entry.score(&lower, &atom, &mut self.matcher) {
                self.scores.push((Reverse(score), entry.lower.len(), id));
            }
        }
        self.scores.sort_unstable();
        self.scores
            .iter()
            .map(|&(_, _, id)| Hit {
                id,
                highlights: Vec::new(),
            })
            .collect()
    }

    pub fn highlight(&mut self, query: &str, hits: &mut [Hit]) {
        let atom = Atom::new(
            query.trim(),
            CaseMatching::Ignore,
            Normalization::Smart,
            AtomKind::Fuzzy,
            false,
        );
        let mut positions = Vec::new();
        for hit in hits {
            let entry = &self.entries[hit.id];
            positions.clear();
            atom.indices(entry.name.slice(..), &mut self.matcher, &mut positions);
            hit.highlights.clear();
            // nucleo indices count graphemes. GPUI expects UTF-8 byte ranges.
            let mut iter = positions.iter().peekable();
            for (i, (start, g)) in entry.app.name.grapheme_indices(true).enumerate() {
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
            description: String::new(),
            aliases: vec![],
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
        for (q, want) in [
            ("vsc", "Visual Studio Code"),
            (" WT ", "Terminal"),
            ("np", "Notepad"),
            ("ps", "PowerShell"),
            ("Chrome", "Chrome"),
            ("chr", "Chrome"),
        ] {
            let hits = index.search(q);
            assert_eq!(index.app(hits[0].id).name, want);
        }
        assert!(
            index
                .search("chr")
                .iter()
                .any(|h| index.app(h.id).name == "Google Chrome")
        );
        assert!(index.search(" ").is_empty());
        assert!(index.search("!unknown").is_empty());
    }

    #[test]
    fn preserves_unicode_offsets_and_all_pages() {
        let mut index = Index::new((0..20).map(|i| app(&format!("Éditeur 🦀 {i}"))).collect());
        let mut hits = index.search("é🦀");
        assert_eq!(hits.len(), 20);
        index.highlight("é🦀", &mut hits[..7]);
        assert_eq!(hits[0].highlights, [0..2, 9..13]);
    }

    #[test]
    #[ignore = "release timing check"]
    fn ten_thousand_entries() {
        let mut index = Index::new(
            (0..10_000)
                .map(|i| app(&format!("Visual Studio Code Tool {i}")))
                .collect(),
        );
        for q in ["v", "vsc", "tool 123", "nomatch"] {
            let start = std::time::Instant::now();
            for _ in 0..20 {
                let mut hits = index.search(q);
                index.highlight(q, &mut hits[..7.min(index.scores.len())]);
                std::hint::black_box(hits);
            }
            eprintln!("{q} {:?}", start.elapsed() / 20);
        }
    }
}
