# Windows validation for 958d8790

The GitHub Windows x64 job tested [this source commit](https://github.com/bradycallahan/rusty-teams/commit/958d8790d835de63ec4c96918875fd1ffaa5885a) and built an unsigned debug client. Use disposable VMs only. No Teams account was used.

| Check | Outcome |
|---|---|
| [Windows job](https://github.com/bradycallahan/rusty-teams/actions/runs/50835683322/job/156894416799) | 6,099 passed, 0 failed, 4 ignored |
| [Workflow tests](https://github.com/bradycallahan/rusty-teams/actions/runs/50835683322/job/156894229225) | 172 passed |
| [Dependencies](https://github.com/bradycallahan/rusty-teams/actions/runs/50835683360) | Advisories, licenses and sources passed under the repository policy |
| Work and personal demos | Each window stayed open during 12 samples with zero observed TCP connections, UDP endpoints or flagged files |
| Synthetic sign-out | Locked fixture blocked startup. Retry cleared the synthetic account data and preserved the control file. |

The hosted binary digest in [hosted-demo.json](hosted-demo.json) identifies only the CI build. Use the digest from your builder for your own VM. This kit verifies source commit `958d8790d835de63ec4c96918875fd1ffaa5885a` and Git tree `9829e3fc94c59fabde63de3f39d386cca1240db6`. The merged upstream revision is [4b62ce13](https://github.com/danieldaeschle/rusty-teams/commit/4b62ce13cb3340aa444d35e18567e9f2cd23fca1). The Rust toolchain is 1.100.1-x86_64-pc-windows-msvc.

The Windows workflow skipped Linux and macOS checks. Six obsolete advisory exceptions have been removed. The policy still excludes maintenance advisories for chrono and chrono-tz (RUSTSEC-2026-0543 and RUSTSEC-2026-0555). Demo observations can miss short-lived connections. File checks cover selected paths only. The sign-out scenario started with a synthetic marker. Authenticated sign-in, MFA policy, real sign-out, token revocation and device testing remain open.

Local checks passed for 4 simulated chat reconnection scenarios, 7 checkout and integrity tests and 18 builder and observer fixtures. The hosted build uses the repository CI scripts. The Python launcher and offline Windows guest checks have yet to run end to end in user VMs.

## Ignored tests

- test start_status_stop_on_a_separate_port_and_profile ... ignored, starts a real Chrome on port 9444 with a throwaway profile
- test camera::tests::mjpeg_1080p_decode_stays_under_fifteen_ms ... ignored, timing, run with --release --ignored
- test camera::tests::open_picks_at_least_thirty_fps_when_available ... ignored, needs a connected camera
- test effects::tests::every_effect_stays_inside_the_frame_budget_at_720p ... ignored, timing, run with --release --ignored --nocapture

Start with [README.md](README.md). See [Pilot-checklist.md](Pilot-checklist.md) before testing a disposable account.
