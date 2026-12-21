"""Windows x64 lab. Only observe starts an interactive, connected test."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from uuid import uuid4

REPO = "https://github.com/bradycallahan/rusty-teams.git"
REV = "958d8790d835de63ec4c96918875fd1ffaa5885a"
TREE = "9829e3fc94c59fabde63de3f39d386cca1240db6"
TRIPLE = "x86_64-pc-windows-msvc"
TOOLCHAIN = "1.100.1-" + TRIPLE
BASE = Path(__file__).resolve().parent
PINS = {
    "Test-SignOut.ps1": "abdfdf89d0c7c207557211d3a6cb2b987419e7104c6464934982acc2125648ec",
    "Test-Lab.ps1": "239214bbdb1cd64a2b047b4c949f3f389ba34b437dbd217c63a33512a1ce3663",
    "lab_evidence.py": "b2abbdfa7f7e11e865834354b59976146c25475f68d61002f3a1fe8adc46b08b",
}


def require(ok, message):
    if not ok:
        raise ValueError(message)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def run(*command, cwd, env, capture=False):
    p = subprocess.run(command, cwd=cwd, env=env, check=True,
                       stdout=subprocess.PIPE if capture else None)
    if capture:
        return p.stdout.decode("utf-8").strip()


def checkout(src, env, repo=REPO, rev=REV, tree=TREE):
    src.mkdir()

    def git(*args):
        return run("git", "-c", "core.autocrlf=false", *args, cwd=src, env=env, capture=True)

    git("init", "--quiet")
    git("fetch", "--no-tags", "--depth=1", repo, rev)
    require(git("rev-parse", "FETCH_HEAD") == rev, "Commit mismatch")
    require(git("rev-parse", "FETCH_HEAD^{tree}") == tree, "Tree mismatch")
    git("checkout", "--quiet", "--detach", "FETCH_HEAD")
    require(not git("status", "--porcelain"), "Unexpected checkout changes")


def patch_lock(lock):
    data = lock.read_text(encoding="utf-8")
    pattern = (r'(?m)^(name = "gpui-pre-windows"\nversion = "0\.3\.8"\n)'
               r'source = "registry\+https://github\.com/rust-lang/crates\.io-index"\n'
               r'checksum = "371f9bb13f97e3bea2f8b8e5e81232bb74d735153c244ae67f7400e743925b1c"\n')
    updated, count = re.subn(pattern, r"\1", data)
    require(count == 1, "Unexpected GPUI lock entry")
    lock.write_text(updated, encoding="utf-8", newline="\n")


def stage_native(src, work, env):
    helper = ".github/scripts/windows_inputs.py"
    env.update(RUNNER_TEMP=str(work), GITHUB_ENV=str(work / "native.env"))
    run(sys.executable, "-I", helper, TRIPLE, cwd=src, env=env)
    lines = (work / "native.env").read_text(encoding="utf-8").splitlines()
    native = dict(line.split("=", 1) for line in lines)
    require(len(lines) == 2 and set(native) == {"LK_CUSTOM_WEBRTC", "ORT_CACHE_DIR"},
            "Unexpected native setup output")
    for value in native.values():
        require(Path(value).is_dir() and Path(value).resolve().is_relative_to(work),
                "Native inputs must be in this run")
    env.update(native)
    metadata = run("cargo", "metadata", "--locked", "--format-version", "1",
                   "--filter-platform", TRIPLE, cwd=src, env=env, capture=True)
    manifests = [Path(p["manifest_path"]) for p in json.loads(metadata)["packages"]
                 if p["name"] == "gpui-pre-windows" and p["version"] == "0.3.8"]
    require(len(manifests) == 1 and manifests[0].is_file(), "Missing GPUI registry input")
    patched = work / "gpui-pre-windows"
    shutil.copytree(manifests[0].parent, patched)
    for f in patched.rglob("*"):
        if f.is_file():
            f.chmod(0o600)
    patches = sorted((src / "scripts/gpui-windows-patches").glob("*.patch"))
    require(len(patches) == 2, "Unexpected GPUI patch set")
    for patch in patches:
        run("git", "apply", "-p1", str(patch), cwd=patched, env=env)
    patch_lock(src / "Cargo.lock")
    ort = src / "tools/onnxruntime-dll"
    run("cargo", "build", "--locked", "--release", cwd=ort,
        env=env | {"RUSTFLAGS": "-C target-feature=-crt-static"})
    run(sys.executable, "-I", helper, TRIPLE, "--check-ort", cwd=src, env=env)
    dll = ort / "target/release/onnxruntime.dll"
    require(dll.is_file(), "Embedded ONNX runtime missing")
    env["CALLING_ONNXRUNTIME_DLL"] = dll.as_posix()
    return "patch.crates-io.gpui-pre-windows.path=" + json.dumps(patched.as_posix())


def count_results(lines):
    # Cargo's libtest summaries are the only output retained in the build receipt.
    counts = dict(passed=0, failed=0, ignored=0)
    for line in lines:
        print(line, end="", flush=True)
        m = re.match(r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;", line)
        if m:
            for key, value in zip(counts, m.groups()):
                counts[key] += int(value)
    return counts


def locked_tests(src, env, config):
    args = ["cargo", "test", "--locked", "--no-fail-fast", "--color", "never", "--config", config]
    with subprocess.Popen(args, cwd=src, env=env, stdout=subprocess.PIPE, text=True,
                          encoding="utf-8", errors="replace") as proc:
        totals = count_results(proc.stdout)
        rc = proc.wait()
    require(rc == 0 and totals["passed"] > 0 and totals["failed"] == 0,
            "Locked tests failed or returned no passing test summary")
    return totals


def check_builder(folder, env):
    require(sys.version_info >= (3, 11), "Python 3.11 or later is required")
    signout = folder / "Test-SignOut.ps1"
    require(signout.is_file() and not signout.is_symlink() and digest(signout) == PINS[signout.name],
            "Missing or changed Test-SignOut.ps1. Re-extract the verified kit.")
    result = run("pwsh", "-NoProfile", "-NonInteractive", "-Command",
                 "if ($IsWindows -and $PSVersionTable.PSVersion -ge [version]'7.2') { 'ready' }",
                 cwd=folder, env=env, capture=True)
    require(result == "ready", "PowerShell 7.2 or later must be available as pwsh.exe")


def build(root):
    require(os.name == "nt" and root.is_absolute() and root.drive.upper() == "D:",
            "Build inside a clean Windows x64 build VM on D:")
    for name in ("git", "cargo", "rustc", "pwsh", "cmake"):
        require(shutil.which(name), "Missing prerequisite: " + name)
    env = os.environ.copy()
    for key in ("RUSTFLAGS", "RUSTC", "RUSTC_WRAPPER", "RUSTC_WORKSPACE_WRAPPER",
                "CARGO_ENCODED_RUSTFLAGS", "CARGO_TARGET_DIR", "CARGO_BUILD_TARGET",
                "CARGO_BUILD_TARGET_DIR", "CARGO_BUILD_RUSTFLAGS", "GIT_DIR", "GIT_WORK_TREE",
                "ORT_LIB_LOCATION", "ORT_LIB_PATH", "LK_CUSTOM_WEBRTC", "GITHUB_ACTIONS"):
        require(not env.get(key), "Use a clean builder without " + key)
    check_builder(BASE, env)
    root.mkdir(exist_ok=True, parents=True)
    work = Path(tempfile.mkdtemp(prefix="rt-", dir=root)).resolve()
    require(work.drive.upper() == "D:", "Expected a local D: path")
    print("Build workspace:", work, flush=True)
    env.update(RUSTUP_TOOLCHAIN=TOOLCHAIN, CARGO_HOME=str(work / "cargo"),
               GIT_TERMINAL_PROMPT="0", PYTHONDONTWRITEBYTECODE="1")
    version = run("rustc", "-vV", cwd=work, env=env, capture=True)
    require("host: " + TRIPLE in version and "release: 1.100.1" in version, "Toolchain mismatch")
    src = work / "src"
    checkout(src, env)
    config = stage_native(src, work, env)
    totals = locked_tests(src, env, config)
    run("cargo", "build", "--locked", "-p", "app", "--config", config, cwd=src, env=env)
    guest = work / "Guest"
    guest.mkdir()
    shutil.copyfile(src / "target/debug/teams.exe", guest / "teams.exe")
    shutil.copyfile(src / "scripts/windows-lab/Test-Lab.ps1", guest / "Test-Lab.ps1")
    shutil.copyfile(src / ".github/scripts/lab_evidence.py", guest / "lab_evidence.py")
    shutil.copyfile(BASE / "Test-SignOut.ps1", guest / "Test-SignOut.ps1")
    shutil.copyfile(__file__, guest / "lab.py")
    sha = digest(guest / "teams.exe")
    verify_guest(guest, sha)
    run("pwsh", "-NoProfile", "-NonInteractive", "-File", str(guest / "Test-Lab.ps1"),
        "-SelfTest", cwd=guest, env=env)
    receipt = dict(commit=REV, tree=TREE, sha256=sha, launcher=digest(guest / "lab.py"),
                   toolchain=TOOLCHAIN, tests=totals, deploymentApproved=False)
    (work / "build.json").write_text(json.dumps(receipt, indent=2), encoding="utf-8")
    print("Record the following on the builder. Transfer only the Guest folder:", guest)
    print("Locked test totals:", totals)
    print("Launcher SHA256:", receipt["launcher"])
    print("On the separate offline guest, from that folder, run:")
    print(r"python -I .\lab.py demo " + sha)
    print("Only after the offline check, on a separate connected test VM with a disposable identity:")
    print(r"python -I .\lab.py observe " + sha)


def verify_guest(folder, sha):
    require(re.fullmatch(r"[0-9a-fA-F]{64}", sha), "Expected the builder's SHA-256")
    expected = set(PINS) | {"teams.exe", "lab.py"}
    require({p.name for p in folder.iterdir()} == expected, "Use a fresh copy of Guest")
    for name, value in PINS.items() | {("teams.exe", sha.lower())}:
        path = folder / name
        require(path.is_file() and not path.is_symlink() and digest(path) == value,
                "Digest mismatch: " + name)


def demo(sha):
    require(os.name == "nt", "A disposable offline Windows VM is required")
    verify_guest(BASE, sha)
    require(not any(os.getenv(k) for k in ("WEBVIEW2_USER_DATA_FOLDER", "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
                                          "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "GITHUB_ACTIONS")),
            "Unexpected browser or CI settings")
    report = BASE.parent / ("demo-" + uuid4().hex + ".json")
    env = os.environ.copy()
    for key in ("GITHUB_ACTIONS", "LAB_RUNNER_ENVIRONMENT", "GITHUB_REPOSITORY", "GITHUB_REF"):
        env.pop(key, None)
    env["RUSTY_TEAMS_DEBUG_LOG"] = "1"
    run("pwsh", "-NoProfile", "-NonInteractive", "-File", str(BASE / "Test-Lab.ps1"),
        "-DisposableVM", "-Executable", str(BASE / "teams.exe"), "-ExpectedSHA256", sha,
        "-Report", str(report), cwd=BASE, env=env)
    run(sys.executable, "-I", str(BASE / "lab_evidence.py"), str(report), sha, cwd=BASE, env=env)
    verify_guest(BASE, sha)
    check_signout(sha, report, env)
    print("Validated synthetic report:", report)


def check_signout(sha, report, env):
    observed = run("pwsh", "-NoProfile", "-NonInteractive", "-File", str(BASE / "Test-SignOut.ps1"),
                   "-DisposableVM", "-Executable", str(BASE / "teams.exe"), "-ExpectedSHA256", sha,
                   cwd=BASE, env=env, capture=True)
    expected = "OFFLINE_SIGNOUT=locked-blocked,retry-clean,unrelated-preserved,no-login-entered"
    require(observed == expected, "No complete sign-out evidence")
    receipt = report.with_suffix(".signout.json")
    with receipt.open("x", encoding="utf-8") as fh:
        json.dump(dict(commit=REV, tree=TREE, sha256=sha.upper(), checks=expected.split("=")[1].split(","),
                       demoReportSHA256=digest(report), authenticated=False, deploymentApproved=False), fh, indent=2)
    print("Validated offline sign-out receipt:", receipt)


# No packets, browser contents, command lines or credentials. Only this executable
# and its current descendant processes are included in the socket sample.
PREFLIGHT = r"""
$ErrorActionPreference = 'Stop'
$machine = Get-CimInstance Win32_ComputerSystem
$user = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
if (!$IsWindows -or !$machine -or $machine.PartOfDomain -or
    $machine.Model -notmatch 'Virtual Machine|VMware|VirtualBox|KVM|QEMU|HVM domU|Virtual Platform|Standard PC' -or
    $user.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or
    (Test-Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CloudDomainJoin\JoinInfo')) {
    throw 'Use a clean, unjoined, non-elevated disposable Windows guest.'
}
$exe = (Resolve-Path -LiteralPath '.\teams.exe').Path
if ((Get-AuthenticodeSignature -LiteralPath $exe).Status.ToString() -ne 'NotSigned') {
    throw 'Unexpected signature state for the lab build.'
}
if (Get-CimInstance Win32_Process -Filter "Name = 'teams.exe'" | Where-Object ExecutablePath -eq $exe) {
    throw 'A lab instance is already running.'
}
if (!(Get-NetTCPConnection) -or !(Get-NetUDPEndpoint)) { throw 'No socket inventory.' }
[Environment]::GetFolderPath('LocalApplicationData')
"""

SAMPLER = r"""
$ErrorActionPreference = 'Stop'
$exe = (Resolve-Path -LiteralPath '.\teams.exe').Path
$tree = @(Get-CimInstance Win32_Process -Property Name,ProcessId,ParentProcessId,ExecutablePath)
$roots = @($tree | Where-Object { $_.Name -eq 'teams.exe' -and $_.ExecutablePath -eq $exe } |
           Select-Object -ExpandProperty ProcessId)
$ids = @($roots)
do {
    $new = @($tree | Where-Object { $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids } |
             Select-Object -ExpandProperty ProcessId)
    $ids += $new
} while ($new.Count)
$tcp = @(Get-NetTCPConnection)
$udp = @(Get-NetUDPEndpoint)
if (!$tcp.Count -or !$udp.Count) { throw 'No socket inventory.' }
$rows = @(foreach ($s in $tcp) {
    if ($s.OwningProcess -notin $ids) { continue }
    $role = if ($s.OwningProcess -in $roots) { 'app' } else { 'child' }
    [ordered]@{role=$role; address=$s.RemoteAddress; port=[int]$s.RemotePort; state=$s.State.ToString()}
})
$bindings = @($udp | Where-Object { $_.OwningProcess -in $ids }).Count
[ordered]@{roots=$roots.Count;tcp=@($rows);udp=$bindings} | ConvertTo-Json -Compress -Depth 4
"""

TRACKED = ("WebView2", "WebView2-personal", "images", "images-personal", "banners",
           "opened-pictures", "protected-drafts", "orgs.json", "account-context.json", "os-sso-refused",
           "sign-out-pending")
STAGES = (
    ("cold_start", "Wait for the email prompt. Do not enter an identity yet."),
    ("sign_in", "Sign in INSIDE THE CLIENT with the disposable test identity and wait for sync."),
    ("chat", "Use synthetic chat content and a pasted draft. Leave the draft unsent."),
    ("meeting", "Test audio, camera and a synthetic share in a test meeting. Leave the meeting."),
    ("sign_out", "Sign out in the client. Wait for the email prompt to return. Do not sign in again."),
)


def powershell(code):
    command = ["pwsh", "-NoLogo", "-NoProfile", "-NonInteractive", "-Command", code]
    result = subprocess.run(command, cwd=BASE, timeout=45, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE)
    require(result.returncode == 0, "PowerShell check failed. Check VM, signature and socket prerequisites.")
    return result.stdout.decode("utf-8-sig").strip()


def profile_state(root):
    # Only fixed categories are exported. Never read the contents or emit filenames.
    try:
        names = {p.name.casefold() for p in root.iterdir()}
    except FileNotFoundError:
        return []
    flags = [name for name in TRACKED if name.casefold() in names]
    if any(re.fullmatch(r"cache.*\.sqlite3(?:-shm|-wal|-journal)?", n) for n in names):
        flags.append("chat-database")
    if any(re.fullmatch(r"(diagnostics|crash)\.log(\.\d+)?", n) for n in names):
        flags.append("logs")
    if names.intersection({"call-reports", "call-dumps", "native-dumps", "support-bundles"}):
        flags.append("reports")
    return flags


def record_sample(row, sample, private_peers, stage):
    import ipaddress
    require(isinstance(sample, dict) and isinstance(sample.get("tcp"), list)
            and all(type(sample.get(key)) is int and sample[key] >= 0 for key in ("roots", "udp")),
            "Invalid socket inventory")
    row["samples"] += 1
    if sample["roots"] != 1:
        row["ambiguous"] += 1
        return
    row["udp_peak"] = max(row["udp_peak"], sample["udp"])
    for item in sample["tcp"]:
        require(isinstance(item, dict), "Invalid TCP row")
        role, port = item.get("role"), item.get("port")
        require(role in ("app", "child") and type(port) is int and 0 <= port <= 65535,
                "Invalid socket observation")
        require(isinstance(item.get("address"), str)
                and isinstance(item.get("state"), str), "Invalid TCP observation")
        try:
            ip = ipaddress.ip_address(item["address"].split("%", 1)[0])
        except ValueError:
            raise ValueError("Invalid peer address") from None
        if ip.version == 6 and ip.ipv4_mapped:
            ip = ip.ipv4_mapped
        if ip.is_unspecified or item["state"] == "Listen":
            key = role + "_listening"
        elif ip.is_loopback:
            key = role + "_loopback"
        else:
            key = role + ("_443" if port == 443 else "_other")
            if private_peers is not None:
                private_peers.add((stage, role, str(ip), port))
        row["tcp_observations"][key] = row["tcp_observations"].get(key, 0) + 1


def stage_row(stage):
    return dict(stage=stage, samples=0, ambiguous=0, udp_peak=0, tcp_observations={},
                observed_profile=[], seen_during_stage=[], operator="incomplete")


def disposition(rows):
    if ([row["stage"] for row in rows] != [name for name, _ in STAGES]
            or any(row["operator"] != "confirmed" or row["samples"] - row["ambiguous"] < 2
                   for row in rows)):
        return "INCOMPLETE"
    if not any(name in rows[1]["observed_profile"] for name in ("WebView2", "WebView2-personal")):
        return "PROFILE_NOT_OBSERVED"
    if rows[-1]["observed_profile"] or any(
            set(row["seen_during_stage"]).intersection({"logs", "chat-database", "reports"})
            for row in rows):
        return "RESIDUE_REVIEW"
    return "MANUAL_REVIEW_REQUIRED"


def observe(sha, local_peers):
    require(os.name == "nt" and sys.stdin.isatty(), "Use an interactive disposable Windows test VM")
    observe_interactive(sha, local_peers)


def observe_interactive(sha, local_peers):
    import msvcrt
    import time
    verify_guest(BASE, sha)
    require(not any(os.getenv(k) for k in ("WEBVIEW2_USER_DATA_FOLDER", "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER",
                                          "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "GITHUB_ACTIONS")),
            "Unexpected browser or CI environment. Stop and review the test VM.")
    base = Path(powershell(PREFLIGHT))
    require(base.is_absolute() and base.is_dir(), "No local application folder")
    account = "test-" + uuid4().hex[:18]
    product = base / ("RustyTeamsLab-" + account)
    require(not product.exists(), "Profile already exists")
    print("Online VM observation only. No BSU, personal or other production credentials.")
    print("Use an approved disposable test identity. Enter credentials only in the sign-in window.")
    require(input("Type TEST to start the client: ").strip() == "TEST", "Cancelled")
    peers = set() if local_peers else None
    result = dict(revision=REV, sha256=sha.upper(), status="INCOMPLETE", deploymentApproved=False,
                  authenticationVerified=False, stages=[])
    output = BASE.parent / ("observation-" + uuid4().hex)
    output.mkdir()
    print("Evidence folder:", output, flush=True)
    verify_guest(BASE, sha)
    require(not product.exists(), "Profile changed before launch")
    subprocess.Popen([str(BASE / "teams.exe"), "--account", account], cwd=BASE,
                     stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        for stage, instructions in STAGES:
            row = stage_row(stage)
            result["stages"].append(row)
            print("\n" + instructions)
            skip = " S skips this test." if stage in ("chat", "meeting") else ""
            print(f"In this console press C when done or Q to stop.{skip}", flush=True)
            start = time.monotonic()
            while time.monotonic() - start < 900:
                sample = json.loads(powershell(SAMPLER))
                record_sample(row, sample, peers, stage)
                row["observed_profile"] = profile_state(product / "data")
                row["seen_during_stage"] = sorted(set(row["seen_during_stage"] + row["observed_profile"]))
                if msvcrt.kbhit():
                    key = msvcrt.getwch().lower()
                    if key == "q":
                        return
                    if key == "s" and stage not in ("cold_start", "sign_in", "sign_out"):
                        row["operator"] = "skipped"
                        break
                    if key == "c":
                        # Refresh disk observations after confirmation, including the restart.
                        row["observed_profile"] = profile_state(product / "data")
                        row["seen_during_stage"] = sorted(set(row["seen_during_stage"] + row["observed_profile"]))
                        if sample["roots"] == 1 and row["samples"] - row["ambiguous"] >= 2:
                            row["operator"] = "confirmed"
                            break
                        print("Waiting for two samples and one active client. Press C again.", flush=True)
                time.sleep(1)
            else:
                raise ValueError("Timed out waiting for this stage")
        require(digest(BASE / "teams.exe") == sha.lower(), "Client file changed during the run")
        result["status"] = disposition(result["stages"])
    finally:
        print("Close the lab app. Revoke the test session and revert the disposable VM after review.")
        with (output / "summary.json").open("x", encoding="utf-8") as f:
            json.dump(result, f, indent=2)
        if peers is not None:
            with (output / "PRIVATE-peers.json").open("x", encoding="utf-8") as f:
                json.dump(sorted(peers), f, indent=2)
        print("Result:", result["status"])


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("build").add_argument("--root", type=Path, default=Path(r"D:\RTLab"))
    commands.add_parser("demo").add_argument("sha256")
    pilot = commands.add_parser("observe", help="Connected test VM with a disposable test account")
    pilot.add_argument("sha256")
    pilot.add_argument("--local-peers", action="store_true", help="Write remote TCP IPs and ports to a separate private file")
    args = parser.parse_args()
    if args.command == "build":
        build(args.root)
    elif args.command == "observe":
        observe(args.sha256, args.local_peers)
    else:
        demo(args.sha256)


if __name__ == "__main__":
    try:
        main()
    except subprocess.TimeoutExpired:
        raise SystemExit("Lab stopped: PowerShell did not respond.") from None
    except (ValueError, OSError, subprocess.CalledProcessError) as exc:
        raise SystemExit(f"Lab stopped: {exc}") from None
