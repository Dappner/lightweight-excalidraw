//! Which mouse cursor to show, following Excalidraw's `cursor.ts` and the hover code in `App.tsx`.

use eframe::egui::CursorIcon;

/// Which way a transform handle points. The app maps the editing core's handle type onto this.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Handle {
    N,
    S,
    E,
    W,
    NE,
    NW,
    SE,
    SW,
    Rotation,
}

/// The four bi-directional resize cursors, in the order Excalidraw rotates through them.
const RESIZE: [CursorIcon; 4] =
    [CursorIcon::ResizeVertical, CursorIcon::ResizeNeSw, CursorIcon::ResizeHorizontal, CursorIcon::ResizeNwSe];

/// `getCursorForResizingElement`: the resize cursor for `handle` on an element turned by `angle`
/// radians. `flipped` is true when the element's width and height have opposite signs. The
/// rotation handle shows the open hand, as on excalidraw.com.
pub fn for_handle(handle: Handle, angle: f64, flipped: bool) -> CursorIcon {
    let index = match handle {
        Handle::N | Handle::S => 0,
        Handle::NE | Handle::SW => {
            if flipped {
                3
            } else {
                1
            }
        }
        Handle::W | Handle::E => 2,
        Handle::NW | Handle::SE => {
            if flipped {
                1
            } else {
                3
            }
        }
        Handle::Rotation => return CursorIcon::Grab,
    };
    // `rotateResizeCursor`: one step per 45 degrees of rotation.
    let steps = (angle / std::f64::consts::FRAC_PI_4).round() as i64;
    RESIZE[(index + steps).rem_euclid(4) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unrotated_handles_use_their_own_axis() {
        assert_eq!(for_handle(Handle::N, 0.0, false), CursorIcon::ResizeVertical);
        assert_eq!(for_handle(Handle::E, 0.0, false), CursorIcon::ResizeHorizontal);
        assert_eq!(for_handle(Handle::NW, 0.0, false), CursorIcon::ResizeNwSe);
        assert_eq!(for_handle(Handle::SW, 0.0, false), CursorIcon::ResizeNeSw);
        assert_eq!(for_handle(Handle::Rotation, 1.0, false), CursorIcon::Grab);
    }

    #[test]
    fn a_quarter_turn_swaps_the_axes_and_an_eighth_goes_diagonal() {
        let quarter = std::f64::consts::FRAC_PI_2;
        assert_eq!(for_handle(Handle::N, quarter, false), CursorIcon::ResizeHorizontal);
        assert_eq!(for_handle(Handle::E, quarter, false), CursorIcon::ResizeVertical);
        assert_eq!(for_handle(Handle::NW, quarter, false), CursorIcon::ResizeNeSw);
        assert_eq!(for_handle(Handle::N, quarter / 2.0, false), CursorIcon::ResizeNeSw);
        // Negative and full-turn angles wrap.
        assert_eq!(for_handle(Handle::N, -quarter, false), CursorIcon::ResizeHorizontal);
        assert_eq!(for_handle(Handle::N, quarter * 4.0, false), CursorIcon::ResizeVertical);
    }

    #[test]
    fn a_flipped_element_swaps_the_diagonals() {
        assert_eq!(for_handle(Handle::NW, 0.0, true), CursorIcon::ResizeNeSw);
        assert_eq!(for_handle(Handle::NE, 0.0, true), CursorIcon::ResizeNwSe);
        assert_eq!(for_handle(Handle::N, 0.0, true), CursorIcon::ResizeVertical);
    }
}
