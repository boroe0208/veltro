use super::Launcher;
use crate::platform::{Clip, clipboard};
use gpui::{Context, RenderImage, Task, Window, prelude::*};
use nucleo_matcher::{
    Config, Matcher, Utf32Str, Utf32String,
    pattern::{Atom, AtomKind, CaseMatching, Normalization},
};
use std::{cell::OnceCell, cmp::Reverse, collections::HashMap, sync::Arc, time::Duration};

fn filter(query: &str, enabled: bool) -> Option<&str> {
    if !enabled {
        return None;
    }
    let query = query.trim();
    let (prefix, rest) = query.split_once(char::is_whitespace).unwrap_or((query, ""));
    prefix.eq_ignore_ascii_case("cl").then(|| rest.trim())
}

enum QueryToken {
    Phrase(String),
    Term { lower: String, atom: Atom },
}

fn parse_tokens(query: &str) -> Vec<QueryToken> {
    let mut tokens = Vec::new();
    let mut chars = query.char_indices().peekable();
    while let Some(&(start, ch)) = chars.peek() {
        if ch.is_whitespace() {
            chars.next();
            continue;
        }
        if ch == '"' {
            chars.next();
            let content_start = start + 1;
            let mut content_end = query.len();
            for (idx, c) in chars.by_ref() {
                if c == '"' {
                    content_end = idx;
                    break;
                }
            }
            let phrase = &query[content_start..content_end];
            if !phrase.trim().is_empty() {
                tokens.push(QueryToken::Phrase(phrase.to_lowercase()));
            }
        } else {
            let mut end = query.len();
            while let Some(&(idx, c)) = chars.peek() {
                if c.is_whitespace() || c == '"' {
                    end = idx;
                    break;
                }
                chars.next();
            }
            let term = &query[start..end];
            if !term.is_empty() {
                tokens.push(QueryToken::Term {
                    lower: term.to_lowercase(),
                    atom: Atom::new(
                        term,
                        CaseMatching::Ignore,
                        Normalization::Smart,
                        AtomKind::Fuzzy,
                        false,
                    ),
                });
            }
        }
    }
    tokens
}

struct IndexedClip {
    clip: Clip,
    // Browsing recent items or screenshots needs neither search representation.
    lower: OnceCell<Option<String>>,
    unicode: OnceCell<Option<Utf32String>>,
}

impl IndexedClip {
    fn new(clip: Clip) -> Self {
        Self {
            clip,
            lower: OnceCell::new(),
            unicode: OnceCell::new(),
        }
    }

    fn lowercase<'a>(&'a self, text: &'a str) -> &'a str {
        self.lower
            .get_or_init(|| {
                (!text.is_ascii() || text.bytes().any(|b| b.is_ascii_uppercase()))
                    .then(|| text.to_lowercase())
            })
            .as_deref()
            .unwrap_or(text)
    }

    fn text_utf32<'a>(&'a self, text: &'a str) -> Utf32Str<'a> {
        match self
            .unicode
            .get_or_init(|| (!text.is_ascii()).then(|| Utf32String::from(text)))
        {
            Some(unicode) => unicode.slice(..),
            None => Utf32Str::Ascii(text.as_bytes()),
        }
    }
}

pub(super) struct Preview {
    pub image: Arc<RenderImage>,
    pub title: String,
}

#[derive(Default)]
pub(super) struct History {
    entries: Vec<IndexedClip>,
    previews: HashMap<usize, Option<Preview>>,
    loading: Option<Task<()>>,
    matches: Vec<usize>,
    matcher: Option<Matcher>,
    pub message: &'static str,
    // Dropping the view cancels the pending lookup, including its UI update.
    _lookup: Option<Task<()>>,
}

impl History {
    fn load(&mut self, result: Result<Vec<Clip>, &'static str>) {
        match result {
            Err(message) => self.message = message,
            Ok(entries) => {
                for entry in entries {
                    if let Clip::Text(text) = &entry
                        && (text.len() > 64 * 1024 || text.trim().is_empty())
                    {
                        continue;
                    }
                    if !self.entries.iter().any(|existing| existing.clip == entry) {
                        self.entries.push(IndexedClip::new(entry));
                    }
                }
                self.message = if self.entries.is_empty() {
                    "No recent clipboard items"
                } else {
                    "No matching clipboard items"
                };
            }
        }
    }

    fn search(&mut self, query: &str) {
        let trimmed = query.trim();
        self.matches.clear();
        if trimmed.is_empty() {
            self.matches.extend(0..self.entries.len());
            return;
        }
        if ["img", "image", "images", "screenshot", "screenshots"]
            .iter()
            .any(|keyword| trimmed.eq_ignore_ascii_case(keyword))
        {
            for (i, entry) in self.entries.iter().enumerate() {
                if matches!(entry.clip, Clip::Image(_)) {
                    self.matches.push(i);
                }
            }
            return;
        }
        let tokens = parse_tokens(trimmed);
        if tokens.is_empty() {
            self.matches.extend(0..self.entries.len());
            return;
        }
        let has_quotes = tokens.iter().any(|t| matches!(t, QueryToken::Phrase(_)));
        let phrase = (tokens.len() > 1 && !has_quotes).then(|| trimmed.to_lowercase());
        let mut scored = Vec::with_capacity(self.entries.len());
        'entries: for (i, entry) in self.entries.iter().enumerate() {
            let Clip::Text(text) = &entry.clip else {
                continue;
            };
            let haystack = entry.lowercase(text);
            let mut all_exact = true;
            let mut fuzzy_score: u32 = 0;
            for token in &tokens {
                match token {
                    QueryToken::Phrase(phrase) => {
                        if !haystack.contains(phrase.as_str()) {
                            continue 'entries;
                        }
                    }
                    QueryToken::Term { lower, atom } => {
                        if haystack.contains(lower.as_str()) {
                            fuzzy_score = fuzzy_score.saturating_add(1000);
                        } else {
                            all_exact = false;
                            let matcher = self
                                .matcher
                                .get_or_insert_with(|| Matcher::new(Config::DEFAULT));
                            let Some(score) = atom.score(entry.text_utf32(text), matcher) else {
                                continue 'entries;
                            };
                            fuzzy_score = fuzzy_score.saturating_add(u32::from(score));
                        }
                    }
                }
            }
            let tier = if all_exact
                && (tokens.len() == 1 || phrase.as_ref().is_some_and(|p| haystack.contains(p)))
            {
                3
            } else if all_exact {
                2
            } else {
                1
            };
            let rank_score = if tier == 1 { fuzzy_score } else { 0 };
            scored.push((Reverse(tier), Reverse(rank_score), i));
        }
        scored.sort_unstable();
        self.matches.extend(scored.into_iter().map(|(_, _, i)| i));
    }

    pub fn len(&self) -> usize {
        self.matches.len()
    }

    pub fn get(&self, index: usize) -> Option<&Clip> {
        self.matches.get(index).map(|&i| &self.entries[i].clip)
    }

    pub fn preview(&self, index: usize) -> Option<&Preview> {
        self.previews.get(self.matches.get(index)?)?.as_ref()
    }

    pub fn request(&mut self, first: usize, visible: usize, cx: &mut Context<Launcher>) {
        self.loading = None;
        let pending: Vec<_> = self
            .matches
            .iter()
            .skip(first)
            .take(visible)
            .filter_map(|&i| match &self.entries[i].clip {
                Clip::Image(key) if !self.previews.contains_key(&i) => Some((i, key.clone())),
                _ => None,
            })
            .collect();
        if pending.is_empty() {
            return;
        }
        self.loading = Some(cx.spawn(async move |this, cx| {
            for (id, key) in pending {
                let preview = cx
                    .background_spawn(async move {
                        let thumb = clipboard::thumbnail(&key)?;
                        Some(Preview {
                            image: Arc::new(RenderImage::new(vec![image::Frame::new(
                                thumb.pixels,
                            )])),
                            title: format!("Image   {} × {}", thumb.width, thumb.height),
                        })
                    })
                    .await;
                if this
                    .update(cx, |this, cx| {
                        if let Some(history) = &mut this.history {
                            history.previews.insert(id, preview);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }
}

pub(super) fn preview(text: &str) -> String {
    let mut chars = text.trim().chars();
    let mut preview: String = chars
        .by_ref()
        .take(160)
        .map(|c| {
            if c.is_control() || c.is_whitespace() {
                ' '
            } else {
                c
            }
        })
        .collect();
    if chars.next().is_some() {
        preview.push('…');
    }
    preview
}

impl Launcher {
    pub(super) fn clear_history(&mut self, window: &mut Window) {
        if let Some(history) = self.history.take() {
            for preview in history.previews.into_values().flatten() {
                let _ = window.drop_image(preview.image);
            }
        }
    }

    pub(super) fn search_history(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(query) = filter(&self.editor.text, self.appearance.clipboard_history) else {
            self.clear_history(window);
            return false;
        };
        if let Some(history) = &mut self.history {
            history.search(query);
        } else {
            self.begin_history(query.is_empty(), window, cx);
        }
        true
    }

    pub(super) fn begin_history(
        &mut self,
        debounce: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let lookup = cx.spawn_in(window, async move |this, cx| {
            // Avoid fetching history while typing an application such as "clock".
            if debounce {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
            }
            let result = cx.background_spawn(async { clipboard::history() }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(history) = &mut this.history {
                    history.load(result);
                    this.changed(window, cx);
                }
            });
        });
        self.history = Some(History {
            message: "Loading clipboard history…",
            _lookup: Some(lookup),
            ..History::default()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_opt_in_and_a_complete_prefix() {
        assert_eq!(filter("cl", false), None);
        assert_eq!(filter("cl test", false), None);
        assert_eq!(filter("clock", true), None);
        assert_eq!(filter("cl.exe", true), None);
        assert_eq!(filter("cl", true), Some(""));
        assert_eq!(filter(" CL   test text  ", true), Some("test text"));
    }

    #[test]
    fn only_prepare_text_for_the_searches_that_need_it() {
        let mut history = History::default();
        history.load(Ok(vec![
            Clip::Text("Café notes".into()),
            Clip::Text("notes".into()),
        ]));
        history.search("");
        history.search("img");
        assert!(history.entries.iter().all(|e| e.lower.get().is_none()));
        history.search("notes");
        assert_eq!(history.len(), 2);
        assert_eq!(history.entries[1].lower.get(), Some(&None));
        history.search(r#""café""#);
        assert_eq!(history.len(), 1);
        assert!(history.entries.iter().all(|e| e.unicode.get().is_none()));
        assert!(history.matcher.is_none());
        history.search("cfn");
        assert_eq!(history.len(), 1);
        assert!(matches!(history.entries[0].unicode.get(), Some(Some(_))));
    }

    #[test]
    fn filters_images_and_maps_back_to_the_selected_clip() {
        let mut history = History::default();
        let image = Clip::Image(Default::default());
        history.load(Ok(vec![
            Clip::Text("screenshot notes".into()),
            image.clone(),
            Clip::Text("older".into()),
        ]));
        history.search("");
        assert_eq!(history.len(), 3);
        assert!(history.get(1) == Some(&image));
        for query in ["img", "IMAGE", "screenshots"] {
            history.search(query);
            assert_eq!(history.len(), 1);
            assert!(history.get(0) == Some(&image));
        }
        history.search("notes");
        assert_eq!(history.len(), 1);
        assert_eq!(text(&history, 0), Some("screenshot notes"));
    }

    fn text(history: &History, index: usize) -> Option<&str> {
        match history.get(index)? {
            Clip::Text(text) => Some(text),
            _ => None,
        }
    }

    #[test]
    fn filters_in_history_order_and_preserves_original_text() {
        let mut history = History::default();
        let original = "  Café\r\nline two\t ";
        history.load(Ok(vec![
            original.into(),
            "   ".into(),
            "other".into(),
            original.into(),
            "CAFÉ".into(),
            "x".repeat(65537),
        ]
        .into_iter()
        .map(Clip::Text)
        .collect()));
        history.search("");
        assert_eq!(history.len(), 3);
        assert_eq!(text(&history, 1), Some("other"));
        history.search("café");
        assert_eq!(history.len(), 2);
        assert_eq!(text(&history, 0), Some(original));
        assert_eq!(text(&history, 1), Some("CAFÉ"));
        assert_eq!(text(&history, 2), None);
        assert_eq!(preview(original), "Café  line two");
        assert_eq!(preview(&"🌎".repeat(200)).chars().count(), 161);
        history.search("missing");
        assert_eq!(history.len(), 0);
    }

    #[test]
    fn matches_fuzzy_unordered_terms_and_exact_phrases() {
        let mut history = History::default();
        let image = Clip::Image(Default::default());
        history.load(Ok(vec![
            Clip::Text("Deploy production server".into()),
            Clip::Text("Server production deploy checklist".into()),
            Clip::Text("Invoice from Acme Corp #42".into()),
            Clip::Text("Error 500 timeout on auth".into()),
            Clip::Text("Error in 500ms timeout on auth".into()),
            Clip::Text("screenshot notes for release".into()),
            image.clone(),
        ]));

        // Unordered multi-word search ranks contiguous phrase above unordered exact match.
        history.search("production deploy");
        assert_eq!(history.len(), 2);
        assert_eq!(
            text(&history, 0),
            Some("Server production deploy checklist")
        );
        assert_eq!(text(&history, 1), Some("Deploy production server"));

        // Fuzzy, case-insensitive unordered terms.
        history.search("ACME invc");
        assert_eq!(history.len(), 1);
        assert_eq!(text(&history, 0), Some("Invoice from Acme Corp #42"));

        // Exact quoted phrase enforces contiguous order (case-insensitive).
        history.search(r#""error 500""#);
        assert_eq!(history.len(), 1);
        assert_eq!(text(&history, 0), Some("Error 500 timeout on auth"));

        // Combined exact phrase + fuzzy unordered term.
        history.search(r#""error 500" tmt"#);
        assert_eq!(history.len(), 1);
        assert_eq!(text(&history, 0), Some("Error 500 timeout on auth"));

        // Unclosed quote still filters live as an exact phrase while typing.
        history.search(r#""acme corp"#);
        assert_eq!(history.len(), 1);
        assert_eq!(text(&history, 0), Some("Invoice from Acme Corp #42"));

        // Quoted "screenshot" searches text, while unquoted screenshot filters images.
        history.search(r#""screenshot""#);
        assert_eq!(history.len(), 1);
        assert_eq!(text(&history, 0), Some("screenshot notes for release"));

        history.search("screenshot");
        assert_eq!(history.len(), 1);
        assert!(history.get(0) == Some(&image));

        history.search("img");
        assert_eq!(history.len(), 1);
        assert!(history.get(0) == Some(&image));
    }
}
