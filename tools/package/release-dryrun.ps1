# Runs the PowerShell of .github\workflows\release.yml on this PC, taken from the
# file as it is, without downloading, installing, tagging or uploading anything.
#
#   powershell -File tools\package\release-dryrun.ps1              # inputs and package
#   powershell -File tools\package\release-dryrun.ps1 -SkipBuild   # package the last build
#   powershell -File tools\package\release-dryrun.ps1 -ChecksOnly  # inputs only
#
# Steps that download or install are named as skipped. The tests and lints have
# their own commands and are skipped too. `gh` is replaced by a stand-in that
# only records what it was asked. Every step's script is also parsed.
# The smoke job (install, analyse, uninstall) needs the installer and Inno Setup
# and is not run.
param(
    [switch]$SkipBuild,
    [switch]$ChecksOnly
)
. (Join-Path $PSScriptRoot 'common.ps1')

$workflow = Join-Path $script:RepoRoot '.github\workflows\release.yml'

# The steps of the workflow: job, name and script. Only the layout this file
# uses is read (jobs at 2 spaces, steps at 6, block scripts at 10).
function Get-Steps([string]$Path) {
    $lines = [IO.File]::ReadAllLines($Path, $script:Utf8)
    $job = ''
    $name = ''
    $inJobs = $false
    for ($i = 0; $i -lt $lines.Length; $i++) {
        $line = $lines[$i]
        if ($line -ceq 'jobs:') { $inJobs = $true; continue }
        if (-not $inJobs) { continue }
        if ($line -match '^  ([A-Za-z0-9_-]+):\s*$') { $job = $Matches[1]; $name = ''; continue }
        if ($line -match '^      - (?:name: (.*))?') {
            $name = ''
            if ($line -match '^      - name: (.*)$') { $name = $Matches[1].Trim() }
        }
        if ($line -match '^        run: (.*)$') {
            $text = $Matches[1]
            if ($text.Trim() -eq '|') {
                $block = New-Object System.Collections.ArrayList
                while ($i + 1 -lt $lines.Length -and ($lines[$i + 1] -match '^\s*$' -or $lines[$i + 1] -match '^          ')) {
                    $i++
                    $l = ''
                    if ($lines[$i].Length -ge 10) { $l = $lines[$i].Substring(10) }
                    [void]$block.Add($l)
                }
                $text = $block -join "`n"
            }
            [pscustomobject]@{ Job = $job; Name = $name; Script = $text }
        }
    }
}

$steps = @(Get-Steps $workflow)
if ($steps.Count -lt 8) { throw "only $($steps.Count) steps were read from $workflow" }
$problems = 0
foreach ($s in $steps) {
    $errors = $null
    [void][Management.Automation.Language.Parser]::ParseInput($s.Script, [ref]$null, [ref]$errors)
    if ($errors) {
        $problems++
        Write-Host "PARSE ERROR in $($s.Job) / $($s.Name): $($errors[0].Message)"
    }
}
Write-Host "parsed $($steps.Count) step scripts, $problems with errors"
if ($problems) { exit 1 }

function Get-Step([string]$Job, [string]$Name) {
    $found = @($steps | Where-Object { $_.Job -eq $Job -and $_.Name -eq $Name })
    if ($found.Count -ne 1) { throw "the workflow has no step '$Name' in job '$Job'" }
    return $found[0]
}

$version = (Get-CargoMetadata (Get-Manifest).package.target).packages |
    Where-Object { $_.name -eq 'femos' } | ForEach-Object { $_.version }
$temp = New-TempFolder 'femos-dryrun-'
$shell = (Get-Process -Id $PID).Path

# Runs one step's script in a fresh PowerShell, as the runner would.
function Invoke-Step($Step, [hashtable]$Environment, [string]$Folder, [string]$Before = '') {
    $file = Join-Path $temp 'step.ps1'
    $text = "`$ErrorActionPreference = 'Stop'`r`n$Before`r`n$($Step.Script -replace "`r?`n", "`r`n")`r`n" +
        "if (Test-Path variable:\LASTEXITCODE) { exit `$LASTEXITCODE }`r`n"
    [IO.File]::WriteAllText($file, $text, (New-Object System.Text.UTF8Encoding($true)))
    $old = @{}
    foreach ($k in $Environment.Keys) {
        $old[$k] = [Environment]::GetEnvironmentVariable($k)
        [Environment]::SetEnvironmentVariable($k, $Environment[$k])
    }
    Push-Location -LiteralPath $Folder
    $keep = $script:ErrorActionPreference
    $script:ErrorActionPreference = 'Continue'
    try {
        & $shell -NoProfile -ExecutionPolicy Bypass -File $file 2>&1 | ForEach-Object { Write-Host "    $_" }
        return $LASTEXITCODE
    } finally {
        $script:ErrorActionPreference = $keep
        Pop-Location
        foreach ($k in $old.Keys) { [Environment]::SetEnvironmentVariable($k, $old[$k]) }
    }
}

function New-Environment([string]$Version, [string]$Draft, [string]$Create) {
    @{
        INPUT_VERSION = $Version; INPUT_DRAFT = $Draft; INPUT_CREATE = $Create
        GITHUB_REF = 'refs/heads/main'; GITHUB_SHA = '0000000000000000000000000000000000000000'
        GITHUB_ENV = (Join-Path $temp 'github.env'); RUNNER_TEMP = $temp; ISCC = ''
    }
}

$results = New-Object System.Collections.ArrayList
function Add-Result([string]$What, [bool]$Ok) {
    [void]$results.Add([pscustomobject]@{ What = $What; Ok = $Ok })
    $word = 'FAILED'
    if ($Ok) { $word = 'ok' }
    Write-Host "  => ${word}: $What"
}

try {
    $inputs = Get-Step 'build' 'Check the inputs'
    Write-Host '== Check the inputs'
    Add-Result 'a run that makes no release is accepted' ((Invoke-Step $inputs (New-Environment $version 'true' 'false') $script:RepoRoot) -eq 0)
    Add-Result 'a wrong version is refused' ((Invoke-Step $inputs (New-Environment '9.9.9' 'true' 'false') $script:RepoRoot) -ne 0)
    Add-Result 'unticking "draft" is refused' ((Invoke-Step $inputs (New-Environment $version 'false' 'false') $script:RepoRoot) -ne 0)
    $m = Get-Manifest
    $missing = @($m.program | Where-Object { $_.group -eq 'bundled' -and $_.Contains('source') } |
            ForEach-Object { $_.source } | Where-Object { -not $_.sha256 } | ForEach-Object { $_.file })
    $code = Invoke-Step $inputs (New-Environment $version 'true' 'true') $script:RepoRoot
    if ($missing) {
        Add-Result "a draft is refused while hashes are missing ($($missing -join ', '))" ($code -ne 0)
    } else {
        Add-Result 'a draft is accepted: every hash is recorded' ($code -eq 0)
    }

    if (-not $ChecksOnly) {
        $environment = New-Environment $version 'true' 'false'
        foreach ($skip in 'Install the pinned toolchain', 'Fetch the bundled solvers (size and SHA-256 checked before unpacking)',
            'Test', 'Formatting and lints', 'Install Inno Setup', 'Source archives of the GPL programs') {
            [void](Get-Step 'build' $skip)
            Write-Host "== skipped: $skip"
        }
        Write-Host '== Create the Windows import libraries'
        if (-not (Test-Path (Join-Path $script:RepoRoot 'app\winlibs\libopengl32.a'))) {
            Add-Result 'import libraries' ((Invoke-Step (Get-Step 'build' 'Create the Windows import libraries') $environment $script:RepoRoot) -eq 0)
        }
        Write-Host '== Portable package'
        $package = Get-Step 'build' 'Portable package'
        if ($SkipBuild) { $package = [pscustomobject]@{ Job = 'build'; Name = $package.Name; Script = "$($package.Script) -SkipBuild" } }
        Add-Result 'portable package' ((Invoke-Step $package $environment $script:RepoRoot) -eq 0)
        Write-Host '== Privacy'
        Add-Result 'privacy check' ((Invoke-Step (Get-Step 'build' 'Nothing of the build machine in the package') $environment $script:RepoRoot) -eq 0)
        Write-Host '== Installer (script generated, not compiled)'
        Add-Result 'installer script' ((Invoke-Step (Get-Step 'build' 'Installer') $environment $script:RepoRoot) -eq 0)

        Write-Host '== SBOM and SHA-256 sums'
        # Stand-in for the installer that only Inno Setup can make.
        $setup = Join-Path $script:RepoRoot "dist\package\FEMOS-$version-setup.exe"
        $madeStandIn = -not (Test-Path -LiteralPath $setup)
        if ($madeStandIn) { [IO.File]::WriteAllText($setup, 'dry run: not an installer') }
        $release = Join-Path $script:RepoRoot 'dist\release'
        if (Test-Path -LiteralPath $release) { Remove-Item -LiteralPath $release -Recurse -Force }
        $ok = (Invoke-Step (Get-Step 'build' 'SBOM and SHA-256 sums') $environment $script:RepoRoot) -eq 0
        if ($madeStandIn) { Remove-Item -LiteralPath $setup -Force }
        Add-Result 'SBOM and sums' $ok

        Write-Host '== Draft job: sums, existing releases, command (gh is a stand-in)'
        $job = Join-Path $temp 'job'
        New-Item -ItemType Directory -Force $job | Out-Null
        if ($ok) { Copy-Item -LiteralPath $release -Destination (Join-Path $job 'release') -Recurse }
        $gh = "function gh { if (`$args[1] -eq 'list') { `$env:FAKE_TAGS } else { Write-Host `"would run: gh `$(`$args -replace '.*\\release\\', 'release\')`" }; `$global:LASTEXITCODE = 0 }"
        $draft = Get-Step 'draft' 'Verify the sums, then create a draft'
        $environment['FAKE_TAGS'] = ''
        Add-Result 'the draft command is formed' ((Invoke-Step $draft $environment $job $gh) -eq 0)
        $environment['FAKE_TAGS'] = "v$version"
        Add-Result 'an existing release of the version is refused' ((Invoke-Step $draft $environment $job $gh) -ne 0)
        $environment['FAKE_TAGS'] = ''
        if ($ok) { [IO.File]::AppendAllText((Join-Path $job 'release\build-info.json'), ' ') }
        Add-Result 'a changed file is refused by its sum' ((Invoke-Step $draft $environment $job $gh) -ne 0)
        if (Test-Path -LiteralPath $release) { Remove-Item -LiteralPath $release -Recurse -Force }
    }
} finally {
    Remove-Item -LiteralPath $temp -Recurse -Force
}
$failed = @($results | Where-Object { -not $_.Ok }).Count
Write-Host "dry run: $($results.Count - $failed) of $($results.Count) as expected"
if ($failed) { exit 1 }
