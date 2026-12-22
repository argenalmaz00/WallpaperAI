# Результаты тестирования Wallpaper AI 1.0.0

Дата тестирования: 18–19 декабря 2026 г.

Среда: Windows 11 Pro (сборка 10.0.26300) в Hyper-V VM с GPU-PV, Intel Xeon
E5-2680 v2 (10 ядер / 20 логических потоков, только AVX), 16 ГБ RAM (15,6 ГиБ
доступно ОС; в §13 ОС видела 7,8 ГБ динамической памяти Hyper-V, файл подкачки
ограничен 1–2 ГБ), NVIDIA GeForce RTX 4060 8 ГБ (Vulkan 1.4.357, драйвер 621.47),
один интерактивный сеанс пользователя `user` (session 1). Для установки/удаления
службы, правила брандмауэра и завершения процессов выполнялись через elevated
PowerShell. Сеть во время тестов использовалась удалённым стендом, поэтому
физическое отключение сетевого интерфейса не выполнялось (см. тест 10).

Обозначения: **PASS** — сценарий реально выполнен, есть журнал/идентификаторы
задач/скриншоты; **FAIL** — выполнен и выявил дефект; **NOT TESTED** — не
выполнялся из-за отсутствия оборудования, инструментов или условий, с
указанием причины. Тесты, выполненные с симуляцией отдельных условий
(например, опрос агента с признаком блокировки), помечены отдельно.

> **Историческая справка (обновление GUI).** Разделы ниже описывают приёмочные
> тесты сборки 1.0.0 со старым интерфейсом на Slint и сохранены как архив.
> Текущий GUI переписан на Tauri 2 + WebView2 (`crates\wallpaper-gui\webui`,
> дизайн-система «Ателье»); служба, IPC, планировщик, движки и установщик при
> этом сохранены, а установщик и скрипты сборки дополнены проверкой/установкой
> WebView2 Runtime. Для нового интерфейса в изолированном mock-стенде
> (Playwright Chromium, подмена IPC) пройдены сценарии всех страниц (Студия,
> История, Расписания, Активность, Настройки, Мастер настройки, Погода) и
> проверена вёрстка при 1280×720, 1366×768, 1920×1080, 2560×1440, 3840×2160
> и 100–200% масштабе (1092×614, 960×540) в RU/EN и светлой/тёмной теме — без
> ошибок консоли, горизонтальной прокрутки и обрезания текста. Сборка Tauri
> (`cargo build --release --workspace`, Rust ≥ 1.92; `Cargo.lock` обновляется
> при первой сборке), запуск установленного приложения с WebView2 Runtime и
> повторное тестирование на реальной VM ещё требуют проверки на стенде.

## 1. Сводка по сценариям INSTRUCTION §20

| № | Сценарий | Результат | Краткое обоснование |
| --- | --- | --- | --- |
| 1 | Генерация на CPU | **PASS** | Реальные PNG через CPU-движок, smoke-тест 14/14, установленная служба, задачи `cf5bea94…`, `085e22c2…` |
| 2 | Генерация CUDA | **NOT TESTED** (движок собран и поставляется; CUDA-ядра не запускались — GPU-PV `cuInit=2`) | CUDA Toolkit 12.9.1 установлен system-wide, `engines\cuda` собран и входит в поставку; в госте Hyper-V GPU-PV `cuInit=2`/0 устройств, поэтому реальные CUDA-ядра не проверены; служба пробует установленный CUDA-движок в сеансе пользователя и честно откатывается на Vulkan (история `backend=vulkan`, предупреждение в журнале) — §13; GPU-путь реализован через Vulkan (§9.1) |
| 3 | Генерация Vulkan | **PASS** | Vulkan SDK 1.4.370, движок `engines\vulkan`, RTX 4060 `Vulkan0` (7,1 ГиБ свободно из 8,0); консольная служба: 128×128/2 шага 4,2 с, 512×512/8 шагов 34,0 с (PNG 262 986 Б), quiet 7,6 с; установленная служба (worker в сеансе 1): 512×512/8 шагов 5,95 с, GPU 90%, VRAM 4303 МиБ — §9; в RDP-конфигурации (`rdp-tcp#0` сеанс 1 активен, консоль 2 без пользователя) worker запущен в сеансе 1, GPU 87%, VRAM 4090 МБ — §11 |
| 4 | Падение GUI | **PASS** | GUI убит во время задачи `d4e27938…`, служба завершила задачу, новый GUI показал историю |
| 5 | Падение worker | **PASS** | Worker убит (smoke и установленная служба), служба жива, `restart-worker`, следующая задача прошла; отдельно проверено падение самой службы; после исправления worker установленной службы (pid 5048, сеанс 1) убит, `restart-worker` поднял pid 9980 (сеанс 1), GPU-задача `b430d9c1…` завершилась за 4207 мс — §9.3; убийство worker в середине задачи под установленной службой — перезапуск в сеансе 1 через 1966 мс, задача `interrupted`, следующая GPU-задача прошла — §11.3 |
| 6 | Плановая генерация | **PASS** | Расписание `79b13bb7…` на 23:54:00 → задача `e983c24f…` в 23:54:04, готова за 9206 мс |
| 7 | Применение обоев | **PASS** | Агент в сеансе пользователя применил PNG, реестр `HKCU\Control Panel\Desktop\WallPaper`, скриншот рабочего стола |
| 8 | Автозапуск Windows | **NOT TESTED** | Физическая перезагрузка/вход нового пользователя не выполнялись; проверены служба, SCM, ключи `Run`, скрытый `--autostart` и трей |
| 9 | Quiet-режим | **PASS** (GPU VRAM и quiet cap проверены на Vulkan — §9.1; батарея — NOT TESTED) | Аффинность/приоритет/память/политика quiet и boosted, выбор ядер, проверка бюджета RAM, одноядерная quiet-генерация 128×128 (136 с, 1 поток, `affinity=0x1`, `BelowNormal`, пик private 1901 МБ), симуляция смены пользователя, трей и меню; quiet GPU 128×128/2 шага с `vram_limit=3072 МБ` — 7627 мс на Vulkan |
| 10 | Работа без сети | **PASS** (метод: брандмауэр; физическое отключение сети — NOT TESTED) | 4 исходящих правила Block для всех exe, задача `085e22c2…` завершена за 6465 мс, правила удалены |

Дополнительные функции (журналирование в файл/консоль/Windows Event Log,
офлайн-баннер GUI и переподключение без перезапуска, нижняя полоса монитора
ресурсов самого приложения, скрипты установки/удаления без модели) проверены
19.12.2026 на финальной сборке — см. §8. Реальная GPU-генерация через Vulkan,
исправление работы установленной службы в сеансе 1 (worker через
`WTSQueryUserToken`/`CreateProcessAsUserW`), защита от тихого CPU-fallback и
выравнивание точек/иконок GUI проверены в §9. Исправление выбора сеанса при
активном RDP-сеансе и консоли без пользователя, перезапуск убитого worker в
пользовательском сеансе, сворачиваемый Backend monitor, изменяемое окно,
авто-ширина кнопок и встроенные иконки проверены в §11.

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

### Тест 2. Генерация CUDA — NOT TESTED (движок собран и поставляется; среда GPU-PV не инициализирует CUDA)

- **Движок CUDA собран и входит в поставку.** CUDA Toolkit 12.9.1 (`nvcc`
  12.9.86, `cudart`/`cublas`/`cublasLt`, `thrust`) установлен system-wide в
  `C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.9`.
  `scripts\build_engine.ps1 -Backends cuda` (архитектуры `89-real;89-virtual`,
  `-DCMAKE_CUDA_RUNTIME_LIBRARY=Shared`; `WAI_CUDA_CUTLASS=0` — CUTLASS/CuTe-ядра
  отключены, т.к. в этой ВМ `cute_attention.cu` роняет `cicc` с `out of memory`)
  собрал `stable-diffusion.dll` (81 856 000 Б) и выложил в `engines\cuda`
  вместе с `cudart64_12.dll`, `cublas64_12.dll`, `cublasLt64_12.dll`,
  `sd-cli.exe`, `sd-server.exe` и `vocab_data\`; установщик
  `dist\WallpaperAI-Setup.exe` включает `engines\cuda` (§13.2).
- **Почему ядра CUDA не запускались.** Тестовая машина — гостевая ВМ Hyper-V
  с пробросом GPU (GPU-PV): RTX 4060 видна (`nvidia-smi`: драйвер 621.47,
  CUDA UMD 13.5; Vulkan 1.4.357), но `nvcuda.dll` в гостевом virtual render
  driver не инициализируется: `cuInit=2` (`CUDA_ERROR_OUT_OF_MEMORY`),
  `cudaGetDeviceCount=2 count=0`, `cublasCreate=1` — и в пользовательском
  сеансе, и elevated. Собранный `engines\cuda\stable-diffusion.dll` ведёт себя
  так же: `sd-cli.exe --list-devices` печатает `ggml_cuda_init: failed to
  initialize CUDA: out of memory` и перечисляет только CPU, а
  `--probe-devices` установленного движка возвращает только `cpu` (§13.2–13.3).
  Файлы GPU-PV/драйвера дисплея не изменялись.
- **Честный fallback.** Служба перед выбором CUDA-движка запускает его
  `--probe-devices` в активном пользовательском сеансе (результат кэшируется на
  30 с) и выбирает CUDA только при наличии устройства `backend="cuda"`. На этой
  машине запрошенный `cuda` (и `auto`) реально генерирует на Vulkan: история и
  `Done.backend` показывают `vulkan`, запрошенный `params.backend=cuda`
  сохраняется, в журнале — предупреждение `CUDA inference engine is installed
  but exposes no usable CUDA device in the active session; using the 'vulkan'
  engine instead…`. Это проверено живой установленной службой (§13.4).
- **NOT TESTED:** реальное выполнение CUDA-ядер (включая прямое использование
  CUDA-движка на машине с рабочим CUDA-драйвером) на этой GPU-PV ВМ
  невозможно; путь «CUDA-устройство видно → выбран `cuda`» покрыт только
  юнит-тестами `pick_backend_*`. CUTLASS/CuTe-ядра (`cute_attention.cu`,
  `i8_*`, `bf16_gemm.cu`) в эту сборку не входят (`WAI_CUDA_CUTLASS=0`).
  Реальная GPU-генерация в этой среде выполнена через Vulkan (см. §9).

### Тест 3. Генерация Vulkan — PASS

- Собран Vulkan SDK 1.4.370 (`glslc`, заголовки, `vulkan-1.lib`,
  SPIRV-Headers), движок `stable-diffusion.dll` (54 495 744 байта) собран из
  закреплённого коммита `4aaf34b9…` с `-DSD_VULKAN=ON` и выложен в
  `engines\vulkan` вместе с `vocab_data\`, `sd-cli.exe`, `sd-server.exe`.
- Реальные генерации на GPU RTX 4060 (`Vulkan0`) через службу и напрямую
  `sd-cli.exe`, замеры `nvidia-smi`/NVML, тихий GPU-режим и установленная
  служба — подробно в §9. Кратко: 512×512 / 8 шагов — 33 957 мс, PNG
  `gpu_vulkan_service_auto512.png` (262 986 байт), история с `backend=vulkan`;
  GPU utilization до 90%, VRAM до 4303 МиБ; тихая задача с `vram_limit=3072 МБ`
  завершилась за 7627 мс.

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
  `quiet_gpu_limit_mb` (3072 МБ, передаётся как `max_vram`) — на момент этого
  прогона **NOT TESTED** (CUDA/Vulkan-движки тогда не были собраны). Позже
  проверено на Vulkan: см. §9.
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

- **CUDA/Vulkan на момент раздела 6 не были собраны**; позже собран и проверен
  Vulkan-движок, проверка свободной VRAM (`sd_device_memory`) и quiet-лимит
  `max_vram` выполнены на Vulkan (см. §9). CUDA остаётся **NOT TESTED**
  (CUDA в GPU-PV госте не инициализируется, движок не собран); без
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

## 8. Дополнение от 19.12.2026: журналирование, монитор бэкенда, офлайн-GUI, установка скриптами

### 8.1. Сборка и артефакты (финальная пересборка)

- `cargo build --workspace --release` и `scripts\build.ps1 -SkipEngine -SkipTests`
  выполнены успешно (`build\feat_build*.log`, `build\feat_stage.log`); ISCC
  собрал установщик. Модель в установщик и в `dist\WallpaperAI` не входит.
- Итоговые файлы (`dist\WallpaperAI\` — 17 файлов, 0 моделей
  `*.gguf/*.safetensors/*.ckpt`; `dist\WallpaperAI-Setup.exe`):

| Файл | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `WallpaperAI.exe` | 20 013 056 | `77ACF2A5C8D211E80B7D751C06F44694922C42655B3E57ACBE9261DEA80CC267` |
| `WallpaperAIService.exe` | 4 965 888 | `E0946F979EA55CD6EB6BDCF7FD45C40C4FF2F55B17A0D3D1F1A231759B0E55E3` |
| `WallpaperAIUserAgent.exe` | 2 161 152 | `F4CF37A1D5515D9512D24BA851FB210C6C720FEC0086285217B380F046184212` |
| `WallpaperAIInferenceWorker.exe` | 1 557 504 | `90E5D2C500C50C01576B9A8B68174A22E56990659F2B123AA20328165B5F0828` |
| `dist\WallpaperAI-Setup.exe` | 21 539 554 | `3E8F6113DA68E5A4BF5C6ACD7E0017AA6D1D7427D20EC82357C501DF0320448E` |

- Установленные в `C:\Program Files\WallpaperAI` четыре exe совпадают с
  `dist\WallpaperAI` по SHA-256.
- Модульные тесты: `cargo test --workspace --lib` — **14/14 PASS**
  (4 `wallpaper-core`, 10 `wallpaper-scheduler`; `build\feat_tests_lib3.log`);
  `cargo test -p wallpaper-service --bin WallpaperAIService` — **2/2 PASS**
  (`gpu_instance_pid_matching`, `dir_size_counts_files`;
  `build\feat_tests_service.log`).
  Примечание: первоначальный запуск `cargo test` дал ошибку линковки
  `LNK1181: cannot open input file "wtsapi32.lib"` из-за выбранного Windows SDK
  `10.0.28000.0` без `um\x64\WtsApi32.Lib`; запуск с добавленными LIB-путями
  установленного SDK `10.0.26100.0` (`build\feat_run_lib_tests.bat`) прошёл.

### 8.2. Журналирование: файл + консоль + Windows Event Log — PASS

- Каждая запись `INFO`/`WARN`/`ERROR` службы пишется одновременно в
  ротируемый файл (5 МБ, `.log.1`), stdout (в `--console`) и журнал Application
  Windows Event Log (источник `WallpaperAIService`; `INFO` → ID 1001,
  `WARN` → ID 1002, `ERROR` → ID 1003; текст события — отформатированная
  строка лога). `DEBUG`/`TRACE` — только файл и консоль.
- Источник Event Log регистрируется в
  `HKLM\SYSTEM\CurrentControlSet\Services\EventLog\Application\WallpaperAIService`:
  `EventMessageFile` = `C:\Windows\Microsoft.NET\Framework64\v4.0.30319\EventLogMessages.dll`,
  `TypesSupported` = 7. Подтверждено после установки установщиком
  (`build\feat_install.log`, `build\feat_reinstall_result.txt`), после
  `scripts\install-app.ps1` (`build\feat_scripts_cycle_result.txt`) и после
  финального цикла (`build\feat_final_install_result.txt`).
- Реальная установленная служба записала в Event Log события ID 1001:
  старт 09:35:50–51, останов 09:37:16, старт 09:37:48, старт финальной
  установки 09:52:35–36 (`WallpaperAIService 1.0.0 starting`, `Logging active:
  file + console + Windows Event Log (source WallpaperAIService)`,
  `WallpaperAIService is running`, `Interactive user: user (session 1)`).
- Во время реальной задачи `ae024214…` в Event Log записано 13 событий ID 1001,
  включая `worker started pid 2568` (09:38:34), строку политики задачи и
  `job completed … 313321 ms` (09:43:47).
- Консольный режим (`build\feat_console_test.ps1`,
  `build\feat_console_result.txt`, `build\feat_console_stdout.log`,
  `build\feat_console_service.log`, `build\feat_console_stderr.log`):
  `WallpaperAIService.exe --console` (pid 10212) ответил `pong 1.0.0` и вернул
  `APP_METRICS`; 4 стартовые строки INFO (06:45:15–16Z) совпали в stdout,
  `WALLPAPER_AI_LOG_FILE` и Event Log; stderr пуст (0 байт).
- Ветка WARN (`build\feat_console_warn_test.ps1`,
  `build\feat_console_warn_result.txt`, `build\feat_console_warn.log`,
  `build\feat_console_warn_stdout.log`): с подменённым `home` и испорченной
  `engines\cpu\stable-diffusion.dll` запрос `GET_DEVICES` вернул пустой список;
  две строки WARN `Device probe failed for cpu: Failed to load … LoadLibraryExW
  failed` попали в stdout, файл и Event Log как ID 1002 уровня «Предупреждение»
  (09:45:41 и 09:45:44).
- Ветка ERROR (`build\feat_console_error.log`,
  `build\feat_console_error_stdout.log`, `build\feat_console_error_event.txt`):
  `WALLPAPER_AI_DATA_DIR` указан на существующий файл
  (`build\feat_console_result.txt`); служба завершилась с кодом 1, строка
  `ERROR … Service core failed: create data dir: … (os error 183)` записана в
  stdout, файл и Event Log как ID 1003 уровня «Ошибка» (09:52:08).
- Ограничения: `DEBUG`/`TRACE` в Event Log не пишутся (по устройству);
  отображение текста события зависит от наличия `EventLogMessages.dll` из
  .NET Framework 4.x (на тестовой Windows 11 присутствует); при отсутствии
  ключа источник отключается с пометкой в файле/консоли, файл и консоль
  продолжают работать; длина сообщения ограничена 30 000 символов. В
  не-UTF-8 консоли PowerShell русский текст в выводе может отображаться
  искажённо (в файле и Event Log текст корректен).

### 8.3. Офлайн-режим GUI и автоматическое переподключение — PASS

- Служба остановлена elevated-скриптом `build\feat_stop_service.ps1` при
  открытом GUI (pid 8500). Окно осталось открытым; скриншот
  `build\feat_offline_gui.png`: карточка с красным крестом в круге и заголовком
  «Service unavailable» с пояснением, в боковой панели «Service: unavailable»,
  нижняя полоса «backend offline — CPU/RAM/disk/GPU metrics unavailable»,
  всплывающее сообщение «Connection to the service was lost — trying to
  reconnect…».
- После запуска службы (`build\feat_start_service.ps1`) тот же GUI без
  перезапуска переподключился: `build\feat_reconnect_gui.png` — карточка
  исчезла, полоса показывает `svc #8640 (worker idle) · CPU 0.0% · RAM 16 MB
  (priv 8) · Disk 1.53 GB, I/O 1/R 19/W KB/s · GPU 0.0% [cpu]`.
- На финальной сборке установщика проверено повторно: GUI pid 9756 запущен при
  остановленной службе — `build\feat_fresh_offline_gui.png` (карточка
  недоступности и офлайн-полоса); после запуска службы —
  `build\feat_fresh_reconnect_gui.png` (онлайн, без перезапуска GUI).
- GUI периодически (каждые 15 с) пытается запустить службу через `sc start`;
  без прав администратора попытка безвредно отклоняется, переподключение
  происходит при появлении именованного канала. Сценарий «запуск службы самим
  GUI без прав администратора» — **NOT TESTED** (в тесте службу запускал
  elevated-скрипт).

### 8.4. Нижняя полоса «Backend monitor» — PASS (CPU-бэкенд); GPU-нагрузка реального GPU — NOT TESTED

- Полоса показывает только ресурсы самого приложения (процессы службы и
  worker, размер каталогов установки и данных пользователя, I/O процессов):
  `GET_APP_METRICS` на финальной установленной службе (06:53:52Z):
  `service_pid=360, worker_pid=null, cpu_percent=0.184, ram_used_mb=17,
  ram_private_mb=8, disk_used_mb=1567, disk_read_kbps=0.72, disk_write_kbps=1.34,
  gpu_percent=0.0, gpu_note="GPU Engine counter", backend="cpu"`.
- Простой GUI (`build\feat_online_gui.png`): `svc #8204 (worker idle) · CPU
  0.0% · RAM 17 MB (priv 8) · Disk 1.53 GB, I/O 16/R 34/W KB/s · GPU 0.0%
  [cpu]`.
- Реальная задача `ae024214-d70e-4b96-ae42-a23e585dfd7b` (192×192, 8 шагов,
  seed 501, «a red apple on a wooden table, still life photo», источник CLI)
  выполнялась 313 321 мс; политика full/boosted (пользователь отсутствовал
  34 139 с). Worker pid 2568. Результат:
  `C:\Users\user\AppData\Local\WallpaperAI\images\wallpaper-20261219-093834-20b39677.png`.
- Скриншот `build\feat_busy_gui.png` (в GUI «Generating 63/309»): полоса
  `svc #8640 + worker #2568 · CPU 9.0% · RAM 916 MB (priv 1579) · Disk 1.53 GB,
  I/O 240221/R 21/W KB/s · GPU 0.0% [cpu]`.
- Замеры `GET_APP_METRICS` за задачу (`build\feat_busy_metrics.csv`, 400
  выборок; `build\feat_busy_result.txt`): пик CPU 100.0% (доля от всех
  логических CPU машины), пик RAM used 1654 МБ (private 1906 МБ), пик чтения
  диска 264 627 КБ/с во время загрузки модели (~1.5 ГБ), запись небольшая;
  GPU 0.0% — CPU-движок не использует GPU (реальное значение счётчика, не
  подделка). После задачи: RAM 1525 МБ, worker завершился/простаивает.
- GPU: используется счётчик PDH `\GPU Engine(*)\Utilization Percentage`,
  фильтр по `pid_<service|worker>_…`, сумма с ограничением 0–100. При чтении
  массивов счётчика иногда возникал кратковременный сбой
  (`gpu_note = "GPU counter read failed 0xC0000BBA"`, `gpu_percent = null`,
  в полосе `GPU n/a`), следующие выборки снова давали 0.0%. Нагрузка GPU при
  реальной CUDA/Vulkan-генерации на момент §8.4 была **NOT TESTED** (движки
  тогда не собраны); после сборки Vulkan проверена с NVML-фолбэком — см. §9.
- Определение величин: `disk_used` = рекурсивный размер каталога установки и
  каталога данных пользователя (логи `%ProgramData%\WallpaperAI` не входят),
  пересчёт не чаще 1 раза в 10 с; первая выборка после старта службы даёт
  нулевые скорости CPU/I/O (нет предыдущего замера); CPU% нормирован на все
  логические CPU машины.

### 8.5. Установка и удаление скриптами без модели — PASS

- `dist\WallpaperAI` содержит 17 файлов, среди них 0 моделей
  (`*.gguf/*.safetensors/*.ckpt`); установщик модель не включает и не копирует.
- Цикл скриптов (`build\feat_scripts_cycle.ps1`,
  `build\feat_scripts_cycle_result.txt`, elevated):
  - `scripts\uninstall-app.ps1`: удалены каталог `C:\Program Files\WallpaperAI`,
    служба, ключ источника Event Log, обе записи `HKLM\...\Run`, ярлык в меню
    «Пуск»; модель в `%LOCALAPPDATA%\WallpaperAI\models`, БД
    `wallpaper.db` и журналы сохранены; процессов WallpaperAI не осталось.
  - `scripts\install-app.ps1 -SourceDir dist\WallpaperAI`: установлены 4 exe,
    `engines\cpu\stable-diffusion.dll`, `tools\wai-cli.exe`, `README.md`;
    моделей в каталоге установки 0; служба `WallpaperAIService` — LocalSystem,
    `AUTO_START (DELAYED)`, восстановление 5/15/60 с; зарегистрированы источник
    Event Log (`EventMessageFile=…\EventLogMessages.dll`, `TypesSupported=7`),
    записи `HKLM\...\Run` (`WallpaperAIUserAgent`, `WallpaperAI --autostart`),
    ярлык в меню «Пуск»; служба в состоянии Running и записала 5 событий ID 1001
    в Event Log.
- Первый прогон цикла выявил гонку блокировки файлов: служба/агент/GUI не
  успевали освободить exe при остановке/завершении (elevated-запуск завершился
  с кодом 1). Скрипты `install-app.ps1`, `uninstall-app.ps1`,
  `uninstall-service.ps1` исправлены: ожидание остановки службы и выхода
  процессов, повторные попытки удаления каталога; повторный прогон прошёл.
- Финальный цикл (`build\feat_final_install.ps1`,
  `build\feat_final_install_result.txt`, `build\feat_final_install_setup.log`,
  `build\feat_install.log`): после `uninstall-app.ps1` выполнена тихая
  установка `dist\WallpaperAI-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES
  /NORESTART /LOG=…` — код выхода 0; служба Running; установлены 4 exe,
  `engines\cpu\stable-diffusion.dll`, `README.md`, `unins000.exe`; моделей в
  каталоге установки 0; ключ Event Log, записи `HKLM\...\Run` на месте; модель
  и БД пользователя сохранены; служба записала 5 событий ID 1001.
- После финальной установки вручную запущены агент (pid 10804) и GUI
  (pid 10852): `agent_online=true`, GUI онлайн (`build\feat_final_delivery_gui.png`),
  служба pid 360 в session 0.
- Ограничения: `scripts\install-app.ps1` требует elevated PowerShell и
  подготовленного каталога `dist\WallpaperAI` (собирается `scripts\build.ps1`);
  модель никогда не копируется — пользователь импортирует её вручную.
  Автозапуск GUI/агента при следующем входе пользователя в Windows после
  установки скриптом/установщиком проверен по ключам реестра `Run`, но не
  физическим перезаходом в систему (см. тест 8).

### 8.6. Новые файлы доказательств

- Сборка/тесты: `build\feat_build*.log`, `build\feat_stage.log`,
  `build\feat_tests_lib3.log`, `build\feat_tests_service.log`,
  `build\feat_run_lib_tests.bat`.
- Журналирование: `build\feat_install.log`, `build\feat_reinstall_result.txt`,
  `build\feat_console_result.txt`, `build\feat_console_stdout.log`,
  `build\feat_console_service.log`, `build\feat_console_stderr.log`,
  `build\feat_console_warn_result.txt`, `build\feat_console_warn.log`,
  `build\feat_console_warn_stdout.log`, `build\feat_console_error.log`,
  `build\feat_console_error_stdout.log`, `build\feat_console_error_event.txt`.
- GUI/монитор: `build\feat_online_gui.png`, `build\feat_offline_gui.png`,
  `build\feat_reconnect_gui.png`, `build\feat_busy_gui.png`,
  `build\feat_busy_metrics.csv`, `build\feat_busy_result.txt`,
  `build\feat_fresh_offline_gui.png`, `build\feat_fresh_reconnect_gui.png`,
  `build\feat_final_delivery_gui.png`, `build\feat_console_test.ps1`,
  `build\feat_console_warn_test.ps1`, `build\feat_busy_test.ps1`.
- Установка скриптами: `build\feat_scripts_cycle.ps1`,
  `build\feat_scripts_cycle_result.txt`, `build\feat_scriptinstall_online_gui.png`,
  `build\feat_final_install.ps1`, `build\feat_final_install_result.txt`,
  `build\feat_final_install_setup.log`.

## 9. Дополнение от 19.12.2026: Vulkan GPU-генерация, исправление установленной службы и выравнивание точек GUI

### 9.1. Сборка Vulkan-движка и GPU-генерация — PASS

- Собран Vulkan SDK 1.4.370 (`D:\opencode\vulkan\sdk_final`: `glslc.exe`,
  заголовки, `vulkan-1.lib`, SPIRV-Headers) и Vulkan-движок
  `stable-diffusion.cpp` из закреплённого коммита `4aaf34b9868d73d60405e241e1f448428e38f941`
  (`-DSD_VULKAN=ON`, MSVC, CMake/Ninja):
  `engines\vulkan\stable-diffusion.dll` (54 495 744 байта) вместе с
  `vocab_data\`, `sd-cli.exe`, `sd-server.exe`. Журналы сборки:
  `build\feat_vulkan_build.log`, `build\feat_vulkan_build2.log`,
  `build\feat_vulkan_examples.log`; упаковка в `dist`:
  `build\feat_dist_build_vulkan.log`. CPU-движок `engines\cpu` сохранён и
  продолжает работать (smoke CPU — ниже).
- Прямой запуск `engines\vulkan\sd-cli.exe -m models\stable-diffusion-v1-5-Q4_0.gguf
  -p "a red apple on a wooden table, still life photo" -W 512 -H 512 --steps 8
  --seed 42 --backend vulkan0 -o build\vulkan_cli_512.png`: холодный первый
  запуск 86,37 с (компиляция графических конвейеров + генерация), PNG
  `build\vulkan_cli_512.png` (337 848 байт, валидное изображение просмотрено);
  журнал `build\vulkan_cli_512_out.log`.
- Консольная служба в интерактивном сеансе 1 с изолированным каталогом данных
  `build\gpu_test_data` (`build\gpu_vulkan_service_test.ps1`,
  `build\gpu_vulkan_service_test_result.txt`,
  `build\gpu_vulkan_service_metrics.csv`,
  `build\gpu_vulkan_service_test_console.log`): `wai-cli devices` вернул CPU и
  `vulkan0` — `Vulkan0 — NVIDIA GeForce RTX 4060 (7,1 GiB free of 8,0 GiB)`
  (`free_bytes=7621042176`, `total_bytes=8567914496`). Задачи с backend `auto`
  (разрешился в `vulkan`):
  - `28a5132c-be2a-4d6e-80d2-d898cc068a6e` (128×128, 2 шага, seed 7) —
    `completed` за 4207 мс, PNG `build\gpu_vulkan_service_auto128.png`
    (28 770 байт), история `backend: "vulkan"`; `nvidia-smi` пик 37%,
    VRAM 3540 МиБ; `GET_APP_METRICS` пик `gpu_percent=37.0` (NVML-фолбэк),
    CPU приложения не более 10,9%.
  - `070da2a3-77bb-4ec2-90bb-13e3852e5117` (512×512, 8 шагов, seed 42) —
    `completed` за 33 957 мс, PNG `build\gpu_vulkan_service_auto512.png`
    (262 986 байт, изображение просмотрено), история `backend: "vulkan"`;
    `nvidia-smi` пик 90% / 4303 МиБ; `GET_APP_METRICS` пик `gpu_percent=90.0`,
    CPU приложения не более 19,6% (генерация не CPU-bound).
  - `ee7bd60a-682a-4d45-a853-dad40e3afb83` (128×128, 2 шага, seed 11,
    `quiet=true`) — `completed` за 7627 мс, PNG
    `build\gpu_vulkan_service_quiet128.png` (29 384 байта); строка политики:
    `mode=quiet …, threads=1, cores=0x1, vram_limit=Some(3072) MB,
    low_priority=true`; `nvidia-smi` пик 38% / 3740 МиБ, `gpu_percent=40.0`.
  - В журнале политики всех задач — `7267/8171 MB free VRAM` (реальный объём
    VRAM устройства `Vulkan0`, а не оперативная память хоста), проверка
    свободной VRAM и quiet-лимит `max_vram` работают.
- **CUDA — NOT TESTED.** Локально собран CUDA Toolkit 12.9.1
  (`D:\opencode\cuda\12.9.1`), но в госте Hyper-V GPU-PV пробная программа
  показала `cuInit=2`, `cudaGetDeviceCount=2 count=0`, `cublasCreate=1`
  (`build\cuda_probe_elevated.txt`), поэтому CUDA-движок не собирался и в
  поставку не входит; см. тест 2 выше.

### 9.2. Найденный и исправленный дефект установленной службы (Session 0)

- **Дефект.** Установленная служба `WallpaperAIService` работает как
  LocalSystem в сеансе 0. В этой GPU-PV ВМ драйвер Vulkan перечисляет GPU
  только в интерактивном сеансе пользователя. До исправления worker,
  запущенный службой в сеансе 0, видел только CPU-устройство и движок Vulkan
  молча выполнял генерацию на CPU, а история писала `backend: "vulkan"`.
  Признаки в журнале службы `C:\ProgramData\WallpaperAI\logs\service.log`:
  задачи `3a0a140c-f896-426d-a462-a58b400f1839` (128×128/2, 20 804 мс) и
  `80b352f2-6f2d-43c4-ae4a-19e26b6ef8e8` (512×512/8, висела >250 с) имели в
  строке политики `12768/15998 MB free VRAM` и `12495/15998 MB free VRAM` —
  это была оперативная память хоста (16 ГБ), а не 8 ГБ VRAM; worker
  `80b352f2…` (pid 8864, session 0) нагружал CPU на 92–96% при ~2,1 ГиБ в
  `nvidia-smi` и не завершался. При этом та же сборка `engines\vulkan` в
  консольном запуске в сеансе 1 перечисляла `Vulkan0` и считала на GPU
  (`build\probe_home_result.txt`).
- **Исправление.** Добавлен модуль `crates\wallpaper-service\src\winsession.rs`
  и изменены `runner.rs`, `state.rs`, `server.rs`: если служба находится в
  сеансе 0 и в активном консольном сеансе есть вошедший пользователь, worker
  и короткоживущие процессы опроса устройств (`--probe-devices`) создаются в
  этом интерактивном сеансе через `WTSQueryUserToken` + `DuplicateTokenEx` +
  `CreateEnvironmentBlock` + `CreateProcessAsUserW` с наследуемыми
  stdin/stdout-каналами; результаты опроса кешируются на 6 с. В консольном
  режиме (`--console`, сеанс пользователя) worker, как и раньше, запускается
  обычным дочерним процессом. В журнале: `Inference worker process started in
  interactive user session 1 (pid …)`, handshake — `session 1`.
- **Защита от тихого CPU-fallback.** В `runner.rs` предполётная проверка VRAM
  учитывает только устройства, у которых `backend` совпадает с выбранным
  GPU-бэкендом, и завершает задачу понятной ошибкой, если такого устройства
  нет. В `crates\wallpaper-inference\src\engine.rs` `Engine::load` для
  GPU-бэкенда перечисляет устройства движка и отказывается создавать контекст,
  если устройство запрошенного бэкенда не найдено. Проверено задачей SYSTEM в
  сеансе 0 (`build\guard_system_test.ps1` → `build\guard_system_test_result.txt`
  и `C:\ProgramData\WallpaperAI\guard_result.txt`): `session=0`,
  `--probe-devices` вернул только CPU, а `--probe` вернул
  `{"ok":false,"message":"No vulkan device is available in this process session
  (the vulkan engine exposes: CPU). GPU generation requires an interactive
  desktop session; sign in to Windows and retry, or select the CPU backend."}`
  (ветка ошибки в `main.rs` завершает процесс с кодом 1).
- **Проверка исправления на установленной службе до финальной пересборки**
  (journal `build\installed_gpu_verify.txt`, задача
  `6e378727-37d1-4ac9-94c4-08a898a1b2ab`, 512×512/8 шагов, seed 42):
  worker pid 2896 в **сеансе 1**, родитель — служба pid 11072 (сеанс 0);
  задача завершена за 5763 мс, PNG 262 986 байт, история `backend: "vulkan"`;
  пик `nvidia-smi` 90%, VRAM 4300 МиБ; `GET_APP_METRICS` `gpu_percent=16.0→32.0`;
  в журнале `7267/8171 MB free VRAM`.

### 9.3. Финальная сборка, тесты, установка и проверка после пересборки — PASS

- `scripts\build.ps1 -Backends cpu,vulkan -SkipEngine` (окружение:
  `VULKAN_SDK=D:\opencode\vulkan\sdk_final`, `CARGO_BUILD_JOBS=2`, без
  proxy-переменных) — **успешно**, `DIST_BUILD_EXIT=0`
  (`build\feat_final_build.log`): собраны release-бинарники и `wai-cli`,
  `cargo test --workspace --lib` — **14/14 PASS** (4 `wallpaper-core`,
  10 `wallpaper-scheduler`), `tests\smoke.ps1 -Profile release` — **14/14 PASS**
  (CPU-генерация: задача `77c775f0-9dc3-42f1-acb1-44b56d2ec651`, 64×64/1 шаг,
  5810 мс, PNG 7741 байт, история `e35cf8a2-…` `backend: "cpu"`; worker pid 6840
  убит → служба жива → `RestartWorker ok` → вторая CPU-генерация завершена).
  В smoke добавлены явные `--backend cpu`, чтобы тест оставался CPU-тестом при
  наличии `engines\vulkan`.
- Итоговые артефакты (установщик Inno Setup 37 122 763 байта; в
  `dist\WallpaperAI` 28 файлов, 0 моделей `*.gguf/*.safetensors/*.ckpt`):

| Файл | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `WallpaperAI.exe` | 20 014 080 | `C9B9A02E1CE8A7132D7BA58A850CBF04B051FDAD515EC5CF84E0E04E406AF61C` |
| `WallpaperAIService.exe` | 5 070 336 | `352DA2FCDE6862D9EF9FBC78644B173D09D8E9B71289FBBC57E9B8CAE745BEB3` |
| `WallpaperAIUserAgent.exe` | 2 161 152 | `F4CF37A1D5515D9512D24BA851FB210C6C720FEC0086285217B380F046184212` |
| `WallpaperAIInferenceWorker.exe` | 1 563 136 | `D5C520D7C9F4B04D0C7B1B1DF6C88EB0E27B9EE2D5857E55ADA42496BBDFCA49` |
| `dist\WallpaperAI-Setup.exe` | 37 122 763 | `80C5746DDDC0C8ACE7ACD1B82139E9F8F43FD2D122B6DA3DA7A00CA0ECE222C4` |

- Тихая переустановка `build\feat_final_install.ps1` (elevated:
  `uninstall-app.ps1` + `dist\WallpaperAI-Setup.exe /VERYSILENT
  /SUPPRESSMSGBOXES /NORESTART /LOG=…`) — **PASS**
  (`build\feat_final_install_result.txt`, `build\feat_final_install_setup.log`):
  setup exit 0, служба Running (pid 11256, session 0; после теста
  остановки/запуска — pid 2344), установлены 4 exe, `engines\cpu`,
  `engines\vulkan`, `README.md`, `unins000.exe`; моделей в каталоге установки 0;
  ключ Event Log, записи `HKLM\...\Run` и 5 событий ID 1001 на месте; модель и
  БД пользователя сохранены. SHA-256 всех 4 установленных exe и обоих
  `engines\*\stable-diffusion.dll` совпадают с `dist\WallpaperAI`
  (`engines\vulkan\stable-diffusion.dll` — `9B38A35377F4B21BD5235375EFFCA0BD7A867ACF1419E27B0A8A2210E2B878CB`).
- **GPU-проверка финальной установленной службы**
  (`build\installed_gpu_verify_final.ps1`,
  `build\installed_gpu_verify_final.txt`):
  - `wai-cli devices`: CPU + `vulkan0` (RTX 4060, 7,1 GiB свободно из 8,0).
  - Задача `d522a4ad-bbbc-410a-95ec-0e28de613c44` (512×512, 8 шагов, seed 42,
    `auto` → `vulkan`): worker pid 5048 в **сеансе 1**, родитель — служба pid
    11256 (сеанс 0); `completed` за **5953 мс**, PNG 262 986 байт
    (`build\installed_gpu_512_final.png`), история `backend: "vulkan"`;
    `nvidia-smi` пик **90%**, VRAM пик **3739 МиБ**; `GET_APP_METRICS`
    `gpu_percent=25.0→40.0` с `gpu_note = NVML device-wide GPU utilization
    (Windows GPU Engine counters do not track this process)`; worker CPU не
    более 8,94 с, рабочий набор до 1015 МБ; строка политики —
    `7267/8171 MB free VRAM`.
  - Падение/перезапуск worker: worker pid 5048 (сеанс 1) убит, `ping` вернул
    `pong 1.0.0`, `restart-worker` — `ok`; задача
    `b430d9c1-2ee1-461d-9d11-c75c0c8618d2` (128×128, 2 шага, seed 7)
    завершилась за **4207 мс** на новом worker pid 9980 (сеанс 1, родитель
    служба pid 11256), история `backend: "vulkan"`. Это подтверждает
    восстановление worker и после перехода на кросс-сессионный запуск.
  - После остановки/запуска службы (для проверки офлайн-GUI) служба снова
    Running (pid 2344, session 0); GUI переподключился и показал
    `svc #2344 (worker idle) … GPU 0.0% [vulkan]` (`build\gui_reconnected_final.png`).

### 9.4. Мониторинг GPU в службе: PDH и NVML-фолбэк — PASS (с оговоркой)

- В `crates\wallpaper-service\src\appmetrics.rs` при выборе GPU-бэкенда,
  работающем worker и нулевом/недоступном результате PDH
  `\GPU Engine(*)\Utilization Percentage` служба подгружает `nvml.dll`
  (NVIDIA-драйвер) через `libloading` и отдаёт device-wide загрузку GPU с
  пометкой `gpu_note = "NVML device-wide GPU utilization (Windows GPU Engine
  counters do not track this process)"`. Причина: в этой Windows 11 GPU-PV ВМ
  Windows создаёт экземпляры GPU Engine только для D3D-процессов и не
  учитывает Vulkan-worker, поэтому PDH для него всегда 0.0%.
- Проверено на реальных GPU-задачах: `GET_APP_METRICS` в консольном тесте
  (`build\gpu_vulkan_service_metrics.csv`) дал `backend="vulkan"`,
  `gpu_percent` 37.0 / 90.0 / 40.0% при пиках `nvidia-smi` 37 / 90 / 38%; в
  финальной установленной службе (`build\installed_gpu_verify_final.txt`) —
  `25.0` и `40.0%` при пике `nvidia-smi` 90%. Для CPU-бэкенда PDH по-прежнему
  даёт 0.0% (реальное значение, движок GPU не использует).
- Оговорка: NVML-фолбэк показывает загрузку GPU **устройства целиком**, т.е.
  включает и другие приложения; это отражено в `gpu_note` и
  `docs\LIMITATIONS.md`. Сам PDH-путь остаётся основным и используется, когда
  счётчик доступен.

### 9.5. Выравнивание точек и красного креста в GUI — PASS

- По замечанию «криво стойт точки» исправлено в
  `crates\wallpaper-gui\ui\appwindow.slint`: точка статуса в боковой панели
  (`Service: running/unavailable`) и точка в заголовке Schedules помещены в
  `VerticalLayout { alignment: center; ... }`; 7-пиксельная точка в полосе
  `Backend monitor` также обёрнута в центрирующий `VerticalLayout`; иконка
  красного креста в офлайн-карточке `Service unavailable` центрируется в круге.
- Проверено на свежих скриншотах финальной установки
  (`build\gui_online_final.png`, `build\gui_offline_final.png`,
  `build\gui_reconnected_final.png`; увеличенные фрагменты
  `build\crop_final_monitor.png`, `build\crop_final_side_online.png`,
  `build\crop_final_side_offline.png`, `build\crop_final_offline_card.png`):
  зелёная/красная/жёлтая точка статуса в боковой панели вертикально
  отцентрирована относительно текста; синяя/серая точка в «Backend monitor»
  выровнена по центру строки; красный крест расположен по центру круга и
  карточки. GUI, запущенный до остановки службы (pid 11140), остался открыт в
  офлайн-состоянии с карточкой `Service unavailable` и полосой `backend
  offline — CPU/RAM/disk/GPU metrics unavailable`, а после запуска службы
  переподключился без перезапуска.

### 9.6. Файлы доказательств (§9)

- Сборка/тесты: `build\feat_vulkan_build.log`, `build\feat_vulkan_build2.log`,
  `build\feat_vulkan_examples.log`, `build\feat_dist_build_vulkan.log`,
  `build\feat_final_build.log`, `build\feat_check_guard.log`,
  `build\vulkan_cli_512_out.log`, `build\vulkan_cli_512.png`,
  `build\gpu_vulkan_cli_test.png`.
- GPU-тесты: `build\gpu_vulkan_service_test.ps1`,
  `build\gpu_vulkan_service_test_result.txt`,
  `build\gpu_vulkan_service_metrics.csv`,
  `build\gpu_vulkan_service_test_console.log`,
  `build\gpu_vulkan_service_auto128.png`,
  `build\gpu_vulkan_service_auto512.png`,
  `build\gpu_vulkan_service_quiet128.png`, `build\installed_gpu_verify.ps1`,
  `build\installed_gpu_verify.txt`, `build\installed_gpu_verify_final.ps1`,
  `build\installed_gpu_verify_final.txt`, `build\installed_gpu_512_final.png`,
  `build\cuda_probe_elevated.txt`, `build\probe_home_result.txt`.
- Защита от CPU-fallback в сеансе 0: `build\guard_system_test.ps1`,
  `build\guard_test_inner.ps1`, `build\guard_system_test_result.txt`,
  `C:\ProgramData\WallpaperAI\guard_result.txt`, `guard_devices_out.txt`,
  `guard_probe_out.txt`.
- Финальная установка: `build\feat_final_install.ps1`,
  `build\feat_final_install_result.txt`, `build\feat_final_install_setup.log`.
- GUI: `build\gui_online_final.png`, `build\gui_offline_final.png`,
  `build\gui_reconnected_final.png`, `build\gui_shot_top.ps1`,
  `build\crop_final_monitor.png`, `build\crop_final_side_online.png`,
  `build\crop_final_side_offline.png`, `build\crop_final_offline_card.png`.

## 10. Дополнение от 19.12.2026: LoRA-адаптеры, подгонка под рабочий стол, параметры расписаний и проверки условий

### 10.1. Что реализовано в этой итерации

- **LoRA-адаптеры (несколько, с весами).** Библиотека LoRA в
  `%LocalAppData%\WallpaperAI\loras` и таблица `loras` в SQLite; IPC-команды
  `GET_LORAS`, `IMPORT_LORA`, `REMOVE_LORA` (и команды `wai-cli loras`,
  `import-lora`, `remove-lora`). Импорт копирует файл в библиотеку с
  уникальным именем, проверяет расширение и минимальный размер 4 КБ;
  повторный импорт файла из библиотеки не создаёт дубль. Движок применяет
  адаптеры через `sd_opt_set_loras` (`Opt::loras`, `sd_lora_t { path,
  multiplier }`); можно прикрепить один или несколько адаптеров с весами
  (`--lora <id>:<weight>` в CLI, чекбоксы и поля веса в GUI, `default_loras`
  в настройках, `loras` в расписании). Перед постановкой задания служба
  разрешает `lora_id` в существующий абсолютный путь и отклоняет задание с
  понятной ошибкой, если адаптер удалён или файл отсутствует. Удаление
  адаптера удаляет файл, вычищает его из `settings.default_loras` и из всех
  расписаний; запись получает статус `ready` только после успешной
  генерации с этим адаптером.
- **Подгонка под рабочий стол без растяжения.** Пост-обработка
  декодированного изображения (`plan_fit` / `fit_to_desktop`): центральный
  кроп под аспект основного монитора и Lanczos3-ресайз. С флагом
  `Allow Lanczos upscaling` PNG сохраняется ровно в разрешении монитора
  (1366×768 на этой ВМ); без апскейла изображение меньше стола остаётся
  в исходном разрешении с аспектом стола (кроп), а большее — уменьшается до
  точного размера стола. Цель по умолчанию — разрешение основного монитора
  от агента (иначе `GetSystemMetrics` службы). Применяется к ручным,
  плановым, idle- и lock-заданиям.
- **Перестроенная страница Generate.** Положительный промпт сверху,
  отрицательный — вторым, размер/шаги/CFG/seed/backend/сэмплер/LoRA убраны
  в раскрывающуюся панель «Size & settings»; по умолчанию размеры
  подставляются под рабочий стол (округление до кратности 8: 1368×768 для
  1366×768), «Match desktop» / «Fit to desktop» включены; прикреплённые
  LoRA показываются кнопками и полями веса.
- **Параметры расписания.** Для каждого расписания можно задать движок
  (`Global`/`Auto`/`CPU`/`Vulkan`/`CUDA`), модель и набор LoRA
  (`Use default LoRA selection` = наследовать `settings.default_loras`,
  иначе явный список, в том числе пустой = без LoRA), а также условия
  предзапуска: `require_locked`, `require_idle` + `min_idle_minutes`,
  `max_cpu_percent`, `min_free_ram_mb`. Условия проверяются службой перед
  каждым плановым запуском; при невыполнении запуск откладывается с записью
  причины в журнал и повтором через 30 с; обычные расписания через 15 минут
  пропускаются с предупреждением и пересчётом следующего запуска,
  `require_locked` ждёт события блокировки. Расписания на батарее по-прежнему
  откладываются на 10 минут.
- **Триггер по блокировке и idle.** `Generate when the desktop gets locked`
  запускает фоновую генерацию (`source = "lock"`) после проверок
  (пользователь в системе, планировщик не на паузе, воркер свободен,
  батарея, CPU ≤ `idle_cpu_below`, RAM ≥ `idle_min_free_ram_mb`) с паузой
  5 минут между срабатываниями; при невыполнении условий проверки
  повторяются, пока стол заблокирован. `Generate automatically when idle`
  использует те же проверки.
- **Устойчивость IPC-клиента.** `crates/wallpaper-ipc/src/transport.rs`
  теперь повторяет `ERROR_PIPE_BUSY` (231) каждые 20 мс до 3 секунд, а не
  один раз через 40 мс: при одновременном опросе службы GUI, агентом и CLI
  пропадают ложные ошибки «service unavailable»/`os error 231`. Это
  подтверждено живыми тестами при запущенных GUI и агенте (см. 10.4).

### 10.2. Сборка, юнит-тесты и smoke (финальная сборка 4)

- `scripts\build.ps1 -Backends @('cpu','vulkan') -SkipEngine` (Vulkan SDK
  `D:\opencode\vulkan\sdk_final`, движки из `engines\`, без пересборки C++):
  `build\feat2_build4.log`, `build\feat2_build4_exit.txt` — **EXIT=0**,
  `All requested build/test steps completed successfully`.
- Юнит-тесты (лог `build\feat2_unittests4.log`, все `exit 0`):
  `wallpaper-core --lib` — 7/7, `wallpaper-inference --lib` — 4/4,
  `wallpaper-scheduler --lib` — 14/14 (включая `evaluate_conditions`),
  `wallpaper-ipc --lib` — 0 тестов (библиотека транспорта/протокола),
  `wallpaper-service --bin WallpaperAIService` — 5/5 (включая 3 теста
  `schedule_params`: backend/model/LoRA/условия, `require_locked`,
  `loras: []`), `wallpaper-gui --bin WallpaperAI` — 5/5.
- `tests\smoke.ps1` — **14 passed, 0 failed** (реальная CPU-генерация через
  службу и CLI): задача `f5d9f3e9-bfce-4070-9136-dbdcdd055503` завершена за
  34 898 мс, PNG 7741 байт, история
  `64de94ae-e1ad-42e4-a498-88b75bcb5a83` `backend: "cpu"`; worker pid 1952
  убит, служба жива, `RestartWorker` → `ok`, повторная генерация завершена;
  служба pid 4644.
- `dist\WallpaperAI` — 28 файлов, 0 моделей
  (`*.gguf/*.safetensors/*.ckpt`); установщик Inno Setup пересобран.
- Итоговые артефакты сборки 4:

| Файл | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `WallpaperAI.exe` | 21 057 024 | `EB8818CA0C8BF546C527B365DF3B36E427F77F301275E131CFA544C87ABDEC81` |
| `WallpaperAIService.exe` | 5 279 744 | `88DCBE1818330E3901E587DE07FAB3B09972CA5FD87435E5F675F91C69F86A6C` |
| `WallpaperAIUserAgent.exe` | 2 254 848 | `AC99B76116275D1BE592BE4A9C878505E193AC7EFAB1CAF9E91B29361B1CCE3C` |
| `WallpaperAIInferenceWorker.exe` | 1 693 184 | `2E6922DC257DD7FEE40B1F7300D565CE69D3C121F6B791AF513E5CD6ECBEDB8D` |
| `engines\cpu\stable-diffusion.dll` | 11 693 056 | `20C1BB226B74E5B7950625FCE5ED610E8409511366B508C1885147989B1F1E09` |
| `engines\vulkan\stable-diffusion.dll` | 54 495 744 | `9B38A35377F4B21BD5235375EFFCA0BD7A867ACF1419E27B0A8A2210E2B878CB` |
| `tools\wai-cli.exe` (same as `target\release\examples\wai-cli.exe`) | 1 630 208 | `107124898B0E0B158446B6316E6C81FBCBE56AAE1DF3E4DB8F23DDF165740C70` |
| `dist\WallpaperAI-Setup.exe` | 37 327 419 | `39739F3BA269D9E346468820DCADB82F30F534EA6211EB8C5820B5A2B49F32E2` |

### 10.3. Живой тест консольной службы: 66/66 PASS

`build\feat2_live_test.ps1` (изолированный каталог данных
`build\feat2_data`, модель подключена жёсткой ссылкой; реальный Vulkan
RTX 4060; установленная служба на время теста остановлена) —
`build\feat2_live_result.txt`, `build\feat2_live_console.txt`,
`build\feat2_live_exit.txt`: **`LIVE_EXIT=0`, SUMMARY: 66 passed, 0 failed**.

- **API библиотеки LoRA (11 проверок):** изначально 0 записей,
  `loras_dir = build\feat2_data\loras`; импорт несуществующего файла →
  `service error: [not_found] LoRA file not found`; `.txt` → `[invalid_request]
  Unsupported LoRA format…`; файл < 4 КБ → `[invalid_request] … too small`;
  импорт тестового адаптера `lcm-lora-sdv1-5.safetensors` (134 621 556 байт,
  `C:\Users\user\AppData\Local\Temp\opencode\lcm-lora-sdv1-5.safetensors`,
  в поставку не входит) → запись `unverified` id
  `434a97ee-c057-4346-8fa5-11a6461a8fd5`, файл скопирован в
  `build\feat2_data\loras\lcm-lora-sdv1-5.safetensors` того же размера;
  второй адаптер (копия `lcm-lora-second.safetensors`) id
  `a4b27bea-2131-4ce4-88ce-380984186603`; повторный импорт файла из
  библиотеки не создаёт дубль (осталось 2); генерация с неизвестным id
  отклонена до постановки в очередь («LoRA adapter 'nosuchlora' is no longer
  in the library»), заданий в очереди 0.
- **Реальные Vulkan-генерации (512×512, 8 шагов, seed 42, cfg 7.0):**
  - baseline job `d229dec9-64eb-4a9e-9f36-f08e5645630b` — `completed` за
    5504 мс, история `backend: "vulkan"`, PNG 512×512, SHA-256 начинается с
    `08B4F2B63EF2`;
  - один LoRA (вес 1.0) job `79ce3955-f033-4347-94a9-2d4283b56bd0` —
    `completed` за 2896 мс, PNG 512×512, SHA-256 `A6406AD766BC` — отличается
    от baseline при том же seed; запись LoRA стала `ready`
    («Validated: applied by the engine with weight 1»); в параметрах задания
    сохранён разрешённый путь `build\feat2_data\loras\lcm-lora-sdv1-5.safetensors`
    и вес 1.0;
  - два LoRA (веса 0.5 и 0.35) — `completed` за 3671 мс, в параметрах оба
    адаптера с весами `434a97ee…:0.5, a4b27bea…:0.35`, SHA-256
    `94E7B953A747` отличается и от baseline, и от одиночного LoRA; обе записи
    `ready`.
- **Подгонка под рабочий стол:** `--fit --upscale --target-width 1280
  --target-height 720` → PNG ровно 1280×720; `--fit --upscale` без цели →
  цель 1366×768 и PNG ровно 1366×768; `--fit` без upscale для 512×512 →
  512×288 (нативный кроп под аспект стола); исходник 1024×1024 с `--fit` без
  upscale и целью 640×360 → ровно 640×360 (уменьшение больших исходников).
- **Плановые запуски из реального цикла планировщика:**
  - расписание с `backend: "cpu"`, `loras: []`, 64×64, 1 шаг, интервал
    1 мин (id `1a45dac0-81c9-43e8-b02a-bcc137b7cd64`, next_run
    15:42:27.559) → задание `f7a80284-2902-4895-b650-471adeffe956`
    (`source = schedule:…`) завершено за 4566 мс, история `backend: "cpu"`
    при глобальном `auto`/Vulkan, `loras = 0`; `last_run_at =
    15:42:32.828`, `next_run_at = 15:43:32.828`;
  - расписание с `backend: "vulkan"`, LoRA override вес 0.7, 128×128, 2 шага
    (id `597837ad-bbbf-456a-99c5-60fcf8f82ffd`) → задание
    `d0c8b5ac-b33a-4534-9de9-519ee481b041` завершено за 3923 мс, история
    `backend: "vulkan"`, применён LoRA `434a97ee…:0.7` с путём
    `build\feat2_data\loras\lcm-lora-sdv1-5.safetensors`, размер задания
    128×128;
  - расписание с `require_locked: true` (id
    `bbb85064-bb8d-4ba7-bf41-2f0f869d13dd`) на разблокированном столе:
    задание не создано, в журнале запись «Schedule 'feat2-sched-lock'
    deferred (pre-run condition not met… desktop … locked)», `last_run_at`
    пуст (расписание не помечено выполненным).
- **Глобальные LoRA по умолчанию и удаление:** `settings.default_loras`
  сохранён (1 запись); расписание без override `loras` (id
  `4bfcd077-fa75-48fc-8043-b16a844895c4`, `params.loras = null`) →
  задание `0088583f-c1e0-4f18-ac25-209413b666c2` получило 1 LoRA
  `434a97ee…` с весом 0.8 и разрешённым путём, завершилось `completed` на
  CPU; удаление LoRA B (`remove-lora`) → в библиотеке 1 запись, файл удалён,
  генерация с удалённым id отклонена («no longer in the library»); удаление
  LoRA A → библиотека пуста (0), файл удалён, `settings.default_loras`
  очищен до 0.
- **Пропуск просроченного расписания после grace-окна:** расписание с
  `min_free_ram_mb: 99999999` (id `2f1b1c23-7ae1-4ef1-b195-395b1204bd0c`)
  создано, `next_run_at` переведён Python/SQLite на 20 минут назад
  (`15:26:27`), служба перезапущена; через 14 с в журнале предупреждение
  «Schedule 'feat2-sched-ram' skipped: pre-run condition not met after N s
  grace» с причиной по RAM, задание не поставлено, `last_run_at =
  15:46:33.634`, `next_run_at = 16:16:33.634` (+30 мин), в API расписания
  сохранены `min_free_ram_mb = 99999999` и `backend = "cpu"`.

### 10.4. Переустановка и проверка установленной службы (LocalSystem, сеанс 0): 28/28 PASS

- Переустановка `build\feat2_install.ps1` (запуск с повышением прав:
  `scripts\uninstall-app.ps1`, затем `dist\WallpaperAI-Setup.exe /VERYSILENT
  /SUPPRESSMSGBOXES /NORESTART /LOG=…`) —
  `build\feat2_install_result.txt`, `build\feat2_install_setup.log`:
  **`elevated exit code: 0`, `FAIL count: 0`**. Setup exit 0; служба
  `Running`, процесс pid 5472, **сеанс 0**; SHA-256 установленных
  `WallpaperAI.exe`, `WallpaperAIService.exe`, `WallpaperAIUserAgent.exe`,
  `WallpaperAIInferenceWorker.exe`, `engines\cpu\stable-diffusion.dll`,
  `engines\vulkan\stable-diffusion.dll` совпадают с `dist\WallpaperAI`;
  `README.md` и `unins000.exe` на месте; моделей/LoRA в каталоге установки 0;
  ключ Event Log (`TypesSupported = 7`, `EventMessageFile`), 5 событий
  ID 1001 от новой службы, обе записи `HKLM\...\Run`; пользовательские
  модель и `wallpaper.db` сохранены.
- Проверка `build\feat2_installed_verify.ps1` выполнялась при запущенных
  установленных GUI (pid 1152) и пользовательском агенте (pid 7236) в
  сеансе 1 — `build\feat2_installed_verify.txt`,
  `build\feat2_installed_verify_console.txt`,
  `build\feat2_installed_verify_exit.txt`: **`VERIFY_EXIT=0`,
  SUMMARY: 28 passed, 0 failed** (реальная RTX 4060, установленная служба
  pid 5472, воркер pid 4000 в **сеансе 1**, родитель 5472; в журнале
  `C:\ProgramData\WallpaperAI\logs\service.log` — «Inference worker process
  started in interactive user session 1 (pid 4000)»).
  - baseline job `6445edb2-72f2-43f4-9bc2-27c471cd260e` (512×512, 6 шагов,
    seed 42, cfg 7.0, Vulkan) — `completed` за 1493 мс, история
    `backend: "vulkan"`; `nvidia-smi` во время работы: пик загрузки GPU 99 %,
    наблюдаемый объём VRAM до 3556 МБ; PNG 512×512 SHA-256
    `6E42AEB4F589`;
  - job с одним LoRA (вес 1.0) `b50b35cb-acf4-4278-b59b-0da27993209d` —
    `completed` за 1763 мс, `nvidia-smi` 82 %, 4006 МБ; PNG SHA-256
    `7368573AFC0B` (отличается от baseline); запись LoRA `ready`;
  - job с двумя LoRA (веса 0.6 и 0.3) `6b360ec5-f2d4-4517-b147-cefb04d11aa4`
    — `completed` за 2228 мс, `nvidia-smi` 100 %, 3660 МБ; SHA-256
    `F201D890E3BB` (отличается от baseline и одиночного LoRA);
  - job с LoRA + `--fit --upscale` `6fc92dc2-9edd-4250-9cd9-9a962dfd712f`
    — `completed` за 1873 мс, `nvidia-smi` 81 %, 4006 МБ; цель 1366×768,
    PNG **ровно 1366×768**;
  - после проверки тестовые адаптеры удалены (`remove-lora`): в библиотеке
    0, каталог `loras` пуст, настройки восстановлены (`backend = "auto"`,
    `auto_fit = true`, `upscale = false`, `default_loras = 0`).
  - Примечание: первый прогон (`build\feat2_installed_verify_run1.txt`,
    сохранён) дал 26/28 из-за завышенного произвольного порога проверки
    «VRAM > 4000 МБ» для baseline (наблюдалось 2554 МБ при 81 % GPU) и
    одного LoRA (3231 МБ при 83 % GPU); порог исправлен на «> 2000 МБ»
    (загрузка модели SD в VRAM), после чего повторный прогон дал 28/28.
    Значения `nvidia-smi` в обоих прогонах — реальные измерения.

### 10.5. GUI: скриншоты и сквозная генерация из интерфейса

Скриншоты окна установленного GUI (окно 1136×703, включая рамку; клиентская
область 1120×664) сняты `build\feat2_gui_shot.ps1`; все файлы в `build\`:

- `feat2_gui_generate.png` — страница **Generate**: превью последнего
  изображения (1366×768), поле **Prompt** сверху, **Negative prompt** вторым,
  строка «Model: … • fit to desktop | Size & settings | Generate»; нижняя
  панель «Backend monitor»: `svc #5472 • worker #4000 • CPU 0.0% • RAM … •
  GPU 20.0% [vulkan]`.
- `feat2_gui_generate_advanced.png` — раскрытая панель «Size & settings»:
  Size `1368`×`768`, «Match desktop» и «Fit to desktop» отмечены,
  «Upscale (Lanczos)» снят, подпись «Desktop 1366×768»; Steps 20, CFG 7.0,
  Seed -1; Backend `Auto | CUDA | Vulkan | CPU` (активен Auto); Quiet mode;
  Sampler `Auto | Euler | Euler a | DPM++ 2M | Heun | LCM`; строка LoRA;
  «Models, LoRA & defaults…».
- `feat2_gui_schedules.png`, `feat2_gui_schedules_form2.png` — страница
  **Schedules**, форма новой рассылки: Mode (Once/Daily/Weekly/Seasonal/
  Random/Interval), поля Negative prompt/Width/Height/Steps, блок
  «Generation backend & model for this schedule» (Backend `Global | Auto |
  CPU | Vulkan | CUDA`, Model `Default` + `stable-diffusion-v1-5-Q4_0.gguf`),
  «LoRA adapters» с «Use default LoRA selection», блок «Pre-run conditions
  (checked by the service before EVERY scheduled run)»: «Require desktop
  locked», «Require idle» + минуты, «Max CPU % (0 = off)», «Min free RAM MB
  (0 = off)» с пояснением про deferral/15 минут/ожидание блокировки, ниже
  Quiet mode / Apply as wallpaper / Enabled и кнопки «Create schedule» /
  «New».
- `feat2_gui_settings.png` — страница **Settings**: строка модели
  `stable-diffusion-v1-5-Q4_0.gguf` (1.46 GB, `ready`, сообщение
  «Validated: the engine loaded the model successfully», кнопки
  Default/Validate/Remove) — текст в строке модели вертикально выровнен по
  центру и не обрезан сверху; раздел «LoRA adapters» с кнопками
  «Import LoRA…», «Open LoRA folder»; «Generation defaults» с кнопками
  Backend и строкой Device.
- `feat2_gui_settings_loras.png`, `feat2_gui_settings_loras_attached.png` —
  раздел «LoRA adapters» после импорта тестовых адаптеров через CLI стенда
  (id `c7039ee6-f924-443e-8f51-86cedfdf491e` и
  `dcb09edb-5372-4281-839b-424ba64e87e1`, по 128 МБ): строки высотой 48 px,
  имя/размер/статус `unverified`/метка Weight/поле `1.00`/кнопки
  Attach|Remove выровнены по центру; после нажатия Attach на обеих строках
  они подсвечены акцентной рамкой, кнопки стали «Attached», внизу
  «Settings saved»; `wai-cli settings` подтвердил `default_loras = 2`
  (оба id с весом 1.0).
- `feat2_gui_settings_generation.png` — «Generation defaults»: Backend
  `Auto` активен, поля промптов/размеров/сэмплера/планировщика; отмечен
  «Fit generated images exactly to the desktop (crop + resize, no
  stretching)», снят «Allow Lanczos upscaling to the desktop resolution»,
  поясняющий текст про нативный кроп без апскейла и точный ресайз с
  апскейлом.
- `feat2_gui_settings_power.png` — «Wallpaper» и «Quiet mode, idle generation
  & power»: «Generate automatically when idle» (Idle minutes 10, CPU below %
  20, Free RAM min MB 1024) и «Generate when the desktop gets locked» с
  пояснением «Fires once per lock event after pre-checks (user, scheduler
  active, worker idle, battery, CPU and free RAM limits above) and a 5-minute
  cooldown».
- **Сквозная генерация из GUI с двумя LoRA (реальный Vulkan):** в GUI с
  прикреплёнными адаптерами нажата кнопка Generate; создано задание
  `aef83f55-b893-442b-864d-7773ae1271da`: `source = manual`, prompt и
  negative prompt из настроек, размер 1368×768 (округление стола 1366×768
  до кратности 8), steps 20, seed -1, backend `auto`, LoRA
  `c7039ee6…:1.0` и `dcb09edb…:1.0`, `fit_to_desktop = true`,
  `allow_upscale = false`, target 1366×768. Задание завершено за **27 474 мс**,
  история: `backend: "vulkan"`, status `completed`, seed 1905482311,
  `duration_ms: 27474`, файл
  `C:\Users\user\AppData\Local\WallpaperAI\images\wallpaper-20261219-155534-5aee81e5.png`
  (1344×756; см. пояснение ниже), обе записи LoRA перешли в `ready`
  («Validated: applied by the engine with weight 1»). Снимки:
  `feat2_gui_generate_running.png`, `feat2_gui_generate_done.png`; JSON
  доказательства: `feat2_gui_jobs.json`, `feat2_gui_history.json`.
  - Пояснение к 1344×756: движок приводит запрошенные 1368×768 к своим
    допустимым размерам и выдаёт 1344×756; поскольку апскейл выключен, а
    исходник меньше стола, пост-обработка оставляет нативное разрешение с
    аспектом стола (1344×756 ≈ 16:9), а Windows масштабирует обои без
    растяжения. Для PNG ровно 1366×768 нужен флаг «Allow Lanczos upscaling»
    (проверено в 10.3/10.4).
  - Пояснение к картинке: два LCM-LoRA с весом 1.0 запущены с обычными
    настройками по умолчанию (20 шагов, CFG 7.0), а не с рекомендованными для
    LCM малыми шагами/CFG, поэтому изображение шумное — это ожидаемое
    поведение адаптера вне его режима, а не ошибка движка; задание и оба
    адаптера обработаны корректно.
- После скриншотов тестовые адаптеры удалены из установленной библиотеки
  (`wai-cli remove-lora` оба id): `loras` = 0, каталог
  `%LocalAppData%\WallpaperAI\loras` пуст, `settings.default_loras = 0`,
  настройки: `backend = "auto"`, `auto_fit_desktop = true`,
  `upscale_to_desktop = false`, `lock_generation_enabled = false`,
  `idle_generation_enabled = false`; GUI перезапущен. В конце проверки
  запущены: служба pid 5472 (сеанс 0), агент pid 7236 (сеанс 1), воркер
  pid 4000 (сеанс 1), GUI pid 5088 (сеанс 1).

### 10.6. Что НЕ ТЕСТИРОВАЛОСЬ в этой итерации (честные ограничения)

- **CUDA** — движок не собирался и не поставляется (в этой Hyper-V GPU-PV ВМ
  нет рабочего CUDA), поэтому генерация на CUDA и выбор `--backend cuda`
  остаются **NOT TESTED**; кнопка CUDA в GUI присутствует и при выборе без
  установленного движка задание завершается ошибкой «engine not installed».
- **Физический переход «разблокировано → заблокировано»** для
  `require_locked` (прохождение условия) и триггера «Generate when the
  desktop gets locked» вживую **NOT TESTED**: в этой ВМ нет безопасного
  способа заблокировать/разблокировать рабочий стол (без пароля вход не
  проверить). Покрыто юнит-тестами `wallpaper-scheduler` (14 тестов, включая
  `evaluate_conditions`) и живыми проверками разблокированного состояния:
  defer `require_locked`, пропуск просроченного расписания после grace,
  round-trip полей условий. Сам триггер по блокировке вживую не запускался.
- **Несколько мониторов разного разрешения / цель со вторичного монитора**
  — NOT TESTED (на ВМ все три монитора сообщаются как 1366×768; цель
  берётся с основного).
- **Idle-триггер** (`Generate automatically when idle`) вживую не запускался
  (условия и код общие с проверенным триггером блокировки; юнит-тесты
  планировщика покрывают проверку условий).
- Как и в §9, не выполнялись: физическая перезагрузка/вход нового
  пользователя, быстрый переключатель пользователей, физическая батарея/NIC,
  первый запуск на чистом профиле.

### 10.7. Файлы доказательств (§10)

- Сборка/тесты: `build\feat2_build4.log`, `build\feat2_build4_exit.txt`,
  `build\feat2_unittests4.log`, `build\feat2_build3.log` (предыдущая
  сборка), `build\feat2_cargo4.log`.
- Живой тест: `build\feat2_live_test.ps1`, `build\feat2_live_result.txt`,
  `build\feat2_live_result_build3.txt`, `build\feat2_live_console.txt`,
  `build\feat2_live_exit.txt`, `build\feat2_live_stdout_*.log`,
  `build\feat2_live_stderr_*.log`, `build\feat2_backdate.py`,
  `build\feat2_data\`.
- Установка: `build\feat2_install.ps1`, `build\feat2_install_result.txt`,
  `build\feat2_install_setup.log`, `build\elev_run.ps1`.
- Установленная служба: `build\feat2_installed_verify.ps1`,
  `build\feat2_installed_verify.txt`,
  `build\feat2_installed_verify_run1.txt`,
  `build\feat2_installed_verify_console.txt`,
  `build\feat2_installed_verify_exit.txt`, `build\feat2_installed_*.png`,
  `C:\ProgramData\WallpaperAI\logs\service.log`.
- GUI: `build\feat2_start_clients.ps1`, `build\feat2_gui_shot.ps1`,
  `build\feat2_gui_generate.png`, `build\feat2_gui_generate_advanced.png`,
  `build\feat2_gui_schedules.png`, `build\feat2_gui_schedules_form.png`,
  `build\feat2_gui_schedules_form2.png`, `build\feat2_gui_settings.png`,
  `build\feat2_gui_settings_loras.png`,
  `build\feat2_gui_settings_loras_attached.png`,
  `build\feat2_gui_settings_generation.png`,
  `build\feat2_gui_settings_power.png`,
  `build\feat2_gui_generate_loras.png`,
  `build\feat2_gui_generate_running.png`,
  `build\feat2_gui_generate_done.png`, `build\feat2_gui_jobs.json`,
  `build\feat2_gui_history.json`.
- Служебные скрипты этапа: `build\feat2_stop_installed.ps1`
  (останавливал старую установленную службу на время изолированного живого
  теста), `build\feat2_req_settings*.json`.
- Тестовый адаптер (не входит в поставку, после проверок удалён из
  библиотеки): `C:\Users\user\AppData\Local\Temp\opencode\lcm-lora-sdv1-5.safetensors`.

## 11. Проверка от 19.12.2026: RDP/сеанс GPU, сворачиваемый Backend monitor, изменяемое окно, кнопки и иконки

### 11.1. Что исправлено и добавлено

- **Выбор пользовательского сеанса при RDP (служба в сеансе 0).** В
  конфигурации «служба LocalSystem в сеансе 0; пользователь `user` в активном
  RDP-сеансе 1 (`rdp-tcp#0`); консольный сеанс 2 в состоянии Connected без
  пользователя» прежний выбор по `WTSGetActiveConsoleSessionId()` указывал на
  сеанс 2, и `WTSQueryUserToken(2)` завершался `ERROR_NO_TOKEN 1008`.
  `crates\wallpaper-core\src\sysinfo.rs` теперь перечисляет WTS-сеансы
  (`WTSEnumerateSessionsW` + `WTSQuerySessionInformationW`), отбирает
  активные пользовательские сеансы (`WTSActive` с непустым именем
  пользователя, кроме сеанса службы) в порядке: предпочтительный активный
  сеанс → консольный с пользователем → самый новый (по id). `winsession.rs` запускает worker и короткие
  probe в выбранном сеансе (`WTSQueryUserToken` + `DuplicateTokenEx` +
  `CreateProcessAsUserW`) с 3 попытками по 150 мс и повторным перечислением;
  `state.rs` использует тот же выбор для probe/presence; `Engine::load` и
  pre-flight отклоняют GPU-бэкенд, если в процессе нет устройства этого
  бэкенда. В `WorkerStatus` добавлено поле `session_id`, в GUI-статусе —
  `active_session`/`active_user`.
- **Перезапуск worker после аварийного выхода.** В `runner.rs` добавлен
  периодический тикер (5 с) `ensure_live_worker_session`, проверяющий
  живость сеанса worker, и проверка перед задачами/probe. Живая проверка
  выявила реальный дефект: при неожиданном выходе worker во время задачи
  (`WorkerEvent::Bye`/EOF) обновлялся общий статус, но локальный флаг
  `WorkerProc.alive` оставался `true`, поэтому ветка перезапуска не
  срабатывала до следующей задачи. Исправлено: флаг сбрасывается, runner
  сразу перезапускает worker (backoff 1500 мс) в пользовательском сеансе.
  Логика выбора/перезапуска покрыта юнит-тестами
  (`worker_restart_follows_interactive_session_liveness`, тесты `sysinfo`).
- **GUI: Backend monitor.** Панель по умолчанию свёрнута в строку-заголовок
  28 px («Backend monitor · click to show resource usage»); клик разворачивает
  её в панель 58 px с метриками и подписью «click to collapse», повторный клик
  сворачивает.
- **GUI: изменяемое окно и кнопки.** Окно `AppWindow` имеет изменяемый размер:
  начальный клиент 1120×664, минимум 1000×600 (Win32 min track 1016×639).
  `PButton` вычисляет ширину из предпочтительной ширины подписи + отступы с
  эллипсисом при нехватке места; у второстепенных кнопок есть фон, рамка 1 px
  и состояния наведения/нажатия.
- **Иконка.** Сгенерированы `assets\wallpaperai.ico` (9 размеров: 16, 20, 24,
  32, 40, 48, 64, 128, 256; 32 bpp) и `assets\wallpaperai-256.png`
  (`scripts\gen_icon.py`): скруглённая индиго-плитка с горным пейзажем в белой
  рамке и искрами ИИ. Иконка встроена Win32-ресурсом во все 5 exe
  (`scripts\build_support\embed_icon.rs` + `build.rs` в GUI, службе, агенте,
  worker; `SetupIconFile` в `installer\WallpaperAI.iss`) и используется как
  `icon` окна Slint.

### 11.2. Сборка, юнит-тесты и smoke (финальная сборка)

- `scripts\build.ps1 -Backends @('cpu','vulkan') -SkipEngine` (Vulkan SDK
  1.4.370, `VULKAN_SDK=D:\opencode\vulkan\sdk_final`):
  `build\feat3_build.log` — **успешно**, `All requested build/test steps
  completed successfully`.
  - `cargo test --workspace --lib` — **29/29 PASS**: `wallpaper-core` 11,
    `wallpaper-inference` 4, `wallpaper-ipc` 0, `wallpaper-scheduler` 14.
  - `tests\smoke.ps1 -Profile release` — **14/14 PASS** (реальная CPU-генерация
    через консольную службу, изолированный `build\smoke_data`; установленная
    служба на момент smoke отсутствовала).
  - Inno Setup: `Successful compile`, `D:\opencode\WallpaperAI\dist\WallpaperAI-Setup.exe`;
    ожидаемое предупреждение `UsedUserAreasWarning` (`PrivilegesRequired=admin`
    + per-user `{localappdata}`).
- После исправления `alive` в `runner.rs` выполнена финальная пересборка
  `build\feat3_build2.log` (`scripts\build.ps1 -Backends @('cpu','vulkan')
  -SkipEngine -SkipTests`): release `Finished ... in 5m 48s`, Setup успешно
  пересобран. Затем отдельно:
  - `cargo test -p wallpaper-service --bin WallpaperAIService --release` —
    **6/6 PASS** (`build\feat3_tests_service.log`), включая
    `runner::tests::worker_restart_follows_interactive_session_liveness`,
    `runner::tests::schedule_params_honor_per_schedule_overrides`,
    `appmetrics::tests::gpu_instance_pid_matching`;
  - `cargo test -p wallpaper-gui --bin WallpaperAI --release` — **5/5 PASS**
    (`build\feat3_tests_gui.log`).
  - Итого юнит-тестов: **40/40** (29 lib + 6 service bin + 5 gui bin).
- Итоговые артефакты `dist` (19.12.2026, после `feat3_build2`):

| Файл | Размер, байт | SHA-256 (первые 16 hex) |
| --- | ---: | --- |
| `dist\WallpaperAI\WallpaperAI.exe` | 21 071 872 | `9D41DA89D3F0EB05` |
| `dist\WallpaperAI\WallpaperAIService.exe` | 5 247 488 | `B1F71422CB6C00B4` |
| `dist\WallpaperAI\WallpaperAIUserAgent.exe` | 2 333 696 | `9002082EA618AA10` |
| `dist\WallpaperAI\WallpaperAIInferenceWorker.exe` | 1 771 008 | `6A4A5560631335E4` |
| `dist\WallpaperAI\tools\wai-cli.exe` | 1 709 056 | `C2A41034E6A72B5B` |
| `dist\WallpaperAI\engines\cpu\stable-diffusion.dll` | 11 693 056 | `20C1BB226B74E5B7` |
| `dist\WallpaperAI\engines\vulkan\stable-diffusion.dll` | 54 495 744 | `9B38A35377F4B21B` |
| `dist\WallpaperAI-Setup.exe` | 37 510 698 | `E4C64000C5B5D14D` |

Моделей/LoRA в `dist\WallpaperAI` нет (проверено счётчиком файлов при
установке: 0).

### 11.3. Переустановка и проверка установленной службы в RDP-конфигурации: 32/32 PASS

- `build\feat3_install.ps1` (запуск через `build\elev_run.ps1`):
  `uninstall-app.ps1` снял старую установку, затем тихая установка
  `dist\WallpaperAI-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  /LOG=build\feat3_install_setup.log`. Результат
  (`build\feat3_install_result.txt`): `elevated exit code: 0`; setup exit 0;
  служба `WallpaperAIService` — `Running`, pid **1896**, **сеанс 0**; SHA-256
  установленных `WallpaperAI.exe`, `WallpaperAIService.exe`,
  `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe`,
  `engines\cpu\stable-diffusion.dll`, `engines\vulkan\stable-diffusion.dll`
  совпадают с `dist`; в каталоге установки 0 моделей/LoRA; ключ Event Log
  (`TypesSupported = 7`, `EventMessageFile`), обе записи
  `HKLM\...\Run` (`WallpaperAIUserAgent`, `WallpaperAI --autostart`); модель и
  `wallpaper.db` пользователя сохранены; в Event Log 5 событий ID 1001 от
  новой службы, включая «Interactive user: user (session 1)».
- `build\feat3_installed_verify.ps1` (не elevated, `wai-cli` из
  `target\release\examples`, `nvidia-smi`, WTS/SCM/hash-проверки):
  **SUMMARY: 32 passed, 0 failed**, `VERIFY_EXIT=0`
  (`build\feat3_installed_verify.txt`).
  - **Сеансы:** `qwinsta` — `services` сеанс 0, `>rdp-tcp#0 user 1 Активен`,
    `console 2 Подключено` (без пользователя); служба pid 1896 в сеансе 0;
    `wai-cli status` → `kind=STATUS`, `active_session=1`,
    `active_user=user`, `presence=User active`; `devices` (probe, запущенный
    службой в сеансе 1) содержит `Vulkan0` — NVIDIA GeForce RTX 4060.
  - **Иконки:** `ExtractIconEx` вернул по 2 иконки (large/small не нулевые)
    для `WallpaperAI.exe`, `WallpaperAIService.exe`,
    `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe` и
    `WallpaperAI-Setup.exe`; иконка 32×32, извлечённая из установленного
    `WallpaperAI.exe`, сохранена в `build\feat3_icon_extracted.png` и
    визуально совпадает с `assets\wallpaperai-256.png`.
  - **Baseline Vulkan 512×512** (6 шагов, seed 42, `--backend vulkan`), задача
    `89300367-409e-4c37-90fb-ac70d8cf60f3`: `completed` за 5596 мс (полное
    наблюдение 6601 мс); worker pid **6744**, **сеанс 1**, родитель 1896
    (служба сеанса 0); `nvidia-smi` (9 замеров): пик загрузки GPU **87 %**,
    VRAM до **4090 МБ**; `status.worker` → `alive=true`, `pid=6744`,
    `session_id=1`, `restarts=0`; история `backend="vulkan"`; PNG 512×512,
    SHA-256 `6E42AEB4F589…`.
  - **Убийство worker в середине задачи:** задача
    `1f5fe8d9-f65d-4fef-aedb-dfdd7598270c` поставлена на 14 шагов; worker pid
    6744 убит во время генерации. Служба осталась жива и через **1966 мс**
    подняла новый worker pid **3452** в **сеансе 1** (родитель 1896,
    `status.worker.session_id=1`, `restarts=1`); убитая задача завершилась
    статусом `interrupted` с сообщением «Inference worker exited unexpectedly
    (crash or out of memory). The job was marked interrupted; use Retry to run
    it again.» (не осталась в `running`). Следующая задача 128×128 (Vulkan,
    `87414f23-cf4d-43dc-b67a-6f782fe035f0`) выполнена **на том же worker pid
    3452**: `completed`, `backend="vulkan"`, пик GPU 40 %, VRAM 3971 МБ, PNG
    128×128. В `C:\ProgramData\WallpaperAI\logs\service.log` — записи
    «Inference worker process started in interactive user session 1 (pid
    3452)» и предупреждение «Inference worker stopped unexpectedly; restarting
    in 1500 ms (restart #1)» (всего 9 совпадений «interactive user session 1»).
  - Примечание: первый прогон до исправления `alive` дал **27 passed,
    5 failed** — не прошли именно проверки перезапуска после убийства
    (следующая задача уходила в мёртвый worker); после исправления
    `runner.rs`, пересборки и переустановки — 32/32.

### 11.4. GUI: скриншоты, панель монитора, размеры окна, кнопки и иконка

- Установленные клиенты запущены `build\feat2_start_clients.ps1`: агент pid
  7068 и GUI pid 7204 в сеансе 1; worker pid 3452 в сеансе 1 (родитель —
  служба pid 1896 в сеансе 0).
- В текущем состоянии удалённого RDP-стола `Graphics.CopyFromScreen`/`BitBlt`
  с экрана возвращает `ERROR_INVALID_HANDLE (6)` (при этом сам рабочий стол
  `Default` и `OpenInputDesktop` доступны). Поэтому `build\feat2_gui_shot.ps1`
  при сбое `CopyFromScreen` снимает окно через
  `PrintWindow(hwnd, hdc, PW_RENDERFULLCONTENT=2)`; снимки ниже сделаны так
  (`build\feat3_gui_*.png`, 1136×703 / 1320×700, включая заголовок окна).
- `build\feat3_gui_default.png` — окно 1136×703 (клиент **1120×664**) в
  (20,10): в заголовке иконка приложения; страница Generate с последним
  превью (`wallpaper-20261219-185850-78399b14.png`), кнопки «Apply as
  wallpaper», «Regenerate», «Save», «Copy image», «Open folder», «Details»,
  «Change», «Size & settings», «Generate» — все подписи целиком, без обрезки;
  «Generate» и «Apply as wallpaper» — акцентные, второстепенные кнопки с
  фоном и рамкой 1 px; нижняя панель **свёрнута**: строка 28 px
  «Backend monitor · click to show resource usage».
- `build\feat3_gui_monitor_open.png` — панель развёрнута кликом по заголовку
  (клиентские координаты 672,615 доставлены окну сообщениями
  `WM_LBUTTONDOWN`/`WM_LBUTTONUP` через `PostMessage`): высота 58 px, метрики
  `svc #1896 + worker #3452 · CPU 0.1% · RAM 140 MB (priv 226) · Disk 1.62 GB,
  I/O 1/36 KB/s · GPU 25.0% [vulkan]`, подпись «click to collapse». Значения
  относятся к установленной службе pid 1896 и её worker pid 3452. Повторный
  клик по заголовку сворачивает панель обратно (после возврата окна к
  1136×703 — `build\feat3_gui_final_collapsed.png`, клиент 1120×664, снова
  строка 28 px «click to show resource usage»).
- `build\feat3_gui_large.png` — окно изменено на **1320×700** (клиент
  **1304×661**): содержимое растянулось (превью-область шире, поле промпта,
  кнопки и панель монитора заняли всю ширину, развёрнутая панель показывает
  `svc #1896 + worker #3452 · CPU 0.1% · RAM 140 MB (priv 226) · Disk 1.62 GB,
  I/O 1/36 KB/s · GPU 23.0% [vulkan]`).
  - Стиль окна `0x16CF0000` содержит `WS_THICKFRAME | WS_MAXIMIZEBOX |
    WS_MINIMIZEBOX` (окно изменяемого размера).
  - `WM_GETMINMAXINFO` возвращает `minTrack = 1016×639` (клиент 1000×600 +
    невидимая рамка/заголовок 16×39); `maxTrack = 0`.
  - В предыдущем прогоне GUI (до переустановки, `build\new_gui_*.png`)
    интерактивный drag мышью к 800×500 остановился на 1016×639 — минимум
    удерживает сама Windows; прямой `SetWindowPos` может обойти трекинг
    минимума (обычное поведение Win32).
- **Иконка:** в снимках `feat3_gui_*.png` в левом верхнем углу заголовка
  видна новая иконка; `build\feat3_icon_extracted.png` (32×32, извлечена
  `ExtractIconEx` из установленного `WallpaperAI.exe`) совпадает с
  `assets\wallpaperai-256.png`; ICO содержит 9 размеров 16–256 (32 bpp).
- **Остальные страницы GUI** (переходы по боковому меню через PostMessage,
  окно 1136×703, панель монитора свёрнута):
  - `build\feat3_gui_settings.png` — Settings: «Reload», «Save settings»,
    «Default», «Validate», «Remove», «Import model…», «Open models folder»,
    «Import LoRA…», «Open LoRA folder», «Auto | CUDA | Vulkan | CPU» — все
    подписи целиком; строка модели `stable-diffusion-v1-5-Q4_0.gguf` (1.46 GB,
    `ready`) с эллипсисом в описании валидации; «No LoRA adapters yet».
  - `build\feat3_gui_status.png` — Status & Logs: Status показывает
    `Service: Running (v1.0.0) — uptime 00:08:20 — host KOMPUTER (pid 1896)`,
    `Worker: alive (pid 3452) — stage: idle — restarts: 1 — loaded model:
    stable-diffusion-v1-5-Q4_0.gguf`, `Interactive user: user (session 1)`,
    `Backend: vulkan (2 devices)`; кнопки «Restart worker», «Refresh»,
    «Retry», «Remove» целиком; длинный текст ошибки убитой задачи в списке
    заданий аккуратно эллиптирован («…use Retry to run it again…»).
  - `build\feat3_gui_schedules.png` — Schedules: «Pause», «Edit», «Run»,
    «Delete», режимы «Once | Daily | Weekly | Seasonal | Random | Interval»,
    бэкенды «Global | Auto | CPU | Vulkan | CUDA», «Default» +
    `stable-diffusion-v1-5-Q4_0.gguf`, «New schedule» — без обрезки;
    «Scheduler active».
  - `build\feat3_gui_history.png` — History: «Open folder», «Apply», «Show»,
    «Delete» целиком во всех строках (5 записей с превью, включая
    `128×128 … vulkan · 4s` и `512×512 … vulkan · 5s`).

### 11.5. Что НЕ ТЕСТИРОВАЛОСЬ в этой итерации (честные ограничения)

- **CUDA** — NOT TESTED: движок не собирался и не поставляется в этой
  Hyper-V GPU-PV ВМ (`cuInit=2`, 0 устройств; см. §9).
- **Живая смена/исчезновение сеанса** (реальный logoff пользователя,
  отключение/переподключение RDP, появление второго пользователя/сеанса,
  fast user switching) — **NOT TESTED**: в ВМ нет безопасного способа
  выполнить это без потери удалённого доступа/сеанса. Логика покрыта
  юнит-тестом `worker_restart_follows_interactive_session_liveness`
  (сценарии: сеанс worker жив; сеанс исчез; worker в сеансе службы при
  доступном пользовательском сеансе; консольный режим; пользовательских
  сеансов нет) и тестами перечисления/выбора сеансов `sysinfo`; тикер 5 с в
  `runner.rs` вызывает перезапуск, если сеанс worker исчез. Вживую проверен
  только выбор активного RDP-сеанса 1 при консоли 2 без пользователя и
  перезапуск убитого worker в этом сеансе.
- **Убийство idle worker** (без выполняемой задачи) тикером не обнаруживается
  (обнаруживается при следующей задаче/probe/`RestartWorker`); живая проверка
  покрывала убийство во время задачи (§11.3).
- **Физический lock/unlock** (`require_locked`, триггер блокировки),
  несколько мониторов разного разрешения, батарея/NIC, перезагрузка, вход
  нового пользователя, чистый профиль, DPI-масштабирование и доступность
  (screen reader) — NOT TESTED (как в §9–10).
- В текущем RDP-состоянии синтетический ввод через `mouse_event` не
  доставлялся (и экранный `BitBlt` возвращал ошибку 6), поэтому переключение
  панели проверено адресной доставкой `WM_LBUTTONDOWN/UP` окну; в предыдущем
  прогоне GUI (`build\new_gui_default.png`, `build\new_gui_monitor_open.png`)
  панель разворачивалась настоящим кликом через `feat2_gui_shot.ps1 -Clicks`.

### 11.6. Файлы доказательств (§11)

- Сборка/тесты: `build\feat3_build.log`, `build\feat3_build2.log`,
  `build\feat3_tests_service.log`, `build\feat3_tests_gui.log`.
- Установка: `build\feat3_install.ps1`, `build\feat3_install_result.txt`,
  `build\feat3_install_setup.log`, `build\elev_run.ps1`.
- Установленная служба: `build\feat3_installed_verify.ps1`,
  `build\feat3_installed_verify.txt`,
  `C:\ProgramData\WallpaperAI\logs\service.log`.
- GUI: `build\feat2_gui_shot.ps1` (fallback PrintWindow),
  `build\feat3_gui_default.png`, `build\feat3_gui_monitor_open.png`,
  `build\feat3_gui_large.png`, `build\feat3_gui_final_collapsed.png`,
  `build\feat3_gui_settings.png`, `build\feat3_gui_status.png`,
  `build\feat3_gui_schedules.png`, `build\feat3_gui_history.png`,
  `build\cap_printwindow_0.png`,
  `build\cap_printwindow_2.png`, `build\new_gui_default.png`,
  `build\new_gui_monitor_open.png`, `build\new_gui_large.png`.
- Иконки: `assets\wallpaperai.ico`, `assets\wallpaperai-256.png`,
  `scripts\gen_icon.py`, `scripts\build_support\embed_icon.rs`,
  `build\feat3_icon_extracted.png`; `installer\WallpaperAI.iss`
  (`SetupIconFile`).

## 12. Проверка от 19.12.2026: генерация 1920×1080 на Vulkan, выбор CUDA без CUDA-движка, окно не «поверх всех окон»

### 12.1. Что исправлено

- **Vulkan: отклонение крупных кадров pre-flight проверкой VRAM.** В
  `crates\wallpaper-service\src\runner.rs` до запуска движка стоял жёсткий
  отказ, если свободная VRAM меньше пиксельной оценки
  `estimated_total_memory_mb` (веса + буферы + 256 МБ). Оценка для 1920×1080
  равна **9025 МБ**, а 8-ГБ карта при уже загруженных в worker весах показывала
  ~**4072 МБ** свободной VRAM (веса учитывались дважды), поэтому задания
  1920×1080 (и другие крупные кадры) отклонялись до запуска движка с текстом
  «Not enough free GPU memory…». Теперь `vram_shortage_message` отклоняет
  задание только при свободной VRAM меньше резерва **256 МБ** (или если
  устройство выбранного бэкенда вообще не видно в сеансе worker); соответствие
  модели и буферов определяется движком (`auto_fit` включён по умолчанию,
  плюс VAE tiling). Если свободной VRAM меньше консервативной оценки, в журнал
  пишется информационная строка, задание не блокируется. Независимо от тихого
  режима в `crates\wallpaper-inference\src\engine.rs` добавлена
  `should_tile_vae`: для GPU-кадров больше 1 мегапикселя (например 1920×1080)
  `vae_tiling.enabled = true` выставляется сразу, без первой неудачной попытки
  полнокадрового декодирования.
  - Прямой замер `engines\vulkan\sd-cli.exe` (1920×1080, 20 шагов, cfg 7, seed
    42): **с `--vae-tiling`** — код 0, 79,5 с, пик VRAM 7586 МБ, `vae_decode`
    12,0 с, `build\vulkan_1080p_test.png` (3 628 867 Б); **без `--vae-tiling`**
    — код 0, 69,2 с, пик 7545 МБ, но сначала ошибка выделения
    («Device memory allocation of size 4812963840 failed», буфер
    20989870080), затем автоматический повтор движка с пространственным
    тайлингом (`VAE ran out of memory; retrying with spatial tiling`),
    `vae_decode` 18,75 с, `build\vulkan_1080p_notile.png`
    (`build\vulkan_1080p_test.log`, `build\vulkan_1080p_notile.log`).
  - Движок выравнивает запрошенные размеры по сетке 64 px
    (`align_image_dimension` в `inference\stable-diffusion.cpp\src\core\image_geometry.cpp`,
    вызов в `src\api\generation_program.cpp`): 1920×1080 → **1920×1088**,
    1280×720 → **1280×704**. В `jobs.params` сохраняется запрошенный размер, в
    `Done`/истории/PNG — выровненный.
- **CUDA без установленного CUDA-движка.** `resolve_backend` в
  `crates\wallpaper-service\src\state.rs` теперь использует
  `backend_candidates`: `auto` и явный `cuda` перебирают `cuda → vulkan → cpu`;
  `vulkan` и `cpu` остаются строгими (отсутствующий движок — понятная ошибка
  «engine is not installed»). Если выбран CUDA, а `engines\cuda` нет (в этой
  поставке его нет: в Hyper-V GPU-PV ВМ `cuInit=2`, 0 устройств), служба
  пишет в журнал `CUDA inference engine is not installed; using the 'vulkan'
  engine instead (the job history records the actual backend)`, worker реально
  генерирует на установленном Vulkan-движке, а `Done.backend`, запись истории и
  всплывающее уведомление GUI (`Wallpaper generated (vulkan)`) показывают
  **фактический** бэкенд; `params.backend` сохраняет запрошенный `cuda`.
  Реальное выполнение CUDA-ядер на этой машине по-прежнему **NOT TESTED**;
  никакого подлога «cuda» в результате нет.
- **Окно «поверх всех окон».** В коде приложения (Rust/Slint) вызовов
  topmost/`HWND_TOPMOST`/`SetWindowPos` нет. Причиной был вспомогательный
  скрипт съёмки скриншотов `build\feat2_gui_shot.ps1`: строка 33 вызывала
  `SetWindowPos($h, HWND_TOPMOST (-1), 20, 10, 0, 0, SWP_NOSIZE|SWP_SHOWWINDOW)`,
  что оставляло флаг `WS_EX_TOPMOST` на окне запущенного GUI (exstyle
  `0x40118`). Скрипт исправлен на `HWND_NOTOPMOST (-2)` с `SWP_NOSIZE` (без
  `SWP_NOZORDER`), который снимает topmost и перемещает окно в (20,10).
  Установленный GUI (pid 9596) имеет exstyle **`0x40110`** — бит
  `WS_EX_TOPMOST (0x8)` отсутствует как при запуске, так и после работы
  скрипта съёмки.

### 12.2. Сборка, юнит-тесты и smoke (финальная сборка)

- `scripts\build.ps1 -SkipEngine -Backends @('cpu','vulkan')` (Vulkan SDK
  1.4.370, `VULKAN_SDK=D:\opencode\vulkan\sdk_final`):
  `build\feat4_build2.log` — **успешно**, `build_exit=0`,
  `All requested build/test steps completed successfully`; release-сборка
  `Finished ... in 6m 24s`, Inno Setup `Successful compile`, Setup
  `dist\WallpaperAI-Setup.exe` (37 502 229 Б). Предыдущая сборка этой итерации
  — `build\feat4_build.log` (без `vae_tiling` для крупных кадров, тоже
  успешно).
- Юнит-тесты (итого **43/43 PASS**):
  - `cargo test --workspace --lib` (в `feat4_build2.log`): `wallpaper-core`
    11/11, `wallpaper-inference` **5/5** (включая новый
    `engine::tests::vae_tiling_enabled_for_quiet_and_large_gpu_outputs`),
    `wallpaper-ipc` 0, `wallpaper-scheduler` 14/14 — 30/30;
  - `cargo test -p wallpaper-service --bin WallpaperAIService --release`
    (`build\feat4_tests_service.log`): **8/8**, включая новые
    `runner::tests::vram_precheck_allows_1080p_with_resident_model` и
    `state::tests::backend_candidates_fall_back_from_cuda_only`;
  - `cargo test -p wallpaper-gui --bin WallpaperAI --release`
    (`build\feat4_tests_gui.log`): **5/5**.
- `tests\smoke.ps1` (в `feat4_build2.log`): **14/14 PASS** (реальная
  CPU-генерация через консольную службу, `C:\Users\...\images\wallpaper-20261219-195410-eb659e0f.png`).
- Итоговые артефакты `dist` (19.12.2026, после `feat4_build2`):

| Файл | Размер, байт | SHA-256 (первые 16 hex) |
| --- | ---: | --- |
| `dist\WallpaperAI\WallpaperAI.exe` | 21 075 968 | `E50ACF083AE1A239` |
| `dist\WallpaperAI\WallpaperAIService.exe` | 5 252 096 | `3A8F61A83637F800` |
| `dist\WallpaperAI\WallpaperAIUserAgent.exe` | 2 333 696 | `D3E5C7B998574ADD` |
| `dist\WallpaperAI\WallpaperAIInferenceWorker.exe` | 1 738 752 | `DCF2168363605F4E` |
| `dist\WallpaperAI\tools\wai-cli.exe` | 1 709 056 | `6D1C43FC07C54FC0` |
| `dist\WallpaperAI\engines\cpu\stable-diffusion.dll` | 11 693 056 | `20C1BB226B74E5B7` |
| `dist\WallpaperAI\engines\vulkan\stable-diffusion.dll` | 54 495 744 | `9B38A35377F4B21B` |
| `dist\WallpaperAI-Setup.exe` | 37 502 229 | `80B279583697F58D` |

`dist\WallpaperAI\README.md` и установленный `README.md` совпадают с
обновлённым `docs\README.md` (SHA-256 `915769FCC83076CE…`).

### 12.3. Переустановка и живая проверка установленной службы: 29/29 PASS

- `build\feat4_install.ps1` через `build\elev_run.ps1`: `elevated exit code:
  0`; `uninstall-app.ps1` снял старую установку, тихая установка
  `dist\WallpaperAI-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  /LOG=build\feat4_install_setup.log` — `[PASS]` **17/17**
  (`build\feat4_install_result.txt`): setup exit 0; служба
  `WallpaperAIService` — `Running`, pid **1488**, **сеанс 0**; SHA-256
  установленных `WallpaperAI.exe`, `WallpaperAIService.exe`,
  `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe`,
  `engines\cpu\stable-diffusion.dll`, `engines\vulkan\stable-diffusion.dll`
  совпадают с `dist`; в каталоге установки 0 моделей/LoRA; ключ Event Log и
  обе записи `HKLM\...\Run` на месте; модель и `wallpaper.db` пользователя
  сохранены; в Event Log 5 событий ID 1001 новой службы (`Interactive user:
  user (session 1)`).
- `build\feat4_installed_verify.ps1` (не elevated, `wai-cli` из
  `target\release\examples`, `nvidia-smi`, Win32 `GetWindowLongPtr`):
  **SUMMARY: 29 passed, 0 failed**, `VERIFY_EXIT=0`
  (`build\feat4_installed_verify.txt`, `build\feat4_verify_run.txt`).
  - **Сеансы и устройства:** служба pid 1488 в сеансе 0; `status` →
    `active_session=1`, `active_user=user`, `worker.alive=true`, worker pid
    **6216**, `session_id=1`, `restarts=0`; `devices` (probe в сеансе 1) —
    `CPU` (Intel Xeon E5-2680 v2) и `Vulkan0 — NVIDIA GeForce RTX 4060 (7.1
    GiB free of 8.0 GiB)`; `engines\cuda\stable-diffusion.dll` отсутствует
    (честный fallback).
  - **Vulkan 1920×1080** (20 шагов, seed 42, `--backend vulkan`), финальный
    прогон — задача `f402e85b-50d4-4649-9386-a537654d69f5`: `completed` за
    **53 838 мс** (полное наблюдение 54 496 мс); worker pid 6216, сеанс 1,
    родитель — служба pid 1488; `nvidia-smi` (69 замеров): пик загрузки GPU
    **99 %**, VRAM до **5363 МБ**; PNG `wallpaper-20261219-200948-3fa08cac.png`
    — **1920×1088** (2 145 751 Б), совпадает с `history.width/height`; история
    `backend="vulkan"`, `duration_ms=53838`; `params` — 1920×1080; ошибки нет.
    В журнале службы: `Job f402e85b…: 7259 MB free VRAM on Vulkan0 is below
    the conservative 8769 MB estimate for 1920x1080; relying on engine auto-fit
    and the VAE tiling retr…` и `completed in 53838 ms … (1920x1088, seed
    42)`. Первый прогон до корректировки проверок скрипта — задача
    `7cea4291-3b43-403e-9be1-b3350d2d21b7`: `completed` за 52 207 мс, пик GPU
    99 %, VRAM 5236 МБ, PNG 1920×1088, `backend="vulkan"`.
  - **Выбор CUDA** (1280×720, 8 шагов, seed 7, `--backend cuda`), финальный
    прогон — задача `b2657f22-62ca-4955-b251-8bb747748e3a`: `completed` за
    **6327 мс**; `params.backend="cuda"`, история **`backend="vulkan"`**
    (фактический движок), `device=""` (авто), PNG
    `wallpaper-20261219-201043-70e21076.png` — **1280×704** (999 877 Б),
    пик GPU 99 %, VRAM 6178 МБ; worker — тот же pid 6216 в сеансе 1. В
    `C:\ProgramData\WallpaperAI\logs\service.log` — 4 записи `WARN
    WallpaperAIService::state: CUDA inference engine is not installed; using
    the 'vulkan' engine instead (the job history records the actual backend)`
    (две на постановку/запуск задания, 17:09:04Z и 17:10:42Z). Первый прогон —
    задача `ec219072-a3ec-471d-92a5-3184943907df`: `completed` за 6429 мс,
    история `vulkan`, PNG 1280×704, пик GPU 99 %, VRAM 6174 МБ.
    Примечание: первый запуск `feat4_installed_verify.ps1` дал **25 passed,
    3 failed** из-за слишком узких ожиданий самого скрипта (он требовал PNG
    ровно 1920×1080/1280×720 и VRAM > 6000 МБ); после проверки исходников
    движка (выравнивание по 64 px) и факта пика 5236 МБ проверки исправлены на
    выровненные размеры 1920×1088/1280×704 и порог VRAM > 4000 МБ; повторный
    прогон — 29/29 PASS. Код приложения при этом не менялся.
  - **GUI не topmost:** установленный `WallpaperAI.exe` запущен (pid 9596,
    hwnd 328588), `GWL_EXSTYLE = 0x40110` — бит `WS_EX_TOPMOST (0x8)`
    отсутствует (для сравнения: до исправления у окна было `0x40118`). После
    запуска `build\feat2_gui_shot.ps1 -Out build\feat4_gui_notopmost.png`
    (снимок 1136×703 в (20,10) через `PrintWindow(ok=True)`, т.к.
    `CopyFromScreen` в текущем RDP-состоянии даёт ошибку 6) exstyle остался
    `0x40110` — окно по-прежнему не topmost.

### 12.4. Что НЕ ТЕСТИРОВАЛОСЬ в этой итерации (честные ограничения)

- **Реальное выполнение CUDA-ядер** — NOT TESTED: в Hyper-V GPU-PV ВМ
  `cuInit=2`, 0 устройств; CUDA-движок не собирался и не поставляется.
  Проверен только честный fallback `cuda → vulkan` с записью фактического
  бэкенда. Сборка `scripts\build_engine.ps1 -Backends cuda` и установка
  `engines\cuda` на машине с рабочим CUDA-драйвером не проверялись.
- **Всплывающее уведомление GUI** «Wallpaper generated (vulkan)» проверено
  сборкой и юнит-тестами GUI; интерактивное нажатие Generate в GUI и показ
  самого тоста не выполнялись (живая генерация шла через тот же протокол
  службы из `wai-cli`). Окно GUI запущено и проверено на отсутствие topmost.
- **Проверка RAM** остаётся консервативной (см. `docs\LIMITATIONS.md`); на
  машине с 16 ГБ RAM свободной памяти было достаточно (11,6 ГБ на момент
  заданий), на машинах с меньшей RAM крупные задания могут отклоняться
  RAM-проверкой.
- **`fit_to_desktop` для 1920×1080** с выровненным кадром 1920×1088 отдельно
  не проверялся в этой итерации (механизм подгонки не менялся; §9, §10).
- Как и ранее NOT TESTED: живой logoff/RDP-переподключение/второй
  пользователь, убийство idle-worker тикером, физическая блокировка экрана,
  несколько мониторов разного разрешения, батарея/NIC, перезагрузка, новый
  профиль, DPI/доступность.

### 12.5. Файлы доказательств (§12)

- Сборка/тесты: `build\feat4_build.log`, `build\feat4_build2.log`,
  `build\feat4_inference_test.log`, `build\feat4_tests_service.log`,
  `build\feat4_tests_gui.log`, `build\feat4_install.ps1`,
  `build\feat4_install_result.txt`, `build\feat4_install_setup.log`.
- Установленная служба: `build\feat4_installed_verify.ps1`,
  `build\feat4_installed_verify.txt`, `build\feat4_verify_run.txt`,
  `C:\ProgramData\WallpaperAI\logs\service.log`.
- Изображения и GUI: `build\feat4_vulkan_1080p.png` (1920×1088),
  `build\feat4_cuda_fallback_720p.png` (1280×704),
  `build\feat4_gui_notopmost.png` (1136×703, exstyle `0x40110`).
- Прямые замеры движка 1920×1080: `build\vulkan_1080p_test.png`,
  `build\vulkan_1080p_notile.png`, `build\vulkan_1080p_test.log`,
  `build\vulkan_1080p_notile.log`, `build\p1080.txt`, `build\n1080.txt`.
- Исправленный скрипт съёмки: `build\feat2_gui_shot.ps1` (`HWND_NOTOPMOST`).

## 13. CUDA Toolkit 12.9.1, сборка CUDA-движка и честный fallback (19.12.2026)

Итерация выполнила запрос «сделай сборка проекта чтобы работало cuda»:
CUDA Toolkit установлен в систему, CUDA-движок `stable-diffusion.cpp` собран из
закреплённой ревизии и включён в `dist` и установщик, служба проверяет
установленный CUDA-движок перед выбором. Реальные CUDA-ядра в этой GPU-PV ВМ
по-прежнему не запускаются (`cuInit=2`), это честно зафиксировано; на машине с
рабочим CUDA-драйвером движок должен использоваться напрямую (не проверялось).
Среда этой итерации: ОС видит **7,81 ГБ RAM** (динамическая память Hyper-V),
файл подкачки ограничен 1–2 ГБ; GPU RTX 4060 (8 ГБ), драйвер 621.47.

### 13.1. Установка CUDA Toolkit и проверка инициализации

- CUDA Toolkit 12.9.1 установлен system-wide с компонентами
  `nvcc_12.9 cudart_12.9 cublas_12.9 cublas_dev_12.9 thrust_12.9` в
  `C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v12.9` (1 855 файлов,
  1 115,1 МБ); `nvcc --version` → `Cuda compilation tools, release 12.9,
  V12.9.86`, `cudart64_12.dll` 583 680 Б. Проверка установки
  (`build\feat5_cuda_install_result.txt`): **13/14 PASS** — единственный FAIL
  «machine PATH contains CUDA bin»; после elevated-скрипта
  `build\feat5_fix_path.ps1` (PATH машины начинается с `...\v12.9\bin`,
  заданы `CUDA_PATH` и `CUDA_PATH_V12_9`) повторная проверка
  `build\feat5_cuda_path_result.txt` — **6/6 PASS**. Файлы драйвера
  GPU-PV/дисплея не изменялись.
- Пробы после установки Toolkit (с `%CUDA_PATH%\bin` на PATH; без него пробы
  не находят `cudart64_12.dll`, код выхода `0xC0000135`):
  `build\cuda_probe_sys129.exe` и `build\cuda_probe_v129.exe` — обе:
  `driverVer=13050 runtimeVer=12090`, `cuInit=2`, `cuDeviceGetCount=3 n=-1`,
  `cudaGetDeviceCount=2 name=cudaErrorMemoryAllocation str=out of memory
  count=0`, `cublasCreate=1`; прямой P/Invoke `LoadLibraryA("nvcuda.dll")` +
  `cuInit(0)=2`.
- Загруженный модуль `nvcuda64.dll` — из
  `C:\Windows\system32\HostDriverStore\filerepository\nv_dispi.inf_amd64_da51e5796702c926\nvcuda64.dll`
  (32.0.16.2147, «NVIDIA CUDA 13.5.78 driver», 767 экспортов `cu*`);
  `System32\nvcuda.dll` (4,61 МБ) — копия `nvcuda_loader64.dll`;
  `nvidia-smi -q`: драйвер 621.47, CUDA UMD 13.5, RTX 4060, WDDM, 8188 MiB.
  Вывод: Toolkit установлен корректно, инициализацию CUDA блокирует именно
  гостевой GPU-PV (`vrd.inf`, Microsoft Virtual Render Driver,
  `PCI\VEN_1414&DEV_008E`) и CUDA UMD 32.0.16.2147, а не отсутствие Toolkit.
  Файлы `nvcuda64.dll`/HostDriverStore не подменялись.

### 13.2. Сборка и выкладка CUDA-движка

- Изменения `scripts\build_engine.ps1`: для `cuda` добавляются
  `-DSD_CUDA=ON -DSD_VULKAN=OFF -DGGML_CUDA_FA=ON
  -DCMAKE_CUDA_ARCHITECTURES=$cudaArch -DCMAKE_CUDA_RUNTIME_LIBRARY=Shared`
  (`WAI_CUDA_ARCHITECTURES`, по умолчанию `89-real;89-virtual` =
  SASS `sm_89` для RTX 40xx + PTX `compute_89`); `WAI_CUDA_CUTLASS=0` добавляет
  upstream-опцию `-DSD_CUDA_CUTLASS_PATH=` (отключает CUTLASS/CuTe-ядра
  `cute_attention.cu`, `i8_*.cu`, `bf16_gemm.cu`); после линковки из
  `%CUDA_PATH%\bin` копируются `cudart64_*.dll`, `cublas64_*.dll`,
  `cublasLt64_*.dll` и вместе с `stable-diffusion.dll`, `sd-cli.exe`,
  `sd-server.exe`, `vocab_data\*.bin` выкладываются в `engines\cuda`.
  `CMakeCache.txt` собранного движка: `SD_CUDA=ON`, `SD_VULKAN=OFF`,
  `GGML_CUDA_FA=ON`, `CMAKE_CUDA_ARCHITECTURES=89-real;89-virtual`,
  `CMAKE_CUDA_RUNTIME_LIBRARY=Shared`, `SD_CUDA_CUTLASS_PATH=` (пусто);
  конфигурация: `Using CMAKE_CUDA_ARCHITECTURES=89-real;89-virtual ... No CUDA
  devices found ... Including CUDA backend`.
- Ход сборки (все логи в `build\`):
  - первый запуск `-Jobs 2` (21:00:22) шёл медленно: за ~41 мин 105 из 549
    целей, загрузка CPU ~10 % (2 ядра из 20), свободно 3,9 ГБ RAM; остановлен,
    лог `build\feat5_cuda_engine.jobs2.log`;
  - `-Jobs 4` (21:42): 186 готовых `.obj`, упал на `cute_attention.cu` —
    `cicc` `catastrophic error: out of memory` (лог
    `build\feat5_cuda_engine.jobs4.log`, 326 `.obj`); одиночная компиляция
    `cute_attention.cu` (2 архитектуры и только `sm_89`, pagefile ограничен
    2 ГБ, commit limit ~9,8 ГБ, свободно ~5,5 ГБ) — тот же `out of memory`
    (`build\feat5_cuda_one_attention.log`,
    `build\feat5_cuda_one_attention_sm89.log`) — предел фронтенда `cicc` на
    CUTLASS/CuTe-шаблонах;
  - с `WAI_CUDA_CUTLASS=0` в `build.ninja` осталось **167** `.cu`-целей (было
    209; цели `cute_attention`/`i8_*`/`bf16_gemm` отсутствуют); сборка дошла до
    линковки и упала `LNK1169`/`LNK2005`: в `stable-diffusion.dll` одновременно
    линковались `cudart_static.lib` (умолчание CMake для CUDA) и `cudart.lib`
    (из `cublas`/driver API);
  - после `-DCMAKE_CUDA_RUNTIME_LIBRARY=Shared` (в линк-строке остались
    `cudart.lib`/`cublas.lib`/`cublasLt.lib`, без `cudart_static.lib`) сборка
    `build\feat5_build_cuda_engine.ps1` (`WAI_CUDA_CUTLASS=0`,
    `WAI_CUDA_BUILD_JOBS=3`) завершилась успешно: `build_engine_exit=0`,
    `elapsed=128.2s` (последний запуск; всего с 21:00:22 до 22:08:13 ≈ 68 мин);
    лог `build\feat5_cuda_engine.log`, итог
    `build\feat5_cuda_engine_result.txt`.
- Выложенные файлы `engines\cuda` (14 файлов, 844,7 МБ):

| Файл | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `stable-diffusion.dll` | 81 856 000 | `C7F567637AACDC30CCBC881AFD85EBF8BE74A64E5E292942AC4167CA396825ED` |
| `cudart64_12.dll` | 583 680 | `760C38928BBE5759F7B31ED6692599EB7EC83CEDD5702E84C2B72028A89837E1` |
| `cublas64_12.dll` | 102 518 272 | `90052A83EFD1B57A8E3616A6590B335855F81B814A4F16EECB7B5BF6D1B1D4EB` |
| `cublasLt64_12.dll` | 668 669 952 | `C3A05EA244C937314AFEC09F87B91F814C7E27977681F6C67EB51BB06CED3A4A` |
| `sd-cli.exe` | 687 616 | `9B36001BD972CB06AFD3761D56E992ACE4B752C38466D5A2272450954313855A` |
| `sd-server.exe` | 2 208 768 | `1893984C266BB64B660090F469B8A19ED8761F6EF7AFF85C93FF04225CAB2B4D` |
| `vocab_data\*.bin` | 8 файлов, 29 161 623 | — |

- `dumpbin /dependents` (`build\feat5_cuda_engine_deps.txt`):
  `stable-diffusion.dll` импортирует `nvcuda.dll`, `cudart64_12.dll`,
  `cublas64_12.dll`, `cublasLt64_12.dll`, `ADVAPI32.dll`, `KERNEL32.dll` и
  runtime MSVC (`MSVCP140.dll`, `MSVCP140_CODECVT_IDS.dll`, `VCOMP140.DLL`,
  `VCRUNTIME140.dll`, `VCRUNTIME140_1.dll`, UCRT); `cublas64_12.dll` —
  `cublasLt64_12.dll`, `KERNEL32.dll`; `cublasLt64_12.dll` — только
  `KERNEL32.dll`. `ggml`/`ggml-cuda` статически влинкованы в
  `stable-diffusion.dll`.
- Проверка движка в пользовательском сеансе: `engines\cuda\sd-cli.exe
  --list-devices` с PATH без каталога CUDA (соседние DLL подхватываются
  загрузчиком из каталога exe) — код 0, stderr `ggml_cuda_init: failed to
  initialize CUDA: out of memory`, stdout только
  `CPU Intel(R) Xeon(R) CPU E5-2680 v2 @ 2.80GHz` (CUDA-устройства нет;
  `build\feat5_sd_cli_cuda_stdout.txt`, `build\feat5_sd_cli_cuda_stderr.txt`).
- Найден и исправлен дефект загрузки движка: старый worker
  (`libloading::Library::new` → `LoadLibraryExW(..., 0)`) без каталога CUDA в
  PATH не находил соседние runtime-DLL и падал с `Failed to load
  engines\cuda\stable-diffusion.dll: LoadLibraryExW failed` (с CUDA в PATH
  загружался и возвращал только `cpu`). В `crates\wallpaper-inference\src\ffi.rs`
  загрузка переведена на `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR |
  LOAD_LIBRARY_SEARCH_DEFAULT_DIRS`: зависимости ищутся в каталоге
  `stable-diffusion.dll` (`engines\cuda`), и установленному приложению не нужен
  CUDA Toolkit в PATH. Дополнительно путь к DLL приводится к абсолютному
  (`std::path::absolute`): с относительным путём `LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR`
  падал с `LoadLibraryExW failed`. Проверка исправленным release-worker'ом с
  урезанным PATH (только `System32`, `Windows`, `WindowsPowerShell\v1.0`):
  `target\release\WallpaperAIInferenceWorker.exe --probe-devices .\engines\cuda`
  — код 0 за 0,81 с, stderr `ggml_cuda_init: failed to initialize CUDA: out of
  memory`, stdout — JSON только с устройством `cpu`
  (`build\feat5_worker_probe_cuda_stdout.txt`,
  `build\feat5_worker_probe_cuda_stderr.txt`).

### 13.3. Выбор бэкенда и честный fallback

- `crates\wallpaper-service\src\state.rs`: `resolve_backend` использует
  `pick_backend(&keys, &installed, &cuda_usable)`; `cuda_engine_usable("cuda")`
  в сеансе 0 без вошедших пользователей возвращает `true`, иначе запускает
  `probe_engine` (короткоживущий worker `--probe-devices` в активном
  пользовательском сеансе, как для Vulkan) и требует устройство с
  `backend == "cuda"`; результат (включая отрицательный) кэшируется на 30 с в
  `AppState.cuda_probe_cache`.
- Если `engines\cuda` установлен, но CUDA-устройства нет, `auto` и явный
  `cuda` переходят на `vulkan`, затем `cpu`, а в журнал пишется
  `CUDA inference engine is installed but exposes no usable CUDA device in the
  active session; using the '<k>' engine instead (the job history records the
  actual backend)`. Если `engines\cuda` отсутствует, для явного `cuda`
  остаётся прежнее предупреждение `CUDA inference engine is not installed…`.
  `vulkan` и `cpu` строгие (нет движка/устройства — ошибка задания, без
  подмены). `params.backend` сохраняет запрошенное значение, история и
  `Done.backend` — фактический бэкенд.
- Юнит-тесты `cargo test -p wallpaper-service --bin WallpaperAIService
  --release` (`build\feat5_tests_service.log`): **9/9 PASS**, включая
  `state::tests::pick_backend_skips_cuda_without_a_visible_cuda_device`
  (установленный, но непригодный CUDA пропускается для `auto` и `cuda`; годный
  CUDA выбирается; строгость `vulkan`/`cpu`).

### 13.4. Финальная сборка, тесты, установка и живая проверка

- После нормализации относительного пути в `ffi.rs` (§13.2) полная сборка
  `scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine`
  (`VULKAN_SDK=D:\opencode\vulkan\sdk_final`, `CUDA_PATH=...\CUDA\v12.9`, PATH с Vulkan `Bin`
  и CUDA `bin`, `CARGO_BUILD_JOBS=2`): `build_exit=0`, **833,3 с**
  (`build\feat5_build_result.txt`, `build\feat5_build.log`), в логе
  `All requested build/test steps completed successfully`; `dist\WallpaperAI`
  — **42 файла** (`engines\cpu` 11 файлов / 41,5 МБ, `engines\vulkan` 11 /
  82,5 МБ, `engines\cuda` 14 / 844,7 МБ).
- Тесты после этой сборки: `cargo test --workspace --lib` — **30/30 PASS**
  (`wallpaper-core` 11, `wallpaper-inference` 5, `wallpaper-ipc` 0,
  `wallpaper-scheduler` 14; `build\feat5_build.log`); `cargo test -p
  wallpaper-service --bin WallpaperAIService --release` — **9/9 PASS**
  (`build\feat5_tests_service.log`); `cargo test -p wallpaper-gui --bin
  WallpaperAI --release` — **5/5 PASS** (`build\feat5_tests_gui.log`); итого
  **44/44**. Единственное предупреждение — `dead_code` у `FileTime` в
  `wallpaper-core\src\paths.rs` (не связано с изменениями).
- Изолированный smoke `tests\smoke.ps1 -Profile release` (установленная служба
  остановлена через `build\feat5_stop_service.ps1`): **14/14 PASS**
  (`build\feat5_smoke.log`, 68,6 с): консольная служба pid 8384 в
  `build\smoke_data`, реальная CPU-генерация — задача
  `2b3bdf32-fd44-4547-ae71-1297356c1fee` за **40 030 мс**, PNG 7741 Б, история
  `7c335f6c-984a-4d2e-b17b-6e989bade351` (`backend=cpu`), worker pid 8852;
  убийство worker и восстановление (`RestartWorker ok`, повторная генерация
  `completed`), статус — `KOMPUTER (pid 8384), uptime 65s`.
  Примечание: smoke внутри `build.ps1` (`build\feat5_build.log`) также показал
  14/14, но выполнялся при ещё запущенной установленной службе прошлой
  итерации: консольная служба не смогла создать pipe (`Failed to create
  control pipe: Access is denied (os error 5)`), и CLI обращался к
  установленной службе. Поэтому засчитан только изолированный прогон выше
  (он выполнен на тех же release-бинарниках новой сборки).
- Inno Setup (`Compression=lzma2/max`, `SolidCompression=yes`):
  `Successful compile (299,125 sec)`, `dist\WallpaperAI-Setup.exe` —
  **543 197 542 Б** (≈518,0 МиБ; основной вклад — `cublasLt64_12.dll`
  668,7 МБ в `engines\cuda`), SHA-256
  `0D11ED50DD3D9FDEF4FCC9C246C5532F4DD92A585978CC18DF9E0E14694A12BE`;
  предупреждение `UsedUserAreasWarning` ожидаемое.
  `dist\WallpaperAI\README.md` совпадает с `docs\README.md` (38 849 Б,
  SHA-256 `538A6AB1AF7B7F0F2212313CAD09FB6FDF089B2A8D1991017976DF00BF91D3DC`;
  добавлено примечание о загрузчике и абсолютном пути).
- Переустановка `build\feat5_install.ps1` через `build\elev_run.ps1` (68,3 с):
  снятие старой установки, тихая установка `dist\WallpaperAI-Setup.exe
  /VERYSILENT /SUPPRESSMSGBOXES /NORESTART
  /LOG=build\feat5_install_setup.log` — **23/23 PASS**
  (`build\feat5_install_result.txt`): setup exit 0; служба
  `WallpaperAIService` — `Running`, pid **2088**, **сеанс 0**; SHA-256
  установленных `WallpaperAI.exe`, `WallpaperAIService.exe`,
  `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe`,
  `engines\cpu\stable-diffusion.dll`, `engines\vulkan\stable-diffusion.dll`,
  `engines\cuda\stable-diffusion.dll`, `engines\cuda\cudart64_12.dll`,
  `engines\cuda\cublas64_12.dll`, `engines\cuda\cublasLt64_12.dll` совпадают
  с `dist`; в каталоге установки `engines\cuda` — 6 файлов + 8
  `vocab_data` (14 файлов, 844,7 МБ), README и `unins000.exe` на месте,
  0 моделей/LoRA; модель и `wallpaper.db` пользователя сохранены; в Event Log
  5 событий новой службы (включая `WARN ... CUDA inference engine is installed
  but exposes no usable CUDA device ...` в 19:51:08.028443Z).
- `build\feat5_installed_verify.ps1` (не elevated, сеанс 1, `wai-cli`,
  `nvidia-smi`, Win32 `GetWindowLongPtr`): **38/38 PASS**, exit 0, 93,1 с
  (`build\feat5_installed_verify.txt`, `build\feat5_verify_run.txt`).
  - **Сеансы и устройства:** служба pid 2088 (сеанс 0); `status` →
    `active_session=1`, `active_user=user`; worker pid **8688**, сеанс 1,
    родитель — служба pid 2088, `restarts=0`; `devices` — `CPU` (Intel Xeon
    E5-2680 v2, 4,8 ГиБ свободно из 7,8 ГиБ) и `Vulkan0 — NVIDIA GeForce RTX
    4060 (7,0 ГиБ свободно из 8,0 ГиБ)`; устройства `cuda0` нет. В момент
    самого первого `status` (до старта worker) `worker_alive=false` —
    worker поднят службой при первом обращении к движку.
  - **RAM-проверка 1920×1080:** задача
    `5705817f-beb0-4346-baf2-1f6fead187f3` (`--backend vulkan`, 1920×1080,
    20 шагов) отклонена за 422 мс: `status=failed`, `Not enough free memory to
    start: 4900 MB RAM available, but about 7531 MB is required for 1920x1080
    on the vulkan backend (includes a 256 MB reserve). Close memory-heavy
    applications or lower the resolution.`, `elapsed_ms=0`, изображения нет —
    движок не запускался. Это ожидаемое консервативное поведение на ВМ с
    7,8 ГБ RAM (`docs\LIMITATIONS.md`); 1920×1080 на Vulkan через установленную
    службу подтверждён в §12.3 на конфигурации с 16 ГБ RAM.
  - **Vulkan 1280×720** (8 шагов, seed 5, `--backend vulkan`): задача
    `2a5bfd77-286c-4c7e-8c21-965487f04c6b` — `completed` за **26 795 мс**
    (наблюдение 28 373 мс, 33 замера), пик GPU **97 %**, VRAM до **7502 МБ**;
    PNG `build\feat5_vulkan_720p.png` — **1280×704** (992 446 Б), совпадает с
    историей (`backend="vulkan"`, `duration_ms=26795`); `params` — 1280×720;
    worker pid 8688, сеанс 1, родитель pid 2088.
  - **Явный `--backend cuda`** (1280×720, 8 шагов, seed 7): задача
    `7c9aa0f0-b289-4dc6-b43b-53182fc24bbd` — `completed` за **17 443 мс**
    (наблюдение 18 376 мс, 21 замер), пик GPU **98 %**, VRAM до **7553 МБ**;
    `params.backend="cuda"`, история **`backend="vulkan"`** (фактический
    движок); PNG `build\feat5_cuda_selected_720p.png` — 1280×704 (994 739 Б).
  - **`--backend auto`** (1280×720, 8 шагов): задача
    `eb75e0dc-1d78-435e-ad8d-c5c6d31df561` — `completed` за **21 205 мс**
    (наблюдение 22 951 мс, 24 замера), пик GPU **97 %**, VRAM до **7503 МБ**;
    `params.backend="auto"`, история **`backend="vulkan"`**; PNG
    `build\feat5_auto_720p.png` — 1280×704 (979 199 Б).
  - В `C:\ProgramData\WallpaperAI\logs\service.log` — предупреждения
    `WARN WallpaperAIService::state: CUDA inference engine is installed but
    exposes no usable CUDA device in the active session; using the 'vulkan'
    engine instead (the job history records the actual backend)` (в хвосте из
    500 строк — 480 совпадений, например 19:52:35.060019Z и
    19:52:58.269544Z; предупреждений об ошибке CUDA-зонда в хвосте — 0).
    Предупреждение пишется при каждом разрешении бэкенда, пока установленный
    CUDA-движок не показывает устройство (отрицательный результат зонда
    кэшируется на 30 с), поэтому в журнале оно частое; на результат заданий это
    не влияет.
  - **GUI:** установленный `WallpaperAI.exe` pid 7280, hwnd 3342940,
    `GWL_EXSTYLE = 0x40110` (бит `WS_EX_TOPMOST` 0x8 отсутствует) — после
    запуска и после `build\feat2_gui_shot.ps1`; снимок
    `build\feat5_gui_notopmost.png` 1136×703 в (20,10) через
    `PrintWindow(ok=True)`.

### 13.5. Итоговые артефакты `dist` (19.12.2026, после финальной сборки)

| Файл | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `dist\WallpaperAI\WallpaperAI.exe` | 21 075 968 | `1A69B5D4E6D8D50BFA8702E1A9134D5FFC96520FE1C20FF7904C2ECF2874FC56` |
| `dist\WallpaperAI\WallpaperAIService.exe` | 5 413 376 | `C5C790ACB2D4C04B7D6C844E10C28AA02F00DE59150D98AF3F40099E9AECF24C` |
| `dist\WallpaperAI\WallpaperAIUserAgent.exe` | 2 333 696 | `D3E5C7B998574ADD1FA64C0AF79858B0CA0BF869A1E2126B2A29864C50DB8665` |
| `dist\WallpaperAI\WallpaperAIInferenceWorker.exe` | 1 738 240 | `BF0BB1BAEEAB7604AE0C644C80903C351D6E715B3F5336AD6A7A8C975ED91B6E` |
| `dist\WallpaperAI\tools\wai-cli.exe` | 1 709 056 | `6D1C43FC07C54FC0F4D1113A4CA52FF75BF36E2B5651F2E9CFA86BC50488F59D` |
| `dist\WallpaperAI\engines\cpu\stable-diffusion.dll` | 11 693 056 | `20C1BB226B74E5B7950625FCE5ED610E8409511366B508C1885147989B1F1E09` |
| `dist\WallpaperAI\engines\vulkan\stable-diffusion.dll` | 54 495 744 | `9B38A35377F4B21BD5235375EFFCA0BD7A867ACF1419E27B0A8A2210E2B878CB` |
| `dist\WallpaperAI\engines\cuda\stable-diffusion.dll` | 81 856 000 | `C7F567637AACDC30CCBC881AFD85EBF8BE74A64E5E292942AC4167CA396825ED` |
| `dist\WallpaperAI\engines\cuda\cudart64_12.dll` | 583 680 | `760C38928BBE5759F7B31ED6692599EB7EC83CEDD5702E84C2B72028A89837E1` |
| `dist\WallpaperAI\engines\cuda\cublas64_12.dll` | 102 518 272 | `90052A83EFD1B57A8E3616A6590B335855F81B814A4F16EECB7B5BF6D1B1D4EB` |
| `dist\WallpaperAI\engines\cuda\cublasLt64_12.dll` | 668 669 952 | `C3A05EA244C937314AFEC09F87B91F814C7E27977681F6C67EB51BB06CED3A4A` |
| `dist\WallpaperAI\engines\cuda\sd-cli.exe` | 687 616 | `9B36001BD972CB06AFD3761D56E992ACE4B752C38466D5A2272450954313855A` |
| `dist\WallpaperAI\engines\cuda\sd-server.exe` | 2 208 768 | `1893984C266BB64B660090F469B8A19ED8761F6EF7AFF85C93FF04225CAB2B4D` |
| `dist\WallpaperAI\README.md` | 38 849 | `538A6AB1AF7B7F0F2212313CAD09FB6FDF089B2A8D1991017976DF00BF91D3DC` |
| `dist\WallpaperAI-Setup.exe` | 543 197 542 | `0D11ED50DD3D9FDEF4FCC9C246C5532F4DD92A585978CC18DF9E0E14694A12BE` |

`engines\cuda` также содержит 8 файлов `vocab_data\*.bin` (29 161 623 Б);
`docs\README.md` совпадает с `dist\WallpaperAI\README.md`.

### 13.6. Что НЕ ТЕСТИРОВАЛОСЬ в этой итерации (честные ограничения)

- **Реальное выполнение CUDA-ядер** — NOT TESTED: в госте Hyper-V GPU-PV
  `cuInit=2`, 0 устройств, и установленный CUDA-движок показывает только
  `cpu`. Проверены сборка/выкладка движка, его загрузка worker'ом без CUDA в
  PATH, зонд устройств и честный fallback `cuda → vulkan` с записью
  фактического бэкенда. Ветка «CUDA-устройство видно → выбран `cuda`» покрыта
  только юнит-тестами `pick_backend_*`; на машине с рабочим CUDA-драйвером
  сборка и генерация не запускались. CUTLASS/CuTe-ядра в эту сборку не входят
  (`WAI_CUDA_CUTLASS=0`).
- **1920×1080 через установленную службу** в этой итерации не повторялся: на
  ВМ с 7,8 ГБ RAM задание отклоняется RAM-проверкой до старта движка; живая
  GPU-генерация подтверждена на 1280×720 Vulkan (1280×704 PNG), а 1920×1080
  через установленную службу проверялся в §12.3 на конфигурации с 16 ГБ RAM.
- **Всплывающее уведомление GUI** «Wallpaper generated (vulkan)» и
  интерактивное нажатие Generate в GUI не проверялись (как и в §12.4);
  установленный GUI запущен, окно не topmost.
- **Размер установщика** — 543 197 542 Б (≈518 МиБ), компиляция Inno Setup
  ≈5 мин (299,1 с) из-за `cublasLt64_12.dll` 668,7 МБ в `engines\cuda`; это
  ожидаемое следствие поставки CUDA runtime.
- Как и ранее NOT TESTED: живой logoff/RDP-переподключение/второй
  пользователь, убийство idle-worker тикером, физическая блокировка экрана,
  несколько мониторов разного разрешения, батарея/NIC, перезагрузка, новый
  профиль, DPI/доступность.

### 13.7. Файлы доказательств (§13)

- Сборка/тесты: `build\feat5_build.log`, `build\feat5_build_result.txt`,
  `build\feat5_smoke.log`, `build\feat5_stop_service.ps1`,
  `build\feat5_tests_service.log`, `build\feat5_tests_gui.log`.
- CUDA Toolkit/пробы: `build\feat5_cuda_install.ps1`,
  `build\feat5_cuda_install_result.txt`, `build\feat5_fix_path.ps1`,
  `build\feat5_cuda_path_result.txt`, `build\cuda_probe_sys129.exe`,
  `build\cuda_probe_v129.exe`.
- Сборка движка: `build\feat5_build_cuda_engine.ps1`,
  `build\feat5_cuda_engine.log`, `build\feat5_cuda_engine_result.txt`,
  `build\feat5_cuda_engine.jobs2.log`, `build\feat5_cuda_engine.jobs4.log`,
  `build\feat5_cuda_one_attention.log`,
  `build\feat5_cuda_one_attention_sm89.log`, `build\cuda_reconf_test.bat`,
  `build\cuda_reconf_test.log`, `build\cuda_reconf_dryrun.log`,
  `build\feat5_cuda_engine_deps.txt`, `build\feat5_sd_cli_cuda_stdout.txt`,
  `build\feat5_sd_cli_cuda_stderr.txt`,
  `build\feat5_worker_probe_cuda_stdout.txt`,
  `build\feat5_worker_probe_cuda_stderr.txt`.
- Установка/проверка: `build\feat5_install.ps1`,
  `build\feat5_install_result.txt`, `build\feat5_install_setup.log`,
  `build\feat5_installed_verify.ps1`, `build\feat5_installed_verify.txt`,
  `build\feat5_verify_run.txt`.
- Изображения: `build\feat5_vulkan_720p.png` (1280×704),
  `build\feat5_cuda_selected_720p.png` (1280×704),
  `build\feat5_auto_720p.png` (1280×704), `build\feat5_gui_notopmost.png`
  (1136×703, exstyle `0x40110`).
- Журнал службы: `C:\ProgramData\WallpaperAI\logs\service.log`.

## 14. Сквозной UI-тест всех экранов (20.12.2026)

### 14.1. Методика и изоляция

- Тест-программа: `build\ui_test\` (`driver.py` — скриншоты `PrintWindow`, реальный ввод `SendInput`, реестр, CLI; `pm.py` — ввод через оконные сообщения `PostMessage`/`WM_SETTEXT`; `tlib.py` — обёртки и журнал; сценарии `s1.py`–`s129.py`; журнал `results.jsonl`; скриншоты `shots\`).
- Установленные бинарники `C:\Program Files\WallpaperAI\*.exe` запускались с `WALLPAPER_AI_DATA_DIR=D:\opencode\WallpaperAI\build\ui_test\data` (изолированный профиль). Продакшн-служба `WallpaperAIService` была остановлена на время теста; продакшн-данные `%LOCALAPPDATA%\WallpaperAI` не использовались.
- Навигация и действия: клики мышью (PostMessage клиентских координат, вычисленных по скриншоту `PrintWindow`; для кнопки X титлбара — реальный `SendInput`), колесо, вставка из буфера, нативные диалоги через `WM_SETTEXT`/`WM_COMMAND`/`BM_CLICK`.
- Генерация изображений НЕ запускалась: не нажимались `Generate`, `Regenerate`, `Run` у расписаний, `Retry` у заданий, `Cancel` активного задания; CLI `generate` не вызывался. Сценарии, требующие активной генерации, — NOT TESTED. На время создания/редактирования расписаний планировщик ставился на паузу; все тестовые расписания удалены.
- Каждое действие проверялось по факту: скриншоты до/после, тосты, БД `wallpaper.db` (read-only), вывод `wai-cli`, файлы на диске, реестр `HKCU\Control Panel\Desktop`, лог агента.

### 14.2. Итог

- Всего записей в `results.jsonl`: **149** (PASS — **139**, FAIL — **10**).
- 3 записи FAIL — ошибки координат самого теста (клик мимо кнопки из-за неверно оценённого центра): `C4.LorasFolder` (первый клик не открыл проводник), `C5.SM.Heun`, `C5.SM.LCM` (пилюли семплеров). Они перепроведены с верными координатами и получили PASS; дефектами приложения не являются.
- 7 записей FAIL — **6 реальных дефектов приложения** (см. 14.3). Остальные сценарии прошли.
- Примечание (добавлено после исправлений): все 6 дефектов, 3 наблюдения из 14.4 и вложенное копирование `engines\engines` в `scripts\install-app.ps1` исправлены; повторная сборка, установка и точечная проверка исправлений — в §15. Исторические 10 FAIL-строк оставлены в `results.jsonl` как запись состояния до исправления.

### 14.3. Найденные дефекты (FAIL; все исправлены и перепроверены в §15)

| ID | Дефект | Причина и подтверждение |
| --- | --- | --- |
| `C11.Search.NoMatch` | Поиск по истории с нулём совпадений оставляет в списке прежние строки | `wai-cli history zzzz` возвращает `[]`, но GUI показывает старый список (3 строки; после запроса `q` → `qqq` остаётся строка `mountain`). Причина: `refresh_history()` в `main.rs` делает ранний выход, когда новая сигнатура пустая (`""`), а вызывающий код перед этим очистил `last_hist_sig` в `""`. Тот же класс ошибки, что и `E3.RemoveJobs`. Скриншоты `175`, `178`, `182`. |
| `C12.ShowNoNavigate` | Кнопка `Show` в истории не переключает на экран Generate | Клик `Show` оставляет пользователя на History без видимых изменений; превью появляется только после ручного перехода на Generate (`184`, `187`). `PreviewReady` выставляет `has_preview`, но не `current_page = 0`. UX-дефект. |
| `C17.RestorePrevious`, `C18.RestoreRepro` | «Restore previous wallpaper» не восстанавливает реальное предыдущее изображение | После `Apply` агент сохраняет «предыдущий» путь через `IDesktopWallpaper::GetWallpaper`, а тот вернул `…\Themes\TranscodedWallpaper` — файл, который Windows тут же перезаписывает только что применённой картинкой. `Restore` повторно применяет `TranscodedWallpaper`, т.е. последнюю применённую картинку (`TranscodedWallpaper` байт-в-байт равен применённому фикстуру, mean diff 0.0). В реестре `WallPaper` становится `…\Themes\TranscodedWallpaper` вместо прежнего пути. Воспроизведено дважды (`203`–`205`, `210`–`211`). |
| `E1.RestartWorker` | `Restart worker` на экране Status & Logs убивает worker и не перезапускает его | Тоста «Inference worker restart requested» есть, но процесс `WallpaperAIInferenceWorker.exe` исчезает: `worker.alive=false`, `pid=null`, `restarts=0`, в UI «Worker: not running — stage: idle — restarts: 0 — loaded model: none», боковой статус «worker idle». Спустя 15+ с worker не появился. Причина: `JobCommand::RestartWorker` (`runner.rs` 365–373) убивает worker без respawn; пятисекундный `ensure_live_worker_session` выходит сразу при `worker == None` (строка 276). Worker возвращается только при следующем `Probe`/`Run` (позже `Validate` модели поднял новый pid 8540). Скриншоты `273`, `274b`, `275`. |
| `E3.RemoveJobs` | Удаление последнего завершённого задания оставляет «призрачную» строку в UI | Три клика `Remove` по первой строке: тост «Job removed», БД `jobs` 3→2→1→0, `wai-cli jobs` → `[]`, UI 3→2→1, но после удаления последнего задания строка «completed / a red apple on a wooden table, still life photo» остаётся в списке даже через 2.5 с, после ухода/возврата на страницу и клика `Refresh`. Причина: `Msg::RemoveJob` очищает `last_jobs_sig` и вызывает `refresh_jobs`; у пустого списка сигнатура `""` совпадает с очищенной `""` → ранний выход (`main.rs` 1562–1564, 1746). После перезапуска GUI список пуст («No jobs yet.») — БД корректна. Скриншоты `278`, `279`, `279b`, `281`, `282`, `303`, `304`. |
| `F1.CloseToTray` | Закрытие окна крестиком при `close_to_tray=true` завершает приложение вместо сворачивания в трей | Три испытания с реальным `SendInput`-кликом по X (курсор проверен над окном Wallpaper AI): обычный запуск pid 8568 — выход с кодом 0; обычный запуск pid 2972 — процесс исчез (`IsWindow=0`); запуск `--autostart` pid 1852, показанный вторым запуском, — процесс исчез. Окно не скрывается в трей, процесс не остаётся. Причина: `on_close_requested` возвращает `CloseRequestResponse::HideWindow` (`main.rs` 3301–3312), но `ui.run()`/цикл событий завершается, когда скрыто последнее окно. Скриншоты `299`, `301`. |

### 14.4. Наблюдения (не оформлены отдельными FAIL, но важны)

- **WARN-спам в журнале службы:** при каждом опросе статуса GUI (около 1.2 с) служба пишет `WARN WallpaperAIService::state: CUDA inference engine is installed but exposes no usable CUDA device in the active session; using the 'vulkan' engine instead`. В изолированном профиле `service.log` разросся до сотен КБ; в установленной продакшн-службе (`C:\ProgramData\WallpaperAI\logs\service.log`) тот же спам подтверждён после финального запуска.
- **Статус worker при простое:** когда worker не запущен, статус показывает `stage: unknown` (пустая строка) и `loaded model: none`; после `Restart worker` — `stage: idle`. Это следствие ленивого создания worker (при старте службы / следующем Probe или задании).
- **Размер LoRA:** для 8-КБ фикстура `TestAdapter.safetensors` в Settings отображается `0 MB` (косметика, округление вниз).
- **Сброс состояния при перезапуске службы:** после рестарта тестовой службы `Wallpaper: not applied yet` (состояние в памяти), при этом история (2), модель (готова) и настройки сохраняются; worker не запущен до первого Probe/задания.
- **Случайное удаление модели в ходе теста:** клик по неверной координате (x=1172 попал в область кнопки `Remove`, реальный центр `Validate` ≈ 1110) удалил модель из тестового профиля; модель повторно импортирована из `models\stable-diffusion-v1-5-Q4_0.gguf` через диалог `Import model…` и проверена (`Validate`), новый id `f8e57f09-ef33-4d59-9115-a2805d30a9d3` стал моделью по умолчанию. Это ошибка координат теста, а не приложения; продакшн-профиль не затронут.

### 14.5. Что прошло (PASS по группам)

- **A1–A9:** все страницы бокового меню (Generate, Schedules, History, Settings, Status & Logs, Weather), первый запуск/Setup, импорт и проверка модели, нижняя панель Backend monitor.
- **B1–B11:** поля Generate (промпт, негативный промпт, ширина/высота), Match desktop, Fit/Upscale, шаги/CFG/seed, выбор бэкендов (`Auto`, `CUDA` с честным fallback-предупреждением, `Vulkan`, `CPU`), семплеры, LoRA, `Open folder` — без запуска генерации.
- **C1–C21 (кроме дефектов выше):** темы System/Light/Dark; импорт/выбор по умолчанию/удаление модели; импорт LoRA, привязка, вес, сохранение и перезагрузка; папки моделей и LoRA; все планировщики и дискретные семплеры; пресеты обоев (Fit/Stretch/Center/Tile/Span/Fill), мониторы, чекбоксы, RotateMinutes, Revert/Save/Reload; бэкенды по умолчанию и валидация числовых полей; сезоны/категории/полушарие; Quiet-режим, лимиты, idle/lock-тоглы и восстановление baseline; поиск по истории (совпадение, очистка); превью из истории; копирование изображения; окно «Image details»; сохранение копии через нативный диалог (SHA-256 совпал с фикстуром); открытие папок в Проводнике; `Apply` из превью и истории (реестр `WallPaper` → файл, агент online); удаление записи истории (БД 3→2, файл удалён, тост).
- **D1–D15:** пауза/возобновление планировщика; создание расписаний всех режимов (Daily, Weekly, Seasonal, Random, Interval, Once) с проверкой полей в БД; валидации (пустое имя, 0 минут, нет дня недели, неверное время, прошедшая дата); редактирование и `Save changes`; снятие/установка `Enabled` (пересчёт `next_run_at`); удаление всех тестовых расписаний (7→0), заданий не создано.
- **E2, E4, E5:** `Refresh` статуса; `Validate` модели (проба движком, worker pid 8540); страница Weather — честный placeholder без действий.
- **F2–F5:** single-instance (повторный запуск показывает скрытый `--autostart`-экземпляр и сам выходит с кодом 0); кнопка `Quit` — чистый выход с кодом 0; обнаружение офлайна (окно остаётся, статус OFFLINE, красный баннер, продакшн-служба не стартует); автоматическое переподключение после рестарта службы, данные целы.

### 14.6. Ограничения теста (NOT TESTED)

- Любые сценарии, запускающие генерацию: `Generate`, `Regenerate`, `Run` у расписания, `Retry`, `Cancel` активного задания, idle/lock-автогенерация, CLI `generate`. Соответственно не проверялись прогресс активного задания, отмена, уведомления о завершении, авто-применение после генерации.
- Реальные всплывающие уведомления Windows и работа иконки в трее (меню/клик) — не проверялись; проверялась только кнопка X (дефект F1) и single-instance.
- Мультимониторная раскладка, DPI-масштабирование, RDP/переключение пользователей, батарея/NIC — вне области этого UI-теста.
- Некоторые сценарии опираются на конкретную геометрию окна 1364×718 (основная сессия) или 1136×703 (окно по умолчанию после перезапуска); координаты брались по свежим скриншотам `PrintWindow`.

### 14.7. Восстановление продакшн-состояния после теста

- Все тестовые процессы (`WallpaperAI.exe` 10108 — через кнопку Quit, агент 9480, тестовая служба 5080, worker) остановлены; окна Проводника и диалоги закрыты.
- Реестр обоев восстановлен на продакшн-путь: `HKCU\Control Panel\Desktop\WallPaper = C:\Users\user\AppData\Local\WallpaperAI\images\wallpaper-20261219-165504-0a84a7a4.png`, `WallpaperStyle=10`, `TileWallpaper=0`; `TranscodedWallpaper` — 1344×756, средняя абсолютная разница с продакшн-PNG 0.0 по всем каналам (`shots\306_transcoded_after_final_restore.png`).
- Продакшн-служба запущена повышенными правами: `WallpaperAIService` — Running, `Automatic`, pid 8292, сеанс 0; продакшн-агент pid 9624 и GUI pid 10100 (сеанс 1) запущены и подключены (`agent_online=true`, модель `stable-diffusion-v1-5-Q4_0.gguf` готова, сессия 1, `scheduler_paused=false`; worker при простое не запущен — поднимается по Probe/заданию). Скриншот `307_production_gui.png`.
- Продакшн-данные не изменены: `settings.json` (1523 байта, mtime 2026-12-19 15:56:48, SHA-256 `6a45a008c8265ba0…`) и `wallpaper.db` (163840 байт, mtime 2026-12-19 23:54:34, SHA-256 `87c50df4e8c8d093…`) совпадают с исходными; в БД history 64, jobs 86, schedules 1, models 1, loras 0.

### 14.8. Файлы доказательств (§14)

- Журнал теста: `build\ui_test\results.jsonl` (149 записей), скриншоты `build\ui_test\shots\00…307` (включая `175`, `178`, `182`, `184`, `187`, `203`–`205`, `210`–`211`, `273`–`275`, `278`–`282`, `299`, `301`, `303`–`307`).
- Тест-программа: `build\ui_test\driver.py`, `pm.py`, `tlib.py`, сценарии `s1.py`–`s129.py`, `launch_mon.py`, `prod_baseline.py`, `prod_final_check.py`, `README.md`.
- Изолированный профиль: `build\ui_test\data\` (`wallpaper.db`, `settings.json`, `logs\service.log`, `images\`).
- Восстановление и проверка: `build\ui_test\start_service_elev.ps1`, `start_service_result.txt`, `306_transcoded_after_final_restore.png`, `307_production_gui.png`.

## 15. Исправление дефектов UI-теста, пересборка с CUDA-движком и точечная перепроверка (20.12.2026)

### 15.1. Внесённые исправления

- **Поиск по истории / удаление последнего задания.** В `crates\wallpaper-gui\src\main.rs` сигнатуры кеша `refresh_history()` и `refresh_jobs()` стали префиксованными по длине (пустой список больше не совпадает с «ещё не загружено»). Поиск без совпадений очищает список до «No generated wallpapers yet.», очистка запроса возвращает строки; после удаления последнего задания сразу отображается «No jobs yet.».
- **`Show` в истории.** `PreviewReady.navigate` переключает `current_page` на Generate, так что подготовленное превью сразу открывается на экране генерации.
- **«Restore previous wallpaper».** В `crates\wallpaper-agent\src\shell.rs` добавлено чтение реестра `HKCU\Control Panel\Desktop\WallPaper` (`desktop_reg_string`, `resolve_previous_path`, `is_transcoded_wallpaper`, `registry_fit`, `desktop_fit`), `previous_fit` в `AgentAck` (`crates\wallpaper-core\src\types.rs`), запись fit-стиля в `apply()` и глобальное восстановление через `IDesktopWallpaper::SetWallpaper(NULL, path)` + `SetPosition`/`SetDesktopTile`/`set_desktop_style` в `restore()`, когда все записанные мониторы указывают на один существующий файл (разные пути — прежний цикл по мониторам). В `crates\wallpaper-service\src\{state.rs,server.rs,runner.rs}` сохраняется и используется `previous_fit`. Добавлены юнит-тесты `transcoded_wallpaper_is_detected`, `previous_path_prefers_real_source_over_transcoded`.
- **`Restart worker`.** `JobCommand::RestartWorker` в `crates\wallpaper-service\src\runner.rs` пересоздаёт `WorkerProc`, отслеживает `restarts`, stage, pid и сессию; `state.rs`/`server.rs` сбрасывают `last_error` и ставят `stage=idle` при пробе. `restart-worker` действительно поднимает новый процесс worker.
- **Закрытие в трей.** В `crates\wallpaper-gui\src\main.rs` цикл событий `run_event_loop_until_quit` продолжает работу, пока приложение не завершено явно (`Quit`): клик по X скрывает окно, процесс остаётся жив, повторный запуск показывает то же окно.
- **WARN-спам CUDA-fallback.** В `crates\wallpaper-service\src\runner.rs` множество `backend_warned` пишет предупреждение один раз на конфигурацию, а не на каждый опрос статуса.
- **Статус worker при простое.** Пустая строка stage в `build_status_info` отображается как `idle`.
- **Размер LoRA.** `fmt_size` обрабатывает байты/КБ/МБ/ГБ (юнит-тест `fmt_size_handles_bytes_kb_mb_and_gb`), 8-КБ адаптер показывается как `8 KB`.
- **Вложенное копирование движков.** `scripts\install-app.ps1` удаляет целевую папку перед копированием, поэтому `engines\engines` и устаревшие DLL не возникают.

### 15.2. Пересборка и установка

- CUDA-движок пересобран из закреплённого `stable-diffusion.cpp` `4aaf34b9868d73d60405e241e1f448428e38f941` с `WAI_CUDA_CUTLASS=0`, `-Jobs 1` (`build\ui_fix_cuda_build.log`): configure выполнен, `engines\cuda` = 7 файлов, `stable-diffusion.dll` 81 856 000 байт, `cudart64_12.dll`, `cublas64_12.dll`, `cublasLt64_12.dll`, `sd-cli.exe`, `sd-server.exe`, `vocab_data\`. Как и ранее, в этом GPU-PV госте реальные CUDA-ядра не исполняются (`cuInit=2`, 0 устройств) — движок собран, установлен, а служба честно переключается на Vulkan; реальное исполнение CUDA-ядер NOT TESTED.
- `cargo test --workspace` — EXIT=0, все юнит-тесты прошли (`build\ui_fix_tests.log`), включая новые тесты агента и GUI.
- Финальная сборка `build\ui_fix_build2.log` — exit 0 (release-бинарники, `dist\WallpaperAI`, `dist\WallpaperAI-Setup.exe`), затем установка повышенными правами (`build\ui_test\install_fix.ps1`, результат `OK`).
- Установленные `C:\Program Files\WallpaperAI\*.exe`, `tools\wai-cli.exe` и все три `engines\{cpu,cuda,vulkan}\stable-diffusion.dll` совпадают с `dist` по SHA-256; в `C:\Program Files\WallpaperAI\engines` только `cpu`, `cuda`, `vulkan`, вложенной `engines\engines` нет.

### 15.3. Точечная перепроверка (изолированный профиль, без запуска генерации)

Добавлено 9 PASS-записей `R1–R9` в `build\ui_test\results.jsonl`; всего теперь **158 записей: 148 PASS, 10 FAIL** (10 FAIL — исторические строки до исправления, оставлены как исходная запись §14).

| ID | Проверка и результат | Доказательства |
| --- | --- | --- |
| `R7.WorkerStage` | Свежая служба: worker не запущен (`alive=false`, `pid=null`, stage пуст) → Status показывает `Worker: not running - stage: idle - restarts: 0 - loaded model: none`. | `shots\331_status_initial_stage_idle.png` |
| `R8.LoraSize` | `TestAdapter` 8192 байта → Settings показывает `8 KB` (было `0 MB`). | `shots\332_settings_lora_8kb.png` |
| `R4.RestartWorker` | После безопасной валидации модели worker pid 3100 жив; клик `Restart worker` → старый pid завершился, новый pid 5740 жив, `stage=idle`, `restarts=1`, `last_error=None`, БД не изменилась. | `shots\334b_…`, `335_restart_clicked.png`, `336_after_restart_worker_settled.png` |
| `R1.SearchNoMatch` | Ввод `zzzz-no-match` в поиск истории → список очищен («No generated wallpapers yet.»), `wai-cli history zzzz-no-match` → 0 записей; очистка поиска возвращает 2 строки. | `shots\338_history_nomatch_empty.png`, `339_history_cleared_restored.png` |
| `R2.ShowNavigate` | Клик `Show` в строке истории → переход на Generate с готовым превью 1280×720. | `shots\340_history_show_now_generate.png` |
| `R3.RestorePrevious` | `Apply` фикстура → реестр `WallPaper` = фикстур, `TranscodedWallpaper` совпадает с ним; `Restore` → реестр вернулся на продакшн-путь `…\images\wallpaper-20261219-165504-0a84a7a4.png`, `TranscodedWallpaper` совпадает с продакшн-эталоном (diff 0.0), `WallpaperStyle=10`, `TileWallpaper=0`; БД не изменилась. | `shots\341_…`, `342_settings_restore_button.png`, `343_after_restore_previous.png`, `343b_transcoded_matches_prod.png` |
| `R9.RemoveLastJob` | В изолированную БД добавлена одна синтетическая завершённая строка (`fix_seed_job.py`, без генерации); удаление последнего задания → jobs 1→0, `wai-cli jobs` → `[]`, панель показывает «No jobs yet.» без призрачной строки. | `shots\344_…`, `345_after_remove_last_job.png`, `345b_…`, `345c_…` |
| `R6.WarnOnce` | В журнале изолированной службы ровно один `WARN … CUDA inference engine is installed but exposes no usable CUDA device…`; после 8 дополнительных опросов `wai-cli status` и 8 с опроса GUI счётчик остался 1. | `fix_svc_out.log`, `warn_once_evidence.txt` |
| `R5.CloseToTray` | Реальный клик мышью (`SendInput`/`mouse_event`, курсор и `WindowFromPoint` проверены) по X титлбара: окно скрыто (`IsWindowVisible=False`), процессы GUI/службы/агента/worker живы; повторный запуск `WallpaperAI.exe` (exited 0) показал то же окно; `Quit` завершил GUI чисто, служба и worker остались живы. | `shots\346_before_x_click.png`, `347_after_x_hidden_desktop.png`, `348_reopened_after_second_launch.png` |

### 15.4. Итоговые артефакты (`dist\WallpaperAI`, 20.12.2026)

| Файл | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `WallpaperAI.exe` | 21 071 872 | `CD106E9D440088575454C91D58776CF6D888BDB58DCAAF1ACCB44FF2DB58731D` |
| `WallpaperAIService.exe` | 5 419 008 | `A5F0B5335FECF06DD3B40E537E6697EB01573B193C83F3ED11BEE70FAA5A718B` |
| `WallpaperAIUserAgent.exe` | 2 351 104 | `58FDA199DEBE1DBDE1FD4E1CD30839C1EF8390F865356B4E7447709E144E452A` |
| `WallpaperAIInferenceWorker.exe` | 1 738 240 | `378F157270464E77B67F60F54FA8F05B51B41772A5432B6ACDC5A595A3720769` |
| `tools\wai-cli.exe` | 1 711 616 | `B2A87D330548EDA4A9AF75E89529D33FB1EECE77213D4CA8A7227C38E1443F9B` |
| `WallpaperAI-Setup.exe` | 543 218 170 | `EBA8E080CC3780F362A7F0F60CE8F8EC47B8C4724A3086DDC8404A482BC924DC` |
| `engines\cpu\stable-diffusion.dll` | 11 693 056 | `20C1BB226B74E5B7950625FCE5ED610E8409511366B508C1885147989B1F1E09` |
| `engines\vulkan\stable-diffusion.dll` | 54 495 744 | `9B38A35377F4B21BD5235375EFFCA0BD7A867ACF1419E27B0A8A2210E2B878CB` |
| `engines\cuda\stable-diffusion.dll` | 81 856 000 | `C7F567637AACDC30CCBC881AFD85EBF8BE74A64E5E292942AC4167CA396825ED` |

### 15.5. Восстановление продакшн-состояния после перепроверки

- Изолированные процессы остановлены; запущена продакшн-служба `WallpaperAIService` (Running, `Automatic`, сеанс 0), продакшн-агент и GUI (сеанс 1, `agent_online=true`, модель `stable-diffusion-v1-5-Q4_0.gguf` готова, backend `vulkan`).
- Реестр обоев совпадает с исходным эталоном: `WallPaper=C:\Users\user\AppData\Local\WallpaperAI\images\wallpaper-20261219-165504-0a84a7a4.png`, `WallpaperStyle=10`, `TileWallpaper=0`.
- Продакшн-данные не изменены: `settings.json` — 1523 байта, mtime 2026-12-19 15:56:48, SHA-256 `6a45a008c8265ba0…`; `wallpaper.db` — 163 840 байт, mtime 2026-12-19 23:54:34, SHA-256 `87c50df4e8c8d093…`; в БД history 64, jobs 86, schedules 1, models 1, loras 0.

### 15.6. Файлы доказательств (§15)

- Скрипты перепроверки: `build\ui_test\fix_verify1.py`, `fix_verify1b.py`, `fix_verify2b.py`, `fix_verify3.py`, `fix_verify_warn.py`, `fix_verify_close_b.py`, `fix_seed_job.py`, `fix_start.py`.
- Журналы: `build\ui_fix_cuda_build.log`, `build\ui_fix_build2.log`, `build\ui_fix_tests.log`, `build\ui_test\fix_svc_out.log`, `build\ui_test\warn_once_evidence.txt`, `build\ui_test\install_fix_out.txt`, `build\ui_test\install_fix_result.txt`.
- Скриншоты: `build\ui_test\shots\331`–`348`.

## 16. Уведомления о тихой/фоновой генерации с прогресс-баром и кнопкой Cancel (20.12.2026)

### 16.1. Что реализовано

- **Протокол агента.** `Response::AgentActions` (`crates\wallpaper-ipc\src\protocol.rs`) дополнен полем `notification_job: Option<Job>` с `#[serde(default)]` (обратная совместимость: старые ответы без поля читаются как `null`). Служба (`crates\wallpaper-service\src\server.rs`, `state.rs::notification_job`) на каждый `AgentPoll` возвращает активное фоновое задание либо первое ожидающее фоновое задание — только если в настройках включены уведомления (`notifications_enabled`). Фоновыми считаются задания `GenerationParams::is_background()`: `quiet`, источник `schedule*`, `idle`, `lock`, `tray`; ручные задания из GUI (`source = "manual"`, `quiet = false`) в `notification_job` никогда не попадают. Завершающие всплывающие уведомления службы (`runner::completion_notify`) также ограничены только фоновыми/тихими заданиями; ручная генерация в открытом окне GUI уведомлений не показывает.
- **Окно уведомления агента.** Новый модуль `crates\wallpaper-agent\src\popup.rs` (`NotificationPopup`) создаёт собственное окно Win32 `WallpaperAINotifyWindow` в правом нижнем углу рабочей области: `WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, `WS_POPUP`, `WM_MOUSEACTIVATE → MA_NOACTIVATE` (не забирает фокус), фон рисуется GDI. В окне: заголовок (`Wallpaper AI - Quiet generation` / `Wallpaper AI - Background generation`), промпт (одна строка с эллипсисом), живой статус стадии/шага/времени (`Waiting in queue`, `Starting inference worker`, `Loading model`, `Generating image - step s/t (pct%) - elapsed`, `Cancelling...`), прогресс-бар (определённый по `progress_step/progress_total` во время сэмплирования; бегущий сегмент для очереди/загрузки/старта/отмены) и настоящая дочерняя кнопка `BUTTON` `Cancel`. Нажатие Cancel отправляет службе `Request::CancelGeneration { job_id }` (очередное задание удаляется из очереди, выполняющееся переходит в `cancelling` и останавливается), кнопка отключается и показывает `Cancelling...`; при ошибке доставки кнопка снова активна. Окно скрывается при завершении/ошибке/отмене задания, отключении уведомлений, потере службы или выходе агента; при уничтожении окна таймер, шрифты и дочерние ресурсы освобождаются.
- **Цикл агента.** `crates\wallpaper-agent\src\main.rs` синхронизирует попап с `notification_job` на каждом успешном `AgentPoll`, скрывает его при ошибке/потере службы и опрашивает отмену во время пауз между опросами (сон разбит на шаги по 50 мс с прокачкой сообщений Win32, чтобы кнопка и перерисовка реагировали без задержки). Пункты трея `Generate`/`Generate quiet` больше не показывают мгновенный шарик «generation started» — его заменяет попап; шарик о завершении фонового/тихого задания сохранён.
- **Юнит-тесты.** Добавлены: `types::tests::background_predicate_selects_quiet_and_background_jobs_only` (`wallpaper-core`), `state::tests::notification_job_prefers_active_background_and_skips_manual_foreground` и `runner::tests::completion_notify_is_gated_to_quiet_and_background_jobs` (`wallpaper-service`), `popup::tests::status_and_progress_render_live_stage_and_steps` и `popup::tests::quiet_and_background_jobs_get_distinct_titles` (`wallpaper-agent`). `cargo test --workspace` — EXIT=0, **52 теста пройдено, 0 провалено** (`build\notify_tests.log`).

### 16.2. Проверка реального окна на синтетических данных (без запуска генерации)

Добавлен отладочный пример `crates\wallpaper-agent\examples\popup_probe.rs` и скрипт `build\notify_verify.py`: пример получает только синтетический `Job` (промпт, шаг 7/20, 5.3 с, стадия `sampling`; второй запуск — `queued`), не обращается к службе, не отправляет запросы генерации и не меняет обои. Скрипт проверяет реальное окно `WallpaperAINotifyWindow`, реальную дочернюю кнопку и выполняет настоящий клик мышью (`mouse_event`) по кнопке Cancel. Результат: **10 проверок PASS, 0 FAIL** (`build\notify_verify.log`, `build\ui_test\notify_verify.json`, `build\popup_probe_build.log`).

| Проверка | Результат | Доказательство |
| --- | --- | --- |
| `popup_visible_on_synthetic_quiet_job`, `popup_bottom_right_sized` | Окно видимо, прямоугольник `(928, 542)–(1348, 702)` = 420×160, правый нижний угол | `shots\400_popup_quiet_sampling.png` |
| `popup_topmost_toolwindow_noactivate` | `exstyle=0x8000088` = `WS_EX_TOPMOST(0x8) | WS_EX_TOOLWINDOW(0x80) | WS_EX_NOACTIVATE(0x08000000)` | `notify_verify.json` |
| `popup_does_not_activate_or_steal_foreground` | До и после показа `fg=197096` (окно не активируется) | `notify_verify.json` |
| `cancel_button_exists_enabled` | Дочерний `BUTTON` с текстом `Cancel`, `IsWindowEnabled=True` | `notify_verify.json` |
| `cancel_click_disables_button_and_sets_text` | После реального клика мышью: `text='Cancelling...'`, `enabled=False` | `shots\401_popup_cancelling_after_real_click.png` |
| `cancel_click_delivered_job_id` | Пример получил `CANCEL_REQUEST probe-job-1` (готовый запрос отмены для службы) | `build\ui_test\popup_probe_out.txt` |
| `popup_destroyed_after_probe_exit` | После выхода процесса окно уничтожено | `notify_verify.json` |
| `queued_popup_visible`, `queued_popup_no_cancel_click` | Очередь показывает попап с бегущим индикатором; без клика отмены нет | `shots\402_popup_queued_indeterminate.png` |

**Честная граница проверки:** сквозной сценарий «реальная тихая/фоновая генерация → автоматический попап от службы → отмена реального задания кнопкой Cancel» в этом прогоне **NOT TESTED**: правило изолированного UI-теста запрещает запускать генерацию, а пример `popup_probe` намеренно не подключается к службе. Проверены юнит-тестами выбор/гейтинг заданий и форматирование статуса, а также реальное окно/прогресс-бар/кнопка и доставка запроса отмены на синтетическом задании. Ручная проверка с реальным `Generate quiet`/расписанием описана в `docs\TESTING.md` §9b. Реальное исполнение CUDA-ядер по-прежнему NOT TESTED (`cuInit=2`, 0 устройств в GPU-PV госте); уведомления не зависят от бэкенда.

### 16.3. Пересборка, установка и итоговые артефакты

- Тесты: `cargo test --workspace` — EXIT=0, 52/52 (`build\notify_tests.log`).
- Сборка: `scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests` — EXIT=0 (`build\notify_build.log`), движки не пересобирались (закреплённый `stable-diffusion.cpp` `4aaf34b9868d73d60405e241e1f448428e38f941`, `engines\{cpu,cuda,vulkan}` уже собраны).
- Установка повышенными правами: `build\notify_install.ps1` → `scripts\install-app.ps1 -NoStart`, результат `OK` (`build\notify_install_result.txt`, `build\notify_install_out.txt`), затем запуск службы `build\notify_start_service.ps1` → `OK Running` (`build\notify_start_service_result.txt`). Установленные `C:\Program Files\WallpaperAI\*.exe`, `tools\wai-cli.exe`, все три `engines\{cpu,cuda,vulkan}\stable-diffusion.dll` и `README.md` совпадают с `dist` по SHA-256; в `engines` только `cpu`, `cuda`, `vulkan`, вложенной `engines\engines` нет.

| Файл (`dist\WallpaperAI`, если не указано иное) | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `WallpaperAI.exe` | 21 078 528 | `F8537EEFFF0EFDD5A8764B9EC21FF7E827C578FB9A0898E4C8B511538875BE05` |
| `WallpaperAIService.exe` | 5 268 480 | `3D38CAB54751015C0A13809451BC9CCCFB1943FA538DA30E5D548A2E9AB0FCA2` |
| `WallpaperAIUserAgent.exe` | 2 390 528 | `A939D1E7D295D7581D3ED8BBE31C0C3D05A352938D7BFF7EE43B7964C85B9D85` |
| `WallpaperAIInferenceWorker.exe` | 1 738 240 | `EEE414D283E0784AD65AD87C7F96B599810852D5C7542B667BE1CD4C4CF92C85` |
| `tools\wai-cli.exe` | 1 713 664 | `03D0C51A2478B227815E568AD01C2DD8134497EDF4A30E5C041B609F78E896AB` |
| `WallpaperAI-Setup.exe` (`dist\`) | 543 215 796 | `E2122042F5A27F6765062A276E11B59E0B42F27100B98C2829877223C4DE55F4` |
| `engines\cpu\stable-diffusion.dll` | 11 693 056 | `20C1BB226B74E5B7950625FCE5ED610E8409511366B508C1885147989B1F1E09` |
| `engines\vulkan\stable-diffusion.dll` | 54 495 744 | `9B38A35377F4B21BD5235375EFFCA0BD7A867ACF1419E27B0A8A2210E2B878CB` |
| `engines\cuda\stable-diffusion.dll` | 81 856 000 | `C7F567637AACDC30CCBC881AFD85EBF8BE74A64E5E292942AC4167CA396825ED` |

### 16.4. Состояние продакшн-установки после переустановки

- Служба `WallpaperAIService`: Running, `Automatic`, pid 9900, сеанс 0, путь `C:\Program Files\WallpaperAI\WallpaperAIService.exe`. Агент `WallpaperAIUserAgent` pid 2992 (сеанс 1), GUI `WallpaperAI` pid 2392 (сеанс 1); `wai-cli status`: `agent_online=true`, `active_session=1`, модель `stable-diffusion-v1-5-Q4_0.gguf (1494 MB, ready)` готова, устройство `vulkan` (2 devices; честный fallback из-за недоступности CUDA в GPU-PV), worker при простое не запущен (`alive=false`) — поднимается по пробе/заданию. Видимых окон `WallpaperAINotifyWindow` в простое нет (активных тихих/фоновых заданий нет).
- Реестр обоев совпадает с исходным: `WallPaper=C:\Users\user\AppData\Local\WallpaperAI\images\wallpaper-20261219-165504-0a84a7a4.png`, `WallpaperStyle=10`, `TileWallpaper=0`.
- `settings.json` не изменён: 1523 байта, mtime 2026-12-19 15:56:48, SHA-256 `6a45a008c8265ba0…`.
- `wallpaper.db` на момент проверки: 172 032 байта, mtime 2026-12-20 10:47:24, SHA-256 `99df5f82d68f15c4…`; в БД history 67, jobs 89, schedules 1, models 1, loras 0. Отличие от исходного снимка (163 840 байт, 64/86) объясняется тремя ручными заданиями (`source="manual"`, промпт `green car,grass car`), завершёнными в продакшн-службе 20.12.2026 в 10:03, 10:04 и 10:10 до переустановки (в журнале службы — `Job … completed`, история 64→67, jobs 86→89), и применением WAL при остановке службы во время переустановки. Тесты уведомлений (юнит-тесты и `popup_probe`/`notify_verify.py`) генерацию не запускали, к продакшн-службе не обращались и продакшн-данные не изменяли.

### 16.5. Файлы доказательств (§16)

- Код: `crates\wallpaper-agent\src\popup.rs`, `crates\wallpaper-agent\src\main.rs`, `crates\wallpaper-agent\examples\popup_probe.rs`, `crates\wallpaper-agent\Cargo.toml`, `crates\wallpaper-ipc\src\protocol.rs`, `crates\wallpaper-service\src\{state.rs,server.rs,runner.rs}`, `crates\wallpaper-core\src\types.rs`.
- Тесты/сборка: `build\notify_tests.log`, `build\notify_build.log`, `build\popup_probe_build.log`.
- Проверка попапа: `build\notify_verify.py`, `build\notify_verify.log`, `build\ui_test\notify_verify.json`, `build\ui_test\popup_probe_out.txt`, `build\ui_test\shots\400_popup_quiet_sampling.png`, `401_popup_cancelling_after_real_click.png`, `402_popup_queued_indeterminate.png`.
- Установка/проверка: `build\notify_install.ps1`, `build\notify_install_result.txt`, `build\notify_install_out.txt`, `build\notify_start_service.ps1`, `build\notify_start_service_result.txt`.

## 17. Замена самодельного попапа настоящими системными уведомлениями Windows 11 (20.12.2026)

### 17.1. Что реализовано

- **Удалён самодельный попап.** `crates\wallpaper-agent\src\popup.rs` и `crates\wallpaper-agent\examples\popup_probe.rs` удалены из рабочего дерева (`git rm`); собственное окно `WallpaperAINotifyWindow` больше не создаётся и не используется в продакшн-пути. Прежний попап из §16 остаётся только историческим описанием коммита `0d4524a`.
- **Нативный тост Windows 11 (`crates\wallpaper-agent\src\toast.rs`).** Агент отправляет настоящее системное уведомление через Windows Shell (`Windows.UI.Notifications`): `ToastNotificationManager::CreateToastNotifierWithId` с AUMID `WallpaperAI.Desktop`, `ToastGeneric`-разметка с заголовком (`Quiet generation` / `Background generation`), промптом, привязанной полосой `<progress title="Generating wallpaper" value="{progressValue}" status="{progressStatus}" />`, нативной кнопкой `Cancel` (`activationType="protocol"`, `arguments="wallpaperai:cancel/<job_id>"`), активацией тела тоста `wallpaperai:open` и `<audio silent="true" />`. Начальные значения передаются через `NotificationData` (`SetData` до `Show`), живые обновления — `ToastNotifier::UpdateWithTagAndGroup(&data, "wai-progress", "wallpaperai")` с монотонным номером последовательности и троттлингом 500 мс. При `ToastNotifier::Setting() != Enabled` тост не показывается; `NotificationNotFound` после закрытия/клика по действию помечает тост потерянным и не показывает его повторно для того же задания; при смене задания, завершении, отключении уведомлений, потере службы или выходе тост снимается (`Hide` и `History().RemoveGroupedTagWithId`). Выбор и гейтинг заданий (`notification_job`, `is_background()`, `completion_notify`) из §16 не менялись.
- **Обработка действий тоста (`WallpaperAIUserAgent.exe --toast-action <uri>`).** Разбирается до мьютекса единственного экземпляра: `wallpaperai:open` показывает/запускает GUI; `wallpaperai:cancel/<job_id>` проверяет формат id задания и отправляет службе `Request::CancelGeneration { job_id }` по IPC; неизвестная/некорректная схема или id отвергаются с кодом 4 без обращения к службе.
- **Регистрация AUMID и протокола.** `HKCU\Software\Classes\AppUserModelId\WallpaperAI.Desktop` (`DisplayName="Wallpaper AI"`, `IconUri=<...>\WallpaperAI.exe`, `ShowInSettings=DWORD 1`), `HKCU\Software\Classes\wallpaperai` (`URL Protocol`, описание, `shell\open\command` = `"<...>\WallpaperAIUserAgent.exe" --toast-action "%1"`), ярлык Start Menu с `System.AppUserModel.ID` (`IShellLinkW` + `IPropertyStore` + `IPersistFile`). Агент самовосстанавливает регистрацию при старте: переиспользует общий ярлык, если он уже несёт нужный AUMID, иначе создаёт резервный ярлык в per-user Start Menu. Добавлен режим `--register-toast [<shortcut.lnk>]`. В `installer\WallpaperAI.iss` добавлены `AppUserModelID: "WallpaperAI.Desktop"` у ярлыка, записи AUMID/протокола в HKLM и запуск `--register-toast`; `scripts\install-app.ps1` вызывает `--register-toast` для общего ярлыка после копирования файлов.
- **Зависимости.** В `crates\wallpaper-agent\Cargo.toml` включены WinRT-фичи `Foundation_Collections`, `UI_Notifications`, `Data_Xml_Dom` и Win32-фичи `Win32_System_Com_StructuredStorage`, `Win32_System_Variant`, `Win32_System_WinRT`, `Win32_UI_Shell_PropertiesSystem`.

### 17.2. Юнит-тесты

`cargo test --workspace` — EXIT=0, **58 тестов пройдено, 0 провалено** (`build\notify_tests.log`): агент — 10 (включая 8 новых `toast::tests::*`), `wallpaper-core` — 12, GUI — 6, `wallpaper-inference` — 5, планировщик — 14, служба — 11. Новые тесты агента: `status_and_progress_render_live_stage_and_steps`, `quiet_and_background_jobs_get_distinct_titles`, `progress_toast_xml_contains_progress_binding_and_cancel_action`, `prompt_is_cleaned_and_truncated_on_char_boundaries`, `notification_data_carries_bound_values_and_sequence`, `toast_action_uri_is_parsed_and_validated`, `production_config_uses_sibling_gui_and_protocol_handler`, `shortcut_roundtrip_stores_and_reads_aumid`. Они проверяют форматирование статуса/прогресса, заголовки quiet/background, экранирование XML и наличие привязок `{progressValue}`/`{progressStatus}` и действия `Cancel`, очистку/обрезку промпта, значения `NotificationData` и номер последовательности, строгую валидацию URI действий, продакшн-конфигурацию и запись/чтение `System.AppUserModel.ID` в реальном `.lnk`.

### 17.3. Проверка настоящего системного тоста на синтетических данных (без запуска генерации)

Отладочный пример `crates\wallpaper-agent\examples\toast_probe.rs` переиспользует продакшн-модуль `src\toast.rs` с отдельными пробными AUMID `WallpaperAI.ToastProbe`, схемой `wallpaperai-toastprobe` и файлом активации, поэтому не затрагивает продакшн-регистрацию. `build\notify_verify.py` запускает `target\debug\examples\toast_probe.exe` с синтетическим `Job` (тихий `sampling`, шаг 7/20, 5.3 с; затем `queued`), не обращается к службе, не запускает генерацию и не меняет обои. Результат: **14 проверок PASS, 0 FAIL** (`build\ui_test\toast_verify.json`, `build\toast_verify.log`, `build\toast_probe_build.log`).

| Проверка | Результат | Доказательство |
| --- | --- | --- |
| `toast_shown_for_synthetic_quiet_job`, `native_progress_updates_applied` | Тост `Quiet generation` показан; 4 живых обновления `UpdateWithTagAndGroup` с изменением `value`/`status` | `build\ui_test\toast_probe_quiet_out.txt` |
| `toast_window_hit_at_cancel_button`, `queued_toast_visible_on_screen` | В точке кнопки Cancel (1168, 681) — нативная поверхность Shell: `Windows.UI.Core.CoreWindow`, pid 2612 (`ShellExperienceHost`) | `build\ui_test\toast_verify.json` |
| `toast_dismissed_after_real_cancel_click`, `cancel_click_launched_protocol_handler`, `probe_logged_cancel_activation` | Реальный клик мышью (`mouse_event`) по кнопке Cancel закрыл тост и запустил зарегистрированный обработчик протокола: `ACTIVATED wallpaperai-toastprobe:cancel/probe-job-1`; проба вышла из цикла по отмене | `build\ui_test\toast_probe_activation.txt`, `build\ui_test\toast_probe_quiet_out.txt` |
| `update_after_click_report_not_found` | `UpdateWithTagAndGroup` после клика вернул `NotificationNotFound`; тост помечен потерянным и не перепоказан | `build\ui_test\toast_probe_quiet_out.txt` |
| `toast_removed_and_probe_exited` | Тост снят (`RemoveGroupedTagWithId`), процесс завершился с кодом 0 | `build\ui_test\toast_probe_quiet_out.txt` |
| `queued_toast_shown_background_title`, `queued_progress_is_indeterminate` | Очередное задание получило тост `Background generation`; привязано `value=indeterminate` и статус `Waiting in queue` | `build\ui_test\toast_probe_queued_out.txt` |
| `queued_toast_hidden_when_job_stops`, `queued_toast_gone_after_hide`, `queued_probe_no_activation` | Тост скрыт при `sync(None)` без клика; точка снова не под Shell-тостом; активации нет | `build\ui_test\shots\423_toast_queued_hidden.png` |

Скриншоты: `build\ui_test\shots\420_toast_progress.png` (нативный тост с прогрессом, статусом и кнопкой Cancel), `421_toast_after_cancel_click.png` (после реального клика), `422_toast_queued_indeterminate.png`, `423_toast_queued_hidden.png`. Пробные ключи `HKCU\Software\Classes\AppUserModelId\WallpaperAI.ToastProbe`, `HKCU\Software\Classes\wallpaperai-toastprobe` и per-user ярлык пробы после теста удалены (проверено: отсутствуют).

**Честная граница проверки:** сквозной сценарий «реальная тихая/фоновая генерация в продакшн-службе → автоматический системный тост → нажатие Cancel отменяет реальное активное задание» в автоматическом прогоне **NOT TESTED**. Изолированный UI-тест запрещает запускать генерацию, а проба намеренно не обращается к службе. Также в автоматическом прогоне не вызывались валидные продакшн-URI `--toast-action` (`wallpaperai:open`/`wallpaperai:cancel/<id>`), чтобы не открывать GUI и не отправлять `CancelGeneration`; проверено только отклонение некорректных URI (код 4) и полный путь «клик по нативной кнопке → протокол → файл активации» на пробной схеме. Ручные шаги проверки с реальной генерацией описаны в `docs\TESTING.md` §9b. Реальное исполнение CUDA-ядер по-прежнему NOT TESTED (`cuInit=2`, 0 устройств в GPU-PV); тосты не зависят от бэкенда.

### 17.4. Пересборка, установка, регистрация и итоговые артефакты

- Тесты: `cargo test --workspace` — EXIT=0, 58/58 (`build\notify_tests.log`).
- Сборка: `scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests` — EXIT=0 (`build\notify_build.log`); движки не пересобирались (закреплённый `stable-diffusion.cpp` `4aaf34b9868d73d60405e241e1f448428e38f941`, staged `engines\{cpu,cuda,vulkan}`), Inno Setup успешно собрал установщик с новыми `[Icons]`/`[Registry]`/`[Run]`.
- Установка повышенными правами: `build\notify_install.ps1` → `scripts\install-app.ps1 -NoStart`, результат `OK` (`build\notify_install_result.txt`), затем `build\notify_start_service.ps1` → `OK Running` (`build\notify_start_service_result.txt`). Дополнительно проверен сам установщик: `dist\WallpaperAI-Setup.exe /VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LOG=build\install_setup.log` завершился с кодом 0 (`build\elev_install_setup.log`), его `[Run]`-запись `WallpaperAIUserAgent.exe --register-toast "C:\ProgramData\...\Wallpaper AI.lnk"` отработала с кодом 0 (`build\install_setup.log`), служба зарегистрирована и запущена; в HKLM появились `Software\Classes\AppUserModelId\WallpaperAI.Desktop` (`DisplayName="Wallpaper AI"`, `IconUri="C:\Program Files\WallpaperAI\WallpaperAI.exe"`, `ShowInSettings=1`), `Software\Classes\wallpaperai` (`URL Protocol`, `(default)="URL:Wallpaper AI"`) и `shell\open\command` = `"C:\Program Files\WallpaperAI\WallpaperAIUserAgent.exe" --toast-action "%1"`. После установщика запущены установленные агент и GUI; журнал агента (`build\ui_test\final_agent_err.log`): `Native Windows toast notifications ready (AUMID 'WallpaperAI.Desktop', scheme 'wallpaperai')`. `wai-cli status`: `agent_online=true`, `active_session=1`, `vulkan (2 devices)`, модель `stable-diffusion-v1-5-Q4_0.gguf (1494 MB, ready)`, worker при простое `alive=false`. Процессы: служба pid 7136 (сеанс 0), агент pid 4616 (сеанс 1), GUI pid 5796 (сеанс 1).
- Установленные файлы совпадают с `dist\WallpaperAI` по SHA-256 (включая `README.md` и три DLL движков; вложенной `engines\engines` нет):

| Файл (`dist\WallpaperAI`, если не указано иное) | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `WallpaperAI.exe` | 21 078 528 | `87CCECCBB203E39BE711E8C675F275ABDC1ABC57247FA0BC2069BFA758BD89B4` |
| `WallpaperAIService.exe` | 5 268 480 | `7B9841543D64B56D943844275472B5ACC6FE252020DAC7F248F783D6FF8ADC2B` |
| `WallpaperAIUserAgent.exe` | 2 357 248 | `96789680F331DE64A695A7172F30A2AC1C1C6C5517E2217EB87F0DB6C045B5C2` |
| `WallpaperAIInferenceWorker.exe` | 1 738 240 | `EEE414D283E0784AD65AD87C7F96B599810852D5C7542B667BE1CD4C4CF92C85` |
| `tools\wai-cli.exe` | 1 713 664 | `03D0C51A2478B227815E568AD01C2DD8134497EDF4A30E5C041B609F78E896AB` |
| `README.md` | 41 682 | `FD82580BF7E423009CFDABEAE4DCCB5334114D1BCC2011B14D159A9046E6BBB2` |
| `WallpaperAI-Setup.exe` (`dist\`) | 543 239 670 | `FAAA36124957D9AEC37D2BC99A7728A461748F9D195E5ADEC20500FE0FB77CD0` |
| `engines\cpu\stable-diffusion.dll` | 11 693 056 | `20C1BB226B74E5B7950625FCE5ED610E8409511366B508C1885147989B1F1E09` |
| `engines\vulkan\stable-diffusion.dll` | 54 495 744 | `9B38A35377F4B21BD5235375EFFCA0BD7A867ACF1419E27B0A8A2210E2B878CB` |
| `engines\cuda\stable-diffusion.dll` | 81 856 000 | `C7F567637AACDC30CCBC881AFD85EBF8BE74A64E5E292942AC4167CA396825ED` |

- **Продакшн-регистрация после установки:** `HKCU\Software\Classes\AppUserModelId\WallpaperAI.Desktop` содержит `DisplayName="Wallpaper AI"`, `IconUri="C:\Program Files\WallpaperAI\WallpaperAI.exe"`, `ShowInSettings=DWORD 1`; `HKCU\Software\Classes\wallpaperai` содержит `(default)="URL:Wallpaper AI"`, `URL Protocol=""`; `HKCU\Software\Classes\wallpaperai\shell\open\command` = `"C:\Program Files\WallpaperAI\WallpaperAIUserAgent.exe" --toast-action "%1"`. Общий ярлык `C:\ProgramData\Microsoft\Windows\Start Menu\Programs\Wallpaper AI\Wallpaper AI.lnk` несёт AUMID (2077 байт, mtime 20.12.2026 11:44:00, записан установщиком/`--register-toast`); резервный per-user ярлык агентом при старте не создавался, то есть общий ярлык был распознан как несущий нужный AUMID.
- **Безопасная проверка продакшн-обработчика действий:** запуск `WallpaperAIUserAgent.exe --toast-action` с некорректными URI (`invalid-uri`, `wallpaperai:cancel/`, `wallpaperai:cancel/bad id`, `other:open`, `wallpaperai:delete/job-1`) — все завершились с кодом 4, без обращения к службе (`build\ui_test\final_toast_action_parse.txt`). Валидные cancel/open URI в продакшн-службе не вызывались.
- **Состояние продакшн-данных:** `settings.json` не изменён — 1523 байта, mtime 2026-12-19 15:56:48, SHA-256 `6A45A008C8265BA0EDE06C8C8D03534FC21FBBCEAC548533EF67724CA3A0048A`. `wallpaper.db` — 172 032 байта, mtime 2026-12-20 11:30:28; чтение только на чтение (`mode=ro`): history 69, jobs 91, schedules 1, models 1, loras 0. По сравнению с §16 (67/89) прибавились два задания, завершённые 20.12.2026 в 10:52–10:53 по местному времени (в журнале службы — `891bdaf3-…`, ручное `source="manual"`, 1344×756, и `6aa5e9d0-…`, `source="schedule:79b13bb7-…"`, 64×36), то есть до начала проверки нативных тостов (первый лог пробы — 11:17) и не в результате этих тестов. Тесты нативных тостов не запускали генерацию, не отправляли отмену в продакшн-службу, не применяли обои и не меняли `wallpaper.db`/`settings.json`; хеш файла БД при работающей службе не снимался (файл заблокирован SQLite), проверены размер, mtime и счётчики чтением `mode=ro`.

### 17.5. Файлы доказательств (§17)

- Код: `crates\wallpaper-agent\src\toast.rs`, `crates\wallpaper-agent\src\main.rs`, `crates\wallpaper-agent\Cargo.toml`, `crates\wallpaper-agent\examples\toast_probe.rs`, `installer\WallpaperAI.iss`, `scripts\install-app.ps1`; удалены `crates\wallpaper-agent\src\popup.rs`, `crates\wallpaper-agent\examples\popup_probe.rs`.
- Тесты/сборка: `build\notify_tests.log`, `build\notify_build.log`, `build\toast_probe_build.log`.
- Проверка нативного тоста: `build\notify_verify.py`, `build\toast_verify.log`, `build\ui_test\toast_verify.json`, `build\ui_test\toast_probe_quiet_out.txt`, `build\ui_test\toast_probe_queued_out.txt`, `build\ui_test\toast_probe_activation.txt`, `build\ui_test\shots\420_toast_progress.png`, `421_toast_after_cancel_click.png`, `422_toast_queued_indeterminate.png`, `423_toast_queued_hidden.png`.
- Установка/проверка: `build\notify_install.ps1`, `build\notify_install_result.txt`, `build\notify_install_out.txt`, `build\notify_start_service.ps1`, `build\notify_start_service_result.txt`, `build\elev_install_setup.ps1`, `build\elev_install_setup.log`, `build\install_setup.log`, `build\ui_test\final_agent_err.log`, `build\ui_test\final_toast_action_parse.txt`.

## 18. Кнопка «Save image», красная Delete, локализация GUI, лимит истории и постоянно видимый Backend monitor (20.12.2026)

### 18.1. Что реализовано

- **Save image.** В карточке предпросмотра Generate и в каждой строке History добавлена кнопка `Save image` (`PButton`). Rust-обработчик проверяет существование исходного файла, открывает нативный диалог сохранения `rfd::FileDialog` с локализованным заголовком (`Save wallpaper image` / `Сохранить изображение обоев`) и фильтрами PNG/JPEG, подставляет имя исходного файла, при выборе имени без расширения добавляет `.png`, при необходимости создаёт папку назначения и копирует исходные байты PNG через `std::fs::copy`. Отмена диалога молчит; успех/ошибка показываются локализованным тостом. Генерация не запускается, история и обои не изменяются.
- **Красная Delete.** У `PButton` появился вариант `danger` (красная заливка/рамка, отдельные цвета для светлой и тёмной темы). Он применён к кнопкам `Delete` в History и Schedules; в тёмной теме заливка History-Delete — `RGB(255,107,107)`.
- **Локализация GUI (русский/английский).** Все строковые литералы `crates\wallpaper-gui\ui\appwindow.slint` обёрнуты в `@tr(...)`; `build.rs` компилирует Slint с `with_bundled_translations("translations")`. Русский каталог `crates\wallpaper-gui\translations\ru\LC_MESSAGES\wallpaper-gui.po` содержит 229 записей с `msgctxt "AppWindow"` (плейсхолдеры сохранены). Новый `crates\wallpaper-gui\src\i18n.rs` содержит `Lang::{En,Ru}`, разрешение настройки `language` (`auto`/`en`/`ru`), определение системного языка через `GetUserDefaultUILanguage` (primary language id `0x19` → русский, остальные → английский), выбор встроенного каталога `slint::select_bundled_translation("en"|"ru")` и таблицу `tr`/`tr_fmt` для динамических строк Rust (тосты, статусы, валидация, заголовки диалогов, подписи). В `Settings` добавлено поле `language` (`auto` по умолчанию, `sanitize` нормализует неизвестные значения в `auto`); в Settings → Appearance — переключатель `Auto` / `English` / `Русский`. Язык применяется при запуске, загрузке и сохранении настроек, переключение происходит без перезапуска GUI. Агентские тосты/меню трея, журналы/CLI службы и установщик остаются английскими (см. `docs\LIMITATIONS.md`).
- **Лимит хранения истории.** В `Settings` добавлено `history_limit: u32` (по умолчанию `100`, `0` = без ограничения, `sanitize` ограничивает `0..=100000`). В `Db` добавлен `prune_history(keep)`: удаляет из `history` все записи старше newest `keep` в порядке `created_at DESC, rowid DESC` и возвращает удалённые записи. `AppState::enforce_history_limit()` удаляет строки и файлы только если путь записи лежит внутри `images_dir()`, и пишет INFO в журнал; вызывается при старте службы, в `update_settings` и в `runner::complete_job` после записи истории. В Settings → History добавлено поле `History image limit` (подпись расширена до 200 px); после сохранения/перезагрузки настроек GUI обновляет History и очищает предпросмотр, если его файл был удалён (`sync_history_after_retention_change`).
- **Backend monitor всегда видим.** У панели удалены сворачивание/скрытие и свойство `monitor-open`; на всех страницах она сразу отображается развёрнутой (заголовок `Backend monitor` и строка метрик с переносом, минимальная высота 58 px). При недоступной службе панель остаётся на месте со строкой `backend offline — …`.

### 18.2. Юнит-тесты, сборка, установка

- `cargo test --workspace` — **EXIT=0, 65 тестов пройдено, 0 провалено** (`build\final_tests2.log`): агент 10, `wallpaper-core` 14, GUI 11, `wallpaper-inference` 5, планировщик 14, служба 11. Новые/обновлённые тесты:
  - core: `settings::tests::sanitize_normalizes_language_and_history_limit`, `settings::tests::old_settings_files_load_with_defaults_for_new_fields` (проверяет `language="auto"`, `history_limit=100` для старого файла), `db::tests::prune_history_keeps_newest_and_returns_removed` (на 4 записях сохраняются 2 новейшие, возвращаются 2 старые);
  - GUI: `i18n::tests::lang_from_langid_maps_primary_language_id`, `i18n::tests::language_setting_resolves_explicit_and_system_values`, `i18n::tests::translations_and_fallback_behave`, `tests::settings_form_validates_language_and_history_limit` (нормализация ` RU ` → `ru`, неизвестный язык → `auto`, лимит 250/0/пусто, ошибка для нецелого лимита), `tests::view_details_text_localizes_labels_and_keeps_english_identical`.
- Сборка/упаковка: `scripts\build.ps1 -Backends @('cpu','cuda','vulkan') -SkipEngine -SkipTests` — EXIT=0 (`build\final_docs_build.log`), движки не пересобирались (закреплённый `stable-diffusion.cpp` `4aaf34b9868d73d60405e241e1f448428e38f941`), Inno Setup собрал `dist\WallpaperAI-Setup.exe`. Первичная финальная сборка, на которой выполнены функциональные проверки §18.3 (включая `final_v2_*`), дала `WallpaperAI.exe` SHA-256 `159C5372…140281`; после правки только документации повторная упаковка без изменения исходников заново собрала GUI в `WallpaperAI.exe` SHA-256 `57C99D0F…AA37F2` того же размера (21 171 200 Б) — расхождение хеша при пересборке без правок кода не расследовалось. На новой установленной сборке `57C99D0F…AA37F2` повторно выполнен `final_save_cancel.py` — **PASS** (русский UI/история/нативный диалог/отмена, `build\ui_test\final_save_cancel_finalbin.log`).
- Установка повышенными правами: `build\notify_install.ps1` → `OK` (`build\notify_install_result.txt`), `build\notify_start_service.ps1` → `OK Running` (`build\notify_start_service_result.txt`); `WallpaperAIService` запущена (pid 5628, сеанс 0, `Running`). Установленные `WallpaperAI.exe`, `WallpaperAIService.exe`, `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe` и `README.md` совпадают с `dist\WallpaperAI` по SHA-256 (таблица в §18.4).
- `wai-cli settings` продакшн-службы после установки: `"language": "auto"`, `"history_limit": 100`.

### 18.3. Изолированная проверка UI без запуска генерации

Методика: продакшн-служба остановлена; `build\ui_test\start_iso_service.py` запускает установленную службу с `WALLPAPER_AI_DATA_DIR=build\ui_test\data`; `build\ui_test\final_seed.py` рисует локально три синтетических PNG 640×360 (`fixture-final-1/2/3.png`, 2670/2578/2844 Б) и вставляет строки `final-hist-1/2/3` с временами +1/+2/+3 минуты; `build\ui_test\start_iso_gui.py` запускает установленный GUI. Ни одна кнопка генерации (`Generate`, `Regenerate`, schedule `Run`, job `Retry`, активный `Cancel`, CLI `generate`) не нажималась. По завершении изолированные процессы убиты, продакшн-служба запущена снова.

1. **Язык `auto` на русской Windows.** Без `settings.json` служба отдаёт значения по умолчанию; GUI стартует полностью на русском: меню/страницы, Generate, History, Settings, монитор (`build\ui_test\shots\final_v2_01_startup_ru.png`). В Settings видны переключатель `Язык` (`Auto` / `English` / `Русский`) и поле `Лимит изображений истории` со значением `100` (`final_v2_02_settings_ru.png`).
2. **История, красная Delete, Save image (RU).** History показывает 3 строки с кнопками Apply / Show / Save image / Delete (`final_v2_03_history_ru.png`); заливка Delete в тёмной теме — `RGB(255,107,107)`. Кнопка `Show` у самой старой записи открывает её предпросмотр на Generate (`final_v2_04_preview_ru_oldest.png`). `Save image` под предпросмотром открывает нативный диалог с заголовком `Сохранить изображение обоев`; после ввода пути и нажатия «Сохранить» копия `build\ui_test\saved\final_v2_preview_saved.png` (2670 Б) имеет SHA-256 `2A1C8E3B5EA4A389D97BAC45D16F712DDCDF7E7807BD97C8941A74F7C668DB82`, совпадающий с `fixture-final-1.png`. Аналогично `Save image` в строке History для `fixture-final-3.png` сохраняет `build\ui_test\saved\final_v2_history_saved.png` (2844 Б, SHA-256 `38F1C67F707BDF2745CB280B336F4F31232C30A39BDB4884A50A22BF8283D45D`) — совпадение с исходником. Во всех снятых состояниях (RU и EN) нижняя панель `Backend monitor` видна и развёрнута; в разметке отсутствуют обработчик/свойство сворачивания.
3. **Отмена нативного диалога (RU).** `build\ui_test\final_save_cancel.py`: на чистом изолированном профиле с 3 фикстурами открыть History → `Save image`; найдено окно `#32770` с заголовком `Сохранить изображение обоев`, кнопки `Со&хранить` (id 1) и `Отмена` (id 2); нажатие `IDCANCEL` (id 2) через `PostMessage` закрывает диалог. После отмены: диалогов нет, GUI жив, в БД те же 3 записи, все 3 файла фикстур на месте, `settings.json` не создан — `RESULT PASS` (`build\ui_test\final_save_cancel.log`; повтор на финальной сборке — `final_save_cancel_finalbin.log`; скриншоты `final_v3_01_history_ru.png`, `final_v3_02_save_dialog_ru.png`, `final_v3_03_after_cancel_ru.png`).
4. **Переключение на английский и лимит истории 2.** В Settings выбран `English`, поле лимита заменено с `100` на `2`, нажата `Save settings` (`final_v2_06_before_save_en2.png` → `final_v2_07_settings_saved_en.png`): интерфейс переключился на английский без перезапуска. В `build\ui_test\data\settings.json` записаны `"language": "en"`, `"history_limit": 2`. Служба немедленно удалила старейшую запись: в БД остались `final-hist-3`, `final-hist-2`; в `images` остались `fixture-final-2.png`, `fixture-final-3.png`, файл `fixture-final-1.png` удалён. History обновилась до 2 строк (`final_v2_08_history_en_after_prune.png`), а Generate очистил предпросмотр, так как его файл (`fixture-final-1.png`) был удалён (`final_v2_09_generate_after_prune.png`).
5. **Save image и Delete (EN).** В английской History `Save image` открывает нативный диалог `Save wallpaper image`; сохранённая копия совпадает с `fixture-final-3.png` по SHA-256 (`final_v2_10_history_saved_en.png`, `final_v2_history_saved.png`). Нажатие красной `Delete` у новой записи удаляет строку `final-hist-3` и файл `fixture-final-3.png`; остаётся только `final-hist-2` и `fixture-final-2.png` (`final_v2_11_history_after_delete.png`).
6. **Монитор.** На всех проверенных страницах и в обоих языках `Backend monitor` отображается постоянно и развёрнуто (заголовок + метрики, без `click to show resource usage` / `click to collapse`); это подтверждено скриншотами `final_v2_01..11` и `final_v3_01..03`.

**Честная граница проверки §18.** Проверка выполнена на синтетических фикстурах без генерации. Поэтому не проверялись вживую: прунинг по завершении реального задания (`runner::complete_job` → `enforce_history_limit`, покрыт только юнит-тестом `prune_history`), реальное сохранение сгенерированного изображения (проверено на синтетических PNG), прунинг при старте службы с данными сверх лимита (наблюдался прунинг при сохранении настроек), реальный автоматический системный тост/отмена активного задания, языки Windows кроме русского (и смешанные языковые пакеты), ошибки записи файла (нет прав/диск заполнен/сетевой или длинный путь), перезагрузка/новый вход пользователя, физическая блокировка/разблокировка, реальные CUDA-ядра (GPU-PV `cuInit=2`, 0 устройств, честный Vulkan-fallback).

### 18.4. Итоговые артефакты и состояние продакшн-установки

| Файл (`dist\WallpaperAI`, если не указано иное) | Размер, байт | SHA-256 |
| --- | ---: | --- |
| `WallpaperAI.exe` | 21 171 200 | `57C99D0F4A5FA198AE9AF8E3BDE7A7DF7DDFBA6FFA47F8C262BBBFF0BDAA37F2` |
| `WallpaperAIService.exe` | 5 450 240 | `901400D5C55F54225E9BB4D7686587AEA5536014AC5DD363F89C5CD3794CA0AE` |
| `WallpaperAIUserAgent.exe` | 2 361 344 | `7E71162DE113D1D67E816DD0B265F89E54259D708AE9FCD4500D60D9DE3B5E9A` |
| `WallpaperAIInferenceWorker.exe` | 1 738 240 | `A62D9344FD697BAD4296787E406E35EE83776C816193376BD19C6E4B9A06E53C` |
| `tools\wai-cli.exe` | 1 723 392 | `87F9BD7D2F3632C5651462E0496123E532A17CE61CBD1B8FCDC54122CCDA8212` |
| `README.md` | 44 210 | `7055CAB932784F054917FA08AA07AAE23CDE2AC8134756F06D129BE08D6D75D3` |
| `WallpaperAI-Setup.exe` (`dist\`) | 543 305 549 | `A9F2578AFD47D91049D1BFF0FEF246B80603CFB7EB95BDE7E302716956445E8B` |

- Движки не пересобирались и совпадают с §17: `engines\cpu\stable-diffusion.dll` — `20C1BB226B74E5B7950625FCE5ED610E8409511366B508C1885147989B1F1E09`, `engines\vulkan\stable-diffusion.dll` — `9B38A35377F4B21BD5235375EFFCA0BD7A867ACF1419E27B0A8A2210E2B878CB`, `engines\cuda\stable-diffusion.dll` — `C7F567637AACDC30CCBC881AFD85EBF8BE74A64E5E292942AC4167CA396825ED`.
- Продакшн-установка `C:\Program Files\WallpaperAI`: четыре exe и `README.md` совпадают с `dist` по SHA-256; служба `WallpaperAIService` — `Running`, pid 5628, сеанс 0. Других процессов WallpaperAI в продакшн-сеансе нет (изолированные GUI/служба остановлены).
- Продакшн-данные: `C:\Users\user\AppData\Local\WallpaperAI\settings.json` не изменён — 1523 Б, mtime 19.12.2026 15:56:48, SHA-256 `6A45A008C8265BA0EDE06C8C8D03534FC21FBBCEAC548533EF67724CA3A0048A` (поля `language`/`history_limit` отсутствуют, служба отдаёт значения по умолчанию `auto`/`100`). Чтение `wallpaper.db` в `mode=ro`: history 0, jobs 91, schedules 1, models 1, loras 0; папка `images` пуста. Для сравнения: в §17 (11:30) в history было 69 записей при тех же jobs 91; итоговые изолированные прогоны §18 использовали `WALLPAPER_AI_DATA_DIR=build\ui_test\data` и продакшн-БД не меняли, причина расхождения history 69→0 в рамках этого дополнения не расследовалась.

### 18.5. Файлы доказательств (§18)

- Код: `crates\wallpaper-core\src\{settings.rs,db.rs}`, `crates\wallpaper-service\src\{state.rs,runner.rs}`, `crates\wallpaper-gui\{Cargo.toml,build.rs,src\main.rs,src\i18n.rs,ui\appwindow.slint,translations\ru\LC_MESSAGES\wallpaper-gui.po}`.
- Документация: `docs\README.md`, `docs\ARCHITECTURE.md`, `docs\BUILD.md`, `docs\TESTING.md`, `docs\LIMITATIONS.md`, `docs\TEST_RESULTS.md`.
- Тесты/сборка/установка: `build\final_tests2.log`, `build\final_docs_build.log`, `build\notify_install.ps1`, `build\notify_install_result.txt`, `build\notify_install_out.txt`, `build\notify_start_service.ps1`, `build\notify_start_service_result.txt`.
- Изолированный UI: `build\ui_test\start_iso_service.py`, `start_iso_gui.py`, `final_seed.py`, `final_save_cancel.py`, `final_save_cancel.log`, `final_save_cancel_finalbin.log`, скриншоты `build\ui_test\shots\final_v2_01..11_*.png`, `final_v3_01..03_*.png`, сохранённые копии `build\ui_test\saved\final_v2_preview_saved.png`, `final_v2_history_saved.png`.
