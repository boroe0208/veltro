mod editor;
mod icons;
mod search_input;
mod settings;
mod theme;
pub(crate) use settings::Appearance;
use settings::Settings;

use gpui::{
    Context, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent, Render, StyledText, Window,
    div, img, prelude::*, px, rgb, size,
};

use crate::{
    platform::{
        self, applications,
        shell::{self, Action},
    },
    search::{Hit, Index},
};
use editor::Editor;
use icons::IconCache;
use search_input::Layout;

const BAR: f32 = 68.;
const DEFAULT_WIDTH: usize = 680;
pub const COMPACT_HEIGHT: f32 = BAR;

pub struct Launcher {
    appearance: Appearance,
    settings: Option<Settings>,
    saving: bool,
    settings_error: Option<&'static str>,
    focus: FocusHandle,
    editor: Editor,
    layout: Option<Layout>,
    dragging: bool,
    index: Index,
    indexing: bool,
    index_error: Option<String>,
    page: Vec<Hit>,
    selected: usize,
    first: usize,
    width: usize,
    available_width: usize,
    height: f32,
    icons: IconCache,
    launching: bool,
    session: u64,
    error: Option<String>,
}

impl Launcher {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        saved: std::io::Result<Appearance>,
    ) -> Self {
        let settings_error = saved
            .is_err()
            .then_some("Couldn’t read appearance.toml. Save to replace it.");
        let appearance = saved.unwrap_or_default();
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.focus.focus(window, cx);
                this.available_width = platform::available_width(window).unwrap_or(usize::MAX);
                this.resize(window);
            } else {
                platform::hide(window);
                this.settings = None;
                this.session += 1;
                this.launching = false;
                this.editor = Editor::default();
                this.dragging = false;
                this.layout = None;
                this.changed(window, cx);
            }
        })
        .detach();
        let mut launcher = Self {
            appearance,
            settings: None,
            saving: false,
            settings_error,
            focus,
            editor: Editor::default(),
            layout: None,
            dragging: false,
            index: Index::default(),
            indexing: false,
            index_error: None,
            page: Vec::new(),
            selected: 0,
            first: 0,
            width: appearance.width,
            available_width: usize::MAX,
            height: COMPACT_HEIGHT,
            icons: IconCache::default(),
            launching: false,
            session: 0,
            error: None,
        };
        launcher.refresh(window, cx);
        launcher
    }

    fn refresh(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.indexing {
            return;
        }
        self.indexing = true;
        self.index_error = None;
        let task = cx.background_spawn(async { applications::discover().map(Index::new) });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.indexing = false;
                match result {
                    Ok(index) => {
                        this.icons.clear(window);
                        this.index = index;
                    }
                    Err(message) => this.index_error = Some(message),
                }
                this.changed(window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.error = None;
        self.index.search(&self.editor.text);
        self.selected = 0;
        self.first = 0;
        self.prepare_page(window, cx);
        self.resize(window);
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn resize(&mut self, window: &mut Window) {
        let mut height = COMPACT_HEIGHT;
        if self.settings.is_some() {
            height += settings::HEIGHT - BAR;
        } else if !self.editor.text.trim().is_empty() {
            height += 17.
                + self.appearance.row_height()
                    * self.index.match_count().clamp(1, self.appearance.visible) as f32;
        }
        let width = self.preview().width.min(self.available_width);
        if self.height != height || self.width != width {
            self.width = width;
            self.height = height;
            window.resize(size(px(width as f32), px(height)));
        }
    }

    fn prepare_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.index
            .page(self.first, self.appearance.visible, &mut self.page);
        self.icons.request(&self.page, &self.index, window, cx);
    }

    fn selected_hit(&self) -> Option<&Hit> {
        self.page.get(self.selected.checked_sub(self.first)?)
    }

    fn activate(&mut self, action: Action, window: &Window, cx: &mut Context<Self>) {
        if self.launching {
            return;
        }
        let Some(hit) = self.selected_hit() else {
            return;
        };
        let app = self.index.app(hit.id).clone();
        let session = self.session;
        self.launching = true;
        self.error = None;
        let launch = cx.background_spawn(async move { shell::launch(&app, action) });
        cx.spawn_in(window, async move |this, cx| {
            let result = launch.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.session != session {
                    return;
                }
                this.launching = false;
                match result {
                    Ok(()) => platform::hide(window),
                    Err(message) => {
                        this.error = Some(message);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = &event.keystroke;
        let mods = key.modifiers;
        if event.prefer_character_input || mods.alt || mods.platform || self.editor.marked.is_some()
        {
            return;
        }
        if mods.control && key.key == "q" {
            cx.quit();
            return;
        }
        if self.settings.is_some() {
            if !event.is_held || matches!(key.key.as_str(), "up" | "down" | "left" | "right") {
                self.settings_key(key, window, cx);
            }
            window.prevent_default();
            cx.stop_propagation();
            return;
        }
        let count = self.index.match_count();
        match (mods.control, key.key.as_str()) {
            (true, ",") if !event.is_held && !self.launching => self.open_settings(window, cx),
            (true, "r") => self.refresh(window, cx),
            (false, "escape") => platform::hide(window),
            (false, "up" | "down") if count > 0 => {
                let delta = if key.key == "up" { count - 1 } else { 1 };
                self.selected = (self.selected + delta) % count;
                self.error = None;
                let first = self
                    .first
                    .min(self.selected)
                    .max((self.selected + 1).saturating_sub(self.appearance.visible));
                if first != self.first {
                    self.first = first;
                    self.prepare_page(window, cx);
                }
                cx.notify();
            }
            (false, "tab") if count > 0 => {
                let Some(id) = self.selected_hit().map(|hit| hit.id) else {
                    return;
                };
                self.editor
                    .replace(Some(0..self.editor.text.len()), &self.index.app(id).name);
                self.changed(window, cx);
            }
            (_, "enter") if !event.is_held => {
                let action = if !mods.control {
                    Action::Open
                } else if mods.shift {
                    Action::Elevate
                } else {
                    Action::Reveal
                };
                self.activate(action, window, cx);
            }
            _ if self.edit_key(key, window, cx) => {}
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn result(&self, index: usize, hit: &Hit, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let active = index == self.selected;
        let app = self.index.app(hit.id);
        let title = StyledText::new(app.name.clone()).with_highlights(
            hit.highlights.iter().cloned().map(|range| {
                (
                    range,
                    HighlightStyle {
                        color: Some(rgb(p.accent).into()),
                        ..Default::default()
                    },
                )
            }),
        );
        let icon = match self.icons.get(hit.id) {
            Some(icon) => img(icon.clone())
                .size(px(if self.appearance.compact { 26. } else { 32. }))
                .into_any_element(),
            _ => div()
                .font_family("Segoe MDL2 Assets")
                .text_color(rgb(p.accent))
                .text_size(px(18.))
                .child("\u{e71d}")
                .into_any_element(),
        };
        let error = self.error.as_ref().filter(|_| active);
        div()
            .id(index)
            .flex()
            .items_center()
            .gap(px(13.))
            .h(px(self.appearance.row_height()))
            .px(px(13.))
            .rounded(px(9.))
            .cursor_pointer()
            .when(active, |row| row.bg(rgb(p.selected)))
            .when(!active, |row| row.hover(|style| style.bg(rgb(p.hover))))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.selected = index;
                this.activate(Action::Open, window, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(34.))
                    .flex_shrink_0()
                    .child(icon),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .text_size(px(15.))
                            .line_height(px(21.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(title),
                    )
                    .when(!self.appearance.compact || error.is_some(), |body| {
                        body.child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(rgb(if error.is_some() { p.error } else { p.muted }))
                                .child(error.unwrap_or(&app.description).clone()),
                        )
                    }),
            )
            .when(active, |row| {
                row.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .child(format!("{} / {}", index + 1, self.index.match_count())),
                )
            })
    }

    fn empty_message(&self) -> String {
        if self.indexing {
            "Finding applications…".into()
        } else {
            self.index_error
                .clone()
                .unwrap_or_else(|| "No matching applications".into())
        }
    }
}

impl Render for Launcher {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let root = div()
            .size_full()
            .bg(rgb(p.background))
            .font_family("Segoe UI")
            .text_color(rgb(p.text))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down));
        if let Some(settings) = &self.settings {
            return root.child(self.settings_panel(settings, cx));
        }
        let bar = div()
            .flex()
            .items_center()
            .h(px(BAR))
            .px(px(21.))
            .gap(px(16.))
            .child(
                div()
                    .font_family("Segoe MDL2 Assets")
                    .text_color(rgb(p.muted))
                    .text_size(px(21.))
                    .child("\u{e721}"),
            )
            .child(self.input(cx))
            .child(
                div()
                    .border_1()
                    .border_color(rgb(p.border))
                    .rounded(px(5.))
                    .px(px(6.))
                    .py(px(2.))
                    .text_size(px(12.))
                    .text_color(rgb(p.muted))
                    .child(if self.indexing { "Indexing…" } else { "Esc" }),
            );
        root.child(bar)
            .when(!self.editor.text.trim().is_empty(), |panel| {
                panel.child(
                    div()
                        .border_t_1()
                        .border_color(rgb(p.border))
                        .p(px(8.))
                        .when(self.page.is_empty(), |list| {
                            list.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .h(px(self.appearance.row_height()))
                                    .text_color(rgb(p.muted))
                                    .text_size(px(14.))
                                    .child(self.empty_message()),
                            )
                        })
                        .children(
                            self.page
                                .iter()
                                .enumerate()
                                .map(|(i, hit)| self.result(self.first + i, hit, cx)),
                        ),
                )
            })
    }
}
