//! The `--format` and `--theme` that `render` and `slice` share.

use std::fmt::{self, Display};
use std::path::{Path, PathBuf};

use clap::ValueEnum;
use miette::{Diagnostic, IntoDiagnostic};
use thiserror::Error;

use crate::render::Theme;
use crate::render::theme::DEFAULT_THEME;
use crate::tools::manifest::{ManifestFile, Project};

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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ThemeSource {
    Flag,
    Environment,
    /// The project manifest, named as messages name it.
    Manifest(PathBuf),
}

/// The theme a project's manifest names.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ManifestTheme {
    /// The theme as `[render] theme` names it.
    name: String,
    /// The SLCR directory, which a path is relative to.
    root: PathBuf,
    /// The manifest, named as messages name it.
    shown: PathBuf,
}

/// The theme a rendering in `format` is styled by, as [resolve] chooses
/// it, from `flag`, the environment, and the project manifest found from
/// the working directory. The manifest is read only when neither `flag`
/// nor the environment names a theme for HTML, so that a manifest that
/// can't be read fails only a rendering that needs it.
pub(crate) fn choose(format: RenderFormat, flag: Option<&str>) -> miette::Result<Option<Theme>> {
    let environment = std::env::var(THEME_VARIABLE)
        .ok()
        .filter(|name| !name.is_empty());
    let manifest = if format == RenderFormat::Html && flag.is_none() && environment.is_none() {
        manifest_theme()?
    } else {
        None
    };
    Ok(resolve(format, flag, environment.as_deref(), manifest)?)
}

/// The theme the manifest of the project holding the working directory
/// names, if there is such a project and it names one.
fn manifest_theme() -> miette::Result<Option<ManifestTheme>> {
    let cwd = std::env::current_dir().into_diagnostic()?;
    // Rendering needs no project, so a missing or misnamed manifest only
    // means there is no theme to take from it.
    let Ok(project) = Project::find_from(&cwd) else {
        return Ok(None);
    };
    let file = ManifestFile::load(&project)?;
    Ok(file
        .manifest()
        .render()
        .as_ref()
        .map(|render| ManifestTheme {
            name: render.theme().as_str().to_owned(),
            root: project.slcr_dir().to_path_buf(),
            shown: project.shown_manifest().to_path_buf(),
        }))
}

/// The theme a rendering in `format` is styled by: `None` for Markdown,
/// which has none. For HTML it is the one `flag` names, else the one
/// `environment`, the value of [THEME_VARIABLE], names, else the one the
/// project's `manifest` names, else the default. A name that contains a
/// path separator or ends in `.css` is a CSS file's path, relative to the
/// working directory or, from the manifest, to the SLCR directory; any other
/// is a built-in theme's name.
pub(crate) fn resolve(
    format: RenderFormat,
    flag: Option<&str>,
    environment: Option<&str>,
    manifest: Option<ManifestTheme>,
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
            match (flag, environment, manifest) {
                (Some(flag), _, _) => load(flag, Path::new(""), ThemeSource::Flag),
                (None, Some(environment), _) => {
                    load(environment, Path::new(""), ThemeSource::Environment)
                }
                (None, None, Some(manifest)) => load(
                    &manifest.name,
                    &manifest.root,
                    ThemeSource::Manifest(manifest.shown),
                ),
                (None, None, None) => load(DEFAULT_THEME, Path::new(""), ThemeSource::Flag),
            }
            .map(Some)
        }
    }
}

/// The theme `name` names, a path in it relative to `base`.
fn load(name: &str, base: &Path, origin: ThemeSource) -> Result<Theme, ThemeError> {
    if is_path(name) {
        let path = PathBuf::from(name);
        return match std::fs::read_to_string(base.join(&path)) {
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
        ThemeSource::Manifest(shown) => {
            format!("{} names no built-in theme: `{name}`", shown.display())
        }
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
            Self::Unreadable { .. } => "check the path: one that `--theme` or SLCR_THEME names \
                                        is relative to the working directory, and one the \
                                        manifest names to the directory of SLCR.toml"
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
        assert_eq!(resolve(RenderFormat::Markdown, None, None, None), Ok(None));
        assert_eq!(
            resolve(RenderFormat::Markdown, None, Some("paper"), None),
            Ok(None)
        );
        assert_eq!(
            resolve(RenderFormat::Markdown, Some("paper"), None, None),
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
        assert_eq!(resolve(html, None, None, None), Ok(default.clone()));
        assert_eq!(resolve(html, None, Some(""), None), Ok(default.clone()));
        assert_eq!(resolve(html, None, Some("paper"), None), Ok(paper.clone()));
        assert_eq!(
            resolve(html, Some("default"), Some("paper"), None),
            Ok(default)
        );
        assert_eq!(resolve(html, Some("paper"), None, None), Ok(paper));
    }

    #[test]
    fn the_manifest_comes_after_the_environment() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("docs/brand.css"), "a { }").unwrap();
        let manifest = |name: &str| {
            Some(ManifestTheme {
                name: name.to_owned(),
                root: dir.path().to_path_buf(),
                shown: PathBuf::from("../SLCR.toml"),
            })
        };
        let html = RenderFormat::Html;
        assert_eq!(
            resolve(html, None, None, manifest("paper")),
            Ok(Theme::named("paper"))
        );
        assert_eq!(
            resolve(html, None, Some("default"), manifest("paper")),
            Ok(Theme::named("default"))
        );
        assert_eq!(
            resolve(html, None, None, manifest("docs/brand.css")),
            Ok(Some(Theme::from_css("a { }")))
        );
        assert_eq!(
            resolve(RenderFormat::Markdown, None, None, manifest("paper")),
            Ok(None)
        );
        assert_eq!(
            resolve(html, None, None, manifest("neon")),
            Err(ThemeError::Unknown {
                name: "neon".to_owned(),
                origin: ThemeSource::Manifest(PathBuf::from("../SLCR.toml")),
            })
        );
    }

    #[test]
    fn an_unknown_name_says_where_it_came_from() {
        assert_eq!(
            resolve(RenderFormat::Html, Some("neon"), None, None),
            Err(ThemeError::Unknown {
                name: "neon".to_owned(),
                origin: ThemeSource::Flag,
            })
        );
        assert_eq!(
            resolve(RenderFormat::Html, None, Some("neon"), None),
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
            resolve(RenderFormat::Html, Some(path), None, None),
            Ok(Some(Theme::from_css("body { color: red; }")))
        );
        let missing = dir.path().join("missing.css");
        let result = resolve(RenderFormat::Html, missing.to_str(), None, None);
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
