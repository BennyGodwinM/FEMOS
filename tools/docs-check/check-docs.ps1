# Checks the documents against the code. Exit code 0 when everything agrees.
# Windows PowerShell 5.1; reads files only.
param([string]$Root = (Split-Path (Split-Path $PSScriptRoot)))

$ErrorActionPreference = 'Stop'
$Root = (Resolve-Path $Root).Path
$script:problems = New-Object System.Collections.ArrayList
$counts = [ordered]@{}

function Fail([string]$text) { [void]$script:problems.Add($text) }
function Read-Text([string]$rel) {
    [IO.File]::ReadAllText((Join-Path $Root $rel), [Text.Encoding]::UTF8)
}
function Get-Rel([string]$full) { $full.Substring($Root.Length + 1) }

# ---------------------------------------------------------------- links, images

$documents = @('README.md', 'app\README.md', 'SECURITY.md', 'CHANGELOG.md',
    'CONTRIBUTING.md' | ForEach-Object { Join-Path $Root $_ })
$documents += Get-ChildItem (Join-Path $Root 'docs') -Recurse -Filter *.md | ForEach-Object FullName
$guide = Join-Path $Root 'docs\guide'
$links = 0; $images = 0; $external = 0
foreach ($file in $documents) {
    $text = [IO.File]::ReadAllText($file, [Text.Encoding]::UTF8)
    $text = [regex]::Replace($text, '(?ms)^\s*```.*?^\s*```', '')
    $text = [regex]::Replace($text, '`[^`\n]*`', '')
    $found = @()
    foreach ($m in [regex]::Matches($text, '(!?)\[(?:[^\[\]]|\[[^\]]*\])*\]\(\s*<?([^)\s>]+)>?[^)]*\)')) {
        $found += , @($m.Groups[2].Value, ($m.Groups[1].Value -eq '!'))
    }
    foreach ($m in [regex]::Matches($text, '<(img|source|a)\b[^>]*?\b(src|srcset|href)="([^"]+)"')) {
        $found += , @($m.Groups[3].Value, ($m.Groups[1].Value -ne 'a'))
    }
    foreach ($f in $found) {
        $target = $f[0]
        if ($target -match '^(https?|mailto):') { $external++; continue }
        $path = ($target -split '#')[0]
        if (-not $path) { continue }
        if ($f[1]) { $images++ } else { $links++ }
        $full = [IO.Path]::GetFullPath((Join-Path (Split-Path $file) ($path -replace '/', '\')))
        if (-not (Test-Path -LiteralPath $full)) {
            Fail "$(Get-Rel $file): broken link or image '$target'"
        }
        elseif ($file.StartsWith("$guide\") -and -not $full.StartsWith("$guide\")) {
            Fail "$(Get-Rel $file): '$target' leaves docs\guide, so it breaks on the published site"
        }
    }
}
$counts['documents read'] = $documents.Count
$counts['relative links'] = $links
$counts['images'] = $images
$counts['web links (not fetched)'] = $external

# ----------------------------------------------------------------------- menus

# Labels of commands: every `Name => "Label".into()` arm of a label() function.
function Get-Labels([string]$rel) {
    $map = @{}
    foreach ($m in [regex]::Matches((Read-Text $rel),
            '(?m)^\s*(?:Action::|Command::)?(\w+)(?:\(Format::(\w+)\))?(?:\([^)]*\)|\s*\{[^}]*\})?\s*=>\s*"([^"]*)"\.into\(\)')) {
        $key = $m.Groups[1].Value
        if ($m.Groups[2].Success) { $key += ":" + $m.Groups[2].Value }
        if (-not $map.ContainsKey($key)) { $map[$key] = $m.Groups[3].Value }
    }
    $map
}
$labels = @{
    C        = Get-Labels 'app\src\commands.rs'
    Dock     = Get-Labels 'app\src\dock\mod.rs'
    Analyses = Get-Labels 'app\src\solve\mod.rs'
    Scripts  = Get-Labels 'app\src\script\mod.rs'
    Gmsh     = Get-Labels 'app\src\gmsh\mod.rs'
    post     = Get-Labels 'app\src\post\mod.rs'
    Geometry = Get-Labels 'app\src\geometry\mod.rs'
}

# The strings of `Type::Variant => "Label"` arms or `Variant => ("key", "Label")`.
function Get-EnumLabels([string]$rel, [string]$enum) {
    $text = Read-Text $rel
    $block = [regex]::Match($text, "(?ms)(?<![:\w])$enum\s*\{(.*?)^\s*\}\)?;")
    if ($block.Success) {
        $pairs = [regex]::Matches($block.Groups[1].Value, '(?m)^\s*\w+\s*=\s*"[^"]*"\s*,\s*"([^"]*)"')
        if ($pairs.Count -gt 0) { return @($pairs | ForEach-Object { $_.Groups[1].Value }) }
    }
    $arms = [regex]::Matches($text, "(?:$enum|Self)::\w+\s*=>\s*`"([A-Z][^`"]*)`"")
    return @($arms | ForEach-Object { $_.Groups[1].Value })
}

$menusText = Read-Text 'app\src\menus.rs'
$menusText = [regex]::Replace($menusText, '(?m)//.*$', '')
$paneLabels = @(Get-EnumLabels 'app\src\settings.rs' 'Pane' | Select-Object -Unique)
$dynamic = @{
    'Pane::ALL' = $paneLabels
    'styles'    = @(Get-EnumLabels 'app\src\gfx\config.rs' 'DisplayMode')
    'picking'   = @(Get-EnumLabels 'app\src\gfx\config.rs' 'SelectMode')
    'shown'     = @(Get-EnumLabels 'app\src\gfx\config.rs' 'ViewItem')
    'View::ALL' = @(Get-EnumLabels 'app\src\gfx\config.rs' 'View')
}
foreach ($k in @($dynamic.Keys)) {
    if ($dynamic[$k].Count -eq 0) { Fail "checker: no labels found for $k" }
}
$perEntity = @([regex]::Matches(
        [regex]::Match($menusText, '(?s)fn per_entity.*?into_iter').Value, '\("([^"]+)",') |
    ForEach-Object { $_.Groups[1].Value })

$expected = @{}
$planned = New-Object System.Collections.ArrayList
$propertyRows = 0
function Add-Entry([string]$menu, [string[]]$path, [string]$label) {
    $row = (@($path) + $label | Where-Object { $_ }) -join ' > '
    if (-not $expected.ContainsKey($menu)) { $expected[$menu] = New-Object System.Collections.ArrayList }
    [void]$expected[$menu].Add($row)
    $row
}

# Index just past the parenthesis that closes the one at $open.
function Skip-Group($tokens, [int]$open) {
    $depth = 0
    for ($i = $open; $i -lt $tokens.Count; $i++) {
        if ($tokens[$i] -match '^[\(\[\{]$') { $depth++ }
        elseif ($tokens[$i] -match '^[\)\]\}]$') { $depth--; if ($depth -eq 0) { return $i + 1 } }
    }
    $tokens.Count
}

function Resolve-Command([string]$expr) {
    if ($expr -match 'TogglePane\(|OpenPath\(|LoadLayout\(|DeleteLayout\(|Orient\(\*|\(\*\w\)') { return $null }
    if ($expr -match '^C::Planned\(') { return $null }
    if ($expr -match 'gmsh::Action::(\w+)') { return $labels.Gmsh[$Matches[1]] }
    if ($expr -match 'post::Action::(\w+)') { return $labels.post[$Matches[1]] }
    if ($expr -match '(Analyses|Scripts|Dock)::(\w+)') { return $labels[$Matches[1]][$Matches[2]] }
    if ($expr -match '^C::(\w+)\(Format::(\w+)\)') { return $labels.C["$($Matches[1]):$($Matches[2])"] }
    if ($expr -match '^C::(\w+)$') { return $labels.C[$Matches[1]] }
    return "?$expr"
}

$tokens = @([regex]::Matches($menusText,
        '"(?:[^"\\]|\\.)*"|[A-Za-z_]\w*(?:::[A-Za-z_]\w*)*!?|=>|[^\s\w]') | ForEach-Object Value)
$start = [array]::IndexOf($tokens, 'items')
$end = [array]::IndexOf($tokens, 'checked')
$menu = $null
$subs = New-Object System.Collections.Stack
$depth = 0
$i = $start
while ($i -lt $end) {
    $t = $tokens[$i]
    $next = $tokens[$i + 1]
    if ($t -match '^[\(\[\{]$') { $depth++; $i++; continue }
    if ($t -match '^[\)\]\}]$') {
        $depth--
        while ($subs.Count -and $subs.Peek().Depth -gt $depth) { [void]$subs.Pop() }
        $i++; continue
    }
    if ($t -match '^"(.*)"$' -and $next -eq '=>') { $menu = $Matches[1]; $i += 2; continue }
    if ($t -eq 'window' -and $tokens[$i - 1] -eq 'fn') { $menu = 'Window' }
    $path = @($subs.ToArray() | ForEach-Object Name)
    [array]::Reverse($path)

    # Statements that only build a list shown through a named submenu.
    if ($t -eq 'let' -and $next -match '^(mut)?$|^(recent|toolbars|load|own|styles|shown|picking|open|form|w|named|plan|dialog)$') {
        $n = if ($next -eq 'mut') { $tokens[$i + 2] } else { $next }
        if ($n -match '^(recent|toolbars|load|own|styles|shown|picking|open|form|w|named|plan|dialog)$') {
            $d = 0
            while ($i -lt $end) {
                if ($tokens[$i] -match '^[\(\[\{]$') { $d++ }
                elseif ($tokens[$i] -match '^[\)\]\}]$') { $d-- }
                elseif ($tokens[$i] -eq ';' -and $d -eq 0) { break }
                $i++
            }
            $i++; continue
        }
    }
    if ($t -match '^(recent|toolbars|load)$' -and $next -eq '.' -and $tokens[$i + 2] -match '^(push|extend)$') {
        $i = Skip-Group $tokens ($i + 3); continue
    }

    if ($t -eq 'Sub' -and $next -eq '(' -and $tokens[$i + 2] -match '^"(.*)"$') {
        $name = $Matches[1]
        $arg = $tokens[$i + 4]
        if ($arg -match '^(recent|toolbars|load|own|styles|shown|picking)$') {
            $here = @($path) + $name
            switch ($arg) {
                'recent' { [void](Add-Entry $menu $here '(a file)'); [void](Add-Entry $menu $here $labels.C['ClearRecent']) }
                'toolbars' {
                    [void](Add-Entry $menu $here '(each toolbar)')
                    [void](Add-Entry $menu $here $labels.Dock['Customize'])
                    [void](Add-Entry $menu $here $labels.C['ResetToolbars'])
                }
                'load' { [void](Add-Entry $menu $here '(name)'); [void](Add-Entry $menu $here $labels.Dock['ImportLayout']) }
                'own' { [void](Add-Entry $menu $here '(name)') }
                default { foreach ($l in $dynamic[$arg]) { [void](Add-Entry $menu $here $l) } }
            }
            $i = Skip-Group $tokens ($i + 1); continue
        }
        $subs.Push(@{ Name = $name; Depth = $depth + 1 })
        $depth++; $i += 3; continue
    }
    if ($t -match '^(Item::As|Item::CheckAs|open|form|plan|named|dialog)$' -and $next -eq '(') {
        if ($tokens[$i + 2] -match '^"(.*)"$') {
            $row = Add-Entry $menu $path $Matches[1]
            if ($t -eq 'plan') { [void]$planned.Add("$menu > $row") }
        }
        $i = Skip-Group $tokens ($i + 1); continue
    }
    if ($t -eq 'planned' -and $next -eq '(' -and $tokens[$i - 1] -ne 'fn') {
        $after = Skip-Group $tokens ($i + 1)
        foreach ($s in $tokens[($i + 2)..($after - 1)]) {
            if ($s -match '^"(.*)"$') {
                $row = Add-Entry $menu $path $Matches[1]
                [void]$planned.Add("$menu > $row")
            }
        }
        $i = $after; continue
    }
    if ($t -eq 'per_entity' -and $tokens[$i - 1] -ne 'fn') {
        foreach ($l in $perEntity) { [void](Add-Entry $menu $path $l) }
        $i = Skip-Group $tokens ($i + 1); continue
    }
    if ($t -eq 'PropKind::ALL') { $propertyRows++; [void](Add-Entry $menu $path '(each property type)') }
    if ($t -eq 'Pane::ALL') { foreach ($l in $dynamic['Pane::ALL']) { [void](Add-Entry $menu $path $l) } }
    if ($t -eq 'View::ALL') { foreach ($l in $dynamic['View::ALL']) { [void](Add-Entry $menu $path $l) } }
    if ($t -eq 'format!') { [void](Add-Entry $menu $path 'View n'); $i = Skip-Group $tokens ($i + 1); continue }
    if ($t -match '^(Do|Item::Do|Item::Check|w)$' -and $next -eq '(') {
        $after = Skip-Group $tokens ($i + 1)
        $expr = -join $tokens[($i + 2)..($after - 2)]
        if ($expr -notmatch 'PropKind|^\*|^p\)|^a\)') {
            if ($t -eq 'w' -and $expr -match '^Dock::(\w+)') { $label = $labels.Dock[$Matches[1]] }
            else {
                if ($t -eq 'Item::Check') { $expr = $expr -replace ',[^,]*$', '' }
                $label = Resolve-Command $expr
            }
            if ($label -and $label.StartsWith('?')) {
                if ($label -notmatch 'NewProperty|^\?[a-z\*]') { Fail "checker: cannot read the menu entry $expr in $menu" }
            }
            elseif ($label) { [void](Add-Entry $menu $path $label) }
            elseif ($expr -match '::' -and $expr -notmatch 'TogglePane|OpenPath|LoadLayout|DeleteLayout|Planned|\(\*') {
                Fail "checker: no label for menu entry $expr in $menu"
            }
        }
        $i = $after; continue
    }
    $i++
}

$guideMenus = @{}
$notYet = New-Object System.Collections.ArrayList
$section = $null; $rows = 0
foreach ($line in (Read-Text 'docs\guide\reference\menus.md') -split "`r?`n") {
    if ($line -match '^## (.+)$') { $section = $Matches[1]; continue }
    if (-not $section -or $section -eq 'Not yet available outside the menus') { continue }
    if ($line -notmatch '^\|\s*(.+?)\s*\|\s*(.*?)\s*\|\s*$') { continue }
    $cell = $Matches[1]; $what = $Matches[2]
    if ($cell -eq 'Command' -or $cell -match '^-+$') { continue }
    if (-not $guideMenus.ContainsKey($section)) { $guideMenus[$section] = New-Object System.Collections.ArrayList }
    $rows++
    $cell = $cell -replace '^Toolbars > \(each of the \d+ toolbars\)$', 'Toolbars > (each toolbar)'
    $cell = $cell -replace '^Property > New \w+ Property$', 'Property > (each property type)'
    [void]$guideMenus[$section].Add($cell)
    if ($what -match '^\*\*Not yet available\*\*') { [void]$notYet.Add("$section > $cell") }
}
foreach ($name in @(@($expected.Keys) + @($guideMenus.Keys) | Sort-Object -Unique)) {
    $code = @($expected[$name] | Sort-Object -Unique)
    $doc = @($guideMenus[$name] | Sort-Object -Unique)
    foreach ($r in $code) { if ($r -and $doc -cnotcontains $r) { Fail "guide menus.md, $name`: missing '$r'" } }
    foreach ($r in $doc) { if ($r -and $code -cnotcontains $r) { Fail "guide menus.md, $name`: '$r' is not in menus.rs" } }
}
foreach ($r in $planned) { if ($notYet -cnotcontains $r) { Fail "guide menus.md: '$r' is a placeholder but not marked" } }
foreach ($r in $notYet) { if ($planned -cnotcontains $r) { Fail "guide menus.md: '$r' is marked not available but is not a placeholder" } }
$counts['menus'] = $expected.Keys.Count
$counts['menu rows in the guide'] = $rows
$counts['placeholder menu entries'] = $planned.Count

# ----------------------------------------------------------- --show and options

$specSources = @{
    'app\src\shot.rs'        = '(?s)fn parse_post.*?\r?\n\}.*?fn strength_script.*?fn parse_one.*?\r?\n\}'
    'app\src\dock\shot.rs'   = '(?s)pub fn parse\(parts.*?\r?\n    \}'
    'app\src\script\mod.rs'  = '(?s)pub fn parse\(parts: &\[&str\]\) -> Option<Show>.*?\r?\n    \}'
}
$words = New-Object System.Collections.ArrayList
$heads = New-Object System.Collections.ArrayList
$parsePost = [regex]::Match((Read-Text 'app\src\shot.rs'), '(?s)fn parse_post.*?\r?\n\}').Value
foreach ($rel in $specSources.Keys) {
    $text = Read-Text $rel
    $body = [regex]::Match($text, $specSources[$rel]).Value
    if ($rel -eq 'app\src\shot.rs') {
        $body = $parsePost
        foreach ($fn in 'strength_script', 'parse_one') {
            $body += "`n" + [regex]::Match($text, "(?s)fn $fn\b.*?\r?\n\}").Value
        }
    }
    if (-not $body) { Fail "checker: spec parser not found in $rel"; continue }
    # Array patterns at the start of a match arm, and the alternatives inside them.
    foreach ($arm in [regex]::Matches($body, '(?m)^\s*\[((?:[^\[\]]|\r?\n)*?)\]\s*(?:if[^=]*)?=>')) {
        $pattern = $arm.Groups[1].Value
        foreach ($s in [regex]::Matches($pattern, '"([^"]+)"')) { [void]$words.Add($s.Groups[1].Value) }
        if ($rel -eq 'app\src\shot.rs' -and $arm.Value -match '^\s*\["') {
            $first = ($pattern -split ',')[0]
            foreach ($s in [regex]::Matches($first, '"([^"]+)"')) { [void]$heads.Add($s.Groups[1].Value) }
        }
    }
}
foreach ($rel in 'app\src\meshing\shot.rs', 'app\src\geometry\shot.rs', 'app\src\charting\shot.rs', 'app\src\tools\shot.rs') {
    $list = [regex]::Match((Read-Text $rel), '(?s)const SCENARIOS[^=]*=\s*\[(.*?)\];')
    foreach ($s in [regex]::Matches($list.Groups[1].Value, '"([^"]+)"')) { [void]$words.Add($s.Groups[1].Value) }
}
$gmsh = [regex]::Match((Read-Text 'app\src\gmsh\shot.rs'), '(?s)pub fn scenario.*?\r?\n\}').Value
foreach ($s in [regex]::Matches($gmsh, '(?m)^        "([a-z-]+)" =>')) { [void]$words.Add($s.Groups[1].Value) }
foreach ($pair in @(@('app\src\entity.rs', 'Kind'), @('app\src\settings.rs', 'Pane'))) {
    foreach ($m in [regex]::Matches((Read-Text $pair[0]), "$($pair[1])::\w+\s*=>\s*`"([a-z-]+)`"")) {
        [void]$words.Add($m.Groups[1].Value)
    }
}
# Preferences tabs are named by their labels.
foreach ($m in [regex]::Matches((Read-Text 'app\src\dialogs\preferences.rs'), 'Tab::\w+\s*=>\s*"(\w+)"')) {
    [void]$words.Add($m.Groups[1].Value.ToLower())
}
# Keys of the choice lists that --show takes (view, mode, pick, map, convert, on/off).
foreach ($enum in 'DisplayMode', 'SelectMode', 'View', 'MapChoice', 'ConversionChoice', 'ViewItem') {
    $block = [regex]::Match((Read-Text 'app\src\gfx\config.rs'), "(?ms)(?<![:\w])$enum\s*\{(.*?)^\s*\}\s*\)?;")
    $found = [regex]::Matches($block.Groups[1].Value, '(?m)^\s*\w+\s*=\s*"([^"]*)"')
    if ($found.Count -eq 0) { Fail "checker: no keys found for $enum" }
    foreach ($m in $found) { [void]$words.Add($m.Groups[1].Value) }
}
$appReadme = Read-Text 'app\README.md'
$table = [regex]::Match($appReadme, '(?s)`--show` specs.*?\r?\n\r?\n(\|.*?)\r?\n\r?\n').Groups[1].Value
$known = @{}
foreach ($m in [regex]::Matches($table, '`([^`]+)`')) {
    foreach ($p in ($m.Groups[1].Value -split ':')) { $known[$p] = $true }
}
$words = @($words | Sort-Object -Unique)
foreach ($w in $words) { if (-not $known[$w]) { Fail "app\README.md: --show word '$w' is not in the spec table" } }
$heads = @($heads | Sort-Object -Unique)
$stated = [regex]::Match($appReadme, '(\d+) spec names').Groups[1].Value
if ($stated -ne "$($heads.Count)") { Fail "app\README.md: states '$stated' spec names, the code has $($heads.Count)" }
$flags = @([regex]::Matches((Read-Text 'app\src\main.rs'), '(?m)^\s*(?:"-h"\s*\|\s*)?"(--[a-z-]+)"(?:\s*\|\s*"-h")?\s*=>') |
    ForEach-Object { $_.Groups[1].Value } | Sort-Object -Unique)
foreach ($f in $flags) { if ($appReadme -notmatch "``$f\b") { Fail "app\README.md: option $f is missing" } }
$counts['--show spec names'] = $heads.Count
$counts['--show words'] = $words.Count
$counts['command line options'] = $flags.Count

# ----------------------------------------------------------------- preferences

$keys = @(& (Join-Path $PSScriptRoot 'settings-keys.ps1') -Root $Root)
$prefs = Read-Text 'docs\guide\reference\preferences.md'
$named = @{}
foreach ($m in [regex]::Matches($prefs, '`([a-z_0-9]+(?:\.[a-z_0-9]+)*)`')) { $named[$m.Groups[1].Value] = $true }
foreach ($k in $keys) { if (-not $named[$k]) { Fail "guide preferences.md: setting '$k' is missing" } }
$section = [regex]::Match($prefs, '(?s)## Every key in the settings file.*').Value
foreach ($m in [regex]::Matches($section, '(?m)^\|[^|]*\|[^|]*\|(.*)\|\s*$')) {
    foreach ($n in [regex]::Matches($m.Groups[1].Value, '`([a-z_0-9.]+)`')) {
        if ($keys -cnotcontains $n.Groups[1].Value) { Fail "guide preferences.md: '$($n.Groups[1].Value)' is not a setting" }
    }
}
if ($section -notmatch "\b$($keys.Count) keys") { Fail "guide preferences.md: the stated key count is not $($keys.Count)" }
$counts['settings keys'] = $keys.Count

# ----------------------------------------------------------- benchmark numbers

function Get-Numbers([string]$text) {
    $t = $text -replace [string][char]0x2212, '-' -replace '<!--.*?-->', '' -replace '\]\([^)]*\)', ']'
    @([regex]::Matches($t, '(?<![\w.])[-+]?\d+(?:\.\d+)?(?![\w])') |
        ForEach-Object { [double]::Parse($_.Value, [Globalization.CultureInfo]::InvariantCulture) })
}
$bench = @((Read-Text 'docs\BENCHMARKS.md') -split "`r?`n")
$markers = 0; $compared = 0
foreach ($file in Get-ChildItem $guide -Recurse -Filter *.md) {
    $lines = [IO.File]::ReadAllLines($file.FullName, [Text.Encoding]::UTF8)
    for ($n = 0; $n -lt $lines.Count; $n++) {
        if ($lines[$n] -notmatch '<!-- bench: ') { continue }
        $where = "$(Get-Rel $file.FullName):$($n + 1)"
        # "a + b" names several BENCHMARKS.md lines; "x; y" are all in one line;
        # "=x" must be a whole table cell.
        $spec = [regex]::Match($lines[$n], '<!-- bench: (.*?) -->').Groups[1].Value
        $markers++
        $have = @()
        foreach ($part in ($spec -split ' \+ ')) {
            $terms = @($part -split ';' | ForEach-Object { $_.Trim() })
            $hits = @($bench | Where-Object {
                    $line = $_
                    $cells = @($line -split '\|' | ForEach-Object { $_.Trim() })
                    $all = $true
                    foreach ($term in $terms) {
                        if ($term.StartsWith('=')) { if ($cells -cnotcontains $term.Substring(1)) { $all = $false } }
                        elseif (-not $line.Contains($term)) { $all = $false }
                    }
                    $all
                })
            if ($hits.Count -eq 0) { Fail "$where`: no line of BENCHMARKS.md matches '$part'" }
            $have += @($hits | ForEach-Object { Get-Numbers $_ })
        }
        # A marker alone on its line covers the paragraph under it.
        if ($lines[$n].Trim() -match '^<!-- bench: .*? -->$') {
            $text = ''; $k = $n + 1
            while ($k -lt $lines.Count -and $lines[$k].Trim()) { $text += ' ' + $lines[$k]; $k++ }
        }
        else { $text = $lines[$n] -replace '<!--.*?-->', '' }
        # In a table row the first cell is the label.
        if ($lines[$n].StartsWith('|')) { $text = $text -replace '^\|[^|]*\|', '' }
        foreach ($v in @(Get-Numbers $text)) {
            $compared++
            if (@($have | Where-Object { [math]::Abs($_ - $v) -le 1e-9 * [math]::Max(1, [math]::Abs($v)) }).Count -eq 0) {
                Fail "$where`: $v is not in the BENCHMARKS.md line(s) for '$spec'"
            }
        }
    }
}
if ($markers -eq 0) { Fail 'guide: no benchmark markers found' }
$counts['benchmark markers'] = $markers
$counts['benchmark numbers compared'] = $compared

# ------------------------------------------------------- copies and audit list

$copies = 0
foreach ($name in 'fatigue', 'joints', 'laminates', 'metallic', 'panels', 'mesh-quality', 'SOURCES') {
    $copy = if ($name -eq 'SOURCES') { 'sources' } else { $name }
    $a = Read-Text "docs\theory\$name.md"
    $b = Read-Text "docs\guide\theory\$copy.md"
    $b = [regex]::Replace($b, '(?s)^---.*?\r?\n---\r?\n', '') -replace '<!--.*?-->', ''
    $norm = { param($t) ($t -replace '\[`?SOURCES\.md`?\]\(SOURCES\.md\)|\[Sources\]\(sources\.md\)', 'SOURCES' -replace '\\\|', '|' -replace '\s+', '') }
    $copies++
    if ((& $norm $a) -cne (& $norm $b)) { Fail "docs\guide\theory\$copy.md differs from docs\theory\$name.md" }
}
$counts['theory copies compared'] = $copies

$audit = Read-Text 'docs\guide\theory\audit.md'
$sources = Read-Text 'docs\theory\SOURCES.md'
$unverified = @($sources -split "`r?`n" | Where-Object { $_ -match '\|\s*no source found\s*\|\s*$' })
$rows = @($audit -split "`r?`n" | Where-Object { $_ -match '^\| [FBLMPTQV]\d+ \|' })
$inAudit = @($rows | Where-Object { $_ -match '\|\s*unverified\s*\|' -or $_ -match '\|\s*own choice\s*\|' }).Count
if ($inAudit -ne $unverified.Count) {
    Fail "audit.md has $inAudit unverified or own-choice rows; SOURCES.md has $($unverified.Count) 'no source found'"
}
$total = [regex]::Match($audit, '\| \*\*Total\*\* \|.*\*\*(\d+)\*\* \|\s*$', 'Multiline').Groups[1].Value
if ($total -ne "$($rows.Count)") { Fail "audit.md: total says $total, the tables hold $($rows.Count)" }
$counts['audit rows'] = $rows.Count

# ------------------------------------------------------------- old addresses

# The repository and guide moved when the product was renamed; the old guide
# address is dead. Only the dated records may still name them.
$old = 'stress' + 'field'
$oldAddress = "(?i)github\.com[/:]BennyGodwinM/$old|bennygodwinm\.github\.io/$old|(?m:^\s*cd $old\s*`$)"
$records = 'docs\ROADMAP.md', 'docs\WORKER-REPORTS.md'
$scanned = 0
$queue = New-Object System.Collections.Queue
$queue.Enqueue($Root)
while ($queue.Count) {
    foreach ($entry in Get-ChildItem -LiteralPath $queue.Dequeue() -Force) {
        if ($entry.PSIsContainer) {
            if ('.git', '.claude', 'target', 'dist', 'solvers', 'winlibs' -notcontains $entry.Name) { $queue.Enqueue($entry.FullName) }
            continue
        }
        if ('.md', '.rs', '.toml', '.yml', '.yaml', '.ps1', '.iss', '.rhai', '.json', '.txt', '.sh' -notcontains $entry.Extension) { continue }
        $rel = Get-Rel $entry.FullName
        if ($records -contains $rel) { continue }
        $scanned++
        $text = [IO.File]::ReadAllText($entry.FullName, [Text.Encoding]::UTF8)
        foreach ($m in [regex]::Matches($text, $oldAddress)) { Fail "${rel}: old address '$($m.Value.Trim())'" }
    }
}
$counts['files free of old addresses'] = $scanned

# ---------------------------------------------------------------------- result

foreach ($k in $counts.Keys) { Write-Output ('{0,-28} {1}' -f $k, $counts[$k]) }
if ($script:problems.Count) {
    Write-Output ''
    $script:problems | ForEach-Object { Write-Output "FAIL $_" }
    Write-Output "$($script:problems.Count) problem(s)"
    exit 1
}
Write-Output 'OK'
exit 0
