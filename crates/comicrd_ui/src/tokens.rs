//! Sizes shared by every component: radii, control heights and spacing.
//!
//! What depends on the style is a function, what does not is a constant.

/// Corner radii.
pub mod radius {
    use gpui_kit::{Pixels, px};

    use crate::style::pick;

    /// Popups of the Kit: menus, dialogs, notifications.
    pub fn popup() -> Pixels {
        pick(px(10.), px(6.))
    }
    /// An entry of a menu.
    pub fn item() -> Pixels {
        pick(px(9.), px(4.))
    }
    /// A segment inside a segmented control.
    pub fn small() -> Pixels {
        pick(px(12.), px(4.))
    }
    /// A box around an icon.
    pub fn icon_box() -> Pixels {
        pick(px(13.), px(6.))
    }
    /// Navigation items.
    pub fn nav() -> Pixels {
        pick(px(14.), px(6.))
    }
    /// The box around a number or a tick at the start of a row.
    pub fn tile() -> Pixels {
        pick(px(14.), px(4.))
    }
    /// Buttons and inputs.
    pub fn control() -> Pixels {
        pick(px(16.), px(6.))
    }
    /// Covers, list rows, large buttons.
    pub fn medium() -> Pixels {
        pick(px(20.), px(6.))
    }
    /// Cards and panels.
    pub fn card() -> Pixels {
        pick(px(24.), px(8.))
    }
    /// Large cards.
    pub fn large() -> Pixels {
        pick(px(28.), px(8.))
    }
    /// The one card of a landing page.
    pub fn extra_large() -> Pixels {
        pick(px(32.), px(8.))
    }
    /// Fully rounded ends; the renderer caps it at half the height.
    pub fn pill() -> Pixels {
        pick(px(999.), px(6.))
    }
    /// Badges and facts, which are lower than a control.
    pub fn tag() -> Pixels {
        pick(px(999.), px(4.))
    }
    /// Progress bars and the tracks of sliders.
    pub fn bar() -> Pixels {
        pick(px(999.), px(2.))
    }
    /// What is a circle of this width where the style has circles.
    pub fn round(side: Pixels) -> Pixels {
        pick(side / 2., px(6.))
    }
}

/// Heights and icon sizes of controls.
pub mod size {
    use gpui_kit::{Pixels, px};

    use crate::style::pick;

    /// The one control height of the app.
    pub fn control() -> Pixels {
        pick(px(44.), px(40.))
    }
    /// The main call to action where it stands beside other things.
    pub fn control_medium() -> Pixels {
        pick(px(48.), px(40.))
    }
    /// The main call to action of a page.
    pub fn control_large() -> Pixels {
        pick(px(52.), px(44.))
    }
    /// The one button of a landing page.
    pub fn control_extra_large() -> Pixels {
        pick(px(56.), px(48.))
    }
    /// A segment inside a segmented control.
    pub fn segment() -> Pixels {
        pick(px(36.), px(32.))
    }
    /// An icon button inside another control or a tight header.
    pub const CONTROL_SMALL: Pixels = px(36.);
    pub const ICON_SMALL: Pixels = px(16.);
    pub const ICON: Pixels = px(18.);
    pub const ICON_LARGE: Pixels = px(20.);
}

/// Distances between and inside elements.
pub mod space {
    use gpui_kit::{Pixels, px};

    pub const XS: Pixels = px(4.);
    pub const SM: Pixels = px(8.);
    pub const MD: Pixels = px(12.);
    pub const LG: Pixels = px(16.);
    pub const XL: Pixels = px(20.);
    pub const XXL: Pixels = px(24.);
}

/// How thick the accent ring around a card or a selected segment is.
pub fn ring() -> gpui_kit::Pixels {
    crate::style::pick(gpui_kit::px(1.5), gpui_kit::px(1.))
}
