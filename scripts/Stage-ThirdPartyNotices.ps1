param(
    [Parameter(Mandatory = $true)]
    [string]$TargetDir
)

$ErrorActionPreference = "Stop"

function Remove-ForeignRuntimeDirectories([string]$Root) {
    $runtimesRoot = Join-Path $Root "runtimes"
    if (-not (Test-Path $runtimesRoot)) {
        return
    }

    Get-ChildItem -Path $runtimesRoot -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -ne "win-x64" -and $_.Name -ne "win" } |
        Remove-Item -Recurse -Force
}

function Get-RuntimePackCandidateRoots {
    $dotnetDir = Split-Path (Get-Command "dotnet").Source -Parent
    $roots = @(
        (Join-Path $HOME ".nuget\packages\microsoft.netcore.app.runtime.win-x64"),
        (Join-Path $dotnetDir "packs\Microsoft.NETCore.App.Runtime.win-x64")
    )
    if (-not [string]::IsNullOrWhiteSpace($env:NUGET_PACKAGES)) {
        $roots = @((Join-Path $env:NUGET_PACKAGES "microsoft.netcore.app.runtime.win-x64")) + $roots
    }
    return $roots
}

function Find-PackDirWithNotices([string]$PackRoot) {
    if (-not (Test-Path $PackRoot)) {
        return $null
    }

    $versions = Get-ChildItem -Path $PackRoot -Directory -Filter "9.0.*" -ErrorAction SilentlyContinue |
        Sort-Object Name -Descending
    foreach ($dir in $versions) {
        $hasLic = Test-Path (Join-Path $dir.FullName "LICENSE.TXT")
        $hasNotices = Test-Path (Join-Path $dir.FullName "THIRD-PARTY-NOTICES.TXT")
        if ($hasLic -and $hasNotices) {
            return $dir.FullName
        }
    }
    return $null
}

function Resolve-DotNetRuntimeNoticeDir {
    foreach ($packRoot in (Get-RuntimePackCandidateRoots)) {
        $found = Find-PackDirWithNotices -PackRoot $packRoot
        if ($null -ne $found) {
            return $found
        }
    }
    throw "Could not locate Microsoft.NETCore.App.Runtime.win-x64 9.0.* LICENSE.TXT and THIRD-PARTY-NOTICES.TXT."
}

function Copy-StaticRepositoryNotices([string]$RepoRoot, [string]$ResolvedTarget) {
    Copy-Item -Force (Join-Path $RepoRoot "LICENSE") (Join-Path $ResolvedTarget "LICENSE")
    Copy-Item -Force (Join-Path $RepoRoot "THIRD-PARTY-NOTICES.md") (Join-Path $ResolvedTarget "THIRD-PARTY-NOTICES.md")

    $sourceLicensesDir = Join-Path $RepoRoot "licenses"
    $targetLicensesDir = Join-Path $ResolvedTarget "licenses"
    New-Item -ItemType Directory -Force -Path $targetLicensesDir | Out-Null

    $staticFiles = @(
        "ANGLE-THIRD-PARTY-NOTICES.txt",
        "HARFBUZZSHARP-THIRD-PARTY-NOTICES.txt",
        "INTER-OFL-LICENSE.txt",
        "VIRTUAL-DISPLAY-DRIVER-LICENSE.txt"
    )
    foreach ($fileName in $staticFiles) {
        Copy-Item -Force (Join-Path $sourceLicensesDir $fileName) (Join-Path $targetLicensesDir $fileName)
    }
}

function Copy-ConditionalBundleNotices([string]$RepoRoot, [string]$ResolvedTarget) {
    $vddDir = Join-Path $ResolvedTarget "Drivers\VDD"
    if (Test-Path $vddDir) {
        Copy-Item -Force (Join-Path $RepoRoot "licenses\VIRTUAL-DISPLAY-DRIVER-LICENSE.txt") (Join-Path $vddDir "LICENSE.txt")
    }

    if (-not (Test-Path (Join-Path $ResolvedTarget "coreclr.dll"))) {
        return
    }

    $runtimePackDir = Resolve-DotNetRuntimeNoticeDir
    $targetLicensesDir = Join-Path $ResolvedTarget "licenses"
    Copy-Item -Force (Join-Path $runtimePackDir "LICENSE.TXT") (Join-Path $targetLicensesDir "DOTNET-RUNTIME-LICENSE.txt")
    Copy-Item -Force (Join-Path $runtimePackDir "THIRD-PARTY-NOTICES.TXT") (Join-Path $targetLicensesDir "DOTNET-RUNTIME-THIRD-PARTY-NOTICES.txt")
}

if (-not (Test-Path $TargetDir)) {
    throw "TargetDir '$TargetDir' does not exist."
}

$repoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$resolvedTarget = (Resolve-Path $TargetDir).Path

Remove-ForeignRuntimeDirectories -Root $resolvedTarget
Copy-StaticRepositoryNotices -RepoRoot $repoRoot -ResolvedTarget $resolvedTarget
Copy-ConditionalBundleNotices -RepoRoot $repoRoot -ResolvedTarget $resolvedTarget

Write-Host "[ThirdPartyNotices] Staged THIRD-PARTY-NOTICES.md and component licenses into '$resolvedTarget'." -ForegroundColor Green
