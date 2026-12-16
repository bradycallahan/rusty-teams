# Disposable Windows runner only. Never sign in or publish a build.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:LAB_RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This smoke test requires a GitHub-hosted runner.'
}
$exe = (Resolve-Path 'target/debug/teams.exe').Path
$digest = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$report = Join-Path $env:RUNNER_TEMP ("lab-" + [guid]::NewGuid() + ".json")
$env:RUSTY_TEAMS_DEBUG_LOG = '1'
& ./scripts/windows-lab/Test-Lab.ps1 -Executable $exe -ExpectedSHA256 $digest -Report $report
& python .github/scripts/lab_evidence.py $report $digest
if ($LASTEXITCODE -ne 0) { throw 'Invalid lab evidence.' }
& ./.github/scripts/verify_windows_signout.ps1 -Executable $exe -ExpectedSHA256 $digest
