# Creates the Windows import libraries that the gnullvm toolchain does not ship.
#
# The PC this project is built on has no Visual Studio and no MinGW, so linking
# a windowed program fails with "unable to find library -lopengl32" (and others).
# For each DLL this script reads the export table of the copy in System32,
# writes a .def file, and turns it into lib<name>.a with the librarian built
# into the toolchain's own rust-lld (lld-link /lib). Nothing is downloaded.
#
# Usage:  powershell -File tools\make-importlibs.ps1 [-Names opengl32,gdi32]
# Output: app\winlibs\lib<name>.a  (app\build.rs adds that folder to the search path)
param(
    [string[]]$Names = @('opengl32', 'shell32', 'gdi32', 'advapi32'),
    [string]$OutDir = (Join-Path (Split-Path $PSScriptRoot -Parent) 'app\winlibs')
)
$ErrorActionPreference = 'Stop'

function Get-DllExportName([string]$Path) {
    $b = [IO.File]::ReadAllBytes($Path)
    $pe = [BitConverter]::ToInt32($b, 0x3C)
    $sections = [BitConverter]::ToUInt16($b, $pe + 6)
    $optSize = [BitConverter]::ToUInt16($b, $pe + 20)
    $opt = $pe + 24
    if ([BitConverter]::ToUInt16($b, $opt) -ne 0x20B) { throw "$Path is not a 64-bit DLL" }
    $exportRva = [BitConverter]::ToUInt32($b, $opt + 112)

    $table = for ($i = 0; $i -lt $sections; $i++) {
        $s = $opt + $optSize + 40 * $i
        [pscustomobject]@{
            Va   = [BitConverter]::ToUInt32($b, $s + 12)
            Size = [BitConverter]::ToUInt32($b, $s + 16)
            Raw  = [BitConverter]::ToUInt32($b, $s + 20)
        }
    }
    function Convert-RvaToOffset([uint32]$rva) {
        foreach ($s in $table) {
            if ($rva -ge $s.Va -and $rva -lt $s.Va + $s.Size) { return [int]($rva - $s.Va + $s.Raw) }
        }
        throw "RVA $rva is outside every section of $Path"
    }

    $dir = Convert-RvaToOffset $exportRva
    $count = [BitConverter]::ToUInt32($b, $dir + 24)
    $namesAt = Convert-RvaToOffset ([BitConverter]::ToUInt32($b, $dir + 32))
    for ($i = 0; $i -lt $count; $i++) {
        $start = Convert-RvaToOffset ([BitConverter]::ToUInt32($b, $namesAt + 4 * $i))
        $end = [Array]::IndexOf($b, [byte]0, $start)
        [Text.Encoding]::ASCII.GetString($b, $start, $end - $start)
    }
}

$rustc = Join-Path $env:USERPROFILE '.cargo\bin\rustc.exe'
if (-not (Test-Path $rustc)) { $rustc = 'rustc' }
Push-Location (Split-Path $PSScriptRoot -Parent)
try { $sysroot = (& $rustc --print sysroot).Trim() } finally { Pop-Location }
$lld = Get-ChildItem (Join-Path $sysroot 'lib\rustlib\*\bin\rust-lld.exe') | Select-Object -First 1
if (-not $lld) { throw "rust-lld.exe was not found under $sysroot" }

New-Item -ItemType Directory -Force $OutDir | Out-Null
foreach ($name in $Names) {
    $exports = @(Get-DllExportName (Join-Path $env:WINDIR "System32\$name.dll"))
    $def = Join-Path $OutDir "$name.def"
    $lib = Join-Path $OutDir "lib$name.a"
    @("LIBRARY $name.dll", 'EXPORTS') + $exports | Set-Content -Encoding ascii $def
    & $lld.FullName -flavor link /lib "/def:$def" "/out:$lib" /machine:x64
    if ($LASTEXITCODE -ne 0) { throw "librarian failed for $name" }
    Write-Output "$lib ($($exports.Count) exports)"
}
