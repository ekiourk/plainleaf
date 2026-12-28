//! Painting, and the element that hosts the editor in a window.

use super::*;

impl Editor {
    pub(super) fn paint(&self, window: &mut Window, cx: &mut App) {
        let palette = self.media.read(cx).palette.clone();
        let session = self.document.read(cx);
        let document = session.buffer.document();
        let selection = document.selection();
        let composing = document.composing();
        window.paint_quad(fill(self.bounds, color(palette.background)));
        for placed in &self.placed {
            for shape in &placed.layout.shapes {
                let bounds = Bounds::new(placed.origin + shape.bounds.origin, shape.bounds.size);
                window.paint_quad(quad(
                    bounds,
                    px(shape.radius),
                    shape.fill.unwrap_or_default(),
                    px(if shape.border.is_some() { 1.0 } else { 0.0 }),
                    shape.border.unwrap_or_default(),
                    Default::default(),
                ));
            }
            let first = self.matches.partition_point(|found| found.end <= placed.start);
            let found = self.matches[first..].iter().take_while(|m| m.start < placed.end);
            for range in found {
                self.paint_range(placed, range, faded(palette.warning, 0.35), window);
            }
            self.paint_range(placed, &selection.range(), color(palette.selection), window);
        }
        for placed in &self.placed {
            placed.layout.paint_content(placed.origin, self.bounds, window, cx);
            if let Some(range) = &composing {
                for area in areas(placed, range) {
                    let line = Bounds::from_corners(
                        point(area.left(), area.bottom() - px(3.0)),
                        point(area.right(), area.bottom() - px(1.5)),
                    );
                    window.paint_quad(fill(line, color(palette.accent)));
                }
            }
        }
        let shows_caret = self.caret_on
            && self.view != ViewKind::Preview
            && self.focus.is_focused(window)
            && selection.is_empty();
        if shows_caret && let Some(caret) = self.caret_bounds(selection.head, cx) {
            window.paint_quad(fill(caret, color(palette.accent)));
        }
        if let Some(thumb) = self.thumb(cx) {
            let tone = faded(palette.muted, if self.scrollbar_grab.is_some() { 0.7 } else { 0.35 });
            window.paint_quad(fill(thumb, tone).corner_radii(px(3.0)));
        }
    }

    pub(super) fn paint_range(
        &self,
        placed: &Placed,
        range: &Range<usize>,
        tone: gpui::Hsla,
        window: &mut Window,
    ) {
        for area in areas(placed, range) {
            window.paint_quad(fill(area, tone));
        }
    }
}

/// The parts of a source range inside a block, in window coordinates.
fn areas(placed: &Placed, range: &Range<usize>) -> Vec<Bounds<Pixels>> {
    let (start, end) = (range.start.max(placed.start), range.end.min(placed.end));
    if start >= end {
        return vec![];
    }
    let areas = placed.layout.selection(start - placed.start..end - placed.start);
    areas.into_iter().map(|area| Bounds::new(placed.origin + area.origin, area.size)).collect()
}

/// Lays out and paints the visible part of an editor.
pub(super) struct EditorElement {
    pub(super) editor: Entity<Editor>,
}

impl Element for EditorElement {
    type RequestLayoutState = ();
    type PrepaintState = Hitbox;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = gpui::Style::default();
        style.size.width = relative(1.0).into();
        style.size.height = relative(1.0).into();
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Hitbox {
        self.editor.update(cx, |editor, cx| editor.arrange(bounds, window, cx));
        window.insert_hitbox(bounds, HitboxBehavior::Normal)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        (): &mut (),
        hitbox: &mut Hitbox,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.editor.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.editor.clone()), cx);

        let at = window.mouse_position();
        let editor = self.editor.read(cx);
        let is_pointer = editor.control_at(at).is_some()
            || editor.view == ViewKind::Preview
                && (editor.link_at(at).is_some() || editor.picture_at(at).is_some());
        let is_bar = at.x >= bounds.right() - px(SCROLLBAR);
        let cursor = match (is_bar, is_pointer) {
            (true, _) => gpui::CursorStyle::Arrow,
            (_, true) => gpui::CursorStyle::PointingHand,
            _ => gpui::CursorStyle::IBeam,
        };
        window.set_cursor_style(cursor, hitbox);

        let mask = gpui::ContentMask { bounds };
        window.with_content_mask(Some(mask), |window| {
            self.editor.update(cx, |editor, cx| editor.paint(window, cx));
        });
        self.listen(hitbox, window);
    }
}

impl EditorElement {
    fn listen(&self, hitbox: &Hitbox, window: &mut Window) {
        let (editor, area) = (self.editor.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &MouseDownEvent, phase, window, cx| {
            let is_ours = phase.bubble() && event.button == MouseButton::Left;
            if is_ours && area.is_hovered(window) {
                editor.update(cx, |editor, cx| editor.mouse_down(event, window, cx));
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase.bubble() && event.dragging() {
                editor.update(cx, |editor, cx| editor.mouse_move(event, window, cx));
            }
        });
        let editor = self.editor.clone();
        window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
            if phase.bubble() {
                editor.update(cx, |editor, cx| editor.mouse_up(cx));
            }
        });
        let (editor, area) = (self.editor.clone(), hitbox.clone());
        window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
            if phase.bubble() && area.should_handle_scroll(window) {
                editor.update(cx, |editor, cx| editor.scroll(event, cx));
            }
        });
    }
}
