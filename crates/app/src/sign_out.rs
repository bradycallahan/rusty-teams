//! Sign out from the account menu, as in Teams.
//!
//! The session lives in the sign-in browser profile (ADR 0003), and the account's chats, drafts
//! and local settings live in the cache databases. Neither can be removed while this process
//! holds them, so signing out leaves a marker file and restarts. The next start removes the
//! profile and the account's files before it opens anything, then shows the sign-in as on a
//! first start. During a call the app hangs up first, like quitting does.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use app_base::ui_locale::{tr, tr_with};
use gpui_kit::component::WindowExt as _;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::dialog::DialogFooter;
use gpui_kit::*;
use store::account::Account;

use crate::app_state::AppState;

/// Left in the data folder by a sign-out; the next start removes the account and then this file.
const MARKER_FILE: &str = "sign-out-pending";
/// Account files and folders in the data folder, besides the cache databases. Both contexts are
/// covered: a personal sign-in keeps its images and its `account-context.json` too.
const ACCOUNT_ENTRIES: [&str; 7] = [
    app_base::orgs::ORGS_FILE,
    app_base::account_context::CONTEXT_FILE,
    app_base::account_context::OS_SSO_REFUSED_FILE,
    "images",
    "images-personal",
    "banners",
    crate::views::image_viewer::PICTURE_FOLDER,
];
/// The WebView2 profiles of both contexts, in the data folder (Windows has no managed
/// Chromium profile). Must match `WEBVIEW_FOLDER` in `crates/app/src/account_session.rs`.
#[cfg(windows)]
const WEBVIEW_FOLDERS: [&str; 2] = ["WebView2", "WebView2-personal"];
/// Every org's cache: `cache.sqlite3`, `cache-<tenant id>.sqlite3` and their `-wal`/`-shm`.
const CACHE_PREFIX: &str = "cache";
const CACHE_EXTENSION: &str = ".sqlite3";
/// Start flags that point the app at a session or cache other than the default ones, which a
/// sign-out does not know how to remove.
const CUSTOM_SESSION_FLAGS: [&str; 2] = ["--database", "--endpoint"];
/// How long a sign-out waits for the call to end before it restarts anyway.
const HANG_UP_WAIT: Duration = Duration::from_secs(3);
const HANG_UP_POLL: Duration = Duration::from_millis(100);
/// Files of the previous process may stay locked a moment after it exits (WebView2 on Windows).
/// One budget for all files, so a locked folder cannot hold the start for long.
const REMOVE_WAIT: Duration = Duration::from_secs(10);
const REMOVE_POLL: Duration = Duration::from_millis(250);
/// The OS keyring may wait on an unlock prompt; the start does not wait longer than this.
#[cfg(not(windows))]
const KEYRING_WAIT: Duration = Duration::from_secs(5);
/// A start that cannot finish the sign-out tries again on the next start, at most this often,
/// so a file that never goes does not remove every new sign-in after it.
#[cfg(not(windows))]
const MAX_ATTEMPTS: u32 = 3;
/// The browser gets this long to close by itself before it is killed.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const BROWSER_CLOSE_WAIT: Duration = Duration::from_secs(4);
/// Close, kill, wait for the port and the profile lock: the whole stop.
#[cfg(any(target_os = "linux", target_os = "macos"))]
const BROWSER_STOP_WAIT: Duration = Duration::from_secs(15);

/// Asks before signing out; the dialog says what goes away and that a call ends.
pub fn confirm(state: &Entity<AppState>, window: &mut Window, cx: &mut App) {
    let unavailable = if state.read(cx).mode.demo {
        Some("sign_out.demo")
    } else if custom_session(std::env::args()) {
        Some("sign_out.custom_session")
    } else {
        None
    };
    if let Some(key) = unavailable {
        state.update(cx, |state, cx| state.raise_notice(tr(key), None, cx));
        return;
    }
    let state = crate::loaded_orgs::call_or_shown(cx).unwrap_or_else(|| state.clone());
    let app = [("app", app_base::APP_NAME)];
    let mut description = tr_with("sign_out.body", &app);
    if state.read(cx).in_call() {
        description = format!("{description}\n\n{}", tr("sign_out.in_call"));
    }
    window.open_alert_dialog(cx, move |alert, _, _| {
        let state = state.clone();
        let cancel = Button::new("sign-out-cancel")
            .label(tr("common.cancel"))
            .on_click(|_, window, cx| window.close_dialog(cx));
        let sign_out = Button::new("sign-out-confirm")
            .label(tr("status_menu.sign_out"))
            .danger()
            .on_click(move |_, window, cx| {
                window.close_dialog(cx);
                start(state.clone(), cx);
            });
        alert
            .title(tr("sign_out.title"))
            .description(description.clone())
            .footer(DialogFooter::new().child(cancel).child(sign_out))
            .on_ok(|_, _, _| false)
    });
}

fn custom_session(arguments: impl IntoIterator<Item = String>) -> bool {
    arguments
        .into_iter()
        .any(|argument| CUSTOM_SESSION_FLAGS.contains(&argument.as_str()))
}

/// Hangs up a running call and waits for it to end, then restarts into the sign-out.
fn start(state: Entity<AppState>, cx: &mut App) {
    if !state.read(cx).in_call() {
        restart(&state, cx);
        return;
    }
    state.update(cx, |state, cx| state.hang_up_all(cx));
    let started = Instant::now();
    cx.spawn(async move |cx| {
        loop {
            let waiting = cx.update(|cx| {
                let state = state.read(cx);
                state.in_call() || state.call_reports_awaiting_diagnostics()
            });
            if !waiting || started.elapsed() >= HANG_UP_WAIT {
                break;
            }
            cx.background_executor().timer(HANG_UP_POLL).await;
        }
        cx.update(|cx| restart(&state, cx));
    })
    .detach();
}

fn restart(state: &Entity<AppState>, cx: &mut App) {
    let result = marker_path(&state.read(cx).account)
        .ok_or_else(|| std::io::Error::other("no data folder"))
        .and_then(|marker| {
            request_sign_out(&marker, || {
                std::process::Command::new(std::env::current_exe()?)
                    .args(app_base::start_flags::current_restart_arguments())
                    .env(
                        app_base::updater::RELAUNCH_ENV,
                        std::process::id().to_string(),
                    )
                    .spawn()
                    .map(|_| ())
            })
        });
    match result {
        Ok(()) => cx.quit(),
        Err(error) => {
            app_base::diagnostics::record(format!("sign-out: restart failed: {error}"));
            let text = tr("notice.generic_detail").replace("%{detail}", &error.to_string());
            state.update(cx, |state, cx| state.raise_notice(text, None, cx));
        }
    }
}

/// Success means the current process must exit. On Windows the next launch
/// completes a confirmed sign-out even when the automatic restart cannot run.
fn request_sign_out(
    marker: &Path,
    relaunch: impl FnOnce() -> std::io::Result<()>,
) -> std::io::Result<()> {
    if let Some(parent) = marker.parent() {
        std::fs::create_dir_all(parent)?;
    }
    #[cfg(windows)]
    {
        // Do not truncate a pre-existing marker or follow a link.
        match std::fs::File::create_new(marker) {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                if !std::fs::symlink_metadata(marker)?.is_file() {
                    return Err(std::io::Error::other("invalid sign-out marker"));
                }
            }
            Err(error) => return Err(error),
        }
        if relaunch().is_err() {
            app_base::diagnostics::record("sign-out: cleanup deferred to next launch");
        }
        Ok(())
    }
    #[cfg(not(windows))]
    {
        std::fs::write(marker, b"")?;
        relaunch().inspect_err(|_| {
            let _ = std::fs::remove_file(marker);
        })
    }
}

fn marker_path(account: &Account) -> Option<PathBuf> {
    account
        .data_local_dir()
        .map(|folder| folder.join(MARKER_FILE))
}

/// Never open a partially signed-out lab account. Keep the marker until every step succeeds.
#[cfg(windows)]
pub fn finish_pending(account: &Account) -> Option<&'static str> {
    let Some(marker) = marker_path(account) else {
        crate::managed_windows::stop("The lab profile folder is unavailable.");
    };
    let result = crate::managed_windows::finish_pending(&marker, |root| {
        if remove_account(account, root).is_empty() {
            Ok(())
        } else {
            Err(std::io::Error::other("profile cleanup incomplete"))
        }
    });
    if result.is_err() {
        app_base::diagnostics::record("sign-out: profile cleanup incomplete, startup blocked");
        crate::managed_windows::stop(
            "Sign-out could not finish. Close any other Rusty Teams Lab windows and retry. If this continues, contact support. The previous profile will stay blocked.",
        );
    }
    None
}

/// Runs at start, before the store, the orgs and the sign-in browser open: after a sign-out,
/// removes the session and the account's files of both contexts. Linux and macOS find their
/// sign-in browser profiles themselves.
///
/// When something cannot be removed the marker stays, so the next start tries again (up to
/// [`MAX_ATTEMPTS`] starts). Returns the text key of the notice the window shows then.
#[cfg(not(windows))]
pub fn finish_pending(account: &Account) -> Option<&'static str> {
    let marker = marker_path(account).filter(|marker| marker.exists())?;
    let data_dir = marker.parent()?;
    let attempt = attempts(&std::fs::read_to_string(&marker).unwrap_or_default()) + 1;
    app_base::diagnostics::record(format!("sign-out: finishing, attempt {attempt}"));
    let failed = remove_account(account, data_dir);
    if failed.is_empty() {
        let _ = std::fs::remove_file(&marker);
        app_base::diagnostics::record("sign-out: account removed from this device");
        return None;
    }
    let failed = failed.join("; ");
    if attempt < MAX_ATTEMPTS && std::fs::write(&marker, attempt.to_string()).is_ok() {
        app_base::diagnostics::record(format!("sign-out: tries again on the next start: {failed}"));
        return Some("sign_out.incomplete");
    }
    let _ = std::fs::remove_file(&marker);
    app_base::diagnostics::record(format!("sign-out: given up: {failed}"));
    Some("sign_out.given_up")
}

#[cfg(any(not(windows), test))]
fn attempts(marker_text: &str) -> u32 {
    marker_text.trim().parse().unwrap_or(0)
}

/// Removes the session and the account's files of both contexts. Returns what could not be
/// removed.
fn remove_account(account: &Account, data_dir: &Path) -> Vec<String> {
    #[cfg(windows)]
    let _ = account;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    {
        let running = stop_sign_in_browsers(account);
        if !running.is_empty() {
            // A running browser keeps the old session and signs the app back in, so removing
            // the caches now would only lose them again: leave everything for the next start.
            return running
                .into_iter()
                .map(|error| format!("sign-in browser still running: {error}"))
                .collect();
        }
    }
    // The Windows lab never links external calendars or opens on-disk account databases.
    #[cfg(not(windows))]
    match account_paths(data_dir) {
        Ok(paths) => remove_calendar_credentials(&paths),
        Err(error) => return vec![error.to_string()],
    }
    // Listed after the caches were read: opening one may have left its journal files.
    let mut targets = match account_paths(data_dir) {
        Ok(paths) => paths,
        Err(error) => return vec![error.to_string()],
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    targets.extend(browser_profiles(account));
    #[cfg(windows)]
    targets.extend(WEBVIEW_FOLDERS.map(|name| data_dir.join(name)));
    remove_all(&targets, Instant::now() + REMOVE_WAIT)
        .into_iter()
        .map(|(path, error)| format!("{}: {error}", path.display()))
        .collect()
}

/// The account's files and folders in the data folder. Logs, crash reports and caches that
/// are not the account's (sounds, backgrounds) stay.
fn account_paths(data_dir: &Path) -> std::io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(data_dir)? {
        let entry = entry?;
        if entry.file_name().to_str().is_some_and(is_account_entry) {
            paths.push(entry.path());
        }
    }
    paths.sort();
    Ok(paths)
}

fn is_account_entry(name: &str) -> bool {
    #[cfg(windows)]
    if name == store::DRAFT_FOLDER {
        return true;
    }
    ACCOUNT_ENTRIES.contains(&name) || cache_suffix(name).is_some()
}

/// For an org cache file, what follows `.sqlite3`: empty for the database itself.
fn cache_suffix(name: &str) -> Option<&str> {
    let rest = name.strip_prefix(CACHE_PREFIX)?;
    let index = rest.find(CACHE_EXTENSION)?;
    let (org, suffix) = (&rest[..index], &rest[index + CACHE_EXTENSION.len()..]);
    ((org.is_empty() || org.starts_with('-'))
        && matches!(suffix, "" | "-wal" | "-shm" | "-journal"))
    .then_some(suffix)
}

/// Calendar credentials sit in the OS keyring, outside the files, for every org.
#[cfg(not(windows))]
fn remove_calendar_credentials(targets: &[PathBuf]) {
    let accounts: Vec<store::CalendarAccounts> = targets
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .and_then(cache_suffix)
                == Some("")
        })
        .filter_map(|path| store::Store::open(path).ok())
        .filter_map(|store| store.meta(store::CALENDAR_ACCOUNTS_KEY).ok().flatten())
        .filter_map(|json| store::CalendarAccounts::from_json(&json).ok())
        .collect();
    if accounts.is_empty() {
        return;
    }
    let (sender, receiver) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for accounts in accounts {
            for account in accounts.caldav_accounts {
                if let Err(error) = crate::caldav_credentials::delete_password(&account.id) {
                    app_base::diagnostics::record(format!(
                        "sign-out: CalDAV password not removed: {error}"
                    ));
                }
            }
            for account in accounts.google_accounts {
                if let Err(error) = store::delete_google_refresh_token(&account.id) {
                    app_base::diagnostics::record(format!(
                        "sign-out: Google refresh token not removed: {error}"
                    ));
                }
            }
        }
        let _ = sender.send(());
    });
    if receiver.recv_timeout(KEYRING_WAIT).is_err() {
        app_base::diagnostics::record("sign-out: the keyring did not answer, passwords may stay");
    }
}

/// The managed sign-in browser profiles of both contexts (Chromium and Firefox), their mode
/// files and the MCAS marker of the old tenant. A Flatpak browser's profiles are in its own
/// data folder unless the app runs as a Flatpak too; every known one is cleared, since the user
/// may have switched browsers.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn browser_profiles(account: &Account) -> Vec<PathBuf> {
    let Some(config) = crate::linux_browser::account_browser_config(
        account,
        app_base::account_context::TeamsContext::Work,
    ) else {
        return Vec::new();
    };
    let Some(parent) = config.mode_file.parent() else {
        return Vec::new();
    };
    let flatpak_folders = directories::BaseDirs::new()
        .map(|base| browser::flatpak_profile_folders(base.home_dir()))
        .unwrap_or_default();
    profile_paths(account, parent, &flatpak_folders)
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn profile_paths(account: &Account, parent: &Path, flatpak_folders: &[PathBuf]) -> Vec<PathBuf> {
    use app_base::account_context::TeamsContext;
    [
        TeamsContext::Work.chrome_profile_name(),
        TeamsContext::Work.firefox_profile_name(),
        TeamsContext::Personal.chrome_profile_name(),
        TeamsContext::Personal.firefox_profile_name(),
    ]
    .into_iter()
    .map(|name| account.scoped(name).into_owned())
    .flat_map(|name| {
        let mut paths = vec![
            parent.join(&name),
            parent.join(format!("{name}.mode")),
            parent.join(format!("{name}.mcas")),
        ];
        paths.extend(flatpak_folders.iter().map(|folder| folder.join(&name)));
        paths
    })
    .collect()
}

/// The previous process stops its browser when it quits. A browser still running on the
/// profile would keep the old session in memory and write it back, so it is stopped first,
/// and killed when it does not close.
#[cfg(any(target_os = "linux", target_os = "macos"))]
fn stop_sign_in_browsers(account: &Account) -> Vec<String> {
    use app_base::account_context::TeamsContext;
    let mut errors = Vec::new();
    for context in [TeamsContext::Work, TeamsContext::Personal] {
        let Some(config) = crate::linux_browser::account_browser_config(account, context) else {
            continue;
        };
        let launcher = std::sync::Arc::new(browser::SystemLauncher::new(config.clone()));
        let timeouts = browser::Timeouts {
            stop: BROWSER_CLOSE_WAIT,
            ..browser::Timeouts::default()
        };
        let browser = browser::Browser::with_launcher(config, launcher, timeouts);
        let result = app_base::runtime::handle().block_on(async move {
            match tokio::time::timeout(BROWSER_STOP_WAIT, browser.stop_or_kill()).await {
                Ok(result) => result.map_err(|error| error.to_string()),
                Err(_) => Err("timed out".to_owned()),
            }
        });
        if let Err(error) = result {
            errors.push(error);
        }
    }
    errors
}

/// Removes every path, retrying the ones that fail until `deadline`. Returns what is left.
fn remove_all(targets: &[PathBuf], deadline: Instant) -> Vec<(PathBuf, std::io::Error)> {
    let mut remaining: Vec<PathBuf> = targets.to_vec();
    loop {
        let failed: Vec<(PathBuf, std::io::Error)> = remaining
            .into_iter()
            .filter_map(|path| remove(&path).err().map(|error| (path, error)))
            .collect();
        if failed.is_empty() || Instant::now() >= deadline {
            return failed;
        }
        std::thread::sleep(REMOVE_POLL);
        remaining = failed.into_iter().map(|(path, _)| path).collect();
    }
}

fn remove(path: &Path) -> std::io::Result<()> {
    let result = match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => std::fs::remove_dir_all(path),
        Ok(_) => std::fs::remove_file(path),
        Err(error) => Err(error),
    };
    match result {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        other => other,
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    use std::time::Instant;

    #[cfg(unix)]
    use super::remove_all;
    use super::{account_paths, attempts, custom_session, is_account_entry, remove};

    #[test]
    fn counts_the_starts_that_tried() {
        assert_eq!(attempts(""), 0);
        assert_eq!(attempts("2\n"), 2);
        assert_eq!(attempts("junk"), 0);
    }

    #[test]
    fn every_org_cache_and_its_journal_belong_to_the_account() {
        for name in [
            "cache.sqlite3",
            "cache.sqlite3-wal",
            "cache.sqlite3-shm",
            "cache-aaaa-01.sqlite3",
            "cache-aaaa-01.sqlite3-wal",
            "cache-personal.sqlite3",
            "cache-personal.sqlite3-shm",
            "cache-personal-work.sqlite3",
            "orgs.json",
            "account-context.json",
            "images",
            "images-personal",
            "banners",
            "opened-pictures",
        ] {
            assert!(is_account_entry(name), "{name}");
        }
    }

    #[test]
    fn logs_and_shared_caches_stay() {
        for name in [
            "diagnostics.log",
            "crash.log",
            "native-dumps",
            "call-reports",
            "backgrounds",
            "agent-mcp",
            "cachex.sqlite3",
            "cache.sqlite3.bak",
            "sign-out-pending",
            "cache.opened-pictures",
        ] {
            assert!(!is_account_entry(name), "{name}");
        }
    }

    #[test]
    fn lists_only_the_account_entries_of_the_folder() {
        let root = tempfile::tempdir().unwrap();
        for file in ["cache.sqlite3", "cache.sqlite3-wal", "diagnostics.log"] {
            std::fs::write(root.path().join(file), b"x").unwrap();
        }
        std::fs::create_dir(root.path().join("images")).unwrap();
        let names: Vec<String> = account_paths(root.path())
            .unwrap()
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, ["cache.sqlite3", "cache.sqlite3-wal", "images"]);
    }

    #[test]
    fn a_failed_listing_is_not_an_empty_profile() {
        let root = tempfile::tempdir().unwrap();
        assert!(account_paths(&root.path().join("missing")).is_err());
    }

    #[test]
    fn a_custom_cache_or_session_cannot_sign_out() {
        let arguments = |values: &[&str]| -> Vec<String> {
            values.iter().map(|value| (*value).to_owned()).collect()
        };
        assert!(custom_session(arguments(&[
            "teams",
            "--database",
            "/tmp/x"
        ])));
        assert!(custom_session(arguments(&["teams", "--endpoint", "x"])));
        assert!(!custom_session(arguments(&["teams", "--channels-tab"])));
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn both_contexts_go_with_their_browser_profiles_and_mode_and_tenant_files() {
        let names: Vec<String> = super::profile_paths(
            &store::account::Account::default(),
            std::path::Path::new("/data"),
            &[],
        )
        .iter()
        .map(|path| path.display().to_string())
        .collect();
        let mut expected = Vec::new();
        for name in [
            "rusty-teams-chrome",
            "rusty-teams-firefox",
            "rusty-teams-chrome-personal",
            "rusty-teams-firefox-personal",
        ] {
            expected.extend([
                format!("/data/{name}"),
                format!("/data/{name}.mode"),
                format!("/data/{name}.mcas"),
            ]);
        }
        assert_eq!(names, expected);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    #[test]
    fn flatpak_browser_profiles_go_too() {
        let folders = browser::flatpak_profile_folders(std::path::Path::new("/home/joe"));
        let paths = super::profile_paths(
            &store::account::Account::default(),
            std::path::Path::new("/data"),
            &folders,
        );
        for profile in [
            "/home/joe/.var/app/org.chromium.Chromium/data/rusty-teams-chrome",
            "/home/joe/.var/app/org.mozilla.firefox/data/rusty-teams-firefox",
            "/home/joe/.var/app/org.mozilla.firefox/data/rusty-teams-firefox-personal",
        ] {
            assert!(
                paths.contains(&std::path::PathBuf::from(profile)),
                "{profile} is not removed"
            );
        }
        assert!(
            !paths
                .iter()
                .any(|path| path.starts_with("/home/joe/.var") && path.extension().is_some()),
            "mode and MCAS files stay next to the host profiles"
        );
    }

    #[test]
    fn removes_folders_and_files_and_ignores_missing_ones() {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("profile");
        std::fs::create_dir_all(folder.join("Default")).unwrap();
        std::fs::write(folder.join("Default/Cookies"), b"x").unwrap();
        let file = root.path().join("orgs.json");
        std::fs::write(&file, b"{}").unwrap();
        remove(&folder).unwrap();
        remove(&file).unwrap();
        remove(&root.path().join("missing")).unwrap();
        assert!(!folder.exists() && !file.exists());
    }

    #[cfg(windows)]
    #[test]
    fn failed_relaunch_still_cleans_both_contexts_on_next_start() {
        use std::fs;
        let root = tempfile::tempdir().unwrap();
        let marker = root.path().join(super::MARKER_FILE);
        let keep = root.path().join("unrelated");
        fs::write(&keep, b"keep").unwrap();
        for name in [
            "WebView2",
            "WebView2-personal",
            "protected-drafts",
            "images",
            "images-personal",
            "banners",
        ] {
            let folder = root.path().join(name);
            fs::create_dir(&folder).unwrap();
            fs::write(folder.join("fixture"), b"synthetic").unwrap();
        }
        for name in [
            "cache.sqlite3",
            "cache-guest.sqlite3-wal",
            "orgs.json",
            "account-context.json",
        ] {
            fs::write(root.path().join(name), b"synthetic").unwrap();
        }
        super::request_sign_out(&marker, || Err(std::io::ErrorKind::PermissionDenied.into()))
            .unwrap();
        assert!(marker.is_file());
        crate::managed_windows::finish_pending(&marker, |folder| {
            let errors = super::remove_account(&store::account::Account::default(), folder);
            assert!(errors.is_empty());
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 1);
        assert_eq!(fs::read(keep).unwrap(), b"keep");
    }

    #[cfg(windows)]
    #[test]
    fn invalid_pending_marker_never_attempts_relaunch() {
        let root = tempfile::tempdir().unwrap();
        let marker = root.path().join(super::MARKER_FILE);
        std::fs::create_dir(&marker).unwrap();
        assert!(super::request_sign_out(&marker, || panic!("unexpected relaunch")).is_err());
        assert!(marker.is_dir());
    }

    #[cfg(windows)]
    #[test]
    fn sign_out_removes_protected_drafts_across_identities() {
        let root = tempfile::tempdir().unwrap();
        let drafts = root.path().join(store::DRAFT_FOLDER);
        std::fs::create_dir(&drafts).unwrap();
        for file in ["home", "guest", "personal"] {
            std::fs::write(drafts.join(file), b"fixture").unwrap();
        }
        let targets = super::account_paths(root.path()).unwrap();
        assert!(remove_all(&targets, Instant::now()).is_empty());
        assert!(!drafts.exists());
    }

    #[cfg(windows)]
    #[test]
    fn locked_profile_blocks_reuse_until_a_clean_retry() {
        use std::os::windows::fs::OpenOptionsExt;
        let root = tempfile::tempdir().unwrap();
        let marker = root.path().join(super::MARKER_FILE);
        std::fs::write(&marker, b"").unwrap();
        let profile = root.path().join(super::WEBVIEW_FOLDERS[0]);
        std::fs::create_dir(&profile).unwrap();
        let locked = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(profile.join("fixture"))
            .unwrap();
        let retry = || {
            crate::managed_windows::finish_pending(&marker, |_| {
                if remove_all(std::slice::from_ref(&profile), Instant::now()).is_empty() {
                    Ok(())
                } else {
                    Err(std::io::ErrorKind::PermissionDenied.into())
                }
            })
        };
        assert!(retry().is_err());
        assert!(marker.exists());
        drop(locked);
        retry().unwrap();
        assert!(!marker.exists());
        assert!(!profile.exists());
    }

    #[cfg(unix)]
    #[test]
    fn reports_what_could_not_be_removed() {
        use std::os::unix::fs::PermissionsExt as _;
        let root = tempfile::tempdir().unwrap();
        let locked = root.path().join("locked");
        std::fs::create_dir(&locked).unwrap();
        let inside = locked.join("cache.sqlite3");
        std::fs::write(&inside, b"x").unwrap();
        let free = root.path().join("orgs.json");
        std::fs::write(&free, b"{}").unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o500)).unwrap();
        let left = remove_all(&[inside.clone(), free.clone()], Instant::now());
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o700)).unwrap();
        assert!(!free.exists());
        let left: Vec<_> = left.into_iter().map(|(path, _)| path).collect();
        assert_eq!(left, [inside]);
    }
}
