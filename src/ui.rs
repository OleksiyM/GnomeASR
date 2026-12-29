use crate::about;
use crate::audio::{self, AudioCapture, MIN_VALID_SAMPLES};
use crate::config::{
    APP_ID, ApiKeys, Config, LocalUnloadMode, PasteBackend, Provider, ThemePreference,
    TranscriptionTarget,
};
use crate::editor::{VoiceEditorCallbacks, VoiceEditorController};
use crate::gemini::{self, GeminiTranscriptionRequest};
use crate::groq::{self, TranscriptionRequest};
use crate::i18n::tr;
use crate::local::{self, ModelUpdateSummary};
use crate::paste::{self, PortalPaster};
use crate::settings::{self, SettingsCallbacks};
use crate::shortcuts::{self, format_binding_display};
use crate::tray::{TrayCallbacks, TrayHandle, TrayIconState};
use adw::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, CssProvider, DrawingArea, EventControllerKey, FileDialog, Image,
    Justification, Label, MenuButton, Orientation, Overlay, Popover, ScrolledWindow, Separator,
    Spinner, Switch, TextView, WrapMode, gdk, gio, glib, pango,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

thread_local! {
    static APP_CSS_LOADED: OnceCell<()> = const { OnceCell::new() };
}

fn ensure_app_css() {
    APP_CSS_LOADED.with(|cell| {
        cell.get_or_init(|| {
            let Some(display) = gdk::Display::default() else {
                return;
            };
            let provider = CssProvider::new();
            provider.load_from_string(
                "
                .asr-header-brand {
                    font-weight: 800;
                    font-size: 1.05em;
                    letter-spacing: -0.01em;
                }
                .asr-mic-btn {
                    min-width: 72px;
                    min-height: 72px;
                    -gtk-icon-size: 28px;
                    border-radius: 999px;
                    background-image: linear-gradient(135deg, #ec4899, #8b5cf6 52%, #3b82f6);
                    color: #ffffff;
                    box-shadow: 0 8px 22px alpha(#8b5cf6, 0.35);
                }
                .asr-mic-btn:hover {
                    box-shadow: 0 10px 26px alpha(#ec4899, 0.45);
                }
                .asr-voice-edit-btn {
                    background-image: linear-gradient(135deg, #ec4899, #8b5cf6 52%, #3b82f6);
                    color: #ffffff;
                    font-weight: 700;
                    box-shadow: 0 4px 14px alpha(#8b5cf6, 0.30);
                }
                .asr-voice-edit-btn:hover {
                    box-shadow: 0 6px 18px alpha(#ec4899, 0.42);
                }
                .asr-voice-edit-btn:disabled {
                    opacity: 0.45;
                    box-shadow: none;
                }
                .asr-stop-btn {
                    min-width: 54px;
                    min-height: 54px;
                    -gtk-icon-size: 22px;
                    border-radius: 999px;
                    background-image: linear-gradient(135deg, #ec4899, #f43f5e);
                    color: #ffffff;
                }
                .asr-stop-btn-warn {
                    min-width: 54px;
                    min-height: 54px;
                    -gtk-icon-size: 22px;
                    border-radius: 999px;
                    background-image: linear-gradient(135deg, #f97316, #ea580c);
                    color: #ffffff;
                }
                .asr-timer {
                    font-family: monospace;
                    font-size: 1.25em;
                    font-weight: 700;
                }
                .asr-timer-warn {
                    color: #f97316;
                }
                .asr-transcript-card {
                    border-radius: 12px;
                    background-color: alpha(currentColor, 0.06);
                    border: 1px solid alpha(currentColor, 0.10);
                }
                .asr-transcript-card undershoot.top,
                .asr-transcript-card undershoot.bottom {
                    background-image: none;
                }
                /* Keep RGB channels tied to currentColor at 0 alpha so GTK4 detects a
                   background-color change on theme switches while unmapped and refreshes
                   GtkTextLayout's default text color (literal `transparent` leaves it stale). */
                .asr-transcript-view {
                    background-color: alpha(currentColor, 0.0);
                }
                .asr-transcript-view text {
                    background-color: transparent;
                }
                .asr-status-pill {
                    padding: 3px 10px;
                    border-radius: 999px;
                    background-color: alpha(currentColor, 0.14);
                    font-weight: 700;
                    font-size: 0.85em;
                }
                .asr-hotkey-pill {
                    padding: 2px 8px;
                    border-radius: 999px;
                    background-color: alpha(currentColor, 0.08);
                    font-size: 0.8em;
                    font-weight: 600;
                }
                .asr-dot-ok {
                    color: #22c55e;
                }
                .asr-dot-warn {
                    color: #f43f5e;
                }
                .asr-badge-dot {
                    min-width: 8px;
                    min-height: 8px;
                    border-radius: 999px;
                    background-color: #f97316;
                    border: 1.5px solid @window_bg_color;
                }
                .asr-update-pill {
                    padding: 2px 8px;
                    border-radius: 999px;
                    background-color: alpha(#f97316, 0.16);
                    color: #f97316;
                    font-size: 0.78em;
                    font-weight: 700;
                }
                ",
            );
            gtk::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        });
    });
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetryContext {
    target: TranscriptionTarget,
    is_rerun: bool,
}

fn resolve_retry_request(
    failed: Option<RetryContext>,
    fallback_target: TranscriptionTarget,
) -> RetryContext {
    failed.unwrap_or(RetryContext {
        target: fallback_target,
        is_rerun: false,
    })
}

fn override_retry_target(
    failed: Option<RetryContext>,
    new_target: TranscriptionTarget,
) -> Option<RetryContext> {
    failed.map(|ctx| RetryContext {
        target: new_target,
        ..ctx
    })
}

#[derive(Clone, PartialEq)]
enum UiStatus {
    Idle,
    Recording,
    Uploading,
    Transcribing,
    Success {
        text: String,
        pasted: bool,
        edited: bool,
        target: Option<TranscriptionTarget>,
    },
    Failure {
        message: String,
        retry: Option<RetryContext>,
    },
}

struct Widgets {
    window: adw::ApplicationWindow,
    title_lbl: Label,
    about_btn: Button,
    settings_btn: Button,
    settings_badge_dot: GtkBox,

    backdrop_area: DrawingArea,
    idle_box: GtkBox,
    idle_hint_lbl: Label,
    mic_btn: Button,

    rec_box: GtkBox,
    wave_area: DrawingArea,
    timer_lbl: Label,
    warn_lbl: Label,
    stop_btn: Button,

    loading_box: GtkBox,
    loading_spinner: Spinner,
    loading_lbl: Label,
    loading_model_lbl: Label,

    success_box: GtkBox,
    success_badge_lbl: Label,
    success_text_view: TextView,
    copy_again_btn: Button,
    open_editor_btn: Button,
    retranscribe_btn: MenuButton,
    retranscribe_lbl: Label,
    retranscribe_popover: Popover,
    done_btn: Button,

    failure_box: GtkBox,
    failure_lbl: Label,
    failure_model_lbl: Label,
    retry_btn: Button,
    save_wav_btn: Button,
    discard_btn: Button,

    autopaste_switch: Switch,
    autopaste_lbl: Label,
    hotkey_pill_lbl: Label,
    api_status_btn: Button,
    api_dot_lbl: Label,
    api_label: Label,
    model_menu_btn: MenuButton,
    model_dot_lbl: Label,
    model_label: Label,
    model_popover: Popover,
}

pub struct AppController {
    app: adw::Application,
    config: Rc<RefCell<Config>>,
    api_keys: Rc<RefCell<ApiKeys>>,
    paster: Rc<PortalPaster>,
    model_updates: Rc<RefCell<ModelUpdateSummary>>,
    tray: RefCell<Option<Rc<TrayHandle>>>,
    editor: RefCell<Option<Rc<VoiceEditorController>>>,
    widgets: Widgets,

    status: RefCell<UiStatus>,
    capture: RefCell<Option<AudioCapture>>,
    last_wav: RefCell<Option<Rc<Vec<u8>>>>,
    started_at: Cell<Option<Instant>>,
    active_request_target: Cell<Option<TranscriptionTarget>>,

    anim_phase: Cell<f64>,
    audio_level: Cell<f32>,
    rec_timer_id: RefCell<Option<glib::SourceId>>,
    idle_reset_id: RefCell<Option<glib::SourceId>>,
    unload_timer_id: RefCell<Option<glib::SourceId>>,
    syncing_switch: Cell<bool>,
    syncing_success_text: Cell<bool>,
}

impl AppController {
    pub fn build(app: &adw::Application, start_hidden: bool) -> Rc<Self> {
        ensure_app_css();

        let config = Config::load();
        apply_theme(config.theme);
        let api_keys = ApiKeys::load();

        let exe = std::env::current_exe().unwrap_or_else(|_| std::path::PathBuf::from("gnome-asr"));
        if !config.hotkey_binding.trim().is_empty() {
            let _ = shortcuts::sync_gnome_shortcut(&config.hotkey_binding, &exe);
        }

        let widgets = build_window(app, &config);
        let model_updates = Rc::new(RefCell::new(
            local::recompute_updates_against_active_manifest(),
        ));
        let ctrl = Rc::new(Self {
            app: app.clone(),
            config: Rc::new(RefCell::new(config)),
            api_keys: Rc::new(RefCell::new(api_keys)),
            paster: Rc::new(PortalPaster::new()),
            model_updates,
            tray: RefCell::new(None),
            editor: RefCell::new(None),
            widgets,
            status: RefCell::new(UiStatus::Idle),
            capture: RefCell::new(None),
            last_wav: RefCell::new(None),
            started_at: Cell::new(None),
            active_request_target: Cell::new(None),
            anim_phase: Cell::new(0.0),
            audio_level: Cell::new(0.0),
            rec_timer_id: RefCell::new(None),
            idle_reset_id: RefCell::new(None),
            unload_timer_id: RefCell::new(None),
            syncing_switch: Cell::new(false),
            syncing_success_text: Cell::new(false),
        });

        ctrl.wire_signals();
        if !start_hidden {
            ctrl.widgets.window.present();
        }
        ctrl.init_tray(!start_hidden);
        ctrl.refresh_ui();
        ctrl.maybe_check_model_updates_on_startup();
        ctrl
    }

    fn maybe_check_model_updates_on_startup(self: &Rc<Self>) {
        let should_check = {
            let cfg = self.config.borrow();
            if !cfg.local_check_model_updates || !local::is_local_ready() {
                false
            } else {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                now.saturating_sub(cfg.local_last_update_check_ts)
                    >= local::UPDATE_CHECK_INTERVAL_SECS
            }
        };
        if !should_check {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::spawn_future_local(async move {
            let res = gio::spawn_blocking(local::check_model_updates).await;
            let Some(ctrl) = weak.upgrade() else {
                return;
            };
            if let Ok(Ok(summary)) = res {
                *ctrl.model_updates.borrow_mut() = summary;
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                {
                    let mut cfg = ctrl.config.borrow_mut();
                    cfg.local_last_update_check_ts = now;
                    let _ = cfg.save();
                }
                ctrl.refresh_ui();
            }
        });
    }

    fn schedule_local_unload(self: &Rc<Self>, generation: u64) {
        if let Some(id) = self.unload_timer_id.borrow_mut().take() {
            id.remove();
        }
        let mode = self.config.borrow().local_unload_mode;
        match mode {
            LocalUnloadMode::Immediately => {
                local::unload_if_generation(generation);
            }
            LocalUnloadMode::Never => {}
            LocalUnloadMode::After1Min
            | LocalUnloadMode::After5Min
            | LocalUnloadMode::After15Min => {
                if let Some(dur) = mode.as_duration() {
                    let weak = Rc::downgrade(self);
                    let id = glib::timeout_add_local_once(dur, move || {
                        if let Some(ctrl) = weak.upgrade() {
                            ctrl.unload_timer_id.borrow_mut().take();
                        }
                        local::unload_if_generation(generation);
                    });
                    *self.unload_timer_id.borrow_mut() = Some(id);
                }
            }
        }
    }

    fn init_tray(self: &Rc<Self>, visible: bool) {
        let ui_lang = self.config.borrow().ui_language;
        let callbacks = TrayCallbacks {
            on_toggle_window: {
                let c = Rc::downgrade(self);
                Rc::new(move || {
                    if let Some(ctrl) = c.upgrade() {
                        ctrl.toggle_window();
                    }
                })
            },
            on_toggle_recording: {
                let c = Rc::downgrade(self);
                Rc::new(move || {
                    if let Some(ctrl) = c.upgrade() {
                        ctrl.toggle_recording(false);
                    }
                })
            },
            on_open_editor: {
                let c = Rc::downgrade(self);
                Rc::new(move || {
                    if let Some(ctrl) = c.upgrade() {
                        ctrl.open_voice_editor(None);
                    }
                })
            },
            on_open_settings: {
                let c = Rc::downgrade(self);
                Rc::new(move || {
                    if let Some(ctrl) = c.upgrade() {
                        ctrl.open_settings();
                    }
                })
            },
            on_open_about: {
                let c = Rc::downgrade(self);
                Rc::new(move || {
                    if let Some(ctrl) = c.upgrade() {
                        ctrl.open_about();
                    }
                })
            },
            on_quit: {
                let c = Rc::downgrade(self);
                Rc::new(move || {
                    if let Some(ctrl) = c.upgrade() {
                        ctrl.quit_app();
                    }
                })
            },
        };

        if let Ok(handle) = TrayHandle::start(visible, ui_lang, callbacks) {
            *self.tray.borrow_mut() = Some(handle);
        }
    }

    fn wire_signals(self: &Rc<Self>) {
        // Backdrop paint (static in Idle, neon-accented when active)
        {
            let weak = Rc::downgrade(self);
            self.widgets
                .backdrop_area
                .set_draw_func(move |_area, cr, width, height| {
                    let Some(ctrl) = weak.upgrade() else {
                        return;
                    };
                    let w = width as f64;
                    let h = height as f64;
                    let phase = ctrl.anim_phase.get();
                    let is_warn = ctrl.is_warning_window();
                    let is_rec = matches!(*ctrl.status.borrow(), UiStatus::Recording);

                    let paint_blob = |cx: f64, cy: f64, r: f64, rgba: (f64, f64, f64, f64)| {
                        let pat = cairo::RadialGradient::new(cx, cy, 0.0, cx, cy, r);
                        pat.add_color_stop_rgba(0.0, rgba.0, rgba.1, rgba.2, rgba.3);
                        pat.add_color_stop_rgba(1.0, rgba.0, rgba.1, rgba.2, 0.0);
                        let _ = cr.set_source(&pat);
                        cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
                        let _ = cr.fill();
                    };

                    if is_warn {
                        paint_blob(
                            w * (0.3 + 0.08 * phase.sin()),
                            h * 0.28,
                            w * 0.55,
                            (0.98, 0.45, 0.09, 0.16),
                        );
                        paint_blob(
                            w * (0.72 - 0.06 * phase.cos()),
                            h * 0.78,
                            w * 0.48,
                            (0.93, 0.27, 0.27, 0.12),
                        );
                    } else if is_rec {
                        paint_blob(
                            w * (0.28 + 0.08 * phase.sin()),
                            h * 0.25,
                            w * 0.52,
                            (0.93, 0.28, 0.60, 0.16),
                        );
                        paint_blob(
                            w * (0.72 - 0.08 * phase.cos()),
                            h * 0.78,
                            w * 0.50,
                            (0.55, 0.27, 0.96, 0.14),
                        );
                    } else {
                        paint_blob(w * 0.25, h * 0.22, w * 0.48, (0.55, 0.27, 0.96, 0.10));
                        paint_blob(w * 0.78, h * 0.80, w * 0.45, (0.23, 0.51, 0.96, 0.09));
                    }
                });
        }

        // 9-bar Neon Wave visualizer
        {
            let weak = Rc::downgrade(self);
            self.widgets
                .wave_area
                .set_draw_func(move |_area, cr, width, height| {
                    let Some(ctrl) = weak.upgrade() else {
                        return;
                    };
                    let w = width as f64;
                    let h = height as f64;
                    let level = f64::from(ctrl.audio_level.get());
                    let phase = ctrl.anim_phase.get();
                    let is_warn = ctrl.is_warning_window();

                    let weights = [0.28, 0.52, 0.78, 1.0, 0.72, 1.0, 0.78, 0.52, 0.28];
                    let bar_w = 6.0;
                    let gap = 7.0;
                    let total_w = weights.len() as f64 * bar_w + (weights.len() - 1) as f64 * gap;
                    let start_x = (w - total_w) / 2.0;
                    let cy = h / 2.0;

                    let pat = cairo::LinearGradient::new(start_x, 0.0, start_x + total_w, h);
                    if is_warn {
                        pat.add_color_stop_rgb(0.0, 0.98, 0.57, 0.24);
                        pat.add_color_stop_rgb(0.5, 0.98, 0.45, 0.09);
                        pat.add_color_stop_rgb(1.0, 0.94, 0.27, 0.27);
                    } else {
                        pat.add_color_stop_rgb(0.0, 0.93, 0.28, 0.60);
                        pat.add_color_stop_rgb(0.5, 0.55, 0.36, 0.96);
                        pat.add_color_stop_rgb(1.0, 0.23, 0.51, 0.96);
                    }
                    let _ = cr.set_source(&pat);

                    let deg = std::f64::consts::PI / 180.0;
                    for (idx, &weight) in weights.iter().enumerate() {
                        let ripple = 0.85 + 0.15 * (phase * 1.8 + idx as f64 * 0.7).sin();
                        let bh = (8.0 + (h - 10.0) * weight * (0.14 + level * 0.86) * ripple)
                            .clamp(6.0, h - 4.0);
                        let bx = start_x + idx as f64 * (bar_w + gap);
                        let by = cy - bh / 2.0;
                        let r = bar_w / 2.0;
                        cr.new_sub_path();
                        cr.arc(bx + bar_w - r, by + r, r, -90.0 * deg, 0.0 * deg);
                        cr.arc(bx + bar_w - r, by + bh - r, r, 0.0 * deg, 90.0 * deg);
                        cr.arc(bx + r, by + bh - r, r, 90.0 * deg, 180.0 * deg);
                        cr.arc(bx + r, by + r, r, 180.0 * deg, 270.0 * deg);
                        cr.close_path();
                        let _ = cr.fill();
                    }
                });
        }

        // Buttons & Window lifecycle
        {
            let c = self.clone();
            self.widgets.mic_btn.connect_clicked(move |_| {
                c.toggle_recording(false);
            });
        }
        {
            let c = self.clone();
            self.widgets.stop_btn.connect_clicked(move |_| {
                c.toggle_recording(false);
            });
        }
        {
            let c = self.clone();
            self.widgets.done_btn.connect_clicked(move |_| {
                c.reset_to_idle();
            });
        }
        {
            let c = self.clone();
            self.widgets.copy_again_btn.connect_clicked(move |_| {
                let maybe_text = {
                    let mut st = c.status.borrow_mut();
                    if let UiStatus::Success {
                        ref text,
                        ref mut edited,
                        ..
                    } = *st
                    {
                        *edited = false;
                        Some(text.clone())
                    } else {
                        None
                    }
                };
                if let Some(text) = maybe_text {
                    paste::copy_to_clipboard(&text);
                    c.refresh_success_controls();
                }
            });
        }
        {
            let c = self.clone();
            self.widgets.open_editor_btn.connect_clicked(move |_| {
                let buf = c.widgets.success_text_view.buffer();
                let text = buf
                    .text(&buf.start_iter(), &buf.end_iter(), false)
                    .to_string();
                if !text.trim().is_empty() {
                    c.open_voice_editor(Some(text));
                }
            });
        }
        {
            let weak = Rc::downgrade(self);
            self.widgets
                .success_text_view
                .buffer()
                .connect_changed(move |buf| {
                    let Some(c) = weak.upgrade() else {
                        return;
                    };
                    if c.syncing_success_text.get() {
                        return;
                    }
                    let new_text = buf
                        .text(&buf.start_iter(), &buf.end_iter(), false)
                        .to_string();
                    let changed = {
                        let mut st = c.status.borrow_mut();
                        if let UiStatus::Success {
                            ref mut text,
                            ref mut pasted,
                            ref mut edited,
                            target,
                        } = *st
                            && target.is_some()
                        {
                            *text = new_text;
                            *pasted = false;
                            *edited = true;
                            true
                        } else {
                            false
                        }
                    };
                    if changed {
                        c.refresh_success_controls();
                    }
                });
        }
        {
            let c = self.clone();
            self.widgets.model_popover.connect_show(move |_| {
                c.populate_model_popover();
            });
        }
        {
            let c = self.clone();
            self.widgets.retranscribe_popover.connect_show(move |_| {
                c.populate_retranscribe_popover();
            });
        }
        {
            let c = self.clone();
            self.widgets.retry_btn.connect_clicked(move |_| {
                c.retry_last_wav();
            });
        }
        {
            let c = self.clone();
            self.widgets.save_wav_btn.connect_clicked(move |_| {
                c.save_last_wav();
            });
        }
        {
            let c = self.clone();
            self.widgets.discard_btn.connect_clicked(move |_| {
                *c.last_wav.borrow_mut() = None;
                c.reset_to_idle();
            });
        }
        {
            let c = self.clone();
            self.widgets.settings_btn.connect_clicked(move |_| {
                c.open_settings();
            });
        }
        {
            let c = self.clone();
            self.widgets.api_status_btn.connect_clicked(move |_| {
                c.open_settings();
            });
        }
        {
            let c = self.clone();
            self.widgets.about_btn.connect_clicked(move |_| {
                c.open_about();
            });
        }
        {
            let c = self.clone();
            self.widgets
                .autopaste_switch
                .connect_active_notify(move |sw| {
                    if c.syncing_switch.get() {
                        return;
                    }
                    let active = sw.is_active();
                    {
                        let mut cfg = c.config.borrow_mut();
                        cfg.auto_paste = active;
                        let _ = cfg.save();
                    }
                    if !active {
                        let paster = c.paster.clone();
                        glib::spawn_future_local(async move {
                            paster.close_session().await;
                        });
                    }
                    c.refresh_ui();
                });
        }
        {
            let c = self.clone();
            self.widgets.window.connect_close_request(move |win| {
                win.set_visible(false);
                c.clear_success_if_active();
                c.sync_tray();
                glib::Propagation::Stop
            });
        }
        {
            let weak = Rc::downgrade(self);
            self.widgets.window.connect_visible_notify(move |_| {
                if let Some(c) = weak.upgrade() {
                    c.sync_tray();
                }
            });
        }
        {
            let weak = Rc::downgrade(self);
            self.widgets.window.connect_realize(move |win| {
                let Some(surface) = win.surface() else {
                    return;
                };
                let Ok(toplevel) = surface.downcast::<gdk::Toplevel>() else {
                    return;
                };
                let win_weak = win.downgrade();
                let ctrl_weak = weak.clone();
                toplevel.connect_state_notify(move |tl| {
                    if tl.state().contains(gdk::ToplevelState::MINIMIZED) {
                        let win_w = win_weak.clone();
                        let ctrl_w = ctrl_weak.clone();
                        glib::idle_add_local_once(move || {
                            if let Some(w) = win_w.upgrade() {
                                w.unminimize();
                                w.set_visible(false);
                            }
                            if let Some(c) = ctrl_w.upgrade() {
                                c.clear_success_if_active();
                                c.sync_tray();
                            }
                        });
                    }
                });
            });
        }
        {
            let key_ctrl = EventControllerKey::new();
            let weak = Rc::downgrade(self);
            key_ctrl.connect_key_pressed(move |_, keyval, _, mods| {
                let Some(c) = weak.upgrade() else {
                    return glib::Propagation::Proceed;
                };
                let ctrl_held = mods.contains(gdk::ModifierType::CONTROL_MASK);
                if keyval == gdk::Key::Escape || (ctrl_held && keyval == gdk::Key::w) {
                    c.widgets.window.set_visible(false);
                    c.clear_success_if_active();
                    c.sync_tray();
                    return glib::Propagation::Stop;
                }
                if ctrl_held && keyval == gdk::Key::q {
                    c.quit_app();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            self.widgets.window.add_controller(key_ctrl);
        }
    }

    pub fn show_window(self: &Rc<Self>) {
        self.widgets.window.unminimize();
        self.widgets.window.set_visible(true);
        self.widgets.window.present();
        self.sync_tray();
    }

    pub fn toggle_window(self: &Rc<Self>) {
        if self.widgets.window.is_visible() {
            self.widgets.window.set_visible(false);
        } else {
            self.widgets.window.unminimize();
            self.widgets.window.set_visible(true);
            self.widgets.window.present();
        }
        self.sync_tray();
    }

    pub fn open_voice_editor(self: &Rc<Self>, initial_text: Option<String>) {
        let existing = self.editor.borrow().clone();
        let editor = match existing {
            Some(ed) => ed,
            None => {
                let ed = VoiceEditorController::build(
                    &self.app,
                    self.config.clone(),
                    self.api_keys.clone(),
                    VoiceEditorCallbacks {
                        on_state_changed: {
                            let c = Rc::downgrade(self);
                            Rc::new(move || {
                                if let Some(ctrl) = c.upgrade() {
                                    ctrl.sync_tray();
                                    ctrl.refresh_hud_mic_sensitivity();
                                }
                            })
                        },
                        on_open_settings: {
                            let c = Rc::downgrade(self);
                            Rc::new(move || {
                                if let Some(ctrl) = c.upgrade() {
                                    ctrl.open_settings();
                                }
                            })
                        },
                        on_quit: {
                            let c = Rc::downgrade(self);
                            Rc::new(move || {
                                if let Some(ctrl) = c.upgrade() {
                                    ctrl.quit_app();
                                }
                            })
                        },
                        is_hud_busy: {
                            let c = Rc::downgrade(self);
                            Rc::new(move || c.upgrade().is_some_and(|ctrl| ctrl.is_hud_busy()))
                        },
                    },
                );
                *self.editor.borrow_mut() = Some(ed.clone());
                ed
            }
        };
        editor.open(initial_text);
    }

    fn is_hud_busy(&self) -> bool {
        matches!(
            *self.status.borrow(),
            UiStatus::Recording | UiStatus::Uploading | UiStatus::Transcribing
        )
    }

    fn is_editor_busy(&self) -> bool {
        self.editor.borrow().as_ref().is_some_and(|ed| ed.is_busy())
    }

    fn refresh_hud_mic_sensitivity(&self) {
        let busy = self.is_editor_busy();
        self.widgets.mic_btn.set_sensitive(!busy);
    }

    fn refresh_editor_ui(&self) {
        let ed = self.editor.borrow().clone();
        if let Some(ed) = ed {
            ed.refresh_ui();
        }
    }

    pub fn toggle_recording(self: &Rc<Self>, from_hotkey: bool) {
        let editor = self.editor.borrow().clone();
        if let Some(ed) = editor {
            if ed.is_recording() {
                ed.stop_recording_and_apply();
                return;
            }
            if ed.is_busy() {
                return;
            }
        }
        let current = self.status.borrow().clone();
        match current {
            UiStatus::Recording => {
                self.stop_recording_and_transcribe();
            }
            UiStatus::Uploading | UiStatus::Transcribing => {}
            UiStatus::Idle | UiStatus::Success { .. } | UiStatus::Failure { .. } => {
                self.start_recording(from_hotkey);
            }
        }
    }

    fn start_recording(self: &Rc<Self>, from_hotkey: bool) {
        self.cancel_timers();
        *self.last_wav.borrow_mut() = None;
        self.active_request_target.set(None);

        let (provider, lang, dict_lang) = {
            let cfg = self.config.borrow();
            (cfg.provider, cfg.ui_language, cfg.language)
        };
        let provider_ready = match provider {
            Provider::Local => local::is_local_ready(),
            _ => self.api_keys.borrow().has_key(provider),
        };
        if !provider_ready {
            let key_msg = match provider {
                Provider::Groq => tr(lang, "missing_api_key_groq"),
                Provider::Gemini => tr(lang, "missing_api_key_gemini"),
                Provider::Local => tr(lang, "missing_local_model"),
            };
            *self.status.borrow_mut() = UiStatus::Failure {
                message: key_msg.to_string(),
                retry: None,
            };
            self.show_window();
            self.refresh_ui();
            return;
        }

        let max_secs = self.config.borrow().max_recording_secs;
        let was_hidden = !self.widgets.window.is_visible();

        if from_hotkey && was_hidden && self.config.borrow().show_popup_on_hotkey {
            self.widgets.window.set_visible(true);
            self.widgets.window.present();
        }

        match AudioCapture::start(max_secs) {
            Ok(cap) => {
                *self.capture.borrow_mut() = Some(cap);
                self.started_at.set(Some(Instant::now()));
                self.audio_level.set(0.0);
                *self.status.borrow_mut() = UiStatus::Recording;
                self.start_recording_timer();
                if provider == Provider::Local {
                    if let Some(id) = self.unload_timer_id.borrow_mut().take() {
                        id.remove();
                    }
                    glib::spawn_future_local(async move {
                        let _ = gio::spawn_blocking(move || {
                            let _ = local::run_blocking_on_worker(move || {
                                local::preload_for_language(dict_lang);
                            });
                        })
                        .await;
                    });
                }
                self.refresh_ui();
            }
            Err(err) => {
                let lang = self.config.borrow().ui_language;
                *self.status.borrow_mut() = UiStatus::Failure {
                    message: format!("{}: {err}", tr(lang, "mic_busy")),
                    retry: None,
                };
                self.show_window();
                self.refresh_ui();
            }
        }
    }

    fn start_recording_timer(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local(Duration::from_millis(33), move || {
            let Some(ctrl) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !matches!(*ctrl.status.borrow(), UiStatus::Recording) {
                return glib::ControlFlow::Break;
            }

            if let Some(cap) = ctrl.capture.borrow().as_ref() {
                let target = cap.current_level();
                let smoothed = ctrl.audio_level.get() * 0.45 + target * 0.55;
                ctrl.audio_level.set(smoothed);
            }
            ctrl.anim_phase
                .set((ctrl.anim_phase.get() + 0.14) % std::f64::consts::TAU);

            let elapsed = ctrl
                .started_at
                .get()
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0) as u32;
            let max_secs = ctrl.config.borrow().max_recording_secs;

            if elapsed >= max_secs {
                ctrl.stop_recording_and_transcribe();
                return glib::ControlFlow::Break;
            }

            ctrl.update_recording_labels(elapsed, max_secs);
            ctrl.sync_tray();
            if ctrl.widgets.window.is_visible() {
                ctrl.widgets.wave_area.queue_draw();
                ctrl.widgets.backdrop_area.queue_draw();
            }

            glib::ControlFlow::Continue
        });
        *self.rec_timer_id.borrow_mut() = Some(id);
    }

    fn stop_recording_and_transcribe(self: &Rc<Self>) {
        self.cancel_timers();
        let cap = self.capture.borrow_mut().take();
        self.started_at.set(None);
        self.audio_level.set(0.0);

        let Some(cap) = cap else {
            self.reset_to_idle();
            return;
        };

        let samples = match cap.stop() {
            Ok(s) => s,
            Err(err) => {
                *self.status.borrow_mut() = UiStatus::Failure {
                    message: err,
                    retry: None,
                };
                self.show_window();
                self.refresh_ui();
                return;
            }
        };

        if samples.len() < MIN_VALID_SAMPLES {
            let lang = self.config.borrow().ui_language;
            *self.status.borrow_mut() = UiStatus::Failure {
                message: tr(lang, "too_short").to_string(),
                retry: None,
            };
            self.refresh_ui();
            self.schedule_idle_reset(3);
            return;
        }

        let wav = Rc::new(audio::encode_wav_mono_16khz(&samples));
        *self.last_wav.borrow_mut() = Some(wav.clone());
        let target = self.config.borrow().active_target();
        self.transcribe_wav(wav, target, false);
    }

    fn retry_last_wav(self: &Rc<Self>) {
        let Some(wav) = self.last_wav.borrow().clone() else {
            return;
        };
        let failed_retry = match *self.status.borrow() {
            UiStatus::Failure { retry, .. } => retry,
            _ => None,
        };
        let fallback_target = self.config.borrow().active_target();
        let req = resolve_retry_request(failed_retry, fallback_target);
        self.cancel_timers();
        self.transcribe_wav(wav, req.target, req.is_rerun);
    }

    fn update_failure_retry_target(&self, new_target: TranscriptionTarget) {
        let mut st = self.status.borrow_mut();
        if let UiStatus::Failure { ref mut retry, .. } = *st {
            *retry = override_retry_target(*retry, new_target);
        }
    }

    async fn copy_to_clipboard_background(
        self: &Rc<Self>,
        text: &str,
        paste_backend: PasteBackend,
        restore_token: &str,
    ) {
        match self
            .paster
            .copy_text_smart(text, paste_backend, restore_token)
            .await
        {
            Ok(new_token) => {
                if let Some(tok) = new_token.filter(|t| !t.is_empty()) {
                    let mut cfg = self.config.borrow_mut();
                    cfg.portal_restore_token = tok;
                    let _ = cfg.save();
                }
            }
            Err(err) => {
                eprintln!("[GnomeASR] Background clipboard copy failed: {err}");
                self.show_window();
                glib::timeout_future(Duration::from_millis(120)).await;
                paste::copy_to_clipboard(text);
            }
        }
    }

    fn transcribe_wav(
        self: &Rc<Self>,
        wav: Rc<Vec<u8>>,
        target: TranscriptionTarget,
        is_rerun: bool,
    ) {
        self.cancel_timers();
        self.active_request_target.set(Some(target));
        *self.status.borrow_mut() = if target == TranscriptionTarget::Local {
            UiStatus::Transcribing
        } else {
            UiStatus::Uploading
        };
        self.refresh_ui();

        let c = self.clone();
        glib::spawn_future_local(async move {
            let (
                language,
                prompt,
                temperature,
                custom_vocabulary,
                local_unload_mode,
                auto_paste,
                paste_backend,
                paste_shortcut,
                restore_token,
            ) = {
                let cfg = c.config.borrow();
                (
                    cfg.language,
                    groq::compose_whisper_prompt(&cfg.style_prompt, &cfg.custom_vocabulary),
                    cfg.temperature,
                    cfg.custom_vocabulary.clone(),
                    cfg.local_unload_mode,
                    cfg.auto_paste,
                    cfg.paste_backend,
                    cfg.paste_shortcut,
                    cfg.portal_restore_token.clone(),
                )
            };
            let api_key = c
                .api_keys
                .borrow()
                .for_provider(target.provider())
                .to_string();

            *c.status.borrow_mut() = UiStatus::Transcribing;
            c.refresh_ui();

            let res = match target {
                TranscriptionTarget::Groq(model) => {
                    groq::transcribe_wav(TranscriptionRequest {
                        wav_bytes: &wav,
                        api_key: &api_key,
                        model,
                        language,
                        prompt: &prompt,
                        temperature,
                    })
                    .await
                }
                TranscriptionTarget::Gemini(model, mode) => {
                    gemini::transcribe_wav(GeminiTranscriptionRequest {
                        wav_bytes: &wav,
                        api_key: &api_key,
                        model,
                        mode,
                        language,
                        custom_vocabulary: &custom_vocabulary,
                        source_text: None,
                    })
                    .await
                }
                TranscriptionTarget::Local => {
                    if let Some(id) = c.unload_timer_id.borrow_mut().take() {
                        id.remove();
                    }
                    let wav_bytes = wav.as_ref().clone();
                    let vocab = custom_vocabulary.clone();
                    let unload_now = local_unload_mode == LocalUnloadMode::Immediately;
                    match gio::spawn_blocking(move || {
                        local::run_blocking_on_worker(move || {
                            local::transcribe_wav(&wav_bytes, language, &vocab, unload_now)
                        })
                    })
                    .await
                    {
                        Ok(Ok(Ok((text, generation)))) => {
                            c.schedule_local_unload(generation);
                            Ok(text)
                        }
                        Ok(Ok(Err(err))) => {
                            c.schedule_local_unload(local::current_generation());
                            Err(err)
                        }
                        Ok(Err(err)) => {
                            c.schedule_local_unload(local::current_generation());
                            Err(err)
                        }
                        Err(_) => {
                            c.schedule_local_unload(local::current_generation());
                            Err("Local transcription worker panicked".to_string())
                        }
                    }
                }
            };

            c.active_request_target.set(None);

            match res {
                Ok(text) => {
                    let mut pasted = false;
                    if is_rerun {
                        if c.widgets.window.is_active() {
                            paste::copy_to_clipboard(&text);
                        } else {
                            c.copy_to_clipboard_background(&text, paste_backend, &restore_token)
                                .await;
                        }
                        *c.status.borrow_mut() = UiStatus::Success {
                            text,
                            pasted: false,
                            edited: false,
                            target: Some(target),
                        };
                        c.refresh_ui();
                    } else {
                        if auto_paste {
                            // Always hide our own window first so focus returns to the user's app;
                            // otherwise the paste shortcut would land in GnomeASR itself.
                            if c.widgets.window.is_visible() {
                                // If no portal clipboard session is active yet, also seed the plain
                                // clipboard while we still have focus as a fallback.
                                if !c.paster.has_clipboard_session() {
                                    paste::copy_to_clipboard(&text);
                                }
                                c.widgets.window.set_visible(false);
                                glib::timeout_future(Duration::from_millis(150)).await;
                            }
                            match c
                                .paster
                                .paste_text_smart(
                                    &text,
                                    paste_shortcut,
                                    paste_backend,
                                    &restore_token,
                                )
                                .await
                            {
                                Ok(new_token) => {
                                    if let Some(tok) = new_token.filter(|t| !t.is_empty()) {
                                        let mut cfg = c.config.borrow_mut();
                                        cfg.portal_restore_token = tok;
                                        let _ = cfg.save();
                                    }
                                    pasted = true;
                                }
                                Err(err) => {
                                    eprintln!("[GnomeASR] Auto-paste failed: {err}");
                                    // Surface the result so the user can copy it manually.
                                    c.show_window();
                                    glib::timeout_future(Duration::from_millis(120)).await;
                                    paste::copy_to_clipboard(&text);
                                }
                            }
                        } else if c.widgets.window.is_active() {
                            paste::copy_to_clipboard(&text);
                        } else {
                            c.copy_to_clipboard_background(&text, paste_backend, &restore_token)
                                .await;
                        }

                        let auto_reset = pasted || !c.widgets.window.is_visible();
                        if auto_reset {
                            *c.last_wav.borrow_mut() = None;
                        }
                        *c.status.borrow_mut() = UiStatus::Success {
                            text,
                            pasted,
                            edited: false,
                            target: Some(target),
                        };
                        c.refresh_ui();
                        if auto_reset {
                            c.schedule_idle_reset(4);
                        }
                    }
                }
                Err(err) => {
                    *c.status.borrow_mut() = UiStatus::Failure {
                        message: err,
                        retry: Some(RetryContext { target, is_rerun }),
                    };
                    // Bring window up on failure so the user sees Retry / Save .wav options!
                    c.show_window();
                    c.refresh_ui();
                }
            }
        });
    }

    fn save_last_wav(self: &Rc<Self>) {
        let Some(wav) = self.last_wav.borrow().clone() else {
            return;
        };
        let lang = self.config.borrow().ui_language;
        let ts = glib::DateTime::now_local()
            .and_then(|dt| dt.format("%Y%m%d-%H%M%S"))
            .map(|s| s.to_string())
            .unwrap_or_else(|_| "recording".to_string());
        let file_dialog = FileDialog::builder()
            .title(tr(lang, "save_wav_title"))
            .initial_name(format!("dictation-{ts}.wav"))
            .build();

        let c = self.clone();
        file_dialog.save(
            Some(&self.widgets.window),
            None::<&gio::Cancellable>,
            move |res| {
                if let Ok(file) = res
                    && let Some(path) = file.path()
                {
                    if let Err(err) = std::fs::write(&path, wav.as_slice()) {
                        let prev_retry = match *c.status.borrow() {
                            UiStatus::Failure { retry, .. } => retry,
                            _ => None,
                        };
                        *c.status.borrow_mut() = UiStatus::Failure {
                            message: err.to_string(),
                            retry: prev_retry,
                        };
                    } else {
                        *c.last_wav.borrow_mut() = None;
                        *c.status.borrow_mut() = UiStatus::Success {
                            text: format!("{}:\n{}", tr(lang, "saved_wav"), path.display()),
                            pasted: false,
                            edited: false,
                            target: None,
                        };
                        c.schedule_idle_reset(3);
                    }
                    c.refresh_ui();
                }
            },
        );
    }

    fn clear_success_if_active(self: &Rc<Self>) {
        if matches!(*self.status.borrow(), UiStatus::Success { .. }) {
            self.reset_to_idle();
        }
    }

    fn reset_to_idle(self: &Rc<Self>) {
        self.cancel_timers();
        *self.capture.borrow_mut() = None;
        *self.last_wav.borrow_mut() = None;
        self.active_request_target.set(None);
        self.started_at.set(None);
        self.audio_level.set(0.0);
        *self.status.borrow_mut() = UiStatus::Idle;
        self.refresh_ui();
    }

    fn schedule_idle_reset(self: &Rc<Self>, secs: u64) {
        if let Some(id) = self.idle_reset_id.borrow_mut().take() {
            id.remove();
        }
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_seconds_local_once(secs as u32, move || {
            if let Some(ctrl) = weak.upgrade() {
                ctrl.idle_reset_id.borrow_mut().take();
                if matches!(
                    *ctrl.status.borrow(),
                    UiStatus::Success { .. } | UiStatus::Failure { .. }
                ) && ctrl.last_wav.borrow().is_none()
                {
                    ctrl.reset_to_idle();
                }
            }
        });
        *self.idle_reset_id.borrow_mut() = Some(id);
    }

    fn cancel_timers(&self) {
        if let Some(id) = self.rec_timer_id.borrow_mut().take() {
            id.remove();
        }
        if let Some(id) = self.idle_reset_id.borrow_mut().take() {
            id.remove();
        }
    }

    fn is_warning_window(&self) -> bool {
        if !matches!(*self.status.borrow(), UiStatus::Recording) {
            return false;
        }
        let elapsed = self
            .started_at
            .get()
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0) as u32;
        let max_secs = self.config.borrow().max_recording_secs;
        max_secs.saturating_sub(elapsed) <= 30
    }

    fn update_recording_labels(&self, elapsed: u32, max_secs: u32) {
        let mins = elapsed / 60;
        let secs = elapsed % 60;
        self.widgets
            .timer_lbl
            .set_label(&format!("{mins:02}:{secs:02}"));

        let left = max_secs.saturating_sub(elapsed);
        let lang = self.config.borrow().ui_language;
        if left <= 30 {
            self.widgets.timer_lbl.add_css_class("asr-timer-warn");
            self.widgets
                .warn_lbl
                .set_label(&format!("{} {left}s", tr(lang, "warning_auto_stop")));
            self.widgets.warn_lbl.set_visible(true);
            self.widgets.stop_btn.remove_css_class("asr-stop-btn");
            self.widgets.stop_btn.add_css_class("asr-stop-btn-warn");
        } else {
            self.widgets.timer_lbl.remove_css_class("asr-timer-warn");
            self.widgets.warn_lbl.set_visible(false);
            self.widgets.stop_btn.remove_css_class("asr-stop-btn-warn");
            self.widgets.stop_btn.add_css_class("asr-stop-btn");
        }
    }

    fn populate_model_popover(self: &Rc<Self>) {
        let lang = self.config.borrow().ui_language;
        let active_target = self.config.borrow().active_target();
        let available = {
            let keys = self.api_keys.borrow();
            TranscriptionTarget::available_for(&keys, local::is_local_ready())
        };

        let box_root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(4)
            .margin_end(4)
            .build();

        for target in available {
            let row_box = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(10)
                .build();
            let lbl = Label::builder()
                .label(target.display_name())
                .hexpand(true)
                .xalign(0.0)
                .build();
            let check = Image::builder()
                .icon_name("object-select-symbolic")
                .pixel_size(14)
                .opacity(if target == active_target { 1.0 } else { 0.0 })
                .build();
            row_box.append(&lbl);
            row_box.append(&check);

            let btn = Button::builder()
                .child(&row_box)
                .css_classes(["flat", "asr-popover-btn"])
                .build();
            let c = self.clone();
            btn.connect_clicked(move |_| {
                {
                    let mut cfg = c.config.borrow_mut();
                    cfg.apply_target(target);
                    let _ = cfg.save();
                }
                c.update_failure_retry_target(target);
                c.widgets.model_popover.popdown();
                c.refresh_ui();
            });
            box_root.append(&btn);
        }

        box_root.append(&Separator::new(Orientation::Horizontal));

        let settings_btn = Button::builder()
            .label(tr(lang, "hud_open_settings"))
            .css_classes(["flat", "asr-popover-btn"])
            .build();
        if let Some(child) = settings_btn.child().and_downcast::<Label>() {
            child.set_xalign(0.0);
        }
        {
            let c = self.clone();
            settings_btn.connect_clicked(move |_| {
                c.widgets.model_popover.popdown();
                c.open_settings();
            });
        }
        box_root.append(&settings_btn);

        self.widgets.model_popover.set_child(Some(&box_root));
    }

    fn populate_retranscribe_popover(self: &Rc<Self>) {
        let current_target = match *self.status.borrow() {
            UiStatus::Success { target, .. } => target,
            _ => None,
        };
        let alternatives: Vec<TranscriptionTarget> = {
            let keys = self.api_keys.borrow();
            TranscriptionTarget::available_for(&keys, local::is_local_ready())
                .into_iter()
                .filter(|t| Some(*t) != current_target)
                .collect()
        };

        let box_root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(4)
            .margin_end(4)
            .build();

        for target in alternatives {
            let btn = Button::builder()
                .label(target.display_name())
                .css_classes(["flat", "asr-popover-btn"])
                .build();
            if let Some(child) = btn.child().and_downcast::<Label>() {
                child.set_xalign(0.0);
            }
            let c = self.clone();
            btn.connect_clicked(move |_| {
                c.widgets.retranscribe_popover.popdown();
                if let Some(wav) = c.last_wav.borrow().clone() {
                    c.transcribe_wav(wav, target, true);
                }
            });
            box_root.append(&btn);
        }

        self.widgets.retranscribe_popover.set_child(Some(&box_root));
    }

    fn refresh_success_controls(&self) {
        let lang = self.config.borrow().ui_language;
        let (pasted, edited, target) = match *self.status.borrow() {
            UiStatus::Success {
                pasted,
                edited,
                target,
                ..
            } => (pasted, edited, target),
            _ => return,
        };

        let has_wav = self.last_wav.borrow().is_some();
        let has_alternatives = {
            let keys = self.api_keys.borrow();
            TranscriptionTarget::available_for(&keys, local::is_local_ready())
                .into_iter()
                .any(|t| Some(t) != target)
        };

        if target.is_none() {
            self.widgets.success_text_view.set_editable(false);
            self.widgets.success_badge_lbl.remove_css_class("warning");
            self.widgets.success_badge_lbl.add_css_class("success");
            self.widgets
                .success_badge_lbl
                .set_label(tr(lang, "saved_wav"));
            self.widgets.copy_again_btn.set_visible(false);
            self.widgets.open_editor_btn.set_visible(false);
            self.widgets.retranscribe_btn.set_visible(false);
            self.widgets.done_btn.set_label(tr(lang, "done"));
            self.widgets.done_btn.add_css_class("suggested-action");
            return;
        }

        let buf = self.widgets.success_text_view.buffer();
        let has_text = !buf
            .text(&buf.start_iter(), &buf.end_iter(), false)
            .trim()
            .is_empty();
        let has_gemini = self.api_keys.borrow().has_key(Provider::Gemini);

        self.widgets.success_text_view.set_editable(true);
        self.widgets.copy_again_btn.set_visible(true);
        self.widgets.open_editor_btn.set_visible(true);
        self.widgets
            .open_editor_btn
            .set_sensitive(has_gemini && has_text);
        self.widgets
            .open_editor_btn
            .set_tooltip_text(Some(if has_gemini {
                tr(lang, "open_in_voice_editor_tip")
            } else {
                tr(lang, "voice_editor_needs_gemini_key")
            }));
        self.widgets
            .retranscribe_btn
            .set_visible(has_wav && has_alternatives);
        self.widgets
            .retranscribe_lbl
            .set_label(tr(lang, "retranscribe"));
        self.widgets
            .retranscribe_btn
            .set_tooltip_text(Some(tr(lang, "retranscribe_tip")));
        self.widgets.done_btn.set_label(tr(lang, "done"));

        if edited {
            self.widgets.success_badge_lbl.remove_css_class("success");
            self.widgets.success_badge_lbl.add_css_class("warning");
            self.widgets
                .success_badge_lbl
                .set_label(tr(lang, "success_edited"));

            self.widgets.copy_again_btn.remove_css_class("flat");
            self.widgets.copy_again_btn.remove_css_class("circular");
            self.widgets.copy_again_btn.add_css_class("pill");
            self.widgets
                .copy_again_btn
                .add_css_class("suggested-action");
            self.widgets.copy_again_btn.set_label(tr(lang, "copy"));
            self.widgets
                .copy_again_btn
                .set_tooltip_text(Some(tr(lang, "copy")));

            self.widgets.done_btn.remove_css_class("suggested-action");
        } else {
            self.widgets.success_badge_lbl.remove_css_class("warning");
            self.widgets.success_badge_lbl.add_css_class("success");
            self.widgets.success_badge_lbl.set_label(if pasted {
                tr(lang, "success_pasted")
            } else {
                tr(lang, "success_copied")
            });

            self.widgets
                .copy_again_btn
                .remove_css_class("suggested-action");
            self.widgets.copy_again_btn.remove_css_class("pill");
            self.widgets.copy_again_btn.add_css_class("flat");
            self.widgets.copy_again_btn.add_css_class("circular");
            self.widgets
                .copy_again_btn
                .set_icon_name("edit-copy-symbolic");
            self.widgets
                .copy_again_btn
                .set_tooltip_text(Some(tr(lang, "copy")));

            self.widgets.done_btn.add_css_class("suggested-action");
        }
    }

    fn refresh_ui(&self) {
        let (lang, active_target, auto_paste, hotkey_binding, max_recording_secs) = {
            let cfg = self.config.borrow();
            (
                cfg.ui_language,
                cfg.active_target(),
                cfg.auto_paste,
                cfg.hotkey_binding.clone(),
                cfg.max_recording_secs,
            )
        };
        let local_ready = local::is_local_ready();
        let (has_any_provider, has_active_provider) = {
            let keys = self.api_keys.borrow();
            let active_ok = match active_target.provider() {
                Provider::Local => local_ready,
                p => keys.has_key(p),
            };
            (keys.has_any() || local_ready, active_ok)
        };
        let has_model_updates = self.model_updates.borrow().has_updates();
        let status = self.status.borrow().clone();

        self.widgets.title_lbl.set_label("GnomeASR");
        self.widgets
            .about_btn
            .set_tooltip_text(Some(tr(lang, "about_title")));
        self.widgets
            .settings_badge_dot
            .set_visible(has_model_updates);
        if has_model_updates {
            let tip = format!(
                "{} — {}",
                tr(lang, "settings_title"),
                tr(lang, "local_updates_available_badge")
            );
            self.widgets.settings_btn.set_tooltip_text(Some(&tip));
        } else {
            self.widgets
                .settings_btn
                .set_tooltip_text(Some(tr(lang, "settings_title")));
        }
        self.widgets
            .idle_hint_lbl
            .set_label(tr(lang, "ready_to_record"));
        self.widgets
            .stop_btn
            .set_tooltip_text(Some(tr(lang, "stop")));
        self.widgets
            .autopaste_lbl
            .set_label(tr(lang, "auto_paste_short"));
        self.widgets
            .hotkey_pill_lbl
            .set_label(&format_binding_display(&hotkey_binding));
        self.widgets
            .hotkey_pill_lbl
            .set_visible(!hotkey_binding.trim().is_empty());

        self.syncing_switch.set(true);
        self.widgets.autopaste_switch.set_active(auto_paste);
        self.syncing_switch.set(false);

        let is_in_flight = matches!(status, UiStatus::Uploading | UiStatus::Transcribing);
        self.widgets.model_menu_btn.set_sensitive(!is_in_flight);

        if has_any_provider {
            self.widgets.api_status_btn.set_visible(false);
            self.widgets.model_menu_btn.set_visible(true);
            self.widgets
                .model_menu_btn
                .set_tooltip_text(Some(tr(lang, "hud_switch_model_tip")));
            self.widgets.model_dot_lbl.set_label("●");
            if has_active_provider {
                self.widgets.model_dot_lbl.remove_css_class("asr-dot-warn");
                self.widgets.model_dot_lbl.add_css_class("asr-dot-ok");
            } else {
                self.widgets.model_dot_lbl.remove_css_class("asr-dot-ok");
                self.widgets.model_dot_lbl.add_css_class("asr-dot-warn");
            }
            self.widgets
                .model_label
                .set_label(active_target.short_label());
        } else {
            self.widgets.model_menu_btn.set_visible(false);
            self.widgets.api_status_btn.set_visible(true);
            self.widgets.api_dot_lbl.set_label("●");
            self.widgets.api_dot_lbl.remove_css_class("asr-dot-ok");
            self.widgets.api_dot_lbl.add_css_class("asr-dot-warn");
            self.widgets
                .api_label
                .set_label(tr(lang, "configure_api_key"));
        }

        self.widgets.idle_box.set_visible(false);
        self.widgets.rec_box.set_visible(false);
        self.widgets.loading_box.set_visible(false);
        self.widgets.success_box.set_visible(false);
        self.widgets.failure_box.set_visible(false);
        self.widgets.loading_spinner.stop();

        let loading_target = self.active_request_target.get().unwrap_or(active_target);

        match status {
            UiStatus::Idle => {
                self.widgets.idle_box.set_visible(true);
            }
            UiStatus::Recording => {
                self.widgets.rec_box.set_visible(true);
                let elapsed = self
                    .started_at
                    .get()
                    .map(|t| t.elapsed().as_secs())
                    .unwrap_or(0) as u32;
                self.update_recording_labels(elapsed, max_recording_secs);
            }
            UiStatus::Uploading => {
                self.widgets.loading_box.set_visible(true);
                self.widgets.loading_spinner.start();
                self.widgets.loading_lbl.set_label(tr(lang, "uploading"));
                self.widgets
                    .loading_model_lbl
                    .set_label(loading_target.display_name());
            }
            UiStatus::Transcribing => {
                self.widgets.loading_box.set_visible(true);
                self.widgets.loading_spinner.start();
                self.widgets.loading_lbl.set_label(tr(lang, "transcribing"));
                self.widgets
                    .loading_model_lbl
                    .set_label(loading_target.display_name());
            }
            UiStatus::Success { text, .. } => {
                self.widgets.success_box.set_visible(true);
                let buf = self.widgets.success_text_view.buffer();
                let current_buf = buf.text(&buf.start_iter(), &buf.end_iter(), false);
                if current_buf.as_str() != text.as_str() {
                    self.syncing_success_text.set(true);
                    buf.set_text(&text);
                    self.syncing_success_text.set(false);
                }
                self.refresh_success_controls();
            }
            UiStatus::Failure { message, retry } => {
                self.widgets.failure_box.set_visible(true);
                self.widgets.failure_lbl.set_label(&message);
                let has_wav = self.last_wav.borrow().is_some();
                if has_wav {
                    let retry_req = resolve_retry_request(retry, active_target);
                    self.widgets
                        .failure_model_lbl
                        .set_label(retry_req.target.display_name());
                    self.widgets.failure_model_lbl.set_visible(true);
                } else {
                    self.widgets.failure_model_lbl.set_visible(false);
                }
                self.widgets.retry_btn.set_label(tr(lang, "retry"));
                self.widgets.retry_btn.set_visible(has_wav);
                self.widgets.save_wav_btn.set_label(tr(lang, "save_wav"));
                self.widgets.save_wav_btn.set_visible(has_wav);
                self.widgets.discard_btn.set_label(tr(lang, "discard"));
            }
        }

        self.widgets.backdrop_area.queue_draw();
        self.refresh_hud_mic_sensitivity();
        self.refresh_editor_ui();
        self.sync_tray();
    }

    fn sync_tray(&self) {
        let Some(tray) = self.tray.borrow().as_ref().cloned() else {
            return;
        };
        let editor = self.editor.borrow().clone();
        let (icon_state, is_recording) = if let Some(ed) = editor
            && ed.is_busy()
        {
            if ed.is_recording() {
                let st = if ed.is_warning_window() {
                    TrayIconState::RecordingWarning
                } else {
                    TrayIconState::Recording
                };
                (st, true)
            } else {
                (TrayIconState::Transcribing, false)
            }
        } else {
            let status = self.status.borrow().clone();
            let is_rec = matches!(status, UiStatus::Recording);
            let icon_st = match status {
                UiStatus::Recording if self.is_warning_window() => TrayIconState::RecordingWarning,
                UiStatus::Recording => TrayIconState::Recording,
                UiStatus::Uploading | UiStatus::Transcribing => TrayIconState::Transcribing,
                _ => TrayIconState::Idle,
            };
            (icon_st, is_rec)
        };
        let ui_lang = self.config.borrow().ui_language;
        tray.set_state(
            icon_state,
            is_recording,
            self.widgets.window.is_visible(),
            ui_lang,
        );
    }

    fn open_settings(self: &Rc<Self>) {
        let c_changed = self.clone();
        let c_key = self.clone();
        let c_local = self.clone();
        let last_target = Cell::new(self.config.borrow().active_target());
        let last_unload_mode = Cell::new(self.config.borrow().local_unload_mode);
        settings::show_settings_dialog(
            &self.widgets.window,
            self.config.clone(),
            self.api_keys.clone(),
            self.paster.clone(),
            self.model_updates.clone(),
            SettingsCallbacks {
                on_config_changed: Rc::new(move || {
                    let (new_target, new_unload_mode) = {
                        let cfg = c_changed.config.borrow();
                        (cfg.active_target(), cfg.local_unload_mode)
                    };
                    if new_target != last_target.get() {
                        last_target.set(new_target);
                        c_changed.update_failure_retry_target(new_target);
                    }
                    if new_unload_mode != last_unload_mode.get() {
                        last_unload_mode.set(new_unload_mode);
                        if local::is_loaded() {
                            c_changed.schedule_local_unload(local::current_generation());
                        }
                    }
                    c_changed.refresh_ui();
                }),
                on_api_key_changed: Rc::new(move || c_key.refresh_ui()),
                on_local_models_changed: Rc::new(move || {
                    let updated = local::recompute_updates_against_active_manifest();
                    let keep_app_flag = c_local.model_updates.borrow().requires_app_update;
                    let mut next = updated;
                    if keep_app_flag {
                        next.requires_app_update = true;
                        next.remote_api_version = c_local.model_updates.borrow().remote_api_version;
                    }
                    *c_local.model_updates.borrow_mut() = next;
                    c_local.refresh_ui();
                }),
                on_apply_theme: Rc::new(apply_theme),
            },
        );
    }

    fn open_about(&self) {
        let ui_lang = self.config.borrow().ui_language;
        about::show_about_dialog(&self.widgets.window, ui_lang);
    }

    pub fn quit_app(&self) {
        if let Some(ed) = self.editor.borrow().clone() {
            ed.cancel_recording();
        }
        self.cancel_timers();
        if let Some(id) = self.unload_timer_id.borrow_mut().take() {
            id.remove();
        }
        *self.capture.borrow_mut() = None;
        local::unload_now();
        self.app.quit();
    }
}

pub fn apply_theme(theme: ThemePreference) {
    let style_mgr = adw::StyleManager::default();
    match theme {
        ThemePreference::System => style_mgr.set_color_scheme(adw::ColorScheme::Default),
        ThemePreference::Dark => style_mgr.set_color_scheme(adw::ColorScheme::ForceDark),
        ThemePreference::Light => style_mgr.set_color_scheme(adw::ColorScheme::ForceLight),
    }
}

fn build_window(app: &adw::Application, config: &Config) -> Widgets {
    let lang = config.ui_language;

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("GnomeASR")
        .default_width(370)
        .default_height(350)
        .resizable(false)
        .hide_on_close(true)
        .build();
    window.set_icon_name(Some(APP_ID));

    let backdrop_area = DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .can_target(false)
        .build();

    let header_bar = adw::HeaderBar::builder()
        .show_title(false)
        .css_classes(["flat"])
        .build();

    let brand_box = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .valign(Align::Center)
        .build();
    let wave_icon = Image::builder()
        .icon_name("audio-input-microphone-symbolic")
        .pixel_size(18)
        .build();
    let title_lbl = Label::builder()
        .label("GnomeASR")
        .css_classes(["asr-header-brand"])
        .build();
    let hotkey_pill_lbl = Label::builder()
        .label(format_binding_display(&config.hotkey_binding))
        .css_classes(["asr-hotkey-pill", "dim-label"])
        .margin_start(4)
        .build();
    brand_box.append(&wave_icon);
    brand_box.append(&title_lbl);
    brand_box.append(&hotkey_pill_lbl);
    header_bar.pack_start(&brand_box);

    let about_btn = Button::builder()
        .icon_name("help-about-symbolic")
        .css_classes(["flat", "circular"])
        .build();
    let settings_btn = Button::builder()
        .icon_name("emblem-system-symbolic")
        .css_classes(["flat", "circular"])
        .build();
    let settings_badge_dot = GtkBox::builder()
        .width_request(8)
        .height_request(8)
        .halign(Align::End)
        .valign(Align::Start)
        .margin_top(4)
        .margin_end(4)
        .can_target(false)
        .visible(false)
        .css_classes(["asr-badge-dot"])
        .build();
    let settings_overlay = Overlay::new();
    settings_overlay.set_child(Some(&settings_btn));
    settings_overlay.add_overlay(&settings_badge_dot);
    header_bar.pack_end(&about_btn);
    header_bar.pack_end(&settings_overlay);

    let root = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .margin_top(4)
        .margin_bottom(14)
        .margin_start(16)
        .margin_end(16)
        .build();

    // Center workspace stack
    let center = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .vexpand(true)
        .valign(Align::Center)
        .halign(Align::Fill)
        .build();

    // Idle
    let idle_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .halign(Align::Center)
        .valign(Align::Center)
        .build();
    let mic_btn = Button::builder()
        .icon_name("audio-input-microphone-symbolic")
        .css_classes(["asr-mic-btn"])
        .halign(Align::Center)
        .build();
    let idle_hint_lbl = Label::builder()
        .label(tr(lang, "ready_to_record"))
        .css_classes(["dim-label"])
        .justify(Justification::Center)
        .wrap(true)
        .max_width_chars(34)
        .build();
    idle_box.append(&mic_btn);
    idle_box.append(&idle_hint_lbl);
    center.append(&idle_box);

    // Recording
    let rec_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(10)
        .halign(Align::Center)
        .valign(Align::Center)
        .visible(false)
        .build();
    let wave_area = DrawingArea::builder()
        .content_width(200)
        .content_height(64)
        .halign(Align::Center)
        .build();
    let timer_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::Center)
        .build();
    let timer_lbl = Label::builder()
        .label("00:00")
        .css_classes(["asr-timer"])
        .build();
    let warn_lbl = Label::builder()
        .css_classes(["asr-timer-warn", "caption"])
        .visible(false)
        .build();
    timer_row.append(&timer_lbl);
    timer_row.append(&warn_lbl);
    let stop_btn = Button::builder()
        .icon_name("media-playback-stop-symbolic")
        .css_classes(["asr-stop-btn"])
        .halign(Align::Center)
        .build();
    rec_box.append(&wave_area);
    rec_box.append(&timer_row);
    rec_box.append(&stop_btn);
    center.append(&rec_box);

    // Loading
    let loading_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(10)
        .halign(Align::Center)
        .valign(Align::Center)
        .visible(false)
        .build();
    let loading_spinner = Spinner::builder()
        .width_request(36)
        .height_request(36)
        .build();
    let loading_lbl = Label::builder()
        .label(tr(lang, "transcribing"))
        .css_classes(["heading"])
        .build();
    let loading_model_lbl = Label::builder()
        .label(config.active_target().display_name())
        .css_classes(["dim-label", "caption"])
        .build();
    loading_box.append(&loading_spinner);
    loading_box.append(&loading_lbl);
    loading_box.append(&loading_model_lbl);
    center.append(&loading_box);

    // Success
    let success_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(10)
        .halign(Align::Fill)
        .valign(Align::Center)
        .visible(false)
        .build();
    let success_badge_lbl = Label::builder()
        .css_classes(["asr-status-pill", "success"])
        .halign(Align::Center)
        .build();
    let success_text_view = TextView::builder()
        .wrap_mode(WrapMode::WordChar)
        .editable(true)
        .accepts_tab(false)
        .top_margin(10)
        .bottom_margin(10)
        .left_margin(12)
        .right_margin(12)
        .css_classes(["asr-transcript-view"])
        .build();
    let success_scroll = ScrolledWindow::builder()
        .min_content_height(110)
        .max_content_height(150)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["asr-transcript-card"])
        .child(&success_text_view)
        .build();
    let success_btns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::Center)
        .build();
    let copy_again_btn = Button::builder()
        .icon_name("edit-copy-symbolic")
        .css_classes(["flat", "circular"])
        .tooltip_text(tr(lang, "copy"))
        .build();
    let open_editor_btn = Button::builder()
        .icon_name("document-edit-symbolic")
        .css_classes(["flat", "circular"])
        .tooltip_text(tr(lang, "open_in_voice_editor_tip"))
        .build();
    let retranscribe_popover = Popover::new();
    let retranscribe_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .valign(Align::Center)
        .build();
    let retranscribe_icon = Image::builder()
        .icon_name("view-refresh-symbolic")
        .pixel_size(14)
        .build();
    let retranscribe_lbl = Label::builder().label(tr(lang, "retranscribe")).build();
    let retranscribe_arrow = Image::builder()
        .icon_name("pan-down-symbolic")
        .pixel_size(12)
        .build();
    retranscribe_inner.append(&retranscribe_icon);
    retranscribe_inner.append(&retranscribe_lbl);
    retranscribe_inner.append(&retranscribe_arrow);
    let retranscribe_btn = MenuButton::builder()
        .child(&retranscribe_inner)
        .popover(&retranscribe_popover)
        .css_classes(["pill"])
        .tooltip_text(tr(lang, "retranscribe_tip"))
        .build();
    let done_btn = Button::builder()
        .label(tr(lang, "done"))
        .css_classes(["suggested-action", "pill"])
        .build();
    success_btns.append(&copy_again_btn);
    success_btns.append(&open_editor_btn);
    success_btns.append(&retranscribe_btn);
    success_btns.append(&done_btn);
    success_box.append(&success_badge_lbl);
    success_box.append(&success_scroll);
    success_box.append(&success_btns);
    center.append(&success_box);

    // Failure (with RAM-rescue Retry & Save .wav)
    let failure_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(12)
        .halign(Align::Center)
        .valign(Align::Center)
        .visible(false)
        .build();
    let fail_icon = Image::builder()
        .icon_name("dialog-warning-symbolic")
        .pixel_size(36)
        .css_classes(["warning"])
        .build();
    let failure_lbl = Label::builder()
        .wrap(true)
        .justify(Justification::Center)
        .max_width_chars(38)
        .build();
    let failure_model_lbl = Label::builder()
        .css_classes(["dim-label", "caption"])
        .visible(false)
        .build();
    let fail_btns = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .halign(Align::Center)
        .build();
    let retry_btn = Button::builder()
        .label(tr(lang, "retry"))
        .css_classes(["suggested-action", "pill"])
        .build();
    let save_wav_btn = Button::builder()
        .label(tr(lang, "save_wav"))
        .css_classes(["pill"])
        .build();
    let discard_btn = Button::builder()
        .label(tr(lang, "discard"))
        .css_classes(["flat", "pill"])
        .build();
    fail_btns.append(&retry_btn);
    fail_btns.append(&save_wav_btn);
    fail_btns.append(&discard_btn);
    failure_box.append(&fail_icon);
    failure_box.append(&failure_lbl);
    failure_box.append(&failure_model_lbl);
    failure_box.append(&fail_btns);
    center.append(&failure_box);

    root.append(&center);

    // Footer row
    let footer = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .build();
    let autopaste_switch = Switch::builder()
        .valign(Align::Center)
        .active(config.auto_paste)
        .build();
    let autopaste_lbl = Label::builder()
        .label(tr(lang, "auto_paste_short"))
        .css_classes(["dim-label", "caption"])
        .valign(Align::Center)
        .build();
    let footer_spacer = GtkBox::builder().hexpand(true).build();

    let api_dot_lbl = Label::builder().label("●").build();
    let api_label = Label::builder()
        .css_classes(["dim-label", "caption"])
        .build();
    let api_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(5)
        .build();
    api_inner.append(&api_dot_lbl);
    api_inner.append(&api_label);
    let api_status_btn = Button::builder()
        .child(&api_inner)
        .css_classes(["flat"])
        .valign(Align::Center)
        .build();

    let model_popover = Popover::new();
    let model_dot_lbl = Label::builder().label("●").build();
    let model_label = Label::builder()
        .css_classes(["dim-label", "caption"])
        .ellipsize(pango::EllipsizeMode::End)
        .max_width_chars(22)
        .build();
    let model_arrow = Image::builder()
        .icon_name("pan-down-symbolic")
        .pixel_size(12)
        .css_classes(["dim-label"])
        .build();
    let model_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(5)
        .build();
    model_inner.append(&model_dot_lbl);
    model_inner.append(&model_label);
    model_inner.append(&model_arrow);
    let model_menu_btn = MenuButton::builder()
        .child(&model_inner)
        .popover(&model_popover)
        .css_classes(["flat"])
        .valign(Align::Center)
        .visible(false)
        .build();

    footer.append(&autopaste_switch);
    footer.append(&autopaste_lbl);
    footer.append(&footer_spacer);
    footer.append(&api_status_btn);
    footer.append(&model_menu_btn);
    root.append(&footer);

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header_bar);
    toolbar_view.set_content(Some(&root));

    let overlay = Overlay::new();
    overlay.set_child(Some(&backdrop_area));
    overlay.add_overlay(&toolbar_view);
    overlay.set_measure_overlay(&toolbar_view, true);
    window.set_content(Some(&overlay));

    Widgets {
        window,
        title_lbl,
        about_btn,
        settings_btn,
        settings_badge_dot,
        backdrop_area,
        idle_box,
        idle_hint_lbl,
        mic_btn,
        rec_box,
        wave_area,
        timer_lbl,
        warn_lbl,
        stop_btn,
        loading_box,
        loading_spinner,
        loading_lbl,
        loading_model_lbl,
        success_box,
        success_badge_lbl,
        success_text_view,
        copy_again_btn,
        open_editor_btn,
        retranscribe_btn,
        retranscribe_lbl,
        retranscribe_popover,
        done_btn,
        failure_box,
        failure_lbl,
        failure_model_lbl,
        retry_btn,
        save_wav_btn,
        discard_btn,
        autopaste_switch,
        autopaste_lbl,
        hotkey_pill_lbl,
        api_status_btn,
        api_dot_lbl,
        api_label,
        model_menu_btn,
        model_dot_lbl,
        model_label,
        model_popover,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{GeminiMode, GeminiModel, WhisperModel};

    #[test]
    fn resolve_retry_request_preserves_failed_rerun_target_and_mode() {
        let gemini_smart =
            TranscriptionTarget::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Smart);
        let whisper_turbo = TranscriptionTarget::Groq(WhisperModel::WhisperLargeV3Turbo);

        // Failed Re-run (e.g. footer was switched to Whisper before clicking Re-run -> Gemini Smart)
        let failed = Some(RetryContext {
            target: gemini_smart,
            is_rerun: true,
        });
        assert_eq!(
            resolve_retry_request(failed, whisper_turbo),
            RetryContext {
                target: gemini_smart,
                is_rerun: true,
            }
        );

        // Failed initial dictation preserves its target with is_rerun = false
        let failed_initial = Some(RetryContext {
            target: gemini_smart,
            is_rerun: false,
        });
        assert_eq!(
            resolve_retry_request(failed_initial, whisper_turbo),
            RetryContext {
                target: gemini_smart,
                is_rerun: false,
            }
        );

        // Missing retry context falls back to active config target with is_rerun = false
        assert_eq!(
            resolve_retry_request(None, whisper_turbo),
            RetryContext {
                target: whisper_turbo,
                is_rerun: false,
            }
        );
    }

    #[test]
    fn override_retry_target_updates_model_and_preserves_rerun_flag() {
        let gemini_smart =
            TranscriptionTarget::Gemini(GeminiModel::GeminiTranscribe1, GeminiMode::Smart);
        let whisper_turbo = TranscriptionTarget::Groq(WhisperModel::WhisperLargeV3Turbo);

        assert_eq!(
            override_retry_target(
                Some(RetryContext {
                    target: gemini_smart,
                    is_rerun: true,
                }),
                whisper_turbo,
            ),
            Some(RetryContext {
                target: whisper_turbo,
                is_rerun: true,
            })
        );

        assert_eq!(
            override_retry_target(
                Some(RetryContext {
                    target: gemini_smart,
                    is_rerun: false,
                }),
                whisper_turbo,
            ),
            Some(RetryContext {
                target: whisper_turbo,
                is_rerun: false,
            })
        );

        assert_eq!(override_retry_target(None, whisper_turbo), None);
    }
}
