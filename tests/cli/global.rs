//! Behavior shared by every subcommand: the top-level help, and the global
//! `--log-level` and `--enable-colors` flags. These flags act the same
//! whichever subcommand they're given to, so each is covered once here.

use super::{TODO_API_TOML, Workspace, with_raw_control_characters, with_violation};

/// Run `body` with log lines' timestamps, which change every run, redacted.
fn without_timestamps(body: impl FnOnce()) {
    let mut settings = insta::Settings::clone_current();
    settings.add_filter(
        r"(?m)^.+? (TRACE|DEBUG|INFO|WARN|ERROR) ",
        "[TIMESTAMP] $1 ",
    );
    settings.bind(body);
}

/// Run `body` with ANSI escape characters shown as `␛`, so that colored
/// output is legible in a snapshot.
fn with_visible_escapes(body: impl FnOnce()) {
    let mut settings = insta::Settings::clone_current();
    settings.add_filter("\x1b", "␛");
    settings.bind(body);
}

#[test]
fn no_subcommand_prints_the_help() {
    assert_cmd_snapshot!(Workspace::new().slcr(&[]));
}

#[test]
fn an_unknown_subcommand_is_rejected() {
    assert_cmd_snapshot!(Workspace::new().slcr(&["frobnicate"]));
}

#[test]
fn log_level_shows_lower_levels_on_stderr() {
    let workspace = Workspace::new();
    workspace.file("SPEC.slcr.toml", TODO_API_TOML);
    without_timestamps(|| {
        assert_cmd_snapshot!(workspace.slcr(&["--log-level", "debug", "render"]));
    });
}

#[test]
fn log_level_can_come_from_the_environment() {
    let workspace = Workspace::new();
    let mut command = workspace.slcr(&["init", "todo-api.yaml"]);
    command.env("LOG_LEVEL", "DEBUG");
    without_timestamps(|| {
        assert_cmd_snapshot!(command);
    });
}

#[test]
fn an_unknown_log_level_is_rejected() {
    assert_cmd_snapshot!(Workspace::new().slcr(&["--log-level", "loud", "version"]));
}

#[test]
fn colors_can_be_forced_on() {
    let workspace = Workspace::new();
    workspace.file("broken.yaml", with_violation());
    with_visible_escapes(|| {
        assert_cmd_snapshot!(workspace.slcr(&["vet", "broken.yaml", "--enable-colors", "always"]));
    });
}

#[test]
fn colors_can_be_forced_off_whatever_the_environment_says() {
    let workspace = Workspace::new();
    workspace.file("broken.yaml", with_violation());
    let mut command = workspace.slcr(&["--enable-colors", "never", "vet", "broken.yaml"]);
    command.env("CLICOLOR_FORCE", "1");
    with_visible_escapes(|| {
        assert_cmd_snapshot!(command);
    });
}

#[test]
fn an_unknown_color_preference_is_rejected() {
    assert_cmd_snapshot!(Workspace::new().slcr(&["--enable-colors", "sometimes", "version"]));
}

#[test]
fn colors_are_kept_while_text_from_files_is_escaped() {
    let workspace = Workspace::new();
    workspace.file("todo-api.toml", with_raw_control_characters());
    let args = ["vet", "todo-api.toml", "--enable-colors", "always"];
    with_visible_escapes(|| {
        assert_cmd_snapshot!(workspace.slcr(&args));
    });
}

#[test]
fn log_lines_escape_control_characters() {
    let workspace = Workspace::new();
    let args = [
        "--log-level",
        "debug",
        "render",
        "todo\u{1b}[2J\u{202e}.toml",
    ];
    without_timestamps(|| {
        assert_cmd_snapshot!(workspace.slcr(&args));
    });
}
