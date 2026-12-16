"""Stage the reviewed native inputs for clean Windows CI runners."""

import argparse
import hashlib
import os
from pathlib import Path
import tempfile
import urllib.request
import zipfile

# Compare new LiveKit release metadata with independently downloaded archives before updating.
TAG = "webrtc-89d790b"
# host -> WebRTC triple, archive size, SHA-256, ort-sys rc.14 DirectML SHA-256
INPUTS = {
    "x86_64-pc-windows-msvc": (
        "win-x64-release", 114396365,
        "5c2349c960bae4f06f71c102f58552d0d09c912a142811acfcadfb7c883cbf58",
        "f99aaef23f12986abb05924c944d8433521263ad756b462df762a5a982c98405",
    ),
    "aarch64-pc-windows-msvc": (
        "win-arm64-release", 112558915,
        "b07a3a23fc7f98a7335e0f2334767fa4f0ed1c505e120c9b28ce114fb6fe12f4",
        "f71671d263ce8ce7ed0d03c70a75cc1ac0e912d2df40b94844c22e6fcb7ad87f",
    ),
}


def stage_webrtc(source, folder, triple, size, digest):
    # Hash the exact file handle that will be opened as a ZIP. Never reuse an extracted cache.
    with tempfile.TemporaryFile(dir=folder) as archive:
        sha = hashlib.sha256()
        while block := source.read(1024 * 1024):
            if archive.tell() + len(block) > size:
                raise ValueError("oversized WebRTC download")
            archive.write(block)
            sha.update(block)
        if archive.tell() != size or sha.hexdigest() != digest:
            raise ValueError("WebRTC archive failed verification")
        archive.seek(0)
        with zipfile.ZipFile(archive) as bundle:
            bundle.extractall(folder)
    path = folder / triple
    for item in ("LICENSE.md", "webrtc.ninja", "desktop_capture.ninja", "lib/webrtc.lib"):
        if not (path / item).is_file():
            raise ValueError(f"missing WebRTC input {item}")
    return path


def check_ort(folder, host):
    # ort-sys verifies its download and moves it to dfbin/<target>/<hash>.
    expected = folder / "dfbin" / host / INPUTS[host][3]
    if not (expected / "onnxruntime.lib").is_file():
        raise ValueError("expected verified DirectML distribution was not staged")


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("host", choices=INPUTS)
    parser.add_argument("--check-ort", action="store_true")
    args = parser.parse_args()
    if args.check_ort:
        check_ort(Path(os.environ["ORT_CACHE_DIR"]), args.host)
        return
    helper = Path("vendor/webrtc-sys-build/src/lib.rs").read_text(encoding="utf-8")
    if f'pub const WEBRTC_TAG: &str = "{TAG}";' not in helper:
        raise ValueError("review the WebRTC release and refresh the pins")
    if any(os.getenv(key) for key in ("ORT_LIB_PATH", "ORT_LIB_LOCATION", "LK_CUSTOM_WEBRTC")):
        raise ValueError("unexpected native library override")
    triple, size, digest, _ = INPUTS[args.host]
    folder = Path(tempfile.mkdtemp(prefix="rt-", dir=os.environ["RUNNER_TEMP"])).resolve()
    url = f"https://github.com/livekit/rust-sdks/releases/download/{TAG}/webrtc-{triple}.zip"
    with urllib.request.urlopen(url, timeout=120) as stream:
        webrtc = stage_webrtc(stream, folder, triple, size, digest)
    # An empty, per-run directory forces the locked helper down its verified download path.
    ort = folder / "ort"
    ort.mkdir()
    with open(os.environ["GITHUB_ENV"], "a", encoding="utf-8") as output:
        print(f"LK_CUSTOM_WEBRTC={webrtc.as_posix()}", file=output)
        print(f"ORT_CACHE_DIR={ort.as_posix()}", file=output)
    print(f"Staged {triple} from {TAG} with SHA-256 {digest}")


if __name__ == "__main__":
    main()
