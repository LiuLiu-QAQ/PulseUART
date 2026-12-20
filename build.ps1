[CmdletBinding()]
param(
    [switch]$Clean,
    [switch]$SkipTests
)

$ErrorActionPreference = 'Stop'
$root = [System.IO.Path]::GetFullPath((Split-Path -Parent $MyInvocation.MyCommand.Path))
Set-Location -LiteralPath $root

function Get-RequiredCommand {
    param([Parameter(Mandatory = $true)][string]$Name)

    $command = Get-Command $Name -ErrorAction SilentlyContinue
    if ($null -eq $command) {
        throw "Required tool '$Name' was not found on PATH."
    }
    return $command.Source
}

$cmake = Get-RequiredCommand 'cmake'
$ninja = Get-RequiredCommand 'ninja'
$gxx = Get-RequiredCommand 'g++'
$windres = Get-RequiredCommand 'windres'
$ctest = Get-RequiredCommand 'ctest'

$buildDirectory = Join-Path $root 'build'
if ($Clean -and (Test-Path -LiteralPath $buildDirectory)) {
    $resolvedBuild = [System.IO.Path]::GetFullPath($buildDirectory)
    $rootPrefix = $root.TrimEnd('\') + '\'
    if (-not $resolvedBuild.StartsWith($rootPrefix, [System.StringComparison]::OrdinalIgnoreCase)) {
        throw "Refusing to clean a directory outside the project: $resolvedBuild"
    }
    Remove-Item -LiteralPath $resolvedBuild -Recurse -Force
}

$configureArguments = @(
    '-S', $root,
    '-B', $buildDirectory,
    '-G', 'Ninja',
    '-DCMAKE_BUILD_TYPE=Release',
    "-DCMAKE_CXX_COMPILER=$gxx",
    "-DCMAKE_MAKE_PROGRAM=$ninja",
    "-DWINDRES_EXECUTABLE=$windres"
)
& $cmake @configureArguments
if ($LASTEXITCODE -ne 0) {
    throw "CMake configure failed with exit code $LASTEXITCODE."
}

& $cmake --build $buildDirectory
if ($LASTEXITCODE -ne 0) {
    throw "Build failed with exit code $LASTEXITCODE."
}

if (-not $SkipTests) {
    & $ctest --test-dir $buildDirectory --output-on-failure
    if ($LASTEXITCODE -ne 0) {
        throw "Tests failed with exit code $LASTEXITCODE."
    }
}

$distDirectory = Join-Path $root 'dist'
New-Item -ItemType Directory -Path $distDirectory -Force | Out-Null

$builtExecutable = Join-Path $buildDirectory 'SerialLogStudio.exe'
$distExecutable = Join-Path $distDirectory 'SerialLogStudio.exe'
Copy-Item -LiteralPath $builtExecutable -Destination $distExecutable -Force

$readme = Join-Path $root 'README.md'
if (Test-Path -LiteralPath $readme) {
    Copy-Item -LiteralPath $readme -Destination (Join-Path $distDirectory 'README.md') -Force
}

$hash = Get-FileHash -LiteralPath $distExecutable -Algorithm SHA256
$checksumLine = "{0} *SerialLogStudio.exe" -f $hash.Hash.ToLowerInvariant()
Set-Content -LiteralPath (Join-Path $distDirectory 'SHA256SUMS.txt') -Value $checksumLine -Encoding ASCII

$file = Get-Item -LiteralPath $distExecutable
Write-Host ''
Write-Host "Built:  $($file.FullName)"
Write-Host "Size:   $($file.Length) bytes"
Write-Host "SHA256: $($hash.Hash)"
