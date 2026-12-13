use std::ops::Range;

use gpui::{
    App, Bounds, ClipboardItem, Context, CursorStyle, ElementInputHandler, EntityInputHandler,
    Keystroke, MouseButton, Pixels, Point, ShapedLine, SharedString, TextAlign, UTF16Selection,
    UnderlineStyle, Window, canvas, div, fill, point, prelude::*, px, rgb, rgba, size,
};

use super::{Launcher, editor::bytes};

pub(super) struct Layout {
    line: ShapedLine,
    bounds: Bounds<Pixels>,
    scroll: Pixels,
}

impl Layout {
    fn index(&self, x: Pixels) -> usize {
        self.line
            .closest_index_for_x(x - self.bounds.left() + self.scroll)
    }

    fn x(&self, index: usize) -> Pixels {
        self.bounds.left() - self.scroll + self.line.x_for_index(index)
    }

    fn rect(&self, range: Range<usize>) -> Bounds<Pixels> {
        let a = self.x(range.start);
        let b = self.x(range.end);
        Bounds::from_corners(
            point(a.min(b), self.bounds.top()),
            point(a.max(b), self.bounds.bottom()),
        )
    }
}

impl Launcher {
    pub(super) fn edit_key(
        &mut self,
        key: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let editor = &mut self.editor;
        let selected = editor.selection();
        let extend = key.modifiers.shift;
        let ctrl = key.modifiers.control;
        match (ctrl, key.key.as_str()) {
            (true, "a") => {
                editor.select(0, false);
                editor.select(editor.text.len(), true);
            }
            (_, "home") => editor.select(0, extend),
            (_, "end") => editor.select(editor.text.len(), extend),
            (_, "left" | "right") => editor.navigate(key.key == "right", ctrl, extend),
            (_, "backspace" | "delete") => {
                editor.delete(key.key == "delete", ctrl);
                self.changed(window, cx);
                return true;
            }
            (true, "c" | "x") => {
                if !selected.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(
                        editor.text[selected].to_owned(),
                    ));
                    if key.key == "x" {
                        editor.replace(None, "");
                        self.changed(window, cx);
                    }
                } else if key.key == "c" {
                    self.copy_current_result(false, window, cx);
                }
                return true;
            }
            (true, "v") => {
                if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
                    editor.replace(None, &text.replace(['\r', '\n', '\t'], " "));
                    self.changed(window, cx);
                }
                return true;
            }
            _ => return false,
        }
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
        true
    }

    fn select_at(&mut self, x: Pixels, extend: bool, window: &Window, cx: &mut Context<Self>) {
        if let Some(layout) = &self.layout
            && layout.line.text.as_ref() == self.editor.text
        {
            self.editor.select(layout.index(x), extend);
            window.notify_text_selection_changed(&self.focus);
            cx.notify();
        }
    }

    pub(super) fn input(&self, cx: &Context<Self>) -> impl IntoElement {
        let entity = cx.entity();
        div()
            .flex_1()
            .h(px(32.))
            .overflow_hidden()
            .cursor(CursorStyle::IBeam)
            .text_size(px(22.))
            .line_height(px(32.))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    this.dragging = true;
                    this.select_at(event.position.x, event.modifiers.shift, window, cx);
                }),
            )
            .on_mouse_move(
                cx.listener(|this, event: &gpui::MouseMoveEvent, window, cx| {
                    if this.dragging {
                        this.select_at(event.position.x, true, window, cx);
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.dragging = false),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, cx| {
                        window.handle_input(
                            &entity.read(cx).focus,
                            ElementInputHandler::new(bounds, entity.clone()),
                            cx,
                        );
                        entity.update(cx, |this, cx| {
                            this.layout = Some(this.paint_input(bounds, window, cx))
                        });
                    },
                )
                .size_full(),
            )
    }

    fn paint_input(&self, bounds: Bounds<Pixels>, window: &mut Window, cx: &mut App) -> Layout {
        let editor = &self.editor;
        let p = self.palette();
        let style = window.text_style();
        let empty = editor.text.is_empty();
        let text: SharedString = if empty {
            "Search apps, =calc, ? help".into()
        } else {
            editor.text.clone().into()
        };
        let mut run = style.to_run(text.len());
        if empty {
            run.color = rgb(p.muted).into();
        }
        let runs = if let Some(mark) = &editor.marked {
            let mut before = run.clone();
            before.len = mark.start;
            let mut after = run.clone();
            after.len -= mark.end;
            run.len = mark.len();
            run.underline = Some(UnderlineStyle {
                thickness: px(1.),
                ..Default::default()
            });
            [before, run, after]
                .into_iter()
                .filter(|run| run.len != 0)
                .collect()
        } else {
            vec![run]
        };
        let line = window.text_system().shape_line(
            text,
            style.font_size.to_pixels(window.rem_size()),
            &runs,
            None,
        );
        let caret = line.x_for_index(editor.caret);
        let width = (bounds.size.width - px(2.)).max(px(0.));
        let previous = self.layout.as_ref().map_or(px(0.), |layout| layout.scroll);
        let scroll = previous
            .min(line.width - width)
            .min(caret)
            .max(caret - width)
            .max(px(0.));
        let layout = Layout {
            line,
            bounds,
            scroll,
        };
        if !editor.selection().is_empty() {
            window.paint_quad(fill(
                layout.rect(editor.selection()),
                rgba((p.accent << 8) | 0x55),
            ));
        }
        let origin = point(bounds.left() - scroll, bounds.top());
        let _ = layout.line.paint(
            if empty {
                point(origin.x + px(4.), origin.y)
            } else {
                origin
            },
            bounds.size.height,
            TextAlign::Left,
            None,
            window,
            cx,
        );
        if editor.selection().is_empty() && self.focus.is_focused(window) {
            window.paint_quad(fill(
                Bounds::new(
                    point(origin.x + caret, origin.y + px(3.)),
                    size(px(2.), bounds.size.height - px(6.)),
                ),
                rgb(p.accent),
            ));
        }
        layout
    }
}

impl EntityInputHandler for Launcher {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = bytes(&self.editor.text, range);
        *actual = Some(self.editor.utf16(range.clone()));
        Some(self.editor.text[range].to_owned())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.editor.utf16(self.editor.selection()),
            reversed: self.editor.caret < self.editor.anchor,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selection = bytes(&self.editor.text, range);
        self.editor.anchor = selection.start;
        self.editor.caret = selection.end;
        window.notify_text_selection_changed(&self.focus);
        cx.notify();
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.editor.text.encode_utf16().count())
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.editor.marked.clone().map(|r| self.editor.utf16(r))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.editor.marked = None;
        window.notify_text_input_changed(&self.focus);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| bytes(&self.editor.text, r));
        self.editor.replace(range, text);
        self.changed(window, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selection: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range.map(|r| bytes(&self.editor.text, r));
        self.editor.compose(range, text, selection);
        self.changed(window, cx);
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let layout = self.layout.as_ref()?;
        let range = bytes(&self.editor.text, range);
        Some(layout.rect(range))
    }

    fn selection_bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Bounds<Pixels>> {
        self.bounds_for_range(range, bounds, window, cx)
            .into_iter()
            .collect()
    }

    fn character_index_for_point(
        &mut self,
        point: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let layout = self.layout.as_ref()?;
        if self.editor.text.is_empty() {
            return Some(0);
        }
        if layout.line.text.as_ref() != self.editor.text {
            return None;
        }
        let index = layout.index(point.x);
        Some(self.editor.utf16(0..index).end)
    }
}
