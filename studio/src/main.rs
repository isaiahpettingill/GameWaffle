#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
mod launcher;
mod starter_project;
mod v3_webview;
mod migration;

use std::path::PathBuf;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

#[cfg(target_os = "linux")]
fn use_desktop_file_chooser(window: &tauri::WebviewWindow) -> tauri::Result<()> {
    use gtk::prelude::*;
    use webkit2gtk::{FileChooserRequestExt, WebViewExt};

    window.with_webview(|platform| {
        platform.inner().connect_run_file_chooser(|view, request| {
            let parent = view
                .toplevel()
                .and_then(|widget| widget.downcast::<gtk::Window>().ok());
            let chooser = gtk::FileChooserNative::new(
                Some("Choose files"),
                parent.as_ref(),
                gtk::FileChooserAction::Open,
                None,
                None,
            );
            chooser.set_select_multiple(request.selects_multiple());
            if let Some(filter) = request.mime_types_filter() {
                filter.set_name(Some("Supported files"));
                chooser.add_filter(filter);
            }
            if chooser.run() == gtk::ResponseType::Accept {
                let files = chooser.filenames();
                let paths: Vec<_> = files.iter().filter_map(|path| path.to_str()).collect();
                if !paths.is_empty() {
                    request.select_files(&paths);
                    return true;
                }
            }
            request.cancel();
            true
        });
    })
}

fn main() {
    #[cfg(target_os = "linux")]
    if std::env::var_os("GTK_USE_PORTAL").is_none() {
        // Configure GTK before starting the webview or the Studio host.
        unsafe { std::env::set_var("GTK_USE_PORTAL", "1") };
    }
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|arg|arg=="--v3-compile"||arg=="--v3-migrate"){
        if args.len()!=3 {std::process::exit(2);}
        v3_webview::run(PathBuf::from(&args[1]),PathBuf::from(&args[2]),args[0]=="--v3-migrate");
        return;
    }
    // Set this before worker threads start. Standalone compiler CLIs may still use Node.
    unsafe {std::env::set_var("GAMEWAFFLE_V3_WEBVIEW",std::env::current_exe().expect("Studio executable")); }
    tauri::Builder::default()
        .setup(|app| {
            let exe = std::env::current_exe()?;
            let dir = exe.parent().ok_or("Missing install directory")?;
            let root = if dir.join("web-built/site/projects.html").is_file() {
                dir.to_owned()
            } else {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
            };
            let launcher = launcher::Launcher::start(root, std::env::args_os().skip(1).collect())
                .map_err(|error| std::io::Error::other(error.to_string()))?;
            let url = launcher.url.parse()?;
            app.manage(launcher);
            let window = WebviewWindowBuilder::new(app, "studio", WebviewUrl::External(url))
                .disable_drag_drop_handler()
                .initialization_script("window.__GAMEWAFFLE_STUDIO__ = true")
                .title("GameWaffle Studio")
                .inner_size(1280., 800.)
                .build()?;
            #[cfg(target_os = "linux")]
            use_desktop_file_chooser(&window)?;
            #[cfg(not(target_os = "linux"))]
            let _ = window;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("Could not start GameWaffle Studio");
}
