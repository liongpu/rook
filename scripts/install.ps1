# One-line installer for Rook on Windows (x86_64) with SHA-256 verification.
# Usage: irm https://raw.githubusercontent.com/liongpu/rook/main/scripts/install.ps1 | iex
$ErrorActionPreference = "Stop"

$Version = if ($env:ROOK_VERSION) { $env:ROOK_VERSION } else { "1.0.0" }
$InstallDir = if ($env:ROOK_INSTALL_DIR) { $env:ROOK_INSTALL_DIR } else { Join-Path $env:LOCALAPPDATA "Rook\bin" }
$Asset = "rook-$Version-windows-x86_64.zip"
$BaseUrl = "https://github.com/liongpu/rook/releases/download/v$Version"

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("rook-install-" + [System.Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    Write-Host "Downloading Rook v$Version ($Asset)..."
    $ArchivePath = Join-Path $TmpDir $Asset
    $SumsPath = Join-Path $TmpDir "SHA256SUMS.txt"
    Invoke-WebRequest -UseBasicParsing -Uri "$BaseUrl/$Asset" -OutFile $ArchivePath
    Invoke-WebRequest -UseBasicParsing -Uri "$BaseUrl/SHA256SUMS.txt" -OutFile $SumsPath

    $ExpectedLine = Select-String -Path $SumsPath -Pattern ([regex]::Escape($Asset)) | Select-Object -First 1
    if (-not $ExpectedLine) { throw "Checksum entry not found for $Asset" }
    $Expected = ($ExpectedLine.Line.Trim() -split '\s+')[0].ToLower()
    $Actual = (Get-FileHash -Path $ArchivePath -Algorithm SHA256).Hash.ToLower()
    if ($Expected -ne $Actual) { throw "SHA-256 verification failed for $Asset" }
    Write-Host "SHA-256 verified: $Actual"

    $ExtractDir = Join-Path $TmpDir "extract"
    Expand-Archive -Path $ArchivePath -DestinationPath $ExtractDir -Force
    $InnerDir = Get-ChildItem -Path $ExtractDir -Directory | Select-Object -First 1
    New-Item -ItemType Directory -Force -Path $InstallDir | Out-Null
    Copy-Item (Join-Path $InnerDir.FullName "rook.exe"), (Join-Path $InnerDir.FullName "rook-worker.exe") -Destination $InstallDir -Force

    Write-Host "Installed rook.exe and rook-worker.exe to $InstallDir"
    Write-Host "Verifying Windows AppContainer + Job Object sandbox..."
    & (Join-Path $InstallDir "rook.exe") sandbox-check | Out-Null
    if ($LASTEXITCODE -ne 0) { throw "rook.exe sandbox-check failed" }
    Write-Host "OK: rook.exe sandbox-check passed!"

    $UserPath = [Environment]::GetEnvironmentVariable("Path", "User")
    if ($UserPath -notlike "*$InstallDir*") {
        [Environment]::SetEnvironmentVariable("Path", "$UserPath;$InstallDir", "User")
        Write-Host "Added $InstallDir to your User PATH. Restart your terminal to use 'rook'."
    }
} finally {
    Remove-Item -Recurse -Force -ErrorAction SilentlyContinue $TmpDir
}
