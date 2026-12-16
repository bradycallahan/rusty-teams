//! Windows-only startup checks. Keep the disk protocol independently testable.
use std::io;
use std::path::Path;

/// The marker is the durable request. It never expires, even if cleanup repeatedly fails.
/// Only a confirmed absent marker or completed cleanup permits opening the browser.
pub(crate) fn finish_pending(
    marker: &Path,
    clean: impl FnOnce(&Path) -> io::Result<()>,
) -> io::Result<()> {
    match std::fs::symlink_metadata(marker) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(info) if !info.is_file() => return Err(io::Error::other("invalid sign-out marker")),
        Ok(_) => {}
    }
    let root = marker
        .parent()
        .ok_or_else(|| io::Error::other("missing profile root"))?;
    clean(root)?;
    std::fs::remove_file(marker)
}

#[cfg(windows)]
pub(crate) fn stop(message: &str) -> ! {
    // Release builds have no console. Do not start GPUI or WebView2 to report a failure.
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(
            window: *mut std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            flags: u32,
        ) -> i32;
    }
    let title: Vec<_> = "Rusty Teams Lab\0".encode_utf16().collect();
    let body: Vec<_> = message.encode_utf16().chain([0]).collect();
    // SAFETY: both strings are NUL terminated and live until the synchronous call returns.
    unsafe {
        MessageBoxW(std::ptr::null_mut(), body.as_ptr(), title.as_ptr(), 0x10);
    }
    std::process::exit(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn no_marker_leaves_a_working_profile_alone() {
        let root = tempfile::tempdir().unwrap();
        finish_pending(&root.path().join("pending"), |_| {
            panic!("unexpected cleanup")
        })
        .unwrap();
    }

    #[test]
    fn retries_never_reopen_a_partial_profile() {
        let root = tempfile::tempdir().unwrap();
        let marker = root.path().join("pending");
        fs::write(&marker, "3").unwrap();
        for _ in 0..5 {
            assert!(
                finish_pending(&marker, |_| Err(io::ErrorKind::PermissionDenied.into())).is_err()
            );
            assert_eq!(fs::read(&marker).unwrap(), b"3");
        }
        finish_pending(&marker, |folder| {
            assert_eq!(folder, root.path());
            Ok(())
        })
        .unwrap();
        assert!(!marker.exists());
    }

    #[test]
    fn invalid_marker_blocks_without_removing_anything() {
        let root = tempfile::tempdir().unwrap();
        assert!(finish_pending(root.path(), |_| panic!("invalid marker")).is_err());
        assert!(root.path().is_dir());
    }

    #[test]
    fn failed_marker_removal_blocks_restart() {
        let root = tempfile::tempdir().unwrap();
        let marker = root.path().join("pending");
        fs::write(&marker, "").unwrap();
        let result = finish_pending(&marker, |_| {
            fs::remove_file(&marker)?;
            fs::create_dir(&marker)
        });
        assert!(result.is_err());
        assert!(marker.is_dir());
    }
}
