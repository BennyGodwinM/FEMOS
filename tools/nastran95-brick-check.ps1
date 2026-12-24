<#
.SYNOPSIS
  Why is NASTRAN-95's CIHEX1 stiff on the solid_block benchmark? Runs the block on
  NASTRAN-95 with finer meshes, 20-node bricks and more integration points.

.DESCRIPTION
  One command, no downloads, no installs. It generates the decks, runs
  solvers\nastran95\nastran95.exe (build it with tools\build-nastran95.ps1) and writes
  docs\nastran95-brick-check.md.

  Model: the one of fixtures\solid_block. Cantilever 100 x 20 x 20, E = 210000,
  nu = 0.3, T1 T2 T3 fixed on every node at x = 0, 100 N downwards on the face x = 100
  as the consistent loads of a uniform shear traction.

  Exit code 0: the 10x2x2 CIHEX1 value reproduces, every run ends and the numbers fit
               the shear-locking explanation.
  Exit code 1: the numbers contradict that explanation.
  Exit code 2: the study could not be made.

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\nastran95-brick-check.ps1
#>
[CmdletBinding()]
param(
    # Scratch folder without spaces.
    [string]$WorkDir = (Join-Path $env:TEMP 'femos-n95-brick'),
    # The folder that holds nastran95.exe and rf.
    [string]$SolverDir,
    # Where the report goes.
    [string]$ReportDir,
    # A run longer than this is stopped. Only the 40x8x8 mesh may be dropped for it.
    [int]$TimeoutSeconds = 330
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'
$invariant = [Globalization.CultureInfo]::InvariantCulture

function Stop-Study([string]$message) {
    Write-Host "Cannot make the study: $message"
    exit 2
}
trap { Stop-Study "$_" }

$repo = Split-Path -Parent $PSScriptRoot
if (-not $SolverDir) { $SolverDir = Join-Path $repo 'solvers\nastran95' }
if (-not $ReportDir) { $ReportDir = Join-Path $repo 'docs' }
$paths = $ExecutionContext.SessionState.Path
$WorkDir = $paths.GetUnresolvedProviderPathFromPSPath($WorkDir)
$SolverDir = $paths.GetUnresolvedProviderPathFromPSPath($SolverDir)
$ReportDir = $paths.GetUnresolvedProviderPathFromPSPath($ReportDir)

if ($WorkDir -match '\s') { Stop-Study "-WorkDir must have no spaces (got $WorkDir)" }
foreach ($need in 'nastran95.exe', 'rf') {
    if (-not (Test-Path -LiteralPath (Join-Path $SolverDir $need))) { Stop-Study "$need is missing in the solver folder" }
}

$load = 100.0
$length = 100.0
$side = 20.0
$young = 210000.0
$poisson = 0.3
$inertia = [Math]::Pow($side, 4) / 12.0
$shearModulus = $young / (2.0 * (1.0 + $poisson))
# Bending plus shear, shear factor 5/6.
$closed = $load * [Math]::Pow($length, 3) / (3.0 * $young * $inertia) +
    $load * $length / ((5.0 / 6.0) * $shearModulus * $side * $side)
$anchor = 0.010511

# --- the deck -------------------------------------------------------------------
function Format-Real([double]$value) {
    $text = $value.ToString('0.0#####', $invariant) -replace '^(-?)0\.', '$1.'
    if ($text.Length -gt 8) { $text = $text.Substring(0, 8) }
    return $text
}

function Add-Card($lines, [string]$name, $fields) {
    $fields = @($fields)
    $at = 0
    $lead = '{0,-8}' -f $name
    do {
        $line = $lead
        for ($k = 0; $k -lt 8; $k++) {
            $text = ''
            if ($at + $k -lt $fields.Count) { $text = "$($fields[$at + $k])" }
            $line += '{0,-8}' -f $text
        }
        $at += 8
        if ($at -lt $fields.Count) {
            $tag = '+C{0}' -f $lines.Count
            $line += $tag
            $lead = '{0,-8}' -f $tag
        }
        $lines.Add($line.TrimEnd())
    } while ($at -lt $fields.Count)
}

# Order 1: CIHEX1 (8 nodes). Order 2: CIHEX2 (20 nodes). Returns the file's lines,
# the four corners of the loaded face and its centre node (0 when there is none).
function New-BlockDeck([int]$nx, [int]$ny, [int]$nz, [int]$order, [int]$nip) {
    $mx = $nx * $order; $my = $ny * $order; $mz = $nz * $order
    $id = @{}
    $grids = New-Object 'System.Collections.Generic.List[string]'
    $fixed = New-Object 'System.Collections.Generic.List[int]'
    $next = 0
    # Numbered cross-section by cross-section, which keeps the matrix band narrow.
    for ($i = 0; $i -le $mx; $i++) {
        for ($k = 0; $k -le $mz; $k++) {
            for ($j = 0; $j -le $my; $j++) {
                # A 20-node brick has no face or volume node.
                if ($order -eq 2 -and (($i % 2) + ($j % 2) + ($k % 2)) -gt 1) { continue }
                $next++
                $id["$i,$j,$k"] = $next
                Add-Card $grids 'GRID' @($next, '', (Format-Real ($length * $i / $mx)),
                    (Format-Real ($side * $j / $my)), (Format-Real ($side * $k / $mz)), '', '456')
                if ($i -eq 0) { $fixed.Add($next) }
            }
        }
    }

    # Connection order, as steps of the node lattice (um/BULK.TXT, CIHEX1 and CIHEX2).
    if ($order -eq 1) {
        $pattern = '000 100 110 010 001 101 111 011'
    } else {
        $pattern = '000 100 200 210 220 120 020 010 001 201 221 021 002 102 202 212 222 122 022 012'
    }
    $offsets = @($pattern -split ' ' | ForEach-Object { , @([int]"$($_[0])", [int]"$($_[1])", [int]"$($_[2])") })

    $elements = New-Object 'System.Collections.Generic.List[string]'
    $element = 0
    for ($a = 0; $a -lt $nx; $a++) {
        for ($b = 0; $b -lt $ny; $b++) {
            for ($c = 0; $c -lt $nz; $c++) {
                $element++
                $nodes = foreach ($o in $offsets) {
                    $id["$($order * $a + $o[0]),$($order * $b + $o[1]),$($order * $c + $o[2])"]
                }
                Add-Card $elements "CIHEX$order" (@($element, 1) + @($nodes))
            }
        }
    }

    # Consistent loads of a uniform traction on a rectangle: each corner takes 1/4 of
    # the face load (8 nodes), or -1/12 and each midside node +1/3 (20 nodes).
    $faceLoad = $load / ($ny * $nz)
    if ($order -eq 1) {
        $unit = $faceLoad / 4.0
        $shares = @(@(0, 0, -1), @(1, 0, -1), @(1, 1, -1), @(0, 1, -1))
    } else {
        $unit = $faceLoad / 12.0
        $shares = @(@(0, 0, 1), @(2, 0, 1), @(2, 2, 1), @(0, 2, 1),
            @(1, 0, -4), @(2, 1, -4), @(1, 2, -4), @(0, 1, -4))
    }
    $weight = @{}
    for ($b = 0; $b -lt $ny; $b++) {
        for ($c = 0; $c -lt $nz; $c++) {
            foreach ($s in $shares) {
                $node = $id["$mx,$($order * $b + $s[0]),$($order * $c + $s[1])"]
                $weight[$node] = [int]$weight[$node] + $s[2]
            }
        }
    }

    $corners = @($id["$mx,0,0"], $id["$mx,$my,0"], $id["$mx,0,$mz"], $id["$mx,$my,$mz"])
    $centre = 0
    if (($my % 2) -eq 0 -and ($mz % 2) -eq 0 -and $id.ContainsKey("$mx,$($my / 2),$($mz / 2)")) {
        $centre = $id["$mx,$($my / 2),$($mz / 2)"]
    }
    $printed = @($corners)
    if ($centre) { $printed += $centre }

    $lines = New-Object 'System.Collections.Generic.List[string]'
    $lines.AddRange([string[]]@(
        'ID    BRICK,CHECK', 'APP   DISPLACEMENT', 'SOL   1,0', 'TIME  60', 'CEND',
        "TITLE = SOLID BLOCK CIHEX$order ${nx}X${ny}X${nz}",
        'MAXLINES = 999999', 'SPC = 1', 'LOAD = 2',
        "SET 1 = $($printed -join ',')", 'DISPLACEMENT = 1', 'BEGIN BULK'))
    $lines.AddRange($grids)
    $lines.AddRange($elements)
    # A blank NIP is NASTRAN-95's default.
    $points = ''
    if ($nip) { $points = $nip }
    Add-Card $lines 'PIHEX' @(1, 1, '', $points)
    Add-Card $lines 'MAT1' @(1, (Format-Real $young), '', (Format-Real $poisson))
    foreach ($node in $fixed) { Add-Card $lines 'SPC1' @(1, '123', $node) }
    foreach ($node in ($weight.Keys | Sort-Object)) {
        Add-Card $lines 'FORCE' @(2, $node, 0, (Format-Real $unit), '.0', '.0', (Format-Real $weight[$node]))
    }
    $lines.Add('ENDDATA')
    return @{ lines = $lines; corners = $corners; centre = $centre }
}

# --- running one deck ------------------------------------------------------------
$env:DIRCTY = '.'
$env:LOGNM = 'nastran.f03'
$env:DBMEM = '12000000'
$env:OCMEM = '2000000'
$env:RFDIR = 'rf'
$unused = @('NPTPNM', 'PLTNM', 'DICTNM', 'PUNCHNM', 'OPTPNM', 'FTN11', 'FTN12')
$unused += 13..21 | ForEach-Object { "FTN$_" }
$unused += 1..10 | ForEach-Object { "SOF$_" }
foreach ($name in $unused) { Set-Item -Path "env:$name" -Value 'none' }

# Returns $null when the run was stopped for taking too long.
function Invoke-Block([string]$name, [int]$nx, [int]$ny, [int]$nz, [int]$order, [int]$nip) {
    $deck = New-BlockDeck $nx $ny $nz $order $nip
    $work = Join-Path $WorkDir $name
    if (Test-Path -LiteralPath $work) { Remove-Item -LiteralPath $work -Recurse -Force -Confirm:$false }
    New-Item -ItemType Directory -Force (Join-Path $work 'rf') | Out-Null
    Copy-Item -Path (Join-Path $SolverDir 'rf\*') -Destination (Join-Path $work 'rf') -Force
    [IO.File]::WriteAllLines((Join-Path $work "$name.inp"), $deck.lines)
    $listing = Join-Path $work "$name.out"
    Write-Host "running $name ..."
    $watch = [Diagnostics.Stopwatch]::StartNew()
    $run = Start-Process -FilePath (Join-Path $SolverDir 'nastran95.exe') -ArgumentList "$name.inp" `
        -WorkingDirectory $work -NoNewWindow -PassThru `
        -RedirectStandardOutput $listing -RedirectStandardError (Join-Path $work 'stderr.txt')
    $null = $run.Handle
    $finished = $run.WaitForExit($TimeoutSeconds * 1000)
    if (-not $finished) { $run.Kill(); $run.WaitForExit() }
    Get-ChildItem -LiteralPath $work -Filter 'scr*' | Remove-Item -Force -Confirm:$false
    Write-Host ('  {0:0} s' -f $watch.Elapsed.TotalSeconds)
    if (-not $finished) { return $null }
    $ended = Select-String -LiteralPath $listing -SimpleMatch '* * * END OF JOB * * *' -Quiet
    $fatal = Select-String -LiteralPath $listing -Pattern '(USER|SYSTEM) FATAL MESSAGE' -Quiet
    if (-not $ended -or $fatal) { Stop-Study "the run $name failed: see $listing" }

    # T3 of the printed grid points: "id G T1 T2 T3 R1 R2 R3".
    $t3 = @{}
    $inTable = $false
    foreach ($line in [IO.File]::ReadLines($listing)) {
        if ($line -match 'D I S P L A C E M E N T\s+V E C T O R') { $inTable = $true; continue }
        if ($inTable -and $line -match '^[01]?\s*(\d+)\s+G\s+(\S+)\s+(\S+)\s+(\S+)') {
            $t3[[int]$Matches[1]] = [double]::Parse($Matches[4], [Globalization.NumberStyles]::Float, $invariant)
        }
    }
    $sum = 0.0
    foreach ($node in $deck.corners) {
        if (-not $t3.ContainsKey($node)) { Stop-Study "no displacement of node $node in $listing" }
        $sum -= $t3[$node]
    }
    $middle = $null
    if ($deck.centre) {
        if (-not $t3.ContainsKey($deck.centre)) { Stop-Study "no displacement of node $($deck.centre) in $listing" }
        $middle = -$t3[$deck.centre]
    }
    return @{ corners = $sum / 4.0; centre = $middle }
}

# --- the other solvers' values, from docs\BENCHMARKS.md --------------------------
$benchmarks = Join-Path $repo 'docs\BENCHMARKS.md'
$known = @()
if (Test-Path -LiteralPath $benchmarks) {
    foreach ($line in [IO.File]::ReadAllLines($benchmarks)) {
        if ($line -match '^\|\s*(Hexa\d+ \S+)\s*\|\s*(calculix|mystran)\s*\|\s*([^|]+?)\s*\|\s*([0-9.]+)\s*\|') {
            $known += @{ mesh = $Matches[1]; solver = $Matches[2]; form = $Matches[3]; value = [double]::Parse($Matches[4], $invariant) }
        }
    }
}
function Get-Known([string]$mesh, [string]$solver) {
    $found = @($known | Where-Object { $_.mesh -eq $mesh -and $_.solver -eq $solver })
    if ($found.Count -eq 0) { return '-' }
    return ($found | ForEach-Object { '{0} {1}' -f $_.form, $_.value.ToString('0.000000', $invariant) }) -join ', '
}

# --- the study -------------------------------------------------------------------
New-Item -ItemType Directory -Force $WorkDir | Out-Null
$cases = @(
    @{ name = 'h8a'; mesh = @(10, 2, 2); order = 1; nip = 0; label = 'CIHEX1, NIP blank (2)' },
    @{ name = 'h8b'; mesh = @(20, 4, 4); order = 1; nip = 0; label = 'CIHEX1, NIP blank (2)' },
    @{ name = 'h8c'; mesh = @(40, 8, 8); order = 1; nip = 0; label = 'CIHEX1, NIP blank (2)' },
    @{ name = 'p2'; mesh = @(10, 2, 2); order = 1; nip = 2; label = 'CIHEX1, NIP 2' },
    @{ name = 'p3'; mesh = @(10, 2, 2); order = 1; nip = 3; label = 'CIHEX1, NIP 3' },
    @{ name = 'p4'; mesh = @(10, 2, 2); order = 1; nip = 4; label = 'CIHEX1, NIP 4' },
    @{ name = 'h20a'; mesh = @(5, 1, 1); order = 2; nip = 0; label = 'CIHEX2, NIP blank (3)' },
    @{ name = 'h20b'; mesh = @(10, 2, 2); order = 2; nip = 0; label = 'CIHEX2, NIP blank (3)' })

$results = @{}
$dropped = $false
foreach ($case in $cases) {
    $m = $case.mesh
    $value = Invoke-Block $case.name $m[0] $m[1] $m[2] $case.order $case.nip
    if ($null -eq $value) {
        if ($case.name -ne 'h8c') { Stop-Study "the run $($case.name) took more than $TimeoutSeconds s" }
        $dropped = $true
        continue
    }
    $results[$case.name] = $value
    if ($case.name -eq 'h8a' -and [Math]::Abs($value.centre - $anchor) -gt 6e-7) {
        Stop-Study "the anchor does not reproduce: CIHEX1 10x2x2 gives $($value.centre), expected $anchor"
    }
}

# --- the judgement ---------------------------------------------------------------
$reference = $results['h20b'].corners
$series = @('h8a', 'h8b', 'h8c' | Where-Object { $results.ContainsKey($_) })
$gaps = @($series | ForEach-Object { $reference - $results[$_].corners })
# Locking is a mesh error: halving the element size must at least halve the gap.
$converges = $true
for ($i = 1; $i -lt $gaps.Count; $i++) {
    if ([Math]::Abs($gaps[$i]) -gt 0.5 * [Math]::Abs($gaps[$i - 1])) { $converges = $false }
}
$c3d20 = @($known | Where-Object { $_.mesh -eq 'Hexa20 10x2x2' -and $_.form -eq 'C3D20' })
if ($c3d20.Count -eq 0) { Stop-Study 'docs\BENCHMARKS.md has no CalculiX C3D20 10x2x2 value' }
$toC3d20 = 100.0 * ($reference / $c3d20[0].value - 1.0)
$agrees = [Math]::Abs($toC3d20) -le 1.0

function Format-Value($v) { if ($null -eq $v) { return '-' }; return ([double]$v).ToString('0.000000', $invariant) }
function Format-Percent([double]$v) { return ($v / $closed * 100.0 - 100.0).ToString('+0.00;-0.00', $invariant) }

$md = New-Object 'System.Collections.Generic.List[string]'
$md.AddRange([string[]]@(
    '<!-- Generated by tools\nastran95-brick-check.ps1. Do not edit. -->',
    '',
    '# NASTRAN-95 8-node brick check',
    '',
    'Generated file, do not edit. Run `tools\nastran95-brick-check.ps1` to write it again.',
    '',
    'Cantilever 100 x 20 x 20, E = 210000, nu = 0.3. T1, T2 and T3 are fixed on the face x = 0.',
    '100 N acts downwards on the face x = 100, as consistent loads of a uniform shear traction.',
    "The closed form (bending plus shear) is $(Format-Value $closed).",
    '',
    'The tip deflection is minus T3, the mean of the four corners of the loaded face.',
    'The centre column is the one node in the middle of that face, where the mesh has one.',
    'The benchmark value 0.010511 is the centre node.',
    'CalculiX and MYSTRAN values are read from `docs/BENCHMARKS.md` (same mesh only, "-" if none).',
    '',
    '| Mesh | NASTRAN-95 element | Tip (corners) | % of closed form | Centre node | CalculiX | MYSTRAN |',
    '|---|---|---|---|---|---|---|'))
foreach ($case in $cases) {
    $mesh = $case.mesh -join 'x'
    $family = 'Hexa8 '
    if ($case.order -eq 2) { $family = 'Hexa20 ' }
    if (-not $results.ContainsKey($case.name)) {
        $md.Add("| $mesh | $($case.label) | dropped (over $TimeoutSeconds s) | - | - | - | - |")
        continue
    }
    $r = $results[$case.name]
    $md.Add("| $mesh | $($case.label) | $(Format-Value $r.corners) | $(Format-Percent $r.corners) | $(Format-Value $r.centre) | $(Get-Known "$family$mesh" 'calculix') | $(Get-Known "$family$mesh" 'mystran') |")
}
$md.Add('')

$steps = ($series | ForEach-Object { Format-Value $results[$_].corners }) -join ', '
$gapText = ($gaps | ForEach-Object { ($_ / $reference * 100.0).ToString('0.00', $invariant) + '%' }) -join ', '
$first = 'Under refinement CIHEX1 gives ' + $steps + '. '
$first += 'It is below CIHEX2 10x2x2 by ' + $gapText + '. '
if ($converges) {
    $first += 'Each halving of the element size at least halves this gap, so CIHEX1 converges. '
} else {
    $first += 'The gap does not halve at each step, so convergence is not shown. '
}
$first += 'The finest CIHEX1 value is ' + (Format-Percent $results[$series[-1]].corners) + '% from the closed form. '
$first += 'CIHEX2 10x2x2 is ' + (Format-Percent $reference) + '% from the closed form and '
$first += $toC3d20.ToString('+0.00;-0.00', $invariant) + '% from CalculiX C3D20 on the same mesh'
if ($agrees) { $first += ', so the two agree. ' } else { $first += ', so the two do not agree. ' }
$nips = @('p2', 'p3', 'p4' | ForEach-Object { Format-Value $results[$_].corners })
$first += "With 2, 3 and 4 integration points CIHEX1 10x2x2 gives $($nips -join ', '). "
if ($converges -and $agrees) {
    $first += 'These numbers fit shear locking of a fully integrated 8-node brick.'
} else {
    $first += 'These numbers do not fit the shear-locking explanation.'
}
$md.Add($first)
if ($dropped) { $md.Add(''); $md.Add('The 40x8x8 mesh was dropped because its run took too long.') }

New-Item -ItemType Directory -Force $ReportDir | Out-Null
[IO.File]::WriteAllLines((Join-Path $ReportDir 'nastran95-brick-check.md'), $md)
$md | ForEach-Object { Write-Host $_ }

if ($converges -and $agrees) { exit 0 }
exit 1
