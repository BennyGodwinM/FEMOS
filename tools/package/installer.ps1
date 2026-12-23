# Builds the installer from a package folder made by portable.ps1.
#
#   powershell -File tools\package\installer.ps1 -Package dist\package\Stressfield-x.y.z-win64 -Iscc <ISCC.exe>
#
# Without -Iscc only the generated part of the script is written (-OutDir), so
# that it can be read and checked on a PC without Inno Setup.
param(
    [string]$Manifest,
    [Parameter(Mandatory = $true)][string]$Package,
    [string]$OutDir,
    [string]$Iscc
)
. (Join-Path $PSScriptRoot 'common.ps1')

$m = Get-Manifest $Manifest
$pkg = $m['package']
$Package = (Resolve-Path -LiteralPath $Package).Path
$info = Get-Content -LiteralPath (Join-Path $Package 'build-info.json') -Raw -Encoding UTF8 | ConvertFrom-Json
if (-not $OutDir) { $OutDir = Join-Path $script:RepoRoot 'dist\package' }
New-Item -ItemType Directory -Force $OutDir | Out-Null
$OutDir = (Resolve-Path -LiteralPath $OutDir).Path
$outName = "$($pkg['name'])-$($info.version)-setup"

# A value inside an Inno Setup quoted string.
function Quote([string]$s) { '"' + $s.Replace('"', '""') + '"' }
# A value inside a Pascal string.
function Pascal([string]$s) { "'" + $s.Replace("'", "''") + "'" }

$defines = [ordered]@{
    AppName = $pkg['name']; AppVersion = $info.version; AppPublisher = $pkg['publisher']; AppUrl = $pkg['url']
    AppExe = $pkg['exe']; PackageDir = $Package; OutDir = $OutDir; OutName = $outName
    IconFile = (Join-Path $script:RepoRoot 'assets\stressfield.ico')
}
$lines = New-Object System.Collections.ArrayList
foreach ($k in $defines.Keys) { [void]$lines.Add("#define $k $(Quote $defines[$k])") }

$components = @('Name: "core"; Description: "Stressfield"; Types: full compact custom; Flags: fixed')
$files = @('Source: "{#PackageDir}\*"; DestDir: "{app}"; Excludes: "\solvers\*"; Components: core; Flags: ignoreversion recursesubdirs createallsubdirs')
$optional = @()
$pending = @()
foreach ($p in $m['program']) {
    $title = "$($p['name']) $($p['version'])".Trim() + " ($($p['licence']))"
    if ($p['group'] -eq 'bundled' -and $p['status'] -eq 'available') {
        if (-not (Test-Path -LiteralPath (Join-Path $Package "solvers\$($p['dir'])"))) { throw "the package has no solvers\$($p['dir'])" }
        $components += "Name: `"$($p['id'])`"; Description: $(Quote $title); Types: full custom"
        $files += "Source: `"{#PackageDir}\solvers\$($p['dir'])\*`"; DestDir: `"{app}\solvers\$($p['dir'])`"; Components: $($p['id']); Flags: ignoreversion recursesubdirs createallsubdirs"
    } elseif ($p['group'] -eq 'optional' -and $p['status'] -eq 'available') {
        $consent = [string](Get-Field $p 'consent_file')
        if (-not $consent) { throw "$($p['id']): an optional part needs 'consent_file', the licence shown before it is fetched" }
        Assert-RelativePath $consent
        $consentPath = Join-Path $script:RepoRoot $consent
        if (-not (Test-Path -LiteralPath $consentPath)) { throw "$($p['id']): $consent is missing" }
        $leaf = "licence-$($p['id']).txt"
        $copy = Join-Path $OutDir "installer-work\$leaf"
        New-Item -ItemType Directory -Force (Split-Path $copy -Parent) | Out-Null
        Copy-Item -LiteralPath $consentPath -Destination $copy -Force
        $components += "Name: `"$($p['id'])`"; Description: $(Quote "$title, downloaded during setup"); Types: custom"
        $files += "Source: $(Quote $copy); Flags: dontcopy"
        $optional += [pscustomobject]@{ Id = $p['id']; Title = $p['name']; Leaf = $leaf }
    } else {
        # No program to install: listed and greyed, so that the choice is visible.
        $why = 'not available'
        if ($p['status'] -eq 'pending') {
            $why = 'not yet built'
            if (Get-Field $p 'download') { $why = 'not yet: no download hash recorded' }
        }
        $pending += $components.Count
        $components += "Name: `"$($p['id'])`"; Description: $(Quote "$($p['name']) ($why)")"
    }
}
if ($optional.Count) {
    foreach ($f in 'fetch.ps1', 'common.ps1') {
        $files += "Source: $(Quote (Join-Path $PSScriptRoot $f)); DestDir: `"{app}\fetch`"; Components: core; Flags: ignoreversion"
    }
    $manifestPath = $Manifest
    if (-not $manifestPath) { $manifestPath = Join-Path $PSScriptRoot 'third-party.toml' }
    $files += "Source: $(Quote (Resolve-Path -LiteralPath $manifestPath).Path); DestDir: `"{app}\fetch`"; DestName: `"third-party.toml`"; Components: core; Flags: ignoreversion"
}

[void]$lines.Add('')
[void]$lines.Add('[Types]')
[void]$lines.Add('Name: "full"; Description: "Stressfield and its solvers"')
[void]$lines.Add('Name: "compact"; Description: "Stressfield only"')
[void]$lines.Add('Name: "custom"; Description: "Choose"; Flags: iscustom')
[void]$lines.Add('[Components]')
$components | ForEach-Object { [void]$lines.Add($_) }
[void]$lines.Add('[Files]')
$files | ForEach-Object { [void]$lines.Add($_) }

[void]$lines.Add('[Code]')
[void]$lines.Add("function OptionalCount: Integer;`nbegin`n  Result := $($optional.Count);`nend;")
[void]$lines.Add('procedure GetOptional(I: Integer; var Id, Title, LicenceFile: String);')
[void]$lines.Add('begin')
for ($i = 0; $i -lt $optional.Count; $i++) {
    $o = $optional[$i]
    [void]$lines.Add("  if I = $i then begin Id := $(Pascal $o.Id); Title := $(Pascal $o.Title); LicenceFile := $(Pascal $o.Leaf); end;")
}
[void]$lines.Add('end;')
[void]$lines.Add('procedure DisablePending;')
[void]$lines.Add('begin')
foreach ($i in $pending) {
    [void]$lines.Add("  WizardForm.ComponentsList.Checked[$i] := False;")
    [void]$lines.Add("  WizardForm.ComponentsList.ItemEnabled[$i] := False;")
}
[void]$lines.Add('end;')

$generated = Join-Path $OutDir 'installer-work\generated.iss'
New-Item -ItemType Directory -Force (Split-Path $generated -Parent) | Out-Null
# Inno Setup reads UTF-8 only with a byte order mark.
[IO.File]::WriteAllText($generated, (($lines -join "`r`n") + "`r`n"), (New-Object System.Text.UTF8Encoding($true)))
Write-Host "generated $generated ($($components.Count) components, $($optional.Count) downloaded at install)"

if (-not $Iscc) {
    Write-Host 'no -Iscc given: the installer is not compiled'
    return
}
if (-not (Test-Path -LiteralPath $Iscc)) { throw "Inno Setup compiler not found at $Iscc" }
& $Iscc "/DGenerated=$generated" (Join-Path $PSScriptRoot 'installer.iss')
if ($LASTEXITCODE -ne 0) { throw "ISCC failed with code $LASTEXITCODE" }
$setup = Join-Path $OutDir "$outName.exe"
if (-not (Test-Path -LiteralPath $setup)) { throw "ISCC reported success but $setup is missing" }
& (Join-Path $PSScriptRoot 'sign.ps1') -Path $setup
Write-Host "installer: $setup ($((Get-Item -LiteralPath $setup).Length) bytes)"
