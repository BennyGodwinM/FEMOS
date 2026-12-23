# Shared by the packaging scripts. Windows PowerShell 5.1 and later.
# Dot-source it:  . (Join-Path $PSScriptRoot 'common.ps1')

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
Add-Type -AssemblyName System.IO.Compression, System.IO.Compression.FileSystem

$script:RepoRoot = Split-Path (Split-Path $PSScriptRoot -Parent) -Parent
$script:Utf8 = New-Object System.Text.UTF8Encoding($false)

# --- the TOML subset used by third-party.toml --------------------------------

function ConvertFrom-TomlValue([string]$Text, [int]$Line) {
    $t = $Text.Trim()
    if ($t -match '^"([^"\\]*)"$') { return $Matches[1] }
    if ($t -match '^-?\d+$') { return [long]$t }
    if ($t -ceq 'true') { return $true }
    if ($t -ceq 'false') { return $false }
    if ($t -match '^\[(?s)(.*)\]$') {
        $inner = $Matches[1]
        if ($inner -notmatch '^\s*(?:"[^"\\]*"\s*(?:,\s*"[^"\\]*"\s*)*,?\s*)?$') {
            throw "manifest line ${Line}: only arrays of plain strings are read"
        }
        return , @([regex]::Matches($inner, '"([^"\\]*)"') | ForEach-Object { $_.Groups[1].Value })
    }
    throw "manifest line ${Line}: value not understood: $t"
}

function Remove-TomlComment([string]$Line) {
    $quoted = $false
    for ($i = 0; $i -lt $Line.Length; $i++) {
        if ($Line[$i] -eq '"') { $quoted = -not $quoted }
        elseif ($Line[$i] -eq '#' -and -not $quoted) { return $Line.Substring(0, $i) }
    }
    return $Line
}

function Read-Toml([string]$Path) {
    $root = [ordered]@{}
    $table = $root
    $lines = [IO.File]::ReadAllLines($Path, $script:Utf8)
    for ($n = 0; $n -lt $lines.Length; $n++) {
        $line = (Remove-TomlComment $lines[$n]).Trim()
        if (-not $line) { continue }
        if ($line -match '^\[\[([A-Za-z0-9_.]+)\]\]$') {
            $parts = $Matches[1].Split('.')
            $at = $root
            for ($i = 0; $i -lt $parts.Length - 1; $i++) {
                if (-not $at.Contains($parts[$i])) { throw "manifest line $($n + 1): no [[$($parts[$i])]] before it" }
                $at = $at[$parts[$i]]
                if ($at -is [System.Collections.ArrayList]) { $at = $at[$at.Count - 1] }
            }
            $name = $parts[$parts.Length - 1]
            if (-not $at.Contains($name)) { $at[$name] = New-Object System.Collections.ArrayList }
            $table = [ordered]@{}
            [void]$at[$name].Add($table)
        } elseif ($line -match '^\[([A-Za-z0-9_]+)\]$') {
            if ($root.Contains($Matches[1])) { throw "manifest line $($n + 1): table given twice" }
            $table = [ordered]@{}
            $root[$Matches[1]] = $table
        } elseif ($line -match '^([A-Za-z0-9_]+)\s*=\s*(.*)$') {
            $key = $Matches[1]
            $value = $Matches[2]
            $start = $n + 1
            while ($value.StartsWith('[') -and -not $value.EndsWith(']')) {
                $n++
                if ($n -ge $lines.Length) { throw "manifest line ${start}: array not closed" }
                $value += (Remove-TomlComment $lines[$n]).Trim()
            }
            if ($table.Contains($key)) { throw "manifest line ${start}: '$key' given twice" }
            $table[$key] = ConvertFrom-TomlValue $value $start
        } else {
            throw "manifest line $($n + 1): not understood: $line"
        }
    }
    return $root
}

# --- the manifest ------------------------------------------------------------

function Get-Field($Table, [string]$Name, $Default = $null) {
    if ($Table.Contains($Name)) { return $Table[$Name] }
    return $Default
}

# A path from the manifest must stay inside the folder it is joined to.
function Assert-RelativePath([string]$Path) {
    if (-not $Path -or [IO.Path]::IsPathRooted($Path) -or $Path.Contains(':') -or
        (($Path -split '[\\/]') -contains '..')) {
        throw "not a safe relative path: '$Path'"
    }
}

# A program built on this machine from source (`build` names the script) has no
# download and no fixed hash: it is packaged when the build is present under the
# solvers folder and its program's hash is the one in the build's PROVENANCE.txt,
# and is otherwise left out as not yet built.
function Resolve-Built($p, [string]$Solvers) {
    $root = Join-Path $Solvers $p['dir']
    $record = Join-Path $root 'PROVENANCE.txt'
    $p['download'] = @()
    $p['status'] = 'pending'
    if (-not (Test-Path -LiteralPath $record)) { return }
    $files = @(Get-Field $p 'file' @())
    foreach ($tree in @(Get-Field $p 'tree' @())) {
        Assert-RelativePath $tree
        foreach ($item in @(Get-ChildItem -LiteralPath (Join-Path $root $tree) -File | Sort-Object Name)) {
            $files += @{ path = "$tree/$($item.Name)"; role = 'data' }
        }
    }
    foreach ($f in $files) {
        $at = Join-Path $root $f['path']
        if (-not (Test-Path -LiteralPath $at -PathType Leaf)) { throw "$($p['id']): the build in $root lacks $($f['path']); run $($p['build'])" }
        $f['sha256'] = Get-Sha256 $at
        if ($f['role'] -eq 'program' -and -not (Select-String -LiteralPath $record -SimpleMatch $f['sha256'] -Quiet)) {
            throw "$($p['id']): $($f['path']) is not the program recorded in $record; run $($p['build'])"
        }
    }
    $p['file'] = $files
    $p['status'] = 'available'
}

function Get-Manifest([string]$Path, [string]$Solvers) {
    if (-not $Path) { $Path = Join-Path $PSScriptRoot 'third-party.toml' }
    $m = Read-Toml (Resolve-Path -LiteralPath $Path).Path
    if ((Get-Field $m 'schema') -ne 1) { throw "unknown manifest schema in $Path" }
    if (-not $Solvers) { $Solvers = Join-Path $script:RepoRoot 'solvers' }
    $ids = @{}
    foreach ($p in $m['program']) {
        foreach ($key in 'id', 'name', 'group', 'status', 'dir', 'licence') {
            if (-not (Get-Field $p $key)) { throw "a program in the manifest has no '$key'" }
        }
        if ($p['id'] -notmatch '^[a-z0-9_]+$') { throw "bad program id '$($p['id'])'" }
        if ($ids.ContainsKey($p['id'])) { throw "program '$($p['id'])' listed twice" }
        $ids[$p['id']] = $true
        if ('bundled', 'optional' -cnotcontains $p['group']) { throw "$($p['id']): unknown group" }
        if ('available', 'built', 'pending', 'unavailable' -cnotcontains $p['status']) { throw "$($p['id']): unknown status" }
        Assert-RelativePath $p['dir']
        $built = $p['status'] -eq 'built'
        if ($built) { Resolve-Built $p $Solvers }
        foreach ($d in @(Get-Field $p 'download' @()) + @(Get-Field $p 'source' @())) {
            Assert-RelativePath $d['file']
            if ($d['sha256'] -and $d['sha256'] -cnotmatch '^[0-9a-f]{64}$') { throw "$($d['file']): bad sha256" }
        }
        foreach ($f in @(Get-Field $p 'file' @())) {
            Assert-RelativePath $f['path']
            # A build that is not there has nothing to hash yet.
            if ($built -and $p['status'] -eq 'pending') { continue }
            if ($f['sha256'] -cnotmatch '^[0-9a-f]{64}$') { throw "$($p['id'])/$($f['path']): a sha256 is required" }
        }
        if ($p['status'] -eq 'available' -and -not $built -and (-not (Get-Field $p 'download') -or -not (Get-Field $p 'file'))) {
            throw "$($p['id']): 'available' needs downloads and files"
        }
    }
    return $m
}

# --- files -------------------------------------------------------------------

function Get-Sha256([string]$Path) {
    (Get-FileHash -LiteralPath $Path -Algorithm SHA256).Hash.ToLowerInvariant()
}

function Assert-File([string]$Path, [string]$Sha256, $Size, [string]$What) {
    if (-not (Test-Path -LiteralPath $Path -PathType Leaf)) { throw "$What is missing: $Path" }
    if ($null -ne $Size) {
        $have = (Get-Item -LiteralPath $Path).Length
        if ($have -ne $Size) { throw "$What has the wrong size: $have bytes, expected $Size ($Path)" }
    }
    $hash = Get-Sha256 $Path
    if ($hash -cne $Sha256) { throw "$What has the wrong SHA-256: $hash, expected $Sha256 ($Path)" }
}

function Write-Text([string]$Path, [string]$Text) {
    New-Item -ItemType Directory -Force (Split-Path $Path -Parent) | Out-Null
    [IO.File]::WriteAllText($Path, ($Text -replace "`r?`n", "`r`n"), $script:Utf8)
}

function New-TempFolder([string]$Prefix) {
    $dir = Join-Path ([IO.Path]::GetTempPath()) ($Prefix + [Guid]::NewGuid().ToString('N'))
    New-Item -ItemType Directory $dir | Out-Null
    return $dir
}

# --- cargo -------------------------------------------------------------------

function Get-CargoPath([string]$Name) {
    $home_ = $env:CARGO_HOME
    if (-not $home_) { $home_ = Join-Path $env:USERPROFILE '.cargo' }
    $exe = Join-Path $home_ "bin\$Name.exe"
    if (Test-Path -LiteralPath $exe) { return $exe }
    return $Name
}

function Get-CargoMetadata([string]$Target) {
    Push-Location -LiteralPath $script:RepoRoot
    $before = [Console]::OutputEncoding
    try {
        [Console]::OutputEncoding = $script:Utf8
        $json = & (Get-CargoPath 'cargo') metadata --format-version 1 --locked --filter-platform $Target
        if ($LASTEXITCODE -ne 0) { throw 'cargo metadata failed' }
    } finally {
        [Console]::OutputEncoding = $before
        Pop-Location
    }
    return ($json -join "`n") | ConvertFrom-Json
}

# Every crate built into (or used to build) the release target that is not part
# of this repository, with the checksum Cargo.lock records for it.
function Get-ThirdPartyCrates($Metadata) {
    $checksums = @{}
    $name = $null
    $version = $null
    foreach ($line in [IO.File]::ReadAllLines((Join-Path $script:RepoRoot 'Cargo.lock'))) {
        if ($line -match '^name = "(.+)"') { $name = $Matches[1] }
        elseif ($line -match '^version = "(.+)"') { $version = $Matches[1] }
        elseif ($line -match '^checksum = "(.+)"') { $checksums["$name $version"] = $Matches[1] }
    }
    $wanted = @{}
    foreach ($node in $Metadata.resolve.nodes) { $wanted[$node.id] = $true }
    $inside = $script:RepoRoot.TrimEnd('\') + '\'
    $list = foreach ($p in $Metadata.packages) {
        if (-not $wanted[$p.id]) { continue }
        # Path crates of this repository (the workspace and its stand-ins) are
        # covered by Stressfield's own licence.
        if (-not $p.source -and $p.manifest_path.StartsWith($inside, [StringComparison]::OrdinalIgnoreCase)) { continue }
        [pscustomobject]@{
            Name       = $p.name
            Version    = $p.version
            Licence    = [string]$p.license
            LicenceFile = [string]$p.license_file
            Folder     = Split-Path $p.manifest_path -Parent
            Repository = [string]$p.repository
            Authors    = @($p.authors)
            Checksum   = [string]$checksums["$($p.name) $($p.version)"]
        }
    }
    return @($list | Sort-Object Name, Version)
}
