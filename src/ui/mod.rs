mod clipboard;
mod editor;
mod help;
mod icons;
mod search_input;
mod settings;
mod theme;
pub(crate) use settings::Appearance;
use settings::Settings;

use std::{
    borrow::Cow,
    sync::mpsc::{Receiver, TryRecvError},
};

use gpui::{
    Context, FocusHandle, FontWeight, HighlightStyle, KeyDownEvent, Render, StyledText, Task,
    Window, div, img, prelude::*, px, rgb, size,
};

use crate::{
    calc,
    platform::{
        self, Clip, applications,
        shell::{self, Action},
    },
    search::{Hit, Index},
};
use editor::Editor;
use help::HelpAction;
use icons::IconCache;
use search_input::Layout;

const BAR: f32 = 68.;
const HINT_BAR: f32 = 30.;
const DEFAULT_WIDTH: usize = 680;
pub const COMPACT_HEIGHT: f32 = BAR;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    App,
    Clipboard,
    Calc,
    Help,
}

struct CalcView {
    expression: String,
    result: Result<String, calc::CalcError>,
}

struct Notice {
    text: String,
    is_error: bool,
}

fn enter_action(control: bool, shift: bool) -> Action {
    if !control {
        Action::Open
    } else if shift {
        Action::Reveal
    } else {
        Action::Elevate
    }
}

fn can_apply_action(mode: Mode, action: Action) -> bool {
    matches!(mode, Mode::App) || action == Action::Open
}

fn non_app_action_message(mode: Mode, action: Action) -> String {
    let subject = match mode {
        Mode::Clipboard => "Clipboard items",
        Mode::Calc => "Calculator results",
        Mode::Help => "Help commands",
        Mode::App => "Applications",
    };
    match action {
        Action::Elevate => format!("{subject} can’t run as administrator — press Enter."),
        Action::Reveal => format!("{subject} can’t be revealed in a folder — press Enter."),
        Action::Open => String::new(),
    }
}

pub struct Launcher {
    appearance: Appearance,
    settings: Option<Settings>,
    saving: bool,
    settings_error: Option<&'static str>,
    focus: FocusHandle,
    editor: Editor,
    layout: Option<Layout>,
    dragging: bool,
    history: Option<clipboard::History>,
    calc: Option<CalcView>,
    help: Option<Vec<usize>>,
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
    launching: Option<Action>,
    session: u64,
    notice: Option<Notice>,
}

impl Launcher {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        saved: std::io::Result<Appearance>,
        startup_index: Option<Receiver<Result<Index, String>>>,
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
                this.launching = None;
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
            history: None,
            calc: None,
            help: None,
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
            launching: None,
            session: 0,
            notice: None,
        };
        match startup_index {
            Some(rx) => match rx.try_recv() {
                Ok(Ok(index)) => {
                    launcher.index = index;
                }
                Ok(Err(message)) => {
                    launcher.index_error = Some(message);
                }
                Err(TryRecvError::Empty) => {
                    launcher.indexing = true;
                    let task = cx.background_spawn(async move {
                        rx.recv()
                            .unwrap_or_else(|_| applications::discover().map(Index::new))
                    });
                    launcher.await_index(task, false, window, cx);
                }
                Err(TryRecvError::Disconnected) => launcher.refresh(false, window, cx),
            },
            None => launcher.refresh(false, window, cx),
        }
        launcher
    }

    fn mode(&self) -> Mode {
        if self.help.is_some() {
            Mode::Help
        } else if self.calc.is_some() {
            Mode::Calc
        } else if self.history.is_some() {
            Mode::Clipboard
        } else {
            Mode::App
        }
    }

    fn set_notice(&mut self, text: String, is_error: bool) {
        self.notice = Some(Notice { text, is_error });
    }

    fn await_index(
        &mut self,
        task: Task<Result<Index, String>>,
        manual: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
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
                if this.mode() == Mode::App {
                    this.changed(window, cx);
                    if manual {
                        if this.index_error.is_some() {
                            this.set_notice("Refresh failed".into(), true);
                        } else {
                            this.set_notice("App index refreshed".into(), false);
                        }
                        cx.notify();
                    }
                } else {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn refresh(&mut self, manual: bool, window: &Window, cx: &mut Context<Self>) {
        if self.indexing {
            return;
        }
        self.indexing = true;
        self.index_error = None;
        let task = cx.background_spawn(async { applications::discover().map(Index::new) });
        self.await_index(task, manual, window, cx);
        cx.notify();
    }

    fn changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        if let Some(filter) = help::parse_query(&self.editor.text) {
            self.help = Some(help::search(filter));
            self.clear_history(window);
            self.calc = None;
        } else if let Some(expr) = calc::parse_query(&self.editor.text) {
            self.calc = Some(CalcView {
                expression: expr.to_owned(),
                result: calc::evaluate(expr),
            });
            self.clear_history(window);
            self.help = None;
        } else {
            self.help = None;
            self.calc = None;
            if !self.search_history(window, cx) {
                self.index.search(&self.editor.text);
            }
        }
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
                    * self.match_count().clamp(1, self.appearance.visible) as f32
                + HINT_BAR;
        }
        let width = self.preview().width.min(self.available_width);
        if self.height != height || self.width != width {
            self.width = width;
            self.height = height;
            window.resize(size(px(width as f32), px(height)));
        }
    }

    fn match_count(&self) -> usize {
        if let Some(items) = &self.help {
            items.len()
        } else if let Some(calc) = &self.calc {
            usize::from(calc.result.is_ok())
        } else if let Some(history) = &self.history {
            history.len()
        } else {
            self.index.match_count()
        }
    }

    fn prepare_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(history) = &mut self.history {
            self.page.clear();
            history.request(self.first, self.appearance.visible, cx);
        } else if self.help.is_some() || self.calc.is_some() {
            self.page.clear();
        } else {
            self.index
                .page(self.first, self.appearance.visible, &mut self.page);
        }
        self.icons.request(&self.page, &self.index, window, cx);
    }

    fn selected_hit(&self) -> Option<&Hit> {
        self.page.get(self.selected.checked_sub(self.first)?)
    }

    pub(super) fn copy_current_result(
        &mut self,
        close: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if self.launching.is_some() {
            return;
        }
        let Some(value) = self
            .calc
            .as_ref()
            .and_then(|calc| calc.result.as_ref().ok())
            .cloned()
        else {
            return;
        };
        let feedback = (!close).then(|| format!("Copied {value}"));
        self.copy_clip(Clip::Text(value), feedback, window, cx);
    }

    fn copy_clip(
        &mut self,
        clip: Clip,
        feedback: Option<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        #[cfg(windows)]
        let task = cx.spawn(async move |_, _| platform::clipboard::copy(&clip).await);
        #[cfg(target_os = "linux")]
        let task = cx.background_spawn(async move { platform::clipboard::copy(&clip) });
        self.await_action(Action::Open, task, feedback, window, cx);
    }

    fn activate(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
        if self.launching.is_some() {
            return;
        }
        let mode = self.mode();
        if !can_apply_action(mode, action) {
            self.set_notice(non_app_action_message(mode, action), true);
            cx.notify();
            return;
        }
        match mode {
            Mode::Help => {
                let Some(&item_idx) = self
                    .help
                    .as_ref()
                    .and_then(|items| items.get(self.selected))
                else {
                    return;
                };
                let item = help::ITEMS[item_idx];
                match item.action {
                    HelpAction::Insert(prefix) => {
                        self.editor.replace(Some(0..self.editor.text.len()), prefix);
                        self.changed(window, cx);
                    }
                    HelpAction::Clipboard(prefix) => {
                        if self.appearance.clipboard_history {
                            self.editor.replace(Some(0..self.editor.text.len()), prefix);
                            self.changed(window, cx);
                        } else {
                            self.editor = Editor::default();
                            self.changed(window, cx);
                            self.open_clipboard_settings(window, cx);
                        }
                    }
                    HelpAction::OpenSettings => {
                        self.editor = Editor::default();
                        self.changed(window, cx);
                        self.open_settings(window, cx);
                    }
                    HelpAction::RefreshIndex => {
                        self.editor = Editor::default();
                        self.changed(window, cx);
                        self.refresh(true, window, cx);
                    }
                    HelpAction::Info => {
                        self.set_notice(format!("{} — {}", item.badge, item.title), false);
                        cx.notify();
                    }
                }
            }
            Mode::Calc => self.copy_current_result(true, window, cx),
            Mode::Clipboard => {
                let Some(clip) = self
                    .history
                    .as_ref()
                    .and_then(|history| history.get(self.selected))
                    .cloned()
                else {
                    return;
                };
                self.copy_clip(clip, None, window, cx);
            }
            Mode::App => {
                let Some(hit) = self.selected_hit() else {
                    return;
                };
                let app = self.index.app(hit.id).clone();
                let launch = cx.background_spawn(async move { shell::launch(&app, action) });
                self.await_action(action, launch, None, window, cx);
            }
        }
    }

    fn await_action(
        &mut self,
        action: Action,
        launch: Task<Result<(), String>>,
        feedback: Option<String>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let session = self.session;
        self.launching = Some(action);
        self.notice = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = launch.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.session != session {
                    return;
                }
                this.launching = None;
                match result {
                    Ok(()) => {
                        if let Some(message) = feedback {
                            this.set_notice(message, false);
                            cx.notify();
                        } else {
                            platform::hide(window);
                        }
                    }
                    Err(message) => {
                        this.set_notice(message, true);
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
        let count = self.match_count();
        match (mods.control, key.key.as_str()) {
            (true, ",") if !event.is_held && self.launching.is_none() => {
                self.open_settings(window, cx)
            }
            (true, "r") if self.history.is_some() => {
                self.clear_history(window);
                self.begin_history(false, window, cx);
                self.changed(window, cx);
                self.set_notice("Refreshing clipboard history…".into(), false);
                cx.notify();
            }
            (true, "r") => self.refresh(true, window, cx),
            (false, "escape") => platform::hide(window),
            (false, "up" | "down") if count > 0 => {
                let delta = if key.key == "up" { count - 1 } else { 1 };
                self.selected = (self.selected + delta) % count;
                self.notice = None;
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
            (false, "tab") if count > 0 => match self.mode() {
                Mode::Calc => {
                    if let Some(value) = self
                        .calc
                        .as_ref()
                        .and_then(|calc| calc.result.as_ref().ok())
                        .cloned()
                    {
                        let next = format!("={value}");
                        self.editor.replace(Some(0..self.editor.text.len()), &next);
                        self.changed(window, cx);
                        self.set_notice(format!("Inserted {next}"), false);
                        cx.notify();
                    }
                }
                Mode::Help => {
                    if let Some(&item_idx) = self
                        .help
                        .as_ref()
                        .and_then(|items| items.get(self.selected))
                    {
                        match help::ITEMS[item_idx].action {
                            HelpAction::Insert(prefix) => {
                                self.editor.replace(Some(0..self.editor.text.len()), prefix);
                                self.changed(window, cx);
                            }
                            HelpAction::Clipboard(prefix) if self.appearance.clipboard_history => {
                                self.editor.replace(Some(0..self.editor.text.len()), prefix);
                                self.changed(window, cx);
                            }
                            _ => {}
                        }
                    }
                }
                Mode::App => {
                    let Some(id) = self.selected_hit().map(|hit| hit.id) else {
                        return;
                    };
                    self.editor
                        .replace(Some(0..self.editor.text.len()), &self.index.app(id).name);
                    self.changed(window, cx);
                }
                Mode::Clipboard => {}
            },
            (_, "enter") if !event.is_held => {
                let action = enter_action(mods.control, mods.shift);
                self.activate(action, window, cx);
            }
            _ if self.edit_key(key, window, cx) => {}
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn result(&self, index: usize, cx: &Context<Self>) -> impl IntoElement {
        let p = self.palette();
        let mode = self.mode();
        let active = index == self.selected;
        let (title, icon, description, right_label) = match mode {
            Mode::Help => {
                let item = help::ITEMS[self.help.as_ref().unwrap()[index]];
                let badge = div()
                    .px(px(7.))
                    .py(px(2.))
                    .rounded(px(5.))
                    .bg(rgb(p.hover))
                    .border_1()
                    .border_color(rgb(if active { p.accent } else { p.border }))
                    .text_color(rgb(p.accent))
                    .text_size(px(11.5))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(item.badge)
                    .into_any_element();
                let right = if matches!(item.action, HelpAction::Info) {
                    format!("{} / {}", index + 1, self.match_count())
                } else {
                    format!("↵  {} / {}", index + 1, self.match_count())
                };
                (
                    StyledText::new(item.title),
                    badge,
                    Cow::Borrowed(item.description),
                    right,
                )
            }
            Mode::Calc => {
                let calc = self.calc.as_ref().unwrap();
                let value = calc.result.as_ref().unwrap();
                let badge = div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .size(px(30.))
                    .rounded(px(7.))
                    .bg(rgb(p.hover))
                    .border_1()
                    .border_color(rgb(p.accent))
                    .text_color(rgb(p.accent))
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("=")
                    .into_any_element();
                (
                    StyledText::new(value.clone()),
                    badge,
                    Cow::Owned(format!("= {}   ·   Enter to copy", calc.expression)),
                    "Copy  ↵".into(),
                )
            }
            Mode::Clipboard => {
                let history = self.history.as_ref().unwrap();
                let badge = |label: &'static str| {
                    div()
                        .text_color(rgb(p.accent))
                        .text_size(px(13.))
                        .child(label)
                        .into_any_element()
                };
                let (title, icon, desc) = match history.get(index).unwrap() {
                    Clip::Text(text) => (
                        StyledText::new(clipboard::preview(text)),
                        badge("Aa"),
                        "Enter to copy full text",
                    ),
                    Clip::Image(_) => {
                        let (title, icon) = if let Some(preview) = history.preview(index) {
                            (
                                preview.title.clone(),
                                img(preview.image.clone())
                                    .w(px(76.))
                                    .h(px(self.appearance.row_height() - 10.))
                                    .object_fit(gpui::ObjectFit::Contain)
                                    .into_any_element(),
                            )
                        } else {
                            ("Image".into(), badge("IMG"))
                        };
                        (StyledText::new(title), icon, "Enter to copy image")
                    }
                };
                (
                    title,
                    icon,
                    Cow::Borrowed(desc),
                    format!("{} / {}", index + 1, self.match_count()),
                )
            }
            Mode::App => {
                let hit = &self.page[index - self.first];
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
                        .child(if cfg!(windows) { "\u{e71d}" } else { "▣" })
                        .into_any_element(),
                };
                (
                    title,
                    icon,
                    app.description(),
                    format!("{} / {}", index + 1, self.match_count()),
                )
            }
        };
        let icon_width = match mode {
            Mode::Clipboard | Mode::Help => 76.,
            Mode::Calc => 42.,
            Mode::App => 34.,
        };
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
                    .w(px(icon_width))
                    .h(px(self.appearance.row_height() - 10.))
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
                    .when(!self.appearance.compact, |body| {
                        body.child(
                            div()
                                .truncate()
                                .text_size(px(12.))
                                .line_height(px(18.))
                                .text_color(rgb(p.muted))
                                .child(description.into_owned()),
                        )
                    }),
            )
            .when(active, |row| {
                row.child(
                    div()
                        .flex_shrink_0()
                        .text_size(px(12.))
                        .text_color(rgb(p.muted))
                        .child(right_label),
                )
            })
    }

    fn empty_message(&self) -> (String, bool) {
        if self.help.is_some() {
            ("No matching commands or shortcuts".into(), false)
        } else if let Some(calc) = &self.calc {
            match &calc.result {
                Err(err) => {
                    let is_err = matches!(
                        err,
                        calc::CalcError::DivisionByZero
                            | calc::CalcError::Overflow
                            | calc::CalcError::TooDeep
                            | calc::CalcError::TooLong
                    );
                    (err.message().into(), is_err)
                }
                Ok(_) => (String::new(), false),
            }
        } else if let Some(history) = &self.history {
            (history.message.into(), false)
        } else if self.indexing {
            ("Finding applications…".into(), false)
        } else {
            (
                self.index_error
                    .clone()
                    .unwrap_or_else(|| "No matching applications".into()),
                self.index_error.is_some(),
            )
        }
    }

    fn hint_bar(&self) -> impl IntoElement {
        let p = self.palette();
        let (text, color) = if let Some(notice) = &self.notice {
            (
                notice.text.clone(),
                if notice.is_error { p.error } else { p.accent },
            )
        } else {
            let hint = match self.mode() {
                Mode::Help => {
                    "↵ Run command   ·   ↑ ↓ Navigate   ·   Ctrl+, Settings   ·   Esc Close"
                }
                Mode::Calc => "↵ Copy result   ·   Ctrl+C Copy   ·   Tab Reuse   ·   ? Help",
                Mode::Clipboard => {
                    "↵ Copy   ·   Ctrl+R Refresh   ·   cl img   ·   \"exact\"   ·   ? Help"
                }
                Mode::App => {
                    "↵ Open   ·   Ctrl+↵ Admin   ·   Ctrl+⇧+↵ Reveal   ·   Tab Complete   ·   ? Help"
                }
            };
            (hint.to_owned(), p.muted)
        };
        div()
            .h(px(HINT_BAR))
            .border_t_1()
            .border_color(rgb(p.border))
            .px(px(16.))
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(11.5))
                    .text_color(rgb(color))
                    .child(text),
            )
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
        let mode = self.mode();
        let accent_badge =
            matches!(mode, Mode::Help | Mode::Calc | Mode::Clipboard) || self.launching.is_some();
        let badge_label = match self.launching {
            Some(Action::Elevate) => "Admin…",
            Some(Action::Reveal) => "Reveal…",
            Some(Action::Open) if matches!(mode, Mode::Clipboard | Mode::Calc) => "Copying…",
            Some(Action::Open) => "Opening…",
            None => match mode {
                Mode::Help => "Help",
                Mode::Calc => "Calc",
                Mode::Clipboard => "Clipboard",
                Mode::App if self.indexing => "Indexing…",
                Mode::App if self.editor.text.trim().is_empty() && self.notice.is_some() => {
                    self.notice.as_ref().unwrap().text.as_str()
                }
                Mode::App => "Esc",
            },
        };
        let bar = div()
            .flex()
            .items_center()
            .h(px(BAR))
            .px(px(21.))
            .gap(px(12.))
            .child(
                div()
                    .font_family("Segoe MDL2 Assets")
                    .text_color(rgb(p.muted))
                    .text_size(px(21.))
                    .child(if cfg!(windows) { "\u{e721}" } else { "⌕" }),
            )
            .child(self.input(cx))
            .child(
                div()
                    .id("help-toggle")
                    .flex_shrink_0()
                    .border_1()
                    .border_color(rgb(if mode == Mode::Help {
                        p.accent
                    } else {
                        p.border
                    }))
                    .rounded(px(5.))
                    .px(px(6.))
                    .py(px(2.))
                    .text_size(px(12.))
                    .text_color(rgb(if mode == Mode::Help {
                        p.accent
                    } else {
                        p.muted
                    }))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(p.hover)))
                    .on_click(cx.listener(|this, _, window, cx| {
                        if this.mode() == Mode::Help {
                            this.editor = Editor::default();
                        } else {
                            this.editor.replace(Some(0..this.editor.text.len()), "?");
                        }
                        this.changed(window, cx);
                    }))
                    .child("?"),
            )
            .child(
                div()
                    .flex_shrink_0()
                    .border_1()
                    .border_color(rgb(if accent_badge { p.accent } else { p.border }))
                    .rounded(px(5.))
                    .px(px(6.))
                    .py(px(2.))
                    .text_size(px(12.))
                    .text_color(rgb(if accent_badge { p.accent } else { p.muted }))
                    .child(badge_label.to_owned()),
            );
        root.child(bar)
            .when(!self.editor.text.trim().is_empty(), |panel| {
                panel
                    .child(
                        div()
                            .border_t_1()
                            .border_color(rgb(p.border))
                            .p(px(8.))
                            .when(self.match_count() == 0, |list| {
                                let (empty_text, empty_is_error) = self.empty_message();
                                list.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .h(px(self.appearance.row_height()))
                                        .px(px(12.))
                                        .text_color(rgb(if empty_is_error {
                                            p.error
                                        } else {
                                            p.muted
                                        }))
                                        .text_size(px(14.))
                                        .child(div().min_w_0().truncate().child(empty_text)),
                                )
                            })
                            .children(
                                (self.first..self.match_count())
                                    .take(self.appearance.visible)
                                    .map(|index| self.result(index, cx)),
                            ),
                    )
                    .child(self.hint_bar())
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_enter_modifiers_to_open_elevate_and_reveal() {
        assert!(enter_action(false, false) == Action::Open);
        assert!(enter_action(false, true) == Action::Open);
        assert!(enter_action(true, false) == Action::Elevate);
        assert!(enter_action(true, true) == Action::Reveal);
    }

    #[test]
    fn never_elevates_or_reveals_clipboard_calc_or_help_entries() {
        assert!(can_apply_action(Mode::App, Action::Open));
        assert!(can_apply_action(Mode::App, Action::Elevate));
        assert!(can_apply_action(Mode::App, Action::Reveal));

        for mode in [Mode::Clipboard, Mode::Calc, Mode::Help] {
            assert!(can_apply_action(mode, Action::Open));
            assert!(!can_apply_action(mode, Action::Elevate));
            assert!(!can_apply_action(mode, Action::Reveal));
            assert!(non_app_action_message(mode, Action::Elevate).contains("administrator"));
            assert!(non_app_action_message(mode, Action::Reveal).contains("folder"));
        }
    }
}
