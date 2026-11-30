//! #105 pane widths, narrow-window collapse and region focus order (GPUI logical px).
//!
//! Automatic collapse never rewrites the user's preferences: the Inspector becomes an overlay
//! drawer and the navigation a rail only while the window is too narrow, and both dock again
//! at their saved widths when it grows. Colours, font sizes and row heights are not here; they
//! are the #87 tokens in `ui::theme`.

/// Navigation (global navigation + collection tree): default, and the range the existing
/// `Settings::valid` accepts for `navigation_width`.
pub const NAVIGATION_DEFAULT: f32 = 220.;
pub const NAVIGATION_MIN: f32 = 160.;
pub const NAVIGATION_MAX: f32 = 360.;
/// Collapsed navigation: an icon rail with the global navigation only
/// (16 px icon + 16 px padding on each side).
pub const RAIL: f32 = 48.;
/// Inspector: default, and the range `Settings::valid` accepts for `details_width`.
pub const INSPECTOR_DEFAULT: f32 = 320.;
pub const INSPECTOR_MIN: f32 = 300.;
pub const INSPECTOR_MAX: f32 = 700.;
/// Narrowest main pane that still shows Author, Title, Year and the PDF badge of the list.
pub const MAIN_MIN: f32 = 480.;
/// The window's minimum size (set on the GPUI window; narrower is not offered).
pub const WINDOW_MIN_WIDTH: f32 = 640.;
pub const WINDOW_MIN_HEIGHT: f32 = 400.;

/// What the user chose (saved in the private UI settings).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PanePrefs {
    pub navigation_open: bool,
    pub navigation_width: f32,
    pub inspector_open: bool,
    pub inspector_width: f32,
}

impl Default for PanePrefs {
    fn default() -> Self {
        Self {
            navigation_open: true,
            navigation_width: NAVIGATION_DEFAULT,
            inspector_open: true,
            inspector_width: INSPECTOR_DEFAULT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Navigation {
    /// Global navigation and the collection tree, at this width.
    Docked(f32),
    /// Icons of the global navigation only; the tree opens as an overlay from the Library icon.
    Rail,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Inspector {
    Docked(f32),
    /// Drawn over the main pane at this width when toggled (closed until then).
    Overlay(f32),
    Hidden,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub navigation: Navigation,
    pub inspector: Inspector,
    /// Width left for the main pane (tab content).
    pub main: f32,
}

/// Lay out the panes for a window `width`. Order of collapse when the main pane would get
/// narrower than [`MAIN_MIN`]: the Inspector becomes an overlay first, then the navigation
/// becomes a rail. The navigation is kept docked longer because the collection tree is the
/// orientation and drop target, while the Inspector is reachable as a drawer.
pub fn layout(width: f32, prefs: &PanePrefs) -> Layout {
    let width = width.max(WINDOW_MIN_WIDTH);
    let nav_width = prefs.navigation_width.clamp(NAVIGATION_MIN, NAVIGATION_MAX);
    let inspector_width = prefs.inspector_width.clamp(INSPECTOR_MIN, INSPECTOR_MAX);
    let navigation_fits = |used: f32| prefs.navigation_open && width - used - nav_width >= MAIN_MIN;
    let (navigation, nav_used) = if navigation_fits(0.) {
        (Navigation::Docked(nav_width), nav_width)
    } else {
        (Navigation::Rail, RAIL)
    };
    let inspector = if !prefs.inspector_open {
        Inspector::Hidden
    } else if width - nav_used - inspector_width >= MAIN_MIN {
        Inspector::Docked(inspector_width)
    } else {
        // The drawer never covers the whole main pane.
        Inspector::Overlay(inspector_width.min(width - nav_used - RAIL))
    };
    let main = width
        - nav_used
        - match inspector {
            Inspector::Docked(w) => w,
            _ => 0.,
        };
    Layout {
        navigation,
        inspector,
        main,
    }
}

/// Shell regions in keyboard order. F6 / Shift+F6 move between the visible ones; Tab stays
/// inside a region. The search field and the Command Palette have their own shortcuts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Region {
    Header,
    Navigation,
    Tabs,
    Toolbar,
    Main,
    Inspector,
    StatusBar,
}

impl Region {
    pub const ORDER: [Region; 7] = [
        Region::Header,
        Region::Navigation,
        Region::Tabs,
        Region::Toolbar,
        Region::Main,
        Region::Inspector,
        Region::StatusBar,
    ];
    /// Next (or previous) region that `visible` accepts, wrapping around. The status bar
    /// shows text only and is never a stop. `None` if no other region can take focus.
    pub fn cycle(self, back: bool, visible: impl Fn(Region) -> bool) -> Option<Region> {
        let start = Self::ORDER.iter().position(|r| *r == self)?;
        let n = Self::ORDER.len();
        (1..n)
            .map(|step| {
                let i = if back {
                    (start + n - step) % n
                } else {
                    (start + step) % n
                };
                Self::ORDER[i]
            })
            .find(|r| *r != Region::StatusBar && visible(*r))
    }
}
