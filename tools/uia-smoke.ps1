<#
.SYNOPSIS
  Walks through FEMOS's menus, dialogs, calculators, Script pane and results
  through Windows UI Automation and reports PASS, FAIL or SKIPPED for each step.

.DESCRIPTION
  A wider companion to uia-check.ps1. It starts the real program several times
  on the cantilever plate, each time with its own settings file and data folder
  under the work folder (nothing of the user's is read or written), and

    1. opens every top-level menu and its submenus, lists the entries and
       closes the menu again;
    2. opens the dialogs and panes that the menus lead to without a file
       dialog, checks their controls and bounds, and closes them;
    3. runs two strength calculators on their example inputs, changes one
       input and checks that the result changes;
    4. runs a one-line script in the Script pane and reads its output;
    5. runs the analysis as uia-check.ps1 does and picks another result vector;
    6. starts on a STEP fixture, meshes it with Gmsh and reads the node and
       element counts.

  Only UI Automation patterns are used (Invoke, Toggle, SelectionItem, Value,
  ExpandCollapse).
  No keys are sent, the mouse is not moved and no window is brought to the
  front. A window opens each time the program is started. Only the processes
  this script started are stopped, by their process id.

  Lines that start with "note:" are oddities seen on the way; they do not fail
  a step.

  Exit code 0: no step failed (steps may have been skipped).
  Exit code 1: a step failed.
  Exit code 2: the check could not be made (no program, no solvers, no fixture,
  no accessibility tree).

.EXAMPLE
  powershell -NoProfile -ExecutionPolicy Bypass -File tools\uia-smoke.ps1
#>
[CmdletBinding()]
param(
    # The program to test. Default: the release build if there is one, else the debug build.
    [string]$Exe,
    # Folder of the solvers.
    [string]$Solvers,
    # Scratch folder for the settings files and the data folders.
    [string]$WorkDir = (Join-Path $env:TEMP 'femos-uia-smoke')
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
$Exe = (Resolve-Path -LiteralPath $Exe).Path
if (-not $Solvers) { $Solvers = Join-Path $repo 'solvers' }
if (-not (Test-Path -LiteralPath (Join-Path $Solvers 'mystran'))) { Stop-Check "no MYSTRAN under $Solvers" }
$deck = Join-Path $repo 'fixtures\plate_cantilever\plate_cantilever_static.bdf'
if (-not (Test-Path -LiteralPath $deck)) { Stop-Check "the fixture is missing: $deck" }
$step = Join-Path $repo 'fixtures\step-gmsh\bar.step'
if (-not (Test-Path -LiteralPath $step)) { Stop-Check "the fixture is missing: $step" }

$WorkDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($WorkDir)
New-Item -ItemType Directory -Force $WorkDir | Out-Null

Add-Type -AssemblyName UIAutomationClient, UIAutomationTypes
$A = [System.Windows.Automation.AutomationElement]
$Scope = [System.Windows.Automation.TreeScope]
$CT = [System.Windows.Automation.ControlType]
$Everything = [System.Windows.Automation.Condition]::TrueCondition
$Interactive = 'Button', 'CheckBox', 'ComboBox', 'Spinner', 'Edit', 'RadioButton', 'Slider', 'Hyperlink', 'TabItem'

$script:process = $null
$script:ofProcess = $null
$script:run = 0
$steps = New-Object Collections.Generic.List[object]
$notes = New-Object Collections.Generic.List[string]

function Add-Step([string]$name, [string]$result, [string]$detail = '') {
    $steps.Add((New-Object PSObject -Property @{ Name = $name; Result = $result; Detail = $detail }))
    Write-Host ("{0,-7} {1}{2}" -f $result, $name, $(if ($detail) { ": $detail" } else { '' }))
}
function Add-Note([string]$text) {
    if (-not $notes.Contains($text)) {
        $notes.Add($text)
        Write-Host "  note: $text"
    }
}

# ---------------------------------------------------------------- the program

function Start-Program([string[]]$extra, [string]$file = $deck) {
    $script:run++
    $folder = Join-Path $WorkDir "run-$($script:run)"
    if (Test-Path -LiteralPath $folder) { Remove-Item -LiteralPath $folder -Recurse -Force -Confirm:$false }
    New-Item -ItemType Directory -Force (Join-Path $folder 'data') | Out-Null
    $script:folder = $folder
    $arguments = @("`"$file`"", '--solvers', "`"$Solvers`"", '--settings', "`"$(Join-Path $folder 'settings.json')`"",
        '--data', "`"$(Join-Path $folder 'data')`"") + $extra
    $script:process = Start-Process -FilePath $Exe -ArgumentList $arguments -PassThru -WorkingDirectory $repo
    $script:ofProcess = New-Object System.Windows.Automation.PropertyCondition($A::ProcessIdProperty, $script:process.Id)
    if (-not (Wait-Until { (Get-Window) -and (Find-Named 'File') } 60)) { throw 'no accessibility tree after 60 s' }
}

function Stop-Program {
    if ($script:process -and -not $script:process.HasExited) {
        Stop-Process -Id $script:process.Id -Force -Confirm:$false
        $null = $script:process.WaitForExit(10000)
    }
}

function Wait-Until([scriptblock]$test, [double]$seconds = 10) {
    $deadline = (Get-Date).AddSeconds($seconds)
    do {
        if (& $test) { return $true }
        Start-Sleep -Milliseconds 250
    } while ((Get-Date) -lt $deadline)
    return $false
}

# The program's window, looked up afresh: the tree is built on first request.
function Get-Window {
    foreach ($top in $A::RootElement.FindAll($Scope::Children, $script:ofProcess)) {
        if ($top.Current.FrameworkId -eq 'AccessKit') { return $top }
    }
    return $null
}

# ------------------------------------------------------------------- the tree

function Get-Kind($element) { $element.Current.ControlType.ProgrammaticName -replace 'ControlType\.', '' }

function Find-All($from, $type) {
    if (-not $from) { $from = Get-Window }
    $condition = $Everything
    if ($type) { $condition = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $CT::$type) }
    return @($from.FindAll($Scope::Descendants, $condition))
}

function Find-Named([string]$name, [string]$type, $from) {
    if (-not $from) { $from = Get-Window }
    if (-not $from) { return $null }
    $condition = New-Object System.Windows.Automation.PropertyCondition($A::NameProperty, $name)
    if ($type) {
        $ofType = New-Object System.Windows.Automation.PropertyCondition($A::ControlTypeProperty, $CT::$type)
        $condition = New-Object System.Windows.Automation.AndCondition($condition, $ofType)
    }
    return $from.FindFirst($Scope::Descendants, $condition)
}

function Get-Pattern($element, [string]$pattern) {
    $found = $null
    $id = ("System.Windows.Automation.$($pattern)Pattern" -as [type])::Pattern
    if ($element.TryGetCurrentPattern($id, [ref]$found)) { return $found }
    return $null
}

function Invoke-Element($element) {
    $name = $element.Current.Name
    if (-not $element.Current.IsEnabled) { throw "'$name' is disabled" }
    $pattern = Get-Pattern $element 'Invoke'
    if ($pattern) { $pattern.Invoke() }
    else {
        $pattern = Get-Pattern $element 'Toggle'
        if (-not $pattern) { throw "'$name' offers neither Invoke nor Toggle" }
        $pattern.Toggle()
    }
    Start-Sleep -Milliseconds 500
}

function Press([string]$name, [string]$type) {
    if (-not (Wait-Until { Find-Named $name $type } 10)) { throw "there is no element named '$name'" }
    Invoke-Element (Find-Named $name $type)
}

function Get-Names {
    $set = @{}
    foreach ($e in (Find-All $null $null)) { $set["$(Get-Kind $e)|$($e.Current.Name)"] = 1 }
    return $set
}

# Elements under $from (default: the window) that report bounds outside the window.
function Get-Outside($from) {
    $frame = (Get-Window).Current.BoundingRectangle
    $bad = @()
    foreach ($e in (Find-All $from $null)) {
        $r = $e.Current.BoundingRectangle
        if ($r.IsEmpty -or $e.Current.IsOffscreen) { continue }
        if ($r.X -lt $frame.X - 1 -or $r.Y -lt $frame.Y - 1 -or $r.Right -gt $frame.Right + 1 -or $r.Bottom -gt $frame.Bottom + 1) {
            $bad += "'$($e.Current.Name)' ($(Get-Kind $e))"
        }
    }
    return $bad
}

# ---------------------------------------------------------------------- menus

# The first Menu element is the menu bar; the ones after it are open popups.
function Get-Popups {
    $all = @(Find-All $null 'Menu')
    if ($all.Count -le 1) { return @() }
    return @($all[1..($all.Count - 1)])
}

function Open-Menu([string]$top) {
    $bar = @(Find-All $null 'Menu')[0]
    $button = Find-Named $top 'Button' $bar
    if (-not $button) { throw "the menu bar has no '$top'" }
    Invoke-Element $button
    if (-not (Wait-Until { @(Get-Popups).Count -ge 1 } 5)) { throw "the menu '$top' did not open" }
}

function Close-Menu([string]$top) {
    if (@(Get-Popups).Count -eq 0) { return $true }
    $bar = @(Find-All $null 'Menu')[0]
    Invoke-Element (Find-Named $top 'Button' $bar)
    return (Wait-Until { @(Get-Popups).Count -eq 0 } 5)
}

function Get-Entries {
    $popup = @(Get-Popups)[-1]
    return @(Find-All $popup $null | Where-Object { 'Button', 'CheckBox' -contains (Get-Kind $_) })
}

# Opens a submenu of the open popup; returns once another popup is there.
function Open-Submenu([string]$name) {
    $before = @(Get-Popups).Count
    $item = Find-Named $name 'Button' (@(Get-Popups)[-1])
    if (-not $item) { throw "there is no submenu '$name'" }
    Invoke-Element $item
    if (-not (Wait-Until { @(Get-Popups).Count -gt $before } 5)) { throw "the submenu '$name' did not open" }
}

$submenus = @{
    File     = 'Import', 'Export', 'Recent'
    Tools    = 'Toolbars', 'Script'
    Geometry = 'Curve - Arc', 'Solid'
    Model    = 'Coord Sys', 'Node', 'Element', 'Material', 'Property', 'Load', 'Constraint', 'Analysis', 'Output'
    List     = @('Output')
    View     = 'Panes', 'Orientation', 'Render Style', 'Show', 'Pick', 'Results Display'
    Window   = @('Load Layout')
}

function Test-Menu([string]$top) {
    $lines = @()
    $problems = @()
    Open-Menu $top
    $entries = Get-Entries
    $names = @($entries | ForEach-Object { $_.Current.Name })
    if ($names.Count -eq 0) { $problems += 'no entries' }
    if (@($names | Where-Object { -not "$_".Trim() }).Count) { $problems += 'an entry has no name' }
    $lines += "    $top ($($names.Count)): $($names -join ' | ')"
    $total = $names.Count
    $subs = @()
    if ($submenus.ContainsKey($top)) { $subs = @($submenus[$top]) }
    foreach ($sub in $subs) {
        try {
            if (@(Get-Popups).Count -eq 0) { Open-Menu $top }
            Open-Submenu $sub
            $inner = @(Get-Entries | ForEach-Object { $_.Current.Name })
            if ($inner.Count -eq 0) { $problems += "submenu '$sub' is empty" }
            if (@($inner | Where-Object { -not "$_".Trim() }).Count) { $problems += "submenu '$sub' has an unnamed entry" }
            $lines += "    $top > $sub ($($inner.Count)): $($inner -join ' | ')"
        } catch { $problems += $_.Exception.Message }
        if (-not (Close-Menu $top)) { $problems += 'the menu did not close' }
    }
    if (-not (Close-Menu $top)) { $problems += 'the menu did not close' }
    $lines | ForEach-Object { Write-Host $_ }
    if ($problems.Count) { Add-Step "menu $top" 'FAIL' ($problems -join '; ') }
    else { Add-Step "menu $top" 'PASS' "$total entries, $($subs.Count) submenus" }
}

# -------------------------------------------------------------------- dialogs

# Opens a menu entry, checks what appears and closes it. $path: menu, [submenu], entry.
function Test-Dialog([string[]]$path) {
    $label = 'dialog ' + ($path -join ' > ')
    try {
        $windowsBefore = @(Find-All $null 'Window' | ForEach-Object { $_.Current.Name })
        $before = Get-Names
        Open-Menu $path[0]
        for ($i = 1; $i -lt $path.Count - 1; $i++) { Open-Submenu $path[$i] }
        $item = Find-Named $path[-1] $null (@(Get-Popups)[-1])
        if (-not $item) { throw "the menu has no entry '$($path[-1])'" }
        if (-not $item.Current.IsEnabled) {
            $null = Close-Menu $path[0]
            Add-Step $label 'SKIPPED' 'the entry is disabled with this model'
            return
        }
        Invoke-Element $item
        Start-Sleep -Milliseconds 400
        $null = Close-Menu $path[0]
        $new = @(Find-All $null 'Window' | Where-Object { $windowsBefore -notcontains $_.Current.Name })
        $problems = @()
        if ($new.Count -gt 0) {
            $window = $new[-1]
            $title = $window.Current.Name
            $area = $window
            $what = "window '$title'"
            $controls = @(Find-All $window $null | Where-Object { $Interactive -contains (Get-Kind $_) })
        } else {
            # Not a window: a pane or a form inside one. Look at what is new.
            $area = $null
            $title = $null
            $added = @(Find-All $null $null | Where-Object { -not $before.ContainsKey("$(Get-Kind $_)|$($_.Current.Name)") })
            $controls = @($added | Where-Object { $Interactive -contains (Get-Kind $_) })
            if ($controls.Count -eq 0) {
                if (Find-All $null 'Text' | Where-Object { $_.Current.Name -like '*There is no unsaved work to recover.*' }) {
                    Add-Step $label 'SKIPPED' 'no dialog: there is nothing to recover in a new data folder (said in Messages)'
                    return
                }
                throw 'no new window and no new controls appeared'
            }
            $what = 'controls inside a pane'
        }
        $named = @($controls | Where-Object { "$($_.Current.Name)".Trim() })
        if ($named.Count -eq 0) { $problems += 'no named controls' }
        $unnamed = $controls.Count - $named.Count
        if ($unnamed -gt 0) { Add-Note "$label has $unnamed unnamed control(s)" }
        $outside = @(Get-Outside $area)
        if ($outside.Count) { $problems += "$($outside.Count) element(s) outside the window, first $($outside[0])" }

        # Close it again.
        $closed = $false
        if ($title -ne $null) {
            foreach ($way in 'Close', 'Cancel', 'Close window') {
                $button = Find-Named $way 'Button' $window
                if ($button -and $button.Current.IsEnabled) {
                    Invoke-Element $button
                    $closed = Wait-Until { -not (Find-Named $title 'Window') } 5
                    $what += ", closed by '$way'"
                    break
                }
            }
        } else {
            foreach ($way in 'Cancel', 'Close', 'Close Meshing Toolbox', 'Close Entity Editor', 'Close PostProcessing') {
                $button = @($controls | Where-Object { $_.Current.Name -eq $way }) + @(Find-Named $way 'Button') |
                    Where-Object { $_ } | Select-Object -First 1
                if ($button -and $button.Current.IsEnabled) {
                    Invoke-Element $button
                    $closed = $true
                    $what += ", closed by '$way'"
                    break
                }
            }
        }
        if (-not $closed) { $problems += 'it could not be closed by a Close or Cancel button' }
        if ($problems.Count) { Add-Step $label 'FAIL' "$what; $($problems -join '; ')" }
        else { Add-Step $label 'PASS' "$what, $($named.Count) named controls" }
    } catch {
        $message = $_.Exception.Message
        try { $null = Close-Menu $path[0] } catch { }
        Add-Step $label 'FAIL' $message
    }
}

# With two windows open, every field should still be named after its own label.
function Test-FieldNames {
    $label = 'field names with two windows open'
    try {
        Press 'Analysis Manager...' 'Button'
        Press 'Point...' 'Button'
        if (-not (Wait-Until { Find-Named 'Point' 'Window' } 5)) { throw 'the Point window did not open' }
        $spinners = @(Find-All (Find-Named 'Point' 'Window') 'Spinner' | ForEach-Object { $_.Current.Name }) -join ', '
        $logNamed = @(Find-All $null 'Edit' | Where-Object { $_.Current.Name -match '^\d\d:\d\d:\d\d' })
        $problems = @()
        if ($spinners -ne 'Location X, Location Y, Location Z') { $problems += "the Point window's spinners are named $spinners" }
        if ($logNamed.Count) { $problems += "$($logNamed.Count) Edit field(s) are named after a Messages log line" }
        if ($problems.Count) { Add-Step $label 'FAIL' ($problems -join '; ') }
        else { Add-Step $label 'PASS' }
    } catch { Add-Step $label 'FAIL' $_.Exception.Message }
}

# A combo box opens and closes through ExpandCollapsePattern.
function Test-Expand {
    $label = 'expand and collapse a ComboBox'
    try {
        if (-not (Wait-Until { Find-Named 'Calculator' 'ComboBox' } 10)) { throw "there is no ComboBox 'Calculator'" }
        $state = { (Get-Pattern (Find-Named 'Calculator' 'ComboBox') 'ExpandCollapse').Current.ExpandCollapseState.ToString() }
        $before = @(Find-All $null $null).Count
        (Get-Pattern (Find-Named 'Calculator' 'ComboBox') 'ExpandCollapse').Expand()
        if (-not (Wait-Until { (& $state) -eq 'Expanded' } 5)) { throw "Expand() left it $(& $state)" }
        if (@(Find-All $null $null).Count -le $before) { throw 'no list appeared' }
        (Get-Pattern (Find-Named 'Calculator' 'ComboBox') 'ExpandCollapse').Collapse()
        if (-not (Wait-Until { (& $state) -eq 'Collapsed' } 5)) { throw "Collapse() left it $(& $state)" }
        Add-Step $label 'PASS' "'Calculator': Expanded, then Collapsed"
    } catch { Add-Step $label 'FAIL' $_.Exception.Message }
}

# Picks another entry from the 'Calculator' list and reads the shown value.
function Test-Choose([string]$other) {
    $label = 'choose a calculator from its selector'
    try {
        $combo = { Find-Named 'Calculator' 'ComboBox' }
        if (-not (Wait-Until { & $combo } 10)) { throw "there is no ComboBox 'Calculator'" }
        $old = (Get-Pattern (& $combo) 'Value').Current.Value
        if ($old -eq $other) { throw "the selector already shows '$other'" }
        $before = Get-Names
        (Get-Pattern (& $combo) 'ExpandCollapse').Expand()
        # The list entry is an element of this name that was not there before.
        $entry = {
            Find-All $null $null | Where-Object {
                $_.Current.Name -eq $other -and -not $before.ContainsKey("$(Get-Kind $_)|$other")
            } | Select-Object -First 1
        }
        if (-not (Wait-Until { & $entry } 5)) { throw "the list has no new entry '$other'" }
        $found = & $entry
        $select = Get-Pattern $found 'SelectionItem'
        if ($select) { $select.Select() } else { Invoke-Element $found }
        if (-not (Wait-Until { (Get-Pattern (& $combo) 'Value').Current.Value -eq $other } 5)) {
            throw "the selector shows '$((Get-Pattern (& $combo) 'Value').Current.Value)', expected '$other'"
        }
        # egui closes a list on a pointer click only, so it may still be open.
        $list = { Get-Pattern (& $combo) 'ExpandCollapse' }
        if ((& $list).Current.ExpandCollapseState.ToString() -eq 'Expanded') {
            Add-Note "the 'Calculator' list stays open after an entry is picked through UI Automation"
            (& $list).Collapse()
            if (-not (Wait-Until { (& $list).Current.ExpandCollapseState.ToString() -eq 'Collapsed' } 5)) {
                throw 'the list did not close after the pick'
            }
        }
        Add-Step $label 'PASS' "'$old' -> '$other'"
    } catch { Add-Step $label 'FAIL' $_.Exception.Message }
}

# Every colour button of Preferences > Graphics goes by its own name.
function Test-ColourNames {
    $label = 'colour button names in Preferences'
    try {
        Open-Menu 'File'
        Invoke-Element (Find-Named 'Preferences...' $null (@(Get-Popups)[-1]))
        $null = Close-Menu 'File'
        if (-not (Wait-Until { Find-Named 'Graphics' } 5)) { throw "there is no 'Graphics' tab" }
        $tab = Find-Named 'Graphics'
        $select = Get-Pattern $tab 'SelectionItem'
        if ($select) { $select.Select() } else { Invoke-Element $tab }
        Start-Sleep -Milliseconds 700
        $names = @(Find-All $null 'Button' | ForEach-Object { $_.Current.Name } |
            Where-Object { $_ -eq 'Color' -or $_ -match 'colour( \d+)?$' })
        Write-Host "    $($names -join ' | ')"
        $twice = @($names | Group-Object | Where-Object { $_.Count -gt 1 } | ForEach-Object { "'$($_.Name)' x$($_.Count)" })
        if ($names.Count -lt 2) { throw "only $($names.Count) colour button(s) found" }
        if ($names -contains 'Color') { throw "a colour button is named only 'Color'" }
        if ($twice.Count) { throw "names used twice: $($twice -join ', ')" }
        Add-Step $label 'PASS' "$($names.Count) colour buttons, all names differ"
    } catch { Add-Step $label 'FAIL' $_.Exception.Message }
}

# A pane's entry in the Tools menu is a tick: switch it twice.
function Test-Pane([string]$pane) {
    $label = "pane Tools > $pane"
    try {
        $seen = { [bool](Find-Named "$pane caption") -or [bool](Find-Named $pane 'TabItem') }
        $start = & $seen
        $states = @()
        foreach ($turn in 1, 2) {
            Open-Menu 'Tools'
            Invoke-Element (Find-Named $pane 'CheckBox' (@(Get-Popups)[-1]))
            $null = Close-Menu 'Tools'
            Start-Sleep -Milliseconds 300
            $states += (& $seen)
        }
        if ($states[0] -eq $start) { throw "switching it did not change what is shown (shown: $start)" }
        if ($states[1] -ne $start) { throw 'switching it back did not restore it' }
        $outside = @(Get-Outside $null)
        if ($outside.Count) { throw "$($outside.Count) element(s) outside the window, first $($outside[0])" }
        Add-Step $label 'PASS' "shown $start, then $($states[0]), then $($states[1])"
    } catch {
        $message = $_.Exception.Message
        try { $null = Close-Menu 'Tools' } catch { }
        Add-Step $label 'FAIL' $message
    }
}

# ------------------------------------------------------------- strength, script

function Select-Tab([string]$name) {
    $tab = Find-Named $name 'TabItem'
    if (-not $tab) { throw "there is no tab '$name'" }
    $select = Get-Pattern $tab 'SelectionItem'
    if (-not $select) { throw "the tab '$name' offers no SelectionItem" }
    $select.Select()
    if (-not (Wait-Until { Find-Named "$name caption" } 5)) { throw "selecting the tab '$name' did not show the pane" }
}

# The text shown right after the text $label.
function Get-Result([string]$label) {
    $texts = @(Find-All $null 'Text' | ForEach-Object { $_.Current.Name })
    for ($i = 0; $i -lt $texts.Count - 1; $i++) {
        if ($texts[$i] -eq $label) { return $texts[$i + 1] }
    }
    return $null
}

function Test-Calculator([string]$title, [string]$resultLabel, [string]$inputName, [string]$value) {
    $label = "calculator '$title'"
    try {
        if (-not (Wait-Until { Find-Named 'Calculate' 'Button' } 10)) { throw 'the calculator is not shown' }
        $combo = Find-Named 'Calculator' 'ComboBox'
        $shown = (Get-Pattern $combo 'Value').Current.Value
        if ($shown -ne $title) { throw "the selector shows '$shown'" }
        Press 'Load example' 'Button'
        Press 'Calculate' 'Button'
        if (-not (Wait-Until { Get-Result $resultLabel } 10)) { throw "no '$resultLabel' after Calculate" }
        $first = Get-Result $resultLabel

        # What the tree says about the fields once the result has pushed them down.
        $edits = @(Find-All $null 'Edit')
        $blank = @($edits | Where-Object { -not $_.Current.Name }).Count
        if ($blank) { Add-Step "$label, field names after Calculate" 'FAIL' "$blank Edit field(s) have an empty name" }
        elseif (-not (Find-Named 'Filter' 'Edit')) {
            $names = @($edits | ForEach-Object { "'$($_.Current.Name)'" }) -join ', '
            Add-Step "$label, field names after Calculate" 'FAIL' "no Edit is named 'Filter' (the Messages filter); Edit names: $names"
        } else { Add-Step "$label, field names after Calculate" 'PASS' "$($edits.Count) Edit fields, all named" }
        Add-Step "$label, example inputs" 'PASS' "$resultLabel = $first"

        # Load example again: it clears the result, so the fields are in view.
        Press 'Load example' 'Button'
        if (-not (Wait-Until { Find-Named $inputName 'Edit' } 5)) { throw "there is no field '$inputName'" }
        $field = Get-Pattern (Find-Named $inputName 'Edit') 'Value'
        if (-not $field) { Add-Step "$label, change an input" 'SKIPPED' "'$inputName' offers no ValuePattern"; return }
        $old = $field.Current.Value
        $field.SetValue($value)
        Start-Sleep -Milliseconds 700
        $now = (Get-Pattern (Find-Named $inputName 'Edit') 'Value').Current.Value
        if ($now -ne $value) { throw "'$inputName' shows '$now' after SetValue('$value')" }
        Press 'Calculate' 'Button'
        if (-not (Wait-Until { Get-Result $resultLabel } 10)) { throw "no '$resultLabel' after the change" }
        $second = Get-Result $resultLabel
        if ($second -eq $first) { throw "$resultLabel stays $first after '$inputName' $old -> $value" }
        Add-Step "$label, change an input" 'PASS' "'$inputName' $old -> $value, $resultLabel $first -> $second"
    } catch { Add-Step $label 'FAIL' $_.Exception.Message }
}

# The editor is named by the line over it, which gains " *" once the text changes.
function Find-Editor {
    return @(Find-All $null 'Edit' | Where-Object { $_.Current.Name -like 'Not saved to a file*' }) | Select-Object -First 1
}

function Test-ScriptPane {
    try {
        Select-Tab 'Script'
        $editor = Find-Editor
        $runButton = Find-Named 'Run script' 'Button'
        if (-not $editor) { throw "there is no editor (Edit named 'Not saved to a file')" }
        if (-not $runButton) { throw "there is no 'Run script' button" }
        $value = Get-Pattern $editor 'Value'
        if (-not $value -or $value.Current.IsReadOnly) {
            Add-Step 'script pane' 'SKIPPED' 'the editor takes no value through ValuePattern'
            return
        }
        $code = 'print("uia-smoke " + (6 * 7));'
        $value.SetValue($code)
        Start-Sleep -Milliseconds 700
        $now = (Get-Pattern (Find-Editor) 'Value').Current.Value
        if ($now -ne $code) { throw "the editor shows '$now' after SetValue" }
        Press 'Run script' 'Button'
        if (-not (Wait-Until { Find-Named 'uia-smoke 42' 'Text' } 20)) { throw "no output line 'uia-smoke 42'" }
        Add-Step 'script pane' 'PASS' "editor takes ValuePattern, 'Run script' exists, output 'uia-smoke 42'"
    } catch { Add-Step 'script pane' 'FAIL' $_.Exception.Message }
}

function Test-Results {
    try {
        Press 'Analysis Manager...' 'Button'
        Press 'Analyze' 'Button'
        Press 'Run it' 'Button'
        $selector = { @(Find-All $null 'Button' | Where-Object { $_.Current.Name -like 'Vec: *' }) | Select-Object -First 1 }
        if (-not (Wait-Until { & $selector } 90)) { throw 'no result selector 90 s after "Run it"' }
        $log = Get-ChildItem -LiteralPath (Join-Path $script:folder 'data\logs') -Filter *.log | Select-Object -First 1
        $line = $null
        if ($log) { $line = Select-String -LiteralPath $log.FullName -Pattern 'largest translation (\S+)' | Select-Object -Last 1 }
        if (-not $line) { throw 'the log names no largest translation' }
        Add-Step 'analysis' 'PASS' "largest translation $($line.Matches[0].Groups[1].Value)"
    } catch { Add-Step 'analysis' 'FAIL' $_.Exception.Message; return }

    try {
        $window = Find-Named 'Analysis Manager' 'Window'
        if ($window) { Press 'Close window' 'Button' }
        $old = (& $selector).Current.Name
        Invoke-Element (& $selector)
        if (-not (Wait-Until { @(Get-Popups).Count -ge 1 } 5)) { throw 'the result selector did not open a list' }
        $entry = Find-Named 'T3 Translation' $null (@(Get-Popups)[-1])
        if (-not $entry) { throw "the list has no 'T3 Translation'" }
        Invoke-Element $entry
        if (-not (Wait-Until { Find-Named 'Vec: T3 Translation' 'Button' } 10)) {
            throw "the selector shows '$((& $selector).Current.Name)', expected 'Vec: T3 Translation'"
        }
        Add-Step 'result vector selector' 'PASS' "'$old' -> 'Vec: T3 Translation' (Invoke, then Toggle on the entry)"
    } catch { Add-Step 'result vector selector' 'FAIL' $_.Exception.Message }
}

# The first name in the window that matches, or $null.
function Find-Like([string]$pattern) {
    return @(Find-All $null $null | ForEach-Object { $_.Current.Name } | Where-Object { $_ -match $pattern }) |
        Select-Object -First 1
}

# The number in the model tree's row "Nodes  (12)" and the like.
function Get-Count([string]$what) {
    $row = Find-Like "^$what\s+\(\d+\)$"
    if (-not $row) { return $null }
    return [int]($row -replace '\D', '')
}

# The program was started on a STEP file: the shape is there, then mesh it.
function Test-Gmsh {
    $arrived = 'STEP file on the command line'
    try {
        if (-not (Wait-Until { (Find-Named 'CAD Shape (Gmsh)' 'Window') -or (Find-Named 'Allow' 'Button') } 90)) {
            throw "no 'CAD Shape (Gmsh)' window 90 s after start: $(Find-Like 'Gmsh|bar\.step')"
        }
        if (Find-Named 'Allow' 'Button') {
            Press 'Allow' 'Button'
            if (-not (Wait-Until { Find-Named 'CAD Shape (Gmsh)' 'Window' } 90)) { throw "no 'CAD Shape (Gmsh)' window after 'Allow'" }
        }
        $summary = Find-Like '^bar\.step: \d+ solid'
        if ($summary -notmatch '1 solid\(s\), 6 surface\(s\)') { throw "the CAD window says '$summary'" }
        $nodes = Get-Count 'Nodes'
        if ($nodes -ne 0) { throw "before meshing the tree's node count is '$nodes'" }
        Add-Step $arrived 'PASS' $summary
    } catch { Add-Step $arrived 'FAIL' $_.Exception.Message; return }

    $label = 'meshing with Gmsh'
    try {
        $mesh = Find-Named 'Mesh' 'Button' (Find-Named 'CAD Shape (Gmsh)' 'Window')
        if (-not $mesh) { throw "the CAD window has no 'Mesh' button" }
        Invoke-Element $mesh
        if (-not (Wait-Until { (Get-Count 'Nodes') -gt 0 -and (Get-Count 'Elements') -gt 0 } 90)) {
            throw "no nodes and elements in the tree 90 s after 'Mesh': $(Find-Like 'Mesh CAD')"
        }
        $said = Find-Like 'Mesh CAD: Meshed with Gmsh'
        if (-not $said) { throw "Messages does not say 'Mesh CAD: Meshed with Gmsh'" }
        Add-Step $label 'PASS' "$(Get-Count 'Nodes') nodes, $(Get-Count 'Elements') elements; $($said -replace '^.*Mesh CAD: ', '')"
    } catch { Add-Step $label 'FAIL' $_.Exception.Message }
}

# One start of the program; whatever goes wrong, it is stopped again.
function Invoke-Run([string]$name, [string[]]$extra, [scriptblock]$body, [string]$file = $deck) {
    Write-Host "--- $name"
    $clock = [Diagnostics.Stopwatch]::StartNew()
    try {
        Start-Program $extra $file
        & $body
    } catch {
        Add-Step $name 'FAIL' $_.Exception.Message
    } finally {
        Stop-Program
        Write-Host ("  ({0:N0} s)" -f $clock.Elapsed.TotalSeconds)
    }
}

# ------------------------------------------------------------------------ main

try {
    try { Start-Program @() } catch { Stop-Check $_.Exception.Message }
} finally { Stop-Program }

Invoke-Run 'menus 1' @() {
    foreach ($top in 'File', 'Tools', 'Geometry', 'Connect', 'Model', 'Mesh', 'Modify') { Test-Menu $top }
}
Invoke-Run 'menus 2' @() {
    foreach ($top in 'List', 'Delete', 'Group', 'View', 'Window', 'Help') { Test-Menu $top }
}

Invoke-Run 'dialogs: File, Help, Window, View' @() {
    Test-Dialog 'File', 'Recover Unsaved Work...'
    Test-Dialog 'File', 'Analysis Manager...'
    Test-Dialog 'File', 'Preferences...'
    Test-Dialog 'Help', 'About FEMOS'
    Test-Dialog 'Tools', 'Toolbars', 'Customize...'
    Test-Dialog 'Window', 'Save Layout As...'
    Test-Dialog 'View', 'Rotate...'
    Test-Dialog 'View', 'View Select...'
    Test-Dialog 'View', 'View Options...'
}
Invoke-Run 'field names' @() { Test-FieldNames }
Invoke-Run 'colour names' @() { Test-ColourNames }
Invoke-Run 'panes' @() {
    foreach ($pane in 'Model Info', 'Entity Editor', 'Meshing Toolbox', 'Messages', 'Data Table', 'PostProcessing', 'Strength Checks', 'Script') {
        Test-Pane $pane
    }
}
Invoke-Run 'dialogs: Tools, Connect, Group, Model' @() {
    Test-Dialog 'Tools', 'Measure...'
    Test-Dialog 'Tools', 'Mass Properties...'
    Test-Dialog 'Tools', 'Check Model...'
    foreach ($entry in 'Automatic...', 'Connection Property...', 'Connection Region...', 'Connector...', 'Fastener...') {
        Test-Dialog 'Connect', $entry
    }
    Test-Dialog 'Group', 'Operations...'
    Test-Dialog 'Group', 'Automatic Add...'
    foreach ($entry in 'Vector...', 'Set...', 'Calculate...') { Test-Dialog 'Model', 'Output', $entry }
}
Invoke-Run 'dialogs: Geometry 1' @() {
    foreach ($entry in 'Point...', 'Curve - Line...', 'Curve - Circle...', 'Curve - Spline...', 'Rectangle...',
        'Fillet...', 'Split Curve...', 'Intersect Curves...', 'Surface - Boundary...', 'Surface - Ruled...') {
        Test-Dialog 'Geometry', $entry
    }
}
Invoke-Run 'dialogs: Geometry 2' @() {
    foreach ($entry in 'Surface - Extrude...', 'Surface - Revolve...', 'Copy / Move...', 'Delete...', 'Options...') {
        Test-Dialog 'Geometry', $entry
    }
    Test-Dialog 'Geometry', 'Curve - Arc', '3 Points...'
    Test-Dialog 'Geometry', 'Curve - Arc', 'Center...'
    foreach ($entry in 'Box...', 'Cylinder...', 'Extrude Surface...', 'Revolve Surface...', 'From Surfaces...') {
        Test-Dialog 'Geometry', 'Solid', $entry
    }
}
Invoke-Run 'dialogs: Mesh' @() {
    foreach ($entry in 'Mesh Control...', 'Size on Surface...', 'Geometry - Curve...', 'Geometry - Surface...',
        'Geometry - Solid...', 'Between...', 'Extrude...', 'Revolve...', 'Copy...', 'Radial Copy...', 'Scale...',
        'Rotate...', 'Reflect...') {
        Test-Dialog 'Mesh', $entry
    }
}
Invoke-Run 'dialogs: Modify' @() {
    foreach ($entry in 'Move To...', 'Rotate To...', 'Project...', 'Color...', 'Move By...', 'Rotate By...',
        'Merge Nodes...', 'Split / Convert...', 'Update Elements...', 'Renumber...') {
        Test-Dialog 'Modify', $entry
    }
}

Add-Step 'menu entries not opened' 'SKIPPED' ('file dialog: Open, Save, Save As, Import, Export, Save Layout to File, Load Layout > from file, ' +
    'Collect Diagnostics, Run Script File; starts a solver: Analyze; deletes or replaces data: New, Delete menu, Recent, Open Example; ' +
    'leaves the program: Exit, User Guide, Open Log Folder; not a dialog: Undo, Redo, List menu, Model > New entries, view switches')

Invoke-Run 'strength: fastener flexibility and script pane' @() {
    Select-Tab 'Strength Checks'
    Press 'Calculators' 'Button'
    Test-Calculator 'Fastener flexibility' 'Shear stiffness' 'Fastener diameter' '8'
    Test-Choose 'Crippling'
    Test-Expand
    Test-ScriptPane
}
Invoke-Run 'strength: crippling' @('--show', 'strength:calc:crippling') {
    Test-Calculator 'Crippling' 'Crippling stress' 'Thickness' '2.4'
}
Invoke-Run 'results' @() { Test-Results }

Invoke-Run 'meshing' @() { Test-Gmsh } $step

Write-Host ''
Write-Host '=== summary'
foreach ($s in $steps) { Write-Host ("{0,-7} {1}{2}" -f $s.Result, $s.Name, $(if ($s.Detail) { ": $($s.Detail)" } else { '' })) }
foreach ($n in $notes) { Write-Host "note: $n" }
$failed = @($steps | Where-Object { $_.Result -eq 'FAIL' }).Count
$passed = @($steps | Where-Object { $_.Result -eq 'PASS' }).Count
$skipped = @($steps | Where-Object { $_.Result -eq 'SKIPPED' }).Count
Write-Host "$passed passed, $failed failed, $skipped skipped"
if ($failed -gt 0) { exit 1 }
exit 0
