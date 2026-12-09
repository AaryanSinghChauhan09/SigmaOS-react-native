//! react-native — backend-dispatch library.
#![forbid(unsafe_code)]
use std::ffi::OsString;
use std::path::PathBuf;
use std::process::{Command, ExitStatus};

/// React Native tooling model: package.json, Metro config, autolinking.
pub mod rn;

/// Locate a backend binary on PATH or in sbin dirs.
pub fn find_backend(name: &str) -> Option<String> {
    let mut cands = vec![name.to_string()];
    for d in [
        "/usr/sbin",
        "/sbin",
        "/usr/bin",
        "/usr/local/sbin",
        "/usr/local/bin",
    ] {
        cands.push(format!("{d}/{name}"));
    }
    cands.into_iter().find(|c| PathBuf::from(c).exists())
}

/// Run backend with args.
pub fn run_backend(name: &str, args: &[OsString]) -> std::io::Result<Option<ExitStatus>> {
    match find_backend(name) {
        Some(b) => Ok(Some(Command::new(b).args(args).status()?)),
        None => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn find_backend_returns_none_for_missing_binary() {
        // Arrange — a name that cannot exist on PATH or sbin dirs
        // Act
        let found = find_backend("sigmaos-definitely-missing-binary-xyz");
        // Assert
        assert!(found.is_none());
    }

    #[test]
    fn find_backend_finds_common_binary() {
        // Arrange — ls exists on every Linux CI runner
        // Act
        let found = find_backend("ls");
        // Assert
        assert!(found.is_some());
    }

    #[test]
    fn run_backend_missing_returns_ok_none() {
        // Arrange
        let args: Vec<OsString> = vec![];
        // Act
        let res = run_backend("sigmaos-definitely-missing-binary-xyz", &args);
        // Assert — missing backend is not an error, just None
        assert!(matches!(res, Ok(None)));
    }
}
