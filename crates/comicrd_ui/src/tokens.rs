//! Sizes shared by every component: radii, control heights and spacing.

/// Corner radii.
pub mod radius {
    use gpui_kit::{Pixels, px};

    /// Popups of the Kit: menus, dialogs, notifications.
    pub const POPUP: Pixels = px(10.);
    /// A segment inside a segmented control.
    pub const SMALL: Pixels = px(12.);
    /// Buttons, inputs, navigation items.
    pub const CONTROL: Pixels = px(16.);
    /// Covers, list rows, large buttons.
    pub const MEDIUM: Pixels = px(20.);
    /// Cards and panels.
    pub const CARD: Pixels = px(24.);
    /// Large cards.
    pub const LARGE: Pixels = px(28.);
    /// Fully rounded ends; the renderer caps it at half the height.
    pub const PILL: Pixels = px(999.);
}

/// Heights and icon sizes of controls.
pub mod size {
    use gpui_kit::{Pixels, px};

    /// The one control height of the app.
    pub const CONTROL: Pixels = px(44.);
    /// The main call to action of a page.
    pub const CONTROL_LARGE: Pixels = px(52.);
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
