//! The icons the app uses, by what they mean rather than what they draw.

use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, IconNamed};
use gpui_kit::{Hsla, Pixels, SharedString, Styled as _};

/// Declares [`AppIcon`] and the Lucide icon each entry stands for.
///
/// The same list feeds the embedded assets, so an icon added here is in the
/// binary and one that is not here cannot be drawn by mistake.
macro_rules! app_icons {
    ($($(#[$doc:meta])* $name:ident => $lucide:ident),* $(,)?) => {
        /// An icon of the app. Draw it with [`AppIcon::draw`], or pass it to
        /// anything of the Kit that takes an icon.
        #[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
        pub enum AppIcon {
            $($(#[$doc])* $name,)*
        }

        impl AppIcon {
            /// Every icon, in the order they are declared.
            pub const ALL: &[AppIcon] = &[$(AppIcon::$name,)*];

            fn lucide(self) -> IconName {
                match self {
                    $(AppIcon::$name => IconName::$lucide,)*
                }
            }
        }

        gpui_kit::assets::icon_assets!(pub(crate) AppIconAssets, [$($lucide),*]);
    };
}

app_icons! {
    Search => Search,
    ChevronDown => ChevronDown,
    Refresh => RefreshCcw,
    Settings => Settings,
    Library => BookOpen,
    Bookmark => Bookmark,
    FolderBookmark => FolderBookmark,
    FolderOpen => FolderOpen,
    GridView => LayoutGrid,
    List => List,
    Star => Star,
    ArrowUp => ArrowUp,
    ArrowDown => ArrowDown,
    ChevronRight => ChevronRight,
    ChevronLeft => ChevronLeft,
    Check => Check,
    More => Ellipsis,
    ListChecks => ListChecks,
    CircleCheck => CircleCheck,
    Sun => Sun,
    Moon => Moon,
    Monitor => Monitor,
    Download => Download,
    Upload => Upload,
    Save => Save,
    Close => X,
    Minimize => Minimize,
    Maximize => Maximize,
    /// Lucide renamed its `text` icon to `text-align-start`; the drawing is
    /// the same three lines.
    CopyTitle => TextAlignStart,
    CopyPath => Copy,
    Code => Code,
    Play => Play,
    ChevronsLeft => ChevronsLeft,
    ChevronsRight => ChevronsRight,
    Sliders => SlidersHorizontal,
    Folder => Folder,
    Offline => WifiOff,
    Restart => RotateCcw,
    Sort => ArrowUpDown,
    Database => Database,
    Clock => Clock,
    CircleAlert => CircleAlert,
    ExternalLink => ExternalLink,
    FileArchive => FileArchive,
    PanelLeft => PanelLeft,
    Pause => Pause,
    Keyboard => Keyboard,
    Minus => Minus,
    Plus => Plus,
    Width => MoveHorizontal,
    Trash => Trash,
}

impl AppIcon {
    /// The icon at `size` in `color`, never shrunk by its row.
    pub fn draw(self, size: Pixels, color: Hsla) -> Icon {
        Icon::new(self).size(size).flex_shrink_0().text_color(color)
    }
}

impl IconNamed for AppIcon {
    fn path(self) -> SharedString {
        self.lucide().path()
    }
}
