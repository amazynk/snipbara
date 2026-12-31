# Build Snipbara for Windows x64: the program, a portable zip and an installer.
#
#   powershell -ExecutionPolicy Bypass -File packaging\windows\build.ps1
#
# Needs the toolchain from rust-toolchain.toml with the MSVC target, the Visual
# Studio build tools, the Windows SDK and Inno Setup 6. Nothing is signed.
#
# Output in dist\: Snipbara-<version>-x64.zip and Snipbara-<version>-x64-Setup.exe

$ErrorActionPreference = 'Stop'
$root = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
Set-Location $root

function Confirm-Exit($what) {
    if ($LASTEXITCODE -ne 0) { throw "$what failed" }
}

$line = Select-String -Path Cargo.toml -Pattern '^version = "(.*)"' | Select-Object -First 1
if (-not $line) { throw "No version in Cargo.toml" }
$version = $line.Matches[0].Groups[1].Value
# Windows wants four numbers, without a name like -alpha.1.
$numbers = ($version -split '-')[0] + '.0'

# The icon, version and manifest of the program.
$work = Join-Path $root 'target\windows'
New-Item -ItemType Directory -Force $work | Out-Null
$header = "#define VERSION_NUMBERS $($numbers.Replace('.', ','))`r`n#define VERSION_TEXT `"$version`"`r`n"
[IO.File]::WriteAllText((Join-Path $work 'version.h'), $header)
$rc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\*\x64\rc.exe" |
    Sort-Object { [version]$_.Directory.Parent.Name } -Descending |
    Select-Object -First 1
if (-not $rc) { throw 'rc.exe not found. Install the Windows SDK.' }
$res = Join-Path $work 'snipbara.res'
& $rc.FullName /nologo /i $work /i $PSScriptRoot /fo $res (Join-Path $PSScriptRoot 'snipbara.rc')
Confirm-Exit 'rc.exe'

# The C runtime goes inside, so nobody has to install it first. With --target,
# none of this reaches the build scripts. The separator keeps paths with spaces
# in one piece.
$flags = @(
    '-Ctarget-feature=+crt-static'
    "-Clink-arg=$res"
    # The manifest is in the .res. The linker mustn't write another.
    '-Clink-arg=/MANIFEST:NO'
)
$before = $env:CARGO_ENCODED_RUSTFLAGS
try {
    $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]31
    cargo build --release --locked --target x86_64-pc-windows-msvc
    Confirm-Exit 'cargo build'
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $before
}
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
$exe = (Resolve-Path (Join-Path $targetDir 'x86_64-pc-windows-msvc\release\snipbara.exe')).Path
$built = (Get-Item $exe).VersionInfo.ProductVersion
if ($built -ne $version) { throw "snipbara.exe says version '$built', not '$version'" }

$dist = Join-Path $root 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null

# The portable zip has one folder, so unpacking it doesn't spill files.
$stage = Join-Path $work 'zip'
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
$folder = Join-Path $stage 'Snipbara'
New-Item -ItemType Directory -Force $folder | Out-Null
Copy-Item $exe, (Join-Path $root 'THIRD-PARTY-LICENSES.md') $folder
Copy-Item (Join-Path $root 'LICENSE') (Join-Path $folder 'LICENSE.txt')
$zip = Join-Path $dist "Snipbara-$version-x64.zip"
Compress-Archive -Path $folder -DestinationPath $zip -Force

$iscc = (Get-Command iscc.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) { $iscc = "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe" }
if (-not (Test-Path $iscc)) { throw 'Inno Setup 6 (ISCC.exe) not found' }
& $iscc /Qp "/DAppVersion=$version" "/DNumbers=$numbers" "/DExe=$exe" (Join-Path $PSScriptRoot 'snipbara.iss')
Confirm-Exit 'ISCC'
Write-Host "Built $zip and $dist\Snipbara-$version-x64-Setup.exe"
