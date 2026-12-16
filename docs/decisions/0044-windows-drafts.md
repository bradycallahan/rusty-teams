---
status: proposed
date: 2026-12-15
---

# ADR 0044 — Protect local Windows drafts separately from chat history

## Context

ADR 0043 removed the persistent chat cache. Losing unsent text and pasted images on every restart made the Windows lab hard to use.

## Decision

Keep the desktop database in memory. After user and tenant sync, persist only composer drafts in a separate SQLite file under the account's protected-drafts folder. Use current-user [Windows DPAPI](https://learn.microsoft.com/windows/win32/api/dpapi/nf-dpapi-cryptprotectdata). Bind ciphertext to the profile path, Teams identity, tenant, conversation and field. Protect previews and pasted images too. Demo stores stay in memory.

A failed read must not erase a draft on exit. Show a warning if recovery or saving fails. Reopen the conversation after identity sync or after fixing access. Use the normal sign-out cleanup and retry marker for every identity in that profile.

## Consequences

Clearing or sending the draft normally removes it. Unsent drafts can otherwise remain until sign-out. Local file attachments still need reselecting. Queued sends and settings remain volatile. A crash can lose edits during the save delay. Restoring a draft requires the same Windows user, profile path and synced Teams identity.

The files expose size, timing and opaque identifiers. This does not protect against code running as the same Windows user, prevent rollback, or guarantee forensic erasure. There is no cloud backup. Validate with synthetic data on Windows before a pilot.
