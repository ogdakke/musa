//! The Musa design system in Rust. Colours are read from `design/tokens.json`, the file the
//! design system publishes, so the app can't drift from it. Sizes and type styles are constants
//! here, and a test checks them against the same file.

use rune::{Color, Icon, TextStyle};

const TOKENS: &str = include_str!("../design/tokens.json");

macro_rules! colors {
    ($($field:ident = $name:literal,)*) => {
        /// One colour per token, for one appearance. See `design/README.md` for when to use each.
        pub struct Theme {
            $(pub $field: Color,)*
        }

        impl Theme {
            fn build(get: impl Fn(&str) -> Color) -> Self {
                Self { $($field: get($name),)* }
            }
        }
    };
}

colors! {
    bg_window = "bg-window",
    bg_sidebar = "bg-sidebar",
    bg_bar = "bg-bar",
    bg_raised = "bg-raised",
    text_primary = "text-primary",
    text_secondary = "text-secondary",
    text_tertiary = "text-tertiary",
    accent = "accent",
    accent_fill = "accent-fill",
    on_accent = "on-accent",
    focus_ring = "focus-ring",
    fill_control = "fill-control",
    fill_hover = "fill-hover",
    fill_press = "fill-press",
    fill_selected = "fill-selected",
    separator = "separator",
    artwork_placeholder = "artwork-placeholder",
    artwork_border = "artwork-border",
    overlay_scrim = "overlay-scrim",
    on_overlay = "on-overlay",
}

/// `#rrggbb`, or `rgba(r, g, b, a)` with 0 to 255 channels.
fn parse(value: &str) -> Option<Color> {
    if value.starts_with('#') {
        return rune::color::hex(value);
    }
    let inner = value.strip_prefix("rgba(")?.strip_suffix(')')?;
    let mut parts = inner.split(',').map(|p| p.trim().parse::<f32>());
    let (r, g, b, a) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    Some(rune::color::hex(&format!("#{:02x}{:02x}{:02x}", r as u8, g as u8, b as u8))?.alpha(a))
}

impl Theme {
    fn load(dark: bool) -> Self {
        let tokens: serde_json::Value =
            serde_json::from_str(TOKENS).expect("design/tokens.json is JSON");
        let appearance = if dark { "dark" } else { "light" };
        let raw = |name: &str| -> String {
            tokens["color"]["tokens"]
                .as_array()
                .and_then(|all| all.iter().find(|t| t["name"] == name))
                .and_then(|t| t["value"][appearance].as_str())
                .unwrap_or_else(|| panic!("design/tokens.json has no colour {name}"))
                .to_owned()
        };
        Self::build(|name| {
            let mut value = raw(name);
            // `{accent}` points at another token.
            if let Some(other) = value.strip_prefix('{').and_then(|v| v.strip_suffix('}')) {
                value = raw(other);
            }
            parse(&value)
                .unwrap_or_else(|| panic!("design/tokens.json: can't read colour {name}: {value}"))
        })
    }

    /// The theme for an appearance. Built once each and kept, so row closures can hold it.
    pub fn get(dark: bool) -> &'static Theme {
        thread_local! {
            static THEMES: [&'static Theme; 2] =
                [Box::leak(Box::new(Theme::load(false))), Box::leak(Box::new(Theme::load(true)))];
        }
        THEMES.with(|themes| themes[usize::from(dark)])
    }
}

/// Type styles. One family, the system font.
pub mod type_ {
    use super::TextStyle;

    pub const LARGE_TITLE: TextStyle = TextStyle::new(26.0, 700.0).lh(32.0).tracking(-0.26);
    pub const TITLE: TextStyle = TextStyle::new(22.0, 400.0).lh(28.0);
    pub const TITLE_STRONG: TextStyle = TextStyle::new(22.0, 700.0).lh(28.0);
    pub const HEADLINE: TextStyle = TextStyle::new(17.0, 600.0).lh(22.0);
    pub const BODY: TextStyle = TextStyle::new(13.0, 400.0).lh(16.0);
    pub const BODY_STRONG: TextStyle = TextStyle::new(13.0, 600.0).lh(16.0);
    pub const CALLOUT: TextStyle = TextStyle::new(12.0, 400.0).lh(15.0);
    pub const SECTION: TextStyle = TextStyle::new(11.0, 600.0).lh(14.0);
    /// Set in capitals. 0.04em of tracking at 11px.
    pub const CAPTION: TextStyle = TextStyle::new(11.0, 500.0).lh(14.0).tracking(0.44);
    /// The two times in the transport bar: `caption` with tabular figures, not in capitals.
    pub const TIME: TextStyle = TextStyle::new(11.0, 500.0).lh(14.0).features("'tnum' 1");
    /// The two times over the scrubber while the pointer is on it.
    pub const TIME_LARGE: TextStyle = TextStyle::new(15.0, 500.0).lh(18.0).features("'tnum' 1");
    /// Durations and track numbers: tabular figures.
    pub const NUMBER: TextStyle = BODY.features("'tnum' 1");
}

pub mod space {
    pub const HALF: f32 = 2.0;
    pub const S1: f32 = 4.0;
    pub const S1H: f32 = 6.0;
    pub const S2: f32 = 8.0;
    pub const S3: f32 = 12.0;
    pub const S4: f32 = 16.0;
    pub const S5: f32 = 20.0;
    pub const S6: f32 = 24.0;
    pub const S8: f32 = 32.0;
    pub const S10: f32 = 40.0;
}

pub mod radius {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 6.0;
    pub const MD: f32 = 8.0;
    pub const LG: f32 = 12.0;
}

pub mod size {
    pub const SIDEBAR: f32 = 220.0;
    pub const SIDEBAR_ROW: f32 = 28.0;
    /// The + beside the Playlists heading, and its glyph. Not in the design system: the user
    /// asked for it.
    pub const SIDEBAR_HEAD_BUTTON: f32 = 20.0;
    pub const SIDEBAR_HEAD_GLYPH: f32 = 14.0;
    pub const CONTROL: f32 = 28.0;
    pub const ROW: f32 = 44.0;
    pub const ROW_COMPACT: f32 = 32.0;
    pub const ROW_ART: f32 = 32.0;
    pub const TILE: f32 = 160.0;
    pub const HERO_ART: f32 = 220.0;
    pub const TRANSPORT: f32 = 56.0;
    pub const ICON: f32 = 16.0;
}

/// The design system's glyphs, on a 16px grid. Tint with `.color()`.
pub mod icons {
    use super::Icon;

    macro_rules! outline {
        ($name:ident, $d:literal) => {
            pub static $name: Icon = Icon {
                name: stringify!($name),
                view: 16.0,
                body: concat!(
                    r#"<path fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round" d=""#,
                    $d,
                    r#""/>"#
                ),
            };
        };
    }

    outline!(
        SEARCH,
        "M11.5 7a4.5 4.5 0 1 1-9 0 4.5 4.5 0 0 1 9 0zM10.4 10.4 14 14"
    );
    outline!(CLOCK, "M8 14A6 6 0 1 0 8 2a6 6 0 0 0 0 12zM8 4.8V8l2.2 1.6");
    outline!(
        MIC,
        "M8 2a2 2 0 0 0-2 2v3.5a2 2 0 0 0 4 0V4a2 2 0 0 0-2-2zM4 7.5a4 4 0 0 0 8 0M8 11.5V14M6 14h4"
    );
    outline!(
        ALBUM,
        "M3 2.5h10a.5.5 0 0 1 .5.5v10a.5.5 0 0 1-.5.5H3a.5.5 0 0 1-.5-.5V3a.5.5 0 0 1 .5-.5zM8 10.2a2.2 2.2 0 1 0 0-4.4 2.2 2.2 0 0 0 0 4.4z"
    );
    outline!(
        NOTE,
        "M6 12.2V3.6l7-1.4v8.4M6 12.2a1.8 1.5 0 1 1-3.6 0 1.8 1.5 0 0 1 3.6 0zM13 10.6a1.8 1.5 0 1 1-3.6 0 1.8 1.5 0 0 1 3.6 0z"
    );
    macro_rules! solid {
        ($name:ident, $d:literal) => {
            pub static $name: Icon = Icon {
                name: stringify!($name),
                view: 16.0,
                body: concat!(r#"<path fill="currentColor" d=""#, $d, r#""/>"#),
            };
        };
    }

    solid!(
        PLAY,
        "M4.5 2.8v10.4a.6.6 0 0 0 .9.5l8.4-5.2a.6.6 0 0 0 0-1L5.4 2.3a.6.6 0 0 0-.9.5z"
    );
    solid!(PAUSE, "M4 2.5h2.6v11H4zM9.4 2.5H12v11H9.4z");
    solid!(
        NEXT,
        "M2 3.2v9.6a.5.5 0 0 0 .8.4L8 9.4v3.4a.5.5 0 0 0 .8.4l5-4.8a.5.5 0 0 0 0-.8l-5-4.8a.5.5 0 0 0-.8.4v3.4L2.8 2.8a.5.5 0 0 0-.8.4z"
    );
    solid!(
        PREVIOUS,
        "M14 3.2v9.6a.5.5 0 0 1-.8.4L8 9.4v3.4a.5.5 0 0 1-.8.4l-5-4.8a.5.5 0 0 1 0-.8l5-4.8a.5.5 0 0 1 .8.4v3.4l5.2-3.8a.5.5 0 0 1 .8.4z"
    );
    outline!(
        SHUFFLE,
        "M2 4.5h2.2c1.2 0 2.2.6 2.8 1.6l2 3.8c.6 1 1.6 1.6 2.8 1.6H14M12 9.5l2 2-2 2M14 4.5h-2.2c-.8 0-1.5.3-2 .8M12 2.5l2 2-2 2M2 11.5h2.2c.8 0 1.5-.3 2-.8"
    );
    outline!(
        REPEAT,
        "M3 7V6a2 2 0 0 1 2-2h8M11 2l2 2-2 2M13 9v1a2 2 0 0 1-2 2H3M5 14l-2-2 2-2"
    );
    outline!(
        REPEAT_ONE,
        "M3 7V6a2 2 0 0 1 2-2h8M11 2l2 2-2 2M13 9v1a2 2 0 0 1-2 2H3M5 14l-2-2 2-2M8 6.6v3"
    );
    solid!(
        MORE,
        "M4.2 8a1.2 1.2 0 1 1-2.4 0 1.2 1.2 0 0 1 2.4 0zM9.2 8a1.2 1.2 0 1 1-2.4 0 1.2 1.2 0 0 1 2.4 0zM14.2 8a1.2 1.2 0 1 1-2.4 0 1.2 1.2 0 0 1 2.4 0z"
    );
    outline!(SORT, "M2 4h12M4 8h8M6 12h4");
    outline!(HOME, "M2.5 7.5 8 2.5l5.5 5v6H10v-4H6v4H2.5z");
    outline!(
        GRID,
        "M2.5 2.5h4v4h-4zM9.5 2.5h4v4h-4zM2.5 9.5h4v4h-4zM9.5 9.5h4v4h-4z"
    );
    outline!(
        STAR,
        "M8 2l1.8 3.8 4.2.5-3.1 2.9.8 4.1L8 11.3l-3.7 2 .8-4.1L2 6.3l4.2-.5z"
    );
    outline!(BACK, "M10 3 5 8l5 5");
    outline!(FORWARD, "M6 3l5 5-5 5");
    outline!(QUEUE, "M2 4h12M2 8h12M2 12h8");
    outline!(CLOSE, "M4 4l8 8M12 4l-8 8");
    outline!(PLUS, "M8 3v10M3 8h10");
    outline!(UP, "M8 13V3M4 7l4-4 4 4");
    // Someone, in a circle: the account.
    outline!(
        PERSON,
        "M8 14.5a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM8 8.4a2.2 2.2 0 1 0 0-4.4 2.2 2.2 0 0 0 0 4.4zM3.9 12.6c.8-1.6 2.3-2.5 4.1-2.5s3.3.9 4.1 2.5"
    );
    // Up over down: a button that opens a list of choices, as a Mac pop-up button.
    outline!(CHOOSE, "M5.5 6.2 8 3.7l2.5 2.5M5.5 9.8 8 12.3l2.5-2.5");
    outline!(
        PLAYLIST,
        "M2 4h9M2 7.5h9M2 11h5M13.5 5v6.2M13.5 11.2a1.6 1.3 0 1 1-3.2 0 1.6 1.3 0 0 1 3.2 0z"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_appearances_load_every_colour() {
        let (light, dark) = (Theme::load(false), Theme::load(true));
        assert_eq!(light.bg_window.hex(), "#ffffffff");
        assert_eq!(dark.bg_window.hex(), "#1e1e1eff");
        assert_eq!(
            dark.focus_ring.hex(),
            dark.accent.hex(),
            "a token reference resolves"
        );
        assert!((light.fill_hover.a - 0.05).abs() < 1e-6 && light.fill_hover.r == 0.0);
        assert!((dark.fill_hover.a - 0.07).abs() < 1e-6 && dark.fill_hover.r == 1.0);
    }

    #[test]
    fn sizes_spacing_and_radii_match_the_tokens_file() {
        let tokens: serde_json::Value = serde_json::from_str(TOKENS).unwrap();
        let px = |group: &str, name: &str| -> f32 {
            let all = tokens[group]["tokens"].as_array().unwrap();
            let token = all
                .iter()
                .find(|t| t["name"] == name)
                .unwrap_or_else(|| panic!("no {name}"));
            token["value"]
                .as_str()
                .unwrap()
                .trim_end_matches("px")
                .parse()
                .unwrap()
        };
        for (name, value) in [
            ("size-sidebar", size::SIDEBAR),
            ("size-sidebar-row", size::SIDEBAR_ROW),
            ("size-control", size::CONTROL),
            ("size-row", size::ROW),
            ("size-row-compact", size::ROW_COMPACT),
            ("size-row-art", size::ROW_ART),
            ("size-tile", size::TILE),
            ("size-hero-art", size::HERO_ART),
            ("size-transport", size::TRANSPORT),
            ("size-icon", size::ICON),
        ] {
            assert_eq!(px("size", name), value, "{name}");
        }
        for (name, value) in [
            ("space-half", space::HALF),
            ("space-1", space::S1),
            ("space-1h", space::S1H),
            ("space-2", space::S2),
            ("space-3", space::S3),
            ("space-4", space::S4),
            ("space-5", space::S5),
            ("space-6", space::S6),
            ("space-8", space::S8),
            ("space-10", space::S10),
        ] {
            assert_eq!(px("spacing", name), value, "{name}");
        }
        for (name, value) in [
            ("radius-xs", radius::XS),
            ("radius-sm", radius::SM),
            ("radius-md", radius::MD),
            ("radius-lg", radius::LG),
        ] {
            assert_eq!(px("radius", name), value, "{name}");
        }
    }
}
