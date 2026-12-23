<#
.SYNOPSIS
  Builds NASA NASTRAN-95 for Windows x86-64 from NASA's source archive with gfortran.
  See docs\NASTRAN95-BUILD.md. UNTESTED: no Fortran compiler was available when it was written.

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
    [string]$BuildDir = (Join-Path $env:TEMP 'stressfield-n95-build'),
    # Accept an archive whose SHA256 is not the recorded one.
    [switch]$AllowOtherSource,
    # Run the demonstration decks of fixtures\nastran95 with the new program.
    [switch]$RunDemos
)

Set-StrictMode -Version 2
$ErrorActionPreference = 'Stop'

$repo = Split-Path -Parent $PSScriptRoot
if (-not $SourceZip) { $SourceZip = Join-Path $repo 'target\nastran95-src\NASTRAN-95-master.zip' }
if (-not $OutDir) { $OutDir = Join-Path $repo 'solvers\nastran95' }
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
$BuildDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($BuildDir)

$commit = '65e29e9db7b21a02bb42e723afa74fa7635ed765'
$zipSha256 = '3ac2560e376a147c188862ed1550ddc1cda07e09d68e5b7c87556ea653aee20e'
# Flags of the community CMake build https://github.com/Foadsf/NASTRAN-95 (see the doc).
$flags = @('-O0', '-w', '-fallow-invalid-boz', '-fallow-argument-mismatch', '-fdec', '-fno-automatic',
    '-fno-strict-aliasing', '-fwrapv', '-fno-aggressive-loop-optimizations', '-ffp-contract=off',
    '-fno-sign-zero', '-fno-backtrace', '-ffpe-summary=none')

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
$marker = Join-Path $BuildDir '.stressfield-n95'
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

# --- the changes to NASA's source (also written to CHANGES.txt) --------------
$latin1 = [Text.Encoding]::GetEncoding(28591)
function Edit-Source([string]$file, [string]$pattern, [string]$replacement) {
    $text = [IO.File]::ReadAllText($file, $latin1)
    $found = [regex]::Matches($text, $pattern, 'Multiline').Count
    if ($found -ne 1) { throw "$file : expected one match of '$pattern', found $found. The source differs: nothing was built." }
    $new = [regex]::Replace($text, $pattern, $replacement, 'Multiline')
    [IO.File]::WriteAllText($file, $new, $latin1)
}

$main = Join-Path $src 'mds\nastrn.f'
$insert = "CSTRESSFIELD: the deck may be named by the first argument.`n" +
          "      VALUE = ' '`n" +
          "      CALL GETARG ( 1, VALUE )`n" +
          "      IF ( VALUE .NE. ' ' ) OPEN ( 5, FILE=VALUE, STATUS='OLD' )`n"
Edit-Source $main '^(?=[ ]+OPEN \([ ]+3, FILE=DSNAMES\(3\))' $insert

$rf = Join-Path $src 'mds\rfopen.f'
Edit-Source $rf 'CHARACTER\*44([ ]+)RFDIR, DSN' 'CHARACTER RFDIR*72, DSN*80'
Edit-Source $rf 'DO 55 I = 44, 1, -1' 'DO 55 I = 72, 1, -1'
Edit-Source $rf 'LENR = 44' 'LENR = 72'
Edit-Source $rf ',A44\)' ',A80)'

$today = Get-Date -Format 'yyyy-MM-dd'
$changes = @"
Modifications to NASTRAN-95 (NASA/nasa/NASTRAN-95, commit $commit),
as NASA Open Source Agreement 1.3 requires them to be recorded.

Date: $today    Originator: the Stressfield project (tools/build-nastran95.ps1)

1. mds/nastrn.f: if a first command line argument is given, that file is opened as unit 5,
   so the input deck can be named instead of redirected from standard input.
2. mds/rfopen.f: the rigid format folder path (RFDIR) may be 72 characters instead of 44.

No other source file was changed.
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
    Push-Location $out
    try {
        for ($i = 0; $i -lt $files.Count; $i += 40) {
            $batch = @($files[$i..([Math]::Min($i + 39, $files.Count - 1))] | ForEach-Object { $_.FullName })
            & $Gfortran -c @flags "-I$src\mds" "-I$src\mis" @batch
            if ($LASTEXITCODE -ne 0) {
                foreach ($f in $batch) {
                    & $Gfortran -c @flags "-I$src\mds" "-I$src\mis" $f
                    if ($LASTEXITCODE -ne 0) { $failed += $f }
                }
            }
        }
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
Write-Host "linking $($objects.Count) objects"
& $Gfortran -static -o $exe "@$response"
if ($LASTEXITCODE -ne 0 -or -not (Test-Path -LiteralPath $exe)) { throw 'the link failed (see above)' }

# --- install into -OutDir ----------------------------------------------------
New-Item -ItemType Directory -Force (Join-Path $OutDir 'rf') | Out-Null
Copy-Item -LiteralPath $exe -Destination $OutDir -Force
Copy-Item -Path (Join-Path $src 'rf\*') -Destination (Join-Path $OutDir 'rf') -Force
Copy-Item -LiteralPath (Join-Path $src 'NASA Open Source Agreement-NASTRAN 95.doc') -Destination $OutDir -Force
[IO.File]::WriteAllText((Join-Path $OutDir 'CHANGES.txt'), $changes)
# A binary may be redistributed only with its source available.
$sourceOut = Join-Path $OutDir 'nastran95-source-modified.zip'
Compress-Archive -Path (Join-Path $src '*') -DestinationPath $sourceOut -Force

$installed = Join-Path $OutDir 'nastran95.exe'
$record = @(
    "NASTRAN-95 built $today",
    "source: commit $commit, $SourceZip",
    "source SHA256: $((Get-FileHash -LiteralPath $SourceZip -Algorithm SHA256).Hash.ToLower())",
    "compiler: $Gfortran $version ($machine)",
    "flags: $($flags -join ' ') ; link -static",
    "nastran95.exe: $((Get-Item -LiteralPath $installed).Length) bytes",
    "nastran95.exe SHA256: $((Get-FileHash -LiteralPath $installed -Algorithm SHA256).Hash.ToLower())"
)
[IO.File]::WriteAllLines((Join-Path $OutDir 'BUILD-RECORD.txt'), [string[]]$record)
Write-Host ''
$record | ForEach-Object { Write-Host $_ }
Write-Host 'Copy these lines into the NASTRAN-95 section of docs\SOLVERS.md.'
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
