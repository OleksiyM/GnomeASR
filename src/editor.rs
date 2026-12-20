use crate::audio::{self, AudioCapture, MIN_VALID_SAMPLES};
use crate::config::{APP_ID, ApiKeys, Config, GeminiMode, Provider};
use crate::gemini::{self, GeminiTranscriptionRequest, MAX_SOURCE_TEXT_BYTES};
use crate::i18n::tr;
use crate::paste;
use adw::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, DrawingArea, EventControllerKey, Image, Label, MenuButton,
    Orientation, Paned, Popover, ScrolledWindow, Spinner, TextView, ToggleButton, WrapMode, gdk,
    glib, pango,
};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct VoiceEditHistory {
    versions: Vec<String>,
    active_idx: Option<usize>,
    compare_idx: Option<usize>,
    compare_enabled: bool,
}

impl VoiceEditHistory {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn clear(&mut self) {
        self.versions.clear();
        self.active_idx = None;
        self.compare_idx = None;
        self.compare_enabled = false;
    }

    pub fn load_initial(&mut self, text: String) {
        self.clear();
        if !text.trim().is_empty() {
            self.versions.push(text);
            self.active_idx = Some(0);
        }
    }

    /// Snapshots `live_text` if needed before sending a voice request.
    /// Returns `Some(source_text)` for Voice Edit, or `None` for dictating a fresh draft.
    pub fn prepare_for_voice_request(&mut self, live_text: &str) -> Option<String> {
        if live_text.trim().is_empty() {
            return None;
        }
        if self.versions.is_empty() {
            self.versions.push(live_text.to_string());
            self.active_idx = Some(0);
        } else if self
            .active_idx
            .and_then(|i| self.versions.get(i))
            .map(String::as_str)
            != Some(live_text)
        {
            self.versions.push(live_text.to_string());
            self.active_idx = Some(self.versions.len() - 1);
        }
        Some(live_text.to_string())
    }

    /// Appends the model output as a new version (preserving branched history).
    pub fn record_voice_result(&mut self, result_text: String) {
        if self.versions.last().map(String::as_str) != Some(result_text.as_str()) {
            self.versions.push(result_text);
        }
        let new_active = self.versions.len() - 1;
        self.active_idx = Some(new_active);
        if self.compare_enabled {
            self.reconcile_compare_idx();
        }
    }

    pub fn select_version(&mut self, target_idx: usize, live_text: &str) -> Option<&str> {
        if target_idx >= self.versions.len() {
            return None;
        }
        if !live_text.trim().is_empty()
            && self
                .active_idx
                .and_then(|i| self.versions.get(i))
                .map(String::as_str)
                != Some(live_text)
        {
            self.versions.push(live_text.to_string());
        }
        self.active_idx = Some(target_idx);
        if self.compare_enabled {
            self.reconcile_compare_idx();
        }
        self.versions.get(target_idx).map(String::as_str)
    }

    pub fn step_prev(&mut self, live_text: &str) -> Option<&str> {
        let cur = self.active_idx?;
        if cur == 0 {
            return None;
        }
        self.select_version(cur - 1, live_text)
    }

    pub fn step_next(&mut self, live_text: &str) -> Option<&str> {
        let cur = self.active_idx?;
        if cur + 1 >= self.versions.len() {
            return None;
        }
        self.select_version(cur + 1, live_text)
    }

    pub fn set_compare_enabled(&mut self, enabled: bool) {
        if enabled && self.versions.len() >= 2 {
            self.compare_enabled = true;
            self.reconcile_compare_idx();
        } else {
            self.compare_enabled = false;
        }
    }

    pub fn set_compare_idx(&mut self, idx: usize) {
        if idx < self.versions.len() {
            self.compare_idx = Some(idx);
        }
    }

    fn reconcile_compare_idx(&mut self) {
        if self.versions.len() < 2 {
            self.compare_idx = None;
            self.compare_enabled = false;
            return;
        }
        let active = self.active_idx.unwrap_or(self.versions.len() - 1);
        let valid_distinct = self
            .compare_idx
            .is_some_and(|i| i < self.versions.len() && i != active);
        if !valid_distinct {
            self.compare_idx = Some(if active > 0 {
                active - 1
            } else {
                self.versions.len() - 1
            });
        }
    }

    pub fn len(&self) -> usize {
        self.versions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.versions.is_empty()
    }

    pub fn active_idx(&self) -> Option<usize> {
        self.active_idx
    }

    pub fn compare_idx(&self) -> Option<usize> {
        self.compare_idx
    }

    pub fn compare_enabled(&self) -> bool {
        self.compare_enabled && self.versions.len() >= 2
    }

    pub fn can_prev(&self) -> bool {
        self.active_idx.is_some_and(|i| i > 0)
    }

    pub fn can_next(&self) -> bool {
        self.active_idx.is_some_and(|i| i + 1 < self.versions.len())
    }

    pub fn can_compare(&self) -> bool {
        self.versions.len() >= 2
    }

    pub fn versions(&self) -> &[String] {
        &self.versions
    }

    pub fn compare_text(&self) -> Option<&str> {
        if !self.compare_enabled() {
            return None;
        }
        self.compare_idx
            .and_then(|i| self.versions.get(i))
            .map(String::as_str)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EditorState {
    Idle,
    Recording { is_edit: bool },
    Sending { is_edit: bool },
}

pub struct VoiceEditorCallbacks {
    pub on_state_changed: Rc<dyn Fn()>,
    pub on_open_settings: Rc<dyn Fn()>,
    pub on_quit: Rc<dyn Fn()>,
    pub is_hud_busy: Rc<dyn Fn() -> bool>,
}

struct EditorWidgets {
    window: adw::ApplicationWindow,
    title_lbl: Label,
    version_nav_box: GtkBox,
    prev_version_btn: Button,
    version_menu_btn: MenuButton,
    version_menu_lbl: Label,
    version_popover: Popover,
    next_version_btn: Button,
    compare_toggle_btn: ToggleButton,
    compare_btn_lbl: Label,
    settings_btn: Button,

    missing_key_banner: adw::Banner,
    error_banner: GtkBox,
    error_lbl: Label,
    retry_btn: Button,
    dismiss_error_btn: Button,

    paned: Paned,
    compare_box: GtkBox,
    compare_with_lbl: Label,
    compare_menu_lbl: Label,
    compare_popover: Popover,
    compare_text_view: TextView,

    editor_box: GtkBox,
    status_pill_lbl: Label,
    paste_btn: Button,
    clear_btn: Button,
    editor_text_view: TextView,
    _header_size_group: gtk::SizeGroup,

    idle_action_row: GtkBox,
    voice_btn: Button,
    voice_btn_lbl: Label,
    model_caption_lbl: Label,
    copy_btn: Button,
    copy_btn_lbl: Label,

    rec_action_row: GtkBox,
    wave_area: DrawingArea,
    rec_status_lbl: Label,
    timer_lbl: Label,
    apply_btn: Button,
    apply_btn_lbl: Label,
    cancel_rec_btn: Button,

    sending_action_row: GtkBox,
    sending_spinner: Spinner,
    sending_lbl: Label,
    sending_model_lbl: Label,
}

pub struct VoiceEditorController {
    config: Rc<RefCell<Config>>,
    api_keys: Rc<RefCell<ApiKeys>>,
    callbacks: VoiceEditorCallbacks,
    widgets: EditorWidgets,

    history: RefCell<VoiceEditHistory>,
    state: Cell<EditorState>,
    capture: RefCell<Option<AudioCapture>>,
    last_edit_wav: RefCell<Option<Rc<Vec<u8>>>>,
    last_edit_source_text: RefCell<Option<String>>,
    last_error: RefCell<Option<String>>,
    copied: Cell<bool>,
    started_at: Cell<Option<Instant>>,
    anim_phase: Cell<f64>,
    audio_level: Cell<f32>,
    rec_timer_id: RefCell<Option<glib::SourceId>>,

    syncing_text: Cell<bool>,
    syncing_compare_toggle: Cell<bool>,
    widened_for_compare: Cell<bool>,
}

impl VoiceEditorController {
    pub fn build(
        app: &adw::Application,
        config: Rc<RefCell<Config>>,
        api_keys: Rc<RefCell<ApiKeys>>,
        callbacks: VoiceEditorCallbacks,
    ) -> Rc<Self> {
        let widgets = build_editor_window(app, &config.borrow());
        let ctrl = Rc::new(Self {
            config,
            api_keys,
            callbacks,
            widgets,
            history: RefCell::new(VoiceEditHistory::new()),
            state: Cell::new(EditorState::Idle),
            capture: RefCell::new(None),
            last_edit_wav: RefCell::new(None),
            last_edit_source_text: RefCell::new(None),
            last_error: RefCell::new(None),
            copied: Cell::new(false),
            started_at: Cell::new(None),
            anim_phase: Cell::new(0.0),
            audio_level: Cell::new(0.0),
            rec_timer_id: RefCell::new(None),
            syncing_text: Cell::new(false),
            syncing_compare_toggle: Cell::new(false),
            widened_for_compare: Cell::new(false),
        });

        ctrl.wire_signals();
        ctrl.refresh_ui();
        ctrl
    }

    pub fn open(self: &Rc<Self>, initial_text: Option<String>) {
        if let Some(text) = initial_text
            && !self.is_busy()
        {
            self.last_error.borrow_mut().take();
            self.last_edit_wav.borrow_mut().take();
            self.last_edit_source_text.borrow_mut().take();
            self.copied.set(false);
            self.history.borrow_mut().load_initial(text.clone());
            self.set_editor_text(&text);
        }
        self.refresh_ui();
        self.widgets.window.unminimize();
        self.widgets.window.set_visible(true);
        self.widgets.window.present();
    }

    pub fn is_recording(&self) -> bool {
        matches!(self.state.get(), EditorState::Recording { .. })
    }

    pub fn is_busy(&self) -> bool {
        !matches!(self.state.get(), EditorState::Idle)
    }

    pub fn is_warning_window(&self) -> bool {
        if !self.is_recording() {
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

    fn wire_signals(self: &Rc<Self>) {
        // Compact 9-bar Neon Wave visualizer during recording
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
                    let bar_w = 4.0;
                    let gap = 5.0;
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
                        let bh = (5.0 + (h - 6.0) * weight * (0.14 + level * 0.86) * ripple)
                            .clamp(4.0, h - 2.0);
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

        // Settings banner & header button
        {
            let on_open_settings = self.callbacks.on_open_settings.clone();
            self.widgets
                .missing_key_banner
                .connect_button_clicked(move |_| {
                    on_open_settings();
                });
        }
        {
            let on_open_settings = self.callbacks.on_open_settings.clone();
            self.widgets.settings_btn.connect_clicked(move |_| {
                on_open_settings();
            });
        }

        // Error banner controls
        {
            let c = self.clone();
            self.widgets.retry_btn.connect_clicked(move |_| {
                c.retry_last_edit();
            });
        }
        {
            let c = self.clone();
            self.widgets.dismiss_error_btn.connect_clicked(move |_| {
                *c.last_error.borrow_mut() = None;
                c.refresh_ui();
            });
        }

        // Version navigation
        {
            let c = self.clone();
            self.widgets.prev_version_btn.connect_clicked(move |_| {
                let live = c.editor_text();
                let next = c.history.borrow_mut().step_prev(&live).map(str::to_string);
                if let Some(text) = next {
                    c.copied.set(false);
                    c.set_editor_text(&text);
                    c.refresh_ui();
                }
            });
        }
        {
            let c = self.clone();
            self.widgets.next_version_btn.connect_clicked(move |_| {
                let live = c.editor_text();
                let next = c.history.borrow_mut().step_next(&live).map(str::to_string);
                if let Some(text) = next {
                    c.copied.set(false);
                    c.set_editor_text(&text);
                    c.refresh_ui();
                }
            });
        }
        {
            let c = self.clone();
            self.widgets.version_popover.connect_show(move |_| {
                c.populate_version_popover();
            });
        }
        {
            let c = self.clone();
            self.widgets.compare_popover.connect_show(move |_| {
                c.populate_compare_popover();
            });
        }
        {
            let c = self.clone();
            self.widgets.compare_toggle_btn.connect_toggled(move |btn| {
                if c.syncing_compare_toggle.get() {
                    return;
                }
                let want = btn.is_active();
                c.history.borrow_mut().set_compare_enabled(want);
                let now_enabled = c.history.borrow().compare_enabled();
                if now_enabled && !c.widened_for_compare.get() {
                    let cur_w = c.widgets.window.width();
                    let cur_h = c.widgets.window.height().max(500);
                    if cur_w < 880 {
                        c.widgets.window.set_default_size(940, cur_h);
                        c.widgets.paned.set_position(450);
                        c.widened_for_compare.set(true);
                    } else {
                        c.widgets.paned.set_position(cur_w / 2);
                    }
                }
                c.refresh_ui();
            });
        }

        // Editor text changes
        {
            let weak = Rc::downgrade(self);
            self.widgets
                .editor_text_view
                .buffer()
                .connect_changed(move |_| {
                    let Some(c) = weak.upgrade() else {
                        return;
                    };
                    if c.syncing_text.get() {
                        return;
                    }
                    c.copied.set(false);
                    c.refresh_ui();
                });
        }

        // Paste / Clear / Copy
        {
            let c = self.clone();
            self.widgets.paste_btn.connect_clicked(move |_| {
                let Some(display) = gdk::Display::default() else {
                    return;
                };
                let clipboard = display.clipboard();
                let c2 = c.clone();
                glib::spawn_future_local(async move {
                    if let Ok(Some(text)) = clipboard.read_text_future().await
                        && !text.is_empty()
                    {
                        let buf = c2.widgets.editor_text_view.buffer();
                        buf.insert_at_cursor(&text);
                        c2.widgets.editor_text_view.grab_focus();
                    }
                });
            });
        }
        {
            let c = self.clone();
            self.widgets.clear_btn.connect_clicked(move |_| {
                if c.is_busy() {
                    return;
                }
                c.history.borrow_mut().clear();
                *c.last_error.borrow_mut() = None;
                *c.last_edit_wav.borrow_mut() = None;
                *c.last_edit_source_text.borrow_mut() = None;
                c.copied.set(false);
                c.widened_for_compare.set(false);
                c.set_editor_text("");
                c.refresh_ui();
            });
        }
        {
            let c = self.clone();
            self.widgets.copy_btn.connect_clicked(move |_| {
                let text = c.editor_text();
                if text.trim().is_empty() {
                    return;
                }
                paste::copy_to_clipboard(&text);
                c.copied.set(true);
                c.refresh_ui();
            });
        }

        // Voice action buttons
        {
            let c = self.clone();
            self.widgets.voice_btn.connect_clicked(move |_| {
                c.start_recording();
            });
        }
        {
            let c = self.clone();
            self.widgets.apply_btn.connect_clicked(move |_| {
                c.stop_recording_and_apply();
            });
        }
        {
            let c = self.clone();
            self.widgets.cancel_rec_btn.connect_clicked(move |_| {
                c.cancel_recording();
            });
        }

        // Window lifecycle & shortcuts
        {
            let c = self.clone();
            self.widgets.window.connect_close_request(move |win| {
                if c.is_recording() {
                    c.cancel_recording();
                }
                win.set_visible(false);
                glib::Propagation::Stop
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
                if keyval == gdk::Key::Escape {
                    if c.is_recording() {
                        c.cancel_recording();
                    } else {
                        c.widgets.window.set_visible(false);
                    }
                    return glib::Propagation::Stop;
                }
                if ctrl_held && keyval == gdk::Key::w {
                    if c.is_recording() {
                        c.cancel_recording();
                    }
                    c.widgets.window.set_visible(false);
                    return glib::Propagation::Stop;
                }
                if ctrl_held && keyval == gdk::Key::q {
                    (c.callbacks.on_quit)();
                    return glib::Propagation::Stop;
                }
                glib::Propagation::Proceed
            });
            self.widgets.window.add_controller(key_ctrl);
        }
    }

    fn editor_text(&self) -> String {
        let buf = self.widgets.editor_text_view.buffer();
        buf.text(&buf.start_iter(), &buf.end_iter(), false)
            .to_string()
    }

    fn set_editor_text(&self, text: &str) {
        let buf = self.widgets.editor_text_view.buffer();
        let cur = buf.text(&buf.start_iter(), &buf.end_iter(), false);
        if cur.as_str() != text {
            self.syncing_text.set(true);
            buf.set_text(text);
            self.syncing_text.set(false);
        }
    }

    fn start_recording(self: &Rc<Self>) {
        if self.is_busy() || (self.callbacks.is_hud_busy)() {
            return;
        }
        let lang = self.config.borrow().ui_language;
        if !self.api_keys.borrow().has_key(Provider::Gemini) {
            *self.last_error.borrow_mut() = Some(tr(lang, "missing_api_key_gemini").to_string());
            self.refresh_ui();
            return;
        }
        let live_text = self.editor_text();
        if live_text.len() > MAX_SOURCE_TEXT_BYTES {
            *self.last_error.borrow_mut() = Some(tr(lang, "voice_editor_too_large").to_string());
            self.refresh_ui();
            return;
        }

        let is_edit = !live_text.trim().is_empty();
        let max_secs = self.config.borrow().max_recording_secs;
        match AudioCapture::start(max_secs) {
            Ok(cap) => {
                *self.capture.borrow_mut() = Some(cap);
                *self.last_error.borrow_mut() = None;
                self.started_at.set(Some(Instant::now()));
                self.audio_level.set(0.0);
                self.state.set(EditorState::Recording { is_edit });
                self.start_recording_timer();
                self.refresh_ui();
                (self.callbacks.on_state_changed)();
            }
            Err(err) => {
                *self.last_error.borrow_mut() = Some(format!("{}: {err}", tr(lang, "mic_busy")));
                self.refresh_ui();
            }
        }
    }

    fn start_recording_timer(self: &Rc<Self>) {
        self.cancel_timer();
        let weak = Rc::downgrade(self);
        let id = glib::timeout_add_local(Duration::from_millis(33), move || {
            let Some(ctrl) = weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            if !ctrl.is_recording() {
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
                ctrl.stop_recording_and_apply();
                return glib::ControlFlow::Break;
            }

            ctrl.update_timer_label(elapsed, max_secs);
            if ctrl.widgets.window.is_visible() {
                ctrl.widgets.wave_area.queue_draw();
            }
            (ctrl.callbacks.on_state_changed)();
            glib::ControlFlow::Continue
        });
        *self.rec_timer_id.borrow_mut() = Some(id);
    }

    pub fn stop_recording_and_apply(self: &Rc<Self>) {
        if !self.is_recording() {
            return;
        }
        self.cancel_timer();
        let cap = self.capture.borrow_mut().take();
        self.started_at.set(None);
        self.audio_level.set(0.0);

        let Some(cap) = cap else {
            self.state.set(EditorState::Idle);
            self.refresh_ui();
            (self.callbacks.on_state_changed)();
            return;
        };

        let samples = match cap.stop() {
            Ok(s) => s,
            Err(err) => {
                *self.last_error.borrow_mut() = Some(err);
                self.state.set(EditorState::Idle);
                self.refresh_ui();
                (self.callbacks.on_state_changed)();
                return;
            }
        };

        let lang = self.config.borrow().ui_language;
        if samples.len() < MIN_VALID_SAMPLES {
            *self.last_error.borrow_mut() = Some(tr(lang, "too_short").to_string());
            self.state.set(EditorState::Idle);
            self.refresh_ui();
            (self.callbacks.on_state_changed)();
            return;
        }

        let live_text = self.editor_text();
        let source_text = self
            .history
            .borrow_mut()
            .prepare_for_voice_request(&live_text);
        let wav = Rc::new(audio::encode_wav_mono_16khz(&samples));
        *self.last_edit_wav.borrow_mut() = Some(wav.clone());
        *self.last_edit_source_text.borrow_mut() = source_text.clone();
        self.send_voice_request(wav, source_text);
    }

    pub fn cancel_recording(&self) {
        if !self.is_recording() {
            return;
        }
        self.cancel_timer();
        *self.capture.borrow_mut() = None;
        self.started_at.set(None);
        self.audio_level.set(0.0);
        self.state.set(EditorState::Idle);
        self.refresh_ui();
        (self.callbacks.on_state_changed)();
    }

    fn retry_last_edit(self: &Rc<Self>) {
        if self.is_busy() {
            return;
        }
        let Some(wav) = self.last_edit_wav.borrow().clone() else {
            return;
        };
        let source_text = self.last_edit_source_text.borrow().clone();
        self.send_voice_request(wav, source_text);
    }

    fn send_voice_request(self: &Rc<Self>, wav: Rc<Vec<u8>>, source_text: Option<String>) {
        let is_edit = source_text.is_some();
        *self.last_error.borrow_mut() = None;
        self.state.set(EditorState::Sending { is_edit });
        self.refresh_ui();
        (self.callbacks.on_state_changed)();

        let c = self.clone();
        glib::spawn_future_local(async move {
            let (model, language, custom_vocabulary, ui_lang) = {
                let cfg = c.config.borrow();
                (
                    cfg.gemini_model,
                    cfg.language,
                    cfg.custom_vocabulary.clone(),
                    cfg.ui_language,
                )
            };
            let api_key = c
                .api_keys
                .borrow()
                .for_provider(Provider::Gemini)
                .to_string();

            let res = gemini::transcribe_wav(GeminiTranscriptionRequest {
                wav_bytes: &wav,
                api_key: &api_key,
                model,
                mode: GeminiMode::Smart,
                language,
                custom_vocabulary: &custom_vocabulary,
                source_text: source_text.as_deref(),
            })
            .await;

            c.state.set(EditorState::Idle);

            match res {
                Ok(result_text) => {
                    *c.last_error.borrow_mut() = None;
                    *c.last_edit_wav.borrow_mut() = None;
                    *c.last_edit_source_text.borrow_mut() = None;
                    c.history
                        .borrow_mut()
                        .record_voice_result(result_text.clone());
                    c.set_editor_text(&result_text);
                    if c.widgets.window.is_active() {
                        paste::copy_to_clipboard(&result_text);
                        c.copied.set(true);
                    } else {
                        c.copied.set(false);
                    }
                }
                Err(err) => {
                    let msg = if err.contains("64 KiB") {
                        tr(ui_lang, "voice_editor_too_large").to_string()
                    } else {
                        err
                    };
                    *c.last_error.borrow_mut() = Some(msg);
                }
            }
            c.refresh_ui();
            (c.callbacks.on_state_changed)();
        });
    }

    fn cancel_timer(&self) {
        if let Some(id) = self.rec_timer_id.borrow_mut().take() {
            id.remove();
        }
    }

    fn update_timer_label(&self, elapsed: u32, max_secs: u32) {
        let mins = elapsed / 60;
        let secs = elapsed % 60;
        self.widgets
            .timer_lbl
            .set_label(&format!("{mins:02}:{secs:02}"));
        let left = max_secs.saturating_sub(elapsed);
        if left <= 30 {
            self.widgets.timer_lbl.add_css_class("asr-timer-warn");
        } else {
            self.widgets.timer_lbl.remove_css_class("asr-timer-warn");
        }
    }

    fn version_label(idx: usize, lang: crate::config::UiLanguage) -> String {
        if idx == 0 {
            format!("v0 · {}", tr(lang, "voice_editor_original"))
        } else {
            format!("v{idx}")
        }
    }

    fn populate_version_popover(self: &Rc<Self>) {
        let lang = self.config.borrow().ui_language;
        let (total, active_idx) = {
            let h = self.history.borrow();
            (h.len(), h.active_idx())
        };
        let box_root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(4)
            .margin_end(4)
            .build();

        for idx in 0..total {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(10)
                .build();
            let lbl = Label::builder()
                .label(Self::version_label(idx, lang))
                .hexpand(true)
                .xalign(0.0)
                .build();
            let check = Image::builder()
                .icon_name("object-select-symbolic")
                .pixel_size(14)
                .opacity(if active_idx == Some(idx) { 1.0 } else { 0.0 })
                .build();
            row.append(&lbl);
            row.append(&check);

            let btn = Button::builder()
                .child(&row)
                .css_classes(["flat", "asr-popover-btn"])
                .build();
            let c = self.clone();
            btn.connect_clicked(move |_| {
                c.widgets.version_popover.popdown();
                let live = c.editor_text();
                let selected = c
                    .history
                    .borrow_mut()
                    .select_version(idx, &live)
                    .map(str::to_string);
                if let Some(text) = selected {
                    c.copied.set(false);
                    c.set_editor_text(&text);
                    c.refresh_ui();
                }
            });
            box_root.append(&btn);
        }

        self.widgets.version_popover.set_child(Some(&box_root));
    }

    fn populate_compare_popover(self: &Rc<Self>) {
        let lang = self.config.borrow().ui_language;
        let (total, compare_idx) = {
            let h = self.history.borrow();
            (h.len(), h.compare_idx())
        };
        let box_root = GtkBox::builder()
            .orientation(Orientation::Vertical)
            .spacing(2)
            .margin_top(4)
            .margin_bottom(4)
            .margin_start(4)
            .margin_end(4)
            .build();

        for idx in 0..total {
            let row = GtkBox::builder()
                .orientation(Orientation::Horizontal)
                .spacing(10)
                .build();
            let lbl = Label::builder()
                .label(Self::version_label(idx, lang))
                .hexpand(true)
                .xalign(0.0)
                .build();
            let check = Image::builder()
                .icon_name("object-select-symbolic")
                .pixel_size(14)
                .opacity(if compare_idx == Some(idx) { 1.0 } else { 0.0 })
                .build();
            row.append(&lbl);
            row.append(&check);

            let btn = Button::builder()
                .child(&row)
                .css_classes(["flat", "asr-popover-btn"])
                .build();
            let c = self.clone();
            btn.connect_clicked(move |_| {
                c.widgets.compare_popover.popdown();
                c.history.borrow_mut().set_compare_idx(idx);
                c.refresh_ui();
            });
            box_root.append(&btn);
        }

        self.widgets.compare_popover.set_child(Some(&box_root));
    }

    pub fn refresh_ui(&self) {
        let (lang, gemini_model, max_secs) = {
            let cfg = self.config.borrow();
            (cfg.ui_language, cfg.gemini_model, cfg.max_recording_secs)
        };
        let has_gemini = self.api_keys.borrow().has_key(Provider::Gemini);
        let hud_busy = (self.callbacks.is_hud_busy)();
        let state = self.state.get();
        let is_busy = !matches!(state, EditorState::Idle);
        let live_text = self.editor_text();
        let has_text = !live_text.trim().is_empty();
        let too_large = live_text.len() > MAX_SOURCE_TEXT_BYTES;

        self.widgets
            .window
            .set_title(Some(tr(lang, "voice_editor_title")));
        self.widgets
            .title_lbl
            .set_label(tr(lang, "voice_editor_title"));
        self.widgets
            .settings_btn
            .set_tooltip_text(Some(tr(lang, "settings_title")));

        self.widgets
            .missing_key_banner
            .set_title(tr(lang, "voice_editor_needs_gemini_key"));
        self.widgets
            .missing_key_banner
            .set_button_label(Some(tr(lang, "voice_editor_open_settings")));
        self.widgets.missing_key_banner.set_revealed(!has_gemini);

        // Error banner
        if let Some(err) = self.last_error.borrow().as_deref() {
            self.widgets.error_lbl.set_label(err);
            self.widgets.retry_btn.set_label(tr(lang, "retry"));
            self.widgets
                .retry_btn
                .set_visible(self.last_edit_wav.borrow().is_some() && !is_busy);
            self.widgets.error_banner.set_visible(true);
        } else {
            self.widgets.error_banner.set_visible(false);
        }

        // Version navigation & compare pane
        let (ver_len, active_idx, compare_idx, can_prev, can_next, can_compare, compare_enabled) = {
            let h = self.history.borrow();
            (
                h.len(),
                h.active_idx(),
                h.compare_idx(),
                h.can_prev(),
                h.can_next(),
                h.can_compare(),
                h.compare_enabled(),
            )
        };
        self.widgets.version_nav_box.set_visible(ver_len >= 1);
        self.widgets
            .prev_version_btn
            .set_sensitive(can_prev && !is_busy);
        self.widgets
            .next_version_btn
            .set_sensitive(can_next && !is_busy);
        self.widgets
            .prev_version_btn
            .set_tooltip_text(Some(tr(lang, "voice_editor_prev_version_tip")));
        self.widgets
            .next_version_btn
            .set_tooltip_text(Some(tr(lang, "voice_editor_next_version_tip")));
        self.widgets
            .version_menu_btn
            .set_sensitive(ver_len >= 2 && !is_busy);
        self.widgets
            .version_menu_btn
            .set_tooltip_text(Some(tr(lang, "voice_editor_select_version_tip")));
        if let Some(idx) = active_idx {
            let text = if ver_len == 1 && idx == 0 {
                Self::version_label(0, lang)
            } else {
                format!("v{idx} / v{}", ver_len.saturating_sub(1))
            };
            self.widgets.version_menu_lbl.set_label(&text);
        }

        self.widgets
            .compare_btn_lbl
            .set_label(tr(lang, "voice_editor_compare"));
        self.widgets.compare_toggle_btn.set_sensitive(can_compare);
        self.syncing_compare_toggle.set(true);
        self.widgets.compare_toggle_btn.set_active(compare_enabled);
        self.syncing_compare_toggle.set(false);

        self.widgets.compare_box.set_visible(compare_enabled);
        self.widgets
            .editor_box
            .set_margin_start(if compare_enabled { 10 } else { 0 });
        if compare_enabled {
            self.widgets
                .compare_with_lbl
                .set_label(tr(lang, "voice_editor_compare_with"));
            if let Some(cidx) = compare_idx {
                self.widgets
                    .compare_menu_lbl
                    .set_label(&Self::version_label(cidx, lang));
            }
            let compare_text = self
                .history
                .borrow()
                .compare_text()
                .unwrap_or("")
                .to_string();
            let cbuf = self.widgets.compare_text_view.buffer();
            let cur = cbuf.text(&cbuf.start_iter(), &cbuf.end_iter(), false);
            if cur.as_str() != compare_text.as_str() {
                cbuf.set_text(&compare_text);
            }
        }

        // Editor header pill & buttons
        self.widgets.status_pill_lbl.remove_css_class("success");
        self.widgets.status_pill_lbl.remove_css_class("warning");
        if too_large {
            self.widgets.status_pill_lbl.add_css_class("warning");
            self.widgets
                .status_pill_lbl
                .set_label(tr(lang, "voice_editor_too_large"));
        } else if self.copied.get() {
            self.widgets.status_pill_lbl.add_css_class("success");
            self.widgets
                .status_pill_lbl
                .set_label(tr(lang, "success_copied"));
        } else if let Some(idx) = active_idx {
            self.widgets
                .status_pill_lbl
                .set_label(&Self::version_label(idx, lang));
        } else {
            self.widgets
                .status_pill_lbl
                .set_label(tr(lang, "voice_editor_draft"));
        }

        self.widgets.editor_text_view.set_editable(!is_busy);
        self.widgets.paste_btn.set_sensitive(!is_busy);
        self.widgets
            .paste_btn
            .set_tooltip_text(Some(tr(lang, "voice_editor_paste_tip")));
        self.widgets
            .clear_btn
            .set_sensitive(!is_busy && (has_text || ver_len > 0));
        self.widgets
            .clear_btn
            .set_tooltip_text(Some(tr(lang, "voice_editor_clear_tip")));

        // Bottom action rows
        self.widgets.idle_action_row.set_visible(false);
        self.widgets.rec_action_row.set_visible(false);
        self.widgets.sending_action_row.set_visible(false);
        self.widgets.sending_spinner.stop();

        let model_label = format!("{} · Smart", gemini_model.display_name());

        match state {
            EditorState::Idle => {
                self.widgets.idle_action_row.set_visible(true);
                self.widgets.voice_btn_lbl.set_label(if has_text {
                    tr(lang, "voice_editor_edit")
                } else {
                    tr(lang, "voice_editor_dictate")
                });
                let can_record = has_gemini && !hud_busy && !too_large;
                self.widgets.voice_btn.set_sensitive(can_record);
                let tooltip = if !has_gemini {
                    Some(tr(lang, "voice_editor_needs_gemini_key"))
                } else if hud_busy {
                    Some(tr(lang, "voice_editor_hud_busy"))
                } else if too_large {
                    Some(tr(lang, "voice_editor_too_large"))
                } else {
                    None
                };
                self.widgets.voice_btn.set_tooltip_text(tooltip);
                self.widgets.model_caption_lbl.set_label(&model_label);
                self.widgets.copy_btn.set_sensitive(has_text);
                self.widgets.copy_btn_lbl.set_label(if self.copied.get() {
                    tr(lang, "copied_btn")
                } else {
                    tr(lang, "copy")
                });
            }
            EditorState::Recording { is_edit } => {
                self.widgets.rec_action_row.set_visible(true);
                self.widgets.rec_status_lbl.set_label(if is_edit {
                    tr(lang, "voice_editor_recording_edit")
                } else {
                    tr(lang, "voice_editor_recording_dictate")
                });
                self.widgets
                    .apply_btn_lbl
                    .set_label(tr(lang, "voice_editor_apply"));
                self.widgets
                    .cancel_rec_btn
                    .set_label(tr(lang, "voice_editor_cancel"));
                let elapsed = self
                    .started_at
                    .get()
                    .map(|t| t.elapsed().as_secs())
                    .unwrap_or(0) as u32;
                self.update_timer_label(elapsed, max_secs);
            }
            EditorState::Sending { is_edit } => {
                self.widgets.sending_action_row.set_visible(true);
                self.widgets.sending_spinner.start();
                self.widgets.sending_lbl.set_label(if is_edit {
                    tr(lang, "voice_editor_applying")
                } else {
                    tr(lang, "transcribing")
                });
                self.widgets.sending_model_lbl.set_label(&model_label);
            }
        }
    }
}

fn build_editor_window(app: &adw::Application, config: &Config) -> EditorWidgets {
    let lang = config.ui_language;

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title(tr(lang, "voice_editor_title"))
        .default_width(680)
        .default_height(500)
        .resizable(true)
        .hide_on_close(true)
        .build();
    window.set_icon_name(Some(APP_ID));

    let header_bar = adw::HeaderBar::new();

    let title_box = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .valign(Align::Center)
        .build();
    let title_icon = Image::builder()
        .icon_name("document-edit-symbolic")
        .pixel_size(16)
        .build();
    let title_lbl = Label::builder()
        .label(tr(lang, "voice_editor_title"))
        .css_classes(["asr-header-brand"])
        .build();
    title_box.append(&title_icon);
    title_box.append(&title_lbl);
    header_bar.pack_start(&title_box);

    // Center version navigator
    let version_nav_box = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(2)
        .valign(Align::Center)
        .visible(false)
        .build();
    let prev_version_btn = Button::builder()
        .icon_name("go-previous-symbolic")
        .css_classes(["flat", "circular"])
        .build();
    let version_popover = Popover::new();
    let version_menu_lbl = Label::builder().css_classes(["caption", "heading"]).build();
    let version_arrow = Image::builder()
        .icon_name("pan-down-symbolic")
        .pixel_size(12)
        .build();
    let version_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(4)
        .build();
    version_inner.append(&version_menu_lbl);
    version_inner.append(&version_arrow);
    let version_menu_btn = MenuButton::builder()
        .child(&version_inner)
        .popover(&version_popover)
        .css_classes(["flat"])
        .build();
    let next_version_btn = Button::builder()
        .icon_name("go-next-symbolic")
        .css_classes(["flat", "circular"])
        .build();
    version_nav_box.append(&prev_version_btn);
    version_nav_box.append(&version_menu_btn);
    version_nav_box.append(&next_version_btn);
    header_bar.set_title_widget(Some(&version_nav_box));

    let compare_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let compare_icon = Image::builder()
        .icon_name("view-dual-symbolic")
        .pixel_size(15)
        .build();
    let compare_btn_lbl = Label::builder()
        .label(tr(lang, "voice_editor_compare"))
        .build();
    compare_inner.append(&compare_icon);
    compare_inner.append(&compare_btn_lbl);
    let compare_toggle_btn = ToggleButton::builder()
        .child(&compare_inner)
        .css_classes(["flat"])
        .valign(Align::Center)
        .sensitive(false)
        .build();
    let settings_btn = Button::builder()
        .icon_name("emblem-system-symbolic")
        .css_classes(["flat", "circular"])
        .build();
    header_bar.pack_end(&settings_btn);
    header_bar.pack_end(&compare_toggle_btn);

    let missing_key_banner = adw::Banner::builder()
        .title(tr(lang, "voice_editor_needs_gemini_key"))
        .button_label(tr(lang, "voice_editor_open_settings"))
        .revealed(false)
        .build();

    let error_banner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .margin_top(8)
        .margin_start(14)
        .margin_end(14)
        .css_classes(["card"])
        .visible(false)
        .build();
    let error_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(8)
        .margin_top(8)
        .margin_bottom(8)
        .margin_start(12)
        .margin_end(8)
        .hexpand(true)
        .build();
    let error_icon = Image::builder()
        .icon_name("dialog-warning-symbolic")
        .pixel_size(16)
        .css_classes(["warning"])
        .build();
    let error_lbl = Label::builder()
        .wrap(true)
        .xalign(0.0)
        .hexpand(true)
        .css_classes(["caption"])
        .build();
    let retry_btn = Button::builder()
        .label(tr(lang, "retry"))
        .css_classes(["suggested-action", "pill"])
        .valign(Align::Center)
        .build();
    let dismiss_error_btn = Button::builder()
        .icon_name("window-close-symbolic")
        .css_classes(["flat", "circular"])
        .valign(Align::Center)
        .build();
    error_inner.append(&error_icon);
    error_inner.append(&error_lbl);
    error_inner.append(&retry_btn);
    error_inner.append(&dismiss_error_btn);
    error_banner.append(&error_inner);

    // Compare (left read-only) pane
    let compare_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6)
        .margin_end(10)
        .visible(false)
        .build();
    let compare_header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let compare_with_lbl = Label::builder()
        .label(tr(lang, "voice_editor_compare_with"))
        .css_classes(["dim-label", "caption"])
        .valign(Align::Center)
        .build();
    let compare_popover = Popover::new();
    let compare_menu_lbl = Label::builder().css_classes(["caption"]).build();
    let compare_arrow = Image::builder()
        .icon_name("pan-down-symbolic")
        .pixel_size(12)
        .build();
    let compare_menu_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(4)
        .build();
    compare_menu_inner.append(&compare_menu_lbl);
    compare_menu_inner.append(&compare_arrow);
    let compare_menu_btn = MenuButton::builder()
        .child(&compare_menu_inner)
        .popover(&compare_popover)
        .css_classes(["flat"])
        .valign(Align::Center)
        .build();
    compare_header.append(&compare_with_lbl);
    compare_header.append(&compare_menu_btn);

    let compare_text_view = TextView::builder()
        .wrap_mode(WrapMode::WordChar)
        .editable(false)
        .cursor_visible(false)
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(14)
        .right_margin(14)
        .css_classes(["asr-transcript-view"])
        .build();
    let compare_scroll = ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["asr-transcript-card"])
        .child(&compare_text_view)
        .build();
    compare_box.append(&compare_header);
    compare_box.append(&compare_scroll);

    // Main editor (right / single) pane
    let editor_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6)
        .build();
    let editor_header = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let status_pill_lbl = Label::builder()
        .label(tr(lang, "voice_editor_draft"))
        .css_classes(["asr-status-pill"])
        .valign(Align::Center)
        .build();
    let editor_header_spacer = GtkBox::builder().hexpand(true).build();
    let paste_btn = Button::builder()
        .icon_name("edit-paste-symbolic")
        .css_classes(["flat", "circular"])
        .tooltip_text(tr(lang, "voice_editor_paste_tip"))
        .build();
    let clear_btn = Button::builder()
        .icon_name("edit-clear-all-symbolic")
        .css_classes(["flat", "circular"])
        .tooltip_text(tr(lang, "voice_editor_clear_tip"))
        .build();
    editor_header.append(&status_pill_lbl);
    editor_header.append(&editor_header_spacer);
    editor_header.append(&paste_btn);
    editor_header.append(&clear_btn);

    let editor_text_view = TextView::builder()
        .wrap_mode(WrapMode::WordChar)
        .editable(true)
        .accepts_tab(false)
        .top_margin(12)
        .bottom_margin(12)
        .left_margin(14)
        .right_margin(14)
        .css_classes(["asr-transcript-view"])
        .build();
    let editor_scroll = ScrolledWindow::builder()
        .vexpand(true)
        .hexpand(true)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["asr-transcript-card"])
        .child(&editor_text_view)
        .build();
    editor_box.append(&editor_header);
    editor_box.append(&editor_scroll);

    let header_size_group = gtk::SizeGroup::new(gtk::SizeGroupMode::Vertical);
    header_size_group.add_widget(&compare_header);
    header_size_group.add_widget(&editor_header);

    let paned = Paned::builder()
        .orientation(Orientation::Horizontal)
        .wide_handle(false)
        .vexpand(true)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(14)
        .margin_end(14)
        .start_child(&compare_box)
        .end_child(&editor_box)
        .resize_start_child(true)
        .resize_end_child(true)
        .shrink_start_child(false)
        .shrink_end_child(false)
        .build();

    // Bottom action bar
    let footer = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .margin_top(2)
        .margin_bottom(12)
        .margin_start(14)
        .margin_end(14)
        .build();

    let idle_action_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(10)
        .valign(Align::Center)
        .build();
    let voice_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let voice_icon = Image::builder()
        .icon_name("audio-input-microphone-symbolic")
        .pixel_size(16)
        .build();
    let voice_btn_lbl = Label::builder()
        .label(tr(lang, "voice_editor_dictate"))
        .build();
    voice_inner.append(&voice_icon);
    voice_inner.append(&voice_btn_lbl);
    let voice_btn = Button::builder()
        .child(&voice_inner)
        .css_classes(["asr-voice-edit-btn", "pill"])
        .build();
    let model_caption_lbl = Label::builder()
        .css_classes(["dim-label", "caption"])
        .ellipsize(pango::EllipsizeMode::End)
        .build();
    let footer_spacer = GtkBox::builder().hexpand(true).build();
    let copy_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let copy_icon = Image::builder()
        .icon_name("edit-copy-symbolic")
        .pixel_size(15)
        .build();
    let copy_btn_lbl = Label::builder().label(tr(lang, "copy")).build();
    copy_inner.append(&copy_icon);
    copy_inner.append(&copy_btn_lbl);
    let copy_btn = Button::builder()
        .child(&copy_inner)
        .css_classes(["pill"])
        .build();
    idle_action_row.append(&voice_btn);
    idle_action_row.append(&model_caption_lbl);
    idle_action_row.append(&footer_spacer);
    idle_action_row.append(&copy_btn);

    let rec_action_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(10)
        .valign(Align::Center)
        .visible(false)
        .build();
    let wave_area = DrawingArea::builder()
        .content_width(96)
        .content_height(30)
        .valign(Align::Center)
        .build();
    let rec_status_lbl = Label::builder()
        .css_classes(["heading"])
        .ellipsize(pango::EllipsizeMode::End)
        .build();
    let timer_lbl = Label::builder()
        .label("00:00")
        .css_classes(["asr-timer"])
        .build();
    let rec_spacer = GtkBox::builder().hexpand(true).build();
    let apply_inner = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .build();
    let apply_icon = Image::builder()
        .icon_name("media-playback-stop-symbolic")
        .pixel_size(14)
        .build();
    let apply_btn_lbl = Label::builder()
        .label(tr(lang, "voice_editor_apply"))
        .build();
    apply_inner.append(&apply_icon);
    apply_inner.append(&apply_btn_lbl);
    let apply_btn = Button::builder()
        .child(&apply_inner)
        .css_classes(["destructive-action", "pill"])
        .build();
    let cancel_rec_btn = Button::builder()
        .label(tr(lang, "voice_editor_cancel"))
        .css_classes(["flat", "pill"])
        .build();
    rec_action_row.append(&wave_area);
    rec_action_row.append(&rec_status_lbl);
    rec_action_row.append(&timer_lbl);
    rec_action_row.append(&rec_spacer);
    rec_action_row.append(&cancel_rec_btn);
    rec_action_row.append(&apply_btn);

    let sending_action_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(10)
        .valign(Align::Center)
        .visible(false)
        .build();
    let sending_spinner = Spinner::builder()
        .width_request(20)
        .height_request(20)
        .build();
    let sending_lbl = Label::builder().css_classes(["heading"]).build();
    let sending_spacer = GtkBox::builder().hexpand(true).build();
    let sending_model_lbl = Label::builder()
        .css_classes(["dim-label", "caption"])
        .build();
    sending_action_row.append(&sending_spinner);
    sending_action_row.append(&sending_lbl);
    sending_action_row.append(&sending_spacer);
    sending_action_row.append(&sending_model_lbl);

    footer.append(&idle_action_row);
    footer.append(&rec_action_row);
    footer.append(&sending_action_row);

    let content = GtkBox::builder().orientation(Orientation::Vertical).build();
    content.append(&missing_key_banner);
    content.append(&error_banner);
    content.append(&paned);
    content.append(&footer);

    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header_bar);
    toolbar_view.set_content(Some(&content));
    window.set_content(Some(&toolbar_view));

    EditorWidgets {
        window,
        title_lbl,
        version_nav_box,
        prev_version_btn,
        version_menu_btn,
        version_menu_lbl,
        version_popover,
        next_version_btn,
        compare_toggle_btn,
        compare_btn_lbl,
        settings_btn,
        missing_key_banner,
        error_banner,
        error_lbl,
        retry_btn,
        dismiss_error_btn,
        paned,
        compare_box,
        compare_with_lbl,
        compare_menu_lbl,
        compare_popover,
        compare_text_view,
        editor_box,
        status_pill_lbl,
        paste_btn,
        clear_btn,
        editor_text_view,
        _header_size_group: header_size_group,
        idle_action_row,
        voice_btn,
        voice_btn_lbl,
        model_caption_lbl,
        copy_btn,
        copy_btn_lbl,
        rec_action_row,
        wave_area,
        rec_status_lbl,
        timer_lbl,
        apply_btn,
        apply_btn_lbl,
        cancel_rec_btn,
        sending_action_row,
        sending_spinner,
        sending_lbl,
        sending_model_lbl,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dictate_from_empty_does_not_create_empty_snapshot() {
        let mut h = VoiceEditHistory::new();
        assert_eq!(h.prepare_for_voice_request("   "), None);
        assert!(h.is_empty());
        assert!(!h.can_compare());

        h.record_voice_result("First draft.".to_string());
        assert_eq!(h.len(), 1);
        assert_eq!(h.active_idx(), Some(0));
        assert_eq!(h.versions(), &["First draft."]);
        assert!(!h.can_compare());
    }

    #[test]
    fn multi_turn_edits_and_branching_preserve_all_versions() {
        let mut h = VoiceEditHistory::new();
        assert_eq!(
            h.prepare_for_voice_request("Original text"),
            Some("Original text".to_string())
        );
        h.record_voice_result("Edited v1".to_string());
        assert_eq!(h.len(), 2);
        assert_eq!(h.active_idx(), Some(1));

        assert_eq!(
            h.prepare_for_voice_request("Edited v1"),
            Some("Edited v1".to_string())
        );
        h.record_voice_result("Edited v2".to_string());
        assert_eq!(h.len(), 3);
        assert_eq!(h.active_idx(), Some(2));
        assert!(!h.can_next());
        assert!(h.can_prev());

        // Step back to v1 and branch with a new edit — v2 must stay intact
        assert_eq!(h.step_prev("Edited v2"), Some("Edited v1"));
        assert_eq!(h.active_idx(), Some(1));
        assert_eq!(
            h.prepare_for_voice_request("Edited v1"),
            Some("Edited v1".to_string())
        );
        h.record_voice_result("Branched v3".to_string());
        assert_eq!(
            h.versions(),
            &["Original text", "Edited v1", "Edited v2", "Branched v3"]
        );
        assert_eq!(h.active_idx(), Some(3));
    }

    #[test]
    fn manual_edits_are_auto_snapshotted_without_mutating_original() {
        let mut h = VoiceEditHistory::new();
        h.load_initial("Original".to_string());

        // Manual edit before voice edit
        assert_eq!(
            h.prepare_for_voice_request("Original + manual"),
            Some("Original + manual".to_string())
        );
        h.record_voice_result("AI polished".to_string());
        assert_eq!(
            h.versions(),
            &["Original", "Original + manual", "AI polished"]
        );

        // Manual edit before switching versions
        assert_eq!(h.select_version(0, "AI polished + tweak"), Some("Original"));
        assert_eq!(
            h.versions(),
            &[
                "Original",
                "Original + manual",
                "AI polished",
                "AI polished + tweak"
            ]
        );
    }

    #[test]
    fn compare_mode_defaults_distinct_and_clears_cleanly() {
        let mut h = VoiceEditHistory::new();
        h.load_initial("v0 text".to_string());
        h.set_compare_enabled(true);
        assert!(!h.compare_enabled());

        h.record_voice_result("v1 text".to_string());
        assert!(h.can_compare());
        h.set_compare_enabled(true);
        assert!(h.compare_enabled());
        assert_eq!(h.active_idx(), Some(1));
        assert_eq!(h.compare_idx(), Some(0));
        assert_eq!(h.compare_text(), Some("v0 text"));

        // Switching active to compare_idx automatically moves compare_idx away
        assert_eq!(h.select_version(0, "v1 text"), Some("v0 text"));
        assert_eq!(h.compare_idx(), Some(1));
        assert_eq!(h.compare_text(), Some("v1 text"));

        h.clear();
        assert!(h.is_empty());
        assert!(!h.compare_enabled());
        assert_eq!(h.compare_text(), None);
    }
}
