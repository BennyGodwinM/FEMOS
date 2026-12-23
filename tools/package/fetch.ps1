# Fetches the external programs of third-party.toml from their official
# addresses, checks size and SHA-256 BEFORE anything is unpacked, and puts the
# listed files under -Destination\<dir>. Nothing that is downloaded is run.
#
#   powershell -File tools\package\fetch.ps1                      # bundled programs into solvers\
#   powershell -File tools\package\fetch.ps1 -Id gmsh -Destination D:\x\solvers
#   powershell -File tools\package\fetch.ps1 -Sources -Cache D:\x  # GPL source archives only
#
# Also used by the installer for the optional parts, which is why it needs only
# this file, common.ps1 and the manifest. Exit code 0 means every check passed.
param(
    [string]$Manifest,
    [string]$Destination,
    [string[]]$Id,
    [string]$Cache,
    # Fetch the corresponding-source archives instead of the programs.
    [switch]$Sources,
    # A file that the installed files are listed in, for the uninstaller.
    [string]$Record,
    # Tests only: lets a manifest point at file:// addresses.
    [switch]$AllowFileUrls
)
. (Join-Path $PSScriptRoot 'common.ps1')

function Get-Verified($Item, [string]$Folder) {
    if (-not $Item['sha256']) {
        throw "$($Item['file']): the manifest records no SHA-256, so it cannot be verified and is not fetched"
    }
    $url = [Uri]$Item['url']
    if ($url.Scheme -ne 'https' -and -not ($AllowFileUrls -and $url.Scheme -eq 'file')) {
        throw "$($Item['file']): only https addresses are fetched, not $($Item['url'])"
    }
    $target = Join-Path $Folder $Item['file']
    if (Test-Path -LiteralPath $target) {
        try {
            Assert-File $target $Item['sha256'] $Item['size'] $Item['file']
            Write-Host "cached and verified: $($Item['file'])"
            return $target
        } catch {
            Remove-Item -LiteralPath $target -Force
        }
    }
    $part = "$target.part"
    Write-Host "fetching $($Item['url'])"
    try {
        $client = New-Object System.Net.WebClient
        $client.Headers['User-Agent'] = 'Stressfield-packaging'
        try { $client.DownloadFile($url, $part) } finally { $client.Dispose() }
        Assert-File $part $Item['sha256'] $Item['size'] $Item['file']
        Move-Item -LiteralPath $part -Destination $target
    } finally {
        if (Test-Path -LiteralPath $part) { Remove-Item -LiteralPath $part -Force }
    }
    Write-Host "verified: $($Item['file'])"
    return $target
}

# The one entry of a zip whose path ends in $Path; if several do, the one
# highest up, and two at the same depth are an error.
function Find-Entry($Zip, [string]$Path) {
    $want = $Path.Replace('\', '/')
    $hits = @($Zip.Entries | Where-Object {
            $n = $_.FullName.Replace('\', '/')
            $n -ceq $want -or $n.EndsWith("/$want", [StringComparison]::Ordinal)
        } | Sort-Object { ($_.FullName -split '[\\/]').Length })
    if ($hits.Count -eq 0) { throw "the archive has no '$Path'" }
    if ($hits.Count -gt 1 -and ($hits[0].FullName -split '[\\/]').Length -eq ($hits[1].FullName -split '[\\/]').Length) {
        throw "the archive has '$Path' more than once"
    }
    return $hits[0]
}

$m = Get-Manifest $Manifest
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12
if (-not $Destination) { $Destination = Join-Path $script:RepoRoot 'solvers' }
if (-not $Cache) { $Cache = Join-Path $script:RepoRoot 'dist\package\downloads' }
New-Item -ItemType Directory -Force $Cache | Out-Null
$Cache = (Resolve-Path -LiteralPath $Cache).Path

if (-not $Id) {
    $Id = @($m['program'] | Where-Object { $_['group'] -eq 'bundled' -and $_['status'] -eq 'available' -and -not (Get-Field $_ 'build') } | ForEach-Object { $_['id'] })
}
# Accept -Id a,b given through -File, where it arrives as one string.
$Id = @($Id | ForEach-Object { $_ -split ',' } | Where-Object { $_ })

foreach ($one in $Id) {
    $p = @($m['program'] | Where-Object { $_['id'] -ceq $one })
    if ($p.Count -ne 1) { throw "no program '$one' in the manifest" }
    $p = $p[0]
    if (Get-Field $p 'build') { throw "$($p['name']) is not fetched: build it with $($p['build'])" }
    if ($p['status'] -ne 'available') {
        throw "$($p['name']) cannot be fetched ($($p['status'])): $(Get-Field $p 'note' '')"
    }
    if ($Sources) {
        foreach ($s in @(Get-Field $p 'source' @())) { [void](Get-Verified $s $Cache) }
        continue
    }

    # Every download is verified before any of them is opened.
    $have = @{}
    foreach ($d in $p['download']) { $have[$d['file']] = Get-Verified $d $Cache }

    $stage = New-TempFolder 'stressfield-fetch-'
    try {
        foreach ($f in $p['file']) {
            $from = $have[$f['from']]
            if (-not $from) { throw "$($p['id']): '$($f['path'])' names no download '$($f['from'])'" }
            $out = Join-Path $stage $f['path']
            New-Item -ItemType Directory -Force (Split-Path $out -Parent) | Out-Null
            if ($from.EndsWith('.zip', [StringComparison]::OrdinalIgnoreCase)) {
                $zip = [IO.Compression.ZipFile]::OpenRead($from)
                try {
                    [IO.Compression.ZipFileExtensions]::ExtractToFile((Find-Entry $zip $f['path']), $out, $true)
                } finally { $zip.Dispose() }
            } else {
                Copy-Item -LiteralPath $from -Destination $out
            }
            Assert-File $out $f['sha256'] $null "$($p['id'])/$($f['path'])"
        }
        # Only now, with everything checked, is the destination touched.
        foreach ($f in $p['file']) {
            $rel = Join-Path $p['dir'] $f['path']
            $final = Join-Path $Destination $rel
            New-Item -ItemType Directory -Force (Split-Path $final -Parent) | Out-Null
            Copy-Item -LiteralPath (Join-Path $stage $f['path']) -Destination $final -Force
            if ($Record) { [IO.File]::AppendAllText($Record, "$rel`r`n", $script:Utf8) }
        }
    } finally {
        Remove-Item -LiteralPath $stage -Recurse -Force
    }
    Write-Host "$($p['name']) $($p['version']) is in $(Join-Path $Destination $p['dir'])"
}
