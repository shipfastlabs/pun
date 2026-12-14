//! The file system calls that differ by platform. Unix keeps a mode, a link count and an inode per file. Windows
//! keeps only a read-only flag, has no umask, and makes a link to a file and to a directory with different calls.
//! The Unix side of each function is the call it replaces.

use std::path::Path;

/// A symbolic link at `link` to `target`, which is relative to the link's directory unless it is absolute.
#[cfg(unix)]
pub(crate) fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) -> std::io::Result<()> {
    std::os::unix::fs::symlink(target, link)
}

/// A symbolic link at `link` to `target`, which is relative to the link's directory unless it is absolute. Windows
/// makes a directory link when the target is a directory, and resolves a relative target only with backslashes.
#[cfg(windows)]
pub(crate) fn symlink(target: impl AsRef<Path>, link: impl AsRef<Path>) -> std::io::Result<()> {
    let link = link.as_ref();
    let target = std::path::PathBuf::from(target.as_ref().to_string_lossy().replace('/', "\\"));
    let resolved = link
        .parent()
        .map_or_else(|| target.clone(), |dir| dir.join(&target));
    if resolved.is_dir() {
        std::os::windows::fs::symlink_dir(&target, link)
    } else {
        std::os::windows::fs::symlink_file(&target, link)
    }
}

/// The permission bits of `meta` (`st_mode & 07777`).
#[cfg(unix)]
pub(crate) fn mode(meta: &std::fs::Metadata) -> u32 {
    std::os::unix::fs::MetadataExt::mode(meta) & 0o7777
}

/// The permission bits Windows' read-only flag stands for. Windows has no execute bit, so everything counts as
/// executable.
#[cfg(not(unix))]
pub(crate) fn mode(meta: &std::fs::Metadata) -> u32 {
    if meta.permissions().readonly() {
        0o555
    } else {
        0o755
    }
}

/// Sets the permission bits of `path`.
#[cfg(unix)]
pub(crate) fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
}

/// Sets Windows' read-only flag when `mode` has no owner write bit, and clears it otherwise.
#[cfg(not(unix))]
pub(crate) fn set_mode(path: &Path, mode: u32) -> std::io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    permissions.set_readonly(mode & 0o200 == 0);
    std::fs::set_permissions(path, permissions)
}

/// The process's umask. It swaps the mask and sets it back at once, so read it before any thread creates files.
#[cfg(unix)]
#[cfg_attr(
    target_os = "linux",
    expect(clippy::useless_conversion, reason = "mode_t is u16 on macOS")
)]
pub(crate) fn umask() -> u32 {
    // SAFETY: umask only swaps the process's file mode mask; it is set back at once.
    let old = unsafe { libc::umask(0o022) };
    // SAFETY: as above.
    unsafe { libc::umask(old) };
    u32::from(old)
}

/// Windows has no umask; new files get the mode a `022` umask would leave.
#[cfg(not(unix))]
pub(crate) fn umask() -> u32 {
    0o022
}

/// Whether the file of `meta` has another hardlink.
#[cfg(unix)]
pub(crate) fn hardlinked(meta: &std::fs::Metadata) -> bool {
    std::os::unix::fs::MetadataExt::nlink(meta) > 1
}

/// Stable Rust can't count a file's links on Windows, so every file counts as linked: the caller then places the
/// package again, which costs time but never leaves its files shared.
#[cfg(not(unix))]
pub(crate) fn hardlinked(_meta: &std::fs::Metadata) -> bool {
    true
}
