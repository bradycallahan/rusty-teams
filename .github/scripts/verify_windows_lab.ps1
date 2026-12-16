# Disposable Windows runner only. Never sign in, publish a build or log endpoints.
$ErrorActionPreference = 'Stop'
if ($env:GITHUB_ACTIONS -ne 'true' -or $env:LAB_RUNNER_ENVIRONMENT -ne 'github-hosted') {
    throw 'This smoke test requires a GitHub-hosted runner.'
}
$exe = (Resolve-Path 'target/debug/teams.exe').Path
$hash = (Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
$signature = Get-AuthenticodeSignature -LiteralPath $exe
Write-Output "Lab SHA256=$hash Authenticode=$($signature.Status)"
if ($signature.Status -ne 'NotSigned') { throw 'Unexpected signature state on the unsigned debug build.' }
Write-Output 'Deployment blocked. This debug build has no trusted publisher signature.'

# Warm up the providers and verify that both return live system data.
if (-not (Get-NetTCPConnection) -or -not (Get-NetUDPEndpoint)) {
    throw 'Socket inventory unavailable.'
}
function Get-AddressScope([string]$Address) {
    $ip = [Net.IPAddress]::Parse($Address)
    if ($ip.IsIPv4MappedToIPv6) { $ip = $ip.MapToIPv4() }
    if ([Net.IPAddress]::IsLoopback($ip)) { return 'loopback' }
    if ($ip.Equals([Net.IPAddress]::Any) -or $ip.Equals([Net.IPAddress]::IPv6Any)) { return 'wildcard' }
    return 'non-loopback'
}

foreach ($case in @{'::1'='loopback'; '::ffff:127.0.0.1'='loopback'; '0.0.0.0'='wildcard';
        '::'='wildcard'; '192.0.2.1'='non-loopback'}.GetEnumerator()) {
    if ((Get-AddressScope $case.Key) -ne $case.Value) { throw 'Invalid socket classification.' }
}

function Test-DemoSockets([string]$Mode) {
    $app = Start-Process -FilePath $exe -ArgumentList @($Mode,'--account','ci-lab') -PassThru
    $samples = 0
    $tcp = 0
    $udp = 0
    $observations = @{}
    $windowSeen = $false
    try {
        foreach ($round in 1..12) {
            Start-Sleep -Milliseconds 800
            $app.Refresh()
            if ($app.HasExited) { break }
            if ($app.MainWindowHandle -ne [IntPtr]::Zero) { $windowSeen = $true }
            $processes = @(Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,Name)
            if ($app.Id -notin $processes.ProcessId) { throw 'Demo missing from process inventory.' }
            $ids = @($app.Id)
            do {
                $children = @($processes | Where-Object {
                    $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids
                } | Select-Object -ExpandProperty ProcessId)
                $ids += $children
            } while ($children.Count)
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
                    $tcp++
                    $peerScope = Get-AddressScope $socket.RemoteAddress
                    $key += " TCP state=$($socket.State) peer=$peerScope"
                } else {
                    $udp++
                    $key += ' UDP'
                }
                $observations[$key]++
            }
            $samples++
        }
        Write-Output "$Mode socket snapshots=$samples TCP=$tcp UDP=$udp window=$windowSeen"
        foreach ($key in ($observations.Keys | Sort-Object)) {
            Write-Output "$key observations=$($observations[$key])"
        }
        if ($tcp -or $udp) { throw 'Review demo process tree socket activity before further use.' }
        $app.Refresh()
        if ($app.HasExited -or $samples -ne 12 -or -not $windowSeen) {
            throw "Demo startup inconclusive. Window=$windowSeen Exit=$($app.ExitCode)"
        }
    } finally {
        if (-not $app.HasExited) {
            $app.Kill($true)
            if (-not $app.WaitForExit(5000)) { throw 'Demo shutdown timed out.' }
        }
        $app.Dispose()
    }
}

Test-DemoSockets '--demo'
Test-DemoSockets '--demo-personal'
