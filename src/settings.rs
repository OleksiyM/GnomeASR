use crate::config::{
    APP_ID, ApiKeys, Config, DEFAULT_STYLE_PROMPT, DictationLanguage, GeminiMode, GeminiModel,
    PasteBackend, PasteShortcut, Provider, SecretStore, ThemePreference, UiLanguage, WhisperModel,
};
use crate::i18n::tr;
use crate::paste::{self, PortalPaster};
use crate::shortcuts::{
    ShortcutSyncState, format_binding_display, is_preset_binding, normalize_captured_shortcut,
    preset_shortcuts, sync_gnome_shortcut,
};
use adw::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, EventControllerKey, Frame, Image, Label, ListBox, ListBoxRow,
    Orientation, PolicyType, PropagationPhase, ScrolledWindow, Stack, StackTransitionType,
    StringList, TextView, WrapMode, gdk, glib,
};
use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;

const DURATIONS: [u32; 5] = [60, 120, 180, 300, 600];
const TEMPERATURES: [f32; 6] = [0.0, 0.1, 0.2, 0.3, 0.5, 0.7];

thread_local! {
    static SETTINGS_WINDOW: RefCell<Option<glib::WeakRef<adw::Window>>> = const { RefCell::new(None) };
}

#[derive(Clone)]
pub struct SettingsCallbacks {
    pub on_config_changed: Rc<dyn Fn()>,
    pub on_api_key_changed: Rc<dyn Fn()>,
    pub on_apply_theme: Rc<dyn Fn(ThemePreference)>,
}

pub fn show_settings_dialog(
    parent: &adw::ApplicationWindow,
    config: Rc<RefCell<Config>>,
    api_keys: Rc<RefCell<ApiKeys>>,
    paster: Rc<PortalPaster>,
    callbacks: SettingsCallbacks,
) {
    show_settings_window_at(parent, config, api_keys, paster, callbacks, None);
}

fn show_settings_window_at(
    parent: &adw::ApplicationWindow,
    config: Rc<RefCell<Config>>,
    api_keys: Rc<RefCell<ApiKeys>>,
    paster: Rc<PortalPaster>,
    callbacks: SettingsCallbacks,
    initial_section: Option<&'static str>,
) {
    if initial_section.is_none()
        && let Some(existing) =
            SETTINGS_WINDOW.with(|slot| slot.borrow().as_ref().and_then(glib::WeakRef::upgrade))
    {
        existing.present();
        return;
    }

    let lang = config.borrow().ui_language;
    let window = adw::Window::builder()
        .title(tr(lang, "settings_title"))
        .default_width(820)
        .default_height(580)
        .width_request(360)
        .height_request(400)
        .resizable(true)
        .build();
    if parent.is_visible() {
        window.set_transient_for(Some(parent));
    }
    if let Some(app) = parent.application() {
        window.set_application(Some(&app));
    }

    SETTINGS_WINDOW.with(|slot| {
        *slot.borrow_mut() = Some(window.downgrade());
    });

    // -----------------------------------------------------------------------
    // Section 1: Providers & Prompt
    // -----------------------------------------------------------------------
    let page_providers = adw::PreferencesPage::builder()
        .name("providers")
        .title(tr(lang, "page_groq"))
        .icon_name("audio-input-microphone-symbolic")
        .build();

    let group_provider = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_provider")))
        .build();

    let provider_list = StringList::new(&[
        Provider::Groq.display_name(),
        Provider::Gemini.display_name(),
    ]);
    let initial_provider = config.borrow().provider;
    let provider_row = adw::ComboRow::builder()
        .title(tr(lang, "provider_row"))
        .model(&provider_list)
        .selected(match initial_provider {
            Provider::Groq => 0,
            Provider::Gemini => 1,
        })
        .subtitle(match initial_provider {
            Provider::Groq => tr(lang, "provider_groq_desc"),
            Provider::Gemini => tr(lang, "provider_gemini_desc"),
        })
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        provider_row.connect_selected_notify(move |row| {
            let chosen = if row.selected() == 1 {
                Provider::Gemini
            } else {
                Provider::Groq
            };
            let ui_lang = {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.provider = chosen;
                let _ = cfg.save();
                cfg.ui_language
            };
            row.set_subtitle(match chosen {
                Provider::Groq => tr(ui_lang, "provider_groq_desc"),
                Provider::Gemini => tr(ui_lang, "provider_gemini_desc"),
            });
            cb();
        });
    }
    group_provider.add(&provider_row);
    page_providers.add(&group_provider);

    let group_api = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_api")))
        .build();

    let api_row = adw::PasswordEntryRow::builder()
        .title(tr(lang, "api_key_row"))
        .text(api_keys.borrow().groq.as_str())
        .use_markup(false)
        .build();
    {
        let api_keys_cell = api_keys.clone();
        let cb = callbacks.on_api_key_changed.clone();
        api_row.connect_changed(move |row| {
            let value = row.text().to_string();
            api_keys_cell
                .borrow_mut()
                .set_for_provider(Provider::Groq, value.clone());
            let _ = SecretStore::save_provider_key(Provider::Groq, &value);
            cb();
        });
    }
    group_api.add(&api_row);

    let api_hint = Label::builder()
        .label(tr(lang, "api_key_hint"))
        .css_classes(["dim-label", "caption"])
        .xalign(0.0)
        .wrap(true)
        .margin_top(6)
        .build();
    group_api.add(&api_hint);

    let model_list = StringList::new(&[
        WhisperModel::WhisperLargeV3Turbo.display_name(),
        WhisperModel::WhisperLargeV3.display_name(),
    ]);
    let model_row = adw::ComboRow::builder()
        .title(tr(lang, "model_row"))
        .model(&model_list)
        .selected(match config.borrow().model {
            WhisperModel::WhisperLargeV3Turbo => 0,
            WhisperModel::WhisperLargeV3 => 1,
        })
        .subtitle(match config.borrow().model {
            WhisperModel::WhisperLargeV3Turbo => tr(lang, "model_turbo_desc"),
            WhisperModel::WhisperLargeV3 => tr(lang, "model_v3_desc"),
        })
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        model_row.connect_selected_notify(move |row| {
            let model = if row.selected() == 1 {
                WhisperModel::WhisperLargeV3
            } else {
                WhisperModel::WhisperLargeV3Turbo
            };
            let ui_lang = {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.model = model;
                let _ = cfg.save();
                cfg.ui_language
            };
            row.set_subtitle(match model {
                WhisperModel::WhisperLargeV3Turbo => tr(ui_lang, "model_turbo_desc"),
                WhisperModel::WhisperLargeV3 => tr(ui_lang, "model_v3_desc"),
            });
            cb();
        });
    }
    group_api.add(&model_row);

    let temp_labels: Vec<String> = TEMPERATURES.iter().map(|t| format!("{t:.1}")).collect();
    let temp_refs: Vec<&str> = temp_labels.iter().map(String::as_str).collect();
    let temp_list = StringList::new(&temp_refs);
    let temp_idx = TEMPERATURES
        .iter()
        .position(|&t| (t - config.borrow().temperature).abs() < 0.05)
        .unwrap_or(0) as u32;
    let temp_row = adw::ComboRow::builder()
        .title(tr(lang, "temp_row"))
        .subtitle(tr(lang, "temp_hint"))
        .model(&temp_list)
        .selected(temp_idx)
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        temp_row.connect_selected_notify(move |row| {
            let idx = (row.selected() as usize).min(TEMPERATURES.len() - 1);
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.temperature = TEMPERATURES[idx];
                let _ = cfg.save();
            }
            cb();
        });
    }
    group_api.add(&temp_row);
    page_providers.add(&group_api);

    let group_gemini = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_gemini")))
        .build();

    let gemini_api_row = adw::PasswordEntryRow::builder()
        .title(tr(lang, "gemini_api_key_row"))
        .text(api_keys.borrow().gemini.as_str())
        .use_markup(false)
        .build();
    {
        let api_keys_cell = api_keys.clone();
        let cb = callbacks.on_api_key_changed.clone();
        gemini_api_row.connect_changed(move |row| {
            let value = row.text().to_string();
            api_keys_cell
                .borrow_mut()
                .set_for_provider(Provider::Gemini, value.clone());
            let _ = SecretStore::save_provider_key(Provider::Gemini, &value);
            cb();
        });
    }
    group_gemini.add(&gemini_api_row);

    let gemini_api_hint = Label::builder()
        .label(tr(lang, "gemini_api_key_hint"))
        .css_classes(["dim-label", "caption"])
        .xalign(0.0)
        .wrap(true)
        .margin_top(6)
        .build();
    group_gemini.add(&gemini_api_hint);

    let gemini_model_list = StringList::new(&[GeminiModel::Gemini35Transcribe.display_name()]);
    let gemini_model_row = adw::ComboRow::builder()
        .title(tr(lang, "gemini_model_row"))
        .model(&gemini_model_list)
        .selected(0)
        .use_markup(false)
        .build();
    group_gemini.add(&gemini_model_row);

    let gemini_mode_list = StringList::new(&[
        tr(lang, "gemini_mode_smart"),
        tr(lang, "gemini_mode_verbatim"),
    ]);
    let initial_mode = config.borrow().gemini_mode;
    let gemini_mode_row = adw::ComboRow::builder()
        .title(tr(lang, "gemini_mode_row"))
        .model(&gemini_mode_list)
        .selected(match initial_mode {
            GeminiMode::Smart => 0,
            GeminiMode::Verbatim => 1,
        })
        .subtitle(match initial_mode {
            GeminiMode::Smart => tr(lang, "gemini_mode_smart_desc"),
            GeminiMode::Verbatim => tr(lang, "gemini_mode_verbatim_desc"),
        })
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        gemini_mode_row.connect_selected_notify(move |row| {
            let mode = if row.selected() == 1 {
                GeminiMode::Verbatim
            } else {
                GeminiMode::Smart
            };
            let ui_lang = {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.gemini_mode = mode;
                let _ = cfg.save();
                cfg.ui_language
            };
            row.set_subtitle(match mode {
                GeminiMode::Smart => tr(ui_lang, "gemini_mode_smart_desc"),
                GeminiMode::Verbatim => tr(ui_lang, "gemini_mode_verbatim_desc"),
            });
            cb();
        });
    }
    group_gemini.add(&gemini_mode_row);
    page_providers.add(&group_gemini);

    let group_prompt = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_prompt")))
        .build();

    let prompt_header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .margin_bottom(6)
        .build();
    prompt_header.append(
        &Label::builder()
            .label(tr(lang, "style_prompt_title"))
            .css_classes(["heading"])
            .hexpand(true)
            .xalign(0.0)
            .build(),
    );
    let reset_prompt_btn = Button::builder()
        .label(tr(lang, "reset_prompt"))
        .css_classes(["flat"])
        .valign(Align::Center)
        .build();
    prompt_header.append(&reset_prompt_btn);

    let prompt_view = TextView::builder()
        .wrap_mode(WrapMode::WordChar)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(10)
        .right_margin(10)
        .build();
    prompt_view.buffer().set_text(&config.borrow().style_prompt);

    {
        let buf = prompt_view.buffer();
        reset_prompt_btn.connect_clicked(move |_| {
            buf.set_text(DEFAULT_STYLE_PROMPT);
        });
    }
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        prompt_view.buffer().connect_changed(move |buf| {
            let text = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.style_prompt = text;
                let _ = cfg.save();
            }
            cb();
        });
    }

    let prompt_scroll = ScrolledWindow::builder()
        .min_content_height(92)
        .max_content_height(130)
        .child(&prompt_view)
        .build();
    let prompt_frame = Frame::builder().child(&prompt_scroll).build();

    let prompt_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4)
        .margin_bottom(12)
        .build();
    prompt_box.append(&prompt_header);
    prompt_box.append(&prompt_frame);
    prompt_box.append(
        &Label::builder()
            .label(tr(lang, "style_prompt_hint"))
            .css_classes(["dim-label", "caption"])
            .xalign(0.0)
            .wrap(true)
            .margin_top(4)
            .build(),
    );
    group_prompt.add(&prompt_box);

    let vocab_view = TextView::builder()
        .wrap_mode(WrapMode::WordChar)
        .top_margin(8)
        .bottom_margin(8)
        .left_margin(10)
        .right_margin(10)
        .build();
    vocab_view
        .buffer()
        .set_text(&config.borrow().custom_vocabulary);
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        vocab_view.buffer().connect_changed(move |buf| {
            let text = buf
                .text(&buf.start_iter(), &buf.end_iter(), false)
                .to_string();
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.custom_vocabulary = text;
                let _ = cfg.save();
            }
            cb();
        });
    }
    let vocab_scroll = ScrolledWindow::builder()
        .min_content_height(64)
        .max_content_height(96)
        .child(&vocab_view)
        .build();
    let vocab_frame = Frame::builder().child(&vocab_scroll).build();

    let vocab_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(4)
        .build();
    vocab_box.append(
        &Label::builder()
            .label(tr(lang, "vocab_title"))
            .css_classes(["heading"])
            .xalign(0.0)
            .margin_bottom(4)
            .build(),
    );
    vocab_box.append(&vocab_frame);
    vocab_box.append(
        &Label::builder()
            .label(tr(lang, "vocab_hint"))
            .css_classes(["dim-label", "caption"])
            .xalign(0.0)
            .wrap(true)
            .margin_top(4)
            .build(),
    );
    group_prompt.add(&vocab_box);
    page_providers.add(&group_prompt);

    // -----------------------------------------------------------------------
    // Section 2: Dictation & Smart Auto-Paste
    // -----------------------------------------------------------------------
    let page_dict = adw::PreferencesPage::builder()
        .name("dictation")
        .title(tr(lang, "page_dictation"))
        .icon_name("edit-paste-symbolic")
        .build();

    let group_audio = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_audio")))
        .build();

    let dlang_list = StringList::new(&[
        tr(lang, "lang_auto"),
        tr(lang, "lang_en"),
        tr(lang, "lang_ru"),
        tr(lang, "lang_uk"),
    ]);
    let dlang_row = adw::ComboRow::builder()
        .title(tr(lang, "dictation_lang_row"))
        .model(&dlang_list)
        .selected(match config.borrow().language {
            DictationLanguage::Auto => 0,
            DictationLanguage::En => 1,
            DictationLanguage::Ru => 2,
            DictationLanguage::Uk => 3,
        })
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        dlang_row.connect_selected_notify(move |row| {
            let chosen = match row.selected() {
                1 => DictationLanguage::En,
                2 => DictationLanguage::Ru,
                3 => DictationLanguage::Uk,
                _ => DictationLanguage::Auto,
            };
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.language = chosen;
                let _ = cfg.save();
            }
            cb();
        });
    }
    group_audio.add(&dlang_row);

    let dur_list = StringList::new(&[
        tr(lang, "dur_1m"),
        tr(lang, "dur_2m"),
        tr(lang, "dur_3m"),
        tr(lang, "dur_5m"),
        tr(lang, "dur_10m"),
    ]);
    let dur_idx = DURATIONS
        .iter()
        .position(|&d| d == config.borrow().max_recording_secs)
        .unwrap_or(2) as u32;
    let dur_row = adw::ComboRow::builder()
        .title(tr(lang, "max_duration_row"))
        .model(&dur_list)
        .selected(dur_idx)
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        dur_row.connect_selected_notify(move |row| {
            let idx = (row.selected() as usize).min(DURATIONS.len() - 1);
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.max_recording_secs = DURATIONS[idx];
                let _ = cfg.save();
            }
            cb();
        });
    }
    group_audio.add(&dur_row);
    page_dict.add(&group_audio);

    let group_paste = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_autopaste")))
        .build();

    let autopaste_row = adw::SwitchRow::builder()
        .title(tr(lang, "auto_paste_row"))
        .subtitle(tr(lang, "auto_paste_desc"))
        .active(config.borrow().auto_paste)
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let paster_cell = paster.clone();
        let cb = callbacks.on_config_changed.clone();
        autopaste_row.connect_active_notify(move |row| {
            let active = row.is_active();
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.auto_paste = active;
                let _ = cfg.save();
            }
            if !active {
                let p = paster_cell.clone();
                glib::spawn_future_local(async move {
                    p.close_session().await;
                });
            }
            cb();
        });
    }
    group_paste.add(&autopaste_row);

    let backend_list = StringList::new(&[
        tr(lang, "paste_backend_auto"),
        tr(lang, "paste_backend_portal"),
    ]);
    let initial_backend = config.borrow().paste_backend;
    let backend_row = adw::ComboRow::builder()
        .title(tr(lang, "paste_backend_row"))
        .subtitle(match initial_backend {
            PasteBackend::Auto => tr(lang, "paste_backend_checking"),
            PasteBackend::Portal => tr(lang, "paste_backend_portal_forced"),
        })
        .model(&backend_list)
        .selected(match initial_backend {
            PasteBackend::Auto => 0,
            PasteBackend::Portal => 1,
        })
        .use_markup(false)
        .build();
    if initial_backend == PasteBackend::Auto {
        let row_w = backend_row.downgrade();
        let cfg_c = config.clone();
        glib::spawn_future_local(async move {
            let ver = paste::helper_version().await;
            if let Some(row) = row_w.upgrade()
                && cfg_c.borrow().paste_backend == PasteBackend::Auto
            {
                let ui_l = cfg_c.borrow().ui_language;
                match ver {
                    Some(v) => {
                        row.set_subtitle(&format!("{} (v{v})", tr(ui_l, "paste_backend_helper_ok")))
                    }
                    None => row.set_subtitle(tr(ui_l, "paste_backend_helper_missing")),
                }
            }
        });
    }
    {
        let cfg_cell = config.clone();
        let paster_cell = paster.clone();
        let cb = callbacks.on_config_changed.clone();
        backend_row.connect_selected_notify(move |row| {
            let backend = if row.selected() == 1 {
                PasteBackend::Portal
            } else {
                PasteBackend::Auto
            };
            let ui_l = {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.paste_backend = backend;
                let _ = cfg.save();
                cfg.ui_language
            };
            if backend == PasteBackend::Portal {
                row.set_subtitle(tr(ui_l, "paste_backend_portal_forced"));
            } else {
                row.set_subtitle(tr(ui_l, "paste_backend_checking"));
                let row_w = row.downgrade();
                let cfg_c = cfg_cell.clone();
                let paster_c = paster_cell.clone();
                glib::spawn_future_local(async move {
                    let ver = paste::helper_version().await;
                    if let Some(r) = row_w.upgrade()
                        && cfg_c.borrow().paste_backend == PasteBackend::Auto
                    {
                        let l = cfg_c.borrow().ui_language;
                        match ver {
                            Some(v) => {
                                paster_c.close_session().await;
                                r.set_subtitle(&format!(
                                    "{} (v{v})",
                                    tr(l, "paste_backend_helper_ok")
                                ));
                            }
                            None => r.set_subtitle(tr(l, "paste_backend_helper_missing")),
                        }
                    }
                });
            }
            cb();
        });
    }
    group_paste.add(&backend_row);

    let shortcut_list = StringList::new(&[
        tr(lang, "paste_shortcut_auto"),
        PasteShortcut::CtrlV.display_name(),
        PasteShortcut::ShiftInsert.display_name(),
        PasteShortcut::CtrlShiftV.display_name(),
    ]);
    let paste_key_row = adw::ComboRow::builder()
        .title(tr(lang, "paste_shortcut_row"))
        .subtitle(tr(lang, "paste_shortcut_desc"))
        .model(&shortcut_list)
        .selected(match config.borrow().paste_shortcut {
            PasteShortcut::Auto => 0,
            PasteShortcut::CtrlV => 1,
            PasteShortcut::ShiftInsert => 2,
            PasteShortcut::CtrlShiftV => 3,
        })
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        paste_key_row.connect_selected_notify(move |row| {
            let shortcut = match row.selected() {
                1 => PasteShortcut::CtrlV,
                2 => PasteShortcut::ShiftInsert,
                3 => PasteShortcut::CtrlShiftV,
                _ => PasteShortcut::Auto,
            };
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.paste_shortcut = shortcut;
                let _ = cfg.save();
            }
            cb();
        });
    }
    group_paste.add(&paste_key_row);

    let has_token = !config.borrow().portal_restore_token.trim().is_empty();
    let portal_row = adw::ActionRow::builder()
        .title(tr(lang, "portal_auth_row"))
        .subtitle(if has_token {
            tr(lang, "portal_auth_saved")
        } else {
            tr(lang, "portal_auth_needed")
        })
        .use_markup(false)
        .build();
    let auth_btn = Button::builder()
        .label(tr(lang, "portal_auth_btn"))
        .valign(Align::Center)
        .build();
    {
        let cfg_cell = config.clone();
        let paster_cell = paster.clone();
        let portal_row_w = portal_row.downgrade();
        auth_btn.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            let cfg_c = cfg_cell.clone();
            let paster_c = paster_cell.clone();
            let row_w = portal_row_w.clone();
            let btn_w = btn.downgrade();

            glib::spawn_future_local(async move {
                let res = paster_c.reauthorize().await;

                if let Some(b) = btn_w.upgrade() {
                    b.set_sensitive(true);
                }
                let ui_l = cfg_c.borrow().ui_language;
                if let Some(row) = row_w.upgrade() {
                    match res {
                        Ok(Some(new_token)) if !new_token.is_empty() => {
                            let mut cfg = cfg_c.borrow_mut();
                            cfg.portal_restore_token = new_token;
                            let _ = cfg.save();
                            row.set_subtitle(tr(ui_l, "portal_auth_saved"));
                        }
                        Ok(_) => {
                            row.set_subtitle(tr(ui_l, "portal_auth_saved"));
                        }
                        Err(err) => {
                            row.set_subtitle(&err);
                        }
                    }
                }
            });
        });
    }
    portal_row.add_suffix(&auth_btn);
    group_paste.add(&portal_row);
    page_dict.add(&group_paste);

    // -----------------------------------------------------------------------
    // Section 3: Shortcuts
    // -----------------------------------------------------------------------
    let page_shortcuts = adw::PreferencesPage::builder()
        .name("shortcuts")
        .title(tr(lang, "page_shortcuts"))
        .icon_name("preferences-desktop-keyboard-shortcuts-symbolic")
        .build();

    let group_hotkey = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_hotkey")))
        .build();

    let presets = preset_shortcuts();
    let custom_idx = presets.len();
    let disabled_idx = presets.len() + 1;

    let current_binding = config.borrow().hotkey_binding.clone();
    let mut combo_labels: Vec<String> = presets
        .iter()
        .map(|&(_, label)| label.to_string())
        .collect();
    combo_labels.push(tr(lang, "hotkey_custom_opt").to_string());
    combo_labels.push(tr(lang, "hotkey_status_off").to_string());

    let initial_idx = if current_binding.trim().is_empty() {
        disabled_idx
    } else if let Some(pos) = presets
        .iter()
        .position(|&(raw, _)| raw.eq_ignore_ascii_case(current_binding.trim()))
    {
        pos
    } else {
        custom_idx
    };

    let combo_refs: Vec<&str> = combo_labels.iter().map(String::as_str).collect();
    let preset_model = StringList::new(&combo_refs);

    let hotkey_status_label = Label::builder()
        .label(shortcut_status_text(lang, &current_binding))
        .css_classes(["dim-label", "caption"])
        .xalign(0.0)
        .wrap(true)
        .margin_top(6)
        .build();

    let hotkey_row = adw::ComboRow::builder()
        .title(tr(lang, "hotkey_preset_row"))
        .model(&preset_model)
        .selected(initial_idx as u32)
        .use_markup(false)
        .build();

    let custom_row = adw::ActionRow::builder()
        .title(format_binding_display(&current_binding))
        .subtitle(tr(lang, "hotkey_custom_active"))
        .use_markup(false)
        .visible(initial_idx == custom_idx)
        .build();
    let change_btn = Button::builder()
        .label(tr(lang, "hotkey_change_btn"))
        .valign(Align::Center)
        .build();
    let clear_btn = Button::builder()
        .icon_name("edit-clear-symbolic")
        .tooltip_text(tr(lang, "hotkey_clear_tip"))
        .css_classes(["flat", "circular"])
        .valign(Align::Center)
        .build();
    custom_row.add_suffix(&change_btn);
    custom_row.add_suffix(&clear_btn);

    let updating_combo = Rc::new(Cell::new(false));
    let last_non_custom_idx = Rc::new(Cell::new(if initial_idx == custom_idx {
        disabled_idx
    } else {
        initial_idx
    }));

    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        let status_lbl = hotkey_status_label.clone();
        let custom_row_w = custom_row.downgrade();
        let settings_win_w = window.downgrade();
        let guard = updating_combo.clone();
        let prev_idx = last_non_custom_idx.clone();

        hotkey_row.connect_selected_notify(move |row| {
            if guard.get() {
                return;
            }
            let idx = row.selected() as usize;
            if idx < custom_idx {
                prev_idx.set(idx);
                if let Some(cr) = custom_row_w.upgrade() {
                    cr.set_visible(false);
                }
                apply_new_shortcut(&cfg_cell, presets[idx].0, &status_lbl);
                cb();
            } else if idx == disabled_idx {
                prev_idx.set(disabled_idx);
                if let Some(cr) = custom_row_w.upgrade() {
                    cr.set_visible(false);
                }
                apply_new_shortcut(&cfg_cell, "", &status_lbl);
                cb();
            } else if idx == custom_idx {
                let Some(win) = settings_win_w.upgrade() else {
                    return;
                };
                let ui_l = cfg_cell.borrow().ui_language;
                let cfg_c = cfg_cell.clone();
                let cb_c = cb.clone();
                let status_c = status_lbl.clone();
                let cr_w = custom_row_w.clone();
                let hr_w = row.downgrade();
                let g_c = guard.clone();
                let prev_c = prev_idx.clone();

                show_shortcut_capture_dialog(&win, ui_l, move |maybe_accel| match maybe_accel {
                    Some(accel) => {
                        if let Some(p_idx) = presets
                            .iter()
                            .position(|&(raw, _)| raw.eq_ignore_ascii_case(&accel))
                        {
                            prev_c.set(p_idx);
                            if let Some(hr) = hr_w.upgrade() {
                                g_c.set(true);
                                hr.set_selected(p_idx as u32);
                                g_c.set(false);
                            }
                            if let Some(cr) = cr_w.upgrade() {
                                cr.set_visible(false);
                            }
                        } else if let Some(cr) = cr_w.upgrade() {
                            cr.set_title(&format_binding_display(&accel));
                            cr.set_visible(true);
                        }
                        apply_new_shortcut(&cfg_c, &accel, &status_c);
                        cb_c();
                    }
                    None => {
                        let current = cfg_c.borrow().hotkey_binding.trim().to_string();
                        if (current.is_empty() || is_preset_binding(&current))
                            && let Some(hr) = hr_w.upgrade()
                        {
                            g_c.set(true);
                            hr.set_selected(prev_c.get() as u32);
                            g_c.set(false);
                        }
                    }
                });
            }
        });
    }

    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        let status_lbl = hotkey_status_label.clone();
        let custom_row_w = custom_row.downgrade();
        let hotkey_row_w = hotkey_row.downgrade();
        let settings_win_w = window.downgrade();
        let guard = updating_combo.clone();
        let prev_idx = last_non_custom_idx.clone();

        change_btn.connect_clicked(move |_| {
            let Some(win) = settings_win_w.upgrade() else {
                return;
            };
            let ui_l = cfg_cell.borrow().ui_language;
            let cfg_c = cfg_cell.clone();
            let cb_c = cb.clone();
            let status_c = status_lbl.clone();
            let cr_w = custom_row_w.clone();
            let hr_w = hotkey_row_w.clone();
            let g_c = guard.clone();
            let prev_c = prev_idx.clone();

            show_shortcut_capture_dialog(&win, ui_l, move |maybe_accel| {
                let Some(accel) = maybe_accel else {
                    return;
                };
                if let Some(p_idx) = presets
                    .iter()
                    .position(|&(raw, _)| raw.eq_ignore_ascii_case(&accel))
                {
                    prev_c.set(p_idx);
                    if let Some(hr) = hr_w.upgrade() {
                        g_c.set(true);
                        hr.set_selected(p_idx as u32);
                        g_c.set(false);
                    }
                    if let Some(cr) = cr_w.upgrade() {
                        cr.set_visible(false);
                    }
                } else if let Some(cr) = cr_w.upgrade() {
                    cr.set_title(&format_binding_display(&accel));
                    cr.set_visible(true);
                }
                apply_new_shortcut(&cfg_c, &accel, &status_c);
                cb_c();
            });
        });
    }

    {
        let hr_w = hotkey_row.downgrade();
        clear_btn.connect_clicked(move |_| {
            if let Some(hr) = hr_w.upgrade() {
                hr.set_selected(disabled_idx as u32);
            }
        });
    }

    group_hotkey.add(&hotkey_row);
    group_hotkey.add(&custom_row);
    group_hotkey.add(&hotkey_status_label);

    let popup_row = adw::SwitchRow::builder()
        .title(tr(lang, "hotkey_popup_row"))
        .subtitle(tr(lang, "hotkey_popup_desc"))
        .active(config.borrow().show_popup_on_hotkey)
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let cb = callbacks.on_config_changed.clone();
        popup_row.connect_active_notify(move |row| {
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.show_popup_on_hotkey = row.is_active();
                let _ = cfg.save();
            }
            cb();
        });
    }
    group_hotkey.add(&popup_row);
    page_shortcuts.add(&group_hotkey);

    // -----------------------------------------------------------------------
    // Section 4: Appearance & Startup
    // -----------------------------------------------------------------------
    let page_ui = adw::PreferencesPage::builder()
        .name("appearance")
        .title(tr(lang, "page_appearance"))
        .icon_name("applications-graphics-symbolic")
        .build();

    let group_ui = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_ui")))
        .build();

    let ui_lang_list = StringList::new(&[
        tr(lang, "ui_lang_system"),
        "English",
        "Русский",
        "Українська",
    ]);
    let ui_lang_row = adw::ComboRow::builder()
        .title(tr(lang, "ui_lang_row"))
        .model(&ui_lang_list)
        .selected(match config.borrow().ui_language {
            UiLanguage::System => 0,
            UiLanguage::En => 1,
            UiLanguage::Ru => 2,
            UiLanguage::Uk => 3,
        })
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let api_cell = api_keys.clone();
        let paster_cell = paster.clone();
        let cbs = callbacks.clone();
        let parent_w = parent.downgrade();
        let win_w = window.downgrade();
        ui_lang_row.connect_selected_notify(move |row| {
            let chosen = match row.selected() {
                1 => UiLanguage::En,
                2 => UiLanguage::Ru,
                3 => UiLanguage::Uk,
                _ => UiLanguage::System,
            };
            let changed = {
                let mut cfg = cfg_cell.borrow_mut();
                if cfg.ui_language == chosen {
                    false
                } else {
                    cfg.ui_language = chosen;
                    let _ = cfg.save();
                    true
                }
            };
            if !changed {
                return;
            }
            (cbs.on_config_changed)();

            if let Some(old_win) = win_w.upgrade() {
                old_win.close();
            }
            let parent_reopen = parent_w.clone();
            let cfg_r = cfg_cell.clone();
            let api_r = api_cell.clone();
            let paster_r = paster_cell.clone();
            let cbs_r = cbs.clone();
            glib::idle_add_local_once(move || {
                if let Some(p) = parent_reopen.upgrade() {
                    show_settings_window_at(&p, cfg_r, api_r, paster_r, cbs_r, Some("appearance"));
                }
            });
        });
    }
    group_ui.add(&ui_lang_row);

    let theme_list = StringList::new(&[
        tr(lang, "theme_system"),
        tr(lang, "theme_dark"),
        tr(lang, "theme_light"),
    ]);
    let theme_row = adw::ComboRow::builder()
        .title(tr(lang, "theme_row"))
        .model(&theme_list)
        .selected(match config.borrow().theme {
            ThemePreference::System => 0,
            ThemePreference::Dark => 1,
            ThemePreference::Light => 2,
        })
        .use_markup(false)
        .build();
    {
        let cfg_cell = config.clone();
        let apply_theme = callbacks.on_apply_theme.clone();
        let cb = callbacks.on_config_changed.clone();
        theme_row.connect_selected_notify(move |row| {
            let chosen = match row.selected() {
                1 => ThemePreference::Dark,
                2 => ThemePreference::Light,
                _ => ThemePreference::System,
            };
            {
                let mut cfg = cfg_cell.borrow_mut();
                cfg.theme = chosen;
                let _ = cfg.save();
            }
            apply_theme(chosen);
            cb();
        });
    }
    group_ui.add(&theme_row);
    page_ui.add(&group_ui);

    let group_autostart = adw::PreferencesGroup::builder()
        .title(glib::markup_escape_text(tr(lang, "group_autostart")))
        .build();
    let autostart_row = adw::SwitchRow::builder()
        .title(tr(lang, "autostart_row"))
        .subtitle(tr(lang, "autostart_desc"))
        .active(Config::autostart_desktop_path().exists())
        .use_markup(false)
        .build();
    autostart_row.connect_active_notify(|row| {
        let _ = set_autostart_enabled(row.is_active());
    });
    group_autostart.add(&autostart_row);
    page_ui.add(&group_autostart);

    // -----------------------------------------------------------------------
    // Two-Pane NavigationSplitView (GnomeClipNotes style)
    // -----------------------------------------------------------------------
    let sections = [page_providers, page_dict, page_shortcuts, page_ui];
    let pages = Stack::builder()
        .hhomogeneous(false)
        .vhomogeneous(false)
        .transition_type(StackTransitionType::Crossfade)
        .transition_duration(120)
        .hexpand(true)
        .vexpand(true)
        .build();

    let sidebar_toolbar = adw::ToolbarView::new();
    sidebar_toolbar.add_top_bar(&adw::HeaderBar::new());
    let sidebar = ListBox::new();
    sidebar.add_css_class("navigation-sidebar");
    let sidebar_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::Never)
        .child(&sidebar)
        .build();
    sidebar_toolbar.set_content(Some(&sidebar_scroll));
    let sidebar_page = adw::NavigationPage::new(&sidebar_toolbar, tr(lang, "settings_title"));

    let content_toolbar = adw::ToolbarView::new();
    content_toolbar.add_top_bar(&adw::HeaderBar::new());
    let clamp = adw::Clamp::builder()
        .maximum_size(640)
        .tightening_threshold(460)
        .child(&pages)
        .build();
    content_toolbar.set_content(Some(&clamp));
    let content_page = adw::NavigationPage::new(&content_toolbar, tr(lang, "page_groq"));

    let split = adw::NavigationSplitView::builder()
        .sidebar(&sidebar_page)
        .content(&content_page)
        .min_sidebar_width(205.0)
        .max_sidebar_width(250.0)
        .sidebar_width_fraction(0.27)
        .build();

    for section in &sections {
        let name = section.name().unwrap_or_default();
        pages.add_named(section, Some(&name));

        let row = ListBoxRow::new();
        row.set_widget_name(&format!("settings-section-{name}"));
        let line = GtkBox::builder()
            .orientation(Orientation::Horizontal)
            .spacing(12)
            .margin_top(8)
            .margin_bottom(8)
            .margin_start(8)
            .margin_end(8)
            .build();
        line.append(&Image::from_icon_name(
            section
                .icon_name()
                .as_deref()
                .unwrap_or("preferences-system-symbolic"),
        ));
        let label = Label::builder().label(section.title()).xalign(0.0).build();
        line.append(&label);
        row.set_child(Some(&line));
        sidebar.append(&row);
    }

    {
        let weak_pages = pages.downgrade();
        let weak_content = content_page.downgrade();
        let weak_split = split.downgrade();
        let sections_vec = sections.to_vec();
        sidebar.connect_row_activated(move |_, row| {
            if let (Some(pages), Some(content), Some(split)) = (
                weak_pages.upgrade(),
                weak_content.upgrade(),
                weak_split.upgrade(),
            ) {
                let idx = row.index() as usize;
                if let Some(section) = sections_vec.get(idx) {
                    pages.set_visible_child(section);
                    content.set_title(&section.title());
                    split.set_show_content(true);
                }
            }
        });
    }

    {
        let weak_sidebar = sidebar.downgrade();
        let weak_content = content_page.downgrade();
        pages.connect_visible_child_notify(move |pages| {
            if let Some(section) = pages.visible_child().and_downcast::<adw::PreferencesPage>() {
                if let Some(content) = weak_content.upgrade() {
                    content.set_title(&section.title());
                }
                if let Some(sidebar) = weak_sidebar.upgrade() {
                    let target = format!("settings-section-{}", section.name().unwrap_or_default());
                    let mut child = sidebar.first_child();
                    while let Some(row) = child {
                        if row.widget_name() == target {
                            sidebar.select_row(row.downcast_ref::<ListBoxRow>());
                            break;
                        }
                        child = row.next_sibling();
                    }
                }
            }
        });
    }

    let start_name = initial_section.unwrap_or("providers");
    pages.set_visible_child_name(start_name);
    if let Some(section) = pages.visible_child().and_downcast::<adw::PreferencesPage>() {
        content_page.set_title(&section.title());
    }
    pages.notify("visible-child");
    split.set_show_content(true);

    if let Ok(cond) = adw::BreakpointCondition::parse("max-width: 640sp") {
        let breakpoint = adw::Breakpoint::new(cond);
        breakpoint.add_setter(&split, "collapsed", Some(&true.to_value()));
        window.add_breakpoint(breakpoint);
    }

    let key_ctrl = EventControllerKey::new();
    let win_esc = window.downgrade();
    key_ctrl.connect_key_pressed(move |_, keyval, _, _| {
        if keyval == gdk::Key::Escape {
            if let Some(w) = win_esc.upgrade() {
                w.close();
            }
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    window.add_controller(key_ctrl);

    window.connect_close_request(|_| {
        SETTINGS_WINDOW.with(|slot| {
            *slot.borrow_mut() = None;
        });
        glib::Propagation::Proceed
    });

    window.set_content(Some(&split));
    window.present();
}

fn shortcut_status_text(lang: UiLanguage, binding: &str) -> &'static str {
    if binding.trim().is_empty() {
        tr(lang, "hotkey_status_off")
    } else {
        tr(lang, "hotkey_status_ok")
    }
}

fn apply_new_shortcut(cfg_cell: &Rc<RefCell<Config>>, binding: &str, status_lbl: &Label) {
    let ui_lang = {
        let mut cfg = cfg_cell.borrow_mut();
        cfg.hotkey_binding = binding.to_string();
        let _ = cfg.save();
        cfg.ui_language
    };

    let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("gnome-asr"));
    match sync_gnome_shortcut(binding, &exe) {
        Ok(ShortcutSyncState::Registered) => {
            status_lbl.set_label(tr(ui_lang, "hotkey_status_ok"));
        }
        Ok(ShortcutSyncState::RegisteredWithConflict) => {
            status_lbl.set_label(tr(ui_lang, "hotkey_status_conflict"));
        }
        Ok(ShortcutSyncState::Disabled) => {
            status_lbl.set_label(tr(ui_lang, "hotkey_status_off"));
        }
        Ok(ShortcutSyncState::UnsupportedDesktop) => {
            status_lbl.set_label("GNOME media-keys GSettings schema not found");
        }
        Err(err) => status_lbl.set_label(&err),
    }
}

fn show_shortcut_capture_dialog<F>(parent: &adw::Window, lang: UiLanguage, on_result: F)
where
    F: Fn(Option<String>) + 'static,
{
    let dialog = adw::Dialog::builder()
        .title(tr(lang, "hotkey_record_title"))
        .content_width(360)
        .build();

    let box_root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .build();

    box_root.append(
        &Label::builder()
            .label(tr(lang, "hotkey_record_title"))
            .css_classes(["title-3"])
            .build(),
    );
    box_root.append(
        &Label::builder()
            .label(tr(lang, "hotkey_record_hint"))
            .css_classes(["dim-label"])
            .wrap(true)
            .justify(gtk::Justification::Center)
            .build(),
    );

    let result_cb: Rc<dyn Fn(Option<String>)> = Rc::new(on_result);
    let captured = Rc::new(Cell::new(false));

    let key_ctrl = EventControllerKey::new();
    key_ctrl.set_propagation_phase(PropagationPhase::Capture);
    let dlg_w = dialog.downgrade();
    let cb_press = result_cb.clone();
    let cap_press = captured.clone();
    key_ctrl.connect_key_pressed(move |ctrl, keyval, keycode, mods| {
        if keyval == gdk::Key::Escape {
            if let Some(d) = dlg_w.upgrade() {
                d.close();
            }
            return glib::Propagation::Stop;
        }

        let display = ctrl.widget().map(|w| w.display());
        if let Some(accel) = normalize_captured_shortcut(display.as_ref(), keyval, keycode, mods) {
            cap_press.set(true);
            cb_press(Some(accel));
            if let Some(d) = dlg_w.upgrade() {
                d.close();
            }
            return glib::Propagation::Stop;
        }

        glib::Propagation::Proceed
    });

    let cb_closed = result_cb;
    let cap_closed = captured;
    dialog.connect_closed(move |_| {
        if !cap_closed.get() {
            cb_closed(None);
        }
    });

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::builder().show_title(false).build());
    toolbar.set_content(Some(&box_root));
    dialog.set_child(Some(&toolbar));
    dialog.add_controller(key_ctrl);
    dialog.present(Some(parent));
}

fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
    let path = Config::autostart_desktop_path();
    if !enabled {
        if path.exists() {
            fs::remove_file(&path).map_err(|e| format!("Failed to remove autostart: {e}"))?;
        }
        return Ok(());
    }

    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create autostart dir: {e}"))?;
    }
    let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("gnome-asr"));
    let exec_line = format!("{} --background", crate::shortcuts::shell_quote_exe(&exe));
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=GnomeASR\nExec={exec_line}\nIcon={APP_ID}\nTerminal=false\nX-GNOME-Autostart-enabled=true\n"
    );
    fs::write(&path, content).map_err(|e| format!("Failed to write autostart: {e}"))
}
