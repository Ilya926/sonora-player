$ErrorActionPreference = 'Stop'
$AppDirectory = Split-Path -Parent $MyInvocation.MyCommand.Path
$EnvFile = Join-Path $AppDirectory '.env'

Write-Host ''
Write-Host 'Sonora — настройка интеграций' -ForegroundColor Cyan
Write-Host 'Оставь поле пустым, если не хочешь настраивать соответствующую интеграцию.'
Write-Host ''

if (Test-Path $EnvFile) {
    $overwrite = Read-Host 'Файл .env уже существует. Перезаписать? (y/N)'
    if ($overwrite -notmatch '^(y|yes|д|да)$') {
        Write-Host 'Настройки оставлены без изменений.'
        exit 0
    }
}

$clientId = Read-Host 'SoundCloud Client ID'
$secretSecure = Read-Host 'SoundCloud Client Secret' -AsSecureString
$discordId = Read-Host 'Discord Application ID'

$secret = ''
$secretPointer = [IntPtr]::Zero
try {
    if ($secretSecure.Length -gt 0) {
        $secretPointer = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secretSecure)
        $secret = [Runtime.InteropServices.Marshal]::PtrToStringBSTR($secretPointer)
    }

    $lines = @(
        '# Sonora local integration credentials. Do not share this file.',
        "SOUNDCLOUD_CLIENT_ID=$clientId",
        "SOUNDCLOUD_CLIENT_SECRET=$secret",
        'SOUNDCLOUD_ACCESS_TOKEN=',
        "DISCORD_APP_ID=$discordId"
    )
    $encoding = New-Object System.Text.UTF8Encoding($false)
    [System.IO.File]::WriteAllLines($EnvFile, [string[]]$lines, $encoding)
}
finally {
    if ($secretPointer -ne [IntPtr]::Zero) {
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($secretPointer)
    }
    $secret = $null
}

Write-Host ''
Write-Host "Настройки сохранены в: $EnvFile" -ForegroundColor Green
Write-Host 'Перезапусти Sonora, чтобы применить их.'
