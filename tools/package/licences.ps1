# Writes the licence bundle into <Out>\licences\ and THIRD-PARTY-NOTICES.txt
# into <Out>. Texts come from the crate sources in the cargo registry; where a
# crate's package ships none, the standard text of one of the licences it offers
# is used (tools\package\licence-texts), and the notices say so. A crate for
# which neither exists stops the script.
#
#   powershell -File tools\package\licences.ps1 -Out <folder>
param(
    [string]$Manifest,
    # Where the external programs are; default solvers\.
    [string]$Solvers,
    [Parameter(Mandatory = $true)][string]$Out
)
. (Join-Path $PSScriptRoot 'common.ps1')

$m = Get-Manifest $Manifest $Solvers
$target = $m['package']['target']
$crates = Get-ThirdPartyCrates (Get-CargoMetadata $target)
$bundle = Join-Path $Out 'licences'
New-Item -ItemType Directory -Force $bundle | Out-Null
$Out = (Resolve-Path -LiteralPath $Out).Path
$bundle = Join-Path $Out 'licences'

# What a text must say to count as a licence text.
$looksLikeLicence = 'Permission is hereby granted|Apache License|Boost Software License|UNICODE LICENSE|' +
    'Permission to use, copy, modify|provided .as-is.|CC0 1\.0|free and unencumbered software|' +
    'SIL OPEN FONT LICENSE|UBUNTU FONT LICENCE|Redistribution and use in source and binary'
$standard = @('Apache-2.0', 'BSL-1.0')

$sections = New-Object System.Collections.ArrayList
$supplied = New-Object System.Collections.ArrayList
$failed = New-Object System.Collections.ArrayList
foreach ($c in $crates) {
    $files = @(Get-ChildItem -LiteralPath $c.Folder -File | Where-Object { $_.Name -match '^(licen[cs]e|copying|notice|unlicense|copyright)' })
    $files += @(Get-ChildItem -LiteralPath $c.Folder -Directory | Where-Object { $_.Name -match '^licen[cs]es?$' } |
            ForEach-Object { Get-ChildItem -LiteralPath $_.FullName -File -Recurse })
    if ($c.LicenceFile) { $files += Get-Item -LiteralPath (Join-Path $c.Folder $c.LicenceFile) }
    # Crates that carry fonts keep each font's licence beside it.
    $fonts = Join-Path $c.Folder 'fonts'
    if (Test-Path -LiteralPath $fonts) { $files += @(Get-ChildItem -LiteralPath $fonts -Filter *.txt -File) }
    $files = @($files | Sort-Object FullName -Unique)

    $dest = Join-Path $bundle "rust\$($c.Name)-$($c.Version)"
    New-Item -ItemType Directory -Force $dest | Out-Null
    $names = New-Object System.Collections.ArrayList
    $hasText = $false
    foreach ($f in $files) {
        $name = $f.FullName.Substring($c.Folder.Length + 1).Replace('\', '_')
        Copy-Item -LiteralPath $f.FullName -Destination (Join-Path $dest $name)
        [void]$names.Add($name)
        # Font licences alone do not cover the crate's code.
        if (-not $name.StartsWith('fonts_') -and
            [regex]::IsMatch([IO.File]::ReadAllText($f.FullName), $looksLikeLicence, 'IgnoreCase')) { $hasText = $true }
    }
    $note = ''
    if (-not $hasText) {
        $ids = $c.Licence -split '\s+|\(|\)|/' | Where-Object { $_ }
        $use = $standard | Where-Object { $ids -ccontains $_ } | Select-Object -First 1
        if ($use) {
            Copy-Item -LiteralPath (Join-Path $PSScriptRoot "licence-texts\$use.txt") -Destination (Join-Path $dest "$use.standard.txt")
            [void]$names.Add("$use.standard.txt")
            $note = "The package ships no licence text for its code; the standard $use text is included."
            [void]$supplied.Add("$($c.Name) $($c.Version) [$($c.Licence)]: $use")
        } else {
            [void]$failed.Add("$($c.Name) $($c.Version) [$($c.Licence)]")
        }
    }
    $lines = @("$($c.Name) $($c.Version)", "  licence: $($c.Licence)")
    if ($c.Repository) { $lines += "  source:  $($c.Repository)" }
    if ($c.Authors.Count) { $lines += "  authors: $($c.Authors -join ', ')" }
    $lines += "  texts:   licences\rust\$($c.Name)-$($c.Version)\  ($($names -join ', '))"
    if ($note) { $lines += "  note:    $note" }
    [void]$sections.Add($lines -join "`n")
}
if ($failed.Count) { throw "no licence text for:`n  $($failed -join "`n  ")" }

# The Rust standard library is linked into the program as well.
Push-Location -LiteralPath $script:RepoRoot
try { $sysroot = (& (Get-CargoPath 'rustc') --print sysroot).Trim() } finally { Pop-Location }
$std = Join-Path $bundle 'rust-standard-library'
New-Item -ItemType Directory -Force $std | Out-Null
$copyright = Join-Path $sysroot 'share\doc\rust\COPYRIGHT-library.html'
if (-not (Test-Path -LiteralPath $copyright)) { throw "the toolchain has no $copyright" }
Copy-Item -LiteralPath $copyright -Destination $std
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'licence-texts\Apache-2.0.txt') -Destination $std

Copy-Item -LiteralPath (Join-Path $script:RepoRoot 'LICENSE') -Destination (Join-Path $bundle 'FEMOS-LICENSE.txt')

$fontNotes = New-Object System.Collections.ArrayList
foreach ($font in @(Get-Field $m 'font' @())) {
    Assert-RelativePath $font['dir']
    $from = Join-Path $script:RepoRoot $font['dir']
    foreach ($f in $font['file']) {
        Assert-RelativePath $f['path']
        Assert-File (Join-Path $from $f['path']) $f['sha256'] $null "$($font['name']) $($f['path'])"
    }
    $id = Split-Path $font['dir'] -Leaf
    $dest = Join-Path $bundle "fonts\$id"
    New-Item -ItemType Directory -Force $dest | Out-Null
    foreach ($name in $font['licence_files']) {
        Assert-RelativePath $name
        Copy-Item -LiteralPath (Join-Path $from $name) -Destination $dest
    }
    [void]$fontNotes.Add("$($font['name']) $($font['version'])`n  licence: $($font['licence'])`n  from:    $($font['url'])`n  texts:   licences\fonts\$id\  ($($font['licence_files'] -join ', '))")
}

$programs = New-Object System.Collections.ArrayList
$offer = New-Object System.Collections.ArrayList
foreach ($p in $m['program']) {
    if ($p['group'] -ne 'bundled' -or $p['status'] -ne 'available') { continue }
    $texts = @($p['file'] | Where-Object { $_['role'] -eq 'licence' } | ForEach-Object { "solvers\$($p['dir'])\$($_['path'].Replace('/', '\'))" })
    [void]$programs.Add("$($p['name']) $($p['version'])`n  licence: $($p['licence'])`n  from:    $($p['url'])`n  texts:   $($texts -join "`n           ")")
    if ($p['licence'] -notlike 'GPL*') { continue }
    foreach ($s in @(Get-Field $p 'source' @())) {
        $hash = $s['sha256']
        if (-not $hash) { $hash = 'not recorded yet' }
        [void]$offer.Add("$($p['name']) $($p['version'])`n  $($s['url'])`n  size $($s['size']) bytes, SHA-256 $hash")
    }
}

$rule = '-' * 76

# A modified program says so, shows its notice and says where its source is.
$modified = ''
foreach ($p in $m['program']) {
    if ($p['group'] -ne 'bundled' -or $p['status'] -ne 'available' -or -not (Get-Field $p 'modified')) { continue }
    $modified += "`n$rule`n$($p['name']): a modified version`n$rule`n$($p['modified'])`n`n$($p['notice'])`n"
}
$notice = @"
FEMOS: third-party notices
Target: $target

FEMOS itself is MIT licensed: licences\FEMOS-LICENSE.txt.

$rule
External programs
$rule
These are separate programs that FEMOS runs; they are not linked into it.
They are unmodified except where a section below says otherwise.

$($programs -join "`n`n")
$modified
$rule
Source code of the GPL programs
$rule
The binaries of the programs below are under the GNU General Public License.
Their corresponding source is published at the addresses below, and the source
archives are attached to the FEMOS release this package came from
($($m['package']['url'])/releases). If you cannot get them there, ask through
that address and they will be provided.

$($offer -join "`n`n")

$rule
Libraries built into femos.exe, or used to build it ($($crates.Count) crates)
$rule
Where a crate offers a choice of licences, FEMOS takes it under one whose
text is included.

$($sections -join "`n`n")

$rule
Fonts built into femos.exe
$rule
$($fontNotes -join "`n`n")

$rule
Rust standard library
$rule
MIT or Apache-2.0, with further notices: licences\rust-standard-library\.
The program also contains start-up and runtime code from the toolchain's
self-contained MinGW-w64 and LLVM libraries (mingw-w64 runtime: public domain
and permissive licences; libunwind: Apache-2.0 with LLVM exception).
"@
Write-Text (Join-Path $Out 'THIRD-PARTY-NOTICES.txt') $notice

Write-Host "licence bundle: $($crates.Count) crates, $($supplied.Count) with a standard text supplied, 0 without a text"
$supplied | ForEach-Object { Write-Host "  supplied: $_" }
