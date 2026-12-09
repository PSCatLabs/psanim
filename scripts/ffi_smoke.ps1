# Build the native static library (crates/psanim-ffi), compile the C smoke
# test against its header with MSVC, and run it: scripts/ffi_smoke.sh for
# Windows. CI runs this on Windows (the `test-windows` job).
#
#   scripts/ffi_smoke.ps1             the smoke test
#   scripts/ffi_smoke.ps1 bench 300   time per frame of the digital clock
#                                     at 44 px high, through the library
#
# Needs the MSVC toolchain's C compiler (Visual Studio or its Build Tools,
# with the C++ tools): it is found with vswhere, so no developer prompt is
# needed. Run it after `cargo test`, not alongside it: both use
# target\release.
$ErrorActionPreference = 'Stop'
Set-Location (Join-Path $PSScriptRoot '..')

# rustc prints the system libraries a static library needs only when it
# compiles the crate; touching a source makes sure it does.
(Get-Item 'crates/psanim-ffi/src/lib.rs').LastWriteTime = Get-Date
# (Cargo writes its progress to stderr: that is not an error here.)
$ErrorActionPreference = 'Continue'
$built = & cargo rustc --release -p psanim-ffi --lib -- --print native-static-libs 2>&1 | Out-String
$status = $LASTEXITCODE
$ErrorActionPreference = 'Stop'
if ($status -ne 0) { throw "cargo rustc failed ($status):`n$built" }
$libs = @()
if ($built -match 'native-static-libs: ([^\r\n]+)') {
    $libs = $Matches[1].Trim() -split '\s+'
} else {
    # What Rust's standard library asks of Windows, if rustc said nothing.
    $libs = 'kernel32.lib', 'advapi32.lib', 'bcrypt.lib', 'ntdll.lib', 'userenv.lib', 'ws2_32.lib', 'msvcrt.lib'
}
Write-Host "system libraries: $libs"

# The compiler's environment (cl.exe, its headers and libraries), as
# vcvars64.bat sets it.
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path $vswhere)) { throw "vswhere.exe not found: install Visual Studio or its Build Tools (C++ tools)" }
$vs = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vs) { throw 'no Visual Studio with the C++ tools (VC.Tools.x86.x64) was found' }
$vcvars = Join-Path $vs 'VC\Auxiliary\Build\vcvars64.bat'
cmd /c "`"$vcvars`" >nul && set" | ForEach-Object {
    if ($_ -match '^([^=]+)=(.*)$') { Set-Item -Path "env:$($Matches[1])" -Value $Matches[2] }
}

$out = 'target/ffi-smoke'
New-Item -ItemType Directory -Force -Path $out | Out-Null
# /MD: the Rust library links the DLL runtime. _CRT_SECURE_NO_WARNINGS: the
# test uses fopen as every platform's does.
& cl.exe /nologo /std:c11 /W3 /WX /O2 /MD /utf-8 /D_CRT_SECURE_NO_WARNINGS `
    /I crates\psanim-ffi\include `
    crates\psanim-ffi\tests\smoke.c target\release\psanim_ffi.lib @libs `
    "/Fo$out/" "/Fe$out/smoke.exe"
if ($LASTEXITCODE -ne 0) { throw "cl.exe failed ($LASTEXITCODE)" }
& "./$out/smoke.exe" @args
if ($LASTEXITCODE -ne 0) { throw "the smoke test failed ($LASTEXITCODE)" }
