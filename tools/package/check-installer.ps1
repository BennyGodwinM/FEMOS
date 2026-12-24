# Checks the installer definition against a package folder without compiling it
# (Inno Setup is not needed): installer.ps1 writes generated.iss, and that and
# installer.iss are read and held against the package.
#
#   powershell -File tools\package\check-installer.ps1 -Package dist\package\FEMOS-x.y.z-win64
#
# This does NOT compile or run the installer: Inno Setup may still reject it.
param(
    [string]$Manifest,
    [Parameter(Mandatory = $true)][string]$Package
)
. (Join-Path $PSScriptRoot 'common.ps1')

$Package = (Resolve-Path -LiteralPath $Package).Path
$work = New-TempFolder 'femos-iss-'
$problems = New-Object System.Collections.ArrayList
$script:checked = 0
function Check([bool]$Ok, [string]$What) {
    $script:checked++
    if (-not $Ok) { [void]$problems.Add($What) }
}

try {
    & (Join-Path $PSScriptRoot 'installer.ps1') -Manifest $Manifest -Package $Package -OutDir $work | Out-Null
    $generated = [IO.File]::ReadAllText((Join-Path $work 'installer-work\generated.iss'), $script:Utf8)
    $main = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'installer.iss'), $script:Utf8)

    $defines = @{}
    foreach ($m2 in [regex]::Matches($generated, '(?m)^#define (\w+) "((?:[^"]|"")*)"')) {
        $defines[$m2.Groups[1].Value] = $m2.Groups[2].Value.Replace('""', '"')
    }
    function Expand([string]$s) {
        foreach ($k in $defines.Keys) { $s = $s.Replace("{#$k}", $defines[$k]) }
        return $s
    }
    foreach ($m2 in [regex]::Matches($main + $generated, '\{#(\w+)\}')) {
        Check ($defines.ContainsKey($m2.Groups[1].Value)) "undefined: {#$($m2.Groups[1].Value)}"
    }

    # --- names
    Check ($defines['AppName'] -ceq 'FEMOS') "AppName is '$($defines['AppName'])'"
    Check ($defines['AppExe'] -ceq 'femos.exe') "AppExe is '$($defines['AppExe'])'"
    Check ($defines['OutName'] -cmatch '^FEMOS-.+-setup$') "OutName is '$($defines['OutName'])'"
    Check (($main + $generated) -notmatch '(?i)Name:\s*"[^"]*stressfield|AppName[^\r\n]*stressfield') 'an old product name is still used as a name'
    foreach ($m2 in [regex]::Matches($main, '(?m)^(?!\s*;).*?(?i:stressfield)(?!\b).*$')) { Check $false "old name: $($m2.Value.Trim())" }

    # --- every file named exists
    foreach ($m2 in [regex]::Matches($generated, '(?m)^Source: "((?:[^"]|"")*)"')) {
        $source = Expand $m2.Groups[1].Value
        if ($source.EndsWith('\*')) {
            $folder = $source.Substring(0, $source.Length - 2)
            Check ((Test-Path -LiteralPath $folder -PathType Container) -and
                [bool](Get-ChildItem -LiteralPath $folder -Recurse -File | Select-Object -First 1)) "no files at $source"
        } else {
            Check (Test-Path -LiteralPath $source -PathType Leaf) "missing: $source"
        }
    }
    foreach ($key in 'LicenseFile', 'SetupIconFile') {
        $m2 = [regex]::Match($main, "(?m)^$key=(.+?)\s*$")
        Check ($m2.Success -and (Test-Path -LiteralPath (Expand $m2.Groups[1].Value) -PathType Leaf)) "$key does not name a file"
    }
    Check (Test-Path -LiteralPath (Join-Path $Package $defines['AppExe'])) 'the package has no program'
    # Paths under {app} that the script starts or reads must be in the package,
    # or be the fetch folder that exists only with downloaded optional parts.
    foreach ($m2 in [regex]::Matches($main, '\{app\}\\([A-Za-z0-9_.\\{}#-]+)')) {
        $rel = Expand $m2.Groups[1].Value
        if ($rel -like 'fetch*' -or $rel -like 'solvers*') { continue }
        Check (Test-Path -LiteralPath (Join-Path $Package $rel)) "{app}\$rel is not in the package"
    }
    # Every solver folder of the package is installed by some component.
    foreach ($dir in Get-ChildItem -LiteralPath (Join-Path $Package 'solvers') -Directory) {
        Check ($generated.Contains("\solvers\$($dir.Name)\*`"")) "solvers\$($dir.Name) is in the package but not installed"
    }

    # --- components referenced are declared
    $components = @([regex]::Matches($generated, '(?m)^Name: "([a-z0-9_]+)"; Description') | ForEach-Object { $_.Groups[1].Value })
    Check ($components.Count -ge 2) 'no components'
    Check (($components | Select-Object -Unique).Count -eq $components.Count) 'a component is declared twice'
    foreach ($m2 in [regex]::Matches($generated, 'Components: ([a-z0-9_]+)')) {
        Check ($components -ccontains $m2.Groups[1].Value) "undeclared component $($m2.Groups[1].Value)"
    }

    # --- per user by default, without administrator rights
    Check ($main -match '(?m)^PrivilegesRequired=lowest\s*$') 'setup does not default to per-user'
    Check ($main -match '(?m)^PrivilegesRequiredOverridesAllowed=.*commandline') 'per-machine cannot be asked for'
    Check ($main -notmatch '(?m)^Root: (HKLM|HKCU)\b') 'registry entries do not follow the install mode (HKA)'

    # --- the file association is a task that is off unless chosen
    Check ($main -match '(?m)^Name: "assocsfm";.*Flags: unchecked\s*$') 'the .sfm association is not off by default'
    foreach ($m2 in [regex]::Matches($main, '(?m)^Root: .*$')) {
        Check ($m2.Value -match 'Tasks: assocsfm') "registry entry outside the task: $($m2.Value)"
    }

    # --- removal keeps user settings unless asked
    $uninstall = [regex]::Match($main, '(?s)\[UninstallDelete\](.*?)\[Code\]').Groups[1].Value
    Check ($uninstall -notmatch '(?i)appdata') '[UninstallDelete] touches user folders'
    Check ($main -match "Remove := HasParam\('/DELETEUSERDATA'\);") 'user data removal is not opt-in'
    Check ($main -match 'MB_DEFBUTTON2') 'the removal question does not default to No'
    $deltrees = [regex]::Matches($main, 'DelTree\(')
    $guarded = [regex]::Match($main, '(?s)if Remove then\s*begin(.*?)end;').Groups[1].Value
    Check ($deltrees.Count -eq [regex]::Matches($guarded, 'DelTree\(').Count) 'a folder is deleted outside the opt-in'
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}

if ($problems.Count) {
    $problems | ForEach-Object { Write-Host "PROBLEM: $_" }
    Write-Host "installer definition: $($problems.Count) problem(s) in $script:checked checks"
    exit 1
}
Write-Host "installer definition: consistent ($script:checked checks); it has NEVER been compiled or run"
