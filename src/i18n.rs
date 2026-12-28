use crate::config::UiLanguage;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResolvedLang {
    En,
    Ru,
    Uk,
}

pub fn resolve_ui_language(pref: UiLanguage) -> ResolvedLang {
    match pref {
        UiLanguage::En => ResolvedLang::En,
        UiLanguage::Ru => ResolvedLang::Ru,
        UiLanguage::Uk => ResolvedLang::Uk,
        UiLanguage::System => detect_system_language(),
    }
}

fn detect_system_language() -> ResolvedLang {
    for var in ["LC_ALL", "LC_MESSAGES", "LANG"] {
        if let Ok(val) = std::env::var(var) {
            let norm = val.trim().to_ascii_lowercase();
            if norm.starts_with("uk") || norm.starts_with("ua") {
                return ResolvedLang::Uk;
            }
            if norm.starts_with("ru") {
                return ResolvedLang::Ru;
            }
            if !norm.is_empty() && norm != "c" && norm != "posix" {
                return ResolvedLang::En;
            }
        }
    }
    ResolvedLang::En
}

pub fn tr(pref: UiLanguage, key: &'static str) -> &'static str {
    let lang = resolve_ui_language(pref);
    match lang {
        ResolvedLang::En => tr_en(key),
        ResolvedLang::Ru => tr_ru(key),
        ResolvedLang::Uk => tr_uk(key),
    }
}

fn tr_en(key: &'static str) -> &'static str {
    match key {
        "ready_to_record" => "Click or press shortcut to dictate",
        "recording" => "Recording…",
        "uploading" => "Sending audio…",
        "transcribing" => "Transcribing…",
        "success_copied" => "Copied to clipboard",
        "success_pasted" => "Pasted & copied to clipboard",
        "success_edited" => "Edited — not copied",
        "done" => "Done",
        "copy" => "Copy",
        "copied_btn" => "Copied",
        "retranscribe" => "Re-run",
        "retranscribe_tip" => "Re-transcribe from RAM with another model",
        "hud_switch_model_tip" => "Switch active provider or model",
        "hud_open_settings" => "Provider Settings…",
        "retry" => "Retry",
        "save_wav" => "Save .wav",
        "discard" => "Discard",
        "stop" => "Stop",
        "auto_paste_short" => "Auto-paste",
        "configure_api_key" => "Set API key",
        "mic_busy" => "Microphone unavailable",
        "too_short" => "Recording was too short",
        "missing_api_key" => "API key is not configured",
        "missing_api_key_groq" => "Groq API key is not configured",
        "missing_api_key_gemini" => "Gemini API key is not configured",
        "missing_local_model" => {
            "No local TinyASR language pack is installed. Download one in Settings."
        }
        "save_wav_title" => "Save Dictation Audio",
        "saved_wav" => "Audio saved to disk",
        "warning_auto_stop" => "Auto-stop in",
        "settings_title" => "GnomeASR Settings",
        "about_title" => "About GnomeASR",
        "tray_start" => "Start Recording",
        "tray_stop" => "Stop & Transcribe",
        "tray_show" => "Show GnomeASR",
        "tray_hide" => "Hide GnomeASR",
        "tray_voice_editor" => "Voice Editor",
        "tray_settings" => "Settings…",
        "tray_about" => "About GnomeASR",
        "tray_quit" => "Quit",
        "tray_tooltip_idle" => "Ready — RAM-only voice dictation",
        "tray_tooltip_recording" => "Recording microphone into RAM…",
        "tray_tooltip_warning" => "Auto-stop warning (< 30s left)",
        "tray_tooltip_transcribing" => "Transcribing audio…",
        "page_groq" => "Providers & Prompt",
        "page_dictation" => "Dictation",
        "page_shortcuts" => "Shortcuts",
        "page_appearance" => "Appearance",
        "group_provider" => "Active Provider",
        "provider_row" => "Transcription Provider",
        "provider_groq_desc" => "Fast cloud Whisper",
        "provider_gemini_desc" => "Cloud · smart formatting",
        "provider_local_desc" => "Offline · no API key",
        "group_cloud_providers" => "Cloud Providers",
        "provider_status_configured" => "Configured",
        "provider_status_no_key" => "API key not set",
        "group_api" => "Groq API & Model",
        "api_key_row" => "Groq API Key",
        "api_key_hint" => {
            "Stored in GNOME Keyring (or 0600 config file fallback). Get a free key at console.groq.com."
        }
        "model_row" => "Whisper Model",
        "model_turbo_desc" => "Fastest, default",
        "model_v3_desc" => "Maximum accuracy",
        "temp_row" => "Temperature",
        "temp_hint" => "0.0 is most deterministic; higher values add variation.",
        "group_gemini" => "Gemini API & Model",
        "gemini_api_key_row" => "Gemini API Key",
        "gemini_api_key_hint" => {
            "Stored in GNOME Keyring (or 0600 config file fallback). Get a key at aistudio.google.com."
        }
        "gemini_model_row" => "Gemini Model",
        "gemini_mode_row" => "Transcription Mode",
        "gemini_mode_smart" => "Smart",
        "gemini_mode_verbatim" => "Verbatim",
        "gemini_mode_smart_desc" => {
            "Removes filler words, applies self-corrections and natural punctuation."
        }
        "gemini_mode_verbatim_desc" => {
            "Exact word-for-word transcript preserving speech as spoken."
        }
        "group_prompt" => "Style Prompt & Vocabulary",
        "prompt_expander_title" => "Style & Punctuation Prompt",
        "prompt_summary_default" => "Groq Whisper · Default",
        "prompt_summary_custom" => "Groq Whisper · Customized",
        "style_prompt_hint" => {
            "Sent to Groq Whisper as context to guide punctuation, capitalization, and mixed-language switching."
        }
        "reset_prompt" => "Reset to default",
        "vocab_expander_title" => "Custom Vocabulary",
        "vocab_summary_empty" => "Empty · Shared across all providers",
        "vocab_summary_shared" => "Shared across all providers",
        "vocab_term_singular" => "term",
        "vocab_term_plural" => "terms",
        "vocab_hint" => {
            "Comma or newline separated. Appended to Groq Whisper prompt, sent natively to Gemini Transcribe (up to 1,000 terms), and used for TinyASR context biasing."
        }
        "group_local" => "Local (TinyASR)",
        "local_status_row" => "Installed Models",
        "local_status_empty" => "No language packs installed",
        "local_packs_singular" => "pack",
        "local_packs_plural" => "packs",
        "local_check_updates_btn" => "Check for updates",
        "local_checking_updates" => "Checking…",
        "local_models_uptodate" => "Models are up to date",
        "local_updates_available_badge" => "Model updates available",
        "local_app_update_required" => "Update GnomeASR for newer models",
        "local_check_updates_failed" => "Could not check model updates",
        "local_auto_check_row" => "Check for model updates on startup",
        "local_auto_check_desc" => {
            "Checks silently once a day and shows a subtle badge (no desktop notifications)."
        }
        "local_unload_row" => "Unload model from RAM",
        "local_unload_desc" => "Auto-free after idle",
        "local_unload_immediately" => "Immediately",
        "local_unload_1m" => "After 1 min",
        "local_unload_5m" => "After 5 min",
        "local_unload_15m" => "After 15 min",
        "local_unload_never" => "Never",
        "local_ram_row" => "Model in RAM",
        "local_ram_loaded" => "Loaded (~45–75 MB)",
        "local_ram_idle" => "Not loaded (0 MB) · preloads while recording",
        "local_unload_now_btn" => "Unload now",
        "local_search_placeholder" => "Search language packs (e.g. de, polish, ja)…",
        "local_other_packs_title" => "More language packs",
        "local_recommended" => "Recommended",
        "local_download_btn" => "Download",
        "local_update_btn" => "Update",
        "local_installed_badge" => "Installed",
        "local_remove_tip" => "Remove language pack",
        "local_cancel_tip" => "Cancel download",
        "local_download_failed" => "Download failed",
        "group_audio" => "Audio & Timing",
        "dictation_lang_row" => "Dictation Language",
        "lang_auto" => "Auto-detect",
        "lang_en" => "English (en)",
        "lang_ru" => "Russian (ru)",
        "lang_uk" => "Ukrainian (uk)",
        "max_duration_row" => "Max Recording Duration",
        "dur_1m" => "1 minute",
        "dur_2m" => "2 minutes",
        "dur_3m" => "3 minutes (Default)",
        "dur_5m" => "5 minutes",
        "dur_10m" => "10 minutes",
        "group_autopaste" => "Smart Auto-Paste (Wayland)",
        "auto_paste_row" => "Auto-paste after transcription",
        "auto_paste_desc" => "Copies text to clipboard and pastes it into the focused window.",
        "paste_backend_row" => "Clipboard & Paste Method",
        "paste_backend_auto" => "Auto",
        "paste_backend_portal" => "Portal only",
        "paste_backend_checking" => "Checking GNOME Shell Helper…",
        "paste_backend_helper_ok" => "GNOME Helper active — no Remote Desktop indicator",
        "paste_backend_helper_missing" => "GNOME Helper not enabled — using RemoteDesktop portal",
        "paste_backend_portal_forced" => "Always uses GNOME RemoteDesktop & Clipboard portals",
        "paste_shortcut_auto" => "Auto",
        "paste_shortcut_row" => "Paste Keystroke",
        "paste_shortcut_desc" => {
            "Auto uses Ctrl+Shift+V in terminals and Ctrl+V elsewhere when GNOME Helper is active (defaults to Ctrl+V via Portal)."
        }
        "portal_auth_row" => "GNOME RemoteDesktop Permission",
        "portal_auth_btn" => "Authorize",
        "portal_auth_saved" => "Restore token saved (silent paste ready)",
        "portal_auth_needed" => "Will ask GNOME permission once on first paste",
        "group_hotkey" => "Global GNOME Shortcut",
        "hotkey_preset_row" => "Shortcut Combination",
        "hotkey_custom_opt" => "Custom shortcut…",
        "hotkey_custom_active" => "Active custom shortcut",
        "hotkey_change_btn" => "Change…",
        "hotkey_clear_tip" => "Clear custom shortcut",
        "hotkey_record_title" => "Press New Shortcut",
        "hotkey_record_hint" => {
            "Press a key combination (e.g. Super+Z or Super+Shift+D). Press Esc to cancel."
        }
        "hotkey_status_ok" => "Registered in GNOME custom shortcuts",
        "hotkey_status_off" => "Disabled",
        "hotkey_status_conflict" => "Registered (note: same binding also used by another slot)",
        "hotkey_popup_row" => "Show HUD window on shortcut",
        "hotkey_popup_desc" => {
            "Keep disabled to dictate without stealing focus from your active editor; tray icon shows recording state."
        }
        "group_autostart" => "Startup",
        "autostart_row" => "Launch in background at login",
        "autostart_desc" => "Starts quietly in the top-bar tray using --background.",
        "group_ui" => "Interface & Theme",
        "ui_lang_row" => "Interface Language",
        "ui_lang_system" => "System Default",
        "theme_row" => "Theme",
        "theme_system" => "System",
        "theme_dark" => "Dark",
        "theme_light" => "Light",
        "about_desc" => {
            "Instant RAM-only voice dictation for GNOME Wayland powered by Groq Whisper, Gemini Transcribe & Local TinyASR."
        }
        "about_credits" => "Created by Alex & Eva with love and hot tea 🍵✨",
        "about_checking" => "Checking for updates…",
        "about_uptodate" => "You are up to date",
        "about_available" => "Update available:",
        "about_failed" => "Could not check for updates",
        "about_copy_cmd" => "Copy update command",
        "about_copied_cmd" => "Copied!",
        "open_in_voice_editor_tip" => "Open in Voice Editor",
        "voice_editor_title" => "Voice Editor",
        "voice_editor_needs_gemini_key" => "Voice Editor requires a Gemini API key in Settings",
        "voice_editor_open_settings" => "Settings…",
        "voice_editor_dictate" => "Dictate",
        "voice_editor_edit" => "Voice Edit",
        "voice_editor_apply" => "Apply",
        "voice_editor_cancel" => "Cancel",
        "voice_editor_recording_edit" => "Speak edit instruction…",
        "voice_editor_recording_dictate" => "Dictating draft…",
        "voice_editor_applying" => "Applying voice edit…",
        "voice_editor_compare" => "Compare",
        "voice_editor_compare_with" => "Compare with:",
        "voice_editor_original" => "Original",
        "voice_editor_draft" => "Draft",
        "voice_editor_paste_tip" => "Paste from clipboard",
        "voice_editor_clear_tip" => "Clear text and history",
        "voice_editor_prev_version_tip" => "Previous version",
        "voice_editor_next_version_tip" => "Next version",
        "voice_editor_select_version_tip" => "Switch version",
        "voice_editor_hud_busy" => "Main dictation is active",
        "voice_editor_too_large" => "Text exceeds Gemini 64 KiB limit",
        _ => key,
    }
}

fn tr_ru(key: &'static str) -> &'static str {
    match key {
        "ready_to_record" => "Нажмите или используйте хоткей для диктовки",
        "recording" => "Идёт запись…",
        "uploading" => "Отправка аудио…",
        "transcribing" => "Расшифровка…",
        "success_copied" => "Скопировано в буфер",
        "success_pasted" => "Вставлено и скопировано",
        "success_edited" => "Изменено — не скопировано",
        "done" => "Готово",
        "copy" => "Копировать",
        "copied_btn" => "Скопировано",
        "retranscribe" => "Перегнать",
        "retranscribe_tip" => "Перерасшифровать из RAM другой моделью",
        "hud_switch_model_tip" => "Сменить активный провайдер или модель",
        "hud_open_settings" => "Настройки провайдеров…",
        "retry" => "Повторить",
        "save_wav" => "Сохранить .wav",
        "discard" => "Сбросить",
        "stop" => "Стоп",
        "auto_paste_short" => "Автовставка",
        "configure_api_key" => "Укажите API-ключ",
        "mic_busy" => "Микрофон недоступен",
        "too_short" => "Запись слишком короткая",
        "missing_api_key" => "API-ключ не настроен",
        "missing_api_key_groq" => "API-ключ Groq не настроен",
        "missing_api_key_gemini" => "API-ключ Gemini не настроен",
        "missing_local_model" => {
            "Локальный языковой пакет TinyASR не установлен. Скачайте его в настройках."
        }
        "save_wav_title" => "Сохранить аудиозапись",
        "saved_wav" => "Аудио сохранено на диск",
        "warning_auto_stop" => "Автостоп через",
        "settings_title" => "Настройки GnomeASR",
        "about_title" => "О программе GnomeASR",
        "tray_start" => "Начать запись",
        "tray_stop" => "Остановить и расшифровать",
        "tray_show" => "Показать GnomeASR",
        "tray_hide" => "Скрыть GnomeASR",
        "tray_voice_editor" => "Голосовой редактор",
        "tray_settings" => "Настройки…",
        "tray_about" => "О программе GnomeASR",
        "tray_quit" => "Выйти",
        "tray_tooltip_idle" => "Готов — RAM-only диктовка",
        "tray_tooltip_recording" => "Запись с микрофона в RAM…",
        "tray_tooltip_warning" => "Скоро автостоп (< 30 сек)",
        "tray_tooltip_transcribing" => "Расшифровка аудио…",
        "page_groq" => "Провайдеры и промпт",
        "page_dictation" => "Диктовка",
        "page_shortcuts" => "Хоткеи",
        "page_appearance" => "Внешний вид",
        "group_provider" => "Активный провайдер",
        "provider_row" => "Провайдер расшифровки",
        "provider_groq_desc" => "Облачный Whisper",
        "provider_gemini_desc" => "Облако · умное форматирование",
        "provider_local_desc" => "Офлайн · без API-ключа",
        "group_cloud_providers" => "Облачные провайдеры",
        "provider_status_configured" => "Настроен",
        "provider_status_no_key" => "API-ключ не указан",
        "group_api" => "Groq API и модель",
        "api_key_row" => "API-ключ Groq",
        "api_key_hint" => {
            "Хранится в GNOME Keyring (или в файле с правами 0600). Ключ можно получить на console.groq.com."
        }
        "model_row" => "Модель Whisper",
        "model_turbo_desc" => "Быстрая (по умолчанию)",
        "model_v3_desc" => "Максимум точности",
        "temp_row" => "Температура",
        "temp_hint" => "0.0 — максимальная точность; выше — больше вариативности.",
        "group_gemini" => "Gemini API и модель",
        "gemini_api_key_row" => "API-ключ Gemini",
        "gemini_api_key_hint" => {
            "Хранится в GNOME Keyring (или в файле с правами 0600). Ключ можно получить на aistudio.google.com."
        }
        "gemini_model_row" => "Модель Gemini",
        "gemini_mode_row" => "Режим расшифровки",
        "gemini_mode_smart" => "Smart",
        "gemini_mode_verbatim" => "Verbatim",
        "gemini_mode_smart_desc" => {
            "Убирает слова-паразиты, исправляет оговорки и сам расставляет пунктуацию."
        }
        "gemini_mode_verbatim_desc" => "Дословная расшифровка речи без редактирования.",
        "group_prompt" => "Стиль-промпт и словарь",
        "prompt_expander_title" => "Стиль-промпт пунктуации",
        "prompt_summary_default" => "Groq Whisper · По умолчанию",
        "prompt_summary_custom" => "Groq Whisper · Изменён",
        "style_prompt_hint" => {
            "Передаётся Groq Whisper как контекст для грамотной пунктуации, заглавных букв и переключения языков."
        }
        "reset_prompt" => "Сбросить на базовый",
        "vocab_expander_title" => "Пользовательский словарь",
        "vocab_summary_empty" => "Пусто · Общий для всех провайдеров",
        "vocab_summary_shared" => "Общий для всех провайдеров",
        "vocab_term_singular" => "термин",
        "vocab_term_plural" => "терминов",
        "vocab_hint" => {
            "Через запятую или с новой строки. Добавляется в промпт Groq Whisper, передаётся нативно в Gemini Transcribe (до 1 000 терминов) и используется для context biasing в TinyASR."
        }
        "group_local" => "Локальный (TinyASR)",
        "local_status_row" => "Установленные модели",
        "local_status_empty" => "Языковые пакеты не установлены",
        "local_packs_singular" => "пакет",
        "local_packs_plural" => "пакетов",
        "local_check_updates_btn" => "Проверить обновления",
        "local_checking_updates" => "Проверка…",
        "local_models_uptodate" => "Модели актуальны",
        "local_updates_available_badge" => "Доступны обновления моделей",
        "local_app_update_required" => "Обновите GnomeASR для новых моделей",
        "local_check_updates_failed" => "Не удалось проверить обновления моделей",
        "local_auto_check_row" => "Проверять обновления моделей при старте",
        "local_auto_check_desc" => {
            "Тихая проверка раз в сутки с бейджиком в окне (без уведомлений GNOME)."
        }
        "local_unload_row" => "Выгружать модель из RAM",
        "local_unload_desc" => "Авто-выгрузка при простое",
        "local_unload_immediately" => "Сразу",
        "local_unload_1m" => "Через 1 мин",
        "local_unload_5m" => "Через 5 мин",
        "local_unload_15m" => "Через 15 мин",
        "local_unload_never" => "Никогда",
        "local_ram_row" => "Модель в RAM",
        "local_ram_loaded" => "Загружена (~45–75 МБ)",
        "local_ram_idle" => "Не загружена (0 МБ) · прогревается при записи",
        "local_unload_now_btn" => "Выгрузить",
        "local_search_placeholder" => "Поиск языковых пакетов (напр. de, polish, ja)…",
        "local_other_packs_title" => "Другие языковые пакеты",
        "local_recommended" => "Рекомендуемый",
        "local_download_btn" => "Скачать",
        "local_update_btn" => "Обновить",
        "local_installed_badge" => "Установлен",
        "local_remove_tip" => "Удалить языковой пакет",
        "local_cancel_tip" => "Отменить загрузку",
        "local_download_failed" => "Ошибка загрузки",
        "group_audio" => "Звук и таймер",
        "dictation_lang_row" => "Язык диктовки",
        "lang_auto" => "Автоопределение",
        "lang_en" => "Английский (en)",
        "lang_ru" => "Русский (ru)",
        "lang_uk" => "Украинский (uk)",
        "max_duration_row" => "Макс. длительность записи",
        "dur_1m" => "1 минута",
        "dur_2m" => "2 минуты",
        "dur_3m" => "3 минуты (по умолчанию)",
        "dur_5m" => "5 минут",
        "dur_10m" => "10 минут",
        "group_autopaste" => "Умная автовставка (Wayland)",
        "auto_paste_row" => "Автоматически вставлять текст",
        "auto_paste_desc" => "Копирует текст в буфер и вставляет его в активное окно.",
        "paste_backend_row" => "Способ буфера и вставки",
        "paste_backend_auto" => "Авто",
        "paste_backend_portal" => "Портал",
        "paste_backend_checking" => "Проверка GNOME Shell Helper…",
        "paste_backend_helper_ok" => "GNOME Helper активен — без индикатора Remote Desktop",
        "paste_backend_helper_missing" => {
            "GNOME Helper не включён — используется RemoteDesktop-портал"
        }
        "paste_backend_portal_forced" => {
            "Всегда использует порталы GNOME RemoteDesktop и Clipboard"
        }
        "paste_shortcut_auto" => "Авто",
        "paste_shortcut_row" => "Комбинация вставки",
        "paste_shortcut_desc" => {
            "Авто с GNOME Helper само шлёт Ctrl+Shift+V в терминалы и Ctrl+V в остальные окна (через портал — Ctrl+V)."
        }
        "portal_auth_row" => "Доступ GNOME RemoteDesktop",
        "portal_auth_btn" => "Авторизовать",
        "portal_auth_saved" => "Токен сохранён (тихая вставка готова)",
        "portal_auth_needed" => "Запросит разрешение GNOME один раз при первой вставке",
        "group_hotkey" => "Глобальный хоткей GNOME",
        "hotkey_preset_row" => "Комбинация клавиш",
        "hotkey_custom_opt" => "Своя комбинация…",
        "hotkey_custom_active" => "Активная своя комбинация",
        "hotkey_change_btn" => "Изменить…",
        "hotkey_clear_tip" => "Удалить свою комбинацию",
        "hotkey_record_title" => "Нажмите новый хоткей",
        "hotkey_record_hint" => {
            "Нажмите комбинацию клавиш (например, Super+Z или Super+Shift+D). Esc — отмена."
        }
        "hotkey_status_ok" => "Зарегистрирован в системных хоткеях GNOME",
        "hotkey_status_off" => "Отключён",
        "hotkey_status_conflict" => {
            "Зарегистрирован (внимание: эта комбинация занята другим слотом)"
        }
        "hotkey_popup_row" => "Показывать окно HUD по хоткею",
        "hotkey_popup_desc" => {
            "Если выключено, фокус не уходит из вашего редактора; статус записи виден на иконке в трее."
        }
        "group_autostart" => "Автозапуск",
        "autostart_row" => "Запускать в фоне при входе",
        "autostart_desc" => "Стартует тихо в трее с флагом --background.",
        "group_ui" => "Интерфейс и тема",
        "ui_lang_row" => "Язык интерфейса",
        "ui_lang_system" => "Системный",
        "theme_row" => "Тема оформления",
        "theme_system" => "Системная",
        "theme_dark" => "Тёмная",
        "theme_light" => "Светлая",
        "about_desc" => {
            "Мгновенная голосовая диктовка только в RAM для GNOME Wayland на базе Groq Whisper, Gemini Transcribe и Local TinyASR."
        }
        "about_credits" => "Создано Алексом и Эвой с любовью и горячим чаем 🍵✨",
        "about_checking" => "Проверка обновлений…",
        "about_uptodate" => "У вас актуальная версия",
        "about_available" => "Доступно обновление:",
        "about_failed" => "Не удалось проверить обновления",
        "about_copy_cmd" => "Копировать команду обновления",
        "about_copied_cmd" => "Скопировано!",
        "open_in_voice_editor_tip" => "Открыть в голосовом редакторе",
        "voice_editor_title" => "Голосовой редактор",
        "voice_editor_needs_gemini_key" => {
            "Для голосового редактора нужен API-ключ Gemini в настройках"
        }
        "voice_editor_open_settings" => "Настройки…",
        "voice_editor_dictate" => "Диктовать",
        "voice_editor_edit" => "Править голосом",
        "voice_editor_apply" => "Применить",
        "voice_editor_cancel" => "Отмена",
        "voice_editor_recording_edit" => "Надиктуйте команду правки…",
        "voice_editor_recording_dictate" => "Диктовка черновика…",
        "voice_editor_applying" => "Применяю правку…",
        "voice_editor_compare" => "Сравнить",
        "voice_editor_compare_with" => "Сравнить с:",
        "voice_editor_original" => "Оригинал",
        "voice_editor_draft" => "Черновик",
        "voice_editor_paste_tip" => "Вставить из буфера",
        "voice_editor_clear_tip" => "Очистить текст и историю",
        "voice_editor_prev_version_tip" => "Предыдущая версия",
        "voice_editor_next_version_tip" => "Следующая версия",
        "voice_editor_select_version_tip" => "Выбрать версию",
        "voice_editor_hud_busy" => "Идёт диктовка в основном окне",
        "voice_editor_too_large" => "Текст превышает лимит Gemini 64 КиБ",
        _ => tr_en(key),
    }
}

fn tr_uk(key: &'static str) -> &'static str {
    match key {
        "ready_to_record" => "Натисніть або скористайтеся хоткеєм для диктування",
        "recording" => "Триває запис…",
        "uploading" => "Надсилання аудіо…",
        "transcribing" => "Розшифрування…",
        "success_copied" => "Скопійовано в буфер",
        "success_pasted" => "Вставлено і скопійовано",
        "success_edited" => "Змінено — не скопійовано",
        "done" => "Готово",
        "copy" => "Копіювати",
        "copied_btn" => "Скопійовано",
        "retranscribe" => "Перегнати",
        "retranscribe_tip" => "Перерозшифрувати з RAM іншою моделлю",
        "hud_switch_model_tip" => "Змінити активний провайдер або модель",
        "hud_open_settings" => "Налаштування провайдерів…",
        "retry" => "Повторити",
        "save_wav" => "Зберегти .wav",
        "discard" => "Скинути",
        "stop" => "Стоп",
        "auto_paste_short" => "Автовставка",
        "configure_api_key" => "Вкажіть API-ключ",
        "mic_busy" => "Мікрофон недоступний",
        "too_short" => "Запис занадто короткий",
        "missing_api_key" => "API-ключ не налаштований",
        "missing_api_key_groq" => "API-ключ Groq не налаштований",
        "missing_api_key_gemini" => "API-ключ Gemini не налаштований",
        "missing_local_model" => {
            "Локальний мовний пакет TinyASR не встановлено. Завантажте його в налаштуваннях."
        }
        "save_wav_title" => "Зберегти аудіозапис",
        "saved_wav" => "Аудіо збережено на диск",
        "warning_auto_stop" => "Автостоп через",
        "settings_title" => "Налаштування GnomeASR",
        "about_title" => "Про програму GnomeASR",
        "tray_start" => "Почати запис",
        "tray_stop" => "Зупинити й розшифрувати",
        "tray_show" => "Показати GnomeASR",
        "tray_hide" => "Сховати GnomeASR",
        "tray_voice_editor" => "Голосовий редактор",
        "tray_settings" => "Налаштування…",
        "tray_about" => "Про програму GnomeASR",
        "tray_quit" => "Вийти",
        "tray_tooltip_idle" => "Готово — RAM-only диктування",
        "tray_tooltip_recording" => "Запис із мікрофона в RAM…",
        "tray_tooltip_warning" => "Незабаром автостоп (< 30 сек)",
        "tray_tooltip_transcribing" => "Розшифрування аудіо…",
        "page_groq" => "Провайдери і промпт",
        "page_dictation" => "Диктування",
        "page_shortcuts" => "Хоткеї",
        "page_appearance" => "Вигляд",
        "group_provider" => "Активний провайдер",
        "provider_row" => "Провайдер розшифрування",
        "provider_groq_desc" => "Хмарний Whisper",
        "provider_gemini_desc" => "Хмара · розумне форматування",
        "provider_local_desc" => "Офлайн · без API-ключа",
        "group_cloud_providers" => "Хмарні провайдери",
        "provider_status_configured" => "Налаштовано",
        "provider_status_no_key" => "API-ключ не вказано",
        "group_api" => "Groq API та модель",
        "api_key_row" => "API-ключ Groq",
        "api_key_hint" => {
            "Зберігається в GNOME Keyring (або у файлі з правами 0600). Ключ можна отримати на console.groq.com."
        }
        "model_row" => "Модель Whisper",
        "model_turbo_desc" => "Швидка (типово)",
        "model_v3_desc" => "Максимум точності",
        "temp_row" => "Температура",
        "temp_hint" => "0.0 — найточніший режим; вище — більше варіативності.",
        "group_gemini" => "Gemini API та модель",
        "gemini_api_key_row" => "API-ключ Gemini",
        "gemini_api_key_hint" => {
            "Зберігається в GNOME Keyring (або у файлі з правами 0600). Ключ можна отримати на aistudio.google.com."
        }
        "gemini_model_row" => "Модель Gemini",
        "gemini_mode_row" => "Режим розшифрування",
        "gemini_mode_smart" => "Smart",
        "gemini_mode_verbatim" => "Verbatim",
        "gemini_mode_smart_desc" => {
            "Прибирає слова-паразити, виправляє обмовки й сам розставляє пунктуацію."
        }
        "gemini_mode_verbatim_desc" => "Дослівне розшифрування мовлення без редагування.",
        "group_prompt" => "Стиль-промпт і словник",
        "prompt_expander_title" => "Стиль-промпт пунктуації",
        "prompt_summary_default" => "Groq Whisper · Типовий",
        "prompt_summary_custom" => "Groq Whisper · Змінено",
        "style_prompt_hint" => {
            "Передається Groq Whisper як контекст для грамотної пунктуації, великих літер і перемикання мов."
        }
        "reset_prompt" => "Скинути до базового",
        "vocab_expander_title" => "Словник користувача",
        "vocab_summary_empty" => "Порожньо · Спільний для всіх провайдерів",
        "vocab_summary_shared" => "Спільний для всіх провайдерів",
        "vocab_term_singular" => "термін",
        "vocab_term_plural" => "термінів",
        "vocab_hint" => {
            "Через кому або з нового рядка. Додається в промпт Groq Whisper, передається нативно в Gemini Transcribe (до 1 000 термінів) та використовується для context biasing у TinyASR."
        }
        "group_local" => "Локальний (TinyASR)",
        "local_status_row" => "Встановлені моделі",
        "local_status_empty" => "Мовні пакети не встановлено",
        "local_packs_singular" => "пакет",
        "local_packs_plural" => "пакетів",
        "local_check_updates_btn" => "Перевірити оновлення",
        "local_checking_updates" => "Перевірка…",
        "local_models_uptodate" => "Моделі актуальні",
        "local_updates_available_badge" => "Доступні оновлення моделей",
        "local_app_update_required" => "Оновіть GnomeASR для нових моделей",
        "local_check_updates_failed" => "Не вдалося перевірити оновлення моделей",
        "local_auto_check_row" => "Перевіряти оновлення моделей під час запуску",
        "local_auto_check_desc" => {
            "Тиха перевірка раз на добу з бейджем у вікні (без сповіщень GNOME)."
        }
        "local_unload_row" => "Вивантажувати модель із RAM",
        "local_unload_desc" => "Авто-вивантаження під час простою",
        "local_unload_immediately" => "Одразу",
        "local_unload_1m" => "Через 1 хв",
        "local_unload_5m" => "Через 5 хв",
        "local_unload_15m" => "Через 15 хв",
        "local_unload_never" => "Ніколи",
        "local_ram_row" => "Модель у RAM",
        "local_ram_loaded" => "Завантажена (~45–75 МБ)",
        "local_ram_idle" => "Не завантажена (0 МБ) · прогрівається під час запису",
        "local_unload_now_btn" => "Вивантажити",
        "local_search_placeholder" => "Пошук мовних пакетів (напр. de, polish, ja)…",
        "local_other_packs_title" => "Інші мовні пакети",
        "local_recommended" => "Рекомендований",
        "local_download_btn" => "Завантажити",
        "local_update_btn" => "Оновити",
        "local_installed_badge" => "Встановлено",
        "local_remove_tip" => "Видалити мовний пакет",
        "local_cancel_tip" => "Скасувати завантаження",
        "local_download_failed" => "Помилка завантаження",
        "group_audio" => "Звук і таймер",
        "dictation_lang_row" => "Мова диктування",
        "lang_auto" => "Автовизначення",
        "lang_en" => "Англійська (en)",
        "lang_ru" => "Російська (ru)",
        "lang_uk" => "Українська (uk)",
        "max_duration_row" => "Макс. тривалість запису",
        "dur_1m" => "1 хвилина",
        "dur_2m" => "2 хвилини",
        "dur_3m" => "3 хвилини (типово)",
        "dur_5m" => "5 хвилин",
        "dur_10m" => "10 хвилин",
        "group_autopaste" => "Розумна автовставка (Wayland)",
        "auto_paste_row" => "Автоматично вставляти текст",
        "auto_paste_desc" => "Копіює текст у буфер і вставляє його в активне вікно.",
        "paste_backend_row" => "Спосіб буфера та вставлення",
        "paste_backend_auto" => "Авто",
        "paste_backend_portal" => "Портал",
        "paste_backend_checking" => "Перевірка GNOME Shell Helper…",
        "paste_backend_helper_ok" => "GNOME Helper активний — без індикатора Remote Desktop",
        "paste_backend_helper_missing" => {
            "GNOME Helper не ввімкнено — використовується RemoteDesktop-портал"
        }
        "paste_backend_portal_forced" => {
            "Завжди використовує портали GNOME RemoteDesktop і Clipboard"
        }
        "paste_shortcut_auto" => "Авто",
        "paste_shortcut_row" => "Комбінація вставлення",
        "paste_shortcut_desc" => {
            "Авто з GNOME Helper саме надсилає Ctrl+Shift+V у термінали й Ctrl+V в інші вікна (через портал — Ctrl+V)."
        }
        "portal_auth_row" => "Доступ GNOME RemoteDesktop",
        "portal_auth_btn" => "Авторизувати",
        "portal_auth_saved" => "Токен збережено (тиха вставка готова)",
        "portal_auth_needed" => "Запитає дозвіл GNOME один раз під час першої вставки",
        "group_hotkey" => "Глобальний хоткей GNOME",
        "hotkey_preset_row" => "Комбінація клавіш",
        "hotkey_custom_opt" => "Власна комбінація…",
        "hotkey_custom_active" => "Активна власна комбінація",
        "hotkey_change_btn" => "Змінити…",
        "hotkey_clear_tip" => "Видалити власну комбінацію",
        "hotkey_record_title" => "Натисніть новий хоткей",
        "hotkey_record_hint" => {
            "Натисніть комбінацію клавіш (наприклад, Super+Z або Super+Shift+D). Esc — скасувати."
        }
        "hotkey_status_ok" => "Зареєстровано в системних хоткеях GNOME",
        "hotkey_status_off" => "Вимкнено",
        "hotkey_status_conflict" => "Зареєстровано (увага: ця комбінація зайнята іншим слотом)",
        "hotkey_popup_row" => "Показувати вікно HUD за хоткеєм",
        "hotkey_popup_desc" => {
            "Коли вимкнено, фокус не залишає ваш редактор; стан запису видно на іконці в треї."
        }
        "group_autostart" => "Автозапуск",
        "autostart_row" => "Запускати у фоні під час входу",
        "autostart_desc" => "Стартує тихо в треї з прапором --background.",
        "group_ui" => "Інтерфейс і тема",
        "ui_lang_row" => "Мова інтерфейсу",
        "ui_lang_system" => "Системна",
        "theme_row" => "Тема оформлення",
        "theme_system" => "Системна",
        "theme_dark" => "Темна",
        "theme_light" => "Світла",
        "about_desc" => {
            "Миттєве голосове диктування лише в RAM для GNOME Wayland на базі Groq Whisper, Gemini Transcribe та Local TinyASR."
        }
        "about_credits" => "Створено Алексом та Евою з любов'ю та гарячим чаєм 🍵✨",
        "about_checking" => "Перевірка оновлень…",
        "about_uptodate" => "У вас актуальна версія",
        "about_available" => "Доступне оновлення:",
        "about_failed" => "Не вдалося перевірити оновлення",
        "about_copy_cmd" => "Копіювати команду оновлення",
        "about_copied_cmd" => "Скопійовано!",
        "open_in_voice_editor_tip" => "Відкрити в голосовому редакторі",
        "voice_editor_title" => "Голосовий редактор",
        "voice_editor_needs_gemini_key" => {
            "Для голосового редактора потрібен API-ключ Gemini в налаштуваннях"
        }
        "voice_editor_open_settings" => "Налаштування…",
        "voice_editor_dictate" => "Диктувати",
        "voice_editor_edit" => "Правити голосом",
        "voice_editor_apply" => "Застосувати",
        "voice_editor_cancel" => "Скасувати",
        "voice_editor_recording_edit" => "Надиктуйте команду правки…",
        "voice_editor_recording_dictate" => "Диктування чернетки…",
        "voice_editor_applying" => "Застосовую правку…",
        "voice_editor_compare" => "Порівняти",
        "voice_editor_compare_with" => "Порівняти з:",
        "voice_editor_original" => "Оригінал",
        "voice_editor_draft" => "Чернетка",
        "voice_editor_paste_tip" => "Вставити з буфера",
        "voice_editor_clear_tip" => "Очистити текст і історію",
        "voice_editor_prev_version_tip" => "Попередня версія",
        "voice_editor_next_version_tip" => "Наступна версія",
        "voice_editor_select_version_tip" => "Вибрати версію",
        "voice_editor_hud_busy" => "Триває диктування в головному вікні",
        "voice_editor_too_large" => "Текст перевищує ліміт Gemini 64 КіБ",
        _ => tr_en(key),
    }
}
