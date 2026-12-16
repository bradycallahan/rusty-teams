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
$app = Start-Process -FilePath $exe -ArgumentList @('--demo','--account','ci-lab') -PassThru
$samples = 0
$tcp = 0
$udp = 0
$windowSeen = $false
try {
    foreach ($round in 1..12) {
        Start-Sleep -Milliseconds 800
        $app.Refresh()
        if ($app.HasExited) { break }
        if ($app.MainWindowHandle -ne [IntPtr]::Zero) { $windowSeen = $true }
        $processes = Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId
        $ids = @($app.Id)
        do {
            $children = @($processes | Where-Object {
                $_.ParentProcessId -in $ids -and $_.ProcessId -notin $ids
            } | Select-Object -ExpandProperty ProcessId)
            $ids += $children
        } while ($children.Count)
        $tcp += @(Get-NetTCPConnection | Where-Object { $_.OwningProcess -in $ids }).Count
        $udp += @(Get-NetUDPEndpoint | Where-Object { $_.OwningProcess -in $ids }).Count
        $samples++
    }
    Write-Output "Demo socket snapshots=$samples TCP=$tcp UDP=$udp window=$windowSeen"
    if ($tcp -or $udp) { throw 'Review demo process tree socket activity before further use.' }
    if ($app.HasExited -or $samples -ne 12 -or -not $windowSeen) {
        Write-Output "::warning::Demo startup inconclusive. Window=$windowSeen Exit=$($app.ExitCode)"
    }
} finally {
    if (-not $app.HasExited) { $app.Kill($true); $app.WaitForExit(5000) | Out-Null }
    $app.Dispose()
}
