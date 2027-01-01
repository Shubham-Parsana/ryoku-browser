use std::path::PathBuf;

use gtk4::gio;
use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow, Box as GtkBox, CssProvider, Entry, Orientation};
use webkit6::prelude::*;
use webkit6::{UserContentManager, WebView};

const APP_ID: &str = "dev.ryoku.Browser";

fn theme_css_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config/ryoku/themed/ryoku-browser.css")
}

fn attach_live_theme(window: &ApplicationWindow) {
    let path = theme_css_path();
    let provider = CssProvider::new();

    if path.exists() {
        provider.load_from_path(&path);
    }

    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER,
        );
    }

    let file = gio::File::for_path(&path);
    if let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
        let reload_provider = provider.clone();
        let reload_path = path.clone();

        monitor.connect_changed(move |_, _, _, event| {
            use gio::FileMonitorEvent::*;
            if matches!(event, Changed | ChangesDoneHint | Created | Renamed)
                && reload_path.exists()
            {
                reload_provider.load_from_path(&reload_path);
            }
        });

        // Keep the FileMonitor alive until the window closes
        window.connect_destroy(move |_| {
            let _ = &monitor;
        });
    }
}

fn normalize_url(input: &str) -> String {
    let trimmed = input.trim();
    if trimmed.contains("://") {
        trimmed.to_string()
    } else if trimmed.contains('.') && !trimmed.contains(' ') {
        format!("https://{trimmed}")
    } else {
        format!("https://duckduckgo.com/?q={}", trimmed.replace(' ', "+"))
    }
}

fn build_ui(app: &Application) {
    let ucm = UserContentManager::new();
    let webview = WebView::builder()
        .user_content_manager(&ucm)
        .vexpand(true)
        .hexpand(true)
        .build();

    let url_bar = Entry::builder()
        .placeholder_text("Search or enter URL...")
        .css_classes(["ryoku-url-bar"])
        .build();

    let wv_nav = webview.clone();
    url_bar.connect_activate(move |entry| {
        wv_nav.load_uri(&normalize_url(&entry.text()));
    });

    let bar_sync = url_bar.clone();
    webview.connect_uri_notify(move |wv| {
        if let Some(uri) = wv.uri() {
            bar_sync.set_text(&uri);
        }
    });

    let root = GtkBox::new(Orientation::Vertical, 0);
    root.add_css_class("ryoku-shell-chrome");
    root.append(&url_bar);
    root.append(&webview);

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Ryoku Browser")
        .default_width(1280)
        .default_height(800)
        .decorated(false) // Clean borderless chrome for tiling WMs
        .child(&root)
        .build();

    attach_live_theme(&window);
    webview.load_uri("https://duckduckgo.com");
    window.present();
}

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}
