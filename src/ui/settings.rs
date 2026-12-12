use super::{
    DEFAULT_WIDTH, Launcher,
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
pub(super) const HEIGHT: f32 = 410.;

#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[serde(default)]
pub(crate) struct Appearance {
    theme: Theme,
    pub width: usize,
    pub(super) visible: usize,
    pub(super) compact: bool,
}

impl Default for Appearance {
    fn default() -> Self {
        Self {
            theme: Theme::Graphite,
            width: DEFAULT_WIDTH,
            visible: 7,
            compact: false,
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
}

impl Row {
    fn step(self, forward: bool) -> Self {
        match (self, forward) {
            (Self::Theme, true) | (Self::Limit, false) => Self::Width,
            (Self::Width, true) | (Self::Compact, false) => Self::Limit,
            (Self::Limit, true) | (Self::Theme, false) => Self::Compact,
            (Self::Compact, true) | (Self::Width, false) => Self::Theme,
        }
    }
}

pub(super) struct Settings {
    draft: Appearance,
    row: Row,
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
        self.appearance = saved;
        if resized {
            // Keep the selected result in view even when shrinking a scrolled page.
            self.first = self
                .first
                .min(self.index.match_count().saturating_sub(saved.visible))
                .max((self.selected + 1).saturating_sub(saved.visible));
            self.prepare_page(window, cx);
        }
    }

    pub(super) fn open_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.dragging = false;
        self.layout = None;
        self.settings = Some(Settings {
            draft: self.appearance,
            row: Row::Theme,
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
                .h(px(74.))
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
                                    .child("\u{e73e}"),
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
                .h(px(56.))
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(9.))
                .px(px(12.))
                .when(panel.row == which, |d| d.bg(rgb(p.selected)))
        };
        let status = if self.saving {
            "Saving…"
        } else {
            self.settings_error
                .unwrap_or("↑ ↓   Navigate       ← →   Change")
        };
        div()
            .text_size(px(14.))
            .px(px(20.))
            .child(
                div()
                    .h(px(60.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .font_family("Segoe MDL2 Assets")
                            .text_size(px(20.))
                            .text_color(rgb(p.accent))
                            .child("\u{e713}"),
                    )
                    .child(
                        div()
                            .text_size(px(21.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Settings"),
                    ),
            )
            .child(
                div()
                    .h(px(120.))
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
            .child(
                row(Row::Compact)
                    .id("compact")
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(p.hover)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.change(window, cx, |s| {
                            s.row = Row::Compact;
                            s.adjust(true);
                        })
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .child(label(Row::Compact, "Compact rows"))
                            .child(
                                div()
                                    .text_size(px(13.))
                                    .text_color(rgb(p.muted))
                                    .child("Hide paths and descriptions"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .w(px(40.))
                            .h(px(23.))
                            .px(px(4.))
                            .rounded_full()
                            .bg(rgb(if draft.compact { p.accent } else { p.border }))
                            .when(draft.compact, |d| d.justify_end())
                            .child(div().size(px(15.)).rounded_full().bg(rgb(if draft.compact {
                                p.background
                            } else {
                                p.text
                            }))),
                    ),
            )
            .child(
                div()
                    .h(px(62.))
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
        let root = std::env::temp_dir().join(format!("winlaunch-style-{}", std::process::id()));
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
            };
            value.save(&path).unwrap();
            assert_eq!(Appearance::read(&path).unwrap(), value);
        }
        fs::write(&path, "theme = 'forest'\nvisible = 3\ncompact = true").unwrap();
        let legacy = Appearance::read(&path).unwrap();
        assert_eq!(legacy.width, DEFAULT_WIDTH);
        assert_eq!(legacy.theme, Theme::Forest);
        assert!(legacy.compact);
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
        assert!(panel.row.step(true) == Row::Theme);
        assert_eq!(saved, Appearance::default());
    }
}
