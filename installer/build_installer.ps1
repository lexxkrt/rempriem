# Сборка установочного пакета «РемПриём» (Inno Setup 7).
# Требуется установленный Inno Setup 7 (ISCC.exe) и собранный dist\RemPriem.exe.
#
# Пример:
#   .\installer\build_installer.ps1
#   .\installer\build_installer.ps1 -Iscc "C:\Program Files (x86)\Inno Setup 7\ISCC.exe"
param(
    [string]$Iscc = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$exe = Join-Path $root "dist\RemPriem.exe"
if (-not (Test-Path $exe)) {
    throw "Не найден $exe. Сначала соберите релиз: cargo build --release и скопируйте target\release\RemPriem.exe в dist\RemPriem.exe."
}

if (-not $Iscc) {
    $candidates = @(
        (Join-Path $env:LOCALAPPDATA "Programs\Inno Setup 7\ISCC.exe"),
        "C:\Program Files (x86)\Inno Setup 7\ISCC.exe",
        "C:\Program Files\Inno Setup 7\ISCC.exe",
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )
    $Iscc = $candidates | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $Iscc) {
    throw "ISCC.exe не найден. Установите Inno Setup 7 (https://jrsoftware.org/isdl.php) или укажите путь: -Iscc <путь к ISCC.exe>."
}

& $Iscc (Join-Path $PSScriptRoot "RemPriem.iss")
if ($LASTEXITCODE -ne 0) {
    throw "Сборка установщика завершилась с ошибкой (код $LASTEXITCODE)."
}
Get-ChildItem (Join-Path $root "dist") -Filter "RemPriem-Setup-*.exe" |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1 Name, Length, LastWriteTime |
    Format-List
