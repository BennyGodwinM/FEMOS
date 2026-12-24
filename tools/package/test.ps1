# Checks of the manifest reader and of fetch.ps1 against file:// addresses.
# No network, nothing downloaded is run.  powershell -File tools\package\test.ps1
. (Join-Path $PSScriptRoot 'common.ps1')

$work = New-TempFolder ('femos test ' + [char]0xE9 + ' ')
$passed = 0
function Check([bool]$Ok, [string]$What) {
    if (-not $Ok) { throw "FAILED: $What" }
    $script:passed++
    Write-Host "ok: $What"
}
$shell = (Get-Process -Id $PID).Path
function Invoke-Fetch([string[]]$More) {
    $old = $ErrorActionPreference
    $script:ErrorActionPreference = 'Continue'
    $text = & $shell -NoProfile -ExecutionPolicy Bypass -File (Join-Path $PSScriptRoot 'fetch.ps1') @More 2>&1 | Out-String
    $script:ErrorActionPreference = $old
    return @{ code = $LASTEXITCODE; text = $text -replace '\s+', ' ' }
}

try {
    $real = Get-Manifest
    Check (@($real.program).Count -ge 3) 'the real manifest reads and validates'
    $pin = [regex]::Match([IO.File]::ReadAllText((Join-Path $script:RepoRoot 'rust-toolchain.toml')), '(?m)^channel = "([^"]+)"').Groups[1].Value
    Check ($pin -ceq "$($real.package.rust_version)-$($real.package.target)") 'the manifest and rust-toolchain.toml name one toolchain'

    # A stand-in publisher: one zip and one plain file.
    $site = Join-Path $work 'site'
    New-Item -ItemType Directory -Force "$work\content\pkg-1\licenses", $site | Out-Null
    [IO.File]::WriteAllText("$work\content\pkg-1\tool.exe", 'not really a program')
    [IO.File]::WriteAllText("$work\content\pkg-1\README.txt", 'top')
    [IO.File]::WriteAllText("$work\content\pkg-1\licenses\README.txt", 'inner')
    [IO.Compression.ZipFile]::CreateFromDirectory("$work\content", "$site\tool.zip")
    [IO.File]::WriteAllText("$site\LICENSE.txt", 'licence')

    function New-Manifest([string]$ZipHash, [string]$ExeHash, [string]$Name) {
        $url = ([Uri]"$site\tool.zip").AbsoluteUri
        $licence = ([Uri]"$site\LICENSE.txt").AbsoluteUri
        $path = Join-Path $work $Name
        Write-Text $path @"
schema = 1
[[program]]
id = "tool"
name = "Tool"
group = "bundled"
status = "available"
version = "1"
licence = "MIT"
dir = "tool"
  [[program.download]]
  file = "tool.zip"
  url = "$url"
  size = $((Get-Item "$site\tool.zip").Length)
  sha256 = "$ZipHash"
  [[program.download]]
  file = "LICENSE.txt"
  url = "$licence"
  size = $((Get-Item "$site\LICENSE.txt").Length)
  sha256 = "$(Get-Sha256 "$site\LICENSE.txt")"
  [[program.file]]
  path = "tool.exe"
  from = "tool.zip"
  sha256 = "$ExeHash"
  [[program.file]]
  path = "README.txt"
  from = "tool.zip"
  sha256 = "$(Get-Sha256 "$work\content\pkg-1\README.txt")"
  [[program.file]]
  path = "LICENSE.txt"
  from = "LICENSE.txt"
  sha256 = "$(Get-Sha256 "$site\LICENSE.txt")"
[[program]]
id = "later"
name = "Later"
group = "optional"
status = "unavailable"
note = "no build"
licence = "MIT"
dir = "later"
"@
        return $path
    }
    $zipHash = Get-Sha256 "$site\tool.zip"
    $exeHash = Get-Sha256 "$work\content\pkg-1\tool.exe"
    $zero = '0' * 64

    $good = New-Manifest $zipHash $exeHash 'good.toml'
    $r = Invoke-Fetch @('-Manifest', $good, '-Destination', "$work\out", '-Cache', "$work\cache", '-Record', "$work\record.txt", '-AllowFileUrls')
    if ($r.code -ne 0) { Write-Host $r.text }
    Check ($r.code -eq 0 -and (Get-Sha256 "$work\out\tool\tool.exe") -eq $exeHash) 'verified files are unpacked (path with space and accent)'
    Check ((Get-Content "$work\out\tool\README.txt") -eq 'top') 'the shallowest entry of a repeated name is taken'
    Check (@(Get-Content "$work\record.txt").Count -eq 3) 'installed files are recorded'

    $r = Invoke-Fetch @('-Manifest', $good, '-Destination', "$work\out2", '-Cache', "$work\cache2")
    Check ($r.code -ne 0 -and $r.text -match 'only https' -and -not (Test-Path "$work\out2")) 'file addresses are refused outside tests'

    $r = Invoke-Fetch @('-Manifest', (New-Manifest $zero $exeHash 'badzip.toml'), '-Destination', "$work\out3", '-Cache', "$work\cache3", '-AllowFileUrls')
    Check ($r.code -ne 0 -and $r.text -match 'wrong SHA-256' -and -not (Test-Path "$work\out3") -and -not (Get-ChildItem "$work\cache3")) 'a wrong archive hash stops before unpacking and keeps nothing'

    $r = Invoke-Fetch @('-Manifest', (New-Manifest $zipHash $zero 'badexe.toml'), '-Destination', "$work\out4", '-Cache', "$work\cache4", '-AllowFileUrls')
    Check ($r.code -ne 0 -and -not (Test-Path "$work\out4")) 'a wrong member hash installs nothing'

    $r = Invoke-Fetch @('-Manifest', (New-Manifest '' $exeHash 'nohash.toml'), '-Destination', "$work\out5", '-Cache', "$work\cache5", '-AllowFileUrls')
    Check ($r.code -ne 0 -and $r.text -match 'no SHA-256') 'a download without a recorded hash is not fetched'

    $r = Invoke-Fetch @('-Manifest', $good, '-Id', 'later', '-Destination', "$work\out6", '-Cache', "$work\cache6", '-AllowFileUrls')
    Check ($r.code -ne 0 -and $r.text -match 'no build') 'an unavailable program is refused with its reason'

    $bad = Join-Path $work 'bad.toml'
    Write-Text $bad ((Get-Content $good -Raw).Replace('path = "tool.exe"', 'path = "../tool.exe"'))
    $refused = $false
    try { [void](Get-Manifest $bad) } catch { $refused = $true }
    Check $refused 'a path leaving its folder is refused'
    Write-Host "$passed checks passed"
} finally {
    Remove-Item -LiteralPath $work -Recurse -Force
}

