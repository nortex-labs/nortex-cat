# Подписывает расширение Nortex Cat у Mozilla (бесплатно, без публикации в каталоге),
# чтобы Firefox ставил его одной кнопкой «Добавить» и не забывал после перезапуска.
#
# Запуск: двойной щелчок по browser\sign-firefox.cmd. Откроется окно, куда вставить
# два ключа с https://addons.mozilla.org/developers/addon/api/key/ — их нигде не сохраняем.
# Нужен Node.js (npx).
#
# Результат — browser\nortex-cat.xpi; при следующей сборке он попадает внутрь котика.
# Mozilla не подписывает одну версию дважды: перед новой подписью подними
# "version" в browser\manifest.json.

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
[System.Windows.Forms.Application]::EnableVisualStyles()
$KeyPage = "https://addons.mozilla.org/developers/addon/api/key/"

function Show-Note($text, $icon = "Information") {
    [void][System.Windows.Forms.MessageBox]::Show($text, "Nortex Cat — подпись для Firefox", "OK", $icon)
}

# ---- окно для ключей
$f = New-Object System.Windows.Forms.Form
$f.Text = "Nortex Cat — подпись для Firefox"
$f.Size = New-Object System.Drawing.Size(560, 330)
$f.StartPosition = "CenterScreen"
$f.FormBorderStyle = "FixedDialog"
$f.MaximizeBox = $false
$f.Font = New-Object System.Drawing.Font("Segoe UI", 10)
$f.TopMost = $true

$intro = New-Object System.Windows.Forms.Label
$intro.Text = "1. Нажми «Открыть страницу ключей», войди в аккаунт Firefox и нажми «Создать новые учётные данные».`n2. Скопируй оба ключа в поля ниже (Ctrl+V) и нажми «Подписать»."
$intro.Location = New-Object System.Drawing.Point(16, 12)
$intro.Size = New-Object System.Drawing.Size(520, 64)
$f.Controls.Add($intro)

$open = New-Object System.Windows.Forms.Button
$open.Text = "Открыть страницу ключей"
$open.Location = New-Object System.Drawing.Point(16, 80)
$open.Size = New-Object System.Drawing.Size(220, 32)
$open.Add_Click({ Start-Process $KeyPage })
$f.Controls.Add($open)

$l1 = New-Object System.Windows.Forms.Label
$l1.Text = "Издатель JWT (JWT issuer, начинается с user:)"
$l1.Location = New-Object System.Drawing.Point(16, 124)
$l1.Size = New-Object System.Drawing.Size(520, 22)
$f.Controls.Add($l1)
$issuer = New-Object System.Windows.Forms.TextBox
$issuer.Location = New-Object System.Drawing.Point(16, 146)
$issuer.Size = New-Object System.Drawing.Size(510, 26)
$f.Controls.Add($issuer)

$l2 = New-Object System.Windows.Forms.Label
$l2.Text = "Секрет JWT (JWT secret)"
$l2.Location = New-Object System.Drawing.Point(16, 180)
$l2.Size = New-Object System.Drawing.Size(520, 22)
$f.Controls.Add($l2)
$secret = New-Object System.Windows.Forms.TextBox
$secret.Location = New-Object System.Drawing.Point(16, 202)
$secret.Size = New-Object System.Drawing.Size(510, 26)
$secret.UseSystemPasswordChar = $true
$f.Controls.Add($secret)

$ok = New-Object System.Windows.Forms.Button
$ok.Text = "Подписать"
$ok.Location = New-Object System.Drawing.Point(316, 244)
$ok.Size = New-Object System.Drawing.Size(100, 32)
$ok.DialogResult = "OK"
$f.Controls.Add($ok)
$f.AcceptButton = $ok
$cancel = New-Object System.Windows.Forms.Button
$cancel.Text = "Отмена"
$cancel.Location = New-Object System.Drawing.Point(426, 244)
$cancel.Size = New-Object System.Drawing.Size(100, 32)
$cancel.DialogResult = "Cancel"
$f.Controls.Add($cancel)
$f.CancelButton = $cancel

if ($f.ShowDialog() -ne "OK") { exit 1 }
$iss = $issuer.Text.Trim()
$sec = $secret.Text.Trim()
if (-not $iss -or -not $sec) { Show-Note "Нужны оба ключа." "Warning"; exit 1 }
if (-not (Get-Command npx -ErrorAction SilentlyContinue)) {
    Show-Note "Не найден Node.js — поставь его с nodejs.org и запусти ещё раз." "Warning"; exit 1
}

# ---- подпись
Write-Host "Отправляю расширение в Mozilla на подпись, обычно 1-5 минут..."
$src = $PSScriptRoot
$out = Join-Path $env:TEMP "nortex-cat-sign"
Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
# весь вывод — ещё и в sign-log.txt (ключи в нём заменены на ***), чтобы прислать Claude
$log = Join-Path $src "sign-log.txt"
Set-Content $log "" -Encoding UTF8
& npx --yes web-ext@8 sign --source-dir $src --artifacts-dir $out --channel unlisted `
    --ignore-files "nortex-cat.xpi" "sign-firefox.ps1" "sign-firefox.cmd" "sign-log.txt" ".amo-upload-uuid" `
    --api-key $iss --api-secret $sec 2>&1 | ForEach-Object {
    $line = "$_".Replace($sec, "***").Replace($iss, "***")
    Write-Host $line
    Add-Content $log $line -Encoding UTF8
}
$code = $LASTEXITCODE
$xpi = Get-ChildItem $out -Filter *.xpi -ErrorAction SilentlyContinue | Sort-Object LastWriteTime | Select-Object -Last 1
if ($code -ne 0 -or -not $xpi) {
    Show-Note "Подпись не удалась. Напиши Claude «готово» — он прочитает ошибку в browser\sign-log.txt." "Error"; exit 1
}
Copy-Item $xpi.FullName (Join-Path $src "nortex-cat.xpi") -Force
Show-Note "Готово! Скажи Claude, что подпись есть, — он пересоберёт котика, и Firefox будет ставить расширение одной кнопкой."
