# The optimised stressfield.exe and its build-info.json.
#
#   powershell -File tools\package\build.ps1
#
# Output: target\package\<target>\release\{stressfield.exe, build-info.json}.
# Optimisation and stripping are the workspace's [profile.release]; the version,
# icon and Windows version resource come from the workspace and app\build.rs.
#
# Reproducibility: --locked dependencies, the compiler version of the manifest,
# local paths replaced in the binary, no link time stamp, and the date taken
# from SOURCE_DATE_EPOCH or the commit. Two builds of one commit on one machine
# image should match; other images may differ (different Windows import
# libraries), and that has not been verified.
param(
    [string]$Manifest,
    # Fail instead of warning when rustc is not the manifest's version.
    [switch]$RequireToolchain
)
. (Join-Path $PSScriptRoot 'common.ps1')

$m = Get-Manifest $Manifest
$package = $m['package']
$target = $package['target']
$cargo = Get-CargoPath 'cargo'
$rustc = Get-CargoPath 'rustc'

Push-Location -LiteralPath $script:RepoRoot
try {
    $verbose = & $rustc -vV
    if ($LASTEXITCODE -ne 0) { throw 'rustc -vV failed' }
    $release = ($verbose | Where-Object { $_ -like 'release: *' }) -replace '^release: ', ''
    if ($release -ne $package['rust_version']) {
        $text = "rustc is $release, the manifest names $($package['rust_version'])"
        if ($RequireToolchain) { throw $text }
        Write-Warning $text
    }

    if (-not (Test-Path 'app\winlibs\libopengl32.a')) {
        & (Join-Path $script:RepoRoot 'tools\make-importlibs.ps1')
    }

    $commit = 'unknown'
    $dirty = $null
    $epoch = $env:SOURCE_DATE_EPOCH
    $git = Get-Command git -ErrorAction SilentlyContinue
    if (-not $git) { $git = Get-Command (Join-Path $env:ProgramFiles 'Git\cmd\git.exe') -ErrorAction SilentlyContinue }
    if ($git -and (Test-Path '.git')) {
        $commit = (& $git.Source rev-parse HEAD).Trim()
        $dirty = [bool](& $git.Source status --porcelain)
        if (-not $epoch) { $epoch = (& $git.Source log -1 --format=%ct).Trim() }
    }
    if (-not $epoch) { $epoch = [DateTimeOffset]::UtcNow.ToUnixTimeSeconds() }
    $env:SOURCE_DATE_EPOCH = [string]$epoch

    # Extra flags are given as a config file so that they are added to those of
    # .cargo\config.toml; RUSTFLAGS would replace them.
    $cargoHome = $env:CARGO_HOME
    if (-not $cargoHome) { $cargoHome = Join-Path $env:USERPROFILE '.cargo' }
    $sysroot = (& $rustc --print sysroot).Trim()
    $flags = @(
        "--remap-path-prefix=$cargoHome=cargo",
        "--remap-path-prefix=$sysroot=rust",
        "--remap-path-prefix=$($script:RepoRoot)=stressfield",
        '-C', 'link-arg=--no-insert-timestamp'
    )
    if (@($flags | Where-Object { $_.Contains("'") }).Count) { throw 'a build path holds an apostrophe' }
    $config = Join-Path $script:RepoRoot 'target\package\repro.toml'
    Write-Text $config ("[target.$target]`nrustflags = [" + (($flags | ForEach-Object { "'$_'" }) -join ', ') + "]`n")

    & $cargo --config $config build --release --locked -p $package['crate'] --target $target --target-dir target\package
    if ($LASTEXITCODE -ne 0) { throw 'the release build failed' }

    $out = Join-Path $script:RepoRoot "target\package\$target\release"
    $exe = Join-Path $out $package['exe']
    # Signed (if a certificate is given) before its hash is recorded.
    & (Join-Path $PSScriptRoot 'sign.ps1') -Path $exe
    $meta = Get-CargoMetadata $target
    $root = $meta.packages | Where-Object { $_.name -eq $package['crate'] }
    $node = $meta.resolve.nodes | Where-Object { $_.id -eq $root.id }
    $info = [ordered]@{
        name      = $package['name']
        version   = $root.version
        commit    = $commit
        modified  = $dirty
        date      = [DateTimeOffset]::FromUnixTimeSeconds([long]$epoch).UtcDateTime.ToString('yyyy-MM-ddTHH:mm:ssZ')
        toolchain = @($verbose)
        target    = $target
        profile   = 'release'
        features  = @($node.features)
        exe       = [ordered]@{
            file = $package['exe']; size = (Get-Item -LiteralPath $exe).Length; sha256 = Get-Sha256 $exe
        }
    }
    Write-Text (Join-Path $out 'build-info.json') (ConvertTo-Json $info -Depth 5)
    Write-Host "built $exe ($($info.exe.size) bytes), version $($info.version), commit $commit"
} finally {
    Pop-Location
}
