# Runs the OpenCourant (or OpenRadioss) chain on a deck written here and compares
# with a closed form: Starter, Engine, th_to_csv. A bar 100 x 10 x 10 of eight
# bricks, held at x = 0 and to axial motion, Poisson's ratio zero, starts with
# 1000 mm/s along x. Its tip swings as a triangular wave: back through zero at
# 2 L / c, peak v0 L / c (the lumped mesh rounds the peak by about 5%).
# FEMOS has no translator for this solver yet; this deck is the proven start.
#
#   tools\opencourant-smoke.ps1 [-Solver solvers\openradioss\OpenCourant] [-Keep]
#
# Exit code 0 when both numbers are within their limits, 1 otherwise, 2 when
# the solver is not there.
param(
    [string]$Solver = (Join-Path $PSScriptRoot '..\solvers\openradioss\OpenCourant'),
    [switch]$Keep
)
$ErrorActionPreference = 'Stop'
if (-not (Test-Path (Join-Path $Solver 'exec\starter_win64.exe'))) {
    Write-Output "SKIPPED: no exec\starter_win64.exe under $Solver"
    exit 2
}
$oc = (Resolve-Path $Solver).Path
$Out = Join-Path ([IO.Path]::GetTempPath()) ("femos_opencourant_" + [Guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $Out | Out-Null
$inv = [Globalization.CultureInfo]::InvariantCulture
function F20([double]$v) { $v.ToString('0.0#########E+00', $inv).PadLeft(20) }
function I10([int]$v) { "$v".PadLeft(10) }
$n = 8; $L = 100.0; $s = 10.0
$t = New-Object System.Text.StringBuilder
function Add([string]$line) { [void]$t.AppendLine($line) }
Add '#RADIOSS STARTER'
Add '/BEGIN'
Add 'bar'
Add ((I10 2022) + (I10 0))
Add ('Mg'.PadLeft(20) + 'mm'.PadLeft(20) + 's'.PadLeft(20))
Add ('Mg'.PadLeft(20) + 'mm'.PadLeft(20) + 's'.PadLeft(20))
Add '/TITLE'
Add 'bar with an initial velocity'
Add '/MAT/LAW1/1'
Add 'steel'
Add (F20 7.85e-9)
Add ((F20 210000) + (F20 0))
Add '/PROP/SOLID/1'
Add 'solid'
Add ((I10 14) + (I10 0))
Add ''
Add ''
Add '/PART/1'
Add 'bar'
Add ((I10 1) + (I10 1))
Add '/NODE'
$yz = @(@(0, 0), @($s, 0), @($s, $s), @(0, $s))
for ($i = 0; $i -le $n; $i++) {
    for ($k = 0; $k -lt 4; $k++) {
        Add ((I10 (4 * $i + $k + 1)) + (F20 ($L * $i / $n)) + (F20 $yz[$k][0]) + (F20 $yz[$k][1]))
    }
}
Add '/BRICK/1'
for ($i = 0; $i -lt $n; $i++) {
    $line = I10 ($i + 1)
    for ($k = 1; $k -le 8; $k++) { $line += I10 (4 * $i + $k) }
    Add $line
}
Add '/GRNOD/NODE/1'
Add 'root'
Add ((1..4 | ForEach-Object { I10 $_ }) -join '')
Add '/GRNOD/NODE/2'
Add 'all'
$ids = 1..(4 * ($n + 1))
for ($i = 0; $i -lt $ids.Count; $i += 10) {
    Add (($ids[$i..([math]::Min($i + 9, $ids.Count - 1))] | ForEach-Object { I10 $_ }) -join '')
}
Add '/GRNOD/NODE/3'
Add 'moving'
$ids = 5..(4 * ($n + 1))
for ($i = 0; $i -lt $ids.Count; $i += 10) {
    Add (($ids[$i..([math]::Min($i + 9, $ids.Count - 1))] | ForEach-Object { I10 $_ }) -join '')
}
Add '/BCS/1'
Add 'root held'
Add ('   111 000' + (I10 0) + (I10 1))
Add '/BCS/2'
Add 'axial motion only'
Add ('   011 000' + (I10 0) + (I10 3))
Add '/INIVEL/TRA/1'
Add 'start'
Add ((F20 1000) + (F20 0) + (F20 0) + (I10 3) + (I10 0))
Add '/TH/NODE/1'
Add 'tip'
Add 'DX        VX'
Add ((I10 (4 * $n + 1)) + (I10 0) + 'tip')
Add '/END'
[IO.File]::WriteAllText((Join-Path $Out 'bar_0000.rad'), $t.ToString(), [Text.Encoding]::ASCII)
$e = @'
/RUN/bar/1
1.0E-4
/TFILE
1.0E-7
/ANIM/DT
0 2.0E-5
/ANIM/VECT/DISP
/PRINT/-10
'@
[IO.File]::WriteAllText((Join-Path $Out 'bar_0001.rad'), $e + "`r`n", [Text.Encoding]::ASCII)

$env:OPENCOURANT_PATH = $oc
$env:RAD_CFG_PATH = "$oc\hm_cfg_files"
$env:RAD_H3D_PATH = "$oc\extlib\h3d\lib\win64"
$env:KMP_STACKSIZE = '400m'
$env:OMP_NUM_THREADS = '1'
$env:PATH = "$oc\extlib\hm_reader\win64;$oc\extlib\intelOneAPI_runtime\win64;$env:PATH"
Push-Location $Out
try {
    $ErrorActionPreference = 'Continue'
    & "$oc\exec\starter_win64.exe" -i bar_0000.rad -np 1 > starter.log 2>&1
    if ($LASTEXITCODE -ne 0 -or -not (Select-String -Path starter.log -Pattern 'NORMAL TERMINATION' -Quiet)) {
        Write-Output "FAILED: Starter (see $Out\starter.log)"; exit 1
    }
    & "$oc\exec\engine_win64.exe" -i bar_0001.rad > engine.log 2>&1
    if ($LASTEXITCODE -ne 0 -or -not (Select-String -Path engine.log -Pattern 'NORMAL TERMINATION' -Quiet)) {
        Write-Output "FAILED: Engine (see $Out\engine.log)"; exit 1
    }
    & "$oc\exec\th_to_csv_win64.exe" barT01 > th.log 2>&1
    if (-not (Test-Path barT01.csv)) { Write-Output "FAILED: th_to_csv (see $Out\th.log)"; exit 1 }
    # Columns: time, 23 global values, then the tip's DX and VX.
    $rows = Get-Content barT01.csv | Select-Object -Skip 1 | ForEach-Object {
        $f = $_.Split(',')
        [pscustomobject]@{ t = [double]::Parse($f[0], $inv); d = [double]::Parse($f[24], $inv) }
    }
    $c = [math]::Sqrt(210000 / 7.85e-9)
    $peak = ($rows | Measure-Object -Property d -Maximum).Maximum
    $back = $null
    $seen = $false
    for ($i = 0; $i -lt $rows.Count - 1; $i++) {
        if ($rows[$i].d -eq $peak) { $seen = $true }
        if ($seen -and $rows[$i].d -gt 0 -and $rows[$i + 1].d -le 0) {
            $back = $rows[$i].t + ($rows[$i + 1].t - $rows[$i].t) * $rows[$i].d / ($rows[$i].d - $rows[$i + 1].d)
            break
        }
    }
    $ok = $true
    function Check([string]$name, $value, [double]$reference, [double]$limit) {
        if ($null -eq $value) { Write-Output "FAILED: $name was not found"; $script:ok = $false; return }
        $e = 100 * ($value / $reference - 1)
        $line = '{0}: {1:E5} against {2:E5}, {3:+0.00;-0.00}% (limit {4}%)' -f $name, $value, $reference, $e, $limit
        if ([math]::Abs($e) -gt $limit) { $line = "FAILED: $line"; $script:ok = $false }
        Write-Output $line
    }
    Check 'tip back through zero, 2 L / c (s)' $back (2 * $L / $c) 1.0
    Check 'tip peak, v0 L / c (mm)' $peak (1000 * $L / $c) 6.0
    if ($ok) { Write-Output 'OK' } else { exit 1 }
}
finally {
    Pop-Location
    if ($Keep) { Write-Output "kept: $Out" } else { Remove-Item -Recurse -Force $Out -ErrorAction SilentlyContinue }
}