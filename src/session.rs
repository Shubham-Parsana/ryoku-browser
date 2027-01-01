use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{Align, Box as GtkBox, Button, Image, Label, Orientation};
use webkit6::{CookieAcceptPolicy, CookiePersistentStorage, NetworkSession};

struct DownloadTracker {
    active: usize,
    last_file: Option<String>,
}

pub fn downloads_dir() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let dir = PathBuf::from(home).join("Downloads");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

fn unique_download_path(dir: &Path, suggested: &str) -> PathBuf {
    // Strip any path traversal or directories from server-provided filename
    let safe_name = Path::new(suggested)
        .file_name()
        .and_then(|n| n.to_str())
        .filter(|n| !n.is_empty() && *n != "." && *n != "..")
        .unwrap_or("download");

    let candidate = dir.join(safe_name);
    if !candidate.exists() {
        return candidate;
    }

    let stem = Path::new(safe_name)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("download");
    let ext = Path::new(safe_name).extension().and_then(|e| e.to_str());

    for n in 1..10_000 {
        let numbered = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        let path = dir.join(numbered);
        if !path.exists() {
            return path;
        }
    }

    candidate
}

pub fn create_download_button() -> (Button, Image, Label) {
    let icon = Image::builder()
        .icon_name("folder-download-symbolic")
        .pixel_size(14)
        .valign(Align::Center)
        .build();

    let label = Label::builder()
        .label("")
        .valign(Align::Center)
        .css_classes(["ryoku-download-label"])
        .build();

    let content = GtkBox::new(Orientation::Horizontal, 5);
    content.set_valign(Align::Center);
    content.append(&icon);
    content.append(&label);

    let btn = Button::builder()
        .child(&content)
        .visible(false)
        .valign(Align::Center)
        .tooltip_text("Click to open ~/Downloads")
        .css_classes(["flat", "ryoku-download-btn"])
        .build();

    btn.connect_clicked(|_| {
        let dir = downloads_dir();
        let _ = Command::new("xdg-open").arg(dir).spawn();
    });

    (btn, icon, label)
}

pub fn create_network_session(
    dl_btn: Button,
    dl_icon: Image,
    dl_label: Label,
) -> NetworkSession {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    let data_dir = PathBuf::from(&home).join(".local/share/ryoku-browser");
    let cache_dir = PathBuf::from(&home).join(".cache/ryoku-browser/webkit");
    let _ = std::fs::create_dir_all(&data_dir);
    let _ = std::fs::create_dir_all(&cache_dir);

    let data_str = data_dir.to_string_lossy();
    let cache_str = cache_dir.to_string_lossy();
    let session = NetworkSession::new(Some(&data_str), Some(&cache_str));
    session.set_persistent_credential_storage_enabled(true);

    if let Some(cookie_mgr) = session.cookie_manager() {
        let cookies_db = data_dir.join("cookies.sqlite");
        cookie_mgr.set_persistent_storage(
            &cookies_db.to_string_lossy(),
            CookiePersistentStorage::Sqlite,
        );
        cookie_mgr.set_accept_policy(CookieAcceptPolicy::NoThirdParty);
    }

    let tracker = Rc::new(RefCell::new(DownloadTracker {
        active: 0,
        last_file: None,
    }));

    session.connect_download_started(move |_, download| {
        {
            let mut tr = tracker.borrow_mut();
            tr.active += 1;
        }

        dl_btn.set_visible(true);
        dl_btn.add_css_class("downloading");
        dl_icon.set_icon_name(Some("folder-download-symbolic"));
        dl_label.set_text("0%");

        let tr_dest = tracker.clone();
        let btn_dest = dl_btn.clone();
        download.connect_decide_destination(move |dl, suggested_filename| {
            let dest = unique_download_path(&downloads_dir(), suggested_filename);
            let file_name = dest
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(suggested_filename)
                .to_string();

            tr_dest.borrow_mut().last_file = Some(file_name.clone());
            btn_dest.set_tooltip_text(Some(&format!(
                "Downloading {file_name} — click to open ~/Downloads"
            )));
            eprintln!("[download] saving to {}", dest.display());
            dl.set_destination(&dest.to_string_lossy());
            true
        });

        let lbl_prog = dl_label.clone();
        download.connect_estimated_progress_notify(move |dl| {
            let pct = (dl.estimated_progress() * 100.0).round() as u32;
            lbl_prog.set_text(&format!("{pct}%"));
        });

        let tr_fail = tracker.clone();
        let btn_fail = dl_btn.clone();
        let icon_fail = dl_icon.clone();
        let lbl_fail = dl_label.clone();
        download.connect_failed(move |_, err| {
            eprintln!("[download] failed: {err}");
            let mut tr = tr_fail.borrow_mut();
            tr.active = tr.active.saturating_sub(1);
            if tr.active == 0 {
                btn_fail.remove_css_class("downloading");
                icon_fail.set_icon_name(Some("dialog-warning-symbolic"));
                lbl_fail.set_text("Failed");
                btn_fail.set_tooltip_text(Some(&format!("Download failed: {err}")));
            }
        });

        let tr_done = tracker.clone();
        let btn_done = dl_btn.clone();
        let icon_done = dl_icon.clone();
        let lbl_done = dl_label.clone();
        download.connect_finished(move |dl| {
            let mut tr = tr_done.borrow_mut();
            tr.active = tr.active.saturating_sub(1);
            if tr.active == 0 {
                btn_done.remove_css_class("downloading");
                if dl.estimated_progress() >= 0.99 || dl.destination().is_some() {
                    let name = tr.last_file.as_deref().unwrap_or("file");
                    icon_done.set_icon_name(Some("emblem-ok-symbolic"));
                    lbl_done.set_text("Saved");
                    btn_done.set_tooltip_text(Some(&format!(
                        "Saved {name} — click to open ~/Downloads"
                    )));
                    eprintln!("[download] finished: {name}");
                }
            }
        });
    });

    session
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unique_download_path_sanitizes_and_numbers() {
        let dir = std::env::temp_dir().join(format!("ryoku-dl-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Strips path traversal attempts
        let safe = unique_download_path(&dir, "../../etc/passwd");
        assert_eq!(safe, dir.join("passwd"));

        // Falls back on invalid names
        assert_eq!(unique_download_path(&dir, ".."), dir.join("download"));

        // Auto-numbers duplicates
        let first = unique_download_path(&dir, "archive.zip");
        assert_eq!(first, dir.join("archive.zip"));
        std::fs::write(&first, b"1").unwrap();

        let second = unique_download_path(&dir, "archive.zip");
        assert_eq!(second, dir.join("archive (1).zip"));
        std::fs::write(&second, b"2").unwrap();

        let third = unique_download_path(&dir, "archive.zip");
        assert_eq!(third, dir.join("archive (2).zip"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
