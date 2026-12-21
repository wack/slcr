//! The themes of an HTML rendering.
//!
//! Every page embeds `slcr`'s base styles, which lay out and style every
//! part of the markup through CSS custom properties, and then its theme's
//! styles. A built-in theme mostly sets those properties; a theme from a
//! file may set them, override any rule, or both.

use std::borrow::Cow;

/// The base styles every page embeds before its theme's.
const BASE: &str = include_str!("themes/base.css");

/// The theme a page has unless another is chosen.
pub const DEFAULT_THEME: &str = "default";

/// The themes `slcr` ships, in the order `slcr render --list-themes` lists
/// them.
const BUILT_IN: [BuiltInTheme; 2] = [
    BuiltInTheme {
        name: DEFAULT_THEME,
        description: "A clean sans-serif page that follows the reader's light or dark setting",
        css: include_str!("themes/default.css"),
    },
    BuiltInTheme {
        name: "paper",
        description: "A serif page in black on white, laid out for reading and printing",
        css: include_str!("themes/paper.css"),
    },
];

/// One of the themes `slcr` ships.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuiltInTheme {
    name: &'static str,
    description: &'static str,
    css: &'static str,
}

impl BuiltInTheme {
    /// The name that chooses it, such as `default`.
    pub fn name(&self) -> &'static str {
        self.name
    }

    /// What it looks like, in a sentence.
    pub fn description(&self) -> &'static str {
        self.description
    }
}

/// The styles an HTML rendering embeds after the base styles.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    css: Cow<'static, str>,
}

impl Theme {
    /// The built-in theme called `name`, if there is one.
    pub fn named(name: &str) -> Option<Self> {
        BUILT_IN
            .iter()
            .find(|theme| theme.name == name)
            .map(|theme| Self {
                css: Cow::Borrowed(theme.css),
            })
    }

    /// A theme of `css`, such as the contents of a project's own file.
    pub fn from_css(css: impl Into<String>) -> Self {
        Self {
            css: Cow::Owned(css.into()),
        }
    }

    /// The themes `slcr` ships.
    pub fn built_in() -> &'static [BuiltInTheme] {
        &BUILT_IN
    }

    /// The theme's own styles.
    pub fn css(&self) -> &str {
        &self.css
    }

    /// The base styles every page embeds before its theme's.
    pub fn base() -> &'static str {
        BASE
    }
}

impl Default for Theme {
    fn default() -> Self {
        Self::named(DEFAULT_THEME).expect("the default theme is built in")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_built_in_theme_can_be_named() {
        for theme in Theme::built_in() {
            let named = Theme::named(theme.name()).unwrap();
            assert_eq!(named.css(), theme.css);
            assert!(!theme.description().is_empty());
        }
    }

    #[test]
    fn the_default_theme_is_built_in() {
        assert_eq!(Theme::default(), Theme::named("default").unwrap());
    }

    #[test]
    fn an_unknown_name_is_no_theme() {
        assert_eq!(Theme::named("neon"), None);
        assert_eq!(Theme::named("Default"), None);
    }

    #[test]
    fn a_theme_can_be_any_css() {
        assert_eq!(
            Theme::from_css("body { color: red; }").css(),
            "body { color: red; }"
        );
    }
}
