param([Parameter(Mandatory)][string]$Folder)
$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$reference = $null
$knownFile = $null
foreach ($platform in 'win32-x64', 'darwin-arm64', 'darwin-x64') {
    $dir = Join-Path (Resolve-Path -LiteralPath $Folder).Path "native-$platform"
    $record = Get-Content -LiteralPath (Join-Path $dir 'candidate.json') -Raw | ConvertFrom-Json
    $trace = Get-Content -LiteralPath (Join-Path $dir 'trace.json') -Raw | ConvertFrom-Json
    $engine = if ($platform -eq 'win32-x64') { 'w22-core.exe' } else { 'w22-core' }
    $digest = (Get-FileHash -LiteralPath (Join-Path $dir $engine) -Algorithm SHA256).Hash
    if ($record.platform -ne $platform -or $record.core -ne $digest) { throw "$platform core mismatch" }
    $contract = (Get-FileHash -LiteralPath (Join-Path $dir 'mcp-tools.json') -Algorithm SHA256).Hash
    if ($contract -ne $record.manifest) { throw "$platform MCP mismatch" }
    $ticks = Join-Path $dir 'ticks.bin'
    if ($trace.frames -ne 108000 -or (Get-Item -LiteralPath $ticks).Length -ne (108000 * 32) -or
        $trace.restored -ne 7 -or $trace.damage -le 0 -or $trace.gathered -lt 120 -or $trace.produced -lt 12) {
        throw "$platform insufficient coverage"
    }
    $sum = (Get-FileHash -LiteralPath $ticks -Algorithm SHA256).Hash
    if ($record.check -ne $trace.self_test -or $trace.proof -ne $sum) { throw "$platform trace mismatch" }
    if ($null -eq $reference) {
        $reference = $record
        $knownFile = $ticks
        $proof = $sum
    } else {
        if ($sum -ne $proof) {
            $a = [IO.File]::ReadAllBytes($knownFile)
            $b = [IO.File]::ReadAllBytes($ticks)
            for ($i = 0; $i -lt $a.Length; ++$i) {
                if ($a[$i] -ne $b[$i]) {
                    $tick = 1 + [Math]::Floor($i / 32)
                    throw "$platform first differing tick $tick"
                }
            }
        }
        foreach ($field in 'version', 'core_version', 'rules', 'manifest', 'check') {
            if ($record.$field -cne $reference.$field) { throw "$platform differs in $field" }
        }
    }
    Write-Output "$platform $($record.version) $($trace.frames) ticks, $($trace.restored) restores, SHA256 $sum"
}
Write-Output 'All three native builds agree.'
