# Lists every key of the settings file, read from the Rust struct definitions.
param([string]$Root = (Split-Path (Split-Path $PSScriptRoot)))

$structs = @{}
$sources = Get-ChildItem -Path (Join-Path $Root 'app\src'), (Join-Path $Root 'crates') -Recurse -Filter *.rs
foreach ($file in $sources) {
    $name = $null; $skip = $false
    foreach ($line in [IO.File]::ReadAllLines($file.FullName)) {
        if ($line -match '^pub struct (\w+)\s*\{') {
            $name = $Matches[1]
            $rel = $file.FullName.Substring($Root.Length + 1)
            if (-not $structs.ContainsKey($name)) { $structs[$name] = @() }
            $structs[$name] += , @{ File = $rel; Fields = New-Object System.Collections.ArrayList }
            continue
        }
        if (-not $name) { continue }
        if ($line -match '^\}') { $name = $null; continue }
        if ($line -match '#\[serde\([^\]]*\bskip\b') { $skip = $true; continue }
        if ($line -match '^\s+pub (\w+):\s*(.+?),?\s*$') {
            if (-not $skip) { [void]$structs[$name][-1].Fields.Add(@($Matches[1], $Matches[2])) }
            $skip = $false
        }
    }
}

function Find-Struct([string]$type, [string]$from) {
    # A type written with its path, or a bare name that a `use` or the same
    # file explains. Enums are leaves even when a struct elsewhere has the name.
    $parts = $type -split '::'
    $short = $parts[-1]
    if (-not $structs.ContainsKey($short)) { return $null }
    $text = [IO.File]::ReadAllText((Join-Path $Root $from))
    if ($parts.Count -eq 1) {
        if ($text -match "enum\s+$short\b" -or
            $text -match "choice!\s*[\(\{]\s*((///|#\[)[^\n]*\n\s*)*(pub\s+)?$short\b") { return $null }
        if ($text -match "(?m)^use (sf_\w+)::(\{[^}]*\b$short\b[^}]*\}|$short\b)") {
            $parts = @($Matches[1], $short)
        }
    }
    $all = @($structs[$short])
    if ($parts.Count -gt 1) {
        $module = $parts[-2] -replace '^sf_', 'sf-'
        $hit = @($all | Where-Object { $_.File -match "\\$module(\\|\.rs)" })
        if ($hit.Count -ge 1) { return $hit[0] }
    }
    $hit = @($all | Where-Object { $_.File -eq $from })
    if ($hit.Count -ge 1) { return $hit[0] }
    $dir = Split-Path $from
    $hit = @($all | Where-Object { (Split-Path $_.File) -eq $dir })
    if ($hit.Count -ge 1) { return $hit[0] }
    return $all[0]
}

function Expand-Keys($struct, [string]$prefix) {
    foreach ($f in $struct.Fields) {
        $path = $prefix + $f[0]
        $type = $f[1]
        $inner = $null
        if ($type -match '^[\w:]+$') { $inner = Find-Struct $type $struct.File }
        if ($inner -and $inner.Fields.Count -gt 0) { Expand-Keys $inner "$path." }
        else { $path }
    }
}

$top = @($structs['Settings'] | Where-Object { $_.File -eq 'app\src\settings.rs' })[0]
if (-not $top) { throw 'Settings struct not found in app\src\settings.rs' }
Expand-Keys $top ''
