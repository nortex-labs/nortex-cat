# Подписывает расширение Nortex Cat у Mozilla (бесплатно, без публикации в каталоге),
# чтобы Firefox ставил его одной кнопкой «Добавить» и не забывал после перезапуска.
#
# Один раз: https://addons.mozilla.org/developers/addon/api/key/ → «Создать новые учётные данные».
# Затем в этом же окне PowerShell:
#   $env:AMO_JWT_ISSUER = "user:…"      # «Издатель JWT»
#   $env:AMO_JWT_SECRET = "…"           # «Секрет JWT»
#   powershell -ExecutionPolicy Bypass -File browser\sign-firefox.ps1
# Ключи никуда не сохраняются. Нужен Node.js (npx).
#
# Результат — browser\nortex-cat.xpi; при следующей сборке он попадает внутрь котика.
# Mozilla не подписывает одну версию дважды: перед новой подписью подними
# "version" в browser\manifest.json.

$ErrorActionPreference = "Stop"
if (-not $env:AMO_JWT_ISSUER -or -not $env:AMO_JWT_SECRET) {
    Write-Host "Сначала задай `$env:AMO_JWT_ISSUER и `$env:AMO_JWT_SECRET (см. начало файла)."
    exit 1
}
$src = $PSScriptRoot
$out = Join-Path $env:TEMP "nortex-cat-sign"
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
npx --yes web-ext@8 sign --source-dir $src --artifacts-dir $out --channel unlisted `
    --ignore-files "nortex-cat.xpi" "sign-firefox.ps1" `
    --api-key $env:AMO_JWT_ISSUER --api-secret $env:AMO_JWT_SECRET
if ($LASTEXITCODE -ne 0) { Write-Host "Подпись не удалась — текст ошибки выше."; exit 1 }
$xpi = Get-ChildItem $out -Filter *.xpi | Sort-Object LastWriteTime | Select-Object -Last 1
if (-not $xpi) { Write-Host "Mozilla не вернула файл — попробуй ещё раз через пару минут."; exit 1 }
Copy-Item $xpi.FullName (Join-Path $src "nortex-cat.xpi") -Force
Write-Host "Готово: browser\nortex-cat.xpi. Пересобери котика — Firefox будет ставить расширение одной кнопкой."
