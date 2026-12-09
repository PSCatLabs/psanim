# psanim plugin launcher, the Windows half (psanim-mcp.cmd runs it).
#
#   psanim-mcp.ps1 --exe      find psanim.exe; print E|<path> and R|<output root>
#   psanim-mcp.ps1 --locate   print the path of psanim.exe
#   psanim-mcp.ps1 --hook     SessionStart hook: report when psanim is missing
#
# There is no prebuilt psanim for Windows, so nothing is downloaded: the
# launcher uses $env:PSANIM_MCP_BIN, psanim.exe on PATH, or
# %USERPROFILE%\.cargo\bin\psanim.exe, whichever has the `mcp` command
# first. CI runs it on Windows (crates/psanim-cli/tests/plugin.rs,
# launcher_windows), directly and through psanim-mcp.cmd.
#
# Output root: the first existing directory of the plugin's output_dir
# option (--plugin-out-root=DIR), `out-root = DIR` in
# %APPDATA%\psanim\plugin.conf, the project (--plugin-project-dir=DIR), the
# working directory, and %APPDATA%\psanim\renders (created); never inside
# the plugin. stdout carries only the --exe lines, --locate's path or
# --hook's JSON.
$ErrorActionPreference = 'Stop'
$Repo = 'https://github.com/PSCatLabs/psanim'
$PluginDir = Split-Path -Parent $PSScriptRoot

function Say([string]$m) { [Console]::Error.WriteLine("psanim plugin: $m") }

function Test-Psanim([string]$p) {
    if (-not $p -or -not (Test-Path -LiteralPath $p -PathType Leaf)) { return $false }
    try {
        $v = & $p mcp --version 2>$null
        return ($v -match '^psanim-mcp \d')
    } catch { return $false }
}

function Find-Psanim {
    $c = @()
    if ($env:PSANIM_MCP_BIN) { $c += $env:PSANIM_MCP_BIN }
    $onPath = Get-Command psanim.exe -ErrorAction SilentlyContinue
    if ($onPath) { $c += $onPath.Source }
    if ($env:USERPROFILE) { $c += (Join-Path $env:USERPROFILE '.cargo\bin\psanim.exe') }
    foreach ($p in $c) { if (Test-Psanim $p) { return $p } }
    return $null
}

function Usable-Root([string]$v) {
    if (-not $v -or $v.Contains('${')) { return $null }
    if ($v.StartsWith('~')) { $v = $env:USERPROFILE + $v.Substring(1) }
    if (-not [System.IO.Path]::IsPathRooted($v)) { return $null }
    if (-not (Test-Path -LiteralPath $v -PathType Container)) { return $null }
    $d = (Resolve-Path -LiteralPath $v).ProviderPath.TrimEnd('\')
    if ($d -match '^[A-Za-z]:$') { return $null }
    if (($d + '\').StartsWith($PluginDir + '\', [StringComparison]::OrdinalIgnoreCase)) { return $null }
    return $d
}

function Choose-Root {
    $outArg = $null; $projArg = $null
    if ($env:PSANIM_LAUNCH_ARGS) {
        foreach ($m in [regex]::Matches($env:PSANIM_LAUNCH_ARGS, '(?:[^\s"]+|"[^"]*")+')) {
            $a = $m.Value.Trim('"')
            if ($a.StartsWith('--plugin-out-root=')) { $outArg = $a.Substring(18) }
            if ($a.StartsWith('--plugin-project-dir=')) { $projArg = $a.Substring(21) }
        }
    }
    $conf = $null
    if ($env:APPDATA) {
        $f = Join-Path $env:APPDATA 'psanim\plugin.conf'
        if (Test-Path -LiteralPath $f) {
            foreach ($line in Get-Content -LiteralPath $f) {
                if ($line -match '^\s*out-root\s*=\s*"?(.*?)"?\s*$') { $conf = $Matches[1] }
            }
        }
    }
    foreach ($v in @($outArg, $conf, $projArg, (Get-Location).ProviderPath)) {
        $r = Usable-Root $v
        if ($r) { return $r }
    }
    if ($env:APPDATA) {
        $d = Join-Path $env:APPDATA 'psanim\renders'
        New-Item -ItemType Directory -Force -Path $d | Out-Null
        return (Usable-Root $d)
    }
    return $null
}

$mode = if ($args.Count -gt 0) { $args[0] } else { '--exe' }
$exe = Find-Psanim
switch ($mode) {
    '--hook' {
        if ($exe) { exit 0 }
        $msg = "psanim plugin: psanim is not installed, and there is no prebuilt psanim for Windows, so the psanim MCP tools will not start. Build psanim from $Repo (cargo build --release -p psanim-cli), put psanim.exe on PATH or set PSANIM_MCP_BIN, and restart your agent."
        $j = ($msg | ConvertTo-Json)
        [Console]::Out.WriteLine("{`"systemMessage`": $j, `"hookSpecificOutput`": {`"hookEventName`": `"SessionStart`", `"additionalContext`": $j}}")
        exit 0
    }
    '--locate' {
        if (-not $exe) { Say "psanim not found; there is no prebuilt psanim for Windows. Build it from $Repo and put it on PATH."; exit 1 }
        [Console]::Out.WriteLine($exe)
        exit 0
    }
    default {
        if (-not $exe) { Say "psanim not found, so the psanim tools cannot start; there is no prebuilt psanim for Windows. Build it from $Repo (cargo build --release -p psanim-cli) and put psanim.exe on PATH, or set PSANIM_MCP_BIN."; exit 1 }
        [Console]::Out.WriteLine("E|$exe")
        $root = Choose-Root
        if ($root) { [Console]::Out.WriteLine("R|$root") } else { Say "no usable output directory, so out_path is off" }
        exit 0
    }
}
