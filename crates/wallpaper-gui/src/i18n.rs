//! GUI language selection and localization for Rust-authored strings.
//!
//! Slint UI literals are translated through the bundled gettext catalog in
//! `translations/`. Strings that are produced dynamically in Rust (toasts,
//! status details, schedule summaries, validation messages, dialog captions)
//! go through [`tr`] / [`tr_fmt`] instead.

use windows::Win32::Globalization::GetUserDefaultUILanguage;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Ru,
}

impl Lang {
    /// Resolve the persisted setting: `en`, `ru`, or `auto`/unknown (system UI
    /// language).
    pub fn from_setting(setting: &str) -> Self {
        match setting.trim().to_ascii_lowercase().as_str() {
            "en" => Lang::En,
            "ru" => Lang::Ru,
            _ => system_language(),
        }
    }

    /// Language code used by Slint's bundled translations.
    pub fn bundle_code(self) -> &'static str {
        match self {
            Lang::En => "en",
            Lang::Ru => "ru",
        }
    }

    /// Compact code shared with the UI-thread callbacks.
    pub fn code(self) -> u8 {
        match self {
            Lang::En => 0,
            Lang::Ru => 1,
        }
    }

    /// Decode a code produced by [`Lang::code`].
    pub fn from_code(code: u8) -> Self {
        if code == 1 {
            Lang::Ru
        } else {
            Lang::En
        }
    }
}

/// Map a Windows LANGID to a UI language: Russian for primary language id
/// `0x19`, English for everything else.
pub fn lang_from_langid(langid: u16) -> Lang {
    if (langid & 0x03FF) == 0x19 {
        Lang::Ru
    } else {
        Lang::En
    }
}

/// Language of the Windows display language (used by the `auto` setting).
pub fn system_language() -> Lang {
    // SAFETY: GetUserDefaultUILanguage takes no arguments and has no failure
    // mode; it returns the LANGID for the current user's UI language.
    lang_from_langid(unsafe { GetUserDefaultUILanguage() })
}

/// Translate an English GUI string for `lang`. Unknown strings and English
/// return the input unchanged.
pub fn tr<'a>(lang: Lang, en: &'a str) -> &'a str {
    if lang == Lang::En {
        return en;
    }
    match en {
        // ---- validation labels ----
        "Width" => "Ширина",
        "Height" => "Высота",
        "Steps" => "Шаги",
        "CFG scale" => "Масштаб CFG",
        "Seed" => "Сид",
        "LoRA weight" => "Вес LoRA",
        "CPU threads" => "Потоки CPU",
        "Rotation interval" => "Интервал смены",
        "Quiet threads" => "Потоки тихого режима",
        "Quiet memory budget" => "Лимит памяти тихого режима",
        "Quiet GPU cap" => "Лимит GPU тихого режима",
        "Away after minutes" => "Минуты отсутствия",
        "Idle CPU threshold" => "Порог простоя CPU",
        "Idle minutes" => "Минуты простоя",
        "Idle free RAM" => "Свободная RAM при простое",
        "Interval" => "Интервал",
        "Minimum idle minutes" => "Минимум минут простоя",
        "Max CPU %" => "Макс. CPU %",
        "Minimum free RAM MB" => "Минимум свободной RAM (MB)",
        "History limit" => "Лимит истории",
        "{name} must be a whole number (got '{value}')" => {
            "Значение «{name}» должно быть целым числом (получено '{value}')"
        }
        "{name} must be a number (got '{value}')" => {
            "Значение «{name}» должно быть числом (получено '{value}')"
        }

        // ---- schedule validation errors ----
        "Schedule name must not be empty" => "Название расписания не должно быть пустым",
        "Time must be in HH:MM format" => "Время должно быть в формате ЧЧ:ММ",
        "Date must be in YYYY-MM-DD format" => "Дата должна быть в формате ГГГГ-ММ-ДД",
        "Select at least one weekday" => "Выберите хотя бы один день недели",
        "Interval must be at least 1 minute" => "Интервал должен быть не меньше 1 минуты",
        "Random generation interval must be at least 1 minute" => {
            "Интервал случайной генерации должен быть не меньше 1 минуты"
        }
        "At most 16 LoRA adapters can be attached to a schedule" => {
            "К расписанию можно прикрепить не более 16 LoRA-адаптеров"
        }
        "CPU condition must be between 0 and 100 percent" => {
            "Ограничение CPU должно быть от 0 до 100 %"
        }
        "Minimum idle minutes must be at least 1" => {
            "Минимальное время простоя должно быть не меньше 1 минуты"
        }
        "The selected date/time is in the past" => "Выбранные дата и время уже прошли",

        // ---- generation parameter errors surfaced in the schedule dialog ----
        "Prompt is too long (max 8000 characters)" => {
            "Промпт слишком длинный (не более 8000 символов)"
        }
        "Image size must be at least 64x64" => "Размер изображения должен быть не меньше 64x64",
        "Image size is too large (max 8192x8192)" => {
            "Размер изображения слишком большой (максимум 8192x8192)"
        }
        "Width and height must be multiples of 8" => "Ширина и высота должны быть кратны 8",
        "Steps must be between 1 and 150" => "Число шагов должно быть от 1 до 150",
        "Resolution is too large: memory requirements would be excessive" => {
            "Разрешение слишком большое: потребуется слишком много памяти"
        }

        // ---- general toasts / status ----
        "Connected to the Wallpaper AI service" => "Подключено к службе Wallpaper AI",
        "Connection to the service was lost — trying to reconnect…" => {
            "Связь со службой потеряна — попытка переподключения…"
        }
        "Service: unavailable" => "Служба: недоступна",
        "Service status: OFFLINE\n\nThe Wallpaper AI background service (WallpaperAIService) is not reachable over the local control pipe. The GUI keeps trying to reconnect automatically. If the service is not installed or stopped, start it from Services (services.msc) or run \"WallpaperAIService.exe --console\" for diagnostics." => {
            "Статус службы: НЕ В СЕТИ\n\nФоновая служба Wallpaper AI (WallpaperAIService) недоступна через локальный канал управления. Интерфейс автоматически продолжает попытки переподключения. Если служба не установлена или остановлена, запустите её через «Службы» (services.msc) или выполните \"WallpaperAIService.exe --console\" для диагностики."
        }
        "backend offline — CPU/RAM/disk/GPU metrics unavailable" => {
            "бэкенд недоступен — метрики CPU/RAM/диска/GPU недоступны"
        }
        "The Wallpaper AI background service is not reachable" => {
            "Фоновая служба Wallpaper AI недоступна"
        }
        "The service did not respond in time" => "Служба не ответила вовремя",
        "Cancellation requested" => "Запрошена отмена",
        "Job queued again" => "Задание снова поставлено в очередь",
        "Job removed" => "Задание удалено",
        "Generate or select an image first" => {
            "Сначала сгенерируйте или выберите изображение"
        }
        "The history entry no longer exists" => "Запись истории больше не существует",
        "Prompts restored from history" => "Промпты восстановлены из истории",
        "Nothing to copy: the prompt is empty" => "Нечего копировать: промпт пуст",
        "Prompt copied to the clipboard" => "Промпт скопирован в буфер обмена",
        "Could not access the clipboard: {error}" => {
            "Не удалось получить доступ к буферу обмена: {error}"
        }
        "Could not copy the image: {error}" => {
            "Не удалось скопировать изображение: {error}"
        }
        "Could not read the image: {error}" => "Не удалось прочитать изображение: {error}",
        "Image copied to the clipboard" => "Изображение скопировано в буфер обмена",
        "History entry deleted (image file removed)" => {
            "Запись истории удалена (файл изображения удалён)"
        }
        "Schedule not found" => "Расписание не найдено",
        "Schedule queued for immediate execution" => {
            "Расписание поставлено в очередь на немедленное выполнение"
        }
        "Schedule deleted" => "Расписание удалено",
        "Scheduler paused: scheduled jobs will not start" => {
            "Планировщик приостановлен: задания по расписанию не будут запускаться"
        }
        "Scheduler resumed" => "Планировщик возобновлён",
        "Model imported and validated: {message}" => {
            "Модель импортирована и проверена: {message}"
        }
        "Model import failed: {message}" => "Ошибка импорта модели: {message}",
        "Default model updated" => "Модель по умолчанию обновлена",
        "Model validated: {message}" => "Модель проверена: {message}",
        "Validation failed: {message}" => "Проверка не пройдена: {message}",
        "Model removed from the library" => "Модель удалена из библиотеки",
        "Settings reloaded from the service" => "Настройки перезагружены из службы",
        "Refreshing…" => "Обновление…",
        "Inference worker restart requested" => "Запрошен перезапуск воркера вывода",
        "Previous wallpaper restore requested" => "Запрошено восстановление предыдущих обоев",
        "LoRA adapter removed" => "LoRA-адаптер удалён",
        "Unexpected response from the service" => "Неожиданный ответ службы",
        "LoRA imported: {message}" => "LoRA импортирован: {message}",
        "LoRA import failed: {message}" => "Ошибка импорта LoRA: {message}",
        "Wallpaper generated" => "Обои сгенерированы",
        "Wallpaper generated ({backend})" => "Обои сгенерированы ({backend})",
        "Wallpaper apply requested — the desktop agent will apply it in a moment" => {
            "Запрошено применение обоев — агент рабочего стола применит их через мгновение"
        }
        "Generation queued" => "Генерация поставлена в очередь",
        "Settings saved" => "Настройки сохранены",
        "Schedule created" => "Расписание создано",
        "Schedule updated" => "Расписание обновлено",
        "Importing model and validating it with the inference engine…" => {
            "Импорт модели и её проверка движком вывода…"
        }
        "Importing LoRA adapter…" => "Импорт LoRA-адаптера…",
        "Validating the model with the inference engine (this can take a while)…" => {
            "Проверка модели движком вывода (это может занять некоторое время)…"
        }
        "Generated image" => "Сгенерированное изображение",
        "Image details" => "Сведения об изображении",
        "Save wallpaper image" => "Сохранить изображение обоев",
        "PNG image" => "Изображение PNG",
        "JPEG image" => "Изображение JPEG",
        "The image file does not exist" => "Файл изображения не существует",
        "Could not create the destination folder: {error}" => {
            "Не удалось создать папку назначения: {error}"
        }
        "Could not save the image: {error}" => "Не удалось сохранить изображение: {error}",
        "Image saved to {path}" => "Изображение сохранено в {path}",
        "Could not open the folder: {error}" => "Не удалось открыть папку: {error}",
        "Import an image generation model" => "Импорт модели генерации изображений",
        "Image models (*.gguf, *.safetensors, *.ckpt)" => {
            "Модели изображений (*.gguf, *.safetensors, *.ckpt)"
        }
        "Import a LoRA adapter" => "Импорт LoRA-адаптера",
        "LoRA adapters (*.safetensors, *.ckpt, *.pt, *.pth, *.gguf, *.bin)" => {
            "LoRA-адаптеры (*.safetensors, *.ckpt, *.pt, *.pth, *.gguf, *.bin)"
        }
        "{title}\n{meta}\n\nPrompt:\n{prompt}\n\nFile:\n{path}" => {
            "{title}\n{meta}\n\nПромпт:\n{prompt}\n\nФайл:\n{path}"
        }
        "unverified" => "не проверено",
        "model" => "модель",
        "model registered" => "модель зарегистрирована",
        "LoRA adapter" => "LoRA-адаптер",
        "LoRA adapter registered" => "LoRA-адаптер зарегистрирован",
        "loaded as {model_name}" => "загружена как {model_name}",
        "the engine could not load the model" => "движок не смог загрузить модель",
        "unexpected response from the service" => "неожиданный ответ службы",
        "unknown error" => "неизвестная ошибка",
        "worker stopped" => "воркер остановлен",
        "Generation cancelled" => "Генерация отменена",
        "Generation failed: {error}" => "Ошибка генерации: {error}",
        "Generation interrupted: {error}" => "Генерация прервана: {error}",
        "Enter a prompt first: describe the wallpaper you want to generate" => {
            "Сначала введите промпт: опишите обои, которые хотите сгенерировать"
        }
        "none" => "нет",
        "off" => "выкл",
        "n/a" => "н/д",
        "global" => "глобально",

        // ---- job detail / status labels ----
        "Loading model… {elapsed}" => "Загрузка модели… {elapsed}",
        "Starting inference worker…" => "Запуск воркера вывода…",
        "Sampling {step}/{total} steps • {pct}% • {elapsed} elapsed" => {
            "Сэмплирование {step}/{total} шагов • {pct}% • прошло {elapsed}"
        }
        " • ETA ~{eta}" => " • осталось ~{eta}",
        "Sampling… {elapsed} elapsed" => "Сэмплирование… прошло {elapsed}",
        "Queued • {width}×{height} • {steps} steps" => {
            "В очереди • {width}×{height} • {steps} шагов"
        }
        "{width}×{height} • {steps} steps • {elapsed}" => {
            "{width}×{height} • {steps} шагов • {elapsed}"
        }
        "Generation failed" => "Ошибка генерации",
        "agent offline" => "агент недоступен",
        " • agent offline" => " • агент недоступен",
        "Generating{progress}{agent}" => "Генерация{progress}{agent}",
        "Service: running" => "Служба: работает",
        "Service: running • agent offline" => "Служба: работает • агент недоступен",
        "Service: running • worker idle" => "Служба: работает • воркер простаивает",
        "Cancelled" => "Отменено",
        "Interrupted" => "Прервано",
        "Running" => "Выполняется",
        "Queued" => "В очереди",
        "Completed" => "Завершено",
        "Failed" => "Ошибка",
        "running" => "выполняется",
        "queued" => "в очереди",
        "completed" => "завершено",
        "failed" => "ошибка",
        "cancelled" => "отменено",
        "interrupted" => "прервано",
        "ready" => "готово",
        "unsupported" => "не поддерживается",
        "missing" => "файл отсутствует",

        // ---- history meta ----
        "{width}×{height} • {steps} steps • seed {seed} • CFG {cfg} • {backend} • {duration} • {created}" => {
            "{width}×{height} • шагов: {steps} • сид {seed} • CFG {cfg} • {backend} • {duration} • {created}"
        }

        // ---- backend monitor / system metrics ----
        "svc #{svc} + worker #{worker}" => "служба #{svc} + воркер #{worker}",
        "svc #{svc} (worker idle)" => "служба #{svc} (воркер простаивает)",
        "{procs}  ·  CPU {cpu}%  ·  RAM {ram} MB (priv {priv_ram})  ·  Disk {disk}, I/O {read}/R {write}/W KB/s  ·  GPU {gpu}{backend}" => {
            "{procs}  ·  CPU {cpu}%  ·  RAM {ram} MB (частн. {priv_ram})  ·  Диск {disk}, I/O {read}/R {write}/W KB/s  ·  GPU {gpu}{backend}"
        }
        "CPU {cpu}% • RAM {ram} MB free of {total} MB • idle {idle}s • power: {power}" => {
            "CPU {cpu}% • RAM {ram} MB свободно из {total} MB • простой {idle}s • питание: {power}"
        }
        "battery {p}%" => "батарея {p}%",
        "battery" => "батарея",
        "AC" => "сеть",

        // ---- status info ----
        "Service: Running (v{version}) — uptime {uptime} — host {host}\n" => {
            "Служба: работает (v{version}) — время работы {uptime} — хост {host}\n"
        }
        "Worker: {worker} — stage: {stage} — restarts: {restarts} — loaded model: {model}\n" => {
            "Воркер: {worker} — этап: {stage} — перезапусков: {restarts} — загруженная модель: {model}\n"
        }
        "alive (pid {pid})" => "активен (pid {pid})",
        "not running" => "не запущен",
        "idle" => "простой",
        "Worker last error: {error}\n" => "Последняя ошибка воркера: {error}\n",
        "Active job: {id} — {stage} ({prompt}) — {width}×{height} • {steps} steps • {elapsed} elapsed\n" => {
            "Активное задание: {id} — {stage} ({prompt}) — {width}×{height} • {steps} шагов • прошло {elapsed}\n"
        }
        "Active job: none\n" => "Активное задание: нет\n",
        "Queue: {count} job(s) waiting\n" => "Очередь: ожидает заданий: {count}\n",
        "Scheduler: {state}\n" => "Планировщик: {state}\n",
        "paused" => "на паузе",
        "active" => "активен",
        "Desktop agent: {state}\n" => "Агент рабочего стола: {state}\n",
        "online (interactive session)" => "в сети (интерактивный сеанс)",
        "offline (wallpaper apply is queued until it is running)" => {
            "не в сети (применение обоев в очереди до его запуска)"
        }
        "Interactive user: {user}{detail}\n" => "Интерактивный пользователь: {user}{detail}\n",
        "{user} (session {session}){locked}" => "{user} (сеанс {session}){locked}",
        " — desktop locked" => " — рабочий стол заблокирован",
        " — {detail}" => " — {detail}",
        "Wallpaper: {state}{pending}{error}\n" => "Обои: {state}{pending}{error}\n",
        "last applied {name} at {time}" => "последние применённые {name} в {time}",
        "not applied yet" => "ещё не применены",
        " — apply pending" => " — применение ожидается",
        " — last error: {error}" => " — последняя ошибка: {error}",
        "Backend: {summary}\n" => "Бэкенд: {summary}\n",
        "Model: {summary}" => "Модель: {summary}",

        // ---- device summary / schedule summary / categories ----
        "{device} (not detected)" => "{device} (не обнаружено)",
        "no devices detected" => "устройства не обнаружены",
        "automatic ({id})" => "автоматически ({id})",
        "at {time}" => "в {time}",
        "every {minutes} min" => "каждые {minutes} мин",
        "random prompt from selected categories" => {
            "случайный промпт из выбранных категорий"
        }
        "built-in seasonal prompt ({season})" => "встроенный сезонный промпт ({season})",
        " • quiet" => " • тихо",
        " • apply" => " • применять",
        " • backend {backend}" => " • бэкенд {backend}",
        " • custom model" => " • своя модель",
        " • custom LoRA" => " • свой LoRA",
        " • idle {minutes}m" => " • простой {minutes}m",
        " • idle globalm" => " • простой (глобально)",
        "{mode} • {when}{flags} • {prompt}" => "{mode} • {when}{flags} • {prompt}",
        "{when}{flags} • {prompt}" => "{when}{flags} • {prompt}",
        " • locked" => " • заблокирован",
        "once" => "однократно",
        "daily" => "ежедневно",
        "weekly" => "еженедельно",
        "seasonal" => "сезонно",
        "random" => "случайно",
        "interval" => "интервал",
        "Once" => "Однократно",
        "Daily" => "Ежедневно",
        "Weekly" => "Еженедельно",
        "Seasonal" => "Сезонно",
        "Random" => "Случайно",
        "Nature" => "Природа",
        "Mountains" => "Горы",
        "Cities" => "Города",
        "Cars" => "Автомобили",
        "Cyberpunk" => "Киберпанк",
        "Space" => "Космос",
        "Minimalism" => "Минимализм",
        "Anime" => "Аниме",
        "Abstract" => "Абстракция",
        "Ready" => "Готово",
        "Unsupported" => "Не поддерживается",
        "Missing" => "Файл отсутствует",
        "Unverified" => "Не проверено",
        _ => en,
    }
}

/// Translate a template with named `{placeholder}` placeholders and substitute
/// the supplied values. English returns the same text `format!` would produce
/// for the original format string.
pub fn tr_fmt(lang: Lang, en: &str, args: &[(&str, &dyn std::fmt::Display)]) -> String {
    let mut out = tr(lang, en).to_string();
    for (name, value) in args {
        out = out.replace(&format!("{{{name}}}"), &value.to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lang_from_langid_maps_primary_language_id() {
        assert_eq!(lang_from_langid(0x0419), Lang::Ru);
        assert_eq!(lang_from_langid(0x0819), Lang::Ru);
        assert_eq!(lang_from_langid(0x0409), Lang::En);
        assert_eq!(lang_from_langid(0x0422), Lang::En);
        assert_eq!(lang_from_langid(0), Lang::En);
    }

    #[test]
    fn language_setting_resolves_explicit_and_system_values() {
        assert_eq!(Lang::from_setting("ru"), Lang::Ru);
        assert_eq!(Lang::from_setting(" RU "), Lang::Ru);
        assert_eq!(Lang::from_setting("en"), Lang::En);
        assert_eq!(Lang::from_setting("EN"), Lang::En);
        assert_eq!(Lang::from_setting("auto"), system_language());
        assert_eq!(Lang::from_setting(""), system_language());
        assert_eq!(Lang::from_setting("klingon"), system_language());
        assert_eq!(Lang::En.bundle_code(), "en");
        assert_eq!(Lang::Ru.bundle_code(), "ru");
    }

    #[test]
    fn translations_and_fallback_behave() {
        assert_eq!(tr(Lang::En, "Settings saved"), "Settings saved");
        assert_eq!(tr(Lang::Ru, "Settings saved"), "Настройки сохранены");
        assert_eq!(tr(Lang::Ru, "Cancel"), "Cancel");
        assert_eq!(
            tr(Lang::Ru, "Schedule name must not be empty"),
            "Название расписания не должно быть пустым"
        );
        assert_eq!(
            tr(Lang::Ru, "Steps must be between 1 and 150"),
            "Число шагов должно быть от 1 до 150"
        );
        assert_eq!(
            tr(Lang::Ru, "Prompts restored from history"),
            "Промпты восстановлены из истории"
        );
        assert_eq!(
            tr_fmt(
                Lang::En,
                "Image saved to {path}",
                &[("path", &"C:/x.png")]
            ),
            "Image saved to C:/x.png"
        );
        assert_eq!(
            tr_fmt(
                Lang::Ru,
                "Image saved to {path}",
                &[("path", &"C:/x.png")]
            ),
            "Изображение сохранено в C:/x.png"
        );
        assert_eq!(
            tr_fmt(
                Lang::Ru,
                "{when}{flags} • {prompt}",
                &[("when", &"at 09:00"), ("flags", &""), ("prompt", &"test")]
            ),
            "at 09:00 • test"
        );
    }
}
