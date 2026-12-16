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
$proof = Get-Content -LiteralPath $report -Raw | ConvertFrom-Json
if ($proof.status -ne 'DEMO_PASS' -or $proof.sha256 -ne $digest -or
    $proof.profiles.Count -ne 2 -or $proof.authenticated -or $proof.deploymentApproved) {
    throw 'Invalid evidence.'
}
Write-Output ('LAB_EVIDENCE=' + ($proof | ConvertTo-Json -Depth 5 -Compress))
