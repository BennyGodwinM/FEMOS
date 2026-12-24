<#
.SYNOPSIS
  Patch 06 evidence: runs NASA's demonstration problems on NASTRAN-95 built with and
  without patch 06, and compares both with NASA's own listings.

.DESCRIPTION
  One command, no downloads, no installs. It
    1. builds two programs with tools\build-nastran95.ps1: all patches, and all but 06-*
       (about 10 minutes each, side by side);
    2. runs the fixed sample of NASA's demonstration problems below on both;
    3. reads every result table of both listings and of NASA's listing of the same
       problem, and writes docs\nastran95-patch06-evidence.md and .csv.

  Method: a number is identified by its table, the subcase / mode / point / frequency
  heading above it, the identifier at the start of its row and its column. For each table
  the error of a build is the largest |build - NASA| over all numbers both builds and NASA
  print, divided by the largest NASA value of that column. Eigenvector tables are compared
  by magnitude, because the sign of a mode is arbitrary. A build is "closer" when its error
  is smaller by more than 0.001 (0.1% of the column's largest value).

  Exit code 0: every run finished and patch 06 is nowhere further from NASA.
  Exit code 1: the table holds at least one quantity where the unpatched build is closer,
               or a problem that only the unpatched build finishes.
  Exit code 2: the comparison could not be made (a build or a file is missing).

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\nastran95-compare.ps1
#>
[CmdletBinding()]
param(
    [string]$Gfortran,
    [string]$SourceZip,
    # Scratch folder without spaces; everything except the two report files goes here.
    [string]$WorkDir = (Join-Path $env:TEMP 'femos-n95-compare'),
    # Reuse the two programs an earlier run built in -WorkDir.
    [switch]$SkipBuild,
    # Where the two report files go.
    [string]$ReportDir
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
if (-not $Gfortran) {
    $local = Join-Path $repo 'solvers\gcc\mingw64\bin\gfortran.exe'
    if (Test-Path -LiteralPath $local) { $Gfortran = $local }
}
if (-not $SourceZip) { $SourceZip = Join-Path $repo 'solvers\nastran95-src\NASTRAN-95-master.zip' }
if (-not $ReportDir) { $ReportDir = Join-Path $repo 'docs' }
$WorkDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($WorkDir)
$ReportDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($ReportDir)

# The fixed sample: statics, inertia relief, cyclic symmetry, modes, complex modes,
# buckling, frequency response, transient response and heat transfer.
$sample = @(
    'd01011a', 'd01021a', 'd01031a', 'd01041a', 'd01051a', 'd01081a', 'd02011a', 'd14011a',
    'd03011a', 'd03031a', 'd07011a', 'd07021a', 't13022a',
    'd05011a', 'd05021a',
    'd08011a', 'd11011a', 'd11021a',
    'd09011a', 'd09031a', 'd12011a',
    'd01121a', 'd03051a', 'd03061a', 'd09041a', 't01191a', 't01201a')

function Stop-Comparison([string]$message) {
    Write-Host "Cannot compare: $message"
    exit 2
}

if ($WorkDir -match '\s') { Stop-Comparison "-WorkDir must have no spaces (got $WorkDir)" }
if (-not (Test-Path -LiteralPath $SourceZip)) { Stop-Comparison "NASA's source archive is not at $SourceZip" }
New-Item -ItemType Directory -Force $WorkDir | Out-Null

# --- the two builds ------------------------------------------------------------
$variants = @(
    @{ name = 'patched'; skip = $null },
    @{ name = 'unpatched'; skip = '06-*' })
if (-not $SkipBuild) {
    if (-not $Gfortran -or -not (Test-Path -LiteralPath $Gfortran)) { Stop-Comparison 'gfortran was not found: pass -Gfortran <path>' }
    $running = @()
    foreach ($v in $variants) {
        $script = Join-Path $PSScriptRoot 'build-nastran95.ps1'
        $command = "& '$($script -replace "'", "''")' -Gfortran '$($Gfortran -replace "'", "''")' " +
            "-SourceZip '$($SourceZip -replace "'", "''")' -OutDir '$($WorkDir -replace "'", "''")\$($v.name)' " +
            "-BuildDir '$($WorkDir -replace "'", "''")\build-$($v.name)'"
        if ($v.skip) { $command += " -SkipPatch '$($v.skip)'" }
        $encoded = [Convert]::ToBase64String([Text.Encoding]::Unicode.GetBytes("$command; exit `$LASTEXITCODE"))
        $process = Start-Process -FilePath 'powershell.exe' -PassThru -WindowStyle Hidden `
            -ArgumentList '-NoProfile', '-ExecutionPolicy', 'Bypass', '-EncodedCommand', $encoded `
            -RedirectStandardOutput (Join-Path $WorkDir "build-$($v.name).log") `
            -RedirectStandardError (Join-Path $WorkDir "build-$($v.name).err")
        $null = $process.Handle
        $running += @{ name = $v.name; process = $process }
        Write-Host "building the $($v.name) program (log: $WorkDir\build-$($v.name).log)"
    }
    foreach ($r in $running) {
        $r.process.WaitForExit()
        if ($r.process.ExitCode -ne 0) { Stop-Comparison "the $($r.name) build failed: see $WorkDir\build-$($r.name).log" }
    }
}
foreach ($v in $variants) {
    if (-not (Test-Path -LiteralPath (Join-Path $WorkDir "$($v.name)\nastran95.exe"))) {
        Stop-Comparison "there is no $($v.name) program in $WorkDir (run without -SkipBuild)"
    }
}

# --- NASA's decks and listings -------------------------------------------------
$nasa = Join-Path $WorkDir 'nasa'
if (Test-Path -LiteralPath $nasa) { Remove-Item -LiteralPath $nasa -Recurse -Force -Confirm:$false }
New-Item -ItemType Directory -Force $nasa | Out-Null
& "$env:SystemRoot\System32\tar.exe" -xf $SourceZip -C $nasa '*/inp/*' '*/demoout/*'
if ($LASTEXITCODE -ne 0) { Stop-Comparison "tar could not read $SourceZip" }
$root = @(Get-ChildItem -LiteralPath $nasa -Directory)[0].FullName

# --- running one deck ----------------------------------------------------------
$env:DIRCTY = '.'
$env:LOGNM = 'nastran.f03'
$env:DBMEM = '12000000'
$env:OCMEM = '2000000'
$env:RFDIR = 'rf'
$unused = @('NPTPNM', 'PLTNM', 'DICTNM', 'PUNCHNM', 'OPTPNM', 'FTN11', 'FTN12')
$unused += 13..21 | ForEach-Object { "FTN$_" }
$unused += 1..10 | ForEach-Object { "SOF$_" }
foreach ($name in $unused) { Set-Item -Path "env:$name" -Value 'none' }

function Invoke-Deck([string]$variant, [string]$deck) {
    $work = Join-Path $WorkDir "run\$variant\$deck"
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force -Confirm:$false }
    New-Item -ItemType Directory -Force (Join-Path $work 'rf') | Out-Null
    Copy-Item -Path (Join-Path $WorkDir "$variant\rf\*") -Destination (Join-Path $work 'rf') -Force
    Copy-Item -LiteralPath (Join-Path $root "inp\$deck.inp") -Destination (Join-Path $work "$deck.inp")
    $listing = Join-Path $work "$deck.out"
    $run = Start-Process -FilePath (Join-Path $WorkDir "$variant\nastran95.exe") -ArgumentList "$deck.inp" `
        -WorkingDirectory $work -NoNewWindow -PassThru `
        -RedirectStandardOutput $listing -RedirectStandardError (Join-Path $work 'stderr.txt')
    $null = $run.Handle
    $finished = $run.WaitForExit(300000)
    if (-not $finished) { $run.Kill(); $run.WaitForExit() }
    Get-ChildItem -LiteralPath $work -Filter 'scr*' | Remove-Item -Force -Confirm:$false
    $ended = $finished -and (Select-String -LiteralPath $listing -SimpleMatch '* * * END OF JOB * * *' -Quiet)
    $fatal = Select-String -LiteralPath $listing -Pattern '(USER|SYSTEM) FATAL MESSAGE' -Quiet
    return @{ listing = $listing; ok = [bool]($ended -and -not $fatal) }
}

# --- reading a listing ---------------------------------------------------------
$invariant = [Globalization.CultureInfo]::InvariantCulture
$numberPattern = '^-?(\d+\.?\d*|\.\d+)([ED][+-]?\d+)?$'

# Returns an ordered table: "quantity|heading|row|column" -> value.
function Read-Listing([string]$path) {
    $values = New-Object 'System.Collections.Generic.Dictionary[string,double]'
    $seen = New-Object 'System.Collections.Generic.Dictionary[string,int]'
    $quantity = $null
    $part = ''
    $heading = @{}
    $row = $null
    $column = 0
    $polar = $false
    foreach ($raw in [IO.File]::ReadLines($path)) {
        $line = $raw
        if ($line.Length -gt 1 -and ($line[0] -eq '0' -or $line[0] -eq '1') -and $line[1] -eq ' ') { $line = ' ' + $line.Substring(1) }
        $text = $line.Trim()
        if ($text.Length -eq 0) { continue }
        # Page headings carry the deck's title and date, which are not results.
        if ($text -match 'PAGE\s+\d+$') { continue }
        if ($text -ceq '(MAGNITUDE/PHASE)') { $polar = $true; continue }
        if ($text -ceq '(REAL/IMAGINARY)') { $polar = $false; continue }
        # A table title is printed with spaced letters.
        if ($text -cmatch '^([A-Z] {1,4}){5,}[A-Z(]') {
            $title = (($text -split '\s{2,}') | ForEach-Object { $_ -replace ' ', '' }) -join ' '
            if ($title -match 'ECHO|CONTROL|ENDOFJOB|END OF JOB|SEQGP|ENGINEERING DATA|\*') { $quantity = $null; continue }
            if ($title -ne $quantity) { $quantity = $title; $part = '' }
            $row = $null
            continue
        }
        if ($text.StartsWith('***')) { $quantity = $null; continue }
        if ($null -eq $quantity) { continue }
        if ($text -match '(SUBCASE|SUBCOM|SYMCOM)\s+(\d+)\s*$') {
            # A single unnamed subcase is printed as none or as 1: both mean the same.
            if ($Matches[2] -eq '1') { $heading.Remove('subcase') } else { $heading['subcase'] = $Matches[2] }
            continue
        }
        if ($text -match '^(EIGENVALUE|FREQUENCY|TIME|POINT-ID|ELEMENT-ID|LOAD FACTOR)\s*=\s*(\S+)') {
            $heading[$Matches[1]] = $Matches[2]; $row = $null; continue
        }
        if ($text -match '^\(\s*C\s?[A-Z0-9]+.*\)$') { $part = $text -replace '\s', ''; continue }
        $tokens = $text -split '\s+'
        if ($tokens[0] -cmatch $numberPattern) {
            $id = $tokens[0]
            $at = 1
            # Grid / scalar type letter, or the element type of a flux table.
            if ($tokens.Count -gt 1 -and $tokens[1] -cmatch '^[A-Z][A-Z0-9]*$') { $id += $tokens[1]; $at = 2 }
            $indent = $line.Length - $line.TrimStart().Length
            $numbers = @($tokens | Select-Object -Skip $at | Where-Object { $_ -cmatch $numberPattern })
            # A second line of a row (imaginary parts, a second fibre) starts with a
            # value far to the right: it continues the row above.
            if ($null -ne $row -and $indent -gt 16 -and $tokens[0].Contains('.')) {
                $numbers = @($tokens | Where-Object { $_ -cmatch $numberPattern })
            } else {
                $context = ($heading.Keys | Sort-Object | ForEach-Object { "$_=$($heading[$_])" }) -join ','
                $form = ''; if ($polar -and $quantity -match '^COMPLEX') { $form = ' (MAGNITUDE/PHASE)' }
                $row = "$quantity$form$part|$context|$id"
                if ($seen.ContainsKey($row)) { $seen[$row]++; $row = "$row#$($seen[$row])" } else { $seen[$row] = 0 }
                $column = 0
            }
            foreach ($number in $numbers) {
                $parsed = 0.0
                # A margin of safety is printed with one decimal and only when one exists.
                if ($number -cmatch '^-?\d\.\dE[+-]\d\d$') { continue }
                if ([double]::TryParse(($number -replace 'D', 'E'), [Globalization.NumberStyles]::Float, $invariant, [ref]$parsed)) {
                    $values["$row|$column"] = $parsed
                }
                $column++
            }
        }
    }
    return $values
}

# --- comparing -----------------------------------------------------------------
function Format-Number([double]$x) { return $x.ToString('0.000000E+00', $invariant) }
function Format-Error([double]$x) { return $x.ToString('0.0000', $invariant) }

$rows = New-Object Collections.Generic.List[object]
$notes = New-Object Collections.Generic.List[string]
$worse = 0
foreach ($deck in $sample) {
    $reference = Join-Path $root "demoout\$deck.out"
    if (-not (Test-Path -LiteralPath (Join-Path $root "inp\$deck.inp")) -or -not (Test-Path -LiteralPath $reference)) {
        Stop-Comparison "$deck is not in NASA's archive"
    }
    Write-Host "running $deck"
    $patched = Invoke-Deck 'patched' $deck
    $unpatched = Invoke-Deck 'unpatched' $deck
    if (-not $patched.ok -or -not $unpatched.ok) {
        $who = @(); if (-not $patched.ok) { $who += 'patched' }; if (-not $unpatched.ok) { $who += 'unpatched' }
        $notes.Add("$deck`: the $($who -join ' and ') build did not finish without a fatal message.")
        $closer = 'equal (neither finishes)'
        if ($patched.ok) { $closer = 'patched (only it finishes)' }
        if ($unpatched.ok) { $closer = 'unpatched (only it finishes)'; $worse++ }
        $rows.Add([pscustomobject]@{ deck = $deck; quantity = 'run'; nasa = 'ends'
                unpatched = $(if ($unpatched.ok) { 'ends' } else { 'fails' }); patched = $(if ($patched.ok) { 'ends' } else { 'fails' })
                unpatched_error = ''; patched_error = ''; closer = $closer })
        if (-not $patched.ok -or -not $unpatched.ok) { continue }
    }
    $n = Read-Listing $reference
    $p = Read-Listing $patched.listing
    $u = Read-Listing $unpatched.listing

    $tables = New-Object 'System.Collections.Generic.Dictionary[string,System.Collections.Generic.List[string]]'
    $scale = New-Object 'System.Collections.Generic.Dictionary[string,double]'
    $top = New-Object 'System.Collections.Generic.Dictionary[string,double]'
    $missing = 0
    foreach ($key in $n.Keys) {
        $bits = $key.Split('|')
        $table = $bits[0]
        $col = "$table|$($bits[3])"
        $size = [Math]::Abs($n[$key])
        if (-not $scale.ContainsKey($col) -or $size -gt $scale[$col]) { $scale[$col] = $size }
        if (-not $top.ContainsKey($table) -or $size -gt $top[$table]) { $top[$table] = $size }
        if (-not $p.ContainsKey($key) -or -not $u.ContainsKey($key)) { $missing++; continue }
        if (-not $tables.ContainsKey($table)) { $tables[$table] = New-Object 'System.Collections.Generic.List[string]' }
        $tables[$table].Add($key)
    }
    if ($n.Count -eq 0) { $notes.Add("$deck`: no result table was read from NASA's listing.") }
    elseif ($missing -gt 0) { $notes.Add("$deck`: $missing of $($n.Count) numbers of NASA's listing are not in both of ours under the same heading; they are not compared.") }

    foreach ($table in ($tables.Keys | Sort-Object)) {
        $magnitude = $table -match 'EIGENVECTOR'
        $worstP = 0.0; $worstU = 0.0; $show = $null; $apart = -1.0
        foreach ($key in $tables[$table]) {
            $col = "$table|$($key.Split('|')[3])"
            $s = $scale[$col]
            # A column that is rounding noise beside the rest of the table says nothing.
            if ($s -le 1e-5 * $top[$table] -or $s -eq 0) { continue }
            $vn = $n[$key]; $vp = $p[$key]; $vu = $u[$key]
            if ($magnitude) { $vn = [Math]::Abs($vn); $vp = [Math]::Abs($vp); $vu = [Math]::Abs($vu) }
            # Magnitude and phase: columns 6 to 11 are the phases of columns 0 to 5. The
            # phase of a vanishing magnitude is arbitrary, and 360 degrees is no difference.
            $parts = $key.Split('|')
            $at = [int]$parts[3]
            if ($table -match 'MAGNITUDE/PHASE' -and $at -ge 6 -and $at -lt 12) {
                $size = "$($parts[0])|$($parts[1])|$($parts[2])|$($at - 6)"
                $limit = 1e-6 * $scale["$($parts[0])|$($at - 6)"]
                if (-not $n.ContainsKey($size) -or [Math]::Abs($n[$size]) -le $limit) { continue }
                $s = 360.0
                $vp = $vn + [Math]::IEEERemainder($vp - $vn, 360.0)
                $vu = $vn + [Math]::IEEERemainder($vu - $vn, 360.0)
            }
            $ep = [Math]::Abs($vp - $vn) / $s
            $eu = [Math]::Abs($vu - $vn) / $s
            if ($ep -gt $worstP) { $worstP = $ep }
            if ($eu -gt $worstU) { $worstU = $eu }
            # The number shown: where the two builds differ most, else NASA's largest.
            $weight = [Math]::Abs($vp - $vu) / $s + 1e-12 * [Math]::Abs($vn) / $s
            if ($weight -gt $apart) { $apart = $weight; $show = $key }
        }
        if ($null -eq $show) { continue }
        $closer = 'equal'
        if ($worstP -lt $worstU - 0.001) { $closer = 'patched' }
        if ($worstU -lt $worstP - 0.001) { $closer = 'unpatched'; $worse++ }
        $bits = $show.Split('|')
        $rows.Add([pscustomobject]@{ deck = $deck; quantity = $table
                nasa = "$(Format-Number $n[$show])"; unpatched = "$(Format-Number $u[$show])"; patched = "$(Format-Number $p[$show])"
                unpatched_error = (Format-Error $worstU); patched_error = (Format-Error $worstP); closer = $closer })
    }
}

# --- the report ----------------------------------------------------------------
New-Item -ItemType Directory -Force $ReportDir | Out-Null
$utf8 = New-Object Text.UTF8Encoding($false)
$csv = @($rows | ConvertTo-Csv -NoTypeInformation)
[IO.File]::WriteAllText((Join-Path $ReportDir 'nastran95-patch06-evidence.csv'), (($csv -join "`n") + "`n"), $utf8)

$countP = @($rows | Where-Object { $_.closer -like 'patched*' }).Count
$countU = @($rows | Where-Object { $_.closer -like 'unpatched*' }).Count
$countE = $rows.Count - $countP - $countU
$summary = "$($sample.Count) problems, $($rows.Count) quantities: patched closer to NASA in $countP, unpatched closer in $countU, equal in $countE."

$md = New-Object Collections.Generic.List[string]
$md.Add('# NASTRAN-95 patch 06: patched and unpatched against NASA''s listings')
$md.Add('')
$md.Add('Written by `tools\nastran95-compare.ps1` (do not edit). "Unpatched" is built from patches 01 to 05 only. The three value columns show one number of the table: the one where the two builds differ most (NASA''s largest where they do not differ). The error columns are the largest difference from NASA over the whole table, as a fraction of the largest value in its column; eigenvectors are compared by magnitude.')
$md.Add('')
$md.Add("**$summary**")
$md.Add('')
$md.Add('| Deck | Quantity | NASA | Unpatched | Patched | Unpatched error | Patched error | Closer |')
$md.Add('|---|---|---|---|---|---|---|---|')
foreach ($r in $rows) {
    $md.Add("| $($r.deck) | $($r.quantity -replace '\|', '/') | $($r.nasa) | $($r.unpatched) | $($r.patched) | $($r.unpatched_error) | $($r.patched_error) | $($r.closer) |")
}
if ($notes.Count -gt 0) {
    $md.Add('')
    $md.Add('## Notes')
    $md.Add('')
    foreach ($note in $notes) { $md.Add("- $note") }
}
[IO.File]::WriteAllText((Join-Path $ReportDir 'nastran95-patch06-evidence.md'), (($md -join "`n") + "`n"), $utf8)

Write-Host $summary
Write-Host "report: $(Join-Path $ReportDir 'nastran95-patch06-evidence.md')"
if ($worse -gt 0) { exit 1 }
exit 0
