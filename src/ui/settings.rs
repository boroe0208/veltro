use super::{
    DEFAULT_WIDTH, Launcher, help,
    theme::{Palette, Theme},
};
use gpui::{Context, FontWeight, Keystroke, Window, div, prelude::*, px, rgb};
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

const MIN: usize = 3;
const MAX: usize = 8;
const MIN_WIDTH: usize = 520;
const MAX_WIDTH: usize = 1000;
const WIDTH_STEP: usize = 20;
pub(super) const HEIGHT: f32 = 402.;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub(crate) struct Appearance {
    theme: Theme,
    pub width: usize,
    pub(super) visible: usize,
    pub(super) compact: bool,
    pub(super) clipboard_history: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::Graphite,
            width: DEFAULT_WIDTH,
            visible: 7,
            compact: false,
            clipboard_history: false,
        }
    }
}

impl Appearance {
    pub(crate) fn load() -> io::Result<Self> {
        Self::read(&crate::platform::appearance_path()?)
    }

    fn read(path: &Path) -> io::Result<Self> {
        let text = match fs::read_to_string(path) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            other => other?,
        };
        let mut value: Self = toml::from_str(&text).map_err(io::Error::other)?;
        value.visible = value.visible.clamp(MIN, MAX);
        value.width = value.width.clamp(MIN_WIDTH, MAX_WIDTH);
        Ok(value)
    }

    fn save(self, path: &Path) -> io::Result<()> {
        let text = toml::to_string(&self).map_err(io::Error::other)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let temp = path.with_extension("tmp");
        fs::write(&temp, text)?;
        fs::rename(temp, path)
    }

    pub fn row_height(self) -> f32 {
        if self.compact { 44. } else { 56. }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Row {
    Theme,
    Width,
    Limit,
    Compact,
    Clipboard,
}

impl Row {
    fn step(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Theme, true) | (Self::Limit, false) => Self::Width,
            (Self::Width, true) | (Self::Compact, false) => Self::Limit,
            (Self::Limit, true) | (Self::Clipboard, false) => Self::Compact,
            (Self::Compact, true) | (Self::Theme, false) => Self::Clipboard,
            (Self::Clipboard, true) | (Self::Width, false) => Self::Theme,
        }
    }
}

pub(super) struct Settings {
    draft: Appearance,
    row: Row,
    keybinds: bool,
}

impl Settings {
    fn adjust(&mut self, forward: bool) {
        match self.row {
            Row::Theme => {
                let n = Theme::ALL.len();
                let i = Theme::ALL
                    .iter()
                    .position(|t| *t == self.draft.theme)
                    .unwrap();
                self.draft.theme = Theme::ALL[(i + if forward { 1 } else { n - 1 }) % n];
            }
            Row::Width => {
                let width = &mut self.draft.width;
                *width = if forward {
                    (*width + WIDTH_STEP).min(MAX_WIDTH)
                } else {
                    (*width - WIDTH_STEP).max(MIN_WIDTH)
                };
            }
            Row::Limit => {
                let limit = &mut self.draft.visible;
                *limit = if forward {
                    (*limit + 1).min(MAX)
                } else {
                    (*limit - 1).max(MIN)
                };
            }
            Row::Compact => self.draft.compact = !self.draft.compact,
            Row::Clipboard => self.draft.clipboard_history = !self.draft.clipboard_history,
        }
    }
}

impl Launcher {
    pub(super) fn preview(&self) -> Appearance {
        self.settings.as_ref().map_or(self.appearance, |s| s.draft)
    }

    pub(super) fn palette(&self) -> Palette {
        self.preview().theme.palette()
    }

    fn apply_appearance(&mut self, saved: Appearance, window: &mut Window, cx: &mut Context<Self>) {
        let resized = self.appearance.visible != saved.visible;
        let history_changed = self.appearance.clipboard_history != saved.clipboard_history;
        self.appearance = saved;
        if history_changed {
            self.changed(window, cx);
        } else if resized {
            // Keep the selected result in view even when shrinking a scrolled page.
            self.first = self
                .first
                .min(self.match_count().saturating_sub(saved.visible))
                .max((self.selected + 1).saturating_sub(saved.visible));
            self.prepare_page(window, cx);
        }
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_row(Row::Theme, window, cx);
    }

    pub(super) fn open_clipboard_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings_row(Row::Clipboard, window, cx);
    }

    fn open_settings_row(&mut self, row: Row, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = false;
        self.layout = None;
        self.settings = Some(Settings {
            draft: self.appearance,
            row,
            keybinds: false,
        });
        self.resize(window);
        cx.notify();
    }

    fn back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings = None;
        self.resize(window);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn save_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let Some(draft) = self.settings.as_ref().map(|s| s.draft) else {
            return;
        };
        self.saving = true;
        cx.notify();
        let save =
            cx.background_spawn(async move { draft.save(&crate::platform::appearance_path()?) });
        cx.spawn_in(window, async move |this, cx| {
            let result = save.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.saving = false;
                if result.is_err() {
                    this.settings_error =
                        Some("Couldn’t save appearance.toml. Check folder permissions.");
                    cx.notify();
                    return;
                }
                this.settings_error = None;
                this.apply_appearance(draft, window, cx);
                this.back(window, cx);
            });
        })
        .detach();
    }

    fn change(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Settings),
    ) {
        if !self.saving
            && let Some(panel) = &mut self.settings
        {
            f(panel);
            self.resize(window);
            cx.notify();
        }
    }

    pub(super) fn settings_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match (key.modifiers.control, key.key.as_str()) {
            (_, "escape") | (true, ",") if !self.saving => self.back(window, cx),
            (false, "enter") => self.save_settings(window, cx),
            (true, "tab") => self.change(window, cx, |s| s.keybinds = !s.keybinds),
            _ if self.settings.as_ref().is_some_and(|s| s.keybinds) => {}
            (false, "up" | "down" | "tab") => self.change(window, cx, |s| {
                s.row = s
                    .row
                    .step(key.key == "down" || (key.key == "tab" && !key.modifiers.shift));
            }),
            (false, "left" | "right" | "space") => {
                self.change(window, cx, |s| s.adjust(key.key != "left"))
            }
            _ => {}
        }
    }

    pub(super) fn settings_panel(&self, panel: &Settings, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let draft = panel.draft;
        let label = |row, name: &'static str| {
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(if panel.row == row { p.accent } else { p.text }))
                .child(name)
        };
        let chip = |theme: Theme| {
            let c = theme.palette();
            let active = theme == draft.theme;
            div()
                .id(theme.name())
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(7.))
                .h(px(68.))
                .px(px(11.))
                .justify_center()
                .rounded(px(10.))
                .bg(rgb(c.background))
                .border_1()
                .border_color(rgb(if active { p.accent } else { p.border }))
                .cursor_pointer()
                .hover(|s| s.border_color(rgb(p.accent)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(window, cx, |s| {
                        s.row = Row::Theme;
                        s.draft.theme = theme;
                    })
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .px(px(7.))
                        .h(px(22.))
                        .rounded(px(5.))
                        .bg(rgb(c.selected))
                        .child(div().size(px(9.)).rounded_full().bg(rgb(c.accent)))
                        .child(div().w(px(46.)).h(px(4.)).rounded_full().bg(rgb(c.muted))),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_color(rgb(c.text))
                        .text_size(px(13.))
                        .child(theme.name())
                        .when(active, |d| {
                            d.child(
                                div()
                                    .font_family("Segoe MDL2 Assets")
                                    .text_color(rgb(c.accent))
                                    .child(if cfg!(windows) { "\u{e73e}" } else { "✓" }),
                            )
                        }),
                )
        };
        let step = |which: Row, forward: bool| {
            let (id, at_limit) = if which == Row::Width {
                (
                    "width",
                    draft.width == if forward { MAX_WIDTH } else { MIN_WIDTH },
                )
            } else {
                ("limit", draft.visible == if forward { MAX } else { MIN })
            };
            div()
                .id((id, usize::from(forward)))
                .flex()
                .items_center()
                .justify_center()
                .size(px(30.))
                .rounded(px(7.))
                .bg(rgb(p.hover))
                .text_size(px(18.))
                .when(at_limit, |d| d.opacity(0.45))
                .when(!at_limit, |d| {
                    d.cursor_pointer().hover(|s| s.bg(rgb(p.selected)))
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(window, cx, |s| {
                        s.row = which;
                        s.adjust(forward);
                    })
                }))
                .child(if forward { "+" } else { "−" })
        };
        let stepper = |which, value: String| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(step(which, false))
                .child(div().w(px(64.)).text_center().child(value))
                .child(step(which, true))
        };
        let row = |which| {
            div()
                .h(px(46.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(10.))
                .rounded(px(9.))
                .px(px(12.))
                .when(panel.row == which, |d| d.bg(rgb(p.selected)))
        };
        let toggle = |which, id: &'static str, name, hint: &'static str, enabled: bool| {
            row(which)
                .id(id)
                .cursor_pointer()
                .hover(|s| s.bg(rgb(p.hover)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(window, cx, |s| {
                        s.row = which;
                        s.adjust(true);
                    })
                }))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_1()
                        .min_w_0()
                        .gap(px(12.))
                        .child(div().flex_shrink_0().child(label(which, name)))
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .text_size(px(13.))
                                .text_color(rgb(p.muted))
                                .child(hint),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .flex_shrink_0()
                        .w(px(40.))
                        .h(px(23.))
                        .px(px(4.))
                        .rounded_full()
                        .bg(rgb(if enabled { p.accent } else { p.border }))
                        .when(enabled, |d| d.justify_end())
                        .child(div().size(px(15.)).rounded_full().bg(rgb(if enabled {
                            p.background
                        } else {
                            p.text
                        }))),
                )
        };
        let keybind_cell = |shortcut: &'static str, action: &'static str| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .flex_1()
                .min_w_0()
                .gap(px(8.))
                .child(
                    div()
                        .flex_shrink_0()
                        .px(px(5.))
                        .py(px(1.))
                        .rounded(px(4.))
                        .bg(rgb(p.hover))
                        .border_1()
                        .border_color(rgb(p.border))
                        .text_size(px(12.))
                        .text_color(rgb(p.text))
                        .child(shortcut),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .child(action),
                )
        };
        let tab = |title: &'static str, keybinds| {
            let active = panel.keybinds == keybinds;
            div()
                .id(title)
                .px(px(11.))
                .py(px(6.))
                .rounded(px(6.))
                .text_size(px(13.))
                .text_color(rgb(if active { p.accent } else { p.muted }))
                .cursor_pointer()
                .when(active, |d| d.bg(rgb(p.selected)))
                .when(!active, |d| d.hover(|s| s.bg(rgb(p.hover))))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.change(window, cx, |s| s.keybinds = keybinds)
                }))
                .child(title)
        };
        let status = if self.saving {
            "Saving…"
        } else {
            self.settings_error.unwrap_or(if panel.keybinds {
                "Ctrl+Tab   Back to General"
            } else {
                "↑ ↓  Navigate    ← →  Change    Ctrl+Tab  Tabs"
            })
        };
        div()
            .text_size(px(14.))
            .px(px(20.))
            .child(
                div()
                    .h(px(54.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .text_size(px(20.))
                            .text_color(rgb(p.accent))
                            .child(if cfg!(windows) { "\u{e713}" } else { "⚙" }),
                    )
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    )
                    .child(div().flex_1())
                    .child(tab("General", false))
                    .child(tab("Keybinds", true)),
            )
            .when(!panel.keybinds, |body| {
                body.child(
                    div()
                        .h(px(106.))
                        .flex()
                        .flex_col()
                        .gap(px(9.))
                        .child(label(Row::Theme, "Theme"))
                        .child(div().flex().gap(px(10.)).children(Theme::ALL.map(chip))),
                )
                .child(
                    row(Row::Width)
                        .child(label(Row::Width, "Launcher width"))
                        .when(draft.width > self.available_width, |row| {
                            row.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(p.muted))
                                    .child(format!("Fits at {} px", self.available_width)),
                            )
                        })
                        .child(stepper(Row::Width, format!("{} px", draft.width))),
                )
                .child(
                    row(Row::Limit)
                        .child(label(Row::Limit, "Visible results"))
                        .child(stepper(Row::Limit, draft.visible.to_string())),
                )
                .child(toggle(
                    Row::Compact,
                    "compact",
                    "Compact rows",
                    "Hide paths and descriptions",
                    draft.compact,
                ))
                .child(toggle(
                    Row::Clipboard,
                    "clipboard",
                    "Clipboard history",
                    crate::platform::clipboard::HINT,
                    draft.clipboard_history,
                ))
            })
            .when(panel.keybinds, |body| {
                body.child(
                    div()
                        .h(px(290.))
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .h(px(32.))
                                .text_size(px(13.))
                                .text_color(rgb(p.muted))
                                .child("Type ? in search to find a command or shortcut."),
                        )
                        .children(help::SETTINGS_KEYBINDS.chunks(2).map(|pair| {
                            div()
                                .h(px(31.))
                                .flex()
                                .items_center()
                                .gap(px(20.))
                                .border_t_1()
                                .border_color(rgb(p.border))
                                .child(keybind_cell(pair[0].0, pair[0].1))
                                .when(pair.len() > 1, |row| {
                                    row.child(keybind_cell(pair[1].0, pair[1].1))
                                })
                        })),
                )
            })
            .child(
                div()
                    .h(px(58.))
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .border_t_1()
                    .border_color(rgb(p.border))
                    .child(
                        div()
                            .flex_1()
                            .text_size(px(12.))
                            .text_color(rgb(if self.settings_error.is_some() {
                                p.error
                            } else {
                                p.muted
                            }))
                            .child(status),
                    )
                    .child(
                        div()
                            .id("cancel")
                            .px(px(12.))
                            .py(px(7.))
                            .rounded(px(7.))
                            .cursor_pointer()
                            .hover(|s| s.bg(rgb(p.hover)))
                            .child("Cancel   Esc")
                            .on_click(cx.listener(|this, _, window, cx| {
                                if !this.saving {
                                    this.back(window, cx)
                                }
                            })),
                    )
                    .child(
                        div()
                            .id("save")
                            .px(px(14.))
                            .py(px(7.))
                            .rounded(px(7.))
                            .cursor_pointer()
                            .bg(rgb(p.accent))
                            .text_color(rgb(p.background))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Save   ↵")
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_settings(window, cx)),
                            ),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_without_touching_directory_config() {
        let root = std::env::temp_dir().join(format!("veltro-style-{}", std::process::id()));
        let path = root.join("appearance.toml");
        let mut value = Appearance::read(&path).unwrap();
        assert_eq!(value, Appearance::default());
        value.save(&path).unwrap();
        let config = root.join("config.toml");
        fs::write(&config, "# keep me").unwrap();
        for theme in Theme::ALL {
            value = Appearance {
                theme,
                width: 800,
                visible: MAX,
                compact: true,
                clipboard_history: true,
            };
            value.save(&path).unwrap();
            assert_eq!(Appearance::read(&path).unwrap(), value);
        }
        fs::write(&path, "theme = 'forest'\nvisible = 3\ncompact = true").unwrap();
        let legacy = Appearance::read(&path).unwrap();
        assert_eq!(legacy.width, DEFAULT_WIDTH);
        assert_eq!(legacy.theme, Theme::Forest);
        assert!(legacy.compact);
        assert!(!legacy.clipboard_history);
        fs::write(&path, "visible = 0\nwidth = 1").unwrap();
        assert_eq!(Appearance::read(&path).unwrap().visible, MIN);
        assert_eq!(Appearance::read(&path).unwrap().width, MIN_WIDTH);
        fs::write(&path, "visible = 900\nwidth = 99999").unwrap();
        assert_eq!(Appearance::read(&path).unwrap().visible, MAX);
        assert_eq!(Appearance::read(&path).unwrap().width, MAX_WIDTH);
        fs::write(&path, "theme = 'oops'").unwrap();
        assert!(Appearance::read(&path).is_err());
        assert_eq!(fs::read_to_string(config).unwrap(), "# keep me");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn navigation_wraps_and_edits_a_draft() {
        let saved = Appearance::default();
        let mut panel = Settings {
            draft: saved,
            row: Row::Theme,
            keybinds: false,
        };
        panel.adjust(false);
        assert_eq!(panel.draft.theme, Theme::Daylight);
        panel.row = panel.row.step(true);
        panel.adjust(true);
        assert_eq!(panel.draft.width, DEFAULT_WIDTH + WIDTH_STEP);
        assert_eq!(saved.width, DEFAULT_WIDTH);
        for _ in 0..50 {
            panel.adjust(false);
        }
        assert_eq!(panel.draft.width, MIN_WIDTH);
        for _ in 0..50 {
            panel.adjust(true);
        }
        assert_eq!(panel.draft.width, MAX_WIDTH);
        panel.row = panel.row.step(true);
        panel.adjust(true);
        panel.adjust(true);
        assert_eq!(panel.draft.visible, MAX);
        panel.row = panel.row.step(true);
        panel.adjust(false);
        assert!(panel.draft.compact);
        panel.row = panel.row.step(true);
        assert!(panel.row == Row::Clipboard);
        panel.adjust(true);
        assert!(panel.draft.clipboard_history);
        assert!(Row::Theme.step(false) == Row::Clipboard);
        assert!(panel.row.step(true) == Row::Theme);
        assert_eq!(saved, Appearance::default());
    }
}
