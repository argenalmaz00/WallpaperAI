# Результаты тестирования Wallpaper AI 1.0.0

Дата тестирования: 18–19 декабря 2026 г.

Среда: Windows 11 Pro (сборка 10.0.26300), Intel Xeon E5-2680 v2
(10 ядер / 20 логических потоков, только AVX), 8 ГБ RAM (около 7,8 ГБ
доступно ОС), NVIDIA GeForce RTX 4060 8 ГБ, один интерактивный сеанс
пользователя `user` (session 1). Для установки/удаления службы, правила
брандмауэра и завершения процессов выполнялись через elevated PowerShell.
Сеть во время тестов использовалась удалённым стендом, поэтому физическое
отключение сетевого интерфейса не выполнялось (см. тест 10).

Обозначения: **PASS** — сценарий реально выполнен, есть журнал/идентификаторы
задач/скриншоты; **FAIL** — выполнен и выявил дефект; **NOT TESTED** — не
выполнялся из-за отсутствия оборудования, инструментов или условий, с
указанием причины. Тесты, выполненные с симуляцией отдельных условий
(например, опрос агента с признаком блокировки), помечены отдельно.

## 1. Сводка по сценариям INSTRUCTION §20

| № | Сценарий | Результат | Краткое обоснование |
| --- | --- | --- | --- |
| 1 | Генерация на CPU | **PASS** | Реальные PNG через CPU-движок, smoke-тест 14/14, установленная служба, задачи `cf5bea94…`, `085e22c2…` |
| 2 | Генерация CUDA | **NOT TESTED** | CUDA-движок не собран: нет CUDA Toolkit/`nvcc`; RTX 4060 присутствует |
| 3 | Генерация Vulkan | **NOT TESTED** | Vulkan-движок не собран: нет Vulkan SDK/`glslc`; есть только `vulkan-1.dll` |
| 4 | Падение GUI | **PASS** | GUI убит во время задачи `d4e27938…`, служба завершила задачу, новый GUI показал историю |
| 5 | Падение worker | **PASS** | Worker убит (smoke и установленная служба), служба жива, `restart-worker`, следующая задача прошла; отдельно проверено падение самой службы |
| 6 | Плановая генерация | **PASS** | Расписание `79b13bb7…` на 23:54:00 → задача `e983c24f…` в 23:54:04, готова за 9206 мс |
| 7 | Применение обоев | **PASS** | Агент в сеансе пользователя применил PNG, реестр `HKCU\Control Panel\Desktop\WallPaper`, скриншот рабочего стола |
| 8 | Автозапуск Windows | **NOT TESTED** | Физическая перезагрузка/вход нового пользователя не выполнялись; проверены служба, SCM, ключи `Run`, скрытый `--autostart` и трей |
| 9 | Quiet-режим | **PASS** (GPU VRAM и батарея — NOT TESTED) | Аффинность/приоритет/память/политика quiet и boosted, выбор ядер, проверка бюджета RAM, одноядерная quiet-генерация 128×128 (136 с, 1 поток, `affinity=0x1`, `BelowNormal`, пик private 1901 МБ), симуляция смены пользователя, трей и меню |
| 10 | Работа без сети | **PASS** (метод: брандмауэр; физическое отключение сети — NOT TESTED) | 4 исходящих правила Block для всех exe, задача `085e22c2…` завершена за 6465 мс, правила удалены |

## 2. Сборка и артефакты

- `cargo build --release --workspace --bins` — успешно
  (`build\release_build2.log`); release `wai-cli` собран из
  `wallpaper-ipc` (`build\release_cli_build.log`).
- Модульные тесты Rust: `cargo test --workspace --lib` — **14/14 PASS**
  (4 `wallpaper-core`, 10 `wallpaper-scheduler`), `build\unit_tests_final.log`.
  Тесты запускались до исправления EOF в worker (см. «Тест 5a» в §3); после
  исправления worker проверен установленными интеграционными тестами.
- Smoke-тест release: `tests\smoke.ps1 -Profile release` — **14/14 PASS**
  (`build\smoke_release.log`): ping, статус, реальная CPU-генерация (задача
  `a06394ab…`, 6125 мс, PNG 7741 байт, история `a6509285…`), убийство worker
  pid 7348, служба жива, `RestartWorker ok`, вторая генерация, статус
  `service_host = KOMPUTER (pid 7032)`. Smoke выполнялся до финального
  исправления worker; после него установленная служба проверена отдельно
  (задачи `910d9ec5…`, `c56dab18…`, `ed6c91b0…`, `0dcdefe4…`, `085e22c2…`).
- Финальная сборка/упаковка: `scripts\build.ps1 -SkipEngine -SkipTests` —
  успешно (`build\dist_build2.log`), Inno Setup предупредил о
  `PrivilegesRequired=admin` и per-user `{localappdata}` (ожидаемо, см.
  `docs\LIMITATIONS.md`).
- Итоговые файлы в `dist\WallpaperAI\` и `target\release\`:

| Файл | Размер, байт | Время сборки |
| --- | ---: | --- |
| `WallpaperAI.exe` | 19 897 856 | 18.12.2026 23:41:18 |
| `WallpaperAIService.exe` | 4 914 688 | 19.12.2026 00:17:36 |
| `WallpaperAIUserAgent.exe` | 2 137 600 | 18.12.2026 23:47:22 |
| `WallpaperAIInferenceWorker.exe` | 1 557 504 | 19.12.2026 00:17:12 |
| `dist\WallpaperAI-Setup.exe` | 21 502 874 | 19.12.2026 00:18:18 |

- Установленный в `C:\Program Files\WallpaperAI\WallpaperAIInferenceWorker.exe`
  совпадает с `dist\WallpaperAI\WallpaperAIInferenceWorker.exe` по SHA-256
  (`092EAD769EF421532009E0FE82D264E98ADDBA7E4877F9ECFE96051FAD63F0C5`).
- Модель: `stable-diffusion-v1-5-Q4_0.gguf` (1 566 768 416 байт, семейство
  SD 1.x, статус `ready`), импортирована в
  `C:\Users\user\AppData\Local\WallpaperAI\models\…` (`build\installed_import.json`,
  6,1 с).

## 3. Тесты INSTRUCTION §20

### Тест 1. Генерация на CPU — PASS

- CPU-движок `engines\cpu\stable-diffusion.dll` (stable-diffusion.cpp,
  закреплённый коммит `4aaf34b9…`) загружается worker'ом через FFI
  (`libloading`). Word-токенизаторы загружаются из `vocab_data\*.bin`.
- Подтверждено в debug (128×128, 2 шага, ≈69 с) и release (64×64, 1 шаг,
  6–11 с) на консольной службе, а также на установленной службе (LocalSystem,
  session 0):
  - `cf5bea94-3417-46cc-97c2-4682740b9295` — 6806 мс, 64×64, seed 7, PNG
    `wallpaper-20261218-235112-f5b343eb.png` (7741 байт), история
    `e06edc41-57c2-4746-b1c0-8755d35f90d9`, метаданные `cpu`;
  - `085e22c2-9ffc-4613-92da-f728c32d1b04` — 6465 мс, 64×64, seed 15, PNG
    `wallpaper-20261219-002227-aff6392e.png` (финальная установка, во время
    блокировки сети правилами брандмауэра);
  - `910d9ec5-25ce-453c-9482-c6c06381afe6` — 8874 мс;
  - `c56dab18-cf5e-4a52-aa97-e23050f3c737` — 8115 мс;
  - `0dcdefe4-8b6a-448b-9baa-6654e6965bdc` — 8261 мс.
- Проверялось существование PNG, сигнатура PNG (smoke), запись в истории с
  длительностью > 0 и метаданными backend `cpu`.

### Тест 2. Генерация CUDA — NOT TESTED

- Видеокарта NVIDIA GeForce RTX 4060 8 ГБ в системе есть, но CUDA Toolkit
  (`nvcc`, `CUDA_PATH`) не установлен (`build\dist_build2.log`: «CUDA
  toolchain: not found»), движок `engines\cuda` не собирался и не включён в
  поставку.
- Готовые upstream-бинарники CUDA оценивались ранее и оказались практически
  непригодны в этой среде (≈110 с на шаг), в поставку не входят.
- Код выбора CUDA, `probe_devices`/`sd_device_memory` и передача устройства
  компилируются, но реальная GPU-генерация не проверялась. Неподдерживаемый
  backend без установленного движка возвращает понятную ошибку, а не
  поддельный результат.

### Тест 3. Генерация Vulkan — NOT TESTED

- В системе есть только runtime `vulkan-1.dll`; Vulkan SDK (`glslc`,
  заголовки) отсутствует, движок `engines\vulkan` не собирался. Причина та же,
  что и для CUDA; реальная Vulkan-генерация не выполнялась.

### Тест 4. Падение GUI — PASS

- Установленная release-служба (из `dist\WallpaperAI`), GUI release pid 8852.
- Задача `d4e27938-9bab-4bb8-86dc-a4538df25910` запущена из GUI; скриншот
  `build\installed_gui_running.png` зафиксировал прогресс «Sampling 0/2 steps •
  0% • 1s elapsed».
- GUI убит в 23:55:16; задача продолжилась в службе и завершилась за 33 258 мс,
  PNG `wallpaper-20261218-235500-51f2cb96.png` (128×128, seed 21).
- Новый экземпляр GUI (pid 8512) подключился к службе; скриншот
  `build\installed_gui_history.png` показывает страницу History с записью
  «gui crash test landscape 128×128 • 2 steps • seed 21 • CFG 7.0 • cpu • 33s •
  2026-12-18 23:55» и предыдущими записями, а также «Service: running».
- GUI не участвует в генерации: после его завершения служба и worker остались
  работать.

### Тест 5. Падение worker — PASS

- `tests\smoke.ps1 -Profile release`: worker pid 7348 убит, служба ответила на
  `ping`, `RestartWorker ok`, следующая реальная генерация завершилась
  (`build\smoke_release.log`).
- Установленная служба (pid 3252, session 0) и worker pid 8244:
  elevated-скрипт `build\elev_kill_worker.ps1` завершил worker
  (`build\elev_kill_worker.log`: «service alive: True pid 3252», «workers after
  kill: 0»). Служба продолжила отвечать; `wai-cli restart-worker` вернул `ok`;
  следующая задача `488a171b-7637-4b98-a53d-926f65d3d339` подняла новый
  worker pid 8664 и завершилась за 11 156 мс.
- Примечание: `status.worker` после внешнего убийства worker может до
  `RestartWorker`/следующей задачи показывать устаревшее состояние
  (`alive: true` со старым pid). Это известное ограничение (см.
  `docs\LIMITATIONS.md`).

### Тест 5a. Падение службы (дополнительно, исправленный дефект) — PASS после исправления

- **Найденный дефект (FAIL до исправления).** При завершении процесса службы
  (pid 2668 убит в 00:10:40.7) SCM перезапустил её (новый pid 4824 в
  00:10:45), но старый worker pid 9564 остался жив и удерживал ≈1,67 ГБ
  рабочей памяти. Рядом с ним следующая задача создала второй worker
  (pid 4008). Причина: в `crates\wallpaper-inference\src\worker.rs`
  (`run_stdio`) после EOF на stdin воркер не завершался — `worker` (владеющий
  клоном отправителя событий `tx`) оставался в области видимости во время
  `writer.join()`, канал никогда не закрывался, и поток-писатель не выходил.
- **Исправление.** В `run_stdio`:
  1. при EOF/не-чистом завершении отправляется `Cancel` для активной задачи;
  2. `worker` уничтожается (`drop(worker)`) до `drop(tx)` и `join` потока
     записи, чтобы канал гарантированно закрылся.
  Пересобраны worker, `dist` и установщик (`build\dist_build2.log`).
- **Повторная проверка (холостая служба).** Worker pid 9492 запущен задачей
  `910d9ec5…`; служба pid 9704 убита в 00:19:06.036, SCM перезапустил её
  (pid 2328 в 00:19:11, задержка 5 с); в журнале `build\elev_kill_service_final.log`:
  «worker processes now: 0». Следующая задача `c56dab18…` подняла новый worker
  и завершилась за 8115 мс.
- **Повторная проверка (служба убита во время генерации).**
  `build\test_service_crash_busy.py`: задача `ed6c91b0-8b0b-462b-b43b-4c25575aea31`
  (192×192, 2 шага, worker pid 2776, служба pid 2328). Elevated-помощник убил
  службу в 00:19:55.808; worker исчез примерно через 11 с после убийства
  (отмена генерации и чистый выход), SCM перезапустил службу pid 10140 в
  00:20:10 (вторая реакция восстановления — 15 с). Журнал
  `build\elev_kill_service.log`: «worker processes now: 0». Новая служба
  пометила задачу как `interrupted` («The service or inference worker stopped
  unexpectedly», в журнале «Marked 1 interrupted job(s) from a previous run»);
  следующая задача `0dcdefe4…` завершилась за 8261 мс с новым worker pid 9256.
- Настройка восстановления SCM: действия 5000/15000/60000 мс, сброс счётчика
  через 86400 с, флаг восстановления при отказе (наблюдались задержки 5 с и
  15 с для первой и второй аварии соответственно).

### Тест 6. Плановая генерация — PASS

- Скрипт `build\test_schedule.py`: создано расписание
  `79b13bb7-ab5f-41e6-bf1f-71874ebd6476` («Installed schedule test», один раз,
  23:54:00 18.12.2026, 64×64, 1 шаг, seed 9), создано в 23:52:04.
- Планировщик службы просыпается раз в 10 с и в 23:54:04.646 поставил в
  очередь задачу `e983c24f-1283-4701-943e-a52610c9a8b1` (источник
  `schedule:79b13bb7…`); задача завершилась за 9206 мс, PNG
  `wallpaper-20261218-235404-c32bcd77.png`. После запуска расписание
  отключено (`enabled: false`, `last_run_at: 2026-12-18T23:54:04.645262+03:00`).
- Задержка срабатывания в пределах шага планировщика (до 10 с) — см.
  `docs\LIMITATIONS.md`.

### Тест 7. Применение обоев — PASS

- Задача `cf5bea94…` (PNG `wallpaper-20261218-235112-f5b343eb.png`), агент
  установленной release-версии pid 2612 в пользовательском сеансе 1
  (`build\installed_agent.log`).
- `wai-cli apply <png> --fit fill` → `last_applied_path` установлен в
  23:51:43; в реестре `HKCU\Control Panel\Desktop\WallPaper` прописан путь к
  изображению; `TranscodedWallpaper` обновлён (7633 байт, 23:51:42); журнал
  агента: «Applying wallpaper … (monitor='', fit=fill)».
- Скриншот рабочего стола после применения: `build\installed_wallpaper.png`.
- Агент также применил изображение задачи расписания
  `e983c24f…` в 23:54:14 (см. `build\installed_agent.log`).
- Разграничение пользователей (dev-тест): ручная задача
  `80ec2cba-3566-4852-82c0-e013eb9c1fc0` завершилась за 22 037 мс, но обои не
  применены — в журнале «finished but its wallpaper was not applied: no
  matching interactive user session is active» (владелец задачи не совпал с
  активным пользователем). Источник: `build\test_data\logs\service.log`.

### Тест 8. Автозапуск Windows — NOT TESTED (физическая перезагрузка)

Физическая перезагрузка Windows и вход нового пользователя не выполнялись:
стенд с удалённым агентом зависит от сети, а создание/вход второй учётной
записи в этом сеансе небезопасны. Проверены отдельные компоненты:

- Служба `WallpaperAIService`: `sc qc` — `WIN32_OWN_PROCESS`,
  `AUTO_START (DELAYED)`, `LocalSystem`, описание «Wallpaper AI Background
  Service»; `sc qfailure` — действия 5000/15000/60000 мс, сброс 86400 с; служба
  реально запущена в session 0 (pid 3252, затем 9704, 10140). Логи:
  `build\elev_create_service.log`, вывод `sc.exe qc/qfailure` в протоколе
  установки.
- Клиентский автозапуск для всех пользователей: записи
  `HKLM\Software\Microsoft\Windows\CurrentVersion\Run`:
  - `WallpaperAI` = `"C:\Program Files\WallpaperAI\WallpaperAI.exe" --autostart`
  - `WallpaperAIUserAgent` = `"C:\Program Files\WallpaperAI\WallpaperAIUserAgent.exe"`
  Значения проверены после установки скриптом и после установки установщиком;
  при удалении обе записи удаляются. `HKCU\...\Run` не используется.
- Прямой запуск команд из `Run`: `WallpaperAI.exe --autostart` (pid 5560) —
  окно класса `Window Class` с заголовком «Wallpaper AI» создано скрытым
  (`visible=False`); агент pid 9500 — `agent_online=true`; левый клик по иконке
  трея показал окно (`visible=True`, `build\rel_gui_opened.png`).
- Сразу после установщика GUI/агент не запускались (установщик не запускает
  клиентов немедленно; их запускает Windows при следующем входе в систему).
- Не проверено физически: реальный вход нового пользователя, реальная
  перезагрузка, Fast User Switching между двумя учётными записями.

### Тест 9. Quiet-режим, ядра CPU, Presence/boost, смена пользователя, трей — PASS

Настройки для проверки: `cpu_cores="0,2-5"`, `quiet_threads=2`,
`quiet_low_priority=true`, `quiet_memory_limit_mb=2048`, `away_minutes=5`,
`backend=cpu`. Режим quiet включался флагом `--quiet` задачи (или
`quiet_mode=true` для tray/фоновых).

**9.1. Quiet при активном пользователе.**

- Задача `bc826b8a-6184-422f-b588-de73b61215ec` (`--quiet`, 128×128, 2 шага,
  seed 31), выполнена за 78 302 мс. Журнал службы:
  `policy: mode=quiet (User active (idle 47s) - quiet limits apply to
  background jobs), threads=2, cores=0x5, vram_limit=None MB, ram_avail=3802 MB
  (need 832 MB), low_priority=true`.
- Наблюдение за процессом worker pid 8664 (elevated-снимки
  `build\elev_worker_watch_quiet.log`, журнал пишется при смене
  pid/affinity/priority): `affinity=0x5 priority=BelowNormal`; сразу после
  смены контекста движок был выгружен (working set 329 МБ, private 386 МБ), но
  при загрузке quiet-движка память снова выросла (максимум за интервал —
  working set 1645 МБ, private 1900 МБ). Посекундный замер
  рабочей памяти на одноядерной quiet-задаче см. в п. 9.8: quiet-режим на CPU
  ограничивает потоки/ядра/приоритет и включает авто-подбор и VAE-тайлинг, но
  не убирает ≈1,5 ГБ memory-mapped весов модели из рабочего набора.
- Проверка «CPU threads: 1, Priority: Low» (task c6db6d56… ниже, трей):
  `threads=1, cores=0x1, low_priority=true`, mode=quiet. Задача `c6db6d56…`
  (64×64, 1 шаг) заняла 32 789 мс против 5857 мс у аналогичной full-задачи
  `bcf12c04…` (threads=10, cores=0x0, low_priority=false).

**9.2. Boost при отсутствии/блокировке пользователя (с сохранением проверок).**

- Реальное отсутствие пользователя: задача `d4e27938…` (128×128, 2 шага)
  выполнялась при idle 320 с; журнал:
  `mode=full (User away for 320s - background jobs use full power), threads=10,
  cores=0x0, vram_limit=None MB, ram_avail=3816 MB (need 832 MB),
  low_priority=false`, завершена за 33 258 мс.
- Симуляция заблокированного рабочего стола с вошедшим пользователем:
  `build\test_boost.py` отправлял `AGENT_POLL` с `user="user"`, `session_id=1`,
  `idle_secs=5`, `session_locked=true` каждые ~0,8 с (43 опроса без ошибок) на
  протяжении quiet-задачи `fcff2bfc-d124-4214-95ba-19f31109cff6` (`--quiet`,
  128×128, 2 шага, seed 33). Статус presence:
  «Desktop locked (user signed in) — background jobs use full power»,
  `session_locked=true`, `full_power_background=true`. Журнал:
  `mode=full (boosted: Desktop locked (user signed in) - background jobs use
  full power), threads=5, cores=0x3d, vram_limit=None MB, ram_avail=3244 MB
  (need 832 MB), low_priority=false`; задача завершена за 26 922 мс.
  Наблюдение за worker pid 8664 (`build\elev_worker_watch_boost2.log`):
  до задачи `affinity=0x3FF priority=Normal`; во время задачи
  `affinity=0x3D priority=Normal` (00:03:12.572); после задачи восстановлено
  `affinity=0x3FF`; максимум WS 1699 МБ, private 1901 МБ.
  Проверка доступной RAM (`ram_avail … need …`) присутствует в журнале и в
  boosted-режиме.

**9.3. Выбор ядер CPU.**

- `cpu_cores="0,2-5"` разбирается в маску `0x3D` (ядра 0,2,3,4,5 — 5 ядер);
  full/boosted задача `fcff2bfc…` получила `threads=5, cores=0x3d`,
  quiet-задача с `quiet_threads=2` — `threads=2, cores=0x5` (младшие 2 ядра
  выбранного набора: 0 и 2), с `quiet_threads=1` — `threads=1, cores=0x1`.
  Аффинность применяется к процессу worker и восстанавливается после задачи
  (см. наблюдения выше). Модульные тесты `parse_core_mask`,
  `core_mask_to_string`, `quiet_core_mask` входят в 14/14 PASS.

**9.4. Проверка бюджета памяти quiet.**

- При `quiet_memory_limit_mb=1024` и запросе `--quiet --width 512 --height 512
  --steps 1` служба отказала (код возврата CLI 1):
  `error: service error: [invalid_request] Quiet generation refused: the
  estimated working memory (~1536 MB for 512x512 on cpu) exceeds the quiet
  memory budget of 1024 MB. Increase the budget in Settings, lower the
  resolution, or run the job without quiet mode.`
- При бюджете 2048 МБ quiet-задачи 128×128 проходили (`ram_avail … (need 832
  MB)`).

**9.5. Смена пользователя / отмена фоновых задач (симуляция).**

- `build\test_multiuser.py` (установленная служба, `cpu_cores="0,2-5"`,
  `quiet_threads=2`, `quiet_mode=false`):
  - активная quiet-задача A `f7782f64-635a-48d9-90b6-7abe4d579d2e` (128×128,
    2 шага) — `running`;
  - в очереди quiet-задача B `a69aa0cd-ea63-46d7-9f05-a7058ecc357f`;
  - ручная задача C `5ca7051b-55aa-43d2-ba0d-f204871c8cc6` (без `--quiet`).
- Отправлен `AGENT_POLL` с `user="other"`, `session_id=1` (имитация входа
  другого пользователя в тот же интерактивный сеанс). Результат:
  `active_user="other"`, в журнале: «Interactive user switched: user (session
  Some(1)) -> other (session 1); cancelled 2 background job(s); scheduler now
  serves the new user».
  - A → `cancelled`, elapsed 1922 мс, error `Cancelled`;
  - B → `cancelled`, error `Another user signed in; background job of the
    previous user was cancelled`;
  - C (ручная) → осталась в очереди и `completed` за 7789 мс, PNG
    `wallpaper-20261219-001003-a923c5f2.png`; ручные задачи при смене
    пользователя не отменяются, а применение обоев к чужому рабочему столу
    блокируется отдельной проверкой (см. тест 7, задача `80ec2cba…`).
- После опроса `user="user"` владелец восстановлен (`active_user="user"`),
  планировщик снова обслуживает текущего пользователя.
- Физический вход второй учётной записи / Fast User Switching / экран
  блокировки не выполнялись — проверена логика на симулированных опросах
  агента и реальном WTS-fallback (см. `docs\LIMITATIONS.md`).

**9.6. Трей, иконка, меню, скрытый автозапуск (release из Program Files).**

- Агент `C:\Program Files\WallpaperAI\WallpaperAIUserAgent.exe` (pid 9500,
  session 1, `build\installed_agent2.log`) и GUI
  `WallpaperAI.exe --autostart` (pid 5560, окно скрыто). Собственная иконка
  трея рисуется агентом во время выполнения (`icon.rs`), внешний `.ico` не
  требуется.
- Иконка находится в переполнении области уведомлений Windows 11 (стрелка
  «⌃»); скриншоты `build\rel_overflow1.png` … `rel_overflow7.png` показывают
  собственную иконку. Левый клик по иконке открыл окно GUI
  (`build\rel_gui_opened.png`, `hwnd=3801652 visible=True pid=5560`).
- Правый клик открыл контекстное меню ровно из трёх пунктов: **Generate**,
  **Generate quiet**, **Exit** (`build\rel_traymenu5.png`).
- Клик **Generate quiet** создал задачу `c6db6d56-4db4-4010-9f04-ec42945211f8`
  (`source="tray"`, `quiet=true`), завершена за 32 789 мс, PNG
  `wallpaper-20261219-000714-1a73a495.png`; журнал: `mode=quiet (User active
  (idle 10s) …), threads=1, cores=0x1, low_priority=true`.
- Клик **Generate** создал задачу `bcf12c04-2850-4f03-b748-a968e786aae0`
  (`source="tray"`, `quiet=false`), завершена за 5857 мс, PNG
  `wallpaper-20261219-000835-dfd5cfc0.png`; журнал: `mode=full …, threads=10,
  cores=0x0, low_priority=false`.
- Клик **Exit** закрыл GUI и агент (процессов `WallpaperAI.exe` и
  `WallpaperAIUserAgent.exe` не осталось; в `build\installed_agent2.log`:
  «Exit selected in the tray menu; closing the client and agent»). Служба
  продолжила работать.

**9.7. Не проверено в рамках теста 9.**

- Проверка свободной VRAM GPU перед генерацией и quiet-лимит
  `quiet_gpu_limit_mb` (3072 МБ, передаётся как `max_vram`) — **NOT TESTED**:
  CUDA/Vulkan-движки не собраны, реальная GPU-генерация не выполнялась.
- Поведение при работе от батареи (`pause_on_battery`) — **NOT TESTED**:
  настольный ПК без батареи.
- Реальная блокировка экрана Windows и реальный второй пользователь —
  **NOT TESTED**; использованы симулированные `AGENT_POLL` с
  `session_locked=true` и `user="other"` (см. выше).

**9.8. Генерация на 1 ядре с экономией ресурсов (quiet, 1 поток) — PASS.**

Отдельный прогон 19.12.2026 08:38–08:41 (скрипты `build\quiet_1core_test.ps1`,
`build\watch_mem.ps1`, `build\elev_watch_1core.ps1`, лог
`build\quiet_1core_test.log`):

- Условия: настройки по умолчанию (`backend=auto`, `quiet_threads=1`,
  `quiet_low_priority=true`, `quiet_memory_limit_mb=2048`, `cpu_cores=""`,
  `cpu_threads=0`). Реальный агент временно остановлен (pid 9240), чтобы его
  опрос с фактическим простоем не перезаписывал симулированный признак
  активности; `build\sim_poll.py` каждые 1,5 с отправлял `AGENT_POLL`
  `user="user"`, `session_id=1`, `idle_secs=5`, `session_locked=false`.
  Статус: `User active (idle 5s) — quiet limits apply to background jobs`,
  `full_power_background=false`.
- Задача `67029772-7308-455b-a13a-6e13f646bd9e`: `--quiet`, 128×128, 2 шага,
  seed 104, prompt «quiet one core low memory landscape».
  Результат: `completed` за **136 388 мс** (~136 с), PNG
  `C:\Users\user\AppData\Local\WallpaperAI\images\wallpaper-20261219-083823-c93fe802.png`
  (29 233 байта, сигнатура PNG, размеры 128×128), запись в истории создана.
- Политика службы (журнал `service.log`):
  `mode=quiet (User active (idle 5s) - quiet limits apply to background jobs),
  threads=1, cores=0x1, vram_limit=None MB, ram_avail=3243 MB (need 832 MB),
  low_priority=true`.
- Elevated-наблюдатель (`build\elev_worker_watch_1core.log`): до задачи
  `affinity=0x3FF priority=Normal`; на задаче **`affinity=0x1
  priority=BelowNormal`** (08:38:23.765); после завершения восстановлено
  `affinity=0x3FF priority=Normal` (08:40:40.176). Т.е. worker реально был
  ограничен одним логическим CPU (ядро 0) с пониженным приоритетом.
- Память worker pid 9256 (посекундный замер `build\watch_mem_1core.log`):
  - до задачи (закэширован full-движок): working set 1597 МБ / private 1636 МБ;
  - 08:38:24 (сразу после смены контекста, старый движок выгружен):
    50 МБ / 60 МБ;
  - загрузка quiet-движка: 275 → 1426 МБ к 08:38:29;
  - во время сэмплирования: 1516–1618 МБ WS / 1880–1901 МБ private;
  - пик: **working set 1699 МБ, private 1901 МБ**; после завершения задачи
    (движок остался закэширован): 1594 МБ WS / 1633 МБ private.
  - Пик private 1901 МБ ниже бюджета quiet 2048 МБ; предварительная оценка
    `need 832 MB` покрывает активации/накладные расходы и не включает
    memory-mapped веса модели (≈1,5 ГБ, видны в working set). Т.е. на CPU
    quiet-режим реально экономит процессор (1 ядро/1 поток, BelowNormal) и
    включает `auto_fit`/VAE-тайлинг, но не устраняет ≈1,5 ГБ весов модели в
    памяти; для 128×128 пик практически совпадает с full-режимом
    (ранее 1699/1901 МБ). Для GPU-режима limit `max_vram` и VRAM-проверка не
    тестировались (нет движка).
- Сравнение с full-режимом на той же машине: задача `325f32cb-4cf1-45d1-9ec8-e01693d57b05`
  (128×128, 2 шага, seed 101, без `--quiet`) — `completed` за **15 041 мс**,
  `mode=full (User away …), threads=10, cores=0x0` (пользователь отсутствовал
  8,4 ч, поэтому фоновые задачи получили полную мощность). Одноядерный quiet
  медленнее примерно в 9 раз (136 с против 15 с) — ожидаемая плата за экономию
  CPU. PNG этой задачи применён агентом (см. `build\final_acceptance_test.log`).
- Примечание: первая попытка `build\quiet_acceptance_test.ps1` (08:37) была
  некорректной — работавший реальный агент перезаписал симулированный опрос
  фактическим «User away for 30449s», задача `00ef0de7…` штатно выполнилась в
  boosted/full-режиме (10 потоков, 3709 мс); это подтверждает правило
  «пользователь отсутствует → полная мощность», а не дефект. После остановки
  агента на время теста и повторного запуска (`agent_online=true`, текущий
  pid 9932) тест 9.8 пройден.

### Тест 10. Работа без сети — PASS (метод: брандмауэр; физическое отключение сети не выполнялось)

- Физическое отключение сетевого адаптера не выполнялось, чтобы не потерять
  управление удалённым стендом. Вместо этого elevated-скриптом
  `build\elev_fw_test.ps1` созданы 4 исходящих правила Windows Firewall
  `Action=Block`, `Direction=Outbound`, `Profile=Any` для всех исполняемых
  файлов приложения в `C:\Program Files\WallpaperAI`:
  `WallpaperAIService.exe`, `WallpaperAIInferenceWorker.exe`,
  `WallpaperAIUserAgent.exe`, `WallpaperAI.exe`.
- Подтверждено наличие 4 блокирующих правил; задача
  `085e22c2-9ffc-4613-92da-f728c32d1b04` (64×64, 1 шаг, seed 15) завершилась
  за 6465 мс, PNG `wallpaper-20261219-002227-aff6392e.png` существует
  (`image exists: True`); после теста правила удалены, осталось 0.
  Лог: `build\elev_fw_test_final.log`; первичный прогон на предыдущей установке
  — `build\elev_fw_test_first.log` (задача `1396e701…`, 5435 мс).
- Проверка выполнена на финальной установке из `C:\Program Files\WallpaperAI`.
  Физическое отключение сети (кабель/Wi-Fi/режим полёта) — **NOT TESTED**.

## 4. Служба, установка и удаление

| Действие | Результат | Доказательства |
| --- | --- | --- |
| `scripts\create-backend-service.ps1 -InstallDir …\dist\WallpaperAI` (elevated) | **PASS** | `build\elev_create_service.log`: служба `WallpaperAIService` LocalSystem, `AUTO_START (DELAYED)`, восстановление 5/15/60 с, сброс 86400 с; HKLM Run `WallpaperAIUserAgent` и `WallpaperAI`; каталоги `%ProgramData%\WallpaperAI\logs`, `%LOCALAPPDATA%\WallpaperAI\models`, ACL для Users; служба RUNNING pid 3252 session 0 |
| `scripts\uninstall-service.ps1 -KeepProcesses` (elevated) | **PASS** | `build\elev_uninstall_service.log`: служба удалена (`sc query` → ошибка 1060), обе записи HKLM Run удалены, данные пользователя и логи сохранены |
| Тихая установка `dist\WallpaperAI-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=…` (elevated) | **PASS** | `build\elev_install_setup.log` (exit 0), `build\install_setup.log` («Installation process succeeded», перезагрузка не требуется); файлы в `C:\Program Files\WallpaperAI`, служба RUNNING session 0, HKLM Run заполнены, модель и история в `%LOCALAPPDATA%\WallpaperAI` сохранены |
| Тихая деинсталляция `C:\Program Files\WallpaperAI\unins000.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART` (elevated) | **PASS** | `build\elev_uninstall_setup.log`: exit 0; службы нет, HKLM Run пусты, каталог `C:\Program Files\WallpaperAI` удалён, процессов нет; `%ProgramData%\WallpaperAI\logs` и `%LOCALAPPDATA%\WallpaperAI` сохранены |
| Финальная переустановка исправленной сборки | **PASS** | `build\elev_install_setup.log` (exit 0), `build\install_setup.log`; worker в Program Files совпадает с `dist` по SHA-256; служба pid 9704 запущена, после тестов падений — pid 10140; задачи `910d9ec5…`, `ed6c91b0…`/`0dcdefe4…`, `085e22c2…` |

Примечание: после установки установщик не запускает GUI/агент немедленно —
их запускает Windows при следующем входе пользователя через `HKLM\...\Run`.

## 5. Итоговое состояние после тестов

- Установлено в `C:\Program Files\WallpaperAI` из финального
  `dist\WallpaperAI-Setup.exe`.
- Служба `WallpaperAIService` запущена (LocalSystem, session 0, pid 10140 на
  момент завершения тестов), тип запуска «Автоматически (с задержкой)»,
  восстановление 5/15/60 с, сброс 86400 с.
- `HKLM\...\Run`: `WallpaperAI` = `"C:\Program Files\WallpaperAI\WallpaperAI.exe"
  --autostart`, `WallpaperAIUserAgent` =
  `"C:\Program Files\WallpaperAI\WallpaperAIUserAgent.exe"`.
- Пользовательские данные в `C:\Users\user\AppData\Local\WallpaperAI`:
  модель `stable-diffusion-v1-5-Q4_0.gguf`, 22 записи истории, изображения,
  одно отключённое тестовое расписание `Installed schedule test`.
- Настройки приведены к значениям по умолчанию (кроме `first_run_done=true` и
  выбранной модели по умолчанию): `backend="auto"`, `cpu_cores=""`,
  `cpu_threads=0`, `width=512`, `height=512`, `steps=20`,
  `quiet_mode=false`, `quiet_threads=1`, `quiet_low_priority=true`,
  `quiet_memory_limit_mb=2048`, `quiet_gpu_limit_mb=3072`, `away_minutes=5`,
  `pause_on_battery=true`, `theme="system"`, `apply_after_manual=false`,
  `apply_after_scheduled=true`.
- Правила брандмауэра «WallpaperAI offline test - *» удалены (0).
- Агент трея `WallpaperAIUserAgent.exe` (текущий pid 9932) и скрытый клиент
  `WallpaperAI.exe --autostart` (pid 9048, окно `visible=False`) запущены
  вручную из `C:\Program Files\WallpaperAI` после тестов; `agent_online=true`,
  в трее присутствует иконка агента. При следующем входе в систему Windows
  запустит их самостоятельно через `HKLM\...\Run`.
- Обои рабочего стола после приёмочного теста: применён PNG задачи
  `325f32cb…` (`wallpaper-20261219-083623-fd90e59c.png`).

## 6. Известные ограничения и замечания по тестированию

См. также полный список в `docs\LIMITATIONS.md`.

- **CUDA/Vulkan-движки не собраны** (нет CUDA Toolkit и Vulkan SDK); реальная
  GPU-генерация, проверка свободной VRAM (`sd_device_memory`) и quiet-лимит
  `max_vram` не проверялись. Интерфейс позволяет выбрать CUDA/Vulkan, но без
  установленного движка запрос завершается понятной ошибкой.
- **Производительность CPU** на стенде невысокая: 64×64 / 1 шаг — 6–11 с в
  full-режиме; 128×128 / 2 шага — 78 с в quiet (2 потока), 15 с в full
  (10 потоков) и 136 с в quiet на 1 ядре (1 поток, BelowNormal); 512×512 /
  20 шагов на CPU практически не проверялось. Значения по умолчанию 512×512 /
  20 шагов взяты из ТЗ.
- **Память quiet-режима на CPU**: рабочая память не падает до сотен МБ —
  memory-mapped веса модели занимают ≈1,5 ГБ, пик private на 128×128 составил
  1901 МБ (WS 1699 МБ) при бюджете 2048 МБ; экономия достигается ограничением
  потоков/ядер/приоритета и VAE-тайлингом, а не выгрузкой модели из RAM.
- **Физическая перезагрузка, вход нового пользователя и Fast User Switching**
  не выполнялись; проверены регистрация службы/автозапуска, скрытый запуск
  `--autostart`, трей и симулированные опросы `AGENT_POLL`.
- **Планировщик** проверяет расписания раз в 10 с, поэтому задача стартует с
  задержкой до 10 с (наблюдалось 4,6 с). Пропущенные при выключенном ПК
  запуски не «догоняются».
- **`status.worker` после внешнего убийства worker** может временно
  показывать старое состояние до `RestartWorker` или следующей задачи.
- **Восстановление службы после аварии**: SCM перезапускает службу по
  действиям 5/15/60 с; при повторных падениях в течение суток задержка растёт.
  Worker при обрыве stdin отменяет активную задачу и выходит (после
  исправления); в тесте с занятым worker выход занял ≈11 с, новая служба
  пометила задачу как `interrupted`.
- **Тест 10** выполнен блокировкой исходящих соединений правилами брандмауэра
  для всех exe, а не физическим отключением сетевого адаптера.
- **Батарейная политика** не проверялась (настольный ПК).
- **Inno Setup** выдаёт предупреждение `UsedUserAreasWarning` из-за
  `PrivilegesRequired=admin` и per-user каталогов `{localappdata}`; установка и
  удаление при этом работают (проверено).
- **Первый запуск на чистом профиле** (wizard первого запуска) в финальной
  установленной сборке отдельно не проверялся: каталог пользователя уже
  содержал импортированную модель (`first_run_done=true`); страницы GUI
  проверялись в dev-сборке скриншотами `build\gui_*.png`, `build\ui_dark_*.png`.
- **Мультимониторность** не проверялась: в стенде один активный дисплей.
- **Язык интерфейса/шрифты**: стандартные системные шрифты; доступность
  (экранные дикторы, клавиатурная навигация) не тестировалась.

## 7. Вспомогательные файлы доказательств

- `build\smoke_release.log`, `build\unit_tests_final.log`,
  `build\release_build2.log`, `build\dist_build2.log`.
- `build\installed_import.json`, `build\installed_gui_running.png`,
  `build\installed_gui_history.png`, `build\installed_wallpaper.png`,
  `build\installed_agent.log`, `build\installed_agent2.log`.
- `build\elev_create_service.log`, `build\elev_uninstall_service.log`,
  `build\elev_install_setup.log`, `build\install_setup.log`,
  `build\elev_uninstall_setup.log`.
- `build\elev_kill_worker.log`, `build\elev_kill_service_final.log`,
  `build\elev_kill_service.log` (авария службы во время генерации),
  `build\elev_kill_service_workerfix1.log`, `build\test_service_crash_busy.py`.
- `build\final_acceptance_test.ps1`, `build\final_acceptance_test.log`,
  `build\final_acceptance_desktop.png` — приёмочный тест 19.12.2026
  (full-генерация `325f32cb…`, quiet-запрос `eec8e4c3…`, применение обоев).
- `build\quiet_1core_test.ps1`, `build\quiet_1core_test.log`,
  `build\watch_mem.ps1`, `build\watch_mem_1core.log`,
  `build\elev_watch_1core.ps1`, `build\elev_worker_watch_1core.log` —
  одноядерная quiet-генерация `67029772…` и посекундный замер памяти.
- `build\quiet_acceptance_test.ps1`, `build\quiet_acceptance_test.log` —
  некорректная первая попытка (реальный агент перезаписал симулированный
  опрос; задача `00ef0de7…` штатно ушла в boosted/full).
- `build\elev_worker_watch_quiet.log`, `build\elev_worker_watch_boost2.log`.
- `build\test_boost.py`, `build\sim_poll.py`, `build\test_multiuser.py`,
  `build\test_schedule.py`, `build\inst_helpers.py`.
- `build\elev_fw_test.ps1`, `build\elev_fw_test_final.log`,
  `build\elev_fw_test_first.log`.
- `build\rel_gui_opened.png`, `build\rel_traymenu5.png`,
  `build\rel_overflow*.png`.
- Журналы службы: `C:\ProgramData\WallpaperAI\logs\service.log`;
  dev-журналы/БД: `build\test_data\logs\service.log`,
  `build\test_data\wallpaper.db`.
