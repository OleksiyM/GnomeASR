use crate::config::{APP_ID, UiLanguage};
use crate::i18n::tr;
use gtk::glib::prelude::*;
use gtk::{gio, glib};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

const SNI_PATH: &str = "/StatusNotifierItem";
const MENU_PATH: &str = "/MenuBar";
const SNI_INTERFACE: &str = "org.kde.StatusNotifierItem";
const MENU_INTERFACE: &str = "com.canonical.dbusmenu";
const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_PATH: &str = "/StatusNotifierWatcher";

const SNI_XML: &str = r#"
<node>
  <interface name="org.kde.StatusNotifierItem">
    <method name="ContextMenu">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Activate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="SecondaryActivate">
      <arg name="x" type="i" direction="in"/>
      <arg name="y" type="i" direction="in"/>
    </method>
    <method name="Scroll">
      <arg name="delta" type="i" direction="in"/>
      <arg name="orientation" type="s" direction="in"/>
    </method>
    <method name="ProvideXdgActivationToken">
      <arg name="token" type="s" direction="in"/>
    </method>
    <signal name="NewTitle"/>
    <signal name="NewIcon"/>
    <signal name="NewAttentionIcon"/>
    <signal name="NewOverlayIcon"/>
    <signal name="NewToolTip"/>
    <signal name="NewStatus">
      <arg name="status" type="s"/>
    </signal>
    <property name="Category" type="s" access="read"/>
    <property name="Id" type="s" access="read"/>
    <property name="Title" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="WindowId" type="i" access="read"/>
    <property name="IconThemePath" type="s" access="read"/>
    <property name="Menu" type="o" access="read"/>
    <property name="ItemIsMenu" type="b" access="read"/>
    <property name="IconName" type="s" access="read"/>
    <property name="IconPixmap" type="a(iiay)" access="read"/>
    <property name="OverlayIconName" type="s" access="read"/>
    <property name="OverlayIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionIconName" type="s" access="read"/>
    <property name="AttentionIconPixmap" type="a(iiay)" access="read"/>
    <property name="AttentionMovieName" type="s" access="read"/>
    <property name="ToolTip" type="(sa(iiay)ss)" access="read"/>
  </interface>
</node>
"#;

const MENU_XML: &str = r#"
<node>
  <interface name="com.canonical.dbusmenu">
    <method name="GetLayout">
      <arg name="parentId" type="i" direction="in"/>
      <arg name="recursionDepth" type="i" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="revision" type="u" direction="out"/>
      <arg name="layout" type="(ia{sv}av)" direction="out"/>
    </method>
    <method name="GetGroupProperties">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="propertyNames" type="as" direction="in"/>
      <arg name="properties" type="a(ia{sv})" direction="out"/>
    </method>
    <method name="GetProperty">
      <arg name="id" type="i" direction="in"/>
      <arg name="name" type="s" direction="in"/>
      <arg name="value" type="v" direction="out"/>
    </method>
    <method name="Event">
      <arg name="id" type="i" direction="in"/>
      <arg name="eventId" type="s" direction="in"/>
      <arg name="data" type="v" direction="in"/>
      <arg name="timestamp" type="u" direction="in"/>
    </method>
    <method name="EventGroup">
      <arg name="events" type="a(isvu)" direction="in"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <method name="AboutToShow">
      <arg name="id" type="i" direction="in"/>
      <arg name="needUpdate" type="b" direction="out"/>
    </method>
    <method name="AboutToShowGroup">
      <arg name="ids" type="ai" direction="in"/>
      <arg name="updatesNeeded" type="ai" direction="out"/>
      <arg name="idErrors" type="ai" direction="out"/>
    </method>
    <signal name="ItemsPropertiesUpdated">
      <arg name="updatedProps" type="a(ia{sv})"/>
      <arg name="removedProps" type="a(ias)"/>
    </signal>
    <signal name="LayoutUpdated">
      <arg name="revision" type="u"/>
      <arg name="parent" type="i"/>
    </signal>
    <signal name="ItemActivationRequested">
      <arg name="id" type="i"/>
      <arg name="timestamp" type="u"/>
    </signal>
    <property name="Version" type="u" access="read"/>
    <property name="TextDirection" type="s" access="read"/>
    <property name="Status" type="s" access="read"/>
    <property name="IconThemePath" type="as" access="read"/>
  </interface>
</node>
"#;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayIconState {
    Idle,
    Recording,
    RecordingWarning,
    Transcribing,
}

#[derive(Clone)]
pub struct TrayCallbacks {
    pub on_toggle_window: Rc<dyn Fn()>,
    pub on_toggle_recording: Rc<dyn Fn()>,
    pub on_open_editor: Rc<dyn Fn()>,
    pub on_open_settings: Rc<dyn Fn()>,
    pub on_open_about: Rc<dyn Fn()>,
    pub on_quit: Rc<dyn Fn()>,
}

struct TrayState {
    icon_state: TrayIconState,
    is_recording: bool,
    is_visible: bool,
    ui_lang: UiLanguage,
    revision: u32,
    bus_name: String,
    icons: Vec<(i32, i32, Vec<u8>)>,
    retry_source: Option<glib::SourceId>,
}

pub struct TrayHandle {
    conn: gio::DBusConnection,
    state: Rc<RefCell<TrayState>>,
    sni_reg_id: Option<gio::RegistrationId>,
    menu_reg_id: Option<gio::RegistrationId>,
    bus_cleanup: Option<Box<dyn FnOnce()>>,
}

impl Drop for TrayHandle {
    fn drop(&mut self) {
        if let Some(src) = self.state.borrow_mut().retry_source.take() {
            src.remove();
        }
        if let Some(id) = self.sni_reg_id.take() {
            let _ = self.conn.unregister_object(id);
        }
        if let Some(id) = self.menu_reg_id.take() {
            let _ = self.conn.unregister_object(id);
        }
        if let Some(cleanup) = self.bus_cleanup.take() {
            cleanup();
        }
    }
}

impl TrayHandle {
    pub fn start(
        is_visible: bool,
        ui_lang: UiLanguage,
        callbacks: TrayCallbacks,
    ) -> Result<Rc<Self>, String> {
        let conn = gio::bus_get_sync(gio::BusType::Session, None::<&gio::Cancellable>)
            .map_err(|e| format!("Failed to connect to session D-Bus: {e}"))?;

        let sni_node =
            gio::DBusNodeInfo::for_xml(SNI_XML).map_err(|e| format!("Invalid SNI XML: {e}"))?;
        let menu_node = gio::DBusNodeInfo::for_xml(MENU_XML)
            .map_err(|e| format!("Invalid DBusMenu XML: {e}"))?;

        let sni_iface = sni_node
            .lookup_interface(SNI_INTERFACE)
            .ok_or("Missing SNI interface info")?;
        let menu_iface = menu_node
            .lookup_interface(MENU_INTERFACE)
            .ok_or("Missing DBusMenu interface info")?;

        let bus_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
        let state = Rc::new(RefCell::new(TrayState {
            icon_state: TrayIconState::Idle,
            is_recording: false,
            is_visible,
            ui_lang,
            revision: 1,
            bus_name: bus_name.clone(),
            icons: build_icon_set(TrayIconState::Idle),
            retry_source: None,
        }));

        let sni_reg_id = register_sni(&conn, &sni_iface, &state, &callbacks)
            .map_err(|e| format!("Failed to register SNI object: {e}"))?;
        let menu_reg_id = register_menu(&conn, &menu_iface, &state, &callbacks)
            .map_err(|e| format!("Failed to register DBusMenu object: {e}"))?;

        let state_own = state.clone();
        let owner_id = gio::bus_own_name_on_connection(
            &conn,
            &bus_name,
            gio::BusNameOwnerFlags::NONE,
            move |_c, _name| {},
            move |_c, name| {
                eprintln!("[GnomeASR] Lost tray D-Bus name {name}");
                if let Some(src) = state_own.borrow_mut().retry_source.take() {
                    src.remove();
                }
            },
        );

        let state_watch = state.clone();
        let state_vanish = state.clone();
        let watcher_id = gio::bus_watch_name_on_connection(
            &conn,
            WATCHER_NAME,
            gio::BusNameWatcherFlags::NONE,
            move |c, _name, _owner| {
                register_with_watcher_retry(&c, &state_watch, 0);
            },
            move |_c, _name| {
                if let Some(src) = state_vanish.borrow_mut().retry_source.take() {
                    src.remove();
                }
            },
        );

        Ok(Rc::new(Self {
            conn,
            state,
            sni_reg_id: Some(sni_reg_id),
            menu_reg_id: Some(menu_reg_id),
            bus_cleanup: Some(Box::new(move || {
                gio::bus_unwatch_name(watcher_id);
                gio::bus_unown_name(owner_id);
            })),
        }))
    }

    pub fn set_state(
        &self,
        icon_state: TrayIconState,
        is_recording: bool,
        is_visible: bool,
        ui_lang: UiLanguage,
    ) {
        let (icon_changed, menu_changed, tooltip_changed) = {
            let mut st = self.state.borrow_mut();
            let icon_changed = st.icon_state != icon_state;
            let tooltip_changed = icon_changed || st.ui_lang != ui_lang;
            let menu_changed = st.is_recording != is_recording
                || st.is_visible != is_visible
                || st.ui_lang != ui_lang;

            if icon_changed {
                st.icon_state = icon_state;
                st.icons = build_icon_set(icon_state);
            }
            st.is_recording = is_recording;
            st.is_visible = is_visible;
            st.ui_lang = ui_lang;
            if menu_changed {
                st.revision = st.revision.saturating_add(1);
            }
            (icon_changed, menu_changed, tooltip_changed)
        };

        if icon_changed {
            let _ = self
                .conn
                .emit_signal(None, SNI_PATH, SNI_INTERFACE, "NewIcon", None);
        }
        if tooltip_changed {
            let _ = self
                .conn
                .emit_signal(None, SNI_PATH, SNI_INTERFACE, "NewToolTip", None);
        }
        if menu_changed {
            let props_params = items_properties_updated_variant(is_recording, is_visible, ui_lang);
            let _ = self.conn.emit_signal(
                None,
                MENU_PATH,
                MENU_INTERFACE,
                "ItemsPropertiesUpdated",
                Some(&props_params),
            );
        }
    }
}

fn register_with_watcher_retry(
    conn: &gio::DBusConnection,
    state: &Rc<RefCell<TrayState>>,
    attempt: u32,
) {
    let service = state.borrow().bus_name.clone();
    let conn_clone = conn.clone();
    let state_clone = state.clone();

    conn.call(
        Some(WATCHER_NAME),
        WATCHER_PATH,
        WATCHER_NAME,
        "RegisterStatusNotifierItem",
        Some(&glib::Variant::tuple_from_iter([service.to_variant()])),
        None,
        gio::DBusCallFlags::NONE,
        3_000,
        None::<&gio::Cancellable>,
        move |res| {
            if let Err(err) = res
                && attempt < 6
            {
                let delay_ms = 500u32.saturating_mul(1 << attempt.min(4));
                eprintln!(
                    "[GnomeASR] Tray registration attempt {} failed: {err}",
                    attempt + 1
                );
                let c2 = conn_clone.clone();
                let s2 = state_clone.clone();
                let source_id = glib::timeout_add_local_once(
                    std::time::Duration::from_millis(u64::from(delay_ms)),
                    move || {
                        s2.borrow_mut().retry_source = None;
                        register_with_watcher_retry(&c2, &s2, attempt + 1);
                    },
                );
                let mut st = state_clone.borrow_mut();
                if let Some(prev) = st.retry_source.take() {
                    prev.remove();
                }
                st.retry_source = Some(source_id);
            }
        },
    );
}

fn register_sni(
    conn: &gio::DBusConnection,
    iface: &gio::DBusInterfaceInfo,
    state: &Rc<RefCell<TrayState>>,
    callbacks: &TrayCallbacks,
) -> Result<gio::RegistrationId, glib::Error> {
    let cb_methods = callbacks.clone();
    let state_props = state.clone();

    conn.register_object(SNI_PATH, iface)
        .method_call(
            move |_conn, _sender, _path, _iface, method, _params, invocation| match method {
                "Activate" => {
                    (cb_methods.on_toggle_window)();
                    invocation.return_value(None);
                }
                "SecondaryActivate" => {
                    (cb_methods.on_toggle_recording)();
                    invocation.return_value(None);
                }
                "ContextMenu" | "Scroll" | "ProvideXdgActivationToken" => {
                    invocation.return_value(None);
                }
                _ => invocation.return_error(
                    gio::DBusError::UnknownMethod,
                    &format!("Unknown SNI method: {method}"),
                ),
            },
        )
        .property(move |_conn, _sender, _path, _iface, prop| {
            let st = state_props.borrow();
            match prop {
                "Category" => "ApplicationStatus".to_variant(),
                "Id" => APP_ID.to_variant(),
                "Title" => "GnomeASR".to_variant(),
                "Status" => "Active".to_variant(),
                "WindowId" => 0i32.to_variant(),
                "IconThemePath" => "".to_variant(),
                "Menu" => glib::variant::ObjectPath::try_from(MENU_PATH)
                    .expect("valid menu object path")
                    .to_variant(),
                "ItemIsMenu" => false.to_variant(),
                "IconName" => "".to_variant(),
                "IconPixmap" => icon_pixmap_variant(&st.icons),
                "OverlayIconName" | "AttentionIconName" | "AttentionMovieName" => "".to_variant(),
                "OverlayIconPixmap" | "AttentionIconPixmap" => empty_pixmap_variant(),
                "ToolTip" => tooltip_variant(st.icon_state, st.ui_lang),
                _ => "".to_variant(),
            }
        })
        .build()
}

fn register_menu(
    conn: &gio::DBusConnection,
    iface: &gio::DBusInterfaceInfo,
    state: &Rc<RefCell<TrayState>>,
    callbacks: &TrayCallbacks,
) -> Result<gio::RegistrationId, glib::Error> {
    let st_methods = state.clone();
    let cb_methods = callbacks.clone();

    conn.register_object(MENU_PATH, iface)
        .method_call(
            move |_conn, _sender, _path, _iface, method, params, invocation| match method {
                "GetLayout" => {
                    let parent_id = params.child_value(0).get::<i32>().unwrap_or(0);
                    let depth = params.child_value(1).get::<i32>().unwrap_or(-1);
                    let prop_names = params
                        .child_value(2)
                        .get::<Vec<String>>()
                        .unwrap_or_default();
                    let st = st_methods.borrow();
                    if let Some(layout) = build_menu_layout(
                        parent_id,
                        depth,
                        &prop_names,
                        st.is_recording,
                        st.is_visible,
                        st.ui_lang,
                    ) {
                        let reply =
                            glib::Variant::tuple_from_iter([st.revision.to_variant(), layout]);
                        invocation.return_value(Some(&reply));
                    } else {
                        invocation.return_error(
                            gio::DBusError::InvalidArgs,
                            &format!("Unknown menu item id {parent_id}"),
                        );
                    }
                }
                "GetGroupProperties" => {
                    let ids = params.child_value(0).get::<Vec<i32>>().unwrap_or_default();
                    let prop_names = params
                        .child_value(1)
                        .get::<Vec<String>>()
                        .unwrap_or_default();
                    let st = st_methods.borrow();
                    let items = menu_items(st.is_recording, st.is_visible, st.ui_lang);
                    let item_ty = glib::VariantTy::new("(ia{sv})").expect("valid group prop type");
                    let entries = items
                        .iter()
                        .filter(|it| ids.is_empty() || ids.contains(&it.id))
                        .map(|it| {
                            glib::Variant::tuple_from_iter([
                                it.id.to_variant(),
                                item_props_variant(it, &prop_names),
                            ])
                        });
                    let arr = glib::Variant::array_from_iter_with_type(item_ty, entries);
                    invocation.return_value(Some(&glib::Variant::tuple_from_iter([arr])));
                }
                "GetProperty" => {
                    let id = params.child_value(0).get::<i32>().unwrap_or(0);
                    let name = params.child_value(1).get::<String>().unwrap_or_default();
                    let st = st_methods.borrow();
                    let items = menu_items(st.is_recording, st.is_visible, st.ui_lang);
                    if let Some(item) = items.into_iter().find(|it| it.id == id) {
                        let val = single_item_prop(&item, &name).unwrap_or_else(|| "".to_variant());
                        invocation.return_value(Some(&glib::Variant::tuple_from_iter([
                            val.to_variant()
                        ])));
                    } else {
                        invocation.return_error(gio::DBusError::InvalidArgs, "Unknown menu id");
                    }
                }
                "Event" => {
                    let id = params.child_value(0).get::<i32>().unwrap_or(0);
                    let event_id = params.child_value(1).get::<String>().unwrap_or_default();
                    if event_id == "clicked" {
                        handle_menu_click(id, &cb_methods);
                    }
                    invocation.return_value(None);
                }
                "EventGroup" => {
                    let events_v = params.child_value(0);
                    let mut errors = Vec::<i32>::new();
                    for idx in 0..events_v.n_children() {
                        let entry = events_v.child_value(idx);
                        let id = entry.child_value(0).get::<i32>().unwrap_or(0);
                        let event_id = entry.child_value(1).get::<String>().unwrap_or_default();
                        if event_id == "clicked" && !handle_menu_click(id, &cb_methods) {
                            errors.push(id);
                        }
                    }
                    let err_arr = glib::Variant::array_from_fixed_array(&errors);
                    invocation.return_value(Some(&glib::Variant::tuple_from_iter([err_arr])));
                }
                "AboutToShow" => {
                    invocation
                        .return_value(Some(&glib::Variant::tuple_from_iter([false.to_variant()])));
                }
                "AboutToShowGroup" => {
                    let empty = glib::Variant::array_from_fixed_array::<i32>(&[]);
                    invocation.return_value(Some(&glib::Variant::tuple_from_iter([
                        empty.clone(),
                        empty,
                    ])));
                }
                _ => invocation.return_error(
                    gio::DBusError::UnknownMethod,
                    &format!("Unknown DBusMenu method: {method}"),
                ),
            },
        )
        .property(|_conn, _sender, _path, _iface, prop| match prop {
            "Version" => 3u32.to_variant(),
            "TextDirection" => "ltr".to_variant(),
            "Status" => "normal".to_variant(),
            "IconThemePath" => {
                let ty = glib::VariantTy::new("s").expect("valid string type");
                glib::Variant::array_from_iter_with_type(ty, std::iter::empty::<glib::Variant>())
            }
            _ => "".to_variant(),
        })
        .build()
}

fn handle_menu_click(id: i32, callbacks: &TrayCallbacks) -> bool {
    match id {
        1 => {
            (callbacks.on_toggle_recording)();
            true
        }
        2 => {
            (callbacks.on_toggle_window)();
            true
        }
        3 => {
            (callbacks.on_open_settings)();
            true
        }
        4 => {
            (callbacks.on_open_about)();
            true
        }
        6 => {
            (callbacks.on_quit)();
            true
        }
        7 => {
            (callbacks.on_open_editor)();
            true
        }
        _ => false,
    }
}

struct MenuItemSpec {
    id: i32,
    label: String,
    is_separator: bool,
}

fn menu_items(is_recording: bool, is_visible: bool, lang: UiLanguage) -> Vec<MenuItemSpec> {
    let rec_label = if is_recording {
        tr(lang, "tray_stop")
    } else {
        tr(lang, "tray_start")
    };
    let win_label = if is_visible {
        tr(lang, "tray_hide")
    } else {
        tr(lang, "tray_show")
    };
    vec![
        MenuItemSpec {
            id: 1,
            label: rec_label.to_string(),
            is_separator: false,
        },
        MenuItemSpec {
            id: 2,
            label: win_label.to_string(),
            is_separator: false,
        },
        MenuItemSpec {
            id: 7,
            label: tr(lang, "tray_voice_editor").to_string(),
            is_separator: false,
        },
        MenuItemSpec {
            id: 3,
            label: tr(lang, "tray_settings").to_string(),
            is_separator: false,
        },
        MenuItemSpec {
            id: 4,
            label: tr(lang, "tray_about").to_string(),
            is_separator: false,
        },
        MenuItemSpec {
            id: 5,
            label: String::new(),
            is_separator: true,
        },
        MenuItemSpec {
            id: 6,
            label: tr(lang, "tray_quit").to_string(),
            is_separator: false,
        },
    ]
}

fn wants_prop(names: &[String], key: &str) -> bool {
    names.is_empty() || names.iter().any(|n| n == key)
}

fn single_item_prop(item: &MenuItemSpec, key: &str) -> Option<glib::Variant> {
    match key {
        "type" if item.is_separator => Some("separator".to_variant()),
        "type" => Some("standard".to_variant()),
        "label" if !item.is_separator => Some(item.label.to_variant()),
        "enabled" => Some(true.to_variant()),
        "visible" => Some(true.to_variant()),
        _ => None,
    }
}

fn item_props_variant(item: &MenuItemSpec, names: &[String]) -> glib::Variant {
    let mut map: HashMap<&str, glib::Variant> = HashMap::new();
    if item.is_separator {
        if wants_prop(names, "type") {
            map.insert("type", "separator".to_variant());
        }
        if wants_prop(names, "visible") {
            map.insert("visible", true.to_variant());
        }
    } else {
        if wants_prop(names, "type") {
            map.insert("type", "standard".to_variant());
        }
        if wants_prop(names, "label") {
            map.insert("label", item.label.to_variant());
        }
        if wants_prop(names, "enabled") {
            map.insert("enabled", true.to_variant());
        }
        if wants_prop(names, "visible") {
            map.insert("visible", true.to_variant());
        }
    }
    map.to_variant()
}

pub fn build_menu_layout(
    parent_id: i32,
    depth: i32,
    property_names: &[String],
    is_recording: bool,
    is_visible: bool,
    ui_lang: UiLanguage,
) -> Option<glib::Variant> {
    let items = menu_items(is_recording, is_visible, ui_lang);
    let empty_children = || -> glib::Variant {
        let child_ty = glib::VariantTy::new("v").expect("valid variant child type");
        glib::Variant::array_from_iter_with_type(child_ty, std::iter::empty::<glib::Variant>())
    };

    if parent_id == 0 {
        let mut root_props: HashMap<&str, glib::Variant> = HashMap::new();
        if wants_prop(property_names, "children-display") {
            root_props.insert("children-display", "submenu".to_variant());
        }
        let children = if depth == 0 {
            empty_children()
        } else {
            let child_ty = glib::VariantTy::new("v").expect("valid variant child type");
            let nodes = items.iter().map(|it| {
                let node = glib::Variant::tuple_from_iter([
                    it.id.to_variant(),
                    item_props_variant(it, property_names),
                    empty_children(),
                ]);
                node.to_variant()
            });
            glib::Variant::array_from_iter_with_type(child_ty, nodes)
        };
        return Some(glib::Variant::tuple_from_iter([
            0i32.to_variant(),
            root_props.to_variant(),
            children,
        ]));
    }

    items.iter().find(|it| it.id == parent_id).map(|it| {
        glib::Variant::tuple_from_iter([
            it.id.to_variant(),
            item_props_variant(it, property_names),
            empty_children(),
        ])
    })
}

pub fn items_properties_updated_variant(
    is_recording: bool,
    is_visible: bool,
    ui_lang: UiLanguage,
) -> glib::Variant {
    let items = menu_items(is_recording, is_visible, ui_lang);
    let updated_ty = glib::VariantTy::new("(ia{sv})").expect("valid updated prop type");
    let updated_entries = items.iter().filter(|it| !it.is_separator).map(|it| {
        glib::Variant::tuple_from_iter([it.id.to_variant(), item_props_variant(it, &[])])
    });
    let updated_arr = glib::Variant::array_from_iter_with_type(updated_ty, updated_entries);

    let removed_ty = glib::VariantTy::new("(ias)").expect("valid removed prop type");
    let removed_arr =
        glib::Variant::array_from_iter_with_type(removed_ty, std::iter::empty::<glib::Variant>());

    glib::Variant::tuple_from_iter([updated_arr, removed_arr])
}

pub fn empty_pixmap_variant() -> glib::Variant {
    let item_ty = glib::VariantTy::new("(iiay)").expect("valid pixmap type");
    glib::Variant::array_from_iter_with_type(item_ty, std::iter::empty::<glib::Variant>())
}

pub fn icon_pixmap_variant(icons: &[(i32, i32, Vec<u8>)]) -> glib::Variant {
    let item_ty = glib::VariantTy::new("(iiay)").expect("valid pixmap type");
    let entries = icons.iter().map(|(w, h, data)| {
        glib::Variant::tuple_from_iter([
            w.to_variant(),
            h.to_variant(),
            glib::Variant::array_from_fixed_array(data),
        ])
    });
    glib::Variant::array_from_iter_with_type(item_ty, entries)
}

pub fn tooltip_variant(icon_state: TrayIconState, ui_lang: UiLanguage) -> glib::Variant {
    let sub = match icon_state {
        TrayIconState::Idle => tr(ui_lang, "tray_tooltip_idle"),
        TrayIconState::Recording => tr(ui_lang, "tray_tooltip_recording"),
        TrayIconState::RecordingWarning => tr(ui_lang, "tray_tooltip_warning"),
        TrayIconState::Transcribing => tr(ui_lang, "tray_tooltip_transcribing"),
    };
    glib::Variant::tuple_from_iter([
        "".to_variant(),
        empty_pixmap_variant(),
        "GnomeASR".to_variant(),
        sub.to_variant(),
    ])
}

pub fn build_icon_set(icon_state: TrayIconState) -> Vec<(i32, i32, Vec<u8>)> {
    vec![
        generate_tray_icon(24, icon_state),
        generate_tray_icon(48, icon_state),
    ]
}

/// Renders the GnomeASR waveform badge and converts Cairo's premultiplied
/// native-endian ARGB32 surface into SNI's un-premultiplied network-byte-order `[A, R, G, B]`.
pub fn generate_tray_icon(size: i32, icon_state: TrayIconState) -> (i32, i32, Vec<u8>) {
    let surface = cairo::ImageSurface::create(cairo::Format::ARgb32, size, size)
        .expect("Failed to create Cairo surface");
    {
        let cr = cairo::Context::new(&surface).expect("Failed to create Cairo context");
        cr.set_operator(cairo::Operator::Clear);
        cr.paint().ok();
        cr.set_operator(cairo::Operator::Over);

        let scale = size as f64 / 48.0;
        let x = 2.0 * scale;
        let y = 2.0 * scale;
        let w = 44.0 * scale;
        let h = 44.0 * scale;
        let r = 11.0 * scale;

        let draw_rounded_rect = |cr: &cairo::Context| {
            let deg = std::f64::consts::PI / 180.0;
            cr.new_sub_path();
            cr.arc(x + w - r, y + r, r, -90.0 * deg, 0.0 * deg);
            cr.arc(x + w - r, y + h - r, r, 0.0 * deg, 90.0 * deg);
            cr.arc(x + r, y + h - r, r, 90.0 * deg, 180.0 * deg);
            cr.arc(x + r, y + r, r, 180.0 * deg, 270.0 * deg);
            cr.close_path();
        };

        let bg_pat = cairo::LinearGradient::new(0.0, 0.0, size as f64, size as f64);
        match icon_state {
            TrayIconState::Idle => {
                bg_pat.add_color_stop_rgba(0.0, 0.11, 0.09, 0.18, 0.96);
                bg_pat.add_color_stop_rgba(1.0, 0.07, 0.10, 0.19, 0.96);
            }
            TrayIconState::Recording => {
                bg_pat.add_color_stop_rgba(0.0, 0.93, 0.25, 0.56, 1.0);
                bg_pat.add_color_stop_rgba(1.0, 0.55, 0.27, 0.94, 1.0);
            }
            TrayIconState::RecordingWarning => {
                bg_pat.add_color_stop_rgba(0.0, 0.98, 0.45, 0.09, 1.0);
                bg_pat.add_color_stop_rgba(1.0, 0.92, 0.28, 0.16, 1.0);
            }
            TrayIconState::Transcribing => {
                bg_pat.add_color_stop_rgba(0.0, 0.49, 0.23, 0.93, 1.0);
                bg_pat.add_color_stop_rgba(1.0, 0.23, 0.51, 0.96, 1.0);
            }
        }
        draw_rounded_rect(&cr);
        cr.set_source(&bg_pat).ok();
        cr.fill_preserve().ok();

        match icon_state {
            TrayIconState::Idle => cr.set_source_rgba(0.72, 0.68, 0.95, 0.45),
            _ => cr.set_source_rgba(1.0, 1.0, 1.0, 0.40),
        }
        cr.set_line_width(1.6 * scale);
        cr.stroke().ok();

        // 5-bar Neon Wave glyph
        let bar_heights: [f64; 5] = match icon_state {
            TrayIconState::Idle => [12.0, 22.0, 28.0, 20.0, 12.0],
            TrayIconState::Recording => [16.0, 28.0, 32.0, 26.0, 18.0],
            TrayIconState::RecordingWarning => [18.0, 30.0, 26.0, 30.0, 16.0],
            TrayIconState::Transcribing => [22.0, 14.0, 28.0, 14.0, 22.0],
        };

        if icon_state == TrayIconState::Idle {
            let wave_pat =
                cairo::LinearGradient::new(8.0 * scale, 10.0 * scale, 40.0 * scale, 38.0 * scale);
            wave_pat.add_color_stop_rgb(0.0, 0.96, 0.45, 0.71);
            wave_pat.add_color_stop_rgb(0.5, 0.65, 0.55, 0.98);
            wave_pat.add_color_stop_rgb(1.0, 0.38, 0.65, 0.98);
            cr.set_source(&wave_pat).ok();
        } else {
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.98);
        }

        let bar_w = 3.6 * scale;
        let gap = 3.2 * scale;
        let total_w = 5.0 * bar_w + 4.0 * gap;
        let start_x = (size as f64 - total_w) / 2.0;
        let center_y = size as f64 / 2.0;

        for (idx, &bh) in bar_heights.iter().enumerate() {
            let bx = start_x + idx as f64 * (bar_w + gap);
            let scaled_h = bh * scale;
            let by = center_y - scaled_h / 2.0;
            let br = bar_w / 2.0;
            let deg = std::f64::consts::PI / 180.0;
            cr.new_sub_path();
            cr.arc(bx + bar_w - br, by + br, br, -90.0 * deg, 0.0 * deg);
            cr.arc(
                bx + bar_w - br,
                by + scaled_h - br,
                br,
                0.0 * deg,
                90.0 * deg,
            );
            cr.arc(bx + br, by + scaled_h - br, br, 90.0 * deg, 180.0 * deg);
            cr.arc(bx + br, by + br, br, 180.0 * deg, 270.0 * deg);
            cr.close_path();
            cr.fill().ok();
        }

        // Top-right status dot for active states
        if icon_state != TrayIconState::Idle {
            let dot_x = 38.5 * scale;
            let dot_y = 9.5 * scale;
            let dot_r = 4.2 * scale;
            cr.new_sub_path();
            cr.arc(dot_x, dot_y, dot_r, 0.0, std::f64::consts::TAU);
            match icon_state {
                TrayIconState::Recording => cr.set_source_rgba(1.0, 0.25, 0.35, 1.0),
                TrayIconState::RecordingWarning => cr.set_source_rgba(1.0, 0.92, 0.35, 1.0),
                TrayIconState::Transcribing => cr.set_source_rgba(0.45, 0.95, 1.0, 1.0),
                TrayIconState::Idle => {}
            }
            cr.fill_preserve().ok();
            cr.set_source_rgba(1.0, 1.0, 1.0, 0.95);
            cr.set_line_width(1.2 * scale);
            cr.stroke().ok();
        }
    }

    surface.flush();
    let data = surface.take_data().expect("Failed to get surface data");
    let mut argb_data = Vec::with_capacity(data.len());

    for chunk in data.as_chunks::<4>().0 {
        let px = u32::from_ne_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        let a = ((px >> 24) & 0xff) as u8;
        let r_pre = ((px >> 16) & 0xff) as u8;
        let g_pre = ((px >> 8) & 0xff) as u8;
        let b_pre = (px & 0xff) as u8;

        match a {
            0 => argb_data.extend_from_slice(&[0, 0, 0, 0]),
            255 => argb_data.extend_from_slice(&[255, r_pre, g_pre, b_pre]),
            _ => {
                let unpre =
                    |c: u8| -> u8 { ((c as u32 * 255 + (a as u32 / 2)) / a as u32).min(255) as u8 };
                argb_data.extend_from_slice(&[a, unpre(r_pre), unpre(g_pre), unpre(b_pre)]);
            }
        }
    }

    (size, size, argb_data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_tray_states_render_unpremultiplied_argb_and_valid_dbus_signatures() {
        for state in [
            TrayIconState::Idle,
            TrayIconState::Recording,
            TrayIconState::RecordingWarning,
            TrayIconState::Transcribing,
        ] {
            let icons = build_icon_set(state);
            assert_eq!(icons.len(), 2);
            let (w24, h24, d24) = &icons[0];
            assert_eq!((*w24, *h24, d24.len()), (24, 24, 24 * 24 * 4));
            let (w48, h48, d48) = &icons[1];
            assert_eq!((*w48, *h48, d48.len()), (48, 48, 48 * 48 * 4));
            assert_eq!(&d48[0..4], &[0, 0, 0, 0]);
            let center = (24 * 48 + 24) * 4;
            assert!(d48[center] > 200);

            let pixmap = icon_pixmap_variant(&icons);
            assert_eq!(pixmap.type_().as_str(), "a(iiay)");
            let tip = tooltip_variant(state, UiLanguage::En);
            assert_eq!(tip.type_().as_str(), "(sa(iiay)ss)");
        }

        assert_eq!(empty_pixmap_variant().type_().as_str(), "a(iiay)");
        let layout = build_menu_layout(0, -1, &[], false, true, UiLanguage::Ru).unwrap();
        let full_reply = glib::Variant::tuple_from_iter([1u32.to_variant(), layout]);
        assert_eq!(full_reply.type_().as_str(), "(u(ia{sv}av))");

        let props_update = items_properties_updated_variant(true, false, UiLanguage::Ru);
        assert_eq!(props_update.type_().as_str(), "(a(ia{sv})a(ias))");

        let idle_en = menu_items(false, true, UiLanguage::En);
        let rec_en = menu_items(true, false, UiLanguage::En);
        let rec_ru = menu_items(true, false, UiLanguage::Ru);
        let rec_uk = menu_items(true, false, UiLanguage::Uk);
        assert_ne!(idle_en[0].label, rec_en[0].label);
        assert_ne!(idle_en[1].label, rec_en[1].label);
        assert_ne!(rec_en[0].label, rec_ru[0].label);
        assert_ne!(rec_ru[0].label, rec_uk[0].label);

        let editor_en = idle_en.iter().find(|it| it.id == 7).unwrap();
        let editor_ru = rec_ru.iter().find(|it| it.id == 7).unwrap();
        let editor_uk = rec_uk.iter().find(|it| it.id == 7).unwrap();
        assert_eq!(editor_en.label, "Voice Editor");
        assert_ne!(editor_en.label, editor_ru.label);
        assert_ne!(editor_ru.label, editor_uk.label);
    }
}
