param(
    [Parameter(Mandatory = $true)]
    [string]$TargetDir
)

$ErrorActionPreference = "Stop"

function Assert-NoForbiddenDebugAssemblies([string]$Root) {
    $forbidden = @(
        "AvaloniaUI.DiagnosticsSupport.dll",
        "Avalonia.Diagnostics.dll",
        "DeveloperTools.dll"
    )
    $found = @(Get-ChildItem -Path $Root -Recurse -Include $forbidden -ErrorAction SilentlyContinue)
    if ($found.Count -gt 0) {
        $paths = ($found | ForEach-Object { $_.FullName }) -join ", "
        throw "NOTICE GATE FAILED: Debug-only diagnostics assembly present in Release output: $paths"
    }
}

function Assert-NoForeignRuntimeFolders([string]$Root) {
    $runtimesRoot = Join-Path $Root "runtimes"
    if (-not (Test-Path $runtimesRoot)) {
        return
    }

    $foreign = @(Get-ChildItem -Path $runtimesRoot -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -ne "win-x64" -and $_.Name -ne "win" })
    if ($foreign.Count -gt 0) {
        $names = ($foreign | ForEach-Object { $_.Name }) -join ", "
        throw "NOTICE GATE FAILED: Unapproved non-win-x64 runtime directories present: $names"
    }
}

function Assert-NoticeFileValid([string]$FilePath, [int]$MinBytes) {
    if (-not (Test-Path $FilePath)) {
        throw "NOTICE GATE FAILED: Required notice file missing: '$FilePath'."
    }
    $length = (Get-Item $FilePath).Length
    if ($length -lt $MinBytes) {
        throw "NOTICE GATE FAILED: Notice file '$FilePath' is incomplete ($length bytes < $MinBytes bytes)."
    }
}

function Assert-AgplLicensePresent([string]$Root) {
    $licensePath = Join-Path $Root "LICENSE"
    Assert-NoticeFileValid -FilePath $licensePath -MinBytes 30000
    $licenseText = [System.IO.File]::ReadAllText($licensePath)
    if (-not $licenseText.Contains("GNU AFFERO GENERAL PUBLIC LICENSE") -or -not $licenseText.Contains("Version 3, 19 November 2007")) {
        throw "NOTICE GATE FAILED: '$licensePath' does not contain verbatim GNU AGPLv3 text."
    }
}

function Assert-CoreNoticesPresent([string]$Root) {
    Assert-AgplLicensePresent -Root $Root
    Assert-NoticeFileValid -FilePath (Join-Path $Root "THIRD-PARTY-NOTICES.md") -MinBytes 2048
    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\THIRD-PARTY-NOTICES-SKIA-NODNG.txt") -MinBytes 10240
    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\skia-nodng-provenance.json") -MinBytes 128
    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\ANGLE-THIRD-PARTY-NOTICES.txt") -MinBytes 1024
    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\HARFBUZZSHARP-THIRD-PARTY-NOTICES.txt") -MinBytes 1024
    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\INTER-OFL-LICENSE.txt") -MinBytes 2048
    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\VIRTUAL-DISPLAY-DRIVER-LICENSE.txt") -MinBytes 512
}

function Assert-ConditionalNoticesPresent([string]$Root) {
    if (Test-Path (Join-Path $Root "Drivers\VDD")) {
        Assert-NoticeFileValid -FilePath (Join-Path $Root "Drivers\VDD\LICENSE.txt") -MinBytes 512
    }

    if (-not (Test-Path (Join-Path $Root "coreclr.dll"))) {
        return
    }

    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\DOTNET-RUNTIME-LICENSE.txt") -MinBytes 512
    Assert-NoticeFileValid -FilePath (Join-Path $Root "licenses\DOTNET-RUNTIME-THIRD-PARTY-NOTICES.txt") -MinBytes 10240
}

if (-not (Test-Path $TargetDir)) {
    throw "TargetDir '$TargetDir' does not exist."
}

$resolvedRoot = (Resolve-Path $TargetDir).Path
Assert-NoForbiddenDebugAssemblies -Root $resolvedRoot
Assert-NoForeignRuntimeFolders -Root $resolvedRoot
Assert-CoreNoticesPresent -Root $resolvedRoot
Assert-ConditionalNoticesPresent -Root $resolvedRoot

Write-Host "[ThirdPartyNotices] VERIFIED: All third-party notices present and Debug-only assemblies absent in '$resolvedRoot'." -ForegroundColor Green
