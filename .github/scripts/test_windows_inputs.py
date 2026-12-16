import hashlib
import io
from pathlib import Path
import tempfile
import unittest
import zipfile

from windows_inputs import INPUTS, check_ort, stage_webrtc


class WindowsInputs(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        data = io.BytesIO()
        with zipfile.ZipFile(data, "w") as bundle:
            for name in ("LICENSE.md", "webrtc.ninja", "desktop_capture.ninja", "lib/webrtc.lib"):
                bundle.writestr("sample/" + name, b"fixture")
        self.data = data.getvalue()
        self.digest = hashlib.sha256(self.data).hexdigest()

    def stage(self, data, digest):
        return stage_webrtc(io.BytesIO(data), self.root, "sample", len(self.data), digest)

    def test_good_archive(self):
        self.assertEqual(self.stage(self.data, self.digest), self.root / "sample")

    def test_bad_download_never_extracts(self):
        for data in (self.data[:-1], self.data + b"x", self.data[:-1] + b"x"):
            with self.assertRaises(ValueError):
                self.stage(data, self.digest)
            self.assertEqual(list(self.root.iterdir()), [])

    def test_unreviewed_digest_never_extracts(self):
        with self.assertRaises(ValueError):
            self.stage(self.data, "0" * 64)
        self.assertEqual(list(self.root.iterdir()), [])

    def test_ort_distribution_is_target_specific(self):
        x64, arm64 = INPUTS
        destination = self.root / "dfbin" / x64 / INPUTS[x64][3]
        destination.mkdir(parents=True)
        with self.assertRaises(ValueError):
            check_ort(self.root, x64)
        (destination / "onnxruntime.lib").write_bytes(b"fixture")
        check_ort(self.root, x64)
        with self.assertRaises(ValueError):
            check_ort(self.root, arm64)
