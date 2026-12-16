#Requires -Version 7.2
[CmdletBinding(DefaultParameterSetName='Check')]
param(
    [Parameter(ParameterSetName='Check')][switch]$SelfTest,
    [Parameter(Mandatory,ParameterSetName='Run')][string]$Executable,
    [Parameter(Mandatory,ParameterSetName='Run')][ValidatePattern('^[a-fA-F0-9]{64}$')][string]$ExpectedSHA256,
    [Parameter(Mandatory,ParameterSetName='Run')][string]$Report,
    [Parameter(ParameterSetName='Run')][switch]$DisposableVM
)
$ErrorActionPreference = 'Stop'

function Get-AddressScope([string]$Address) {
    $ip = [Net.IPAddress]::Parse($Address)
    if ($ip.IsIPv4MappedToIPv6) { $ip = $ip.MapToIPv4() }
    if ([Net.IPAddress]::IsLoopback($ip)) { return 'loopback' }
    if ($ip.Equals([Net.IPAddress]::Any) -or $ip.Equals([Net.IPAddress]::IPv6Any)) { return 'wildcard' }
    return 'non-loopback'
}

function Get-TreeIds($RootId, $Processes) {
    if ($RootId -notin $Processes.ProcessId) { throw 'Missing root process.' }
    $ids = @($RootId)
    do {
        $children = @($Processes | Where-Object {
            $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids
        } | Select-Object -ExpandProperty ProcessId)
        $ids += $children
    } while ($children.Count)
    $ids
}

function Test-CleanSample($Result) {
    return ($Result.snapshots -eq 12 -and $Result.window -and $Result.alive -and
        $Result.tcp -eq 0 -and $Result.udp -eq 0 -and $Result.blockedFiles -eq 0)
}

function Test-ForbiddenFile([string]$Name) {
    return $Name -match '\.(?:log(?:\.\d+)?|sqlite3?|db)(?:-wal|-shm|-journal)?$|\.(?:dmp|mdmp)$'
}

function Test-Controls {
    foreach ($case in @{'::1'='loopback'; '::ffff:127.0.0.1'='loopback'; '0.0.0.0'='wildcard';
            '::'='wildcard'; '192.0.2.1'='non-loopback'}.GetEnumerator()) {
        if ((Get-AddressScope $case.Key) -ne $case.Value) { throw 'Invalid address classification.' }
    }
    $fixtures = @(
        [pscustomobject]@{ProcessId=8; ParentProcessId=7}
        [pscustomobject]@{ProcessId=2; ParentProcessId=1}
        [pscustomobject]@{ProcessId=7; ParentProcessId=2}
        [pscustomobject]@{ProcessId=9; ParentProcessId=1}
    )
    if ((@(Get-TreeIds 2 $fixtures) -join ',') -ne '2,7,8') { throw 'Process tree control failed.' }
    $sample = @{snapshots=12;window=$true;alive=$true;tcp=0;udp=0;blockedFiles=0}
    if (!(Test-CleanSample $sample)) { throw 'Invalid positive control.' }
    foreach ($bad in @{snapshots=11;window=$false;alive=$false;tcp=1;udp=1;blockedFiles=1}.GetEnumerator()) {
        $copy = $sample.Clone()
        $copy[$bad.Key] = $bad.Value
        if (Test-CleanSample $copy) { throw "Missed negative control $($bad.Key)." }
    }
    foreach ($name in 'debug.log.1','draft.sqlite3-wal','chat.db','crash.dmp') {
        if (!(Test-ForbiddenFile $name)) { throw 'File control failed.' }
    }
    Write-Output 'Lab controls passed. No account required.'
}
Test-Controls
if ($PSCmdlet.ParameterSetName -eq 'Check') { return }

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

function Invoke-Demo([string]$Mode) {
    $profileId = 'lab-' + [guid]::NewGuid().ToString('N').Substring(0,12)
    $roots = foreach ($base in [Environment]::GetFolderPath('LocalApplicationData'),[Environment]::GetFolderPath('ApplicationData')) {
        if (!$base) { throw 'Profile unavailable.' }
        foreach ($product in 'RustyTeamsLab','RustyTeams','ms-teams-linux') {
            Join-Path $base "$product-$profileId"
        }
    }
    foreach ($path in $roots) {
        if (Test-Path -LiteralPath $path) { throw 'A fixture profile already exists.' }
    }
    $row = [ordered]@{mode=$Mode;snapshots=0;tcp=0;udp=0;window=$false;alive=$false;blockedFiles=0}
    $result.profiles += $row
    $observations = @{}
    $app = Start-Process -FilePath $exe -WorkingDirectory (Split-Path $exe) -ArgumentList @(
        $Mode,'--account',$profileId,'--debug-log'
    ) -PassThru
    try {
        foreach ($round in 1..12) {
            Start-Sleep -Milliseconds 800
            $app.Refresh()
            if ($app.HasExited) { break }
            if ($app.MainWindowHandle -ne [IntPtr]::Zero) { $row.window = $true }
            $processes = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name)
            $ids = @(Get-TreeIds $app.Id $processes)
            $connections = @(Get-NetTCPConnection)
            $endpoints = @(Get-NetUDPEndpoint)
            if (!$connections.Count -or !$endpoints.Count) { throw 'Socket inventory incomplete.' }
            foreach ($socket in ($connections + $endpoints)) {
                $ownerId = $socket.OwningProcess
                if ($ownerId -notin $ids) { continue }
                $role = if ($ownerId -eq $app.Id) { 'app' } else { 'child' }
                $name = ($processes | Where-Object ProcessId -eq $ownerId).Name -replace '[^a-zA-Z0-9_.-]', '_'
                $localScope = Get-AddressScope $socket.LocalAddress
                $key = "$role $name pid=$ownerId local=$localScope"
                if ($null -ne $socket.RemoteAddress) {
                    $row.tcp++
                    $peerScope = Get-AddressScope $socket.RemoteAddress
                    $key += " TCP state=$($socket.State) peer=$peerScope"
                } else {
                    $row.udp++
                    $key += ' UDP'
                }
                $observations[$key]++
            }
            $row.snapshots++
        }
        $app.Refresh()
        $row.alive = !$app.HasExited
    } finally {
        if (!$app.HasExited) {
            $app.Kill($true)
            if (!$app.WaitForExit(5000)) { throw 'Demo shutdown timed out.' }
        }
        $app.Dispose()
    }
    foreach ($path in $roots) {
        if (!(Test-Path -LiteralPath $path)) { continue }
        if ((Split-Path $path -Leaf) -ne "RustyTeamsLab-$profileId") { throw 'Unexpected product profile created.' }
        $row.blockedFiles += @(Get-ChildItem -LiteralPath $path -Recurse -Force -File |
            Where-Object { Test-ForbiddenFile $_.Name }).Count
    }
    Write-Output "$Mode socket snapshots=$($row.snapshots) TCP=$($row.tcp) UDP=$($row.udp) window=$($row.window) blockedFiles=$($row.blockedFiles)"
    foreach ($key in ($observations.Keys | Sort-Object)) {
        Write-Output "$key observations=$($observations[$key])"
    }
    if (!(Test-CleanSample $row)) { throw 'Demo observations failed or incomplete.' }
}

if (!$IsWindows) { throw 'Windows required.' }
$hosted = $env:GITHUB_ACTIONS -eq 'true' -and $env:LAB_RUNNER_ENVIRONMENT -eq 'github-hosted' -and
    $env:GITHUB_REPOSITORY -eq 'bradycallahan/rusty-teams' -and $env:GITHUB_REF -eq 'refs/heads/hardening/windows-managed'
if (!$hosted -or $DisposableVM) { Assert-OfflineGuest }
$exe = (Resolve-Path -LiteralPath $Executable).Path
if ((Split-Path $exe -Leaf) -ne 'teams.exe') { throw 'Expected the lab desktop client.' }
$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
if ($hash -ne $ExpectedSHA256) { throw 'Build digest mismatch. Stopped before launch.' }
$signature = (Get-AuthenticodeSignature -LiteralPath $exe).Status.ToString()
Write-Output "Lab SHA256=$hash Authenticode=$signature"
if ($signature -ne 'NotSigned') { throw 'Unexpected signature state for the lab debug build.' }
Write-Output 'Deployment blocked. This debug build has no trusted publisher signature.'
$result = [ordered]@{schema=1;utc=[datetime]::UtcNow.ToString('o');sha256=$hash;signature=$signature;
    status='INCOMPLETE';deploymentApproved=$false;authenticated=$false;profiles=@()}
$stream = [IO.File]::Open($Report,[IO.FileMode]::CreateNew,[IO.FileAccess]::Write,[IO.FileShare]::None)
try {
    if (!(Get-NetTCPConnection) -or !(Get-NetUDPEndpoint)) { throw 'Socket inventory unavailable.' }
    foreach ($mode in '--demo','--demo-personal') {
        if (!$hosted -or $DisposableVM) { Assert-OfflineGuest }
        if ((Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash -ne $hash) { throw 'File changed.' }
        Invoke-Demo $mode
    }
    if ($result.profiles.Count -ne 2) { throw 'Incomplete run.' }
    $result.status = 'DEMO_PASS'
} finally {
    try {
        $data = [Text.Encoding]::UTF8.GetBytes(($result | ConvertTo-Json -Depth 5))
        $stream.Write($data,0,$data.Length)
    } finally { $stream.Dispose() }
}
