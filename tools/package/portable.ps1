# Assembles the portable package and zips it:
#   dist\package\FEMOS-<version>-win64\  and  ...-win64.zip
#
#   powershell -File tools\package\portable.ps1            # builds first
#   powershell -File tools\package\portable.ps1 -SkipBuild # uses the last build
#
# The external programs are copied from -Solvers (default solvers\; fill it with
# fetch.ps1) and each file must have the SHA-256 the manifest records.
param(
    [string]$Manifest,
    [string]$Solvers,
    [string]$OutDir,
    [switch]$SkipBuild,
    [switch]$RequireToolchain
)
. (Join-Path $PSScriptRoot 'common.ps1')

$m = Get-Manifest $Manifest $Solvers
$package = $m['package']
if (-not $Solvers) { $Solvers = Join-Path $script:RepoRoot 'solvers' }
if (-not $OutDir) { $OutDir = Join-Path $script:RepoRoot 'dist\package' }

if (-not $SkipBuild) {
    & (Join-Path $PSScriptRoot 'build.ps1') -Manifest $Manifest -RequireToolchain:$RequireToolchain
}
$built = Join-Path $script:RepoRoot "target\package\$($package['target'])\release"
$infoFile = Join-Path $built 'build-info.json'
if (-not (Test-Path -LiteralPath $infoFile)) { throw "no build: run without -SkipBuild" }
$info = Get-Content -LiteralPath $infoFile -Raw -Encoding UTF8 | ConvertFrom-Json
$exe = Join-Path $built $package['exe']
Assert-File $exe $info.exe.sha256 $info.exe.size 'the built program'

$programs = @($m['program'] | Where-Object { $_['group'] -eq 'bundled' -and $_['status'] -eq 'available' })
# Check every input before anything is written.
foreach ($p in $programs) {
    foreach ($f in $p['file']) {
        Assert-File (Join-Path $Solvers (Join-Path $p['dir'] $f['path'])) $f['sha256'] $null "$($p['name']) file '$($f['path'])'"
    }
}

$name = "$($package['name'])-$($info.version)-win64"
$folder = Join-Path $OutDir $name
if (Test-Path -LiteralPath $folder) {
    if (-not (Test-Path -LiteralPath (Join-Path $folder 'build-info.json'))) {
        throw "$folder exists and was not made by this script; remove it yourself"
    }
    Remove-Item -LiteralPath $folder -Recurse -Force
}
New-Item -ItemType Directory -Force $folder | Out-Null
$folder = (Resolve-Path -LiteralPath $folder).Path

Copy-Item -LiteralPath $exe, $infoFile -Destination $folder
foreach ($p in $programs) {
    foreach ($f in $p['file']) {
        $rel = Join-Path "solvers\$($p['dir'])" $f['path']
        New-Item -ItemType Directory -Force (Split-Path (Join-Path $folder $rel) -Parent) | Out-Null
        Copy-Item -LiteralPath (Join-Path $Solvers (Join-Path $p['dir'] $f['path'])) -Destination (Join-Path $folder $rel)
    }
}

$excluded = @($package['exclude'] | ForEach-Object { Join-Path $script:RepoRoot $_ })
foreach ($item in $package['include']) {
    Assert-RelativePath $item
    $source = Join-Path $script:RepoRoot $item
    if (-not (Test-Path -LiteralPath $source)) { throw "the manifest includes '$item', which does not exist" }
    $files = @(if (Test-Path -LiteralPath $source -PathType Container) {
            Get-ChildItem -LiteralPath $source -Recurse -File
        } else { Get-Item -LiteralPath $source })
    foreach ($file in $files) {
        $skip = $false
        foreach ($x in $excluded) {
            if ($file.FullName.StartsWith((Resolve-Path -LiteralPath $script:RepoRoot).Path + $x.Substring($script:RepoRoot.Length) + '\', [StringComparison]::OrdinalIgnoreCase)) { $skip = $true }
        }
        if ($skip) { continue }
        $rel = $file.FullName.Substring($script:RepoRoot.Length + 1)
        $to = Join-Path $folder $rel
        New-Item -ItemType Directory -Force (Split-Path $to -Parent) | Out-Null
        Copy-Item -LiteralPath $file.FullName -Destination $to
    }
}

& (Join-Path $PSScriptRoot 'licences.ps1') -Manifest $Manifest -Solvers $Solvers -Out $folder
& (Join-Path $PSScriptRoot 'sbom.ps1') -Manifest $Manifest -Solvers $Solvers `
    -BuildInfo (Join-Path $folder 'build-info.json') -Out (Join-Path $folder "$($package['name'])-$($info.version).cdx.json")

$listed = ($programs | ForEach-Object { "  solvers\$($_['dir'])\  $($_['name']) $($_['version']) ($($_['licence']))" }) -join "`n"
Write-Text (Join-Path $folder 'README.txt') @"
FEMOS $($info.version) (portable)
$($package['url'])
User guide: $($package['guide'])

Run femos.exe. Nothing needs installing and no administrator rights are
needed. The first time an analysis or a Gmsh mesh is run, FEMOS asks
whether that program may be run.

$listed
  examples\   example scripts
  fixtures\   the models the tutorials use
  licences\   licence texts; see THIRD-PARTY-NOTICES.txt
  $($package['name'])-$($info.version).cdx.json   bill of materials (CycloneDX 1.5)

Settings, logs and recovery files go to %APPDATA%\FEMOS and
%LOCALAPPDATA%\FEMOS. "femos.exe --settings <file> --data <folder>"
keeps them elsewhere. A company can put default settings beside the program in
femos.defaults.json.

FEMOS is in early development and is not ready for engineering use.
It comes without warranty.
"@

# Zip with forward slashes, sorted names and the build date on every entry.
$zipPath = "$folder.zip"
if (Test-Path -LiteralPath $zipPath) { Remove-Item -LiteralPath $zipPath -Force }
$stamp = [DateTimeOffset]::Parse($info.date, [Globalization.CultureInfo]::InvariantCulture)
$all = @(Get-ChildItem -LiteralPath $folder -Recurse -File | Sort-Object { $_.FullName.ToLowerInvariant() })
$zip = [IO.Compression.ZipFile]::Open($zipPath, [IO.Compression.ZipArchiveMode]::Create)
try {
    foreach ($file in $all) {
        $entry = $zip.CreateEntry("$name/" + $file.FullName.Substring($folder.Length + 1).Replace('\', '/'),
            [IO.Compression.CompressionLevel]::Optimal)
        $entry.LastWriteTime = $stamp
        $to = $entry.Open()
        $from = [IO.File]::OpenRead($file.FullName)
        try { $from.CopyTo($to) } finally { $from.Dispose(); $to.Dispose() }
    }
} finally { $zip.Dispose() }

# Nothing of this machine may be in what is handed out.
$check = Join-Path $PSScriptRoot 'check-privacy.ps1'
& (Get-Process -Id $PID).Path -NoProfile -ExecutionPolicy Bypass -File $check -Path "$folder,$zipPath" -Manifest $(if ($Manifest) { $Manifest } else { Join-Path $PSScriptRoot 'third-party.toml' })
if ($LASTEXITCODE -ne 0) { throw "the package failed the privacy check (code $LASTEXITCODE); do not hand it out" }

$size = ($all | Measure-Object Length -Sum).Sum
Write-Host "package: $folder"
Write-Host "  $($all.Count) files, $size bytes"
Write-Host "zip:     $zipPath"
Write-Host "  $((Get-Item -LiteralPath $zipPath).Length) bytes, SHA-256 $(Get-Sha256 $zipPath)"
