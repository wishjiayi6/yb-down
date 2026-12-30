[CmdletBinding()]
param()

Set-StrictMode -Version Latest
$ErrorActionPreference = "Stop"
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12

$RootDir = (Resolve-Path (Join-Path $PSScriptRoot "..")).Path
$WinDir = Join-Path $RootDir "tools\windows"
$YtDlpStableDir = Join-Path $WinDir "yt-dlp\stable"
$YtDlpNightlyDir = Join-Path $WinDir "yt-dlp\nightly"
$DenoDir = Join-Path $WinDir "deno"
$BgutilServerDir = Join-Path $RootDir "tools\bgutil-ytdlp-pot-provider\server"

New-Item -ItemType Directory -Force -Path $YtDlpStableDir, $YtDlpNightlyDir, $DenoDir | Out-Null

function Invoke-DownloadFile {
    param(
        [Parameter(Mandatory = $true)][string]$Url,
        [Parameter(Mandatory = $true)][string]$OutFile
    )

    $curlCmd = Get-Command "curl.exe" -ErrorAction SilentlyContinue
    if ($curlCmd) {
        & $curlCmd.Source -fL --retry 3 --retry-delay 2 --retry-all-errors $Url -o $OutFile
        if ($LASTEXITCODE -ne 0) {
            throw "curl.exe failed with exit code $LASTEXITCODE when downloading $Url"
        }
        return
    }

    $maxAttempts = 3
    for ($attempt = 1; $attempt -le $maxAttempts; $attempt++) {
        try {
            $ProgressPreference = "SilentlyContinue"
            Invoke-WebRequest -Uri $Url -OutFile $OutFile -UseBasicParsing
            return
        } catch {
            if ($attempt -eq $maxAttempts) {
                throw
            }
            Start-Sleep -Seconds 2
        }
    }
}

$TmpDir = Join-Path ([System.IO.Path]::GetTempPath()) ("yb-down-win-tools-" + [Guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $TmpDir | Out-Null

try {
    Write-Host "==> [1/4] Checking Windows yt-dlp.exe (stable & nightly)..."
    $StableExe = Join-Path $YtDlpStableDir "yt-dlp.exe"
    if (-not (Test-Path -LiteralPath $StableExe)) {
        Invoke-DownloadFile `
            -Url "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp.exe" `
            -OutFile $StableExe
    } else {
        Write-Host "    Using existing $StableExe"
    }

    $NightlyExe = Join-Path $YtDlpNightlyDir "yt-dlp.exe"
    if (-not (Test-Path -LiteralPath $NightlyExe)) {
        Invoke-DownloadFile `
            -Url "https://github.com/yt-dlp/yt-dlp-nightly-builds/releases/latest/download/yt-dlp.exe" `
            -OutFile $NightlyExe
    } else {
        Write-Host "    Using existing $NightlyExe"
    }

    Write-Host "==> [2/4] Checking Deno (Windows x64)..."
    $DenoExe = Join-Path $DenoDir "deno.exe"
    if (-not (Test-Path -LiteralPath $DenoExe)) {
        $DenoZip = Join-Path $TmpDir "deno-x86_64-pc-windows-msvc.zip"
        $DenoUnpack = Join-Path $TmpDir "deno-unpack"
        Invoke-DownloadFile `
            -Url "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-pc-windows-msvc.zip" `
            -OutFile $DenoZip
        Expand-Archive -LiteralPath $DenoZip -DestinationPath $DenoUnpack -Force
        $FoundDeno = Get-ChildItem -LiteralPath $DenoUnpack -Recurse -Filter "deno.exe" | Select-Object -First 1
        if (-not $FoundDeno) {
            throw "deno.exe not found inside $DenoZip"
        }
        Copy-Item -LiteralPath $FoundDeno.FullName -Destination $DenoExe -Force
    } else {
        Write-Host "    Using existing $DenoExe"
    }

    Write-Host "==> [3/4] Checking ffmpeg.exe & ffprobe.exe (Windows x64)..."
    $FfmpegExe = Join-Path $WinDir "ffmpeg.exe"
    $FfprobeExe = Join-Path $WinDir "ffprobe.exe"
    if ((Test-Path -LiteralPath $FfmpegExe) -and (Test-Path -LiteralPath $FfprobeExe)) {
        Write-Host "    Using existing ffmpeg.exe & ffprobe.exe in $WinDir"
    } else {
        $FfmpegZip = Join-Path $TmpDir "ffmpeg-win64.zip"
        $FfmpegUnpack = Join-Path $TmpDir "ffmpeg-unpack"
        $Downloaded = $false

        try {
            $ManifestUrl = "https://updates.ybxzonline.top/releases/ffmpeg/latest.json"
            Write-Host "    Fetching trimmed FFmpeg manifest from $ManifestUrl..."
            $ProgressPreference = "SilentlyContinue"
            $Manifest = Invoke-RestMethod -Uri $ManifestUrl -TimeoutSec 20
            $AssetUrl = $Manifest.assets."windows-x64"
            if ($AssetUrl) {
                Write-Host "    Downloading trimmed FFmpeg from $AssetUrl..."
                Invoke-DownloadFile -Url $AssetUrl -OutFile $FfmpegZip
                $Downloaded = $true
            }
        } catch {
            Write-Warning "Failed to download trimmed FFmpeg from updates.ybxzonline.top: $($_.Exception.Message)"
        }

        if (-not $Downloaded) {
            $FallbackUrl = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip"
            Write-Host "    Falling back to $FallbackUrl..."
            Invoke-DownloadFile -Url $FallbackUrl -OutFile $FfmpegZip
        }

        Expand-Archive -LiteralPath $FfmpegZip -DestinationPath $FfmpegUnpack -Force
        $FoundFfmpeg = Get-ChildItem -LiteralPath $FfmpegUnpack -Recurse -Filter "ffmpeg.exe" | Select-Object -First 1
        $FoundFfprobe = Get-ChildItem -LiteralPath $FfmpegUnpack -Recurse -Filter "ffprobe.exe" | Select-Object -First 1
        if (-not $FoundFfmpeg -or -not $FoundFfprobe) {
            throw "ffmpeg.exe or ffprobe.exe not found inside $FfmpegZip"
        }
        Copy-Item -LiteralPath $FoundFfmpeg.FullName -Destination $FfmpegExe -Force
        Copy-Item -LiteralPath $FoundFfprobe.FullName -Destination $FfprobeExe -Force
    }

    Write-Host "==> [4/4] Installing bgutil-ytdlp-pot-provider node_modules (Windows x64)..."
    Push-Location $BgutilServerDir
    try {
        $npmCmd = Get-Command "npm.cmd" -ErrorAction SilentlyContinue
        if (-not $npmCmd) {
            $npmCmd = Get-Command "npm" -ErrorAction Stop
        }

        if (Test-Path -LiteralPath (Join-Path $BgutilServerDir "package-lock.json")) {
            & $npmCmd.Source ci --omit=dev
            if ($LASTEXITCODE -ne 0) {
                Write-Warning "npm ci failed (exit code $LASTEXITCODE), falling back to npm install --omit=dev..."
                & $npmCmd.Source install --omit=dev
                if ($LASTEXITCODE -ne 0) {
                    throw "npm install --omit=dev failed with exit code $LASTEXITCODE"
                }
            }
        } else {
            & $npmCmd.Source install --omit=dev
            if ($LASTEXITCODE -ne 0) {
                throw "npm install --omit=dev failed with exit code $LASTEXITCODE"
            }
        }
    } finally {
        Pop-Location
    }

    Write-Host "==> Done! Prepared Windows (x64) tools in $WinDir"
} finally {
    if (Test-Path -LiteralPath $TmpDir) {
        Remove-Item -LiteralPath $TmpDir -Recurse -Force -ErrorAction SilentlyContinue
    }
}
