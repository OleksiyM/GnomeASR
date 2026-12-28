use crate::config::{APP_ID, UiLanguage};
use crate::i18n::tr;
use crate::update::{RELEASES_URL, REPO_URL, UPDATE_COMMAND, UpdateStatus, WEBSITE_URL};
use adw::prelude::*;
use gtk::{
    Align, Box as GtkBox, Button, CssProvider, DrawingArea, EventControllerKey, Image,
    Justification, Label, LinkButton, Orientation, Overlay, Separator, Spinner, gdk, gdk_pixbuf,
    gio, glib,
};
use std::cell::{Cell, OnceCell, RefCell};
use std::rc::Rc;

const BUNDLED_ICON_SVG: &[u8] = include_bytes!("../assets/gnome-asr.svg");

thread_local! {
    static ABOUT_CSS_LOADED: OnceCell<()> = const { OnceCell::new() };
    static ABOUT_WINDOW: RefCell<Option<glib::WeakRef<adw::Window>>> = const { RefCell::new(None) };
}

fn ensure_about_css() {
    ABOUT_CSS_LOADED.with(|cell| {
        cell.get_or_init(|| {
            let Some(display) = gdk::Display::default() else {
                return;
            };
            let provider = CssProvider::new();
            provider.load_from_string(
                "
                .asr-version-pill {
                    padding: 3px 12px;
                    border-radius: 999px;
                    background-color: alpha(currentColor, 0.09);
                    font-family: monospace;
                    font-size: 0.85em;
                    font-weight: 700;
                }
                .asr-update-box {
                    padding: 8px 14px;
                    border-radius: 12px;
                    background-color: alpha(#f97316, 0.14);
                    border: 1px solid alpha(#f97316, 0.35);
                }
                .asr-about-pill {
                    padding: 4px 10px;
                    border-radius: 999px;
                    background-color: alpha(#8b5cf6, 0.12);
                    min-height: 0;
                    min-width: 0;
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

fn create_app_icon() -> Image {
    let bytes = glib::Bytes::from_static(BUNDLED_ICON_SVG);
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    if let Ok(pixbuf) =
        gdk_pixbuf::Pixbuf::from_stream_at_scale(&stream, 152, 152, true, None::<&gio::Cancellable>)
    {
        let texture = gdk::Texture::for_pixbuf(&pixbuf);
        return Image::builder()
            .paintable(&texture)
            .pixel_size(76)
            .halign(Align::Center)
            .margin_bottom(4)
            .build();
    }

    Image::builder()
        .icon_name(APP_ID)
        .pixel_size(76)
        .halign(Align::Center)
        .margin_bottom(4)
        .build()
}

pub fn show_about_dialog(parent: &adw::ApplicationWindow, ui_lang: UiLanguage) {
    ensure_about_css();

    if let Some(existing) =
        ABOUT_WINDOW.with(|cell| cell.borrow().as_ref().and_then(|weak| weak.upgrade()))
    {
        existing.present();
        return;
    }

    let alive = Rc::new(Cell::new(true));
    let phase = Rc::new(Cell::new(0.0f64));
    let copy_reset_id: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));

    // Ambient floating liquid-neon blobs backdrop
    let backdrop = DrawingArea::builder()
        .hexpand(true)
        .vexpand(true)
        .can_target(false)
        .build();
    {
        let phase_draw = phase.clone();
        backdrop.set_draw_func(move |_area, cr, width, height| {
            let w = width as f64;
            let h = height as f64;
            let t = phase_draw.get();

            let paint_blob = |cx: f64, cy: f64, r: f64, rgba: (f64, f64, f64, f64)| {
                let pat = cairo::RadialGradient::new(cx, cy, 0.0, cx, cy, r);
                pat.add_color_stop_rgba(0.0, rgba.0, rgba.1, rgba.2, rgba.3);
                pat.add_color_stop_rgba(1.0, rgba.0, rgba.1, rgba.2, 0.0);
                let _ = cr.set_source(&pat);
                cr.arc(cx, cy, r, 0.0, std::f64::consts::TAU);
                let _ = cr.fill();
            };

            paint_blob(
                w * (0.28 + 0.10 * t.sin()),
                h * (0.22 + 0.08 * t.cos()),
                w.max(h) * 0.45,
                (0.55, 0.27, 0.96, 0.18),
            );
            paint_blob(
                w * (0.74 - 0.10 * t.cos()),
                h * (0.34 + 0.09 * t.sin()),
                w.max(h) * 0.40,
                (0.93, 0.28, 0.60, 0.14),
            );
            paint_blob(
                w * (0.50 + 0.08 * (t * 0.7).sin()),
                h * (0.82 - 0.07 * (t * 0.7).cos()),
                w.max(h) * 0.42,
                (0.23, 0.51, 0.96, 0.14),
            );
        });
    }

    let anim_timer: Rc<RefCell<Option<glib::SourceId>>> = Rc::new(RefCell::new(None));
    {
        let phase_tick = phase.clone();
        let backdrop_weak = backdrop.downgrade();
        let id = glib::timeout_add_local(std::time::Duration::from_millis(50), move || {
            let Some(area) = backdrop_weak.upgrade() else {
                return glib::ControlFlow::Break;
            };
            phase_tick.set((phase_tick.get() + 0.04) % std::f64::consts::TAU);
            area.queue_draw();
            glib::ControlFlow::Continue
        });
        *anim_timer.borrow_mut() = Some(id);
    }

    let content_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(8)
        .margin_top(6)
        .margin_bottom(24)
        .margin_start(24)
        .margin_end(24)
        .halign(Align::Fill)
        .build();

    content_box.append(&create_app_icon());

    content_box.append(
        &Label::builder()
            .label("GnomeASR")
            .css_classes(["title-1"])
            .halign(Align::Center)
            .build(),
    );

    content_box.append(
        &Label::builder()
            .label(format!("v{}", env!("CARGO_PKG_VERSION")))
            .css_classes(["asr-version-pill", "dim-label"])
            .halign(Align::Center)
            .build(),
    );

    // Live GitHub release check
    let update_box = GtkBox::builder()
        .orientation(Orientation::Vertical)
        .spacing(6)
        .halign(Align::Center)
        .margin_top(4)
        .margin_bottom(2)
        .build();

    let status_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .halign(Align::Center)
        .valign(Align::Center)
        .build();

    let spinner = Spinner::builder()
        .spinning(true)
        .valign(Align::Center)
        .build();
    let status_icon = Image::builder()
        .visible(false)
        .pixel_size(14)
        .valign(Align::Center)
        .build();
    let status_label = Label::builder()
        .label(tr(ui_lang, "about_checking"))
        .css_classes(["dim-label", "caption"])
        .valign(Align::Center)
        .build();

    status_row.append(&spinner);
    status_row.append(&status_icon);
    status_row.append(&status_label);
    update_box.append(&status_row);

    let action_row = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .halign(Align::Center)
        .valign(Align::Center)
        .visible(false)
        .build();

    let releases_btn = LinkButton::with_label(RELEASES_URL, "Releases");
    releases_btn.add_css_class("asr-about-pill");

    let copy_btn = Button::builder()
        .icon_name("edit-copy-symbolic")
        .tooltip_text(tr(ui_lang, "about_copy_cmd"))
        .css_classes(["flat", "circular"])
        .valign(Align::Center)
        .build();

    {
        let alive_copy = alive.clone();
        let reset_id_copy = copy_reset_id.clone();
        copy_btn.connect_clicked(move |btn| {
            btn.clipboard().set_text(UPDATE_COMMAND);
            btn.set_icon_name("object-select-symbolic");
            btn.add_css_class("success");
            btn.set_tooltip_text(Some(tr(ui_lang, "about_copied_cmd")));

            if let Some(id) = reset_id_copy.borrow_mut().take() {
                id.remove();
            }

            let btn_weak = btn.downgrade();
            let alive_timer = alive_copy.clone();
            let reset_id_timer = reset_id_copy.clone();
            let source_id =
                glib::timeout_add_local_once(std::time::Duration::from_millis(1600), move || {
                    reset_id_timer.borrow_mut().take();
                    if alive_timer.get()
                        && let Some(b) = btn_weak.upgrade()
                    {
                        b.set_icon_name("edit-copy-symbolic");
                        b.remove_css_class("success");
                        b.set_tooltip_text(Some(tr(ui_lang, "about_copy_cmd")));
                    }
                });
            *reset_id_copy.borrow_mut() = Some(source_id);
        });
    }

    action_row.append(&releases_btn);
    action_row.append(&copy_btn);
    update_box.append(&action_row);
    content_box.append(&update_box);

    {
        let alive_check = alive.clone();
        let spinner_w = spinner.downgrade();
        let icon_w = status_icon.downgrade();
        let label_w = status_label.downgrade();
        let box_w = update_box.downgrade();
        let action_w = action_row.downgrade();

        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(crate::update::check_for_update).await;
            if !alive_check.get() {
                return;
            }
            let (Some(sp), Some(ic), Some(lb), Some(ub), Some(ar)) = (
                spinner_w.upgrade(),
                icon_w.upgrade(),
                label_w.upgrade(),
                box_w.upgrade(),
                action_w.upgrade(),
            ) else {
                return;
            };

            sp.stop();
            sp.set_visible(false);

            match result {
                Ok(UpdateStatus::UpToDate) => {
                    ic.set_icon_name(Some("object-select-symbolic"));
                    ic.set_css_classes(&["success"]);
                    ic.set_visible(true);
                    lb.set_label(tr(ui_lang, "about_uptodate"));
                }
                Ok(UpdateStatus::Available(tag)) => {
                    ic.set_icon_name(Some("software-update-available-symbolic"));
                    ic.set_css_classes(&["warning"]);
                    ic.set_visible(true);
                    lb.set_label(&format!("{} {tag}", tr(ui_lang, "about_available")));
                    lb.set_css_classes(&["heading", "caption"]);
                    ub.add_css_class("asr-update-box");
                    ar.set_visible(true);
                }
                Ok(UpdateStatus::Unknown) | Err(_) => {
                    lb.set_label(tr(ui_lang, "about_failed"));
                }
            }
        });
    }

    content_box.append(
        &Label::builder()
            .label(tr(ui_lang, "about_desc"))
            .justify(Justification::Center)
            .wrap(true)
            .max_width_chars(38)
            .margin_top(4)
            .build(),
    );

    content_box.append(
        &Separator::builder()
            .orientation(Orientation::Horizontal)
            .margin_top(6)
            .margin_bottom(4)
            .build(),
    );

    let links_box = GtkBox::builder()
        .orientation(Orientation::Horizontal)
        .spacing(6)
        .halign(Align::Center)
        .valign(Align::Center)
        .build();

    let links = [
        ("Website", WEBSITE_URL),
        ("Releases", RELEASES_URL),
        ("GitHub", REPO_URL),
        ("X (@OleksiyML)", "https://x.com/OleksiyML"),
    ];
    for (label, uri) in links {
        let btn = LinkButton::with_label(uri, label);
        btn.add_css_class("asr-about-pill");
        links_box.append(&btn);
    }
    content_box.append(&links_box);

    content_box.append(
        &Label::builder()
            .label(format!(
                "{}\n© 2026 OleksiyM · GPL-3.0-or-later",
                tr(ui_lang, "about_credits")
            ))
            .justify(Justification::Center)
            .css_classes(["dim-label", "caption"])
            .margin_top(6)
            .build(),
    );

    let overlay = Overlay::new();
    overlay.set_child(Some(&backdrop));
    overlay.add_overlay(&content_box);
    overlay.set_measure_overlay(&content_box, true);

    let header_bar = adw::HeaderBar::builder()
        .show_title(false)
        .css_classes(["flat"])
        .build();
    let toolbar_view = adw::ToolbarView::new();
    toolbar_view.add_top_bar(&header_bar);
    toolbar_view.set_content(Some(&overlay));

    let window = adw::Window::builder()
        .title(tr(ui_lang, "about_title"))
        .default_width(420)
        .resizable(false)
        .content(&toolbar_view)
        .build();
    if parent.is_visible() {
        window.set_transient_for(Some(parent));
    }
    if let Some(app) = parent.application() {
        window.set_application(Some(&app));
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

    window.connect_close_request(move |_| {
        alive.set(false);
        if let Some(id) = anim_timer.borrow_mut().take() {
            id.remove();
        }
        if let Some(id) = copy_reset_id.borrow_mut().take() {
            id.remove();
        }
        ABOUT_WINDOW.with(|cell| {
            *cell.borrow_mut() = None;
        });
        glib::Propagation::Proceed
    });

    ABOUT_WINDOW.with(|cell| {
        *cell.borrow_mut() = Some(window.downgrade());
    });
    window.present();
}
