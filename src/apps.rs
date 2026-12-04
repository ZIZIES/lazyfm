//! Knows which programs exist and how to run them: the "open with" list,
//! the default opener (`xdg-open` / macos `open`), the user's editor, and
//! whether a program needs the terminal or runs in its own window.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// The system "open with the default app" command.
#[cfg(target_os = "macos")]
pub const OPENER: &str = "open";
#[cfg(not(target_os = "macos"))]
pub const OPENER: &str = "xdg-open";

/// (program, friendly label). Order is roughly "most generally useful first".
const CANDIDATES: &[(&str, &str)] = &[
    (OPENER, "default app"),
    ("nvim", "neovim"),
    ("vim", "vim"),
    ("nano", "nano"),
    ("micro", "micro"),
    ("hx", "helix"),
    ("less", "less"),
    ("code", "vs code"),
    ("codium", "vscodium"),
    ("mpv", "mpv"),
    ("vlc", "vlc"),
    ("ffplay", "ffplay"),
    ("imv", "imv"),
    ("feh", "feh"),
    ("sxiv", "sxiv"),
    ("eog", "eye of gnome"),
    ("gimp", "gimp"),
    ("zathura", "zathura"),
    ("evince", "evince"),
    ("okular", "okular"),
    ("libreoffice", "libreoffice"),
    ("file-roller", "file roller"),
    ("xarchiver", "xarchiver"),
];

/// Programs that draw in the terminal. lazyfm has to step aside (leave the
/// alternate screen, give back raw mode) and wait for these to exit; GUI
/// programs get launched in the background instead.
const TERMINAL_PROGRAMS: &[&str] = &[
    "vi", "vim", "nvim", "nano", "micro", "hx", "helix", "kak", "ne", "joe", "mcedit", "less",
    "more", "most", "man", "htop", "btop", "top", "ncdu", "tig", "lazygit", "gitui", "glow", "w3m",
    "lynx", "sc-im", "visidata", "vd", "hexedit", "sh", "bash", "zsh", "fish", "dash",
];

/// Editors that open their own window, so `$EDITOR=code` doesn't freeze
/// lazyfm until the window closes.
const GUI_EDITORS: &[&str] = &[
    "code",
    "codium",
    "subl",
    "gedit",
    "gnome-text-editor",
    "kate",
    "kwrite",
    "mousepad",
    "xed",
    "pluma",
    "zed",
    "gvim",
    "emacs",
    "emacsclient",
];

/// Fallback editors when `$VISUAL` and `$EDITOR` are both unset.
const FALLBACK_EDITORS: &[&str] = &["nvim", "vim", "vi", "nano", "micro", "hx"];

/// A program plus its arguments; the file path gets appended when it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cmd {
    pub program: String,
    pub args: Vec<String>,
}

impl Cmd {
    /// Split a command line on whitespace. No quoting, on purpose: it's for
    /// short things like "nvim -p" or "code --new-window".
    pub fn parse(line: &str) -> Option<Cmd> {
        let mut parts = line.split_whitespace().map(str::to_string);
        let program = parts.next()?;
        Some(Cmd {
            program,
            args: parts.collect(),
        })
    }

    /// The program's file name without any directory ("/usr/bin/nvim" -> "nvim").
    pub fn name(&self) -> &str {
        Path::new(&self.program)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&self.program)
    }

    /// Whether this needs the terminal (see TERMINAL_PROGRAMS). Emacs is a
    /// GUI app unless it's told to stay in the terminal.
    pub fn needs_terminal(&self) -> bool {
        let tty_flag = self
            .args
            .iter()
            .any(|a| matches!(a.as_str(), "-nw" | "-t" | "--tty" | "--no-window-system"));
        TERMINAL_PROGRAMS.contains(&self.name()) || tty_flag
    }
}

/// The user's editor: `$VISUAL`, then `$EDITOR`, then the first of a few
/// common editors that's installed.
pub fn editor() -> Option<Cmd> {
    for var in ["VISUAL", "EDITOR"] {
        if let Some(cmd) = std::env::var(var).ok().as_deref().and_then(Cmd::parse) {
            return Some(cmd);
        }
    }
    FALLBACK_EDITORS
        .iter()
        .find(|p| find_on_path(p).is_some())
        .map(|p| Cmd {
            program: (*p).to_string(),
            args: Vec::new(),
        })
}

/// Same as `Cmd::needs_terminal`, but for the editor: anything that isn't a
/// known GUI editor is assumed to be a terminal one, since that's what
/// `$EDITOR` usually means.
pub fn editor_needs_terminal(cmd: &Cmd) -> bool {
    !GUI_EDITORS.contains(&cmd.name()) || cmd.needs_terminal()
}

pub fn detect() -> Vec<(&'static str, &'static str)> {
    CANDIDATES
        .iter()
        .copied()
        .filter(|(program, _)| find_on_path(program).is_some())
        .collect()
}

pub fn find_on_path(program: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    std::env::split_paths(&paths)
        .map(|dir| dir.join(program))
        .find(|candidate| is_executable(candidate))
}

fn is_executable(path: &Path) -> bool {
    std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_or_gui() {
        let t = |line: &str| Cmd::parse(line).unwrap().needs_terminal();
        assert!(t("nvim"));
        assert!(t("/usr/bin/vim -p"));
        assert!(t("emacs -nw"));
        assert!(!t("emacs"));
        assert!(!t("mpv --loop"));
        assert!(!t("code"));

        let e = |line: &str| editor_needs_terminal(&Cmd::parse(line).unwrap());
        assert!(e("nvim"));
        assert!(e("some-editor-we-never-heard-of"));
        assert!(!e("code --wait"));
        assert!(e("emacs -nw"));
    }

    #[test]
    fn parse_splits_program_and_args() {
        assert_eq!(Cmd::parse("   "), None);
        let cmd = Cmd::parse(" code  --new-window ").unwrap();
        assert_eq!(cmd.program, "code");
        assert_eq!(cmd.args, vec!["--new-window"]);
    }
}
