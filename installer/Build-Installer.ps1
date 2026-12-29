param(
    [string]$Version = "1.0.0",
    [bool]$SelfContained = $true,
    [switch]$SkipVddDownload,
    [string]$LocalSkiaBundleZip = ""
)

$ErrorActionPreference = "Stop"

$RepoRoot = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$StageAppDir = Join-Path $PSScriptRoot "stage\app"
$OutputDir = Join-Path $PSScriptRoot "output"
$DesktopProj = Join-Path $RepoRoot "LanScreenShare.Desktop\LanScreenShare.Desktop.csproj"
$WatchdogProj = Join-Path $RepoRoot "LanScreenShare.DisplayWatchdog\LanScreenShare.DisplayWatchdog.csproj"
$SecureHostProj = Join-Path $RepoRoot "LanScreenShare.SecureHost\LanScreenShare.SecureHost.csproj"
$IssScript = Join-Path $PSScriptRoot "LanScreenShare.iss"
$InstallNoDngSkiaScript = Join-Path $RepoRoot "scripts\Install-NoDngSkia.ps1"
$VerifyNoDngSkiaScript = Join-Path $RepoRoot "scripts\Verify-NoDngSkia.ps1"
$StageThirdPartyNoticesScript = Join-Path $RepoRoot "scripts\Stage-ThirdPartyNotices.ps1"
$VerifyThirdPartyNoticesScript = Join-Path $RepoRoot "scripts\Verify-ThirdPartyNotices.ps1"

$VddDriverUrl = "https://github.com/VirtualDrivers/Virtual-Display-Driver/releases/download/25.7.23/VirtualDisplayDriver-x86.Driver.Only.zip"
$VddDriverSha256 = "E24210692B442B39AF763536330CE78B423F19342B7A7792C26DE3944E418B3A"

function Find-InnoSetupCompiler {
    $candidates = @(
        (Get-Command "iscc.exe" -ErrorAction SilentlyContinue | Select-Object -ExpandProperty Source -ErrorAction SilentlyContinue),
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 6\ISCC.exe"),
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )
    foreach ($candidate in $candidates) {
        if (-not [string]::IsNullOrWhiteSpace($candidate) -and (Test-Path $candidate)) {
            return $candidate
        }
    }
    throw "No se encontró Inno Setup 6 (ISCC.exe). Instálalo con: winget install JRSoftware.InnoSetup"
}

function Assert-StagedExecutableExists([string]$ExeName) {
    if (-not (Test-Path (Join-Path $StageAppDir $ExeName))) {
        throw "Falta $ExeName en staging."
    }
}

function Stage-VirtualDisplayDriverPackage {
    if ($SkipVddDownload) {
        Write-Host "[3/4] Omitiendo descarga offline de Drivers\VDD (-SkipVddDownload)." -ForegroundColor Yellow
        return
    }

    Write-Host "[3/4] Descargando paquete firmado Virtual-Display-Driver (MIT) en carpeta temporal..." -ForegroundColor Cyan
    $tempCache = Join-Path $env:TEMP ("LanScreenShare-BuildCache-" + [Guid]::NewGuid().ToString("N"))
    New-Item -ItemType Directory -Path $tempCache -Force | Out-Null
    try {
        $zipPath = Join-Path $tempCache "vdd-driver-only.zip"
        Invoke-WebRequest -Uri $VddDriverUrl -OutFile $zipPath -UseBasicParsing
        $actualHash = (Get-FileHash -Path $zipPath -Algorithm SHA256).Hash
        if ($actualHash -ne $VddDriverSha256) {
            throw "Hash SHA-256 inválido para Virtual-Display-Driver ($actualHash)."
        }

        $extractPath = Join-Path $tempCache "extracted"
        Expand-Archive -Path $zipPath -DestinationPath $extractPath -Force
        $targetDriversDir = Join-Path $StageAppDir "Drivers\VDD"
        New-Item -ItemType Directory -Path $targetDriversDir -Force | Out-Null
        Copy-Item -Path (Join-Path $extractPath "VirtualDisplayDriver\*") -Destination $targetDriversDir -Force
    } finally {
        Remove-Item -Path $tempCache -Recurse -Force -ErrorAction SilentlyContinue
    }
}

function Reset-StagingDirectories {
    Write-Host "[1/4] Limpiando staging anterior..." -ForegroundColor Cyan
    $stageRoot = Join-Path $PSScriptRoot "stage"
    if (Test-Path $stageRoot) {
        Remove-Item $stageRoot -Recurse -Force
    }
    New-Item -ItemType Directory -Path $StageAppDir -Force | Out-Null
    New-Item -ItemType Directory -Path $OutputDir -Force | Out-Null
}

function Publish-WinX64Target([string]$ProjectPath, [string]$SelfContainedArg, [string[]]$ExtraArgs, [string]$FailureLabel) {
    $publishArgs = @(
        "publish",
        $ProjectPath,
        "--configuration", "Release",
        "--runtime", "win-x64",
        "--self-contained", $SelfContainedArg
    ) + $ExtraArgs + @("--output", $StageAppDir)

    & dotnet @publishArgs
    if ($LASTEXITCODE -ne 0) {
        throw "Falló publicación de $FailureLabel."
    }
}

function Publish-StagedExecutables {
    Write-Host "[2/4] Publicando LanScreenShare.Desktop (uiAccess=true), Watchdog y SecureHost (self-contained)..." -ForegroundColor Cyan
    $selfContainedArg = if ($SelfContained) { "true" } else { "false" }

    Publish-WinX64Target -ProjectPath $DesktopProj -SelfContainedArg $selfContainedArg -ExtraArgs @("-p:UsePackagedUiAccessManifest=true") -FailureLabel "LanScreenShare.Desktop"
    Publish-WinX64Target -ProjectPath $WatchdogProj -SelfContainedArg $selfContainedArg -ExtraArgs @() -FailureLabel "LanScreenShare.DisplayWatchdog"
    Publish-WinX64Target -ProjectPath $SecureHostProj -SelfContainedArg $selfContainedArg -ExtraArgs @() -FailureLabel "LanScreenShare.SecureHost"

    Assert-StagedExecutableExists "LanScreenShare.Desktop.exe"
    Assert-StagedExecutableExists "LanScreenShare.DisplayWatchdog.exe"
    Assert-StagedExecutableExists "LanScreenShare.SecureHost.exe"
}

function Install-VerifiedNoDngSkia {
    Write-Host "[3.5/4] Sustituyendo y verificando libSkiaSharp.dll libre de DNG..." -ForegroundColor Cyan
    & $InstallNoDngSkiaScript -TargetDir $StageAppDir -LocalBundleZip $LocalSkiaBundleZip
    if ($LASTEXITCODE -ne 0) {
        throw "Falló inyección de libSkiaSharp.dll sin DNG."
    }
    & $VerifyNoDngSkiaScript -TargetDir $StageAppDir
    if ($LASTEXITCODE -ne 0) {
        throw "Falló verificación fail-closed de libSkiaSharp.dll sin DNG."
    }
}

function Stage-VerifiedThirdPartyNotices {
    Write-Host "[3.7/4] Empaquetando y verificando avisos de terceros (THIRD-PARTY-NOTICES)..." -ForegroundColor Cyan
    & $StageThirdPartyNoticesScript -TargetDir $StageAppDir
    if ($LASTEXITCODE -ne 0) {
        throw "Falló copiado de avisos de terceros en staging."
    }
    & $VerifyThirdPartyNoticesScript -TargetDir $StageAppDir
    if ($LASTEXITCODE -ne 0) {
        throw "Falló verificación fail-closed de avisos de terceros."
    }
}

function Compile-InnoSetupPackage {
    Write-Host "[4/4] Compilando instalador con Inno Setup..." -ForegroundColor Cyan
    $iscc = Find-InnoSetupCompiler
    & $iscc "/DMyAppVersion=$Version" "/DPublishDir=$StageAppDir" "/DOutputDir=$OutputDir" $IssScript
    if ($LASTEXITCODE -ne 0) {
        throw "Falló compilación de Inno Setup."
    }

    $setupExe = Join-Path $OutputDir "LanScreenShare-Setup.exe"
    Write-Host "`nInstalador generado exitosamente: $setupExe" -ForegroundColor Green
}

function Invoke-InstallerBuild {
    Reset-StagingDirectories
    Publish-StagedExecutables
    Stage-VirtualDisplayDriverPackage
    Install-VerifiedNoDngSkia
    Stage-VerifiedThirdPartyNotices
    Compile-InnoSetupPackage
}

Invoke-InstallerBuild
