# Exercise the real startup path with a fresh synthetic profile. Never enter an identity.
#Requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedSHA256
)
$ErrorActionPreference = 'Stop'
if (!$IsWindows -or $env:GITHUB_ACTIONS -ne 'true' -or
    $env:LAB_RUNNER_ENVIRONMENT -ne 'github-hosted' -or
    $env:GITHUB_REPOSITORY -ne 'bradycallahan/rusty-teams' -or
    $env:GITHUB_REF -ne 'refs/heads/hardening/windows-managed') {
    throw 'Use the hosted Windows lab runner.'
}
$account = 'retry-' + [guid]::NewGuid().ToString('N').Substring(0,16)
$base = [Environment]::GetFolderPath('LocalApplicationData')
if (!$base) { throw 'Local profile unavailable.' }
$root = Join-Path $base "RustyTeamsLab-$account"
if (Test-Path -LiteralPath $root) { throw 'Expected a new profile.' }
$data = Join-Path $root 'data'
$marker = Join-Path $data 'sign-out-pending'
$control = Join-Path $data 'untouched.fixture'
$files = @('WebView2\Default\fixture', 'WebView2-personal\Default\fixture',
           'protected-drafts\fixture', 'images\fixture', 'images-personal\fixture',
           'banners\fixture', 'opened-pictures\fixture', 'os-sso-refused',
           'cache-guest.sqlite3-wal', 'orgs.json', 'account-context.json')
foreach ($file in $files) {
    $path = Join-Path $data $file
    [void][IO.Directory]::CreateDirectory([IO.Path]::GetDirectoryName($path))
    [IO.File]::WriteAllText($path, 'synthetic')
}
[IO.File]::WriteAllText($control, 'keep')
[IO.File]::WriteAllText($marker, '')

function Test-Startup([bool]$Blocked) {
    if ((Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash -ne $ExpectedSHA256) {
        throw 'Unexpected desktop build.'
    }
    $app = Start-Process -FilePath $Executable -WorkingDirectory (Split-Path $Executable) -PassThru -ArgumentList @('--account',$account)
    try {
        $timer = [Diagnostics.Stopwatch]::StartNew()
        do {
            Start-Sleep -Milliseconds 250
            $app.Refresh()
            if ($app.HasExited) { throw 'Unexpected exit during the startup check.' }
            if ($app.MainWindowHandle -ne [IntPtr]::Zero) { break }
        } while ($timer.Elapsed.TotalSeconds -lt 30)
        if ($app.MainWindowHandle -eq [IntPtr]::Zero) { throw 'No startup window.' }
        if ($Blocked) {
            if ($app.MainWindowTitle -ne 'Rusty Teams Lab' -or !(Test-Path -LiteralPath $marker) -or
                (Test-Path -LiteralPath (Join-Path $data 'images\fixture'))) {
                throw 'Locked profile did not reach the expected cleanup block.'
            }
        } else {
            if ($app.MainWindowTitle -eq 'Rusty Teams Lab' -or (Test-Path -LiteralPath $marker)) {
                throw 'Clean retry did not finish.'
            }
            foreach ($name in $files + @('WebView2','WebView2-personal','protected-drafts')) {
                if (Test-Path -LiteralPath (Join-Path $data $name)) { throw 'Account data remained after retry.' }
            }
        }
        if ([IO.File]::ReadAllText($control) -ne 'keep') { throw 'Unrelated file was changed.' }
    } finally {
        if (!$app.HasExited) {
            $app.Kill($true)
            if (!$app.WaitForExit(5000)) { throw 'Lab shutdown timed out.' }
        }
        $app.Dispose()
    }
}

$lock = [IO.File]::Open((Join-Path $data $files[0]), 'Open', 'Read', 'None')
try { Test-Startup $true } finally { $lock.Dispose() }
Test-Startup $false
Write-Output 'SIGNOUT_EVIDENCE=locked-blocked,retry-clean,unrelated-preserved,no-login-entered'
