# Как собрать и развивать Nortex Cat

## Сборка

Нужны:

- [Rust](https://rustup.rs) (stable, `x86_64-pc-windows-msvc`);
- Visual Studio 2022 Build Tools: «Разработка классических приложений на C++» (MSVC, Windows SDK, CMake);
- Python 3 — `build.ps1` один раз ставит в `target\tools` пакет libclang (нужен только для сборки привязок к whisper.cpp).

```powershell
powershell -ExecutionPolicy Bypass -File build.ps1            # = cargo build --release
powershell -ExecutionPolicy Bypass -File build.ps1 test --release --lib
target\release\claudecat.exe install                         # установить себе
```

`build.ps1` прописывает пути к MSVC и Windows SDK (в том числе `rc.exe` — он встраивает в exe значок, описание и версию), CMake и Ninja из Build Tools и `GGML_NATIVE=OFF` (whisper.cpp работает на любом процессоре с AVX2). Первая сборка дольше на 1–2 минуты: собирается whisper.cpp.

Пока установленный котик запущен, его exe занят. Проверочные сборки удобно делать в отдельную папку: `build.ps1 build --release --target-dir target/test`.

Служебные имена (`claudecat.exe`, папки `ClaudeCat`, классы окон) остались от первого названия и не меняются: иначе обновление потеряет настройки и хуки.

## Устройство проекта

| Путь | Что там |
|---|---|
| `src/main.rs` | точка входа: котик, `install`, `uninstall`, `hook`, `home`, `--demo` |
| `src/app.rs` | главное окно котика, меню, уведомления, связь всех частей |
| `src/home/mod.rs` | окно «Кошкин дом»: рисование, боковая панель, клики |
| `src/home/pages/*.rs` | страницы Кошкина дома, по странице на файл |
| `src/life.rs` | живой простой: котик гуляет, умывается, дремлет, спит без тебя |
| `src/state.rs`, `src/event.rs`, `src/hook.rs` | события Claude Code: хук, разбор, что показывать |
| `src/mood.rs`, `src/watch.rs`, `src/weather.rs` | реакции котика: компьютер, игры и звонки, погода и праздники |
| `src/sensors.rs`, `src/overlay.rs` | Мурометр и Котоглаз |
| `src/fleas.rs`, `src/autorun.rs` | Блохи и автозагрузка |
| `src/litter.rs` | Лоток |
| `src/audio.rs` | Уши: устройства, уровни, микшер |
| `src/alarm.rs`, `src/ring.rs`, `src/voice.rs` | Будильник: разбор фраз, окно звонка, голосовой ввод (Whisper) |
| `src/meow.rs` | голос котика — синтез мяуканья прямо в коде |
| `src/telegram.rs`, `src/net.rs` | Telegram-бот и HTTP через WinHTTP |
| `src/switcher.rs` | Мяу-свитчер |
| `src/tips.rs` | Советы кота: что проверить и поменять, журнал для возврата |
| `src/updates.rs` | Обновления программ через winget |
| `src/inuse.rs` | «Файл занят»: окно Проводника и кто держит файл (Restart Manager) |
| `src/install.rs`, `src/config.rs` | установка, хуки Claude Code, настройки |
| `sprites/` | атлас кадров, исходные листы, `slice.py` |
| `assets/` | значок программы и скрипт `make_icon.py`, который делает его из спрайта |
| `examples/` | превью анимаций и страниц Кошкина дома |
| `docs/` | подробное описание, картинки README, описания релизов |
| `ROADMAP.md` | план и журнал разработки |

## Тесты и проверки

- `build.ps1 test --release --lib` — обычные тесты.
- `build.ps1 test --release --lib -- --include-ignored --skip save_meows --skip live_voice` — ещё и «живые»: подписи файлов, Защитник, подсчёт мусора (ничего не удаляет), датчики, погода, словари Windows.
- `MEOW_DIR=папка` и `build.ps1 test --release --lib save_meows -- --ignored` — записать голос котика в WAV, чтобы послушать.
- `VOICE_WAV=файл.wav` и `build.ps1 test --release --lib live_voice -- --ignored --nocapture` — распознать WAV (16 кГц, моно, 16 бит).
- `cargo run --release --example home -- папка [страница]` — страницы Кошкина дома на выдуманных цифрах, светлая и тёмная тема.
- `cargo run --release --example preview -- файл.png` — все анимации и примеры плашки.
- `claudecat.exe --demo` — котик по очереди показывает все анимации.

## Отладочные переменные

| Переменная | Что делает |
|---|---|
| `CLAUDECAT_DATA_DIR` | своя папка настроек: запускается отдельный тестовый котик рядом с настоящим. Только у него работают служебное событие `__voicewav` и чужие искусственные нажатия для Мяу-свитчера |
| `CLAUDECAT_DEBUG=1` | журнал хука `hook.log` |
| `CLAUDECAT_SETTINGS`, `CLAUDECAT_INSTALL_DIR`, `CLAUDECAT_TEST=1` | проверка установки на копии настроек, без реестра и запуска |
| `CLAUDECAT_LITTER_ROOT` | Лоток ищет мусор только внутри этой папки, Корзину не трогает |
| `CLAUDECAT_STARTUP_TEST=1` | автозагрузка — в `HKCU\Software\ClaudeCatTest` и в папке настроек |
| `CLAUDECAT_TG_API` | адрес вместо api.telegram.org (фальшивый сервер для проверок) |
| `CLAUDECAT_TIPS_ROOT` | Советы кота читают и пишут реестр только в этом ключе HKCU; анимации, мышь и питание тоже пишутся туда, настоящие настройки не трогаются |

`claudecat.exe home <страница>` открывает Кошкин дом на странице: `tips`, `fleas`, `litter`, `updates`, `ears`, `alarm`, `tg`, `switch`, `cat`.

## Спрайты

- Новые кадры: положи лист из Gemini в `sprites/raw/<анимация>.png` (промпты в `sprites/PROMPTS.md`), запусти `python sprites/slice.py` и пересобери. Скрипт убирает зелёный фон, режет лист на кадры, выравнивает их и собирает атлас; `sprites/preview.png` показывает результат. Нужны Pillow, numpy и scipy.
- Размытые копии над котиком (бывают у Gemini) скрипт убирает для листов из `DEGHOST`, линию пола — для `FLOOR`. Если листа анимации нет, котик показывает похожую (`Anim::fallback`).
- `sprites/raw/icons.*` — значки разделов Кошкина дома (сетка 3×3). Значки Telegram, Советов и Обновлений рисуются кодом.
- Значок exe: `python -I assets/make_icon.py` (берёт первый кадр `idle`).

## Выпуск новой версии

1. Подними версию в `Cargo.toml` (`version = "X.Y.Z"`). Она же попадает в свойства exe.
2. Собери: `powershell -ExecutionPolicy Bypass -File build.ps1`, прогони тесты.
3. Проверь Защитником: `"%ProgramFiles%\Windows Defender\MpCmdRun.exe" -Scan -ScanType 3 -File target\release\claudecat.exe -DisableRemediation`.
4. Скопируй `target\release\claudecat.exe` в `NortexCat.exe` — под этим именем файл лежит в релизе. Посчитай SHA-256: `Get-FileHash NortexCat.exe`.
5. Напиши описание по шаблону `docs/RELEASE_NOTES_TEMPLATE.md` в `docs/release-notes-vX.Y.Z.md`.
6. Тег и релиз (публичная ветка — `main`):

   ```powershell
   git tag vX.Y.Z
   git push origin main vX.Y.Z
   gh release create vX.Y.Z NortexCat.exe --title "Nortex Cat X.Y.Z" --notes-file docs/release-notes-vX.Y.Z.md
   ```

7. Открой страницу релиза: файл на месте, описание читается, плашка версии в README обновилась.

## Как писать описание релиза

1. Пиши для пользователя, а не для разработчика: не «рефакторинг модуля», а что изменилось на экране.
2. Заголовок: `## Nortex Cat X.Y.Z · ГГГГ-ММ-ДД`.
3. Первая строка — одно предложение о главном в версии.
4. Разделы «Новое», «Улучшено», «Исправлено», «Важно» — только непустые. «Важно» — если нужно что-то сделать вручную.
5. Один пункт — одно изменение, начинается с действия или результата, не длиннее двух строк.
6. Ошибки — по симптому, который видел пользователь, а не по причине в коде.
7. Если поведение изменилось — что именно и где это настраивается.
8. Предупреждай о том, что ломает привычное: смена клавиш, сброс настроек, переезд данных.
9. Внизу — файл выпуска, SHA-256 и ссылка «Полный список изменений» на сравнение с прошлой версией.
10. Версия по semver; тег `vX.Y.Z` совпадает с `Cargo.toml`.
11. Не обещай того, чего нет: никаких «улучшена производительность» без конкретики.

## История

Проект начался как Claude Cat — котик на панели задач, который показывает, чем занят Claude Code. С версии 1.0 это Nortex Cat: менеджер компьютера, в котором Claude Code — одна из функций. План и журнал — в `ROADMAP.md`.
