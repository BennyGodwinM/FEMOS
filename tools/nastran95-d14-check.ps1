<#
.SYNOPSIS
  Independent check of NASA's demonstration problem d14011a (static analysis with dihedral
  cyclic symmetry) on the bundled NASTRAN-95.

.DESCRIPTION
  One command, no downloads, no installs. It
    1. runs NASA's deck unchanged and tests the displacements of the 12 half segments, ours
       and NASA's 1995 listing, against the mirror symmetry of the problem;
    2. builds the whole 360 degree plate with no cyclic cards, solves it with rigid format 1
       (plain statics) and compares it with the cyclic run at the complete set of harmonics
       (KMAX 3) and with the deck as NASA wrote it (KMAX 2);
    3. if MYSTRAN is present, solves the same full model there with CQUAD4 (reported only);
    4. writes docs\nastran95-d14011a-check.md.

  Exit code 0: our build keeps the symmetry and matches the full model at KMAX 3.
  Exit code 1: it does not.
  Exit code 2: the check could not be made.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\nastran95-d14-check.ps1
#>
[CmdletBinding()]
param(
    [string]$SourceZip,
    # Folder that holds nastran95.exe and rf\.
    [string]$SolverDir,
    [string]$Mystran,
    # Scratch folder without spaces.
    [string]$WorkDir = (Join-Path $env:TEMP 'femos-n95-d14'),
    [string]$ReportDir,
    # Largest accepted difference, as a fraction of the largest value of that component.
    [double]$Tolerance = 1e-5
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

function Stop-Check([string]$message) {
    Write-Host "Cannot check: $message"
    exit 2
}
trap { Stop-Check "$($_.Exception.Message) (line $($_.InvocationInfo.ScriptLineNumber))" }

$repo = Split-Path -Parent $PSScriptRoot
if (-not $SourceZip) { $SourceZip = Join-Path $repo 'solvers\nastran95-src\NASTRAN-95-master.zip' }
if (-not $SolverDir) { $SolverDir = Join-Path $repo 'solvers\nastran95' }
if (-not $Mystran) { $Mystran = Join-Path $repo 'solvers\mystran\mystran-19.0.0-windows-x86_64.exe' }
if (-not $ReportDir) { $ReportDir = Join-Path $repo 'docs' }
$resolve = $ExecutionContext.SessionState.Path
$WorkDir = $resolve.GetUnresolvedProviderPathFromPSPath($WorkDir)
$SolverDir = $resolve.GetUnresolvedProviderPathFromPSPath($SolverDir)
$ReportDir = $resolve.GetUnresolvedProviderPathFromPSPath($ReportDir)
$invariant = [Globalization.CultureInfo]::InvariantCulture

if ($WorkDir -match '\s') { Stop-Check "-WorkDir must have no spaces (got $WorkDir)" }
if (-not (Test-Path -LiteralPath $SourceZip)) { Stop-Check "NASA's source archive is not at $SourceZip" }
$exe = Join-Path $SolverDir 'nastran95.exe'
if (-not (Test-Path -LiteralPath $exe)) { Stop-Check "nastran95.exe is not in $SolverDir (see tools\build-nastran95.ps1)" }
New-Item -ItemType Directory -Force $WorkDir | Out-Null

# --- NASA's deck and listing ----------------------------------------------------
$nasa = Join-Path $WorkDir 'nasa'
if (Test-Path -LiteralPath $nasa) { Remove-Item -LiteralPath $nasa -Recurse -Force -Confirm:$false }
New-Item -ItemType Directory -Force $nasa | Out-Null
& "$env:SystemRoot\System32\tar.exe" -xf $SourceZip -C $nasa 'NASTRAN-95-master/inp/d14011a.inp' 'NASTRAN-95-master/demoout/d14011a.out'
if ($LASTEXITCODE -ne 0) { Stop-Check "tar could not read $SourceZip" }
$deckFile = Join-Path $nasa 'NASTRAN-95-master\inp\d14011a.inp'
$nasaListing = Join-Path $nasa 'NASTRAN-95-master\demoout\d14011a.out'
$deck = @([IO.File]::ReadAllLines($deckFile) | ForEach-Object { $_.TrimEnd() })

# --- running NASTRAN-95 ---------------------------------------------------------
$env:DIRCTY = '.'
$env:LOGNM = 'nastran.f03'
$env:DBMEM = '12000000'
$env:OCMEM = '2000000'
$env:RFDIR = 'rf'
$unused = @('NPTPNM', 'PLTNM', 'DICTNM', 'PUNCHNM', 'OPTPNM', 'FTN11', 'FTN12')
$unused += 13..21 | ForEach-Object { "FTN$_" }
$unused += 1..10 | ForEach-Object { "SOF$_" }
foreach ($name in $unused) { Set-Item -Path "env:$name" -Value 'none' }

function New-RunFolder([string]$name) {
    $work = Join-Path $WorkDir "run\$name"
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force -Confirm:$false }
    New-Item -ItemType Directory -Force $work | Out-Null
    return $work
}

function Invoke-Nastran([string]$name, [string[]]$lines) {
    $work = New-RunFolder $name
    New-Item -ItemType Directory -Force (Join-Path $work 'rf') | Out-Null
    Copy-Item -Path (Join-Path $SolverDir 'rf\*') -Destination (Join-Path $work 'rf') -Force
    [IO.File]::WriteAllLines((Join-Path $work "$name.inp"), $lines, [Text.Encoding]::ASCII)
    $listing = Join-Path $work "$name.out"
    $run = Start-Process -FilePath $exe -ArgumentList "$name.inp" -WorkingDirectory $work -NoNewWindow -PassThru `
        -RedirectStandardOutput $listing -RedirectStandardError (Join-Path $work 'stderr.txt')
    $null = $run.Handle
    $finished = $run.WaitForExit(300000)
    if (-not $finished) { $run.Kill(); $run.WaitForExit() }
    Get-ChildItem -LiteralPath $work -Filter 'scr*' | Remove-Item -Force -Confirm:$false
    if (-not $finished -or -not (Select-String -LiteralPath $listing -SimpleMatch '* * * END OF JOB * * *' -Quiet) -or
        (Select-String -LiteralPath $listing -Pattern '(USER|SYSTEM) FATAL MESSAGE' -Quiet)) {
        Stop-Check "NASTRAN-95 did not finish the run '$name': see $listing"
    }
    return $listing
}

# --- reading displacement tables ------------------------------------------------
# Returns "subcase|grid" -> six numbers. Only the displacement tables are read.
function Read-Displacements([string]$path, [int]$subcases, [int]$gridsEach) {
    $table = @{}
    $subcase = 1
    $inside = $false
    foreach ($line in [IO.File]::ReadLines($path)) {
        if ($line -cmatch 'SUBCASE\s+(\d+)\s*$') { $subcase = [int]$Matches[1] }
        if ($line -cmatch 'D I S P L A C E M E N T\s+V E C T O R') { $inside = $true; continue }
        if ($line -cmatch '(L O A D\s+V E C T O R|F O R C E S|S T R E S S)') { $inside = $false; continue }
        if (-not $inside) { continue }
        if ($line -cmatch '^0?\s+(\d+)\s+G\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s*$') {
            $six = New-Object 'double[]' 6
            for ($i = 0; $i -lt 6; $i++) { $six[$i] = [double]::Parse($Matches[$i + 2], $invariant) }
            $table["$subcase|$($Matches[1])"] = $six
        }
    }
    if ($table.Count -ne $subcases * $gridsEach) {
        Stop-Check "read $($table.Count) displacement rows from $path, expected $($subcases * $gridsEach)"
    }
    return $table
}

# --- the geometry, taken from NASA's deck ---------------------------------------
$radii = @()
foreach ($r in 1..6) {
    $card = @($deck | Where-Object { $_ -cmatch "^GRID\s+$($r)0\s" })
    if ($card.Count -ne 1) { Stop-Check "the deck has no single GRID $($r)0 card" }
    $radii += (($card[0] -split '\s+')[2])
}
function Get-Card([string]$pattern) {
    $found = @($deck | Where-Object { $_ -cmatch $pattern })
    if ($found.Count -eq 0) { Stop-Check "the deck has no card matching $pattern" }
    return $found
}
function Format-Fields([object[]]$fields) {
    $text = ''
    foreach ($f in $fields) {
        if ("$f".Length -gt 8) { throw "field too long: $f" }
        $text += "$f".PadRight(8)
    }
    return $text.TrimEnd()
}
# Full model grid numbers: ring (1 outer .. 6 inner) and angle index 0..23, 15 degrees apart.
function Get-FullId([int]$ring, [int]$angle) { return 100 * $ring + (($angle % 24) + 24) % 24 }

# Bars on each radial line at 0, 60, ... 300 degrees: one from the right half of the segment
# that starts there and one from the left half (the mirror image) of the segment that ends there.
$barsPerLine = 2

function New-FullDeck([bool]$forMystran) {
    $out = New-Object Collections.Generic.List[string]
    if ($forMystran) {
        $out.Add('SOL 101'); $out.Add('CEND')
    } else {
        $out.Add('ID    D14FULL,NASTRAN'); $out.Add('APP   DISPLACEMENT'); $out.Add('SOL   1,0')
        $out.Add('TIME  15'); $out.Add('CEND')
    }
    $out.Add('TITLE    = FULL 360 DEGREE MODEL OF NASA PROBLEM D14-01-1A')
    $out.Add('SPC = 101'); $out.Add('LOAD = 102')
    if ($forMystran) { $out.Add('DISPLACEMENT(PRINT) = ALL') } else { $out.Add('OUTPUT'); $out.Add('   DISP = ALL') }
    $out.Add('BEGIN BULK')
    foreach ($line in (Get-Card '^(CORD2C|\+C1)')) { $out.Add($line) }
    foreach ($ring in 1..6) {
        foreach ($a in 0..23) {
            $out.Add((Format-Fields 'GRID', (Get-FullId $ring $a), 1, $radii[$ring - 1], ($a * 15).ToString('0.0', $invariant), '.0', 1))
        }
    }
    $quad = 'CQUAD2'; if ($forMystran) { $quad = 'CQUAD4' }
    $loaded = @()
    $eid = 1000
    foreach ($ring in 1..5) {
        foreach ($a in 0..23) {
            $out.Add((Format-Fields $quad, $eid, 1, (Get-FullId $ring $a), (Get-FullId $ring ($a + 1)),
                    (Get-FullId ($ring + 1) ($a + 1)), (Get-FullId ($ring + 1) $a)))
            # Segment 2 is 60 to 120 degrees: angle indices 4 to 7.
            if ($a -ge 4 -and $a -lt 8) { $loaded += $eid }
            $eid++
        }
    }
    $bar = 1
    foreach ($line in 0..5) {
        foreach ($copy in 1..$barsPerLine) {
            foreach ($ring in 1..5) {
                $out.Add((Format-Fields 'CBAR', $bar, 1, (Get-FullId $ring (4 * $line)), (Get-FullId ($ring + 1) (4 * $line)), '.0', '.0', '1.', 1))
                $bar++
            }
        }
    }
    for ($i = 0; $i -lt $loaded.Count; $i += 6) {
        $out.Add((Format-Fields (@('PLOAD2', 102, '200.') + $loaded[$i..([Math]::Min($i + 5, $loaded.Count - 1))])))
    }
    # The deck's constraints: 12346 on the outer ring, 126 on every grid.
    foreach ($a in 0..23) { $out.Add((Format-Fields 'SPC1', 110, 12346, (Get-FullId 1 $a))) }
    foreach ($ring in 1..6) { foreach ($a in 0..23) { $out.Add((Format-Fields 'SPC1', 112, 126, (Get-FullId $ring $a))) } }
    foreach ($line in (Get-Card '^SPCADD')) { $out.Add($line) }
    if ($forMystran) {
        # The deck's MAT1, PBAR and thickness, written without the blank inside a number.
        $out.Add((Format-Fields 'MAT1', 1, '1.06+7', '', '.325', '2.59-4', '12.9-6'))
        $out.Add((Format-Fields 'PBAR', 1, 1, '1.8-3', '5.4-7', '5.4-7', '1.0-6'))
        $out.Add((Format-Fields 'PSHELL', 1, 1, '.01', 1))
    } else {
        foreach ($line in (Get-Card '^(MAT1|PBAR|\+PB1|PQUAD2)')) { $out.Add($line) }
    }
    $out.Add('ENDDATA')
    return $out.ToArray()
}

# --- cyclic results against the mirror conditions -------------------------------
$componentName = @('T1', 'T2', 'T3', 'R1', 'R2', 'R3')
$gridIds = @(foreach ($r in 1..6) { foreach ($j in 0..2) { 10 * $r + $j } })

function Get-Subcase([int]$segment, [string]$half) {
    $s = (($segment - 1) % 6 + 6) % 6 + 1
    if ($half -eq 'R') { return 2 * $s - 1 } else { return 2 * $s }
}

# Largest |a - sign * b| over the listed (subcase, grid, component) triples.
function Get-Residual($table, $pairs) {
    $worst = 0.0; $where = '-'
    foreach ($p in $pairs) {
        $a = $table["$($p.s1)|$($p.g)"][$p.c]
        if ($null -eq $p.s2) { $d = [Math]::Abs($a) }
        else { $d = [Math]::Abs($a - $p.sign * $table["$($p.s2)|$($p.g)"][$p.c]) }
        if ($d -gt $worst) { $worst = $d; $where = "subcase $($p.s1), grid $($p.g) $($componentName[$p.c])" }
    }
    return @{ value = $worst; where = $where }
}

# Conditions. s2 = $null means "the value itself is zero".
$conditions = New-Object Collections.Generic.List[object]
function Add-Condition([string]$name, $pairs) { $conditions.Add(@{ name = $name; pairs = @($pairs) }) }

Add-Condition 'R1 = 0 at the theta = 30 grids, subcases 3 and 4' $(
    foreach ($s in 3, 4) { foreach ($r in 1..6) { @{ s1 = $s; s2 = $null; g = 10 * $r + 2; c = 3; sign = 1 } } })
Add-Condition 'R2 at grid 11: subcase 3 = subcase 4' @(@{ s1 = 3; s2 = 4; g = 11; c = 4; sign = 1 })
foreach ($pair in @(@(3, 4), @(1, 6), @(2, 5), @(7, 12), @(8, 11), @(9, 10))) {
    Add-Condition "mirror pair: subcase $($pair[0]) = subcase $($pair[1]), all grids and components" $(
        foreach ($g in $gridIds) { foreach ($c in 0..5) { @{ s1 = $pair[0]; s2 = $pair[1]; g = $g; c = $c; sign = 1 } } })
}
# Continuity: where two half segments share grids, they must give the same physical motion.
# The left half is a mirror image, so R1 changes sign.
Add-Condition 'continuity at theta = 30 (right and left half of one segment)' $(
    foreach ($n in 1..6) { foreach ($r in 1..6) { foreach ($c in 2..4) {
        $sign = 1; if ($c -eq 3) { $sign = -1 }
        @{ s1 = (Get-Subcase $n 'R'); s2 = (Get-Subcase $n 'L'); g = 10 * $r + 2; c = $c; sign = $sign } } } })
Add-Condition 'continuity at theta = 0 (segment n right half and segment n-1 left half)' $(
    foreach ($n in 1..6) { foreach ($r in 1..6) { foreach ($c in 2..4) {
        $sign = 1; if ($c -eq 3) { $sign = -1 }
        @{ s1 = (Get-Subcase $n 'R'); s2 = (Get-Subcase ($n - 1) 'L'); g = 10 * $r; c = $c; sign = $sign } } } })

# --- cyclic results against the full model --------------------------------------
# Segment n: right half at theta = 60(n-1) + local, left half at theta = 60n - local.
# In the left half (mirror image) R1 and R3 and T2 have the opposite sign.
$leftSign = @(1, -1, 1, -1, 1, -1)

function Compare-WithFull($cyclic, $full) {
    $scale = New-Object 'double[]' 6
    foreach ($six in $full.Values) { foreach ($c in 0..5) { $scale[$c] = [Math]::Max($scale[$c], [Math]::Abs($six[$c])) } }
    $worst = New-Object 'double[]' 6
    $where = @('-', '-', '-', '-', '-', '-')
    foreach ($n in 1..6) {
        foreach ($half in 'R', 'L') {
            $s = Get-Subcase $n $half
            foreach ($r in 1..6) {
                foreach ($j in 0..2) {
                    $angle = 4 * ($n - 1) + $j
                    if ($half -eq 'L') { $angle = 4 * $n - $j }
                    $id = Get-FullId $r $angle
                    foreach ($c in 0..5) {
                        $expected = $full["1|$id"][$c]
                        if ($half -eq 'L') { $expected *= $leftSign[$c] }
                        $d = [Math]::Abs($cyclic["$s|$(10 * $r + $j)"][$c] - $expected)
                        if ($d -gt $worst[$c]) { $worst[$c] = $d; $where[$c] = "subcase $s, grid $(10 * $r + $j)" }
                    }
                }
            }
        }
    }
    $relative = 0.0
    foreach ($c in 0..5) {
        if ($worst[$c] -eq 0) { continue }
        if ($scale[$c] -eq 0) { $relative = [double]::PositiveInfinity } else { $relative = [Math]::Max($relative, $worst[$c] / $scale[$c]) }
    }
    return @{ worst = $worst; scale = $scale; where = $where; relative = $relative }
}

# --- the runs --------------------------------------------------------------------
Write-Host "running NASA's deck unchanged (KMAX 2)"
$kmaxCard = @($deck | Where-Object { $_ -cmatch '^PARAM\s+KMAX\s+2\b' })
if ($kmaxCard.Count -ne 1) { Stop-Check 'the deck has no single PARAM KMAX 2 card' }
$k2 = Read-Displacements (Invoke-Nastran 'cyclick2' $deck) 12 18
Write-Host 'running the cyclic deck with KMAX 3 (all harmonics of 6 segments)'
$deck3 = @($deck | ForEach-Object { $_ -creplace '^(PARAM\s+KMAX\s+)2\b', '${1}3' })
$k3 = Read-Displacements (Invoke-Nastran 'cyclick3' $deck3) 12 18
Write-Host 'running the cyclic deck with no KMAX card (the default is all harmonics)'
$deckAll = @($deck | Where-Object { $_ -cnotmatch '^PARAM\s+KMAX\s' })
$kAll = Read-Displacements (Invoke-Nastran 'cyclicall' $deckAll) 12 18
Write-Host 'running the full 360 degree model (rigid format 1)'
$full = Read-Displacements (Invoke-Nastran 'full' (New-FullDeck $false)) 1 144
$reference = Read-Displacements $nasaListing 12 18

# The same component scale for both listings: the largest value in the full model.
$fit3 = Compare-WithFull $k3 $full
$fit2 = Compare-WithFull $k2 $full
$fitNasa = Compare-WithFull $reference $full
$allVsThree = 0.0
foreach ($key in $k3.Keys) { foreach ($c in 0..5) { $allVsThree = [Math]::Max($allVsThree, [Math]::Abs($k3[$key][$c] - $kAll[$key][$c])) } }

$largest = 0.0
foreach ($c in 0..5) { $largest = [Math]::Max($largest, $fit3.scale[$c]) }
$symmetry = @()
$symmetryPass = $true
foreach ($condition in $conditions) {
    $ours = Get-Residual $k2 $condition.pairs
    $theirs = Get-Residual $reference $condition.pairs
    if ($ours.value -gt $Tolerance * $largest) { $symmetryPass = $false }
    $symmetry += @{ name = $condition.name; ours = $ours; theirs = $theirs }
}
$fullPass = $fit3.relative -le $Tolerance

# Without any assumption about which subcase is which: for each of NASA's subcases, the closest
# of our 12 half segments (KMAX 2), with R1 taken as it is or with its sign reversed.
$matching = @()
foreach ($s in 1..12) {
    $best = [double]::PositiveInfinity; $at = 0; $atSign = 1
    foreach ($t in 1..12) {
        foreach ($sign in 1, -1) {
            $worstHere = 0.0
            foreach ($g in $gridIds) {
                foreach ($c in 2, 3, 4) {
                    $f = 1; if ($c -eq 3) { $f = $sign }
                    $worstHere = [Math]::Max($worstHere, [Math]::Abs($reference["$s|$g"][$c] - $f * $k2["$t|$g"][$c]) / $fit3.scale[$c])
                }
            }
            if ($worstHere -lt $best) { $best = $worstHere; $at = $t; $atSign = $sign }
        }
    }
    $matching += @{ nasa = $s; ours = $at; sign = $atSign; difference = $best }
}

# --- MYSTRAN, a second opinion (never gating) ------------------------------------
$mystranNote = 'MYSTRAN was not found, so this part was skipped.'
$fitMystran = $null
if (Test-Path -LiteralPath $Mystran) {
    Write-Host 'running the full model in MYSTRAN'
    try {
        $work = New-RunFolder 'mystran'
        [IO.File]::WriteAllLines((Join-Path $work 'full.bdf'), (New-FullDeck $true), [Text.Encoding]::ASCII)
        $empty = Join-Path $work 'stdin.txt'
        [IO.File]::WriteAllText($empty, '')
        $run = Start-Process -FilePath $Mystran -ArgumentList 'full.bdf' -WorkingDirectory $work -NoNewWindow -PassThru `
            -RedirectStandardInput $empty -RedirectStandardOutput (Join-Path $work 'stdout.txt') -RedirectStandardError (Join-Path $work 'stderr.txt')
        $null = $run.Handle
        if (-not $run.WaitForExit(300000)) { $run.Kill(); throw 'it did not finish in 300 s' }
        if (-not (Select-String -LiteralPath (Join-Path $work 'stdout.txt') -SimpleMatch 'MYSTRAN terminated normally' -Quiet)) { throw 'it did not end normally' }
        # F06 row: grid, coordinate system, six numbers.
        $other = @{}
        $inside = $false
        foreach ($line in [IO.File]::ReadLines((Join-Path $work 'full.F06'))) {
            if ($line -cmatch 'D I S P L A C E M E N T S') { $inside = $true; continue }
            if ($inside -and $line -cmatch '^\s+(\d+)\s+\d+\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s+(\S+)\s*$') {
                $six = New-Object 'double[]' 6
                $gridId = $Matches[1]
                for ($i = 0; $i -lt 6; $i++) { $six[$i] = [double]::Parse($Matches[$i + 2], $invariant) }
                $other["1|$gridId"] = $six
            }
        }
        if ($other.Count -ne 144) { throw "read $($other.Count) displacement rows, expected 144" }
        $fitMystran = @{ T3 = 0.0; R1 = 0.0; R2 = 0.0 }
        foreach ($pick in @(@('T3', 2), @('R1', 3), @('R2', 4))) {
            $c = $pick[1]
            foreach ($key in $full.Keys) {
                $fitMystran[$pick[0]] = [Math]::Max($fitMystran[$pick[0]], [Math]::Abs($other[$key][$c] - $full[$key][$c]) / $fit3.scale[$c])
            }
        }
    } catch {
        $mystranNote = "MYSTRAN gave no result: $($_.Exception.Message)."
    }
}

# --- the report ------------------------------------------------------------------
function Format-Value([double]$x) { return $x.ToString('0.000000', $invariant) }
function Format-Small([double]$x) { if ($x -eq 0) { return '0' }; return $x.ToString('0.0E+00', $invariant) }
function Format-Percent([double]$x) { return (100 * $x).ToString('0.00', $invariant) + '%' }

$md = New-Object Collections.Generic.List[string]
$md.Add('# NASA demonstration problem d14011a: which displacements are right')
$md.Add('')
$md.Add('Written by `tools\nastran95-d14-check.ps1`. Do not edit: run the script again.')
$md.Add('')
$md.Add('The problem is a circular plate of 6 segments with pressure on segment 2 only, solved with dihedral cyclic symmetry (rigid format 14). "Ours" is the bundled NASTRAN-95. "NASA" is the 1995 listing shipped with the source.')
$md.Add('')
$md.Add('## How the half segments lie')
$md.Add('')
$md.Add('- Segment n covers theta = 60(n-1) to 60n degrees. Segment 2 is 60 to 120.')
$md.Add('- Right half (subcase 2n-1): theta = 60(n-1) + local theta. Left half (subcase 2n): theta = 60n - local theta.')
$md.Add('- The left half is a mirror image. Its T2, R1 and R3 have the opposite sign to the global cylindrical components. T1, T3 and R2 keep their sign.')
$md.Add("- The full model has $barsPerLine bars on top of each other on each of the 6 segment boundaries: one from each half segment that meets there. There are $(6 * $barsPerLine * 5) CBARs, 120 CQUAD2 and 144 grids.")
$md.Add('- Structure and load are mirror-symmetric about theta = 90, the middle of segment 2.')
$md.Add('')
$md.Add('## Symmetry conditions, deck unchanged (KMAX 2)')
$md.Add('')
$md.Add("Largest absolute difference of each condition. A correct result gives zero to print precision. The script accepts up to $(Format-Small ($Tolerance * $largest)).")
$md.Add('')
$md.Add('| Condition | Ours | NASA | NASA is worst at |')
$md.Add('|---|---|---|---|')
foreach ($row in $symmetry) {
    $md.Add("| $($row.name) | $(Format-Small $row.ours.value) | $(Format-Small $row.theirs.value) | $($row.theirs.where) |")
}
$md.Add('')
$md.Add('## The numbers that differ')
$md.Add('')
$md.Add('| Value | Ours, KMAX 2 | NASA | Ours, KMAX 3 | Full model |')
$md.Add('|---|---|---|---|---|')
# subcase, grid, component, full model angle index, sign
foreach ($pick in @(@(3, 11, 4, 5, 1), @(4, 11, 4, 7, 1), @(3, 62, 3, 6, 1), @(4, 62, 3, 6, -1), @(3, 20, 2, 4, 1))) {
    $key = "$($pick[0])|$($pick[1])"; $c = $pick[2]
    $ring = [Math]::Floor($pick[1] / 10)
    $md.Add("| subcase $($pick[0]), grid $($pick[1]), $($componentName[$c]) | $(Format-Value $k2[$key][$c]) | $(Format-Value $reference[$key][$c]) | $(Format-Value $k3[$key][$c]) | $(Format-Value ($pick[4] * $full["1|$(Get-FullId $ring $pick[3])"][$c])) |")
}
$md.Add('')
$md.Add('## Cyclic runs against the full model')
$md.Add('')
$md.Add('Largest difference over all 18 grids of all 12 half segments. The percentage is relative to the largest value of that component in the full model.')
$md.Add('')
$md.Add('| Component | Largest in full model | Ours, KMAX 3 | Ours, KMAX 2 | NASA listing (KMAX 2) |')
$md.Add('|---|---|---|---|---|')
foreach ($c in 0..5) {
    $cells = @()
    foreach ($fit in $fit3, $fit2, $fitNasa) {
        $cell = Format-Small $fit.worst[$c]
        if ($fit.scale[$c] -gt 0 -and $fit.worst[$c] -gt 0) { $cell += " ($(Format-Percent ($fit.worst[$c] / $fit.scale[$c])))" }
        $cells += $cell
    }
    $md.Add("| $($componentName[$c]) | $(Format-Value $fit3.scale[$c]) | $($cells[0]) | $($cells[1]) | $($cells[2]) |")
}
$md.Add('')
$md.Add("KMAX 3 is the complete set of harmonics for 6 segments. NASTRAN User's Manual, section 2.14.5: the default is all, which is NSEGS/2 for an even number of segments. A run with no KMAX card differs from the KMAX 3 run by at most $(Format-Small $allVsThree).")
$md.Add('')
$md.Add('## Does any NASA subcase match any of our half segments?')
$md.Add('')
$md.Add('This does not depend on how subcases are assigned to positions. Each NASA subcase is compared with all 12 of ours (KMAX 2), with R1 of either sign. The difference is the largest over T3, R1 and R2 of all 18 grids.')
$md.Add('')
$md.Add('| NASA subcase | Closest of ours | R1 sign | Largest difference |')
$md.Add('|---|---|---|---|')
foreach ($m in $matching) {
    $signText = 'same'; if ($m.sign -lt 0) { $signText = 'reversed' }
    $md.Add("| $($m.nasa) | $($m.ours) | $signText | $(Format-Percent $m.difference) |")
}
$md.Add('')
$md.Add('## MYSTRAN, a second opinion')
$md.Add('')
if ($null -eq $fitMystran) {
    $md.Add($mystranNote)
} else {
    $md.Add('The same full model in MYSTRAN with CQUAD4. The element is different from CQUAD2, so only rough agreement is expected. This part does not decide the result.')
    $md.Add('')
    $md.Add('| Component | Largest difference from the NASTRAN-95 full model |')
    $md.Add('|---|---|')
    foreach ($name in 'T3', 'R1', 'R2') { $md.Add("| $name | $(Format-Percent $fitMystran[$name]) |") }
}
$md.Add('')
$md.Add('## Conclusion')
$md.Add('')
$sentences = @()
if ($symmetryPass) { $sentences += 'With the deck unchanged, our build satisfies every symmetry and continuity condition above.' }
else { $sentences += 'With the deck unchanged, our build does NOT satisfy every symmetry condition above.' }
$broken = @($symmetry | Where-Object { $_.theirs.value -gt $Tolerance * $largest }).Count
$sentences += "NASA's listing breaks $broken of the $($symmetry.Count) conditions."
if ($fullPass) { $sentences += "At KMAX 3 our cyclic run matches the full model, which uses no cyclic symmetry: the largest difference is $(Format-Percent $fit3.relative) of the component." }
else { $sentences += "At KMAX 3 our cyclic run does NOT match the full model: the largest difference is $(Format-Percent $fit3.relative) of the component." }
$sentences += "At KMAX 2, as the deck asks, ours differs from the full model by up to $(Format-Percent $fit2.relative) and NASA's listing by up to $(Format-Percent $fitNasa.relative)."
$sentences += 'KMAX 2 leaves out one harmonic, so it is not expected to equal the full model.'
$unmatched = @($matching | Where-Object { $_.difference -gt $Tolerance })
if ($unmatched.Count -gt 0) { $sentences += "NASA's subcases $(($unmatched | ForEach-Object { $_.nasa }) -join ', ') match none of our half segments, so relabelling the subcases does not explain the difference." }
$sentences += 'These numbers do not show why the 1995 listing differs.'
$md.Add($sentences -join ' ')
New-Item -ItemType Directory -Force $ReportDir | Out-Null
$report = Join-Path $ReportDir 'nastran95-d14011a-check.md'
[IO.File]::WriteAllText($report, (($md -join "`n") + "`n"), (New-Object Text.UTF8Encoding($false)))

Write-Host ($sentences -join ' ')
Write-Host "report: $report"
if ($symmetryPass -and $fullPass) { exit 0 }
exit 1
