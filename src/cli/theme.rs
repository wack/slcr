//! The `--format` and `--theme` that `render` and `slice` share.

use std::fmt::{self, Display};
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use miette::Diagnostic;
use thiserror::Error;

use crate::render::Theme;
use crate::render::theme::DEFAULT_THEME;

/// The environment variable that names the theme when `--theme` doesn't.
pub(crate) const THEME_VARIABLE: &str = "SLCR_THEME";

/// What a rendering is written as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, ValueEnum)]
pub enum RenderFormat {
    /// Canonical Markdown, which reads wherever code is read
    #[default]
    Markdown,
    /// One self-contained HTML page, styled by a theme
    Html,
}

impl RenderFormat {
    /// The extension of a file in this format.
    pub(crate) fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Html => "html",
        }
    }
}

impl Display for RenderFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Markdown => "Markdown",
            Self::Html => "HTML",
        })
    }
}

/// Where the theme's name came from, which an error about it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ThemeSource {
    Flag,
    Environment,
}

/// The theme a rendering in `format` is styled by: `None` for Markdown,
/// which has none. For HTML it is the one `flag` names, else the one
/// `environment`, the value of [THEME_VARIABLE], names, else the default.
/// A name that contains a path separator or ends in `.css` is a CSS file's
/// path; any other is a built-in theme's name.
pub(crate) fn resolve(
    format: RenderFormat,
    flag: Option<&str>,
    environment: Option<&str>,
) -> Result<Option<Theme>, ThemeError> {
    match format {
        RenderFormat::Markdown => match flag {
            Some(theme) => Err(ThemeError::NeedsHtml {
                theme: theme.to_owned(),
            }),
            // The environment's theme is for HTML, and leaves Markdown be.
            None => Ok(None),
        },
        RenderFormat::Html => {
            let environment = environment.filter(|name| !name.is_empty());
            let (name, source) = match (flag, environment) {
                (Some(flag), _) => (flag, ThemeSource::Flag),
                (None, Some(environment)) => (environment, ThemeSource::Environment),
                (None, None) => (DEFAULT_THEME, ThemeSource::Flag),
            };
            load(name, source).map(Some)
        }
    }
}

/// The theme `name` names.
fn load(name: &str, origin: ThemeSource) -> Result<Theme, ThemeError> {
    if is_path(name) {
        let path = PathBuf::from(name);
        return match std::fs::read_to_string(&path) {
            Ok(css) => Ok(Theme::from_css(css)),
            Err(error) => Err(ThemeError::Unreadable {
                path,
                reason: error.to_string(),
            }),
        };
    }
    Theme::named(name).ok_or_else(|| ThemeError::Unknown {
        name: name.to_owned(),
        origin,
    })
}

/// Whether `theme` names a CSS file rather than a built-in theme.
fn is_path(theme: &str) -> bool {
    theme.contains(['/', '\\'])
        || Path::new(theme)
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("css"))
}

/// The built-in themes, as an error's help lists them: `default` or
/// `paper`.
fn built_in_names() -> String {
    let names: Vec<String> = Theme::built_in()
        .iter()
        .map(|theme| format!("`{}`", theme.name()))
        .collect();
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, rest)) => format!("{} or {last}", rest.join(", ")),
        None => String::new(),
    }
}

/// What `slcr render --list-themes` writes: each built-in theme's name and
/// what it looks like, one per line, names aligned.
pub(crate) fn listing() -> String {
    let themes = Theme::built_in();
    let width = themes
        .iter()
        .map(|theme| theme.name().len())
        .max()
        .unwrap_or(0);
    let mut listing = String::new();
    for theme in themes {
        listing.push_str(&format!(
            "{:width$}  {}\n",
            theme.name(),
            theme.description()
        ));
    }
    listing
}

/// Why no theme could be chosen.
#[derive(Debug, Error, PartialEq, Eq)]
pub enum ThemeError {
    #[error("`--theme {theme}` styles HTML, but the format is Markdown")]
    NeedsHtml { theme: String },

    #[error("{}", match .origin {
        ThemeSource::Flag => format!("there is no built-in theme `{name}`"),
        ThemeSource::Environment => format!("{THEME_VARIABLE} names no built-in theme: `{name}`"),
    })]
    Unknown { name: String, origin: ThemeSource },

    #[error("could not read the theme {}: {reason}", .path.display())]
    Unreadable { path: PathBuf, reason: String },
}

impl Diagnostic for ThemeError {
    fn help<'a>(&'a self) -> Option<Box<dyn Display + 'a>> {
        let help = match self {
            Self::NeedsHtml { .. } => "add `--format html`".to_owned(),
            Self::Unknown { .. } => format!(
                "choose {}, or pass the path of a CSS file",
                built_in_names()
            ),
            Self::Unreadable { .. } => "check the path, which is relative to the working \
                                        directory"
                .to_owned(),
        };
        Some(Box::new(help))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::terminal::render_plain;

    #[test]
    fn markdown_has_no_theme_and_ignores_the_environment() {
        assert_eq!(resolve(RenderFormat::Markdown, None, None), Ok(None));
        assert_eq!(
            resolve(RenderFormat::Markdown, None, Some("paper")),
            Ok(None)
        );
        assert_eq!(
            resolve(RenderFormat::Markdown, Some("paper"), None),
            Err(ThemeError::NeedsHtml {
                theme: "paper".to_owned()
            })
        );
    }

    #[test]
    fn html_takes_the_flag_then_the_environment_then_the_default() {
        let paper = Theme::named("paper");
        let default = Theme::named("default");
        let html = RenderFormat::Html;
        assert_eq!(resolve(html, None, None), Ok(default.clone()));
        assert_eq!(resolve(html, None, Some("")), Ok(default.clone()));
        assert_eq!(resolve(html, None, Some("paper")), Ok(paper.clone()));
        assert_eq!(resolve(html, Some("default"), Some("paper")), Ok(default));
        assert_eq!(resolve(html, Some("paper"), None), Ok(paper));
    }

    #[test]
    fn an_unknown_name_says_where_it_came_from() {
        assert_eq!(
            resolve(RenderFormat::Html, Some("neon"), None),
            Err(ThemeError::Unknown {
                name: "neon".to_owned(),
                origin: ThemeSource::Flag,
            })
        );
        assert_eq!(
            resolve(RenderFormat::Html, None, Some("neon")),
            Err(ThemeError::Unknown {
                name: "neon".to_owned(),
                origin: ThemeSource::Environment,
            })
        );
    }

    #[test]
    fn paths_name_css_files() {
        for theme in [
            "brand.css",
            "BRAND.CSS",
            "./brand",
            "themes/brand.txt",
            "c:\\x",
        ] {
            assert!(is_path(theme), "{theme}");
        }
        for theme in ["default", "paper", "neon", "css"] {
            assert!(!is_path(theme), "{theme}");
        }
    }

    #[test]
    fn a_css_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("brand.css");
        std::fs::write(&path, "body { color: red; }").unwrap();
        let path = path.to_str().unwrap();
        assert_eq!(
            resolve(RenderFormat::Html, Some(path), None),
            Ok(Some(Theme::from_css("body { color: red; }")))
        );
        let missing = dir.path().join("missing.css");
        let result = resolve(RenderFormat::Html, missing.to_str(), None);
        assert!(
            matches!(result, Err(ThemeError::Unreadable { .. })),
            "{result:?}"
        );
    }

    #[test]
    fn the_listing_aligns_every_built_in_theme() {
        assert_eq!(
            listing(),
            "default  A clean sans-serif page that follows the reader's light or dark setting\n\
             paper    A serif page in black on white, laid out for reading and printing\n"
        );
    }

    #[test]
    fn errors_render_with_their_help() {
        assert_eq!(
            render_plain(&ThemeError::NeedsHtml {
                theme: "paper".to_owned()
            }),
            "  × `--theme paper` styles HTML, but the format is Markdown\n  \
             help: add `--format html`\n"
        );
        assert_eq!(
            render_plain(&ThemeError::Unknown {
                name: "neon".to_owned(),
                origin: ThemeSource::Environment,
            }),
            "  × SLCR_THEME names no built-in theme: `neon`\n  \
             help: choose `default` or `paper`, or pass the path of a CSS file\n"
        );
    }
}
