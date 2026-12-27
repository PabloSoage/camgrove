# Builds the Windows program with FFmpeg linked in: target\release\camgrove-desktop.exe
#
# FFmpeg comes from vcpkg (vcpkg.json): the one of Visual Studio or Build Tools (component "vcpkg
# package manager"), one on PATH or in VCPKG_ROOT. The first time takes some minutes; it is kept.
#
#   scripts\build-windows.ps1            # other arguments go to cargo, as in: clippy, test, --locked
#   scripts\build-windows.ps1 clippy

$ErrorActionPreference = 'Stop'
$repo = Split-Path $PSScriptRoot
$triplet = 'x64-windows-static-md'

function Find-Vcpkg {
    if ($env:VCPKG_ROOT -and (Test-Path "$env:VCPKG_ROOT\vcpkg.exe")) { return "$env:VCPKG_ROOT\vcpkg.exe" }
    if ($env:VCPKG_INSTALLATION_ROOT) { return "$env:VCPKG_INSTALLATION_ROOT\vcpkg.exe" }
    $onPath = Get-Command vcpkg -ErrorAction SilentlyContinue
    if ($onPath) { return $onPath.Source }
    $vswhere = "${env:ProgramFiles(x86)}\Microsoft Visual Studio\Installer\vswhere.exe"
    if (Test-Path $vswhere) {
        foreach ($vs in & $vswhere -all -products * -property installationPath) {
            if (Test-Path "$vs\VC\vcpkg\vcpkg.exe") { return "$vs\VC\vcpkg\vcpkg.exe" }
        }
    }
    throw 'vcpkg not found: add the "vcpkg package manager" component to Visual Studio, or set VCPKG_ROOT'
}

$root = "$repo\.vcpkg\installed"
& (Find-Vcpkg) install --triplet $triplet --x-manifest-root=$repo --x-install-root=$root
if ($LASTEXITCODE) { exit $LASTEXITCODE }
$env:FFMPEG_DIR = "$root\$triplet"

# A list also when there is only one: otherwise it would be given letter by letter.
$what = $args[0]
$rest = @($args | Select-Object -Skip 1)
switch ($what) {
    'clippy' { cargo clippy -p camgrove-desktop --all-targets @rest -- -D warnings }
    'test' { cargo test -p camgrove-desktop @rest }
    default { cargo build -p camgrove-desktop --release @args }
}
exit $LASTEXITCODE
