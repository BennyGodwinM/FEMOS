# Looks for traces of the build machine in every file of a package: the
# user-profile path, the folder of this repository, and any "\Users\<name>"
# path, as ASCII/UTF-8 and as UTF-16, with either kind of slash (also doubled,
# as in JSON). Zip files are opened and their entries searched as well.
#
#   powershell -File tools\package\check-privacy.ps1 -Path dist\package\FEMOS-x.y.z-win64
#
# Exit code 0: nothing found. 1: something found (each file is listed with its
# counts). 2: the check itself could not run.
#
# The downloaded programs are shipped byte for byte as their publishers made
# them (their SHA-256 is in third-party.toml) and may hold their builders' own
# paths. In a file that has exactly its recorded hash, another person's
# "\Users\<name>" path is listed as "publisher's own" and does not fail the
# check; this machine's names and folders fail it in every file.
param(
    [Parameter(Mandatory = $true)][string[]]$Path,
    [string]$Manifest,
    # Show up to this many of the matched strings of each failing file.
    [int]$Show = 3,
    # Also list the files that are clean.
    [switch]$All,
    # More strings that must not appear (compared without regard to case).
    [string[]]$Forbid
)
. (Join-Path $PSScriptRoot 'common.ps1')

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Text.RegularExpressions;

public static class PrivacyScan {
    // Each byte as one character, so that a regular expression sees the bytes.
    static readonly System.Text.Encoding Bytes = System.Text.Encoding.GetEncoding(28591);

    // The text as stored: one byte a character. UTF-16 is turned into the same
    // form by dropping the zero bytes of its ASCII characters, at both
    // alignments.
    public static string[] Views(byte[] data) {
        var views = new string[3];
        views[0] = Bytes.GetString(data);
        for (int start = 0; start < 2; start++) {
            var narrow = new byte[(data.Length - start) / 2 + 1];
            int n = 0;
            for (int i = start; i + 1 < data.Length; i += 2)
                narrow[n++] = data[i + 1] == 0 ? data[i] : (byte)10;
            views[start + 1] = Bytes.GetString(narrow, 0, n);
        }
        return views;
    }

    public static List<string> Find(string[] views, string pattern, bool wideOnly) {
        var found = new List<string>();
        var re = new Regex(pattern, RegexOptions.IgnoreCase | RegexOptions.CultureInvariant);
        for (int v = wideOnly ? 1 : 0; v < (wideOnly ? 3 : 1); v++)
            foreach (Match m in re.Matches(views[v])) found.Add(m.Value);
        return found;
    }
}
'@

# A literal path as a pattern: either slash, once or doubled.
function Get-PathPattern([string]$Literal) {
    $parts = @($Literal -split '[\\/]+' | Where-Object { $_ } | ForEach-Object { [regex]::Escape($_) })
    return ($parts -join '[\\/]{1,2}')
}

try {
    $m = Get-Manifest $Manifest
    $published = @{}
    foreach ($p in $m['program']) {
        if (-not $p.Contains('download') -or -not $p['download']) { continue }
        foreach ($f in @(Get-Field $p 'file' @())) {
            if ($f['sha256']) { $published[$f['sha256']] = $true }
        }
    }

    $user = Split-Path $env:USERPROFILE -Leaf
    $own = New-Object System.Collections.ArrayList
    # This machine's profile folder, however it is written, and its name as a
    # folder of any path.
    [void]$own.Add('Users[\\/]{1,2}' + [regex]::Escape($user) + '(?![A-Za-z0-9])')
    [void]$own.Add('[\\/]' + [regex]::Escape($user) + '[\\/]')
    [void]$own.Add((Get-PathPattern $env:USERPROFILE))
    # The repository, whole and by its last two folder names.
    [void]$own.Add((Get-PathPattern $script:RepoRoot))
    $leaf = Split-Path $script:RepoRoot -Leaf
    $above = Split-Path (Split-Path $script:RepoRoot -Parent) -Leaf
    # Two ordinary names such as "work\femos" (a build runner) could be matched
    # by chance, so the short form is used only where the upper name has a space.
    if ($above -match ' ') { [void]$own.Add((Get-PathPattern "$above\$leaf")) }
    foreach ($x in @($Forbid | Where-Object { $_ })) { [void]$own.Add([regex]::Escape($x)) }
    $ownPattern = ($own | Select-Object -Unique) -join '|'
    # Anybody's profile folder. The names Windows itself uses are not people.
    # "Users" as Windows writes it: a lower-case "/users/x" is a Unix path, such
    # as those in NASA's run scripts.
    $anyPattern = '[\\/]{1,2}(?-i:Users)[\\/]{1,2}(?!(?:Public|Default|All Users)[\\/])[A-Za-z0-9._ -]{1,40}(?=[\\/])'

    $results = New-Object System.Collections.ArrayList
    function Test-Bytes([string]$Name, [byte[]]$Data) {
        $views = [PrivacyScan]::Views($Data)
        $sha = [Security.Cryptography.SHA256]::Create()
        try { $hash = ([BitConverter]::ToString($sha.ComputeHash($Data))).Replace('-', '').ToLowerInvariant() }
        finally { $sha.Dispose() }
        $mine8 = [PrivacyScan]::Find($views, $ownPattern, $false)
        $mine16 = [PrivacyScan]::Find($views, $ownPattern, $true)
        $any8 = [PrivacyScan]::Find($views, $anyPattern, $false)
        $any16 = [PrivacyScan]::Find($views, $anyPattern, $true)
        $asPublished = $published.ContainsKey($hash)
        $failures = $mine8.Count + $mine16.Count
        if (-not $asPublished) { $failures += $any8.Count + $any16.Count }
        [void]$results.Add([pscustomobject]@{
                File = $Name; Own = $mine8.Count + $mine16.Count; Users = $any8.Count; Users16 = $any16.Count
                Published = $asPublished; Failures = $failures
                Samples = @(@($mine8) + @($mine16) + @(if (-not $asPublished) { @($any8) + @($any16) }) |
                        Select-Object -Unique -First $Show)
            })
    }

    function Test-Zip([string]$Name, [string]$File) {
        $zip = [IO.Compression.ZipFile]::OpenRead($File)
        try {
            foreach ($entry in $zip.Entries) {
                if (-not $entry.Name) { continue }
                $buffer = New-Object IO.MemoryStream
                $from = $entry.Open()
                try { $from.CopyTo($buffer) } finally { $from.Dispose() }
                Test-Bytes "$Name!$($entry.FullName)" $buffer.ToArray()
                # The entry's own name can carry a path too.
                Test-Bytes "$Name!$($entry.FullName) (name)" ([Text.Encoding]::UTF8.GetBytes('/' + $entry.FullName + '/'))
            }
        } finally { $zip.Dispose() }
    }

    # Several given through -File arrive as one string.
    foreach ($root in @($Path | ForEach-Object { $_ -split ',' } | Where-Object { $_ })) {
        $item = Get-Item -LiteralPath $root
        $files = @(if ($item.PSIsContainer) { Get-ChildItem -LiteralPath $item.FullName -Recurse -File -Force } else { $item })
        foreach ($f in $files) {
            $name = $f.Name
            if ($item.PSIsContainer) { $name = $f.FullName.Substring($item.FullName.TrimEnd('\').Length + 1) }
            Test-Bytes $name ([IO.File]::ReadAllBytes($f.FullName))
            if ($f.Extension -eq '.zip') { Test-Zip $name $f.FullName }
        }
    }

    $bad = @($results | Where-Object { $_.Failures -gt 0 })
    $theirs = @($results | Where-Object { $_.Failures -eq 0 -and ($_.Users + $_.Users16) -gt 0 })
    Write-Host "privacy: $($results.Count) files and archive entries searched"
    foreach ($r in $theirs) {
        Write-Host "  publisher's own: $($r.File): $($r.Users) ASCII, $($r.Users16) UTF-16 (file as published)"
    }
    foreach ($r in $bad) {
        Write-Host "  FOUND $($r.File): this machine $($r.Own), \Users\ ASCII $($r.Users), UTF-16 $($r.Users16)"
        foreach ($s in $r.Samples) { Write-Host "        $s" }
    }
    if ($All) {
        foreach ($r in @($results | Where-Object { $_.Failures -eq 0 })) { Write-Host "  clean $($r.File)" }
    }
    $total = 0
    foreach ($r in $bad) { $total += $r.Failures }
    Write-Host "privacy: $total finding(s) in $($bad.Count) file(s)"
    if ($bad.Count) { exit 1 }
    exit 0
} catch {
    Write-Host "privacy check could not run: $_"
    exit 2
}
