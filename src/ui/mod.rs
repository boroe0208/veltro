mod editor;
mod search_input;

use gpui::{
    Context, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent, Render, RenderImage,
    StyledText, Task, Window, div, img, prelude::*, px, rgb, size,
};
use std::{collections::HashMap, sync::Arc};

use crate::{
    platform::{
        self, applications,
        shell::{self, Action},
    },
    search::{Hit, Index},
};
use editor::Editor;
use search_input::Layout;

const INSET: f32 = 16.;
const BAR: f32 = 68.;
const ROW: f32 = 56.;
const VISIBLE: usize = 7;
pub const WIDTH: f32 = 680. + 2. * INSET;
pub const COMPACT_HEIGHT: f32 = BAR + 2. + 2. * INSET;

pub struct Launcher {
    focus: FocusHandle,
    editor: Editor,
    layout: Option<Layout>,
    dragging: bool,
    index: Index,
    indexing: bool,
    index_error: Option<String>,
    hits: Vec<Hit>,
    selected: usize,
    first: usize,
    height: f32,
    icons: HashMap<usize, Option<Arc<RenderImage>>>,
    icon_task: Option<Task<()>>,
    launching: bool,
    session: u64,
    error: Option<String>,
}

impl Launcher {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.focus.focus(window, cx);
            } else {
                platform::hide(window);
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
            focus,
            editor: Editor::default(),
            layout: None,
            dragging: false,
            index: Index::default(),
            indexing: false,
            index_error: None,
            hits: Vec::new(),
            selected: 0,
            first: 0,
            height: COMPACT_HEIGHT,
            icons: HashMap::new(),
            icon_task: None,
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
                        this.clear_icons(window);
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
        self.hits = self.index.search(&self.editor.text);
        self.selected = 0;
        self.first = 0;
        self.prepare_page(window, cx);
        let mut height = COMPACT_HEIGHT;
        if !self.editor.text.trim().is_empty() {
            height += 17. + ROW * self.hits.len().clamp(1, VISIBLE) as f32;
        }
        if self.height != height {
            self.height = height;
            window.resize(size(px(WIDTH), px(height)));
        }
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn clear_icons(&mut self, window: &mut Window) {
        self.icon_task = None;
        for icon in self.icons.drain().filter_map(|(_, icon)| icon) {
            let _ = window.drop_image(icon);
        }
    }

    fn prepare_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Dropping the previous foreground task discards late results, including
        // IDs from before a refresh. Decode only the rows that are visible.
        self.icon_task = None;
        if self.hits.is_empty() {
            return;
        }
        if self.icons.len() > 128 {
            self.clear_icons(window);
        }
        let end = self.hits.len().min(self.first + VISIBLE);
        let page = &mut self.hits[self.first..end];
        self.index.highlight(&self.editor.text, page);
        let missing: Vec<_> = page
            .iter()
            .filter(|h| !self.icons.contains_key(&h.id))
            .map(|h| (h.id, self.index.app(h.id).target.clone()))
            .collect();
        if missing.is_empty() {
            return;
        }
        self.icon_task = Some(cx.spawn(async move |this, cx| {
            for (id, target) in missing {
                let icon = cx
                    .background_spawn(async move {
                        platform::load_icon(&target).map(|bitmap| {
                            Arc::new(RenderImage::new(vec![image::Frame::new(bitmap)]))
                        })
                    })
                    .await;
                if this
                    .update(cx, |this, cx| {
                        this.icons.insert(id, icon);
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));
    }

    fn activate(&mut self, action: Action, window: &Window, cx: &mut Context<Self>) {
        if self.launching {
            return;
        }
        let Some(hit) = self.hits.get(self.selected) else {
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
        let count = self.hits.len();
        match (mods.control, key.key.as_str()) {
            (true, "q") => cx.quit(),
            (true, "r") => self.refresh(window, cx),
            (false, "escape") => platform::hide(window),
            (false, "up" | "down") if count > 0 => {
                let delta = if key.key == "up" { count - 1 } else { 1 };
                self.selected = (self.selected + delta) % count;
                self.error = None;
                let first = self
                    .first
                    .min(self.selected)
                    .max((self.selected + 1).saturating_sub(VISIBLE));
                if first != self.first {
                    self.first = first;
                    self.prepare_page(window, cx);
                }
                cx.notify();
            }
            (false, "tab") if count > 0 => {
                self.editor.replace(
                    Some(0..self.editor.text.len()),
                    &self.index.app(self.hits[self.selected].id).name,
                );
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
        let active = index == self.selected;
        let app = self.index.app(hit.id);
        let title = StyledText::new(app.name.clone()).with_highlights(
            hit.highlights.iter().cloned().map(|range| {
                (
                    range,
                    HighlightStyle {
                        color: Some(rgb(0x93ceff).into()),
                        ..Default::default()
                    },
                )
            }),
        );
        let icon = match self.icons.get(&hit.id) {
            Some(Some(icon)) => img(icon.clone()).size(px(32.)).into_any_element(),
            _ => div()
                .font_family("Segoe MDL2 Assets")
                .text_color(rgb(0xa6ccef))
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
            .h(px(ROW))
            .px(px(13.))
            .rounded(px(9.))
            .cursor_pointer()
            .when(active, |row| row.bg(rgb(0x303d50)))
            .when(!active, |row| row.hover(|style| style.bg(rgb(0x272b34))))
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
                    .child(
                        div()
                            .truncate()
                            .text_size(px(12.))
                            .line_height(px(18.))
                            .text_color(rgb(if error.is_some() { 0xffafa2 } else { 0xa8b2c2 }))
                            .child(error.unwrap_or(&app.description).clone()),
                    ),
            )
            .when(active, |row| {
                row.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(0xb7c5d9))
                        .child(format!("{} / {}", index + 1, self.hits.len())),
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
        let bar = div()
            .flex()
            .items_center()
            .h(px(BAR))
            .px(px(21.))
            .gap(px(16.))
            .child(
                div()
                    .font_family("Segoe MDL2 Assets")
                    .text_color(rgb(0xaab7cc))
                    .text_size(px(21.))
                    .child("\u{e721}"),
            )
            .child(self.input(cx))
            .child(
                div()
                    .border_1()
                    .border_color(rgb(0x414754))
                    .rounded(px(5.))
                    .px(px(6.))
                    .py(px(2.))
                    .text_size(px(12.))
                    .text_color(rgb(0xadb5c3))
                    .child(if self.indexing { "Indexing…" } else { "Esc" }),
            );
        div()
            .size_full()
            .p(px(INSET))
            .font_family("Segoe UI")
            .text_color(rgb(0xf2f5fa))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key_down))
            .child(
                div()
                    .w_full()
                    .bg(rgb(0x1c1f27))
                    .rounded(px(15.))
                    .shadow_lg()
                    .border_1()
                    .border_color(rgb(0x414754))
                    .child(bar)
                    .when(!self.editor.text.trim().is_empty(), |panel| {
                        panel.child(
                            div()
                                .border_t_1()
                                .border_color(rgb(0x323743))
                                .p(px(8.))
                                .when(self.hits.is_empty(), |list| {
                                    list.child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .h(px(ROW))
                                            .text_color(rgb(0xaab2c2))
                                            .text_size(px(14.))
                                            .child(self.empty_message()),
                                    )
                                })
                                .children(
                                    self.hits
                                        .iter()
                                        .enumerate()
                                        .skip(self.first)
                                        .take(VISIBLE)
                                        .map(|(i, hit)| self.result(i, hit, cx)),
                                ),
                        )
                    }),
            )
    }
}
