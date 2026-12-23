# OPTIONAL code signing. Does nothing unless the environment names a
# certificate; the project has none today (docs\RELEASING.md).
#
#   STRESSFIELD_SIGN_PFX        path of the .pfx file (never in the repository)
#   STRESSFIELD_SIGN_PASSWORD   its password
#   STRESSFIELD_SIGN_TIMESTAMP  RFC 3161 time stamp address of the issuer
#   STRESSFIELD_SIGNTOOL        signtool.exe, if it is not on PATH
#
# An OV or EV certificate whose key lives in hardware or a cloud service cannot
# be given as a .pfx; replace the signtool call with the issuer's method.
param([Parameter(Mandatory = $true)][string[]]$Path)
$ErrorActionPreference = 'Stop'

if (-not $env:STRESSFIELD_SIGN_PFX) {
    Write-Host "not signed (no STRESSFIELD_SIGN_PFX): $($Path -join ', ')"
    return
}
if (-not $env:STRESSFIELD_SIGN_TIMESTAMP) { throw 'STRESSFIELD_SIGN_TIMESTAMP is not set' }
$tool = $env:STRESSFIELD_SIGNTOOL
if (-not $tool) {
    $found = Get-Command signtool.exe -ErrorAction SilentlyContinue
    if ($found) { $tool = $found.Source }
}
if (-not $tool) {
    $kits = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
    $tool = Get-ChildItem "$kits\*\x64\signtool.exe" -ErrorAction SilentlyContinue |
        Sort-Object FullName | Select-Object -Last 1 -ExpandProperty FullName
}
if (-not $tool) { throw 'signtool.exe was not found; set STRESSFIELD_SIGNTOOL' }
foreach ($file in $Path) {
    & $tool sign /fd SHA256 /td SHA256 /tr $env:STRESSFIELD_SIGN_TIMESTAMP /f $env:STRESSFIELD_SIGN_PFX /p $env:STRESSFIELD_SIGN_PASSWORD $file
    if ($LASTEXITCODE -ne 0) { throw "signing failed: $file" }
}
