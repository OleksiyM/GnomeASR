use gio::prelude::*;
use gnome_asr::config::APP_ID;
use gnome_asr::ui::AppController;
use gtk::glib;
use std::cell::RefCell;
use std::rc::Rc;

const HELP_TEXT: &str = "\
GnomeASR — Instant RAM-only voice dictation for GNOME Wayland

Usage:
  gnome-asr [OPTIONS]

Options:
  --toggle               Toggle recording in the running instance
  --show                 Show and focus the GnomeASR window
  --edit                 Open the Voice Editor window
  --background, --minimized
                         Start quietly in the top-bar tray
  --quit                 Quit the running instance
  -V, --version          Print version and exit
  -h, --help             Print this help message and exit
";

fn main() -> glib::ExitCode {
    let raw_args: Vec<String> = std::env::args().collect();
    if raw_args.iter().any(|a| a == "--version" || a == "-V") {
        println!("gnome-asr {}", env!("CARGO_PKG_VERSION"));
        return glib::ExitCode::SUCCESS;
    }
    if raw_args.iter().any(|a| a == "--help" || a == "-h") {
        print!("{HELP_TEXT}");
        return glib::ExitCode::SUCCESS;
    }

    let app = adw::Application::builder()
        .application_id(APP_ID)
        .flags(gio::ApplicationFlags::HANDLES_COMMAND_LINE)
        .build();

    let controller: Rc<RefCell<Option<Rc<AppController>>>> = Rc::new(RefCell::new(None));
    let hold_guard: Rc<RefCell<Option<gio::ApplicationHoldGuard>>> = Rc::new(RefCell::new(None));

    let ctrl_cmd = controller.clone();
    let hold_cmd = hold_guard.clone();
    app.connect_command_line(move |app, cmdline| {
        let args: Vec<String> = cmdline
            .arguments()
            .into_iter()
            .filter_map(|s| s.into_string().ok())
            .collect();

        let toggle = args.iter().any(|a| a == "--toggle");
        let show = args.iter().any(|a| a == "--show");
        let edit = args.iter().any(|a| a == "--edit");
        let background = args
            .iter()
            .any(|a| a == "--background" || a == "--minimized");
        let quit = args.iter().any(|a| a == "--quit");

        if quit {
            if let Some(c) = ctrl_cmd.borrow().as_ref() {
                c.quit_app();
            } else {
                app.quit();
            }
            return glib::ExitCode::SUCCESS;
        }

        let is_first_start = ctrl_cmd.borrow().is_none();
        if is_first_start {
            // Keep app alive when main window is hidden in the tray.
            *hold_cmd.borrow_mut() = Some(app.hold());
            let start_hidden = background || toggle || edit;
            let built = AppController::build(app, start_hidden);
            *ctrl_cmd.borrow_mut() = Some(built);
        }

        if let Some(c) = ctrl_cmd.borrow().as_ref() {
            if edit {
                c.open_voice_editor(None);
            } else if show {
                c.show_window();
            } else if toggle {
                c.toggle_recording(true);
            } else if !is_first_start && !background {
                c.show_window();
            }
        }

        glib::ExitCode::SUCCESS
    });

    app.run()
}
