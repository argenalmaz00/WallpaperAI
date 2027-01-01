# Сборка из исходных кодов

[English](BUILDING.md) · **Русский**

Инструкция по сборке Wallpaper AI из исходных кодов на Windows. Обзор приложения см. в [README](../README.ru.md).

## Требования

| Инструмент | Для чего нужен |
| --- | --- |
| Windows 10/11 x64, PowerShell 5.1+ | Всё |
| Rust stable **1.92+** с тулчейном MSVC (через `rustup`) | Workspace, служба, GUI, агент, воркер, CLI |
| Visual Studio 2022 Build Tools — «Разработка классических приложений на C++» (MSVC, CMake, Ninja) | Сборка C++ движков инференса |
| Python 3 | Только во время сборки: генерация данных токенизатора для движка |
| [Inno Setup 6](https://jrsoftware.org/isinfo.php) (`ISCC.exe`) | Необязательно: компиляция `WallpaperAI-Setup.exe` |
| NVIDIA CUDA Toolkit | Необязательно: сборка движка CUDA |
| Vulkan SDK | Необязательно: сборка движка Vulkan |
| Microsoft Edge WebView2 Runtime | Нужен во время работы (уже есть в Windows 11 и обновлённой Windows 10) |

Node.js, npm, Tauri CLI и сборщик фронтенда не требуются — веб-интерфейс состоит из статических файлов, которые Cargo встраивает в исполняемый файл.

## 1. Клонируйте репозиторий и загрузите зафиксированную версию движка

```powershell
git clone https://github.com/argenalmaz00/WallpaperAI.git
cd WallpaperAI

git clone https://github.com/leejet/stable-diffusion.cpp inference/stable-diffusion.cpp
git -C inference/stable-diffusion.cpp checkout 4aaf34b9868d73d60405e241e1f448428e38f941
```

Папка `inference/` исключена из Git и содержит зафиксированные исходники движка, из которых собираются бинарники.

## 2. Соберите и разместите движки инференса

```powershell
# CPU обязателен; добавьте cuda и/или vulkan, если установлены соответствующие SDK.
.\scripts\build_engine.ps1 -Backends cpu,cuda,vulkan -Jobs 2
```

Только CPU: `.\scripts\build_engine.ps1 -Backends cpu -Jobs 2`. Готовые движки появляются в `engines\cpu`, `engines\vulkan` и `engines\cuda` (`stable-diffusion.dll`, `sd-cli.exe`, `sd-server.exe`, `vocab_data\`). Сборка CUDA требовательна к памяти; о переменных `WAI_CUDA_CUTLASS`, `WAI_CUDA_ARCHITECTURES` и советах для машин с малым объёмом RAM см. [docs/BUILD.md](BUILD.md).

## 3. Соберите проект и установщик

```powershell
# На машинах с небольшим объёмом памяти: чтобы параллельные rustc/LTO не падали.
$env:CARGO_BUILD_JOBS = '1'

# Использует уже собранные движки; уберите -SkipTests, чтобы также прогнать юнит-тесты и smoke-тест.
.\scripts\build.ps1 -Backends cpu,cuda,vulkan -SkipEngine -SkipTests
```

Скрипт проверяет инструменты, собирает workspace, раскладывает приложение в `dist\WallpaperAI\` и компилирует `installer\WallpaperAI.iss` в `dist\WallpaperAI-Setup.exe`, если доступен Inno Setup. Полезные ключи: `-SkipInstaller`, `-SkipTests`, `-SkipSmoke`, `-DebugBuild`.

Запускайте скрипт непосредственно из PowerShell (`& .\scripts\build.ps1 -Backends cpu,cuda,vulkan ...`): список бэкендов через запятую, переданный в `powershell -File`, будет разобран как одна строка.

## 4. Тесты

```powershell
cargo test --workspace -j 1
node scripts\check-themes.mjs
```

- `tests\smoke.ps1 -Profile release` запускает изолированный сквозной smoke-тест релизной сборки; ему нужны собранный движок и совместимый файл модели.
- Проверка тем валидирует палитры, превью, контраст и названия тем в EN/RU.

## 5. Обычная сборка Cargo (без упаковки)

```powershell
cargo build --release --workspace
cargo build --release -p wallpaper-ipc --example wai-cli
```

Исполняемые файлы появятся в `target\release\`: `WallpaperAI.exe`, `WallpaperAIService.exe`, `WallpaperAIUserAgent.exe`, `WallpaperAIInferenceWorker.exe` и `examples\wai-cli.exe`. Чтобы запустить их без установки, укажите службе корень репозитория (где лежит `engines\`) и, при желании, отдельную папку данных:

```powershell
$env:WALLPAPER_AI_HOME = (Get-Location).Path
$env:WALLPAPER_AI_DATA_DIR = Join-Path (Get-Location) "build\dev-data"
.\target\release\WallpaperAIService.exe --console   # служба в консольном режиме
.\target\release\WallpaperAI.exe
```

Импортируйте модель в эту папку данных (Настройки → Модели или `wai-cli import-model <path>`).

## Результаты сборки

| Путь | Содержимое |
| --- | --- |
| `dist\WallpaperAI\` | Готовая сборка: четыре исполняемых файла, `tools\wai-cli.exe`, `engines\<backend>\`, `README.md`, опциональный установщик WebView2 |
| `dist\WallpaperAI-Setup.exe` | Установщик (при наличии Inno Setup) |
| `target\release\` | Бинарники Cargo |
| `engines\<backend>\` | Собранные движки инференса |
