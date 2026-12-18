[CmdletBinding()]
param(
    [string]$Target = 'x86_64-pc-windows-msvc',
    [switch]$SkipInstaller,
    [switch]$SkipTests
)

$ErrorActionPreference = 'Stop'
$RepoRoot = Split-Path -Parent $MyInvocation.MyCommand.Path
Set-Location $RepoRoot

if ($env:OS -ne 'Windows_NT') {
    throw 'Этот скрипт нужно запускать в Windows 10/11 PowerShell.'
}
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Rust/Cargo не найдены. Установи stable toolchain с https://rustup.rs/.'
}
if (-not (Get-Command rustup -ErrorAction SilentlyContinue)) {
    throw 'Не найден rustup. Установи полный Rust toolchain с https://rustup.rs/.'
}

$CargoToml = Get-Content (Join-Path $RepoRoot 'Cargo.toml') -Raw
$VersionMatch = [regex]::Match($CargoToml, '(?m)^version\s*=\s*"([^"]+)"')
if (-not $VersionMatch.Success) {
    throw 'Не удалось определить версию Sonora из Cargo.toml.'
}
$Version = $VersionMatch.Groups[1].Value

Write-Host "Sonora $Version / target $Target" -ForegroundColor Cyan
rustup target add $Target

if (-not $SkipTests) {
    cargo test --release --target $Target
    if ($LASTEXITCODE -ne 0) { throw 'cargo test завершился с ошибкой.' }
}

cargo build --release --target $Target
if ($LASTEXITCODE -ne 0) { throw 'cargo build завершился с ошибкой.' }

$ExePath = Join-Path $RepoRoot "target\$Target\release\sonora.exe"
if (-not (Test-Path $ExePath)) {
    throw "После сборки не найден файл: $ExePath"
}

$DistDir = Join-Path $RepoRoot 'dist'
$StageDir = Join-Path $DistDir 'Sonora'
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
Get-ChildItem -LiteralPath $StageDir -Force | Remove-Item -Recurse -Force

Copy-Item $ExePath (Join-Path $StageDir 'Sonora.exe')
Copy-Item (Join-Path $RepoRoot '.env.example') (Join-Path $StageDir '.env.example')
Copy-Item (Join-Path $RepoRoot 'README.md') (Join-Path $StageDir 'README.md')
Copy-Item (Join-Path $RepoRoot 'LICENSE') (Join-Path $StageDir 'LICENSE.txt')
Copy-Item (Join-Path $RepoRoot 'configure-integrations.ps1') (Join-Path $StageDir 'Configure-Integrations.ps1')
Copy-Item (Join-Path $RepoRoot 'assets\sonora.ico') (Join-Path $StageDir 'Sonora.ico')

$PortableZip = Join-Path $DistDir "Sonora-$Version-portable-x64.zip"
if (Test-Path $PortableZip) { Remove-Item $PortableZip -Force }
Compress-Archive -Path (Join-Path $StageDir '*') -DestinationPath $PortableZip -CompressionLevel Optimal

if (-not $SkipInstaller) {
    $Compiler = Get-Command ISCC.exe -ErrorAction SilentlyContinue
    $InnoCandidates = @(
        $(if (${env:ProgramFiles(x86)}) { Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe' }),
        $(if ($env:ProgramFiles) { Join-Path $env:ProgramFiles 'Inno Setup 6\ISCC.exe' })
    ) | Where-Object { $_ -and (Test-Path $_) }

    if ($Compiler) {
        $IsccPath = $Compiler.Source
    } elseif ($InnoCandidates.Count -gt 0) {
        $IsccPath = $InnoCandidates[0]
    } else {
        throw 'Inno Setup 6 не найден. Установи его (например, choco install innosetup -y) или запусти скрипт с -SkipInstaller.'
    }

    & $IsccPath "/DAppVersion=$Version" (Join-Path $RepoRoot 'installer\sonora.iss')
    if ($LASTEXITCODE -ne 0) { throw 'Inno Setup завершился с ошибкой.' }
}

$HashFile = Join-Path $DistDir 'SHA256SUMS.txt'
$FilesToHash = @($PortableZip)
if (-not $SkipInstaller) {
    $FilesToHash += Join-Path $DistDir "Sonora-Setup-$Version-x64.exe"
}
$HashLines = foreach ($File in $FilesToHash) {
    if (Test-Path $File) {
        $Hash = Get-FileHash -Algorithm SHA256 -LiteralPath $File
        "{0}  {1}" -f $Hash.Hash.ToLowerInvariant(), (Split-Path $File -Leaf)
    }
}
Set-Content -LiteralPath $HashFile -Value $HashLines -Encoding ASCII

Write-Host ''
Write-Host 'Сборка завершена:' -ForegroundColor Green
Get-ChildItem -LiteralPath $DistDir -File | Select-Object Name, Length | Format-Table -AutoSize
