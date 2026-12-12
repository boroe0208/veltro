use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// Offsets within the editor are UTF-8 byte indices. GPUI speaks UTF-16 at
/// the platform input boundary, including for IME-relative selection ranges.
#[derive(Default)]
pub struct Editor {
    pub text: String,
    pub marked: Option<Range<usize>>,
    pub caret: usize,
    pub anchor: usize,
}

pub fn bytes(text: &str, units: Range<usize>) -> Range<usize> {
    let offset = |mut n: usize| {
        for (i, ch) in text.char_indices() {
            if n < ch.len_utf16() {
                return i;
            }
            n -= ch.len_utf16();
        }
        text.len()
    };
    offset(units.start)..offset(units.end.max(units.start))
}

impl Editor {
    pub fn utf16(&self, range: Range<usize>) -> Range<usize> {
        let start = self.text[..range.start].encode_utf16().count();
        start..start + self.text[range].encode_utf16().count()
    }

    pub fn selection(&self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }

    pub fn select(&mut self, at: usize, extend: bool) {
        self.caret = at;
        if !extend {
            self.anchor = at;
        }
    }

    pub fn replace(&mut self, range: Option<Range<usize>>, text: &str) -> Range<usize> {
        let range = range
            .or(self.marked.take())
            .unwrap_or_else(|| self.selection());
        let inserted = range.start..range.start + text.len();
        self.text.replace_range(range, text);
        self.select(inserted.end, false);
        inserted
    }

    pub fn compose(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
    ) {
        let inserted = self.replace(range, text);
        if let Some(selection) = selection {
            let local = bytes(text, selection);
            self.anchor = inserted.start + local.start;
            self.caret = inserted.start + local.end;
        }
        self.marked = (!text.is_empty()).then_some(inserted);
    }

    pub fn navigate(&mut self, right: bool, word: bool, extend: bool) {
        let selected = self.selection();
        let at = if !extend && !selected.is_empty() {
            if right { selected.end } else { selected.start }
        } else if right {
            let tail = &self.text[self.caret..];
            self.caret
                + if word {
                    tail.unicode_word_indices()
                        .find(|(i, _)| *i > 0)
                        .map_or(tail.len(), |(i, _)| i)
                } else {
                    tail.graphemes(true).next().map_or(0, str::len)
                }
        } else {
            let head = &self.text[..self.caret];
            if word {
                head.unicode_word_indices()
                    .next_back()
                    .map_or(0, |(i, _)| i)
            } else {
                head.grapheme_indices(true)
                    .next_back()
                    .map_or(0, |(i, _)| i)
            }
        };
        self.select(at, extend);
    }

    pub fn delete(&mut self, forward: bool, word: bool) {
        if self.selection().is_empty() {
            self.navigate(forward, word, true);
        }
        self.replace(None, "");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selection_and_deletion_respect_graphemes() {
        let mut e = Editor::default();
        e.replace(None, "A👩‍💻e\u{301}");
        e.delete(false, false);
        e.navigate(false, false, true);
        assert_eq!(&e.text[e.selection()], "👩‍💻");
        e.replace(None, "B");
        assert_eq!(e.text, "AB");
        e.select(0, false);
        e.delete(true, false);
        assert_eq!(e.text, "B");
    }

    #[test]
    fn previous_word_and_reversed_selection() {
        let mut e = Editor::default();
        e.replace(None, "two words  ");
        e.delete(false, true);
        assert_eq!(e.text, "two ");
        e.select(0, true);
        e.navigate(true, false, false);
        assert_eq!(e.selection(), 4..4);
    }

    #[test]
    fn composition_replaces_only_marked_text_and_converts_utf16() {
        let mut e = Editor::default();
        e.replace(None, "🦀!");
        e.select(4, false);
        e.compose(None, "🎵音", Some(2..3));
        assert_eq!(e.utf16(e.selection()), 4..5);
        e.compose(None, "おと", None);
        e.replace(None, "音");
        assert_eq!(e.text, "🦀音!");
        assert!(e.marked.is_none());
        assert_eq!(bytes(&e.text, 1..100), 0..e.text.len());
    }
}
