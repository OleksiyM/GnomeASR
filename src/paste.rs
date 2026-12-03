use crate::config::{PasteBackend, PasteShortcut};
use gio::prelude::*;
use gtk::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io::Write;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

const HELPER_BUS: &str = "org.gnome.Shell";
const HELPER_PATH: &str = "/io/github/OleksiyM/GnomeASR/Helper";
const HELPER_IFACE: &str = "io.github.OleksiyM.GnomeASR.Helper";

const PORTAL_BUS: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
const REMOTE_DESKTOP_IFACE: &str = "org.freedesktop.portal.RemoteDesktop";
const CLIPBOARD_IFACE: &str = "org.freedesktop.portal.Clipboard";
const REQUEST_IFACE: &str = "org.freedesktop.portal.Request";
const DEVICE_KEYBOARD: u32 = 1;
const PERSIST_UNTIL_REVOKED: u32 = 2;

// Linux evdev keycodes: layout-independent (physical keys), so paste works on RU/UA too.
const KEY_LEFTCTRL: i32 = 29;
const KEY_LEFTSHIFT: i32 = 42;
const KEY_V: i32 = 47;
const KEY_INSERT: i32 = 110;

const CLIPBOARD_MIME_TYPES: [&str; 2] = ["text/plain;charset=utf-8", "text/plain"];

static TOKEN_SEQ: AtomicU64 = AtomicU64::new(1);

fn debug_enabled() -> bool {
    static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ENABLED.get_or_init(|| {
        std::env::var_os("GNOME_ASR_DEBUG").is_some_and(|v| !v.is_empty() && v != "0")
    })
}

/// Probes the optional GNOME Shell helper extension over D-Bus without auto-starting.
pub async fn helper_version() -> Option<String> {
    let conn = gio::bus_get_future(gio::BusType::Session).await.ok()?;
    let reply = conn
        .call_future(
            Some(HELPER_BUS),
            HELPER_PATH,
            HELPER_IFACE,
            "Ping",
            None,
            Some(glib::VariantTy::new("(s)").expect("valid string tuple")),
            gio::DBusCallFlags::NO_AUTO_START,
            1_500,
        )
        .await
        .ok()?;
    reply.child_value(0).get::<String>()
}

async fn copy_via_helper(text: &str) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::Session)
        .await
        .map_err(|e| format!("D-Bus session error: {e}"))?;
    let reply = conn
        .call_future(
            Some(HELPER_BUS),
            HELPER_PATH,
            HELPER_IFACE,
            "Copy",
            Some(&glib::Variant::tuple_from_iter([text.to_variant()])),
            Some(glib::VariantTy::new("(b)").expect("valid bool tuple")),
            gio::DBusCallFlags::NO_AUTO_START,
            1_500,
        )
        .await
        .map_err(|e| format!("GNOME Helper Copy failed: {e}"))?;
    if reply.child_value(0).get::<bool>().unwrap_or(false) {
        Ok(())
    } else {
        Err("GNOME Helper Copy returned false".to_string())
    }
}

async fn paste_via_helper(text: &str, shortcut: PasteShortcut) -> Result<(), String> {
    let conn = gio::bus_get_future(gio::BusType::Session)
        .await
        .map_err(|e| format!("D-Bus session error: {e}"))?;
    let reply = conn
        .call_future(
            Some(HELPER_BUS),
            HELPER_PATH,
            HELPER_IFACE,
            "Paste",
            Some(&glib::Variant::tuple_from_iter([
                text.to_variant(),
                shortcut.as_helper_mode().to_variant(),
            ])),
            Some(glib::VariantTy::new("(b)").expect("valid bool tuple")),
            gio::DBusCallFlags::NO_AUTO_START,
            1_500,
        )
        .await
        .map_err(|e| format!("GNOME Helper Paste failed: {e}"))?;
    if reply.child_value(0).get::<bool>().unwrap_or(false) {
        Ok(())
    } else {
        Err("GNOME Helper Paste returned false".to_string())
    }
}

/// Plain in-process clipboard copy (the app itself owns the selection).
/// Needs the window to have had input focus on Wayland; used for the manual "Copy" button
/// and as a fallback when the portal clipboard is unavailable.
pub fn copy_to_clipboard(text: &str) {
    if let Some(display) = gtk::gdk::Display::default() {
        display.clipboard().set_text(text);
    }
}

pub struct PortalPaster {
    session_handle: RefCell<Option<String>>,
    clipboard_enabled: Cell<bool>,
    pending_text: Rc<RefCell<String>>,
    transfer_sub: RefCell<Option<gio::SignalSubscription>>,
}

impl Default for PortalPaster {
    fn default() -> Self {
        Self::new()
    }
}

impl PortalPaster {
    pub fn new() -> Self {
        Self {
            session_handle: RefCell::new(None),
            clipboard_enabled: Cell::new(false),
            pending_text: Rc::new(RefCell::new(String::new())),
            transfer_sub: RefCell::new(None),
        }
    }

    pub fn has_clipboard_session(&self) -> bool {
        self.session_handle.borrow().is_some() && self.clipboard_enabled.get()
    }

    pub fn invalidate(&self) {
        *self.session_handle.borrow_mut() = None;
        self.clipboard_enabled.set(false);
        *self.transfer_sub.borrow_mut() = None;
    }

    /// Ensures an authorized `RemoteDesktop` portal keyboard session is ready and
    /// returns an updated `restore_token` if the portal issued one.
    pub async fn ensure_session(&self, restore_token: &str) -> Result<Option<String>, String> {
        if self.session_handle.borrow().is_some() {
            return Ok(None);
        }

        let token = self.create_session(restore_token).await?;

        // A restored session may predate clipboard support and lack that permission.
        // Start over without the old token so the portal asks again (including clipboard).
        if !self.clipboard_enabled.get() && !restore_token.trim().is_empty() {
            eprintln!(
                "[GnomeASR] Restored session has no clipboard access; re-requesting permission"
            );
            self.close_session().await;
            let fresh = self.create_session("").await?;
            return Ok(fresh.or(token));
        }
        Ok(token)
    }

    /// Closes any active session and requests a fresh portal authorization prompt.
    pub async fn reauthorize(&self) -> Result<Option<String>, String> {
        self.close_session().await;
        self.create_session("").await
    }

    pub async fn close_session(&self) {
        let handle = self.session_handle.borrow().clone();
        self.invalidate();
        let Some(handle) = handle else { return };
        if let Ok(conn) = gio::bus_get_future(gio::BusType::Session).await {
            let _ = conn
                .call_future(
                    Some(PORTAL_BUS),
                    &handle,
                    "org.freedesktop.portal.Session",
                    "Close",
                    None,
                    None,
                    gio::DBusCallFlags::NONE,
                    5_000,
                )
                .await;
        }
    }

    async fn create_session(&self, restore_token: &str) -> Result<Option<String>, String> {
        let conn = gio::bus_get_future(gio::BusType::Session)
            .await
            .map_err(|e| format!("D-Bus session error: {e}"))?;

        let sender = conn
            .unique_name()
            .ok_or_else(|| "Missing D-Bus unique name".to_string())?;
        let sender_clean = sender.trim_start_matches(':').replace('.', "_");

        // 1. CreateSession
        let handle_token = next_token("req");
        let session_token = next_token("sess");
        let request_path =
            format!("/org/freedesktop/portal/desktop/request/{sender_clean}/{handle_token}");

        let mut opts: HashMap<&str, glib::Variant> = HashMap::new();
        opts.insert("handle_token", handle_token.to_variant());
        opts.insert("session_handle_token", session_token.to_variant());

        let (code, results) = portal_request(
            &conn,
            &request_path,
            "CreateSession",
            glib::Variant::tuple_from_iter([opts.to_variant()]),
        )
        .await?;
        if code != 0 {
            return Err(format!("RemoteDesktop CreateSession cancelled ({code})"));
        }

        let session_handle = extract_string(&results, "session_handle")
            .ok_or_else(|| "RemoteDesktop portal returned no session_handle".to_string())?;

        let session_obj_path = glib::variant::ObjectPath::try_from(session_handle.as_str())
            .map_err(|e| format!("Invalid portal session path: {e}"))?;

        // 2. RequestClipboard (must happen before Start). Failure is non-fatal: we fall back
        // to the in-process GTK clipboard.
        let empty_opts: HashMap<&str, glib::Variant> = HashMap::new();
        if let Err(e) = conn
            .call_future(
                Some(PORTAL_BUS),
                PORTAL_PATH,
                CLIPBOARD_IFACE,
                "RequestClipboard",
                Some(&glib::Variant::tuple_from_iter([
                    session_obj_path.to_variant(),
                    empty_opts.to_variant(),
                ])),
                None,
                gio::DBusCallFlags::NONE,
                5_000,
            )
            .await
        {
            eprintln!("[GnomeASR] RequestClipboard failed: {e}");
        }

        // 3. SelectDevices
        let select_token = next_token("sel");
        let select_path =
            format!("/org/freedesktop/portal/desktop/request/{sender_clean}/{select_token}");
        let mut sel_opts: HashMap<&str, glib::Variant> = HashMap::new();
        sel_opts.insert("handle_token", select_token.to_variant());
        sel_opts.insert("types", DEVICE_KEYBOARD.to_variant());
        sel_opts.insert("persist_mode", PERSIST_UNTIL_REVOKED.to_variant());
        if !restore_token.trim().is_empty() {
            sel_opts.insert("restore_token", restore_token.trim().to_variant());
        }

        let (code, _) = portal_request(
            &conn,
            &select_path,
            "SelectDevices",
            glib::Variant::tuple_from_iter([session_obj_path.to_variant(), sel_opts.to_variant()]),
        )
        .await?;
        if code != 0 {
            return Err(format!("RemoteDesktop SelectDevices failed ({code})"));
        }

        // 4. Start
        let start_token = next_token("start");
        let start_path =
            format!("/org/freedesktop/portal/desktop/request/{sender_clean}/{start_token}");
        let mut start_opts: HashMap<&str, glib::Variant> = HashMap::new();
        start_opts.insert("handle_token", start_token.to_variant());

        let (code, start_results) = portal_request(
            &conn,
            &start_path,
            "Start",
            glib::Variant::tuple_from_iter([
                session_obj_path.to_variant(),
                "".to_variant(),
                start_opts.to_variant(),
            ]),
        )
        .await?;
        if code != 0 {
            return Err(format!("GNOME RemoteDesktop permission denied ({code})"));
        }

        let new_restore_token = extract_string(&start_results, "restore_token");
        let clipboard_enabled = extract_bool(&start_results, "clipboard_enabled").unwrap_or(false);

        // Serve clipboard data when an application asks for the selection we own.
        if clipboard_enabled {
            let pending = self.pending_text.clone();
            let conn_cb = conn.clone();
            let session_cb = session_handle.clone();
            let sub = conn.subscribe_to_signal(
                Some(PORTAL_BUS),
                Some(CLIPBOARD_IFACE),
                Some("SelectionTransfer"),
                Some(PORTAL_PATH),
                None,
                gio::DBusSignalFlags::NONE,
                move |sig| {
                    if sig.parameters.child_value(0).str() != Some(session_cb.as_str()) {
                        return;
                    }
                    let mime_var = sig.parameters.child_value(1);
                    let mime_type = mime_var.str().unwrap_or("<unknown>");
                    let Some(serial) = sig.parameters.child_value(2).get::<u32>() else {
                        return;
                    };
                    if debug_enabled() {
                        eprintln!(
                            "[GnomeASR] SelectionTransfer requested (mime={mime_type}, serial={serial})"
                        );
                    }
                    let data = pending.borrow().clone().into_bytes();
                    let conn = conn_cb.clone();
                    let session = session_cb.clone();
                    glib::spawn_future_local(async move {
                        if let Err(e) = serve_selection(&conn, &session, serial, data).await {
                            eprintln!("[GnomeASR] Clipboard transfer failed: {e}");
                        }
                    });
                },
            );
            *self.transfer_sub.borrow_mut() = Some(sub);
        } else {
            eprintln!("[GnomeASR] Portal clipboard not enabled; using GTK clipboard fallback");
        }
        self.clipboard_enabled.set(clipboard_enabled);
        if debug_enabled() {
            eprintln!("[GnomeASR] Portal session ready (clipboard_enabled={clipboard_enabled})");
        }

        *self.session_handle.borrow_mut() = Some(session_handle);
        Ok(new_restore_token)
    }

    async fn set_clipboard_via_portal(&self, text: &str) -> Result<(), String> {
        let Some(session_handle) = self.session_handle.borrow().clone() else {
            return Err("No active RemoteDesktop session".to_string());
        };
        let conn = gio::bus_get_future(gio::BusType::Session)
            .await
            .map_err(|e| format!("D-Bus session error: {e}"))?;
        let session_path = glib::variant::ObjectPath::try_from(session_handle.as_str())
            .map_err(|e| format!("Invalid session handle: {e}"))?;

        *self.pending_text.borrow_mut() = text.to_string();

        let mut opts: HashMap<&str, glib::Variant> = HashMap::new();
        opts.insert("mime_types", CLIPBOARD_MIME_TYPES.to_vec().to_variant());
        conn.call_future(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            CLIPBOARD_IFACE,
            "SetSelection",
            Some(&glib::Variant::tuple_from_iter([
                session_path.to_variant(),
                opts.to_variant(),
            ])),
            None,
            gio::DBusCallFlags::NONE,
            5_000,
        )
        .await
        .map(|_| {
            if debug_enabled() {
                eprintln!("[GnomeASR] SetSelection ok ({} bytes)", text.len());
            }
        })
        .map_err(|e| format!("SetSelection failed: {e}"))
    }

    /// Smart background clipboard copy: uses the GNOME Shell helper when enabled
    /// (zero Remote Desktop indicator), falling back to the Wayland Clipboard portal.
    pub async fn copy_text_smart(
        &self,
        text: &str,
        backend: PasteBackend,
        restore_token: &str,
    ) -> Result<Option<String>, String> {
        if backend == PasteBackend::Auto {
            match copy_via_helper(text).await {
                Ok(()) => {
                    self.close_session().await;
                    if debug_enabled() {
                        eprintln!("[GnomeASR] Copied via GNOME Helper ({} bytes)", text.len());
                    }
                    return Ok(None);
                }
                Err(err) if debug_enabled() => {
                    eprintln!("[GnomeASR] GNOME Helper copy unavailable, using portal: {err}");
                }
                Err(_) => {}
            }
        }
        self.copy_text(text, restore_token).await
    }

    /// Smart clipboard copy + paste shortcut: uses the GNOME Shell helper when enabled
    /// (zero Remote Desktop indicator + automatic terminal detection), falling back to
    /// the RemoteDesktop portal.
    pub async fn paste_text_smart(
        &self,
        text: &str,
        shortcut: PasteShortcut,
        backend: PasteBackend,
        restore_token: &str,
    ) -> Result<Option<String>, String> {
        if backend == PasteBackend::Auto {
            match paste_via_helper(text, shortcut).await {
                Ok(()) => {
                    self.close_session().await;
                    if debug_enabled() {
                        eprintln!("[GnomeASR] Pasted via GNOME Helper ({shortcut:?})");
                    }
                    return Ok(None);
                }
                Err(err) if debug_enabled() => {
                    eprintln!("[GnomeASR] GNOME Helper paste unavailable, using portal: {err}");
                }
                Err(_) => {}
            }
        }
        self.paste_text(text, shortcut, restore_token).await
    }

    /// Puts `text` on the clipboard through the portal session without sending a paste keystroke.
    /// Used when copying from a background/unfocused window on Wayland.
    pub async fn copy_text(
        &self,
        text: &str,
        restore_token: &str,
    ) -> Result<Option<String>, String> {
        let mut last_err = String::new();
        let mut current_token = restore_token.to_string();
        let mut latest_token: Option<String> = None;

        for attempt in 0..2 {
            if attempt > 0 {
                self.invalidate();
            }
            match self
                .copy_text_once(text, &mut current_token, &mut latest_token)
                .await
            {
                Ok(()) => return Ok(latest_token),
                Err(e) => {
                    eprintln!("[GnomeASR] Portal copy attempt {} failed: {e}", attempt + 1);
                    last_err = e;
                }
            }
        }
        Err(last_err)
    }

    async fn copy_text_once(
        &self,
        text: &str,
        current_token: &mut String,
        latest_token: &mut Option<String>,
    ) -> Result<(), String> {
        if let Some(tok) = self
            .ensure_session(current_token)
            .await?
            .filter(|t| !t.is_empty())
        {
            *current_token = tok.clone();
            *latest_token = Some(tok);
        }
        if !self.clipboard_enabled.get() {
            return Err("Portal clipboard is not enabled".to_string());
        }
        self.set_clipboard_via_portal(text).await
    }

    /// Puts `text` on the clipboard (owned by this app through the portal session) and
    /// sends the paste shortcut to the focused application.
    /// Returns an updated `restore_token` if the portal issued one.
    pub async fn paste_text(
        &self,
        text: &str,
        shortcut: PasteShortcut,
        restore_token: &str,
    ) -> Result<Option<String>, String> {
        let mut last_err = String::new();
        let mut current_token = restore_token.to_string();
        let mut latest_token: Option<String> = None;

        for attempt in 0..2 {
            if attempt > 0 {
                self.invalidate();
            }
            match self
                .paste_text_once(text, shortcut, &mut current_token, &mut latest_token)
                .await
            {
                Ok(()) => return Ok(latest_token),
                Err(e) => {
                    eprintln!("[GnomeASR] Paste attempt {} failed: {e}", attempt + 1);
                    last_err = e;
                }
            }
        }
        Err(last_err)
    }

    async fn paste_text_once(
        &self,
        text: &str,
        shortcut: PasteShortcut,
        current_token: &mut String,
        latest_token: &mut Option<String>,
    ) -> Result<(), String> {
        if let Some(tok) = self
            .ensure_session(current_token)
            .await?
            .filter(|t| !t.is_empty())
        {
            *current_token = tok.clone();
            *latest_token = Some(tok);
        }

        if self.clipboard_enabled.get() {
            self.set_clipboard_via_portal(text).await?;
        } else {
            copy_to_clipboard(text);
        }
        // Give the compositor a moment to propagate the new selection.
        glib::timeout_future(Duration::from_millis(80)).await;

        let Some(session_handle) = self.session_handle.borrow().clone() else {
            return Err("No active RemoteDesktop session".to_string());
        };
        let conn = gio::bus_get_future(gio::BusType::Session)
            .await
            .map_err(|e| format!("D-Bus session error: {e}"))?;

        emit_keycode_chord(&conn, &session_handle, &keycodes_for_shortcut(shortcut)).await?;
        if debug_enabled() {
            eprintln!("[GnomeASR] Paste keystroke sent ({shortcut:?})");
        }
        Ok(())
    }
}

pub fn keycodes_for_shortcut(shortcut: PasteShortcut) -> Vec<i32> {
    match shortcut {
        PasteShortcut::Auto | PasteShortcut::CtrlV => vec![KEY_LEFTCTRL, KEY_V],
        PasteShortcut::ShiftInsert => vec![KEY_LEFTSHIFT, KEY_INSERT],
        PasteShortcut::CtrlShiftV => vec![KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_V],
    }
}

async fn serve_selection(
    conn: &gio::DBusConnection,
    session_handle: &str,
    serial: u32,
    data: Vec<u8>,
) -> Result<(), String> {
    let session_path = glib::variant::ObjectPath::try_from(session_handle)
        .map_err(|e| format!("Invalid session handle: {e}"))?;

    let (_, fds) = conn
        .call_with_unix_fd_list_future(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            CLIPBOARD_IFACE,
            "SelectionWrite",
            Some(&glib::Variant::tuple_from_iter([
                session_path.to_variant(),
                serial.to_variant(),
            ])),
            None,
            gio::DBusCallFlags::NONE,
            5_000,
            None::<&gio::UnixFDList>,
        )
        .await
        .map_err(|e| format!("SelectionWrite failed: {e}"))?;

    let write_result = match fds
        .ok_or_else(|| "SelectionWrite returned no fd list".to_string())
        .and_then(|l| {
            l.get(0)
                .map_err(|e| format!("no fd from SelectionWrite: {e}"))
        }) {
        Ok(fd) => {
            let mut file = std::fs::File::from(fd);
            gio::spawn_blocking(move || write_pipe_all(&mut file, &data))
                .await
                .unwrap_or_else(|_| Err("clipboard writer panicked".to_string()))
        }
        Err(e) => Err(e),
    };

    let done = glib::Variant::tuple_from_iter([
        session_path.to_variant(),
        serial.to_variant(),
        write_result.is_ok().to_variant(),
    ]);
    conn.call_future(
        Some(PORTAL_BUS),
        PORTAL_PATH,
        CLIPBOARD_IFACE,
        "SelectionWriteDone",
        Some(&done),
        None,
        gio::DBusCallFlags::NONE,
        5_000,
    )
    .await
    .map_err(|e| format!("SelectionWriteDone failed: {e}"))?;

    if write_result.is_ok() && debug_enabled() {
        eprintln!("[GnomeASR] Clipboard transfer done: Ok(())");
    }
    write_result
}

fn write_pipe_all(file: &mut std::fs::File, mut buf: &[u8]) -> Result<(), String> {
    let deadline = std::time::Instant::now() + Duration::from_secs(2);
    while !buf.is_empty() {
        match file.write(buf) {
            Ok(0) => return Err("unexpected EOF writing clipboard pipe".to_string()),
            Ok(n) => buf = &buf[n..],
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if std::time::Instant::now() >= deadline {
                    return Err("timed out writing clipboard pipe".to_string());
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            Err(e) => return Err(e.to_string()),
        }
    }
    Ok(())
}

/// Presses all keys, then ALWAYS releases every key that was pressed (even after an error),
/// so a modifier can never get stuck. Returns the first error, if any.
async fn emit_keycode_chord(
    conn: &gio::DBusConnection,
    session_handle: &str,
    keycodes: &[i32],
) -> Result<(), String> {
    let session_path = glib::variant::ObjectPath::try_from(session_handle)
        .map_err(|e| format!("Invalid session handle: {e}"))?;
    let empty_opts: HashMap<&str, glib::Variant> = HashMap::new();

    let mut first_err: Option<String> = None;
    let mut pressed = 0usize;

    for &code in keycodes {
        match notify_keycode(conn, &session_path, &empty_opts, code, 1).await {
            Ok(()) => pressed += 1,
            Err(e) => {
                first_err = Some(e);
                break;
            }
        }
    }
    if first_err.is_none() {
        glib::timeout_future(Duration::from_millis(20)).await;
    }
    for &code in keycodes[..pressed].iter().rev() {
        if let Err(e) = notify_keycode(conn, &session_path, &empty_opts, code, 0).await
            && first_err.is_none()
        {
            first_err = Some(e);
        }
    }

    match first_err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

async fn notify_keycode(
    conn: &gio::DBusConnection,
    session_path: &glib::variant::ObjectPath,
    opts: &HashMap<&str, glib::Variant>,
    keycode: i32,
    state: u32,
) -> Result<(), String> {
    let params = glib::Variant::tuple_from_iter([
        session_path.to_variant(),
        opts.to_variant(),
        keycode.to_variant(),
        state.to_variant(),
    ]);
    conn.call_future(
        Some(PORTAL_BUS),
        PORTAL_PATH,
        REMOTE_DESKTOP_IFACE,
        "NotifyKeyboardKeycode",
        Some(&params),
        None,
        gio::DBusCallFlags::NONE,
        5_000,
    )
    .await
    .map(|_| ())
    .map_err(|e| format!("NotifyKeyboardKeycode failed: {e}"))
}

async fn portal_request(
    conn: &gio::DBusConnection,
    request_path: &str,
    method: &str,
    params: glib::Variant,
) -> Result<(u32, glib::Variant), String> {
    let (tx, rx) = tokio_oneshot_via_glib();
    let tx_cell = std::rc::Rc::new(std::cell::RefCell::new(Some(tx)));

    let tx_cb = tx_cell.clone();
    // Subscribe BEFORE issuing the D-Bus call so fast portal responses are never missed.
    let sub = conn.subscribe_to_signal(
        Some(PORTAL_BUS),
        Some(REQUEST_IFACE),
        Some("Response"),
        Some(request_path),
        None,
        gio::DBusSignalFlags::NONE,
        move |sig| {
            let code = sig.parameters.child_value(0).get::<u32>().unwrap_or(2);
            let results = sig.parameters.child_value(1);
            if let Some(sender) = tx_cb.borrow_mut().take() {
                sender(Ok((code, results)));
            }
        },
    );

    let call_res = conn
        .call_future(
            Some(PORTAL_BUS),
            PORTAL_PATH,
            REMOTE_DESKTOP_IFACE,
            method,
            Some(&params),
            Some(glib::VariantTy::new("(o)").expect("valid object path tuple")),
            gio::DBusCallFlags::NONE,
            15_000,
        )
        .await;

    if let Err(err) = call_res {
        drop(sub);
        return Err(format!("Portal call {method} failed: {err}"));
    }

    let outcome = glib::future_with_timeout(Duration::from_secs(60), rx).await;
    drop(sub);

    match outcome {
        Ok(res) => res,
        Err(_) => Err(format!("Timed out waiting for GNOME portal {method}")),
    }
}

fn tokio_oneshot_via_glib<T: 'static>() -> (impl FnOnce(T), impl std::future::Future<Output = T>) {
    let state: std::rc::Rc<std::cell::RefCell<(Option<T>, Option<std::task::Waker>)>> =
        std::rc::Rc::new(std::cell::RefCell::new((None, None)));
    let state_tx = state.clone();
    let send = move |val: T| {
        let mut guard = state_tx.borrow_mut();
        guard.0 = Some(val);
        if let Some(waker) = guard.1.take() {
            waker.wake();
        }
    };
    let fut = std::future::poll_fn(move |cx| {
        let mut guard = state.borrow_mut();
        if let Some(val) = guard.0.take() {
            std::task::Poll::Ready(val)
        } else {
            guard.1 = Some(cx.waker().clone());
            std::task::Poll::Pending
        }
    });
    (send, fut)
}

fn extract_string(dict_variant: &glib::Variant, key: &str) -> Option<String> {
    let map = dict_variant.get::<HashMap<String, glib::Variant>>()?;
    let val = map.get(key)?;
    val.get::<String>()
}

fn next_token(prefix: &str) -> String {
    let seq = TOKEN_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("gnome_asr_{prefix}_{}_{seq}", std::process::id())
}

fn extract_bool(dict_variant: &glib::Variant, key: &str) -> Option<bool> {
    let map = dict_variant.get::<HashMap<String, glib::Variant>>()?;
    map.get(key)?.get::<bool>()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paste_shortcut_maps_to_expected_evdev_keycodes() {
        assert_eq!(keycodes_for_shortcut(PasteShortcut::Auto), vec![29, 47]);
        assert_eq!(keycodes_for_shortcut(PasteShortcut::CtrlV), vec![29, 47]);
        assert_eq!(
            keycodes_for_shortcut(PasteShortcut::ShiftInsert),
            vec![42, 110]
        );
        assert_eq!(
            keycodes_for_shortcut(PasteShortcut::CtrlShiftV),
            vec![29, 42, 47]
        );
    }
}
