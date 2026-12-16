import json
import unittest

from lab_evidence import validate


class LabEvidence(unittest.TestCase):
    def setUp(self):
        self.digest = "AB" * 32
        self.report = dict(
            schema=1, utc="2026-12-16T01:02:03.0000000Z", status="DEMO_PASS",
            sha256=self.digest, signature="NotSigned", authenticated=False,
            deploymentApproved=False, profiles=[
                dict(mode=mode, snapshots=12, tcp=0, udp=0, window=True, alive=True, blockedFiles=0)
                for mode in ("--demo", "--demo-personal")
            ]
        )

    def reject(self, **changes):
        with self.assertRaises(ValueError):
            validate(json.dumps(self.report | changes), self.digest)

    def test_accepts_complete_demo(self):
        self.assertEqual(validate(json.dumps(self.report), self.digest.lower()), self.report)

    def test_rejects_missing_or_unreviewed_data(self):
        for key in self.report:
            partial = self.report.copy()
            del partial[key]
            with self.assertRaises(ValueError):
                validate(json.dumps(partial), self.digest)
        self.reject(endpoint="private")
        with self.assertRaises(ValueError):
            validate('{"schema":2,' + json.dumps(self.report)[1:], self.digest)

    def test_rejects_bad_header(self):
        for key, wrong in dict(schema=True, utc="2026-02-30T01:02:03.0000000Z",
                               sha256="C" * 64, status="INCOMPLETE", signature="Valid",
                               authenticated=0, deploymentApproved=True).items():
            self.reject(**{key: wrong})

    def test_rejects_wrong_profiles(self):
        rows = self.report["profiles"]
        for wrong in (None, [], rows[:1], rows[::-1], rows + rows, [rows[0]] * 2):
            self.reject(profiles=wrong)

    def test_rejects_incomplete_samples_or_extra_fields_in_either_profile(self):
        for i in range(2):
            for change in (dict(tcp=1), dict(udp=1), dict(blockedFiles=1), dict(window=False),
                           dict(alive=False), dict(snapshots=11), dict(tcp=False), dict(window=1),
                           dict(udp=0.0), dict(path="private")):
                rows = self.report["profiles"].copy()
                rows[i] = rows[i] | change
                self.reject(profiles=rows)
