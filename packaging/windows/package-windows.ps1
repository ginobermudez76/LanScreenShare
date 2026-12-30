<#
.SYNOPSIS
    Stages a release Windows package for the Rust + Flutter LanScreenShare client
    including AGPL-3.0-only LICENSE and THIRD-PARTY-NOTICES.md.
#>
[CmdletBinding()]
param(
    [string]$OutputDir = "dist/windows"
)

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..\..")).Path
Push-Location $repoRoot
try {
    cargo build --release -p ffi_bridge --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build failed" }

    $stageDir = Join-Path $repoRoot $OutputDir
    New-Item -ItemType Directory -Force -Path $stageDir | Out-Null

    Copy-Item -Force (Join-Path $repoRoot "target\release\ffi_bridge.dll") $stageDir
    Copy-Item -Force (Join-Path $repoRoot "LICENSE") $stageDir
    Copy-Item -Force (Join-Path $repoRoot "THIRD-PARTY-NOTICES.md") $stageDir

    Write-Host "Windows Rust+FFI artifacts staged in $stageDir"
}
finally {
    Pop-Location
}
