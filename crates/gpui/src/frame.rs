//! The window's own frame, for desktops that don't draw one, such as GNOME.

use gpui::{
    BoxShadow, CursorStyle, Decorations, Div, MouseButton, Pixels, ResizeEdge, Stateful, Tiling,
    Window, WindowButton, WindowButtonLayout, black, div, prelude::*, px,
};
use plainleaf_core::Palette;

use crate::colors::color;

/// The shadow around the window. Dragging it resizes the window.
const MARGIN: Pixels = px(10.0);
const ROUNDING: Pixels = px(10.0);

/// The sides that touch the screen's edge or another window. `None` if the
/// desktop draws the frame.
pub fn own_frame(window: &Window) -> Option<Tiling> {
    match window.window_decorations() {
        Decorations::Server => None,
        Decorations::Client { tiling } => Some(tiling),
    }
}

/// The buttons on the left and on the right, as set up on the desktop.
pub fn buttons(
    layout: Option<WindowButtonLayout>,
    window: &Window,
) -> (Vec<WindowButton>, Vec<WindowButton>) {
    if own_frame(window).is_none() {
        return (vec![], vec![]);
    }
    let layout = layout.unwrap_or(WindowButtonLayout {
        left: [None; 3],
        right: [WindowButton::Minimize, WindowButton::Maximize, WindowButton::Close].map(Some),
    });
    let supported = window.window_controls();
    let works = |button: &WindowButton| match button {
        WindowButton::Minimize => supported.minimize,
        WindowButton::Maximize => supported.maximize,
        WindowButton::Close => true,
    };
    let side =
        |buttons: [Option<WindowButton>; 3]| buttons.into_iter().flatten().filter(works).collect();
    (side(layout.left), side(layout.right))
}

/// Puts the frame around the window's content.
pub fn around(content: Div, palette: &Palette, window: &mut Window) -> Stateful<Div> {
    let tiling = own_frame(window);
    window.set_client_inset(if tiling.is_some() { MARGIN } else { px(0.0) });
    let content = content.size_full().debug_selector(|| "window-content".into());
    let frame = div().id("window").size_full().relative();
    let Some(tiling) = tiling else { return frame.child(content) };
    let content = content
        .border_color(color(palette.border))
        .when(!tiling.top, |content| content.border_t_1())
        .when(!tiling.bottom, |content| content.border_b_1())
        .when(!tiling.left, |content| content.border_l_1())
        .when(!tiling.right, |content| content.border_r_1())
        .when(!tiling.is_tiled(), |content| {
            let shadow = BoxShadow::new(px(0.0), px(1.0), black().opacity(0.35));
            content.shadow(vec![shadow.blur_radius(MARGIN / 2.0)])
        });
    margins(frame, tiling)
        .child(rounded(content, tiling))
        .children(edges(tiling).into_iter().map(handle))
}

/// Leaves out the shadow, where nothing of the window shows.
pub fn margins<E: Styled + FluentBuilder>(element: E, tiling: Tiling) -> E {
    element
        .when(!tiling.top, |element| element.pt(MARGIN))
        .when(!tiling.bottom, |element| element.pb(MARGIN))
        .when(!tiling.left, |element| element.pl(MARGIN))
        .when(!tiling.right, |element| element.pr(MARGIN))
}

/// Rounds the corners that touch nothing.
pub fn rounded<E: Styled + FluentBuilder>(element: E, tiling: Tiling) -> E {
    element
        .when(!tiling.top && !tiling.left, |element| element.rounded_tl(ROUNDING))
        .when(!tiling.top && !tiling.right, |element| element.rounded_tr(ROUNDING))
        .when(!tiling.bottom && !tiling.left, |element| element.rounded_bl(ROUNDING))
        .when(!tiling.bottom && !tiling.right, |element| element.rounded_br(ROUNDING))
}

/// The edges that can be dragged. Corners come last, so that they lie on top.
fn edges(tiling: Tiling) -> Vec<ResizeEdge> {
    let (top, bottom) = (!tiling.top, !tiling.bottom);
    let (left, right) = (!tiling.left, !tiling.right);
    let all = [
        (top, ResizeEdge::Top),
        (bottom, ResizeEdge::Bottom),
        (left, ResizeEdge::Left),
        (right, ResizeEdge::Right),
        (top && left, ResizeEdge::TopLeft),
        (top && right, ResizeEdge::TopRight),
        (bottom && left, ResizeEdge::BottomLeft),
        (bottom && right, ResizeEdge::BottomRight),
    ];
    all.into_iter().filter(|(is_free, _)| *is_free).map(|(_, edge)| edge).collect()
}

/// An invisible strip that resizes the window.
fn handle(edge: ResizeEdge) -> Div {
    let strip = div().absolute().occlude();
    // Corners are easier to hit when they're larger than the shadow.
    let corner = MARGIN * 1.6;
    let strip = match edge {
        ResizeEdge::Top => strip.top_0().left_0().w_full().h(MARGIN),
        ResizeEdge::Bottom => strip.bottom_0().left_0().w_full().h(MARGIN),
        ResizeEdge::Left => strip.top_0().left_0().h_full().w(MARGIN),
        ResizeEdge::Right => strip.top_0().right_0().h_full().w(MARGIN),
        ResizeEdge::TopLeft => strip.top_0().left_0().size(corner),
        ResizeEdge::TopRight => strip.top_0().right_0().size(corner),
        ResizeEdge::BottomLeft => strip.bottom_0().left_0().size(corner),
        ResizeEdge::BottomRight => strip.bottom_0().right_0().size(corner),
    };
    let cursor = match edge {
        ResizeEdge::Top | ResizeEdge::Bottom => CursorStyle::ResizeUpDown,
        ResizeEdge::Left | ResizeEdge::Right => CursorStyle::ResizeLeftRight,
        ResizeEdge::TopLeft | ResizeEdge::BottomRight => CursorStyle::ResizeUpLeftDownRight,
        ResizeEdge::TopRight | ResizeEdge::BottomLeft => CursorStyle::ResizeUpRightDownLeft,
    };
    strip.cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
        // The text keeps the focus.
        window.prevent_default();
        cx.stop_propagation();
        window.start_window_resize(edge);
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_free_window_resizes_on_every_side_and_corner() {
        assert_eq!(edges(Tiling::default()).len(), 8);
    }

    #[test]
    fn a_window_on_the_left_half_of_the_screen_resizes_on_the_right() {
        let tiling = Tiling { top: true, bottom: true, left: true, right: false };
        assert!(matches!(edges(tiling)[..], [ResizeEdge::Right]));
    }

    #[test]
    fn a_maximized_window_does_not_resize() {
        assert!(edges(Tiling::tiled()).is_empty());
    }
}
