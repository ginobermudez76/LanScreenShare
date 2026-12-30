<#
.SYNOPSIS
    Builds libffi_bridge.so for Android (arm64-v8a) using the local Android NDK
    and packages the unified Flutter APK with the native Rust core bundled.
#>
[CmdletBinding()]
param(
    [ValidateSet("debug", "release")]
    [string]$BuildMode = "release",
    [int]$AndroidApiLevel = 29,
    [string]$NdkPath = ""
)

$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
$flutterDir = Join-Path $repoRoot "apps\flutter_client"
$jniOutDir = Join-Path $flutterDir "android\app\src\main\jniLibs\arm64-v8a"

if ([string]::IsNullOrWhiteSpace($NdkPath)) {
    $ndkRoot = Join-Path $env:LOCALAPPDATA "Android\Sdk\ndk"
    $latest = Get-ChildItem $ndkRoot -Directory -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending |
        Select-Object -First 1
    if (-not $latest) {
        throw "Android NDK not found under $ndkRoot. Pass -NdkPath explicitly."
    }
    $NdkPath = $latest.FullName
}

$toolchainBin = Join-Path $NdkPath "toolchains\llvm\prebuilt\windows-x86_64\bin"
$linkerCmd = Join-Path $toolchainBin "aarch64-linux-android$AndroidApiLevel-clang.cmd"
if (-not (Test-Path $linkerCmd)) {
    throw "Android NDK linker not found: $linkerCmd"
}

Write-Host "[1/3] Ensuring Rust target aarch64-linux-android is installed..."
rustup target add aarch64-linux-android

Write-Host "[2/3] Building crates/ffi_bridge for aarch64-linux-android ($BuildMode)..."
$env:CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER = $linkerCmd
$cargoArgs = @("build", "-p", "ffi_bridge", "--target", "aarch64-linux-android", "--locked")
if ($BuildMode -eq "release") {
    $cargoArgs += "--release"
}

Push-Location $repoRoot
try {
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
} finally {
    Pop-Location
}

$profileDir = if ($BuildMode -eq "release") { "release" } else { "debug" }
$soPath = Join-Path $repoRoot "target\aarch64-linux-android\$profileDir\libffi_bridge.so"
if (-not (Test-Path $soPath)) {
    throw "Expected native library missing: $soPath"
}

New-Item -ItemType Directory -Force -Path $jniOutDir | Out-Null
Copy-Item -Force $soPath (Join-Path $jniOutDir "libffi_bridge.so")
Write-Host "Bundled libffi_bridge.so -> $jniOutDir"

Write-Host "[3/3] Building Flutter Android arm64 APK ($BuildMode)..."
Push-Location $flutterDir
try {
    flutter pub get --enforce-lockfile
    if ($LASTEXITCODE -ne 0) { throw "flutter pub get failed" }
    flutter build apk "--$BuildMode" --target-platform android-arm64
    if ($LASTEXITCODE -ne 0) { throw "flutter build apk failed" }
} finally {
    Pop-Location
}

$apkPath = Join-Path $flutterDir "build\app\outputs\flutter-apk\app-$BuildMode.apk"
Write-Host "Android APK ready: $apkPath"
