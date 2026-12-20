[CmdletBinding()]
param(
    [switch]$SkipTests
)

$ErrorActionPreference = 'Stop'
$projectDir = [System.IO.Path]::GetFullPath((Split-Path -Parent $MyInvocation.MyCommand.Path))
$repoDir = [System.IO.Path]::GetFullPath((Join-Path $projectDir '..'))
$toolchain = 'stable-x86_64-pc-windows-msvc'

$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
if (-not (Test-Path -LiteralPath $vswhere)) {
    throw 'Visual Studio Build Tools were not found. Install Desktop development with C++ first.'
}
$vsPath = & $vswhere -latest -products * -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
if (-not $vsPath) {
    throw 'MSVC C++ build tools were not found.'
}
$vcvars = Join-Path $vsPath 'VC\Auxiliary\Build\vcvars64.bat'
if (-not (Test-Path -LiteralPath $vcvars)) {
    throw "vcvars64.bat was not found at $vcvars"
}

function Invoke-VsCommand {
    param([Parameter(Mandatory = $true)][string]$Command)
    $line = "call `"$vcvars`" >nul && $Command"
    & cmd.exe /d /s /c $line
    if ($LASTEXITCODE -ne 0) {
        throw "Command failed with exit code ${LASTEXITCODE}: $Command"
    }
}

Push-Location -LiteralPath $projectDir
try {
    Invoke-VsCommand "cargo +$toolchain build --release --locked"
    if (-not $SkipTests) {
        Invoke-VsCommand "cargo +$toolchain test --locked"
    }
} finally {
    Pop-Location
}

$builtExe = Join-Path $projectDir "target\x86_64-pc-windows-msvc\release\pulse-uart.exe"
if (-not (Test-Path -LiteralPath $builtExe)) {
    throw "Release executable not found: $builtExe"
}

$distDir = Join-Path $repoDir 'dist'
New-Item -ItemType Directory -Path $distDir -Force | Out-Null
$distExe = Join-Path $distDir 'PulseUART.exe'
Copy-Item -LiteralPath $builtExe -Destination $distExe -Force

$readme = Join-Path $repoDir 'README.md'
if (Test-Path -LiteralPath $readme) {
    Copy-Item -LiteralPath $readme -Destination (Join-Path $distDir 'README.md') -Force
}
foreach ($noticeFile in @('LICENSE', 'THIRD-PARTY-NOTICES.md')) {
    $srcNotice = Join-Path $repoDir $noticeFile
    if (Test-Path -LiteralPath $srcNotice) {
        Copy-Item -LiteralPath $srcNotice -Destination (Join-Path $distDir $noticeFile) -Force
    }
}

$hash = Get-FileHash -LiteralPath $distExe -Algorithm SHA256
Set-Content -LiteralPath (Join-Path $distDir 'SHA256SUMS.txt') -Value ("{0} *PulseUART.exe" -f $hash.Hash.ToLowerInvariant()) -Encoding ASCII

$file = Get-Item -LiteralPath $distExe
Write-Host ''
Write-Host "Built:  $($file.FullName)"
Write-Host "Size:   $($file.Length) bytes"
Write-Host "SHA256: $($hash.Hash)"
