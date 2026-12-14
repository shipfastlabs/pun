//! Owner-only files and directories. Unix gives them a mode; Windows has no modes, and a new file or directory there
//! inherits the access control list of its parent, which for Pun's cache and temporary files is the user's own.

use std::fs::{DirBuilder, OpenOptions};

/// A `DirBuilder` for directories only this user can open (`0700` on Unix).
#[cfg(unix)]
pub(crate) fn private_dirs() -> DirBuilder {
    let mut builder = DirBuilder::new();
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder
}

/// A `DirBuilder` for directories only this user can open: on Windows, the parent's access control list.
#[cfg(not(unix))]
pub(crate) fn private_dirs() -> DirBuilder {
    DirBuilder::new()
}

/// `options`, creating a file only this user can read (`0600` on Unix).
#[cfg(unix)]
pub(crate) fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    std::os::unix::fs::OpenOptionsExt::mode(options, 0o600)
}

/// `options`, creating a file only this user can read: on Windows, the parent's access control list.
#[cfg(not(unix))]
pub(crate) fn private(options: &mut OpenOptions) -> &mut OpenOptions {
    options
}
