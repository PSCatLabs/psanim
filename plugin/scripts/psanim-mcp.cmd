@echo off
rem psanim plugin launcher for Windows. The plugin manifests name
rem scripts\psanim-mcp with no extension; on Windows the hosts find this file
rem beside it. psanim-mcp.ps1 finds psanim.exe and the output root; then this
rem file runs `psanim.exe mcp` itself, so PowerShell is not in the MCP stdio
rem path. stdout is the MCP channel: nothing here writes to it.
rem
rem There is no prebuilt psanim for Windows: build it from source
rem (cargo build --release -p psanim-cli) and put psanim.exe on PATH, or set
rem PSANIM_MCP_BIN. CI runs it on Windows (crates/psanim-cli/tests/plugin.rs,
rem launcher_windows): --locate, --hook, and a server started through it.
setlocal
set "PSModulePath="
if /i "%~1"=="--hook" goto ps1
if /i "%~1"=="--locate" goto ps1
rem The arguments (only the launcher's own --plugin-* options) go to the
rem .ps1 in an environment variable; none is passed on to psanim.
set "PSANIM_LAUNCH_ARGS=%*"
set "PSANIM_EXE="
set "PSANIM_ROOT="
for /f "usebackq tokens=1,* delims=|" %%a in (`powershell.exe -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "%~dp0psanim-mcp.ps1" --exe ^<NUL`) do (
  if "%%a"=="E" set "PSANIM_EXE=%%b"
  if "%%a"=="R" set "PSANIM_ROOT=%%b"
)
set "PSANIM_LAUNCH_ARGS="
if not defined PSANIM_EXE exit /b 1
if defined PSANIM_ROOT "%PSANIM_EXE%" mcp --out-root "%PSANIM_ROOT%"
if not defined PSANIM_ROOT "%PSANIM_EXE%" mcp
exit /b %ERRORLEVEL%
:ps1
powershell.exe -NoLogo -NoProfile -NonInteractive -ExecutionPolicy Bypass -File "%~dp0psanim-mcp.ps1" %* <NUL
exit /b %ERRORLEVEL%
