# Rusty Teams Windows x64 lab

Use an isolated builder and a disposable test VM with clean snapshots. This kit has separate build, offline demo and connected observation commands. It contains no Teams executable, installer or account data. Do not use a work identity or run the lab on a managed endpoint.

**Source** [bradycallahan/rusty-teams at 958d8790](https://github.com/bradycallahan/rusty-teams/tree/958d8790d835de63ec4c96918875fd1ffaa5885a) on the Windows hardening branch. The launcher verifies the full commit and Git tree before running code from the checkout. It never follows a moving branch or downloads a published Teams executable.

See [CI.md](CI.md) for evidence and limits. This kit includes the upstream changes through [4b62ce13](https://github.com/danieldaeschle/rusty-teams/commit/4b62ce13cb3340aa444d35e18567e9f2cd23fca1). This revision restricts external image paths in shared Mermaid diagrams, checks Office and mail link targets, and verifies that the Windows startup pipe belongs to the same account. Windows desktop MCP and agent startup remain disabled. The observer checks the opened-pictures folder after sign-out. Files saved outside the profile require separate review.

## 1. Connected build VM

Use a clean x64 Windows build VM with a writable D drive. Install the WebView2 Runtime, Git for Windows, Python 3.11 or later on PATH as python, PowerShell 7.2 or later, Rustup, MSVC C++ desktop tools with a Windows SDK including fxc.exe, and CMake. Use an x64 Developer PowerShell environment. Keep the path short. A cold debug build needs substantial free disk and downloads Rust dependencies and native build inputs.

Use a fresh `D:\RTKit` for this revision. Check the ZIP hash against the one supplied separately before extracting it. Run these commands in an x64 Developer PowerShell session on the builder. The outer shell can be Windows PowerShell 5.1 if `pwsh.exe` 7.2+ is on PATH. The guest steps still require PowerShell 7.2+. Skip the toolchain install if the pinned version is already installed.

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal
if ($LASTEXITCODE -ne 0) { throw 'Rust toolchain installation failed' }
python -I D:\RTKit\lab.py build
if ($LASTEXITCODE -ne 0) { throw 'Build failed. Do not transfer any output.' }
```

The launcher checks the PowerShell version and sign-out script digest before fetching the repository. It creates a new directory under `D:\RTLab` on each attempt. It stages the repository's verified native inputs and GPUI patches, adjusts only the local GPUI entry in the fresh lockfile, builds the embedded ONNX DLL, runs locked tests, and links the debug client. It runs the script self-test without launching the desktop client. The builder follows the pinned workflow but uses Python for staging instead of Git Bash. Local builds can differ from the hosted executable.

**After success**, keep the builder's printed launcher and executable SHA-256 values separately from the transfer. Keep `build.json` on the builder. It records the source, toolchain, executable hash and counts of passed, failed and ignored Rust tests. Copy only the newly generated `Guest` folder to the second VM using offline media. Use the guest command printed by the successful build. Stop on any error. Do not use output from a partial build.

## 2. Offline demo VM

Prepare PowerShell 7.2+, Python 3.11+ and the WebView2 runtime before disconnecting. Use an unjoined, disposable Windows VM with a local standard user, an interactive desktop and no saved Microsoft accounts. Disconnect all virtual NICs at the hypervisor and disable shared folders and clipboard synchronization. Copy the folder to local disk, then detach the transfer media.

Open non-elevated PowerShell 7 in the transferred Guest folder. Compare the launcher hash with the value kept separately on the builder.

```powershell
(Get-FileHash -Algorithm SHA256 -LiteralPath .\lab.py).Hash
```

If it matches, run the exact `python -I .\lab.py demo <SHA256>` command printed by the builder. Use the hash of **that build**. Do not launch teams.exe directly.

The launcher checks the transferred file set and digests, invokes the VM preflight, then runs work and personal demos in separate random profiles. Each run samples 12 times, checks for a window and a running process, and inspects selected profile files after stopping the demo. The PowerShell script rejects an unexpected signature state, active adapter, elevated session, joined machine or unrecognized VM model. Never bypass a failed preflight.

## 3. Interpret the offline result

After the combined demo report validates, a third synthetic profile tests sign-out. Leave the startup windows alone and do not enter credentials. The first launch must stop on a locked WebView2 fixture. A second launch must remove the synthetic account data after the lock is released and preserve an unrelated file. The test closes both processes. It begins with a sign-out marker, so the real account menu and server revocation still need testing.

Only a successful command ending with `Validated synthetic report` counts. Keep both the demo JSON and its matching `.signout.json` receipt beside the Guest folder, plus the builder's receipt. A demo JSON on its own can remain after a failed sign-out check. The report should show two distinct modes, 12 observations each, zero TCP, UDP and blocked files, and false for authentication and deployment approval. Revert the guest to its clean snapshot. Retest from a clean folder if necessary. No reports are uploaded automatically.

A missing window or unavailable socket inventory fails the run. A socket sample can miss a short-lived connection. The file checks cover selected logs, dumps and databases under the named product roots. They cannot establish complete disk cleanup. The JSON validator checks structure and values. It cannot establish authorship. Matching a hash does not establish who published a binary.

## 4. Optional connected VM test

Start from a fresh snapshot with WebView2, Python 3.11+ and PowerShell 7.2+. Use a standard local Windows account in an unjoined test VM, with networking enabled and no saved identities or shared folders. Use a new copy of the builder's Guest folder. Compare the launcher SHA-256 again. Run the exact observe command printed by the builder from that folder.

```powershell
$sha = Read-Host 'Enter the executable SHA-256 from the builder'
python -I .\lab.py observe $sha
```

The online test starts the unsigned app with a new named profile. It requires a disposable, authorized test identity. Never enter a password or MFA code into the console. Stop if the sign-in prompt is unexpected or a real account appears. Do not use a production student or staff account for this test.

| Stage | What to do in the app |
|---|---|
| Cold start | Wait at the email prompt without entering an identity. |
| Sign-in | Use the test identity. Check the expected identity and sync. Review MFA and policy results separately in the test tenant. |
| Chat | Use a test-only conversation. Paste a synthetic image into an unsent draft. |
| Meeting | Use only test participants. Check audio, camera and sharing a window containing synthetic data. Leave the meeting. |
| Sign-out | Use the account menu to sign out. Wait for a restart and the email prompt to reappear. Leave it at the prompt. |

After each step, focus the console and press **C** to confirm. Wait for at least two samples per stage. Press **S** to skip chat or meeting, or **Q** to stop observation. A stage times out after 15 minutes. Stopping the observer leaves the client open. Sign out if still signed in, quit the client from the tray, revoke the test session and revert the VM after reviewing results.

### Evidence and limitations

The observer saves `summary.json` in a new folder next to Guest. It counts TCP observations for the client and its children, peak UDP bindings and selected profile categories. Counts represent sightings across snapshots. They cannot determine the number of distinct connections or prove what was transmitted. A TCP connection on port 443 does not identify its owner or validate encryption. The sampler can miss short-lived connections and detached processes. The file check reads directory names at the root of the named account data folder. It does not examine file contents, exports, OS artifacts or every storage location.

For a separate, local-only list of observed remote TCP IPs and ports by stage and role, add `--local-peers` to the observe command. Keep `PRIVATE-peers.json` in the guest and review it there. It may contain sensitive network details. No traffic is decrypted. No results are sent automatically.

| Result | Interpretation |
|---|---|
| INCOMPLETE | At least one stage, sample count or operator confirmation was missing. Review the individual rows for other findings. |
| PROFILE_NOT_OBSERVED | The expected browser profile was absent at sign-in. Check the VM and profile selection. |
| RESIDUE_REVIEW | A monitored category remained after sign-out or a database, log or report appeared during testing. Review locally. |
| MANUAL_REVIEW_REQUIRED | The guided observations finished. Verify identity, traffic and behavior independently. |

The report always leaves authentication verification and deployment approval false. User confirmations cannot verify a tenant decision. Use the pilot checklist for scenarios requiring separate sessions, especially denial, restart recovery, revocation and isolation across accounts.

## Separate review before any pilot

Use the checklist only in an approved nonproduction tenant. Only the observe command starts an interactive, connected test. Never send tokens, real chat data, packet captures, raw logs, screenshots of identities or support bundles as evidence.

- [Windows lab behavior](https://github.com/bradycallahan/rusty-teams/blob/958d8790d835de63ec4c96918875fd1ffaa5885a/docs/decisions/0056-windows-lab-profile.md)
- [Windows draft retention](https://github.com/bradycallahan/rusty-teams/blob/958d8790d835de63ec4c96918875fd1ffaa5885a/docs/decisions/0057-windows-drafts.md)
- [Microsoft Entra Conditional Access sign-in review](https://learn.microsoft.com/en-us/entra/identity/conditional-access/troubleshoot-conditional-access)
- [Microsoft Authenticode overview](https://learn.microsoft.com/en-us/windows-hardware/drivers/install/authenticode)
