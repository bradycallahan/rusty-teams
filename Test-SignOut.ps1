# Exercise the real startup path with a fresh synthetic profile. Never enter an identity.
#Requires -Version 7.2
[CmdletBinding()]
param(
    [Parameter(Mandatory)][switch]$DisposableVM,
    [Parameter(Mandatory)][string]$Executable,
    [Parameter(Mandatory)][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedSHA256
)
$ErrorActionPreference = 'Stop'
function Assert-OfflineGuest {
    $system = Get-CimInstance Win32_ComputerSystem
    $principal = [Security.Principal.WindowsPrincipal]::new([Security.Principal.WindowsIdentity]::GetCurrent())
    if (!$DisposableVM -or !$system -or $system.PartOfDomain -or
        $system.Model -notmatch 'Virtual Machine|VMware|VirtualBox|KVM|QEMU|HVM domU|Virtual Platform|Standard PC' -or
        $principal.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator) -or
        (Test-Path 'HKLM:\SYSTEM\CurrentControlSet\Control\CloudDomainJoin\JoinInfo')) {
        throw 'Use an unjoined disposable Windows VM with a non-elevated local account.'
    }
    if (@(Get-NetAdapter -IncludeHidden | Where-Object Status -eq 'Up' |
            Where-Object { $_.InterfaceDescription -notmatch 'Loopback' }).Count) {
        throw 'Disconnect the guest network before running the demos.'
    }
}

if (!$IsWindows -or $env:GITHUB_ACTIONS -or $env:WEBVIEW2_USER_DATA_FOLDER -or
    $env:WEBVIEW2_BROWSER_EXECUTABLE_FOLDER -or $env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS) {
    throw 'Use an offline Windows test VM without browser overrides.'
}
Assert-OfflineGuest
$Executable = (Resolve-Path -LiteralPath $Executable).Path
if ($Executable -ne (Join-Path $PSScriptRoot 'teams.exe') -or
    (Get-FileHash -LiteralPath $Executable -Algorithm SHA256).Hash -ne $ExpectedSHA256 -or
    (Get-AuthenticodeSignature -LiteralPath $Executable).Status.ToString() -ne 'NotSigned') {
    throw 'Unexpected lab build.'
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
    Assert-OfflineGuest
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
Write-Output 'OFFLINE_SIGNOUT=locked-blocked,retry-clean,unrelated-preserved,no-login-entered'
