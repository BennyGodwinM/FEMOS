<#
.SYNOPSIS
  Builds NASA NASTRAN-95 for Windows x86-64 from NASA's source archive with gfortran.
  See docs\NASTRAN95-BUILD.md. The changes to NASA's source are the patch files of
  tools\nastran95-patches; nothing else in the source is altered.

.DESCRIPTION
  Installs nothing and downloads nothing. It stops, naming what is missing, unless gfortran
  10 or later and the NASA source archive are already there. It works in a scratch folder
  and writes only there and to -OutDir.

.EXAMPLE
  powershell -ExecutionPolicy Bypass -File tools\build-nastran95.ps1 -Gfortran C:\mingw64\bin\gfortran.exe -RunDemos
#>
[CmdletBinding()]
param(
    [string]$Gfortran,
    [string]$SourceZip,
    [string]$OutDir,
    [string]$BuildDir = (Join-Path $env:TEMP 'femos-n95-build'),
    # Accept an archive whose SHA256 is not the recorded one.
    [switch]$AllowOtherSource,
    # Leave out the patch files whose names match these wildcards, e.g. '06-*'
    # (for comparisons only: tools\nastran95-compare.ps1).
    [string[]]$SkipPatch = @(),
    # Run the demonstration decks of fixtures\nastran95 with the new program.
    [switch]$RunDemos
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
if (-not $SourceZip) { $SourceZip = Join-Path $repo 'solvers\nastran95-src\NASTRAN-95-master.zip' }
if (-not $OutDir) { $OutDir = Join-Path $repo 'solvers\nastran95' }
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
$BuildDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BuildDir)

$commit = '65e29e9db7b21a02bb42e723afa74fa7635ed765'
$zipSha256 = '3ac2560e376a147c188862ed1550ddc1cda07e09d68e5b7c87556ea653aee20e'
# Flags of the community CMake build https://github.com/Foadsf/NASTRAN-95 (see the doc).
$flags = @('-O0', '-w', '-fallow-invalid-boz', '-fallow-argument-mismatch', '-fdec', '-fno-automatic',
    '-fno-strict-aliasing', '-fwrapv', '-fno-aggressive-loop-optimizations', '-ffp-contract=off',
    '-fno-sign-zero', '-fno-backtrace', '-ffpe-summary=none')
# Static: no run-time DLL of the compiler. NASA's LOCFX keeps a memory address
# divided by 4 in a default INTEGER, so the image is loaded at a low fixed address.
$linkFlags = @('-static', '-Wl,--disable-dynamicbase,--disable-high-entropy-va,--image-base=0x400000')

# --- what must already be there ---------------------------------------------
$missing = @()
if (-not $Gfortran) {
    $found = Get-Command gfortran.exe -ErrorAction SilentlyContinue
    if ($found) { $Gfortran = $found.Source }
}
if (-not $Gfortran -or -not (Test-Path -LiteralPath $Gfortran)) {
    $missing += 'gfortran 10 or later (not on PATH; pass -Gfortran <path>). This script does not install it: see docs\NASTRAN95-BUILD.md for the two choices the owner can approve.'
} else {
    $Gfortran = (Resolve-Path -LiteralPath $Gfortran).Path
    $env:Path = (Split-Path -Parent $Gfortran) + ';' + $env:Path
    $version = (& $Gfortran -dumpfullversion -dumpversion | Select-Object -First 1)
    if ([int]($version -split '\.')[0] -lt 10) { $missing += "gfortran 10 or later (found $version)" }
    $machine = (& $Gfortran -dumpmachine | Select-Object -First 1)
    if ($machine -notmatch '^x86_64-.*mingw') { $missing += "an x86_64 MinGW-w64 gfortran (found target $machine)" }
}
if (-not (Test-Path -LiteralPath $SourceZip)) {
    $missing += "NASA's source archive at $SourceZip (download https://github.com/nasa/NASTRAN-95/archive/$commit.zip and pass -SourceZip)"
} elseif (-not $AllowOtherSource -and (Get-FileHash -LiteralPath $SourceZip -Algorithm SHA256).Hash -ne $zipSha256) {
    $missing += "the recorded source archive: $SourceZip has another SHA256 than $zipSha256. GitHub may repack archives; check the contents, then pass -AllowOtherSource."
}
if ($BuildDir -match '\s') { $missing += "a -BuildDir without spaces (got $BuildDir)" }
if ($missing.Count -gt 0) {
    Write-Host 'Cannot build NASTRAN-95. Missing:'
    $missing | ForEach-Object { Write-Host "  - $_" }
    exit 1
}

# --- unpack ------------------------------------------------------------------
$marker = Join-Path $BuildDir '.femos-n95'
if (Test-Path -LiteralPath $BuildDir) {
    if (-not (Test-Path -LiteralPath $marker)) {
        throw "$BuildDir exists and was not made by this script: choose another -BuildDir."
    }
    Remove-Item -LiteralPath $BuildDir -Recurse -Force -Confirm:$false
}
New-Item -ItemType Directory -Force $BuildDir | Out-Null
New-Item -ItemType File $marker | Out-Null
$unpacked = Join-Path $BuildDir 'unpacked'
New-Item -ItemType Directory $unpacked | Out-Null
& "$env:SystemRoot\System32\tar.exe" -xf $SourceZip -C $unpacked
if ($LASTEXITCODE -ne 0) { throw "tar failed on $SourceZip" }
$src = @(Get-ChildItem -LiteralPath $unpacked -Directory)
if ($src.Count -ne 1) { throw 'the archive does not hold exactly one folder' }
$src = $src[0].FullName
foreach ($need in 'mds\nastrn.f', 'mds\rfopen.f', 'mis', 'bd', 'rf\NASINFO') {
    if (-not (Test-Path -LiteralPath (Join-Path $src $need))) { throw "not a NASTRAN-95 source: $need is missing" }
}

# --- the changes to NASA's source (tools\nastran95-patches) -----------------
$latin1 = [Text.Encoding]::GetEncoding(28591)

# A strict unified diff applier: every context and removed line must be exactly
# where the hunk says, or nothing is built.
function Invoke-Patch([string]$patchFile, [string]$root) {
    $lines = [IO.File]::ReadAllLines($patchFile, $latin1)
    $i = 0
    $files = @()
    while ($i -lt $lines.Count) {
        if (-not $lines[$i].StartsWith('--- a/')) { $i++; continue }
        $name = $lines[$i].Substring(6).Trim()
        $files += $name
        $path = Join-Path $root $name
        $text = [IO.File]::ReadAllText($path, $latin1)
        $eol = "`n"
        if ($text.Contains("`r`n")) { $eol = "`r`n" }
        $body = New-Object Collections.Generic.List[string]
        $body.AddRange([string[]]($text -split "`r?`n"))
        $shift = 0
        $i += 2
        while ($i -lt $lines.Count -and $lines[$i] -match '^@@ -(\d+)(?:,(\d+))? \+\d+(?:,(\d+))? @@') {
            $at = [int]$Matches[1] - 1 + $shift
            $oldLeft = 1; if ($Matches[2]) { $oldLeft = [int]$Matches[2] }
            $newLeft = 1; if ($Matches[3]) { $newLeft = [int]$Matches[3] }
            $i++
            while ($oldLeft -gt 0 -or $newLeft -gt 0) {
                $kind = $lines[$i][0]
                $line = $lines[$i].Substring(1)
                if ($kind -ne '+') {
                    if ($at -ge $body.Count -or $body[$at] -cne $line) {
                        throw "$patchFile does not apply to $name at line $($at + 1): the source differs."
                    }
                }
                if ($kind -eq ' ') { $at++; $oldLeft--; $newLeft-- }
                elseif ($kind -eq '-') { $body.RemoveAt($at); $oldLeft--; $shift-- }
                elseif ($kind -eq '+') { $body.Insert($at, $line); $at++; $newLeft--; $shift++ }
                else { throw "$patchFile : bad line '$($lines[$i])'" }
                $i++
            }
        }
        [IO.File]::WriteAllText($path, ($body -join $eol), $latin1)
    }
    return $files
}

$patches = @(Get-ChildItem -LiteralPath (Join-Path $PSScriptRoot 'nastran95-patches') -Filter *.patch |
    Where-Object { $name = $_.Name; @($SkipPatch | Where-Object { $name -like $_ }).Count -eq 0 } | Sort-Object Name)
if ($patches.Count -eq 0) { throw 'no patch files in tools\nastran95-patches' }
$today = Get-Date -Format 'yyyy-MM-dd'
$applied = @()
$n = 0
foreach ($patch in $patches) {
    $files = @(Invoke-Patch $patch.FullName $src)
    $reason = ([IO.File]::ReadAllLines($patch.FullName)[0]) -replace '^Reason:\s*', ''
    $n++
    $applied += "$n. $($files -join ', ') ($($patch.Name)): $reason"
    Write-Host "applied $($patch.Name)"
}
$changes = @"
Modifications to NASTRAN-95 (NASA, github.com/nasa/NASTRAN-95, commit $commit).

This program is derived from Original Software provided by the National Aeronautics
and Space Administration under the NASA Open Source Agreement 1.3. The FEMOS
project, originator of the alterations below, consents to their characterization as
a Modification.

Date: $today    Originator: the FEMOS project (tools/build-nastran95.ps1)

$($applied -join "`r`n")

No other source file was changed. The utility mds/chkfil.f, a separate program, is
not built. The source archive leaves out the compiled programs and libraries of
NASA's repository (*.exe, *.a), which are not source.
"@
# --- compile and link --------------------------------------------------------
$objects = @()
$failed = @()
foreach ($dir in 'bd', 'mds', 'mis') {
    $out = Join-Path $BuildDir "obj\$dir"
    New-Item -ItemType Directory -Force $out | Out-Null
    # chkfil.f is a separate utility program.
    $files = @(Get-ChildItem -LiteralPath (Join-Path $src $dir) -Filter *.f | Where-Object { $_.Name -ne 'chkfil.f' })
    Write-Host "compiling $($files.Count) files of $dir"
    # Compiled from inside the source folder by bare file name: gfortran writes the
    # name it was given into the program (for its run-time messages), so a full
    # path would put this machine's folders into nastran95.exe.
    Push-Location (Join-Path $src $dir)
    try {
        for ($i = 0; $i -lt $files.Count; $i += 40) {
            $batch = @($files[$i..([Math]::Min($i + 39, $files.Count - 1))] | ForEach-Object { $_.Name })
            & $Gfortran -c @flags '-I..\mds' '-I..\mis' @batch
            if ($LASTEXITCODE -ne 0) {
                foreach ($f in $batch) {
                    & $Gfortran -c @flags '-I..\mds' '-I..\mis' $f
                    if ($LASTEXITCODE -ne 0) { $failed += "$dir\$f" }
                }
            }
        }
        Get-ChildItem -Filter *.o | Move-Item -Destination $out
    } finally { Pop-Location }
    $objects += @(Get-ChildItem -LiteralPath $out -Filter *.o | ForEach-Object { $_.FullName.Replace('\', '/') })
}
if ($failed.Count -gt 0) {
    Write-Host "$($failed.Count) file(s) did not compile:"
    $failed | ForEach-Object { Write-Host "  $_" }
    exit 1
}
# The BLOCK DATA objects of bd\ are named directly, so the linker cannot drop them.
$response = Join-Path $BuildDir 'objects.rsp'
[IO.File]::WriteAllLines($response, [string[]]$objects)
$exe = Join-Path $BuildDir 'nastran95.exe'
# A MinGW gfortran in a folder whose path has a space passes the unquoted path of
# default-manifest.o to the linker, which then fails. The manifest is not needed:
# a specs file leaves it out. It changes nothing else.
if ($Gfortran -match '\s') {
    $spec = (& $Gfortran -dumpspecs) -join "`n"
    $endfile = [regex]::Match($spec, '(?m)^\*endfile:\n(.*)$').Groups[1].Value
    $without = $endfile.Replace('%{!shared:%:if-exists(default-manifest.o%s)}', '')
    if ($endfile -eq '' -or $without -eq $endfile) { throw 'cannot leave default-manifest.o out of this gfortran''s specs: install it in a folder without spaces' }
    $specFile = Join-Path $BuildDir 'no-manifest.specs'
    [IO.File]::WriteAllText($specFile, "*endfile:`n$without`n`n")
    $linkFlags += "-specs=$specFile"
}
Write-Host "linking $($objects.Count) objects"
& $Gfortran @linkFlags -o $exe "@$response"
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $exe)) { throw 'the link failed (see above)' }

# --- install into -OutDir ----------------------------------------------------
New-Item -ItemType Directory -Force (Join-Path $OutDir 'rf') | Out-Null
Copy-Item -LiteralPath $exe -Destination $OutDir -Force
Copy-Item -Path (Join-Path $src 'rf\*') -Destination (Join-Path $OutDir 'rf') -Force
Copy-Item -LiteralPath (Join-Path $src 'NASA Open Source Agreement-NASTRAN 95.doc') -Destination $OutDir -Force
[IO.File]::WriteAllText((Join-Path $OutDir 'CHANGES.txt'), $changes)
# A binary may be redistributed only with its source available.
$sourceOut = Join-Path $OutDir 'nastran95-source-modified.zip'
if (Test-Path -LiteralPath $sourceOut) { Remove-Item -LiteralPath $sourceOut -Force -Confirm:$false }
# NASA's repository also holds programs and libraries it had built itself. They
# are not source, so they are left out of the source archive (CHANGES.txt says so).
Get-ChildItem -LiteralPath $src -Recurse -File |
    Where-Object { '.exe', '.a', '.o', '.obj', '.dll', '.lib' -contains $_.Extension } |
    Remove-Item -Force -Confirm:$false
Compress-Archive -Path (Join-Path $src '*') -DestinationPath $sourceOut
$patchOut = Join-Path $OutDir 'patches'
New-Item -ItemType Directory -Force $patchOut | Out-Null
$patches | ForEach-Object { Copy-Item -LiteralPath $_.FullName -Destination $patchOut -Force }

# The DLLs the program imports; all must be Windows' own.
$objdump = Join-Path (Split-Path -Parent $Gfortran) 'objdump.exe'
$dlls = 'not checked (no objdump beside gfortran)'
if (Test-Path -LiteralPath $objdump) {
    $names = @(& $objdump -p $exe | Select-String 'DLL Name:\s*(\S+)' | ForEach-Object { $_.Matches[0].Groups[1].Value })
    $foreign = @($names | Where-Object { $_ -match '^lib|gfortran|quadmath|winpthread|gcc' })
    if ($foreign.Count -gt 0) { throw "the program needs compiler DLLs: $($foreign -join ', ')" }
    $dlls = 'none of the compiler; Windows provides ' + ($names -join ', ')
}

$installed = Join-Path $OutDir 'nastran95.exe'
$record = @(
    "NASTRAN-95, built by tools\build-nastran95.ps1 on $today",
    "source: github.com/nasa/NASTRAN-95 commit $commit",
    "source archive SHA256: $((Get-FileHash -LiteralPath $SourceZip -Algorithm SHA256).Hash.ToLower())",
    "compiler: $((& $Gfortran --version | Select-Object -First 1))",
    "compile flags: $($flags -join ' ')",
    # The specs file is named without its folder: this record travels with the program.
    "link flags: $(($linkFlags -replace '^-specs=.*[\\/]', '-specs=') -join ' ')  (the specs file, used when the compiler path has a space, only leaves out default-manifest.o)",
    "patches (folder patches, listed in CHANGES.txt): $(($patches | ForEach-Object Name) -join ', ')",
    "run-time DLLs: $dlls",
    "nastran95.exe: $((Get-Item -LiteralPath $installed).Length) bytes",
    "nastran95.exe SHA256: $((Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash.ToLower())"
)
[IO.File]::WriteAllLines((Join-Path $OutDir 'PROVENANCE.txt'), [string[]]$record)
Write-Host ''
$record | ForEach-Object { Write-Host $_ }
$rfPath = Join-Path $OutDir 'rf'
if ($rfPath.Length -gt 72) { Write-Warning "$rfPath is longer than 72 characters: NASTRAN-95 cannot open its rigid formats there." }

# --- demonstration decks -----------------------------------------------------
if ($RunDemos) {
    $env:DIRCTY = '.'
    $env:LOGNM = 'nastran.f03'
    $env:DBMEM = '12000000'
    $env:OCMEM = '2000000'
    $env:RFDIR = $rfPath
    $unused = @('NPTPNM', 'PLTNM', 'DICTNM', 'PUNCHNM', 'OPTPNM', 'FTN11', 'FTN12')
    $unused += 13..21 | ForEach-Object { "FTN$_" }
    $unused += 1..10 | ForEach-Object { "SOF$_" }
    foreach ($name in $unused) { Set-Item -Path "env:$name" -Value 'none' }
    $listings = Join-Path $BuildDir 'listings'
    foreach ($deck in Get-ChildItem -LiteralPath (Join-Path $repo 'fixtures\nastran95') -Filter *.n95) {
        $work = Join-Path $BuildDir "run\$($deck.BaseName)"
        New-Item -ItemType Directory -Force $work, $listings | Out-Null
        Copy-Item -LiteralPath $deck.FullName -Destination $work
        $listing = Join-Path $listings "$($deck.BaseName).out"
        $run = Start-Process -FilePath $installed -ArgumentList $deck.Name -WorkingDirectory $work -NoNewWindow -PassThru `
            -RedirectStandardOutput $listing -RedirectStandardError (Join-Path $work 'stderr.txt')
        if (-not $run.WaitForExit(600000)) {
            $run.Kill()
            Write-Host "$($deck.BaseName): stopped after 10 minutes"
            continue
        }
        $ended = Select-String -LiteralPath $listing -SimpleMatch '* * * END OF JOB * * *' -Quiet
        $fatal = Select-String -LiteralPath $listing -Pattern '(USER|SYSTEM) FATAL MESSAGE' -Quiet
        Write-Host "$($deck.BaseName): exit $($run.ExitCode), end of job $([bool]$ended), fatal message $([bool]$fatal)"
    }
    Write-Host ''
    Write-Host 'Compare the numbers with NASA''s listings:'
    Write-Host "  `$env:N95_LISTINGS = '$listings'; cargo test -p sf-n95 --test acceptance -- --ignored --nocapture"
}
# The last native command can leave a non-zero code behind (Select-Object -First stops it).
exit 0
