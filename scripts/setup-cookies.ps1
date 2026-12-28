<#
.SYNOPSIS
    Installs an exported Netscape cookies.txt file into youtube-client's config.json
    and verifies YouTube stream playback with yt-dlp.

.DESCRIPTION
    Looks for an exported cookies.txt file (e.g. www.youtube.com_cookies.txt from
    "Get cookies.txt LOCALLY") in the provided -CookiesPath or in the user's Downloads
    folder, copies it to %APPDATA%\youtube-client\cookies.txt, updates config.json,
    and runs a quick yt-dlp --simulate check.
#>
param(
    [string]$CookiesPath = ""
)

$ErrorActionPreference = "Stop"

$appDataDir = Join-Path $env:APPDATA "youtube-client"
$destCookies = Join-Path $appDataDir "cookies.txt"
$configPath = Join-Path $appDataDir "config.json"

if (-not (Test-Path $appDataDir)) {
    New-Item -ItemType Directory -Path $appDataDir -Force | Out-Null
}

# 1. Locate exported cookies.txt
if ([string]::IsNullOrWhiteSpace($CookiesPath)) {
    $downloads = Join-Path $env:USERPROFILE "Downloads"
    $candidate = Get-ChildItem -Path $downloads -Filter "*cookie*.txt" -File -ErrorAction SilentlyContinue |
        Sort-Object LastWriteTime -Descending |
        Select-Object -First 1
    if ($candidate) {
        $CookiesPath = $candidate.FullName
    }
}

if ([string]::IsNullOrWhiteSpace($CookiesPath) -or -not (Test-Path $CookiesPath)) {
    Write-Host "No exported cookies.txt file found in Downloads." -ForegroundColor Yellow
    Write-Host ""
    Write-Host "Quick steps (30 seconds):" -ForegroundColor Cyan
    Write-Host "  1. Install 'Get cookies.txt LOCALLY' in Chrome/Edge/Brave."
    Write-Host "  2. Open https://www.youtube.com while signed in and click Export."
    Write-Host "  3. Save the file to your Downloads folder and re-run this script:"
    Write-Host "     .\scripts\setup-cookies.ps1" -ForegroundColor Green
    exit 1
}

# 2. Copy into %APPDATA%\youtube-client\cookies.txt
Copy-Item -Path $CookiesPath -Destination $destCookies -Force
Write-Host "Copied cookies file to: $destCookies" -ForegroundColor Green

# 3. Update %APPDATA%\youtube-client\config.json
if (Test-Path $configPath) {
    $cfg = Get-Content -Path $configPath -Raw | ConvertFrom-Json
} else {
    $cfg = [PSCustomObject]@{}
}

$cfg | Add-Member -NotePropertyName "cookies_file" -NotePropertyValue $destCookies -Force
$cfg | Add-Member -NotePropertyName "cookies_from_browser" -NotePropertyValue $null -Force

$cfg | ConvertTo-Json -Depth 10 | Set-Content -Path $configPath -Encoding UTF8
Write-Host "Updated $configPath with cookies_file." -ForegroundColor Green

# 4. Verify with yt-dlp --simulate
Write-Host "Verifying YouTube stream access with yt-dlp..." -ForegroundColor Cyan
& yt-dlp --cookies $destCookies --simulate --get-title "https://www.youtube.com/watch?v=dQw4w9WgXcQ"
if ($LASTEXITCODE -eq 0) {
    Write-Host "Success! MPV and youtube-gui are now authenticated with your cookies.txt." -ForegroundColor Green
} else {
    Write-Host "yt-dlp verification failed (exit $LASTEXITCODE). Make sure you were signed into youtube.com when exporting." -ForegroundColor Red
    exit $LASTEXITCODE
}
