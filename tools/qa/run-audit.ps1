# Renders every panel scene headlessly, then audits the dumps.
#
#   pwsh -File tools/qa/run-audit.ps1                 # all scenes
#   pwsh -File tools/qa/run-audit.ps1 -Scene dust     # one scene
#   pwsh -File tools/qa/run-audit.ps1 -Exe target\rel2\release\clevo-app.exe
#
# Exits 1 when any scene reports a problem, so it can gate CI.
param(
    [string] $Scene = '',
    [string] $Exe = 'target\debug\clevo-app.exe',
    [string] $Python = 'python',
    [string] $OutDir = 'out\qa',
    [string] $Size = '400x640'
)

# Windows PowerShell 5.1 turns a native program's stderr into a terminating error when
# $ErrorActionPreference is 'Stop', and rune writes perf warnings there — keep it loose and
# fail explicitly instead.
$ErrorActionPreference = 'Continue'
$env:PYTHONIOENCODING = 'utf-8'
$env:RUNE_PERF_WARN = '0'

$all = @(
    'overview', 'performance', 'cooling', 'lighting', 'devices', 'settings',
    'dark', 'dark-overview',
    'limited', 'limited-cooling', 'limited-lighting', 'limited-overview',
    'mux-pending', 'dust'
)
$scenes = if ($Scene) { @($Scene) } else { $all }

if (-not (Test-Path $Exe)) { throw "找不到 $Exe，先 cargo build -p clevo-app" }
New-Item -ItemType Directory -Force $OutDir | Out-Null

$failed = 0
foreach ($s in $scenes) {
    $tree = Join-Path $OutDir "tree-$s.json"
    $shot = Join-Path $OutDir "shot-$s.png"
    & $Exe --mock --scene $s --size $Size --tree $tree --snap $shot 2>&1 | Out-Null
    if (-not (Test-Path $tree)) { throw "渲染 $s 失败：没有生成 $tree" }

    $structural = & $Python tools\qa\audit.py $tree $shot 2>&1
    $strict = & $Python tools\qa\strict.py $tree 2>&1
    $problems = (($structural + $strict) | Select-String -Pattern 'problems=|problem\(s\)' |
        ForEach-Object { [int]($_ -replace '.*?problems?=|.*?(\d+) problem.*', '$1') } | Measure-Object -Sum).Sum
    if ($null -eq $problems) { $problems = 0 }

    $line = ($structural | Select-String -Pattern 'nodes=' | Select-Object -First 1)
    "{0,-18} {1,3} problem(s)  {2}" -f $s, $problems, ($line -replace '^\S+ ', '')
    if ($problems -gt 0) {
        $failed++
        $structural | Where-Object { $_ -match '^\s{2}[A-Z]+' } | ForEach-Object { "    $_" }
        $strict | Where-Object { $_ -match '^\s{2}[A-Z]+' } | ForEach-Object { "    $_" }
    }
}

""
"scenes=$($scenes.Count) with-problems=$failed  dumps in $OutDir"
if ($failed -gt 0) { exit 1 }