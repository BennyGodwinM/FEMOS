# A CycloneDX 1.5 (JSON) bill of materials from cargo metadata, Cargo.lock and
# third-party.toml.
#
#   powershell -File tools\package\sbom.ps1 -BuildInfo <build-info.json> -Out <file.cdx.json>
param(
    [string]$Manifest,
    # Where the external programs are; default solvers\.
    [string]$Solvers,
    [Parameter(Mandatory = $true)][string]$BuildInfo,
    [Parameter(Mandatory = $true)][string]$Out
)
. (Join-Path $PSScriptRoot 'common.ps1')

$m = Get-Manifest $Manifest $Solvers
$info = Get-Content -LiteralPath $BuildInfo -Raw -Encoding UTF8 | ConvertFrom-Json
$components = New-Object System.Collections.ArrayList

foreach ($c in Get-ThirdPartyCrates (Get-CargoMetadata $m['package']['target'])) {
    $entry = [ordered]@{
        type = 'library'; 'bom-ref' = "pkg:cargo/$($c.Name)@$($c.Version)"
        name = $c.Name; version = $c.Version; purl = "pkg:cargo/$($c.Name)@$($c.Version)"
    }
    # Cargo's old "A/B" form means "A OR B".
    if ($c.Licence) { $entry['licenses'] = @(@{ expression = $c.Licence.Replace('/', ' OR ') }) }
    if ($c.Checksum) { $entry['hashes'] = @(@{ alg = 'SHA-256'; content = $c.Checksum }) }
    [void]$components.Add($entry)
}
foreach ($p in $m['program']) {
    if ($p['group'] -ne 'bundled' -or $p['status'] -ne 'available') { continue }
    $exe = $p['file'] | Where-Object { $_['role'] -eq 'program' } | Select-Object -First 1
    $refs = @($p['download'] | ForEach-Object {
            [ordered]@{ type = 'distribution'; url = $_['url']; hashes = @(@{ alg = 'SHA-256'; content = $_['sha256'] }) }
        })
    $refs += @(Get-Field $p 'source' @() | ForEach-Object { [ordered]@{ type = 'source-distribution'; url = $_['url'] } })
    [void]$components.Add([ordered]@{
            type = 'application'; 'bom-ref' = "program:$($p['id'])@$($p['version'])"
            name = $p['name']; version = $p['version']
            licenses = @(@{ license = [ordered]@{ name = $p['licence'] } })
            hashes = @(@{ alg = 'SHA-256'; content = $exe['sha256'] })
            externalReferences = $refs
        })
}

# The serial number follows from the program's hash, so a rebuild repeats it.
$h = $info.exe.sha256
$serial = 'urn:uuid:{0}-{1}-4{2}-8{3}-{4}' -f $h.Substring(0, 8), $h.Substring(8, 4), $h.Substring(13, 3), $h.Substring(17, 3), $h.Substring(20, 12)
$bom = [ordered]@{
    bomFormat    = 'CycloneDX'
    specVersion  = '1.5'
    serialNumber = $serial
    version      = 1
    metadata     = [ordered]@{
        timestamp = $info.date
        component = [ordered]@{
            type = 'application'; 'bom-ref' = 'femos'; name = $m['package']['name']; version = $info.version
            licenses = @(@{ license = @{ id = 'MIT' } })
            hashes = @(@{ alg = 'SHA-256'; content = $info.exe.sha256 })
        }
    }
    components   = @($components)
}
Write-Text $Out (ConvertTo-Json $bom -Depth 8)
Write-Host "SBOM: $($components.Count) components -> $Out"
