//! The building blocks pages are made of.
//!
//! All of them are stateless builders: they take an id, properties and
//! callbacks, and the page renders them again with the new values. What they
//! have to remember between frames (focus, hover, a running animation) is
//! kept by the window under their id, so an id must be unique among siblings.

mod back_to_top;
mod badge;
mod brand_mark;
mod button;
mod card;
mod chip;
mod confirm;
mod cover;
mod empty_state;
mod glass;
mod heading;
mod icon_button;
mod menu;
mod pressable;
mod progress_bar;
mod search_field;
mod segmented;
mod slider;
mod sort_menu;
mod spaced_text;
mod switch;
mod tooltip;

pub use back_to_top::BackToTopButton;
pub use badge::{BadgeTone, SoftBadge, SoftPill};
pub use brand_mark::BrandMark;
pub use button::{ButtonVariant, SoftButton};
pub use card::{HoverCard, RING as CARD_RING, SoftCard, lifted_surface};
pub use chip::SoftChip;
pub use confirm::{Confirm, open_confirm};
pub use cover::Cover;
pub use empty_state::EmptyState;
pub use glass::{GlassButton, GlassIconButton, GlassPanel, Marked};
pub use heading::{PageHeading, SectionHeading};
pub use icon_button::SoftIconButton;
pub use menu::{MenuItem, MenuState, MenuTrigger, SoftMenu};
pub use pressable::Pressable;
pub use progress_bar::SoftProgressBar;
pub use search_field::SearchField;
pub use segmented::{Segment, SoftSegmented};
pub use slider::SoftSlider;
pub use sort_menu::{SoftSortMenu, SortOption};
pub use spaced_text::SpacedText;
pub use switch::SoftSwitch;
pub use tooltip::TooltipExt;

use std::rc::Rc;

use gpui_kit::{App, Window};

/// What a control calls when it is activated.
pub type PressHandler = Rc<dyn Fn(&mut Window, &mut App)>;

/// What a control calls with the value the user asked for.
pub(crate) type ChangeHandler<T> = Rc<dyn Fn(T, &mut Window, &mut App)>;
