[CmdletBinding()]
param(
    [switch]$RebuildHost
)

$ErrorActionPreference = "Stop"

function Find-IsccExe {
    $bases = @($env:LOCALAPPDATA, ${env:ProgramFiles(x86)}, $env:ProgramFiles)
    $subPaths = @(
        "Programs\Inno Setup 6\ISCC.exe",
        "Inno Setup 6\ISCC.exe",
        "Inno Setup 6\ISCC.exe"
    )
    for ($i = 0; $i -lt $bases.Count; $i++) {
        if (-not [string]::IsNullOrWhiteSpace($bases[$i])) {
            $candidate = Join-Path $bases[$i] $subPaths[$i]
            if (Test-Path -LiteralPath $candidate) {
                return $candidate
            }
        }
    }
    $cmd = Get-Command "ISCC.exe" -ErrorAction SilentlyContinue
    if ($cmd) {
        return $cmd.Source
    }
    throw "Inno Setup 6 compiler (ISCC.exe) was not found. Install Inno Setup 6 first."
}

function Assert-ValidPe([string]$Path) {
    $peStream = [System.IO.File]::OpenRead($Path)
    try {
        $br = New-Object System.IO.BinaryReader($peStream)
        if ($br.ReadUInt16() -ne 0x5A4D) {
            throw "Binary lacks valid MZ DOS header: $Path"
        }
        $peStream.Seek(0x3C, [System.IO.SeekOrigin]::Begin) | Out-Null
        $peOffset = $br.ReadInt32()
        $peStream.Seek($peOffset, [System.IO.SeekOrigin]::Begin) | Out-Null
        if ($br.ReadUInt32() -ne 0x00004550) {
            throw "Binary lacks valid PE signature: $Path"
        }
    } finally {
        $peStream.Dispose()
    }
}

$scriptDir = $PSScriptRoot
$repoRoot = Split-Path -Parent (Split-Path -Parent $scriptDir)
$hostDir = Join-Path $repoRoot "host-rust"
$hostExe = Join-Path $hostDir "target\release\cmdlink.exe"
$issPath = Join-Path $scriptDir "cmdlink.iss"
$icoPath = Join-Path $scriptDir "cmdlink.ico"
$distDir = Join-Path $repoRoot "dist"

if ($RebuildHost) {
    Write-Host "Rebuilding static release binary (cmdlink.exe)..."
    Push-Location $hostDir
    try {
        Remove-Item Env:RUSTFLAGS -ErrorAction SilentlyContinue
        & cargo build --release
        if ($LASTEXITCODE -ne 0) {
            throw "cargo build --release failed with exit code $LASTEXITCODE"
        }
    } finally {
        Pop-Location
    }
}

if (-not (Test-Path -LiteralPath $hostExe)) {
    throw "Release binary not found at $hostExe. Run with -RebuildHost or build host-rust first."
}
if (-not (Test-Path -LiteralPath $icoPath)) {
    throw "Installer icon not found at $icoPath."
}
if (-not (Test-Path -LiteralPath $issPath)) {
    throw "Inno Setup script not found at $issPath."
}

$versionMatch = Select-String -LiteralPath $issPath -Pattern '^#define\s+MyAppVersion\s+"([^"]+)"' | Select-Object -First 1
if (-not $versionMatch) {
    throw "Could not parse MyAppVersion from $issPath"
}
$appVersion = $versionMatch.Matches[0].Groups[1].Value

if (-not (Test-Path -LiteralPath $distDir)) {
    New-Item -ItemType Directory -Path $distDir -Force | Out-Null
}

$iscc = Find-IsccExe
Write-Host "Using ISCC: $iscc"
Write-Host "Compiling: $issPath"
& $iscc $issPath
if ($LASTEXITCODE -ne 0) {
    throw "ISCC.exe failed with exit code $LASTEXITCODE"
}

$setupExe = Join-Path $distDir ("CmdLink-Setup-{0}.exe" -f $appVersion)
if (-not (Test-Path -LiteralPath $setupExe)) {
    throw "Expected compiled installer not found at $setupExe"
}
Assert-ValidPe $setupExe

$portableExe = Join-Path $distDir ("CmdLink-Portable-{0}-win-x64.exe" -f $appVersion)
Copy-Item -LiteralPath $hostExe -Destination $portableExe -Force
Assert-ValidPe $portableExe

$artifacts = @($setupExe, $portableExe)
$apkSrc = Join-Path $repoRoot "android-kotlin\app\build\outputs\apk\release\app-arm64-v8a-release.apk"
if (Test-Path -LiteralPath $apkSrc) {
    $apkDist = Join-Path $distDir ("CmdLink-{0}-arm64-v8a.apk" -f $appVersion)
    Copy-Item -LiteralPath $apkSrc -Destination $apkDist -Force
    $artifacts += $apkDist
}

$sumLines = foreach ($a in $artifacts) {
    $item = Get-Item -LiteralPath $a
    $h = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash.ToLowerInvariant()
    "{0}  {1}" -f $h, $item.Name
}
$sumsPath = Join-Path $distDir "SHA256SUMS.txt"
Set-Content -LiteralPath $sumsPath -Value $sumLines -Encoding ascii

Write-Host ""
Write-Host "Release artifacts built successfully:"
foreach ($a in $artifacts) {
    $item = Get-Item -LiteralPath $a
    $h = (Get-FileHash -LiteralPath $item.FullName -Algorithm SHA256).Hash
    Write-Host ("  {0} ({1} bytes) SHA256={2}" -f $item.Name, $item.Length, $h)
}
Write-Host ("  SHA256SUMS.txt -> {0}" -f $sumsPath)
