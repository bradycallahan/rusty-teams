---
status: proposed
date: 2026-12-15
---

# ADR 0043 — Isolate the Windows desktop lab profile

## Context

The Windows lab needs to run beside the original client without taking over an account or importing its stored data. A per-account suffix can collide with an existing named account. An optional build flag also leaves accidental persistent builds possible.

## Decision

The Windows desktop uses a separate product folder and instance name, skips legacy migration and rejects custom databases and browser endpoints. Its home and guest SQLite databases and temporary tables live in memory. Google, CalDAV and ICS connections are disabled because the lab cannot reliably match persistent third-party credentials to disposable account records. The application does not install its native dump writer.

WebView2 primary-account SSO is disabled for sign-in and inline video. The Windows session never requests an extended lifetime for the MSAL cache key. Only the explicit refusal marker can trigger the one-time reset in ADR 0034.

After a requested sign-out, the next regular startup removes the account data described in ADR 0029 before it opens the session. A failed directory listing, file cleanup or marker removal keeps startup blocked. Close competing processes and retry. Do not delete the marker to unblock a profile.

A confirmed Windows sign-out survives a failed automatic restart. The app exits and retries cleanup at the next manual start. The hosted Windows check uses a locked synthetic file, a second start and an unrelated control file. It never enters an identity.

Before opening a sign-in or embedded video controller, check the [effective WebView2 user data folder](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/user-data-folder#retrieving-the-udf-location). Decline an inherited user data folder override or an unexpected runtime path. Do not change machine policy. This checks the reported path only. It does not protect against another process running as the same user, filesystem redirection or other browser policies.

## Consequences

Users may need to sign in again. Queued messages and database settings are lost at exit. ADR 0044 adds separate protection for local drafts. Confirm synthetic messages were delivered before closing. Re-syncing full history can cost memory, CPU and network traffic.

This profile separates application folders within one user account. It is not an OS security boundary. WebView2 cookies and cache, image files, logs, reports, downloads and OS-managed storage can persist. Windows SSO preferences do not guarantee an interactive prompt. Sign-out does not revoke server sessions.

## Validation before a pilot

Use a disposable Windows VM and a standard user without a production account. Test a clean launch, a second launch, home and guest stores, account switching, sign-out with a locked test file and successful retry. Confirm the original client's profile stays unchanged. Check process, disk and network activity, reporting, Windows crash behavior, and cleanup on uninstall. Use a separate test tenant for identity policy and revocation checks. Keep production deployment on hold until those checks and a signed build review pass.
