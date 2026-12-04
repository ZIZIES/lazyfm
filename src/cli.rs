//! Command-line arguments. Small enough to parse by hand.

use std::ffi::OsString;
use std::path::PathBuf;

pub const HELP: &str = "\
a lazy tui file manager. no config, no docs needed.

usage: lazyfm [options] [path]

  path              where to start (default: the current folder).
                    a file opens its folder with the file selected.
  --cwd-file FILE   on quit, write the folder you ended up in to FILE.
                    pair it with a shell function to cd there (see the readme).
  -h, --help        show this
  -V, --version     show the version

keys are shown at the bottom of the screen while it runs.";

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Args {
    pub path: Option<PathBuf>,
    pub cwd_file: Option<PathBuf>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Parsed {
    Run(Args),
    Help,
    Version,
}

pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Parsed, String> {
    let mut out = Args::default();
    let mut args = args.into_iter();
    let mut only_paths = false;
    while let Some(arg) = args.next() {
        let text = arg.to_string_lossy();
        if !only_paths && text.starts_with('-') && text != "-" {
            match text.as_ref() {
                "-h" | "--help" => return Ok(Parsed::Help),
                "-V" | "--version" => return Ok(Parsed::Version),
                "--" => only_paths = true,
                "--cwd-file" => {
                    let file = args.next().ok_or("--cwd-file needs a file name")?;
                    out.cwd_file = Some(PathBuf::from(file));
                }
                _ => match text.strip_prefix("--cwd-file=") {
                    Some(file) if !file.is_empty() => out.cwd_file = Some(PathBuf::from(file)),
                    Some(_) => return Err("--cwd-file needs a file name".to_string()),
                    None => return Err(format!("unknown option '{text}'")),
                },
            }
            continue;
        }
        if out.path.is_some() {
            return Err("only one path, please".to_string());
        }
        out.path = Some(PathBuf::from(arg));
    }
    Ok(Parsed::Run(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(args: &[&str]) -> Result<Parsed, String> {
        parse(args.iter().map(OsString::from))
    }

    #[test]
    fn parses_the_usual_things() {
        assert_eq!(p(&[]), Ok(Parsed::Run(Args::default())));
        assert_eq!(p(&["-h"]), Ok(Parsed::Help));
        assert_eq!(p(&["x", "--version"]), Ok(Parsed::Version));
        assert_eq!(
            p(&["--cwd-file", "/tmp/f", "~/code"]),
            Ok(Parsed::Run(Args {
                path: Some(PathBuf::from("~/code")),
                cwd_file: Some(PathBuf::from("/tmp/f")),
            }))
        );
        assert_eq!(
            p(&["--cwd-file=/tmp/f"]),
            Ok(Parsed::Run(Args {
                path: None,
                cwd_file: Some(PathBuf::from("/tmp/f")),
            }))
        );
        assert_eq!(
            p(&["--", "-weird-folder"]),
            Ok(Parsed::Run(Args {
                path: Some(PathBuf::from("-weird-folder")),
                cwd_file: None,
            }))
        );
    }

    #[test]
    fn rejects_nonsense() {
        assert!(p(&["--nope"]).is_err());
        assert!(p(&["a", "b"]).is_err());
        assert!(p(&["--cwd-file"]).is_err());
        assert!(p(&["--cwd-file="]).is_err());
    }
}
