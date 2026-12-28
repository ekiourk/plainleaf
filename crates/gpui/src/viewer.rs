//! A picture shown over the text, to look at it closely.

use gpui::{
    App, Bounds, Context, Corners, Entity, EventEmitter, FocusHandle, Focusable, MouseButton,
    MouseDownEvent, MouseMoveEvent, PinchEvent, Pixels, Point, Role, ScrollEvent, Size,
    Subscription, Window, canvas, div, point, prelude::*, px, size,
};
use plainleaf_app::background::State;

use crate::{
    colors::color,
    keys::{Dismiss, LargerText, NormalText, SmallerText},
    media::{Drawn, Figures, Media, Picture},
};

const LARGEST: f32 = 8.0;
/// How much one key press zooms.
const STEP: f32 = 1.25;
const MARGIN: f32 = 24.0;
/// The mouse may move this far during a click.
const CLICK: f32 = 4.0;
/// The longest side of a redrawn diagram, in the screen's pixels.
const LARGEST_SIDE: f32 = 4096.0;

/// The user closed the picture.
pub struct CloseViewer;

pub struct Viewer {
    picture: Picture,
    /// Sharper versions of a diagram.
    figures: Figures,
    media: Entity<Media>,
    placement: Placement,
    room: Bounds<Pixels>,
    grab: Option<Grab>,
    focus: FocusHandle,
    _subscription: Subscription,
}

struct Grab {
    start: Point<Pixels>,
    last: Point<Pixels>,
    is_click: bool,
}

impl EventEmitter<CloseViewer> for Viewer {}

impl Focusable for Viewer {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Viewer {
    pub fn new(picture: Picture, media: Entity<Media>, cx: &mut Context<Self>) -> Self {
        Self {
            picture,
            figures: media.read(cx).large_figures(),
            placement: Placement::FIT,
            room: Bounds::default(),
            grab: None,
            focus: cx.focus_handle(),
            _subscription: cx.observe(&media, |_, _, cx| cx.notify()),
            media,
        }
    }

    /// The size at which the whole picture is visible. Images aren't enlarged
    /// for this, because that makes them blurry.
    fn fit(&self) -> Size<Pixels> {
        let Drawn { width, height, natural_width, .. } = &self.picture.drawn;
        let room = self.room.size;
        let side = |side: Pixels, length: f32| (f32::from(side) - 2.0 * MARGIN).max(1.0) / length;
        let mut scale = side(room.width, *width).min(side(room.height, *height));
        if self.picture.diagram.is_none() {
            scale = scale.min(natural_width / width);
        }
        size(px(width * scale), px(height * scale))
    }

    /// Zooms around a point of the window.
    fn zoom(&mut self, by: f32, at: Point<Pixels>, cx: &mut Context<Self>) {
        let at = at - self.room.center();
        self.placement = self.placement.zoomed(by, at, self.fit(), self.room.size);
        cx.notify();
    }

    fn mouse_down(&mut self, event: &MouseDownEvent) {
        // The second press of a double click may still belong to the page.
        if event.click_count < 2 {
            let (start, last) = (event.position, event.position);
            self.grab = Some(Grab { start, last, is_click: true });
        }
    }

    fn mouse_move(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if event.pressed_button != Some(MouseButton::Left) {
            self.grab = None;
            return;
        }
        let Some(grab) = &mut self.grab else { return };
        let moved = event.position - grab.start;
        grab.is_click &= f32::from(moved.x).hypot(moved.y.into()) < CLICK;
        if !grab.is_click {
            let by = event.position - grab.last;
            grab.last = event.position;
            self.placement = self.placement.moved(by, self.fit(), self.room.size);
            cx.notify();
        }
    }

    fn mouse_up(&mut self, cx: &mut Context<Self>) {
        if self.grab.take().is_some_and(|grab| grab.is_click) {
            cx.emit(CloseViewer);
        }
    }

    /// Draws a diagram again if it's shown larger than it was drawn.
    fn sharpen(&mut self, window: &Window, cx: &App) {
        let Some(diagram) = &self.picture.diagram else { return };
        let Drawn { width, height, .. } = self.picture.drawn;
        let zoom = f32::from(self.fit().width) * self.placement.zoom / width;
        let scale = sharpness(zoom, width.max(height), window.scale_factor());
        let palette = self.media.read(cx).palette.clone();
        // Until it's ready, or if it fails, the version at hand stays.
        if let State::Ready(drawn) =
            self.figures.get(&(diagram.clone(), palette, (scale * 100.0) as u32))
        {
            self.picture.drawn = drawn;
        }
    }

    fn paint(&self, window: &mut Window) {
        let size = self.fit().map(|side| side * self.placement.zoom);
        let center = self.room.center() + self.placement.offset;
        let bounds = Bounds::centered_at(center, size);
        let image = self.picture.drawn.image.clone();
        // A picture that doesn't fit the graphics memory is left out.
        let _ = window.paint_image(bounds, bounds, Corners::default(), image, 0, false);
    }
}

impl Render for Viewer {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = self.media.read(cx).palette.clone();
        let (this, painted) = (cx.entity(), cx.entity());
        let content = canvas(
            move |bounds, window, cx| {
                this.update(cx, |viewer, cx| {
                    viewer.room = bounds;
                    // The window may have another size now.
                    let still = Point::default();
                    viewer.placement = viewer.placement.moved(still, viewer.fit(), bounds.size);
                    viewer.sharpen(window, cx);
                });
            },
            move |bounds, (), window, cx| {
                let mask = gpui::ContentMask { bounds };
                window.with_content_mask(Some(mask), |window| painted.read(cx).paint(window));
            },
        );
        div()
            .id("viewer")
            .debug_selector(|| "viewer".into())
            .role(Role::Dialog)
            .aria_label("Picture")
            .key_context("Picture")
            .track_focus(&self.focus)
            .absolute()
            .size_full()
            .occlude()
            .bg(color(palette.background))
            .child(content.size_full())
            .map(
                |viewer| {
                    if self.grab.is_some() {
                        viewer.cursor_grabbing()
                    } else {
                        viewer.cursor_grab()
                    }
                },
            )
            .on_action(cx.listener(|_, _: &Dismiss, _, cx| cx.emit(CloseViewer)))
            .on_action(cx.listener(|viewer, _: &LargerText, _, cx| {
                viewer.zoom(STEP, viewer.room.center(), cx);
            }))
            .on_action(cx.listener(|viewer, _: &SmallerText, _, cx| {
                viewer.zoom(1.0 / STEP, viewer.room.center(), cx);
            }))
            .on_action(cx.listener(|viewer, _: &NormalText, _, cx| {
                viewer.placement = Placement::FIT;
                cx.notify();
            }))
            .on_scroll(cx.listener(|viewer, event: &ScrollEvent, _, cx| {
                let turned = f32::from(event.delta.pixel_delta(px(20.0)).y);
                viewer.zoom((turned / 200.0).exp(), event.position, cx);
            }))
            .on_pinch(cx.listener(|viewer, event: &PinchEvent, _, cx| {
                viewer.zoom((1.0 + event.delta).max(0.1), event.position, cx);
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|viewer, event: &MouseDownEvent, _, _| viewer.mouse_down(event)),
            )
            .on_mouse_move(cx.listener(|viewer, event: &MouseMoveEvent, _, cx| {
                viewer.mouse_move(event, cx);
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|viewer, _, _, cx| viewer.mouse_up(cx)))
    }
}

/// The scale to draw a diagram at. It grows in few steps, and `side`, the
/// longest one, limits the memory.
fn sharpness(zoom: f32, side: f32, screen: f32) -> f32 {
    let step = [1.0, 2.0, 4.0].into_iter().find(|step| *step >= zoom).unwrap_or(4.0);
    // Diagrams are drawn at twice their scale.
    (step * screen).min(LARGEST_SIDE / 2.0 / side).max(screen)
}

/// How a picture is placed: 1 fits the window.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    zoom: f32,
    /// From the middle of the window to the middle of the picture.
    offset: Point<Pixels>,
}

impl Placement {
    const FIT: Self = Self { zoom: 1.0, offset: Point { x: Pixels::ZERO, y: Pixels::ZERO } };

    /// Zooms while `at`, relative to the middle, stays where it is. `size` is
    /// the picture's size when it fits.
    fn zoomed(self, by: f32, at: Point<Pixels>, size: Size<Pixels>, room: Size<Pixels>) -> Self {
        let zoom = (self.zoom * by).clamp(1.0, LARGEST);
        let offset = at - (at - self.offset) * (zoom / self.zoom);
        Self { zoom, offset }.moved(Point::default(), size, room)
    }

    /// Moves a picture that is larger than the room, up to its edges.
    fn moved(self, by: Point<Pixels>, size: Size<Pixels>, room: Size<Pixels>) -> Self {
        let limit = |offset: Pixels, side: Pixels, room: Pixels| {
            let hidden = ((side * self.zoom - room) / 2.0).max(px(0.0));
            offset.clamp(-hidden, hidden)
        };
        let offset = self.offset + by;
        let x = limit(offset.x, size.width, room.width);
        let y = limit(offset.y, size.height, room.height);
        Self { offset: point(x, y), ..self }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: Size<Pixels> = Size { width: px(400.0), height: px(100.0) };
    const ROOM: Size<Pixels> = Size { width: px(500.0), height: px(300.0) };

    fn at(x: f32, y: f32) -> Point<Pixels> {
        point(px(x), px(y))
    }

    #[test]
    fn diagrams_are_redrawn_in_steps_as_they_grow() {
        assert_eq!(sharpness(0.5, 100.0, 1.5), 1.5);
        assert_eq!(sharpness(1.2, 100.0, 1.5), 3.0);
        assert_eq!(sharpness(9.0, 100.0, 1.0), 4.0);
    }

    #[test]
    fn large_diagrams_are_not_drawn_larger_than_the_limit() {
        // 2 x 2 x 1024 is 4096.
        assert_eq!(sharpness(9.0, 1024.0, 1.0), 2.0);
        assert_eq!(sharpness(9.0, 9000.0, 1.0), 1.0);
    }

    #[test]
    fn zooming_keeps_the_point_under_the_mouse() {
        // The picture grows to 1200 x 300, so it can move 350 sideways.
        let placed = Placement::FIT.zoomed(3.0, at(100.0, 0.0), PICTURE, ROOM);
        assert_eq!(placed, Placement { zoom: 3.0, offset: at(-200.0, 0.0) });
    }

    #[test]
    fn a_picture_is_never_smaller_than_the_fit_or_larger_than_eight_times() {
        let zoom = |by| Placement::FIT.zoomed(by, at(0.0, 0.0), PICTURE, ROOM).zoom;
        assert_eq!((zoom(0.5), zoom(100.0)), (1.0, 8.0));
    }

    #[test]
    fn a_picture_that_fits_stays_in_the_middle() {
        assert_eq!(Placement::FIT.moved(at(50.0, 50.0), PICTURE, ROOM), Placement::FIT);
        let zoomed = Placement { zoom: 3.0, offset: at(-200.0, 0.0) };
        assert_eq!(zoomed.zoomed(0.1, at(90.0, 9.0), PICTURE, ROOM), Placement::FIT);
    }

    #[test]
    fn a_large_picture_moves_until_its_edge_is_reached() {
        let zoomed = Placement { zoom: 2.0, offset: at(0.0, 0.0) };
        // 800 x 200 in 500 x 300 leaves 150 on each side and nothing above.
        let moved = zoomed.moved(at(-400.0, 80.0), PICTURE, ROOM);
        assert_eq!(moved.offset, at(-150.0, 0.0));
        assert_eq!(
            zoomed.moved(at(20.0, 0.0), PICTURE, size(px(500.0), px(300.0))).offset,
            at(20.0, 0.0)
        );
    }
}
