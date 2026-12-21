# Nonproduction test record

**Deployment remains blocked.** Keep this checklist local. Record pass, fail or blocked and an internal evidence reference for each row. Leave identifiers and raw telemetry in the approved test environment. A demo pass does not count toward the signed-in rows.

Use a separate approved Windows test VM and a synthetic test tenant with a test identity. Start with a snapshot. Use only files, contacts, meetings and chats created for this evaluation. Do not relax an existing access policy to get a pass.

| Check | Evidence required | Result |
|---|---|---|
| Build provenance | Record the source commit, build receipt, binary SHA-256 and reviewer. Verify the actual pilot candidate's trusted publisher and signature. The debug executable is unsigned. | Blocked |
| First launch | Confirm the intended test account and sign-in path. Compare the actual MFA and Conditional Access results to the test policy in Entra sign-in logs. | Untested |
| Denied access | A test identity subject to a block stays blocked. Verify the denial in Entra and that no new chat data loads. | Untested |
| Network | With approved endpoint telemetry, compare process and child destinations during idle, sign-in, sync, file transfer, call and sign-out to the reviewed allowlist. Document exceptions privately. | Untested |
| Draft isolation | Save synthetic text and a pasted image. Restart, sync and recover them. Verify absence in a second test identity, tenant and conversation. Clear and restart. | Untested |
| Files and pictures | Open an image externally and save a synthetic attachment. Check the opened-pictures folder after sign-out and confirm that another account cannot see the previous download history. Review user-saved files separately. | Untested |
| Meeting | Use only consenting test participants. Check join, two-way audio, camera, window sharing, stop sharing, adding a participant during sharing, mute and leave. | Untested |
| Reconnect | Suspend, resume and reauthenticate as required. Record recovery time and verify the expected response to test-session revocation. | Untested |
| Diagnostics | Check the default state and explicit opt-in separately. Inspect exported synthetic data locally. Check for unexpected log, report and dump files after restart. | Untested |
| Sign-out | Verify that a locked synthetic file blocks reuse, then release the lock and retry normally. Confirm protected drafts and session state are removed. Check that an unrelated upstream profile was unchanged. | Untested |
| Cleanup | Remove synthetic tenant data and meetings, revoke test sessions and revert the disposable VMs. | Untested |

Stop if the wrong identity appears, a policy outcome differs from expectations, data crosses profiles, or unexplained traffic appears. Review any signed candidate separately. A source or binary change requires reevaluating the affected checks.
