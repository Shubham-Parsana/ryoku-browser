#[path = "../src/session.rs"]
mod session;

use std::cell::Cell;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;
use gtk4::{Application, ApplicationWindow, Box as GtkBox, Orientation};
use webkit6::prelude::*;
use webkit6::{LoadEvent, PolicyDecisionType, ResponsePolicyDecision, Settings, WebView};

fn start_test_server(
    cookie_sent_back: Arc<AtomicBool>,
    popup_loaded: Arc<AtomicBool>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("failed to bind localhost test server");
    let port = listener.local_addr().unwrap().port();

    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut buf = [0u8; 4096];
            let n = stream.read(&mut buf).unwrap_or(0);
            if n == 0 {
                continue;
            }
            let req = String::from_utf8_lossy(&buf[..n]);
            let path = req
                .lines()
                .next()
                .and_then(|l| l.split_whitespace().nth(1))
                .unwrap_or("/");

            let resp = match path {
                "/set-cookie" => concat!(
                    "HTTP/1.1 200 OK\r\n",
                    "Content-Type: text/html\r\n",
                    "Set-Cookie: ryoku_test=persisted; Path=/; Max-Age=3600\r\n",
                    "Connection: close\r\n\r\n",
                    "<html><body>cookie set</body></html>"
                )
                .to_string(),
                "/verify-cookie" => {
                    if req.contains("ryoku_test=persisted") {
                        cookie_sent_back.store(true, Ordering::SeqCst);
                    }
                    concat!(
                        "HTTP/1.1 200 OK\r\n",
                        "Content-Type: text/html\r\n",
                        "Connection: close\r\n\r\n",
                        "<html><body>cookie verified</body></html>"
                    )
                    .to_string()
                }
                "/popup" => concat!(
                    "HTTP/1.1 200 OK\r\n",
                    "Content-Type: text/html\r\n",
                    "Connection: close\r\n\r\n",
                    "<html><body><script>window.open('/popup-child', '_blank');</script></body></html>"
                )
                .to_string(),
                "/popup-child" => {
                    popup_loaded.store(true, Ordering::SeqCst);
                    concat!(
                        "HTTP/1.1 200 OK\r\n",
                        "Content-Type: text/html\r\n",
                        "Connection: close\r\n\r\n",
                        "<html><body>child loaded</body></html>"
                    )
                    .to_string()
                }
                "/download" => concat!(
                    "HTTP/1.1 200 OK\r\n",
                    "Content-Type: application/octet-stream\r\n",
                    "Content-Disposition: attachment; filename=\"ryoku-smoke-test.bin\"\r\n",
                    "Content-Length: 17\r\n",
                    "Connection: close\r\n\r\n",
                    "RYOKU_DOWNLOAD_OK"
                )
                .to_string(),
                _ => "HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n".to_string(),
            };

            let _ = stream.write_all(resp.as_bytes());
        }
    });

    format!("http://127.0.0.1:{port}")
}

fn main() {
    let passed = Rc::new(Cell::new(false));
    let app = Application::builder()
        .application_id("dev.ryoku.Browser.SelfTest")
        .build();

    let passed_act = passed.clone();
    app.connect_activate(move |app| {
        let cookie_sent_back = Arc::new(AtomicBool::new(false));
        let popup_loaded = Arc::new(AtomicBool::new(false));
        let popup_created = Rc::new(Cell::new(false));

        let base = start_test_server(cookie_sent_back.clone(), popup_loaded.clone());
        let dl_path = session::downloads_dir().join("ryoku-smoke-test.bin");
        let _ = std::fs::remove_file(&dl_path);

        let (dl_btn, dl_icon, dl_label) = session::create_download_button();
        let net_session = session::create_network_session(dl_btn, dl_icon, dl_label.clone());

        let settings = Settings::builder()
            .javascript_can_open_windows_automatically(true)
            .build();

        let wv = WebView::builder()
            .network_session(&net_session)
            .settings(&settings)
            .build();

        let container = GtkBox::new(Orientation::Vertical, 0);
        container.append(&wv);

        let win = ApplicationWindow::builder()
            .application(app)
            .title("Ryoku Self-Test")
            .default_width(240)
            .default_height(160)
            .child(&container)
            .build();

        // Test 2: connect_create -> related tab
        let popup_created_c = popup_created.clone();
        let container_c = container.clone();
        wv.connect_create(move |parent, _| {
            popup_created_c.set(true);
            let child = WebView::builder().related_view(parent).build();
            container_c.append(&child);
            child.upcast()
        });

        // Test 3: decide-policy -> NetworkSession download
        wv.connect_decide_policy(move |_, decision, decision_type| {
            if decision_type == PolicyDecisionType::Response {
                if let Ok(resp) = decision.clone().downcast::<ResponsePolicyDecision>() {
                    if !resp.is_mime_type_supported() {
                        decision.download();
                        return true;
                    }
                }
            }
            false
        });

        let step = Rc::new(Cell::new(0u8));
        let step_load = step.clone();
        let base_load = base.clone();
        wv.connect_load_changed(move |view, event| {
            if event != LoadEvent::Finished {
                return;
            }
            let uri = view.uri().map(|u| u.to_string()).unwrap_or_default();
            if uri.ends_with("/set-cookie") && step_load.get() == 0 {
                step_load.set(1);
                view.load_uri(&format!("{base_load}/verify-cookie"));
            } else if uri.ends_with("/verify-cookie") && step_load.get() == 1 {
                step_load.set(2);
                view.load_uri(&format!("{base_load}/popup"));
            }
        });

        win.present();
        wv.load_uri(&format!("{base}/set-cookie"));

        let dl_started = Rc::new(Cell::new(false));
        let ticks = Rc::new(Cell::new(0u32));
        let wv_poll = wv.clone();
        let win_poll = win.clone();
        let passed_poll = passed_act.clone();

        glib::timeout_add_local(Duration::from_millis(250), move || {
            ticks.set(ticks.get() + 1);

            if step.get() == 2 && popup_loaded.load(Ordering::SeqCst) && !dl_started.get() {
                dl_started.set(true);
                wv_poll.load_uri(&format!("{base}/download"));
            }

            let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
            let cookies_db = PathBuf::from(home).join(".local/share/ryoku-browser/cookies.sqlite");

            let cookie_ok = cookie_sent_back.load(Ordering::SeqCst) && cookies_db.exists();
            let popup_ok = popup_created.get() && popup_loaded.load(Ordering::SeqCst);
            let dl_ok = dl_label.text() == "Saved"
                && std::fs::read_to_string(&dl_path)
                    .map(|s| s == "RYOKU_DOWNLOAD_OK")
                    .unwrap_or(false);

            if (cookie_ok && popup_ok && dl_ok) || ticks.get() >= 40 {
                println!(
                    "[{}] Persistent cookies & SQLite store ({})",
                    if cookie_ok { "PASS" } else { "FAIL" },
                    cookies_db.display()
                );
                println!(
                    "[{}] New-tab / popup link creation (connect_create)",
                    if popup_ok { "PASS" } else { "FAIL" }
                );
                println!(
                    "[{}] File download via decide-policy + NetworkSession",
                    if dl_ok { "PASS" } else { "FAIL" }
                );

                let _ = std::fs::remove_file(&dl_path);
                passed_poll.set(cookie_ok && popup_ok && dl_ok);
                win_poll.close();
                return glib::ControlFlow::Break;
            }

            glib::ControlFlow::Continue
        });
    });

    app.run();

    if !passed.get() {
        std::process::exit(1);
    }
}
