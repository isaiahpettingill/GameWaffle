#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
use std::{
    io::{BufRead, BufReader},
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::Mutex,
};
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};
struct Host(Mutex<Child>);
impl Drop for Host {
    fn drop(&mut self) {
        if let Ok(child) = self.0.get_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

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
    tauri::Builder::default()
        .setup(|app| {
            let exe = std::env::current_exe()?;
            let dir = exe.parent().ok_or("Missing install directory")?;
            let root = if dir.join("src/server.mjs").is_file() {
                dir.to_owned()
            } else {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
            };
            let bundled = root.join(if cfg!(windows) { "node.exe" } else { "node" });
            let mut command = Command::new(if bundled.is_file() {
                bundled
            } else {
                PathBuf::from("node")
            });
            command
                .current_dir(root)
                .args(["src/server.mjs", "--port", "0"])
                .args(std::env::args_os().skip(1))
                .env("GW_PARENT_PIPE", "1")
                .stdin(Stdio::piped())
                .stdout(Stdio::piped());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                command.creation_flags(0x08000000);
            }
            let mut child = command.spawn()?;
            let output = child.stdout.take().ok_or("Missing Studio output")?;
            app.manage(Host(Mutex::new(child)));
            let line = BufReader::new(output)
                .lines()
                .next()
                .ok_or("Studio host exited during startup")??;
            let port: u16 = line
                .rsplit(':')
                .next()
                .ok_or("Missing Studio port")?
                .parse()?;
            let host = app.handle().clone();
            let window = WebviewWindowBuilder::new(
                app,
                "studio",
                WebviewUrl::External(format!("http://127.0.0.1:{port}").parse()?),
            )
            .disable_drag_drop_handler()
            .initialization_script("window.__GAMEWAFFLE_STUDIO__ = true")
            .on_navigation(move |url| {
                if url.scheme() != "http"
                    || !matches!(url.host_str(), Some("127.0.0.1" | "localhost"))
                    || url.path() != "/__playtest"
                {
                    return true;
                }
                let mut game = url.clone();
                game.set_path("/player.html");
                let app = host.clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(window) = app.get_webview_window("playtest") {
                        let _ = window.navigate(game);
                        let _ = window.set_focus();
                        return;
                    }
                    let parent = app.clone();
                    let result =
                        WebviewWindowBuilder::new(&app, "playtest", WebviewUrl::External(game))
                            .title("GameWaffle Playtest")
                            .inner_size(960., 640.)
                            .on_navigation(move |next| {
                                if next.path() != "/__stop_playtest" {
                                    return true;
                                }
                                let handle = parent.clone();
                                tauri::async_runtime::spawn(async move {
                                    if let Some(window) = handle.get_webview_window("playtest") {
                                        let _ = window.close();
                                    }
                                    if let Some(editor) = handle.get_webview_window("studio") {
                                        let _ = editor.set_focus();
                                    }
                                });
                                false
                            })
                            .initialization_script("window.__GAMEWAFFLE_PLAYTEST__ = true")
                            .build();
                    match result {
                        #[cfg(target_os = "linux")]
                        Ok(window) => {
                            use webkit2gtk::{SettingsExt, WebViewExt};
                            if let Err(error) = window.with_webview(|platform| {
                                if let Some(settings) = platform.inner().settings() {
                                    settings.set_media_playback_requires_user_gesture(false);
                                }
                            }) {
                                eprintln!("Could not configure playtest audio: {error}");
                            }
                        }
                        #[cfg(not(target_os = "linux"))]
                        Ok(_) => {}
                        Err(error) => eprintln!("Could not open playtest: {error}"),
                    }
                });
                false
            })
            .title("GameWaffle Studio")
            .inner_size(1280., 800.)
            .build()?;
            #[cfg(target_os = "linux")]
            use_desktop_file_chooser(&window)?;
            #[cfg(not(target_os = "linux"))]
            let _ = window;
            Ok(())
        })
        .on_window_event(|window, event| {
            if window.label() == "studio" && matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(game) = window.app_handle().get_webview_window("playtest") {
                    let _ = game.close();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("Could not start GameWaffle Studio");
}
