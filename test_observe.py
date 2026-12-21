"""Offline fixture tests. No network access or real app launch."""
import json
from pathlib import Path
import tempfile
import unittest

import lab


def snapshot(*connections):
    return dict(roots=1, udp=2, tcp=[
        dict(role=role, port=port, address=address, state="Established")
        for role, address, port in connections
    ])


def complete_rows():
    rows = []
    for phase, _ in lab.STAGES:
        row = lab.stage_row(phase)
        row.update(samples=4, operator="confirmed")
        if phase == "sign_in":
            row["observed_profile"] = ["WebView2"]
        rows.append(row)
    return rows


class Observation(unittest.TestCase):
    def test_builder_checks_powershell_before_fetch(self):
        from unittest.mock import patch
        with patch.object(lab, "run", return_value="") as run:
            with self.assertRaisesRegex(ValueError, "PowerShell 7.2"):
                lab.check_builder(lab.BASE, {})
            self.assertEqual(run.call_args.args[0], "pwsh")
            run.return_value = "ready"
            lab.check_builder(lab.BASE, {})

    def test_builder_rejects_unverified_signout_script(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp, patch.object(lab, "run") as run:
            folder = Path(tmp)
            (folder / "Test-SignOut.ps1").write_text("changed fixture")
            with self.assertRaisesRegex(ValueError, "Test-SignOut"):
                lab.check_builder(folder, {})
            run.assert_not_called()

    def test_rust_test_totals_ignore_individual_lines(self):
        from unittest.mock import patch
        with patch("builtins.print"):
            self.assertEqual(lab.count_results([
                "test something ... ok",
                "test result: ok. 120 passed; 0 failed; 3 ignored; 0 measured;",
                "test result: FAILED. 4 passed; 1 failed; 0 ignored; 0 measured;"
            ]), dict(passed=124, failed=1, ignored=3))

    def test_build_requires_complete_success(self):
        from unittest.mock import patch
        valid = ["test result: ok. 10 passed; 0 failed; 2 ignored;"]
        for lines, code in [(valid, 1), ([], 0), (["test result: FAILED. 1 passed; 1 failed; 0 ignored;"], 0)]:
            with patch("builtins.print"), patch.object(lab.subprocess, "Popen") as popen:
                proc = popen.return_value.__enter__.return_value
                proc.stdout = iter(lines)
                proc.wait.return_value = code
                with self.assertRaises(ValueError):
                    lab.locked_tests(Path("."), {}, "config")

    def test_redacts_remote_hosts(self):
        row = lab.stage_row("chat")
        sample = snapshot(("app", "203.0.113.4", 443), ("child", "2001:db8::4", 8008),
                          ("app", "::ffff:127.0.0.1", 5678), ("child", "::", 0))
        lab.record_sample(row, sample, None, "chat")
        self.assertEqual(row["tcp_observations"],
                         dict(app_443=1, child_other=1, app_loopback=1, child_listening=1))
        for private in ("203.0.113.4", "2001:db8", "5678", "8008"):
            self.assertNotIn(private, json.dumps(row))

    def test_private_peers_only_when_requested(self):
        row, peers = lab.stage_row("chat"), set()
        sample = snapshot(("child", "203.0.113.4", 8443), ("app", "::1", 1111))
        for _ in range(2):
            lab.record_sample(row, sample, peers, "chat")
        self.assertEqual(peers, {("chat", "child", "203.0.113.4", 8443)})
        self.assertEqual(row["udp_peak"], 2)
        self.assertEqual(row["tcp_observations"]["child_other"], 2)

    def test_no_tcp_connections(self):
        row = lab.stage_row("cold_start")
        lab.record_sample(row, snapshot(), None, "cold_start")
        self.assertEqual(row["tcp_observations"], {})
        self.assertEqual(row["samples"], 1)

    def test_ambiguous_process_does_not_contribute(self):
        row, private = lab.stage_row("meeting"), set()
        for roots in (0, 2):
            lab.record_sample(row, snapshot(("app", "203.0.113.4", 443)) | dict(roots=roots),
                              private, "meeting")
        self.assertEqual(row["ambiguous"], 2)
        self.assertEqual(private, set())
        self.assertEqual(row["udp_peak"], 0)

    def test_invalid_samples(self):
        for sample in (None, {}, dict(roots=1, tcp=[None], udp=1), snapshot() | dict(roots=True),
                       snapshot(("invalid", "::1", 443)), snapshot(("app", "bad address", 443)),
                       snapshot(("child", "::1", -1))):
            with self.assertRaises(ValueError):
                lab.record_sample(lab.stage_row("chat"), sample, None, "chat")

    def test_profile_names_only(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp)
            for name in ("cache-private-org.sqlite3-shm", "diagnostics.log.2", "notes-private", "orgs.json"):
                (path / name).write_text("private")
            for folder in ("WebView2-personal", "protected-drafts", "support-bundles", "images", "OPENED-PICTURES"):
                (path / folder).mkdir()
            self.assertEqual(set(lab.profile_state(path)), {
                "chat-database", "logs", "orgs.json", "WebView2-personal", "protected-drafts",
                "reports", "images", "opened-pictures"
            })
            self.assertEqual(lab.profile_state(path / "absent"), [])

    def test_signout_is_bound_to_demo_and_commit(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp:
            report = Path(tmp) / "demo.json"
            report.write_text("fixture")
            expected = "OFFLINE_SIGNOUT=locked-blocked,retry-clean,unrelated-preserved,no-login-entered"
            with patch.object(lab, "run", return_value=expected) as call:
                lab.check_signout("ab"*32, report, {})
                self.assertIn("-DisposableVM", call.call_args.args)
                with self.assertRaises(FileExistsError):
                    lab.check_signout("ab"*32, report, {})
            receipt = json.loads(report.with_suffix(".signout.json").read_bytes())
            self.assertEqual(receipt["demoReportSHA256"], lab.digest(report))
            self.assertEqual(receipt["commit"], lab.REV)
            self.assertEqual(receipt["tree"], lab.TREE)
            self.assertFalse(receipt["authenticated"])
            self.assertFalse(receipt["deploymentApproved"])

    def test_partial_signout_does_not_produce_a_receipt(self):
        from unittest.mock import patch
        with tempfile.TemporaryDirectory() as tmp:
            report = Path(tmp) / "demo.json"
            report.write_text("fixture")
            for line in ("", "OFFLINE_SIGNOUT=locked-blocked", "unexpected"):
                with patch.object(lab, "run", return_value=line), self.assertRaises(ValueError):
                    lab.check_signout("ab"*32, report, {})
            self.assertFalse(report.with_suffix(".signout.json").exists())

    def test_picture_cleanup(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            folder = root / "opened-pictures"
            folder.mkdir()
            private = folder / "synthetic-test-image.png"
            private.touch()
            rows = complete_rows()
            rows[-1]["observed_profile"] = lab.profile_state(root)
            self.assertEqual(rows[-1]["observed_profile"], ["opened-pictures"])
            self.assertEqual(lab.disposition(rows), "RESIDUE_REVIEW")
            private.unlink()
            folder.rmdir()
            rows[-1]["observed_profile"] = lab.profile_state(root)
            self.assertEqual(lab.disposition(rows), "MANUAL_REVIEW_REQUIRED")

    def test_unobserved_and_incomplete_are_not_clean(self):
        self.assertEqual(lab.disposition([]), "INCOMPLETE")
        rows = complete_rows()
        rows[1]["observed_profile"] = []
        self.assertEqual(lab.disposition(rows), "PROFILE_NOT_OBSERVED")
        rows[2]["operator"] = "skipped"
        self.assertEqual(lab.disposition(rows), "INCOMPLETE")
        rows = complete_rows()
        rows[-1]["ambiguous"] = 3
        self.assertEqual(lab.disposition(rows), "INCOMPLETE")

    def test_residue_takes_priority_over_review(self):
        for flag in lab.TRACKED:
            rows = complete_rows()
            rows[-1]["observed_profile"] = [flag]
            self.assertEqual(lab.disposition(rows), "RESIDUE_REVIEW")
        rows = complete_rows()
        rows[2]["seen_during_stage"] = ["chat-database"]
        self.assertEqual(lab.disposition(rows), "RESIDUE_REVIEW")

    def test_never_approves_a_deployment(self):
        self.assertEqual(lab.disposition(complete_rows()), "MANUAL_REVIEW_REQUIRED")


    def guided(self, base, keys, private):
        from unittest.mock import patch, Mock
        from contextlib import ExitStack, redirect_stdout
        from io import StringIO
        import sys
        folder = base / "Guest"
        folder.mkdir()
        (folder / "teams.exe").write_bytes(b"synthetic fixture")
        digest = lab.digest(folder / "teams.exe")
        seen = []
        keyboard = Mock()
        keyboard.kbhit.side_effect = [False, True] * len(keys)
        keyboard.getwch.side_effect = list(keys)

        def fake_ps(code):
            if code == lab.PREFLIGHT:
                return str(base)
            self.assertEqual(code, lab.SAMPLER)
            seen.append(True)
            return json.dumps(snapshot(("child", "192.0.2.1", 443)))

        def profile(path):
            self.assertEqual(path.name, "data")
            self.assertTrue(path.parent.name.startswith("RustyTeamsLab-test-"))
            return ["WebView2"] if 3 <= len(seen) <= 8 else []

        with ExitStack() as ctx:
            ctx.enter_context(patch.dict(sys.modules, {"msvcrt": keyboard}))
            ctx.enter_context(patch.object(lab, "BASE", folder))
            ctx.enter_context(patch.object(lab, "verify_guest"))
            ctx.enter_context(patch.object(lab, "powershell", side_effect=fake_ps))
            ctx.enter_context(patch.object(lab, "profile_state", side_effect=profile))
            ctx.enter_context(patch("builtins.input", return_value="TEST"))
            ctx.enter_context(patch("time.sleep"))
            ctx.enter_context(patch.dict(lab.os.environ, {}, clear=True))
            launch = ctx.enter_context(patch.object(lab.subprocess, "Popen"))
            ctx.enter_context(redirect_stdout(StringIO()))
            lab.observe_interactive(digest, private)
            launch.assert_called_once()
            self.assertEqual(launch.call_args.args[0][1], "--account")
        output, = base.glob("observation-*")
        text = (output / "summary.json").read_text(encoding="utf-8")
        self.assertNotIn("192.0.2.1", text)
        self.assertNotIn(str(base), text)
        data = json.loads(text)
        self.assertFalse(data["authenticationVerified"])
        self.assertFalse(data["deploymentApproved"])
        private_file = output / "PRIVATE-peers.json"
        self.assertEqual(private_file.exists(), private)
        if private:
            self.assertIn("192.0.2.1", private_file.read_text())
        return data

    def test_guided_run_with_simulated_inputs(self):
        with tempfile.TemporaryDirectory() as tmp:
            data = self.guided(Path(tmp), "ccccc", True)
            self.assertEqual(data["status"], "MANUAL_REVIEW_REQUIRED")
            self.assertEqual(len(data["stages"]), 5)

    def test_skip_and_abort_cannot_approve(self):
        for keys in ("ccscc", "q"):
            with tempfile.TemporaryDirectory() as tmp:
                data = self.guided(Path(tmp), keys, False)
                self.assertEqual(data["status"], "INCOMPLETE")


if __name__ == "__main__":
    unittest.main()
