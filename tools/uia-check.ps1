<#
.SYNOPSIS
  Presses FEMOS's buttons through Windows UI Automation, as a screen reader or
  an automation client would, and checks that an analysis runs.

.DESCRIPTION
  The in-process harness (app\src\testing) proves the interface against egui's
  own accessibility tree. This script proves the last step: what Windows itself
  is told. It starts the real program on the cantilever plate with its own
  settings file and data folder (nothing of the user's is read or written), then

    1. waits for the accessibility tree;
    2. presses "Analysis Manager...", "Analyze" and, in the confirmation that
       lies on top of the manager, "Run it", each by its Invoke pattern;
    3. before each press asks Windows what is at the centre of the button (the
       hit test) and requires the answer to be that button;
    4. waits for the result selector to appear and reads the largest translation
       from the program's log;
    5. checks that no element on screen reports bounds outside the window.

  A window opens while it runs (about ten seconds). It is not brought to the
  front by this script. If another program's window covers a button, the hit
  test of that button is skipped and said so; what covers it is not read.

  Exit code 0: every step passed.
  Exit code 1: a step failed.
  Exit code 2: the check could not be made (no program, no solvers, no fixture).

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\uia-check.ps1
#>
[CmdletBinding()]
param(
    # The program to test. Default: the release build if there is one, else the debug build.
    [string]$Exe,
    # Folder of the solvers.
    [string]$Solvers,
    # Scratch folder for the settings file and the data folder.
    [string]$WorkDir = (Join-Path $env:TEMP 'femos-uia-check'),
    # The largest translation the cantilever must show (MYSTRAN).
    [string]$Expect = '4.6719'
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
function Stop-Check([string]$message) {
    Write-Host "Cannot check: $message"
    exit 2
}
if (-not $Exe) {
    foreach ($candidate in 'target\release\femos.exe', 'target\debug\femos.exe') {
        $path = Join-Path $repo $candidate
        if (Test-Path -LiteralPath $path) { $Exe = $path; break }
    }
}
if (-not $Exe -or -not (Test-Path -LiteralPath $Exe)) { Stop-Check 'no femos.exe: build it, or pass -Exe <path>' }
if (-not $Solvers) { $Solvers = Join-Path $repo 'solvers' }
if (-not (Test-Path -LiteralPath (Join-Path $Solvers 'mystran'))) { Stop-Check "no MYSTRAN under $Solvers" }
$deck = Join-Path $repo 'fixtures\plate_cantilever\plate_cantilever_static.bdf'
if (-not (Test-Path -LiteralPath $deck)) { Stop-Check "the fixture is missing: $deck" }

$WorkDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($WorkDir)
if (Test-Path -LiteralPath $WorkDir) { Remove-Item -LiteralPath $WorkDir -Recurse -Force -Confirm:$false }
New-Item -ItemType Directory -Force (Join-Path $WorkDir 'data') | Out-Null

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$Scope = [System.Windows.Automation.TreeScope]
$Everything = [System.Windows.Automation.Condition]::TrueCondition

$arguments = @("`"$deck`"", '--solvers', "`"$Solvers`"", '--settings', "`"$(Join-Path $WorkDir 'settings.json')`"",
    '--data', "`"$(Join-Path $WorkDir 'data')`"")
$process = Start-Process -FilePath $Exe -ArgumentList $arguments -PassThru -WorkingDirectory $repo
$ofProcess = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, $process.Id)
$failures = New-Object Collections.Generic.List[string]

# The program's window, looked up afresh: the tree is built on first request.
function Get-Window {
    foreach ($top in $A::RootElement.FindAll($Scope::Children, $ofProcess)) {
        if ($top.Current.FrameworkId -eq 'AccessKit') { return $top }
    }
    return $null
}

function Find-Named([string]$name, [int]$seconds, [switch]$Prefix) {
    $deadline = (Get-Date).AddSeconds($seconds)
    do {
        $window = Get-Window
        if ($window) {
            if ($Prefix) {
                foreach ($e in $window.FindAll($Scope::Descendants, $Everything)) {
                    if ($e.Current.Name -like "$name*") { return $e }
                }
            } else {
                $byName = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)
                $e = $window.FindFirst($Scope::Descendants, $byName)
                if ($e) { return $e }
            }
        }
        Start-Sleep -Milliseconds 400
    } while ((Get-Date) -lt $deadline)
    return $null
}

function Invoke-Button([string]$name) {
    $button = Find-Named $name 30
    if (-not $button) { throw "there is no element named '$name'" }
    if ($button.Current.ControlType -ne [System.Windows.Automation.ControlType]::Button) {
        throw "'$name' is a $($button.Current.ControlType.ProgrammaticName), not a button"
    }
    if (-not $button.Current.IsEnabled) { throw "'$name' is disabled" }
    $invoke = $null
    if (-not $button.TryGetCurrentPattern([System.Windows.Automation.InvokePattern]::Pattern, [ref]$invoke)) {
        throw "'$name' cannot be invoked"
    }
    $r = $button.Current.BoundingRectangle
    $centre = New-Object System.Windows.Point(($r.X + $r.Width / 2), ($r.Y + $r.Height / 2))
    $hit = $A::FromPoint($centre)
    if ($hit.Current.ProcessId -ne $process.Id) {
        Write-Host "  '$name': hit test skipped, another program's window covers the button"
    } elseif ($hit.Current.Name -ne $name) {
        throw "the hit test at the centre of '$name' answers '$($hit.Current.Name)'"
    } else {
        Write-Host "  '$name': hit test answers the button"
    }
    $invoke.Invoke()
    Write-Host "  '$name': invoked"
}

try {
    if (-not (Find-Named 'File' 60)) { throw 'no accessibility tree after 60 s' }
    Write-Host "window: $((Get-Window).Current.Name)"
    Invoke-Button 'Analysis Manager...'
    Invoke-Button 'Analyze'
    Invoke-Button 'Run it'
    if (-not (Find-Named 'Vec: Total Translation' 90 -Prefix)) { throw 'no result selector 90 s after "Run it"' }
    Write-Host '  the result selector is shown'
    if (Find-Named 'Run it' 1) { $failures.Add('the confirmation is still open after the run') }

    $log = Get-ChildItem -LiteralPath (Join-Path $WorkDir 'data\logs') -Filter *.log | Select-Object -First 1
    $line = $null
    if ($log) { $line = Select-String -LiteralPath $log.FullName -Pattern 'largest translation (\S+)' | Select-Object -Last 1 }
    if (-not $line) { $failures.Add('the log names no largest translation') }
    elseif ($line.Matches[0].Groups[1].Value -ne $Expect) {
        $failures.Add("largest translation $($line.Matches[0].Groups[1].Value), expected $Expect")
    } else { Write-Host "  largest translation $Expect" }

    $window = Get-Window
    $frame = $window.Current.BoundingRectangle
    $shown = 0
    $outside = 0
    foreach ($e in $window.FindAll($Scope::Descendants, $Everything)) {
        $r = $e.Current.BoundingRectangle
        if ($r.IsEmpty -or $e.Current.IsOffscreen) { continue }
        $shown++
        if ($r.X -lt $frame.X - 1 -or $r.Y -lt $frame.Y - 1 -or $r.Right -gt $frame.Right + 1 -or $r.Bottom -gt $frame.Bottom + 1) {
            $outside++
            if ($outside -le 5) { Write-Host "  outside the window: '$($e.Current.Name)' at $r" }
        }
    }
    Write-Host "  $shown elements on screen, $outside with bounds outside the window"
    if ($outside -gt 0) { $failures.Add("$outside elements report bounds outside the window") }
} catch {
    $failures.Add($_.Exception.Message)
} finally {
    if (-not $process.HasExited) { Stop-Process -Id $process.Id -Force -Confirm:$false }
}

if ($failures.Count -gt 0) {
    foreach ($f in $failures) { Write-Host "FAILED: $f" }
    exit 1
}
Write-Host 'OK: Windows UI Automation presses the buttons and the analysis runs.'
exit 0
