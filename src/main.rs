mod adblock;
mod session;

use std::cell::RefCell;
use adblock::AdBlocker;
use std::path::PathBuf;
use std::rc::Rc;

use gtk4::gdk::{Key, ModifierType, RGBA};
use gtk4::gio;
use gtk4::glib::Propagation;
use gtk4::pango::EllipsizeMode;
use gtk4::prelude::*;
use gtk4::{
    Align, Application, ApplicationWindow, Box as GtkBox, Button, CssProvider, Entry,
    EventControllerKey, GestureClick, Image, Label, Orientation, PolicyType, ProgressBar,
    PropagationPhase, ScrolledWindow, Settings as GtkSettings, Stack, StackTransitionType,
};
use webkit6::prelude::*;
use webkit6::{LoadEvent, NetworkSession, PolicyDecisionType, ResponsePolicyDecision, UserContentManager, WebView};

const APP_ID: &str = "dev.ryoku.Browser";
const NEWTAB_URL: &str = "ryoku://newtab/";

#[derive(Clone)]
struct Palette {
    bg: String,
    surface: String,
    surface_high: String,
    fg: String,
    muted: String,
    accent: String,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            bg: "#0b0d10".into(),
            surface: "#14171c".into(),
            surface_high: "#1f242d".into(),
            fg: "#e6edf3".into(),
            muted: "#9aa4b2".into(),
            accent: "#96caf7".into(),
        }
    }
}

impl Palette {
    fn load(path: &PathBuf) -> Self {
        let mut p = Self::default();
        let Ok(content) = std::fs::read_to_string(path) else {
            return p;
        };

        for line in content.lines() {
            let trimmed = line.trim().trim_end_matches(';');
            let Some(rest) = trimmed.strip_prefix("@define-color ") else {
                continue;
            };
            let mut parts = rest.split_whitespace();
            let (Some(name), Some(val)) = (parts.next(), parts.next()) else {
                continue;
            };
            if !val.starts_with('#') || val.len() < 7 {
                continue;
            }
            match name {
                "ryoku_bg" => p.bg = val.to_string(),
                "ryoku_surface" => p.surface = val.to_string(),
                "ryoku_surface_high" => p.surface_high = val.to_string(),
                "ryoku_fg" => p.fg = val.to_string(),
                "ryoku_muted" => p.muted = val.to_string(),
                "ryoku_accent" => p.accent = val.to_string(),
                _ => {}
            }
        }
        p
    }
}

fn rgba(hex: &str, alpha: f32) -> String {
    let h = hex.trim_start_matches('#');
    if h.len() >= 6 {
        let r = u8::from_str_radix(&h[0..2], 16).unwrap_or(15);
        let g = u8::from_str_radix(&h[2..4], 16).unwrap_or(17);
        let b = u8::from_str_radix(&h[4..6], 16).unwrap_or(23);
        format!("rgba({r}, {g}, {b}, {alpha:.2})")
    } else {
        format!("rgba(15, 17, 23, {alpha:.2})")
    }
}

fn build_gtk_css(p: &Palette) -> String {
    format!(
        r#"
window.ryoku-window,
window.ryoku-window .ryoku-shell-chrome {{
  background-color: {win_bg};
  color: {fg};
}}

window.ryoku-window .ryoku-header {{
  background-color: {header_bg};
  border-bottom: 1px solid {hairline};
  padding: 6px 10px 6px 10px;
}}

window.ryoku-window .ryoku-tab-row {{
  margin-bottom: 5px;
}}

window.ryoku-window .ryoku-tab {{
  background-color: transparent;
  border: 1px solid transparent;
  border-radius: 8px;
  padding: 0 5px 0 8px;
  min-height: 28px;
  min-width: 110px;
  transition: background-color 120ms ease, border-color 120ms ease;
}}

window.ryoku-window .ryoku-tab:hover {{
  background-color: {tab_hover};
}}

window.ryoku-window .ryoku-tab.active {{
  background-color: {tab_active};
  border-color: {tab_active_border};
}}

window.ryoku-window .ryoku-tab-title {{
  font-size: 12px;
  font-weight: 500;
  color: {muted};
}}

window.ryoku-window .ryoku-tab.active .ryoku-tab-title {{
  color: {fg};
}}

window.ryoku-window .ryoku-tab-icon {{
  color: {muted};
}}

window.ryoku-window .ryoku-tab.active .ryoku-tab-icon {{
  color: {accent};
}}

window.ryoku-window button.ryoku-tab-close {{
  background-color: transparent;
  background-image: none;
  border: none;
  box-shadow: none;
  outline: none;
  min-width: 18px;
  min-height: 18px;
  padding: 0;
  margin: 0;
  border-radius: 999px;
  color: {muted};
  opacity: 0.65;
  transition: background-color 100ms ease, opacity 100ms ease;
}}

window.ryoku-window button.ryoku-tab-close:hover {{
  background-color: {close_hover};
  color: {fg};
  opacity: 1;
}}

window.ryoku-window button.ryoku-nav-btn {{
  background-color: transparent;
  background-image: none;
  border: none;
  box-shadow: none;
  outline: none;
  min-width: 28px;
  min-height: 28px;
  padding: 0;
  margin: 0;
  border-radius: 999px;
  color: {fg_soft};
  transition: background-color 120ms ease, color 120ms ease;
}}

window.ryoku-window button.ryoku-nav-btn:hover {{
  background-color: {tab_hover};
  color: {fg};
}}

window.ryoku-window button.ryoku-nav-btn:disabled {{
  opacity: 0.30;
}}

window.ryoku-window button.ryoku-nav-btn.ryoku-shield-on {{
  color: {accent};
}}

window.ryoku-window button.ryoku-download-btn {{
  background-color: {tab_hover};
  background-image: none;
  border: 1px solid {hairline};
  box-shadow: none;
  outline: none;
  min-height: 26px;
  padding: 0 10px;
  border-radius: 999px;
  font-size: 11px;
  font-weight: 500;
  color: {fg};
  transition: background-color 120ms ease, border-color 120ms ease;
}}

window.ryoku-window button.ryoku-download-btn.downloading {{
  border-color: {url_focus};
  color: {accent};
}}

window.ryoku-window button.ryoku-download-btn:hover {{
  background-color: {tab_active};
}}

window.ryoku-window entry.ryoku-url-bar {{
  background-color: {url_bg};
  background-image: none;
  border: 1px solid {hairline};
  border-radius: 999px;
  box-shadow: none;
  outline: none;
  min-height: 30px;
  padding: 0 12px;
  font-size: 13px;
  color: {fg};
  transition: border-color 140ms ease, background-color 140ms ease;
}}

window.ryoku-window entry.ryoku-url-bar > text {{
  background-color: transparent;
  min-height: 0;
}}

window.ryoku-window entry.ryoku-url-bar > image.left {{
  margin-right: 8px;
  color: {muted};
}}

window.ryoku-window entry.ryoku-url-bar:focus-within {{
  background-color: {tab_active};
  border-color: {url_focus};
}}

window.ryoku-window progressbar.ryoku-progress {{
  transition: opacity 200ms ease;
}}

window.ryoku-window progressbar.ryoku-progress > trough {{
  min-height: 2px;
  border: none;
  border-radius: 0;
  background-color: transparent;
  background-image: none;
}}

window.ryoku-window progressbar.ryoku-progress > trough > progress {{
  min-height: 2px;
  border: none;
  border-radius: 0;
  background-image: none;
  background-color: {accent};
}}
"#,
        win_bg = rgba(&p.bg, 0.86),
        header_bg = rgba(&p.bg, 0.72),
        hairline = rgba(&p.fg, 0.10),
        tab_hover = rgba(&p.surface_high, 0.55),
        tab_active = rgba(&p.surface_high, 0.90),
        tab_active_border = rgba(&p.accent, 0.35),
        close_hover = rgba(&p.fg, 0.15),
        url_bg = rgba(&p.surface, 0.75),
        url_focus = rgba(&p.accent, 0.70),
        fg = p.fg,
        fg_soft = rgba(&p.fg, 0.80),
        muted = p.muted,
        accent = p.accent,
    )
}

fn render_newtab_html(p: &Palette) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<title>New Tab</title>
<style>
  :root {{
    --bg: {bg_glass};
    --surface: {surface_glass};
    --surface-hover: {surface_hover};
    --fg: {fg};
    --muted: {muted};
    --accent: {accent};
    --accent-glow: {accent_glow};
    --border: {border};
  }}
  * {{ box-sizing: border-box; margin: 0; padding: 0; }}
  html, body {{
    height: 100%;
    font-family: system-ui, -apple-system, "Inter", "JetBrains Mono", sans-serif;
    background:
      radial-gradient(640px circle at 50% 24%, var(--accent-glow), transparent 68%),
      var(--bg);
    color: var(--fg);
    display: flex;
    align-items: center;
    justify-content: center;
    user-select: none;
  }}
  .wrap {{
    width: min(600px, 90vw);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 24px;
    transform: translateY(-6vh);
  }}
  .clock {{
    font-size: clamp(46px, 7vw, 72px);
    font-weight: 300;
    letter-spacing: -0.04em;
    line-height: 1;
  }}
  .sub {{
    margin-top: 6px;
    font-size: 13px;
    letter-spacing: 0.14em;
    text-transform: uppercase;
    color: var(--muted);
    text-align: center;
  }}
  .search-form {{
    width: 100%;
  }}
  .search-input {{
    width: 100%;
    height: 48px;
    padding: 0 22px;
    border-radius: 999px;
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--fg);
    font-size: 15px;
    outline: none;
    transition: border-color 150ms ease, background 150ms ease, box-shadow 150ms ease;
  }}
  .search-input::placeholder {{
    color: var(--muted);
  }}
  .search-input:focus {{
    border-color: var(--accent);
    background: var(--surface-hover);
    box-shadow: 0 0 0 3px var(--accent-glow);
  }}
  .links {{
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 10px;
  }}
  .pill {{
    text-decoration: none;
    color: var(--muted);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: 999px;
    padding: 7px 16px;
    font-size: 13px;
    transition: color 140ms ease, border-color 140ms ease, background 140ms ease, transform 140ms ease;
  }}
  .pill:hover {{
    color: var(--fg);
    border-color: var(--accent);
    background: var(--surface-hover);
    transform: translateY(-1px);
  }}
</style>
</head>
<body>
  <main class="wrap">
    <div>
      <div class="clock" id="clock">--:--</div>
      <div class="sub" id="date">RYOKU SHELL</div>
    </div>
    <form class="search-form" action="https://duckduckgo.com/" method="GET">
      <input class="search-input" type="text" name="q" placeholder="Search privately with DuckDuckGo..." autocomplete="off" autofocus />
    </form>
    <nav class="links">
      <a class="pill" href="https://github.com">GitHub</a>
      <a class="pill" href="https://youtube.com">YouTube</a>
      <a class="pill" href="https://wiki.archlinux.org">Arch Wiki</a>
      <a class="pill" href="https://reddit.com">Reddit</a>
    </nav>
  </main>
  <script>
    function tick() {{
      const now = new Date();
      document.getElementById("clock").textContent =
        now.toLocaleTimeString([], {{ hour: "2-digit", minute: "2-digit", hour12: false }});
      document.getElementById("date").textContent =
        now.toLocaleDateString([], {{ weekday: "short", month: "short", day: "numeric" }});
    }}
    tick();
    setInterval(tick, 15000);
  </script>
</body>
</html>"#,
        bg_glass = rgba(&p.bg, 0.78),
        surface_glass = rgba(&p.surface, 0.70),
        surface_hover = rgba(&p.surface_high, 0.88),
        fg = p.fg,
        muted = p.muted,
        accent = p.accent,
        accent_glow = rgba(&p.accent, 0.16),
        border = rgba(&p.fg, 0.10),
    )
}

struct TabEntry {
    id: String,
    webview: WebView,
    pill: GtkBox,
    icon: Image,
    label: Label,
}

struct BrowserState {
    tabs: Vec<TabEntry>,
    active_id: Option<String>,
    next_id: usize,
}

#[derive(Clone)]
struct BrowserCtx {
    state: Rc<RefCell<BrowserState>>,
    palette: Rc<RefCell<Palette>>,
    css_provider: CssProvider,
    header: GtkBox,
    tabs_box: GtkBox,
    stack: Stack,
    url_bar: Entry,
    progress_bar: ProgressBar,
    back_btn: Button,
    fwd_btn: Button,
    session: NetworkSession,
    ucm: UserContentManager,
    adblocker: AdBlocker,
    window: ApplicationWindow,
}

impl BrowserCtx {
    fn is_active(&self, id: &str) -> bool {
        self.state.borrow().active_id.as_deref() == Some(id)
    }

    fn active_id(&self) -> Option<String> {
        self.state.borrow().active_id.clone()
    }

    fn active_webview(&self) -> Option<WebView> {
        let st = self.state.borrow();
        let aid = st.active_id.as_deref()?;
        st.tabs.iter().find(|t| t.id == aid).map(|t| t.webview.clone())
    }

    fn reload_theme(&self, path: &PathBuf) {
        let new_palette = Palette::load(path);
        #[allow(deprecated)]
        self.css_provider.load_from_data(&build_gtk_css(&new_palette));

        let html = render_newtab_html(&new_palette);
        *self.palette.borrow_mut() = new_palette;

        // Live-update any currently open Ryoku New Tab pages
        let newtab_views: Vec<WebView> = self
            .state
            .borrow()
            .tabs
            .iter()
            .filter(|t| {
                t.webview
                    .uri()
                    .map(|u| u.starts_with("ryoku://"))
                    .unwrap_or(false)
            })
            .map(|t| t.webview.clone())
            .collect();

        for wv in newtab_views {
            wv.load_html(&html, Some(NEWTAB_URL));
        }
    }

    fn sync_chrome(&self, wv: &WebView) {
        let uri = wv.uri().map(|u| u.to_string()).unwrap_or_default();
        if uri.starts_with("ryoku://") {
            self.url_bar.set_text("");
        } else {
            self.url_bar.set_text(&uri);
        }

        self.back_btn.set_sensitive(wv.can_go_back());
        self.fwd_btn.set_sensitive(wv.can_go_forward());

        let progress = wv.estimated_load_progress();
        let loading = wv.is_loading();
        self.progress_bar.set_fraction(if loading { progress } else { 0.0 });
        self.progress_bar
            .set_opacity(if loading && progress < 1.0 { 1.0 } else { 0.0 });
    }

    fn switch_tab(&self, id: &str) {
        let target_wv = {
            let mut st = self.state.borrow_mut();
            let mut found = None;
            for tab in &st.tabs {
                if tab.id == id {
                    tab.pill.add_css_class("active");
                    found = Some(tab.webview.clone());
                } else {
                    tab.pill.remove_css_class("active");
                }
            }
            if found.is_some() {
                st.active_id = Some(id.to_string());
            }
            found
        };

        if let Some(wv) = target_wv {
            self.stack.set_visible_child_name(id);
            self.sync_chrome(&wv);
        }
    }

    fn close_tab(&self, id: &str) {
        let (removed, next_active, is_empty) = {
            let mut st = self.state.borrow_mut();
            let Some(idx) = st.tabs.iter().position(|t| t.id == id) else {
                return;
            };
            let removed = st.tabs.remove(idx);
            let was_active = st.active_id.as_deref() == Some(id);
            let next_active = if was_active && !st.tabs.is_empty() {
                let next_idx = idx.min(st.tabs.len() - 1);
                Some(st.tabs[next_idx].id.clone())
            } else {
                None
            };
            if st.tabs.is_empty() {
                st.active_id = None;
            }
            (removed, next_active, st.tabs.is_empty())
        };

        self.tabs_box.remove(&removed.pill);
        self.stack.remove(&removed.webview);

        if is_empty {
            self.window.close();
        } else if let Some(next_id) = next_active {
            self.switch_tab(&next_id);
        }
    }

    fn cycle_tab(&self, delta: isize) {
        let next_id = {
            let st = self.state.borrow();
            let len = st.tabs.len();
            if len < 2 {
                return;
            }
            let cur = st
                .active_id
                .as_deref()
                .and_then(|aid| st.tabs.iter().position(|t| t.id == aid))
                .unwrap_or(0) as isize;
            let next = (cur + delta).rem_euclid(len as isize) as usize;
            st.tabs[next].id.clone()
        };
        self.switch_tab(&next_id);
    }

    fn navigate(&self, wv: &WebView, raw: &str) {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with("ryoku://") {
            let html = render_newtab_html(&self.palette.borrow());
            wv.load_html(&html, Some(NEWTAB_URL));
        } else {
            wv.load_uri(&normalize_url(trimmed));
        }
    }

    fn open_tab(&self, url: &str) {
        let webview = WebView::builder()
            .network_session(&self.session)
            .user_content_manager(&self.ucm)
            .vexpand(true)
            .hexpand(true)
            .build();
        self.attach_tab(webview, Some(url));
    }

    fn open_related_tab(&self, parent: &WebView) -> WebView {
        let webview = WebView::builder()
            .related_view(parent)
            .vexpand(true)
            .hexpand(true)
            .build();
        self.attach_tab(webview, None)
    }

    fn attach_tab(&self, webview: WebView, initial_url: Option<&str>) -> WebView {
        let id = {
            let mut st = self.state.borrow_mut();
            st.next_id += 1;
            format!("tab-{}", st.next_id)
        };

        webview.set_background_color(&RGBA::new(0.0, 0.0, 0.0, 0.0));

        let icon = Image::builder()
            .icon_name("applications-internet-symbolic")
            .pixel_size(14)
            .valign(Align::Center)
            .css_classes(["ryoku-tab-icon"])
            .build();

        let title_label = Label::builder()
            .label("New Tab")
            .ellipsize(EllipsizeMode::End)
            .width_chars(0)
            .max_width_chars(14)
            .hexpand(true)
            .xalign(0.0)
            .valign(Align::Center)
            .css_classes(["ryoku-tab-title"])
            .build();

        let tab_body = GtkBox::new(Orientation::Horizontal, 6);
        tab_body.set_hexpand(true);
        tab_body.set_valign(Align::Center);
        tab_body.append(&icon);
        tab_body.append(&title_label);

        let click = GestureClick::new();
        click.set_button(0);
        let ctx_click = self.clone();
        let id_click = id.clone();
        click.connect_released(move |gesture, _, _, _| match gesture.current_button() {
            1 => ctx_click.switch_tab(&id_click),
            2 => ctx_click.close_tab(&id_click),
            _ => {}
        });
        tab_body.add_controller(click);

        let close_btn = Button::builder()
            .icon_name("window-close-symbolic")
            .valign(Align::Center)
            .css_classes(["flat", "ryoku-tab-close"])
            .build();

        let ctx_close = self.clone();
        let id_close = id.clone();
        close_btn.connect_clicked(move |_| ctx_close.close_tab(&id_close));

        let pill = GtkBox::new(Orientation::Horizontal, 4);
        pill.add_css_class("ryoku-tab");
        pill.set_valign(Align::Center);
        pill.set_width_request(152);
        pill.append(&tab_body);
        pill.append(&close_btn);

        let ctx_title = self.clone();
        let id_title = id.clone();
        webview.connect_title_notify(move |wv| {
            if let Some(title) = wv.title() {
                if !title.is_empty() {
                    let st = ctx_title.state.borrow();
                    if let Some(tab) = st.tabs.iter().find(|t| t.id == id_title) {
                        tab.label.set_text(&title);
                    }
                }
            }
        });

        let ctx_fav = self.clone();
        let id_fav = id.clone();
        webview.connect_favicon_notify(move |wv| {
            let st = ctx_fav.state.borrow();
            if let Some(tab) = st.tabs.iter().find(|t| t.id == id_fav) {
                if let Some(tex) = wv.favicon() {
                    tab.icon.set_paintable(Some(&tex));
                } else {
                    tab.icon.set_icon_name(Some("applications-internet-symbolic"));
                }
            }
        });

        let ctx_uri = self.clone();
        let id_uri = id.clone();
        webview.connect_uri_notify(move |wv| {
            if ctx_uri.is_active(&id_uri) {
                ctx_uri.sync_chrome(wv);
            }
        });

        let ctx_cosmetic = self.clone();
        webview.connect_load_changed(move |wv, event| {
            if matches!(event, LoadEvent::Started | LoadEvent::Committed) {
                if let Some(uri) = wv.uri() {
                    ctx_cosmetic.adblocker.apply_cosmetic_for_url(&uri);
                }
            }
        });

        let ctx_prog = self.clone();
        let id_prog = id.clone();
        webview.connect_estimated_load_progress_notify(move |wv| {
            if ctx_prog.is_active(&id_prog) {
                ctx_prog.sync_chrome(wv);
            }
        });

        let ctx_load = self.clone();
        let id_load = id.clone();
        webview.connect_is_loading_notify(move |wv| {
            if ctx_load.is_active(&id_load) {
                ctx_load.sync_chrome(wv);
            }
        });

        let ctx_enter_fs = self.clone();
        webview.connect_enter_fullscreen(move |_| {
            ctx_enter_fs.header.set_visible(false);
            ctx_enter_fs.progress_bar.set_visible(false);
            ctx_enter_fs.window.fullscreen();
            false
        });

        let ctx_leave_fs = self.clone();
        webview.connect_leave_fullscreen(move |_| {
            ctx_leave_fs.header.set_visible(true);
            ctx_leave_fs.progress_bar.set_visible(true);
            ctx_leave_fs.window.unfullscreen();
            false
        });

        // Open target="_blank", middle-clicked links, and OAuth popups in a new tab
        let ctx_create = self.clone();
        webview.connect_create(move |parent, _| {
            let child = ctx_create.open_related_tab(parent);
            child.upcast()
        });

        // Allow JS window.close() (e.g. finished OAuth popups) to close the tab
        let ctx_wv_close = self.clone();
        let id_wv_close = id.clone();
        webview.connect_close(move |_| {
            ctx_wv_close.close_tab(&id_wv_close);
        });

        // Trigger NetworkSession downloads for files WebKit cannot display inline
        webview.connect_decide_policy(move |_, decision, decision_type| {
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

        self.tabs_box.append(&pill);
        self.stack.add_named(&webview, Some(&id));

        {
            let mut st = self.state.borrow_mut();
            st.tabs.push(TabEntry {
                id: id.clone(),
                webview: webview.clone(),
                pill,
                icon,
                label: title_label,
            });
        }

        self.switch_tab(&id);
        if let Some(url) = initial_url {
            self.navigate(&webview, url);
        }
        webview
    }
}

fn theme_css_path() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
    PathBuf::from(home).join(".config/ryoku/themed/ryoku-browser.css")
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
    if let Some(settings) = GtkSettings::default() {
        settings.set_gtk_application_prefer_dark_theme(true);
    }

    let css_path = theme_css_path();
    let palette = Palette::load(&css_path);
    let css_provider = CssProvider::new();
    #[allow(deprecated)]
    css_provider.load_from_data(&build_gtk_css(&palette));

    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &css_provider,
            gtk4::STYLE_PROVIDER_PRIORITY_USER + 100,
        );
    }

    let ucm = UserContentManager::new();

    let tabs_box = GtkBox::new(Orientation::Horizontal, 4);
    tabs_box.set_valign(Align::Center);

    let new_tab_btn = Button::builder()
        .icon_name("list-add-symbolic")
        .valign(Align::Center)
        .css_classes(["flat", "ryoku-nav-btn"])
        .build();

    // Keep '+' directly after the last tab like Brave
    let strip_inner = GtkBox::new(Orientation::Horizontal, 4);
    strip_inner.set_valign(Align::Center);
    strip_inner.append(&tabs_box);
    strip_inner.append(&new_tab_btn);

    let tab_scroll = ScrolledWindow::builder()
        .hscrollbar_policy(PolicyType::External)
        .vscrollbar_policy(PolicyType::Never)
        .propagate_natural_height(true)
        .hexpand(true)
        .valign(Align::Center)
        .child(&strip_inner)
        .build();

    let tab_row = GtkBox::new(Orientation::Horizontal, 0);
    tab_row.add_css_class("ryoku-tab-row");
    tab_row.append(&tab_scroll);

    let back_btn = Button::builder()
        .icon_name("go-previous-symbolic")
        .valign(Align::Center)
        .css_classes(["flat", "ryoku-nav-btn"])
        .build();
    let fwd_btn = Button::builder()
        .icon_name("go-next-symbolic")
        .valign(Align::Center)
        .css_classes(["flat", "ryoku-nav-btn"])
        .build();
    let reload_btn = Button::builder()
        .icon_name("view-refresh-symbolic")
        .valign(Align::Center)
        .css_classes(["flat", "ryoku-nav-btn"])
        .build();

    let url_bar = Entry::builder()
        .placeholder_text("Search or enter address")
        .primary_icon_name("system-search-symbolic")
        .primary_icon_activatable(false)
        .primary_icon_sensitive(true)
        .hexpand(true)
        .valign(Align::Center)
        .css_classes(["ryoku-url-bar"])
        .build();

    let nav_group = GtkBox::new(Orientation::Horizontal, 2);
    nav_group.set_valign(Align::Center);
    nav_group.append(&back_btn);
    nav_group.append(&fwd_btn);
    nav_group.append(&reload_btn);

    let (dl_btn, dl_icon, dl_label) = session::create_download_button();
    let session = session::create_network_session(dl_btn.clone(), dl_icon, dl_label);

    let shield_btn = Button::builder()
        .icon_name("security-high-symbolic")
        .tooltip_text("Ryoku Shield: loading filter lists...")
        .valign(Align::Center)
        .css_classes(["flat", "ryoku-nav-btn", "ryoku-shield-on"])
        .build();

    let adblocker = AdBlocker::new(ucm.clone(), shield_btn.clone());

    let toolbar = GtkBox::new(Orientation::Horizontal, 8);
    toolbar.add_css_class("ryoku-toolbar");
    toolbar.append(&nav_group);
    toolbar.append(&url_bar);
    toolbar.append(&dl_btn);
    toolbar.append(&shield_btn);

    let header = GtkBox::new(Orientation::Vertical, 0);
    header.add_css_class("ryoku-header");
    header.append(&tab_row);
    header.append(&toolbar);

    let progress_bar = ProgressBar::builder()
        .css_classes(["osd", "ryoku-progress"])
        .build();
    progress_bar.set_opacity(0.0);

    let stack = Stack::builder()
        .transition_type(StackTransitionType::None)
        .vexpand(true)
        .hexpand(true)
        .build();

    let root = GtkBox::new(Orientation::Vertical, 0);
    root.add_css_class("ryoku-shell-chrome");
    root.append(&header);
    root.append(&progress_bar);
    root.append(&stack);

    let window = ApplicationWindow::builder()
        .application(app)
        .title("Ryoku Browser")
        .default_width(1280)
        .default_height(800)
        .decorated(false)
        .css_classes(["ryoku-window"])
        .child(&root)
        .build();

    let ctx = BrowserCtx {
        state: Rc::new(RefCell::new(BrowserState {
            tabs: Vec::new(),
            active_id: None,
            next_id: 0,
        })),
        palette: Rc::new(RefCell::new(palette)),
        css_provider,
        header,
        tabs_box,
        stack,
        url_bar: url_bar.clone(),
        progress_bar,
        back_btn: back_btn.clone(),
        fwd_btn: fwd_btn.clone(),
        session,
        ucm,
        adblocker,
        window: window.clone(),
    };

    // Live-watch Matugen palette updates
    let file = gio::File::for_path(&css_path);
    if let Ok(monitor) = file.monitor_file(gio::FileMonitorFlags::NONE, gio::Cancellable::NONE) {
        let ctx_watch = ctx.clone();
        let watch_path = css_path.clone();
        monitor.connect_changed(move |_, _, _, event| {
            use gio::FileMonitorEvent::*;
            if matches!(event, Changed | ChangesDoneHint | Created | Renamed)
                && watch_path.exists()
            {
                ctx_watch.reload_theme(&watch_path);
            }
        });
        window.connect_destroy(move |_| {
            let _ = &monitor;
        });
    }

    let ctx_nav = ctx.clone();
    url_bar.connect_activate(move |entry| {
        if let Some(wv) = ctx_nav.active_webview() {
            ctx_nav.navigate(&wv, &entry.text());
        }
    });

    let ctx_back = ctx.clone();
    back_btn.connect_clicked(move |_| {
        if let Some(wv) = ctx_back.active_webview() {
            if wv.can_go_back() {
                wv.go_back();
            }
        }
    });

    let ctx_fwd = ctx.clone();
    fwd_btn.connect_clicked(move |_| {
        if let Some(wv) = ctx_fwd.active_webview() {
            if wv.can_go_forward() {
                wv.go_forward();
            }
        }
    });

    let ctx_reload = ctx.clone();
    reload_btn.connect_clicked(move |_| {
        if let Some(wv) = ctx_reload.active_webview() {
            wv.reload();
        }
    });

    let ctx_shield = ctx.clone();
    shield_btn.connect_clicked(move |_| {
        let on = ctx_shield.adblocker.toggle();
        eprintln!("[adblock] Shield {}", if on { "ON" } else { "OFF" });
        if let Some(wv) = ctx_shield.active_webview() {
            let is_newtab = wv.uri().map(|u| u.starts_with("ryoku://")).unwrap_or(false);
            if !is_newtab {
                wv.reload();
            }
        }
    });

    let ctx_new = ctx.clone();
    new_tab_btn.connect_clicked(move |_| {
        ctx_new.open_tab(NEWTAB_URL);
        ctx_new.url_bar.grab_focus();
    });

    let key_ctrl = EventControllerKey::new();
    key_ctrl.set_propagation_phase(PropagationPhase::Capture);

    let ctx_key = ctx.clone();
    key_ctrl.connect_key_pressed(move |_, key, _, mods| {
        let ctrl = mods.contains(ModifierType::CONTROL_MASK);
        let alt = mods.contains(ModifierType::ALT_MASK);
        let shift = mods.contains(ModifierType::SHIFT_MASK);

        match (ctrl, alt, shift, key) {
            (true, false, false, Key::t | Key::T) => {
                ctx_key.open_tab(NEWTAB_URL);
                ctx_key.url_bar.grab_focus();
                Propagation::Stop
            }
            (true, false, false, Key::w | Key::W) => {
                if let Some(aid) = ctx_key.active_id() {
                    ctx_key.close_tab(&aid);
                }
                Propagation::Stop
            }
            (true, false, false, Key::l | Key::L) => {
                ctx_key.url_bar.grab_focus();
                ctx_key.url_bar.select_region(0, -1);
                Propagation::Stop
            }
            (true, false, false, Key::r | Key::R) | (false, false, false, Key::F5) => {
                if let Some(wv) = ctx_key.active_webview() {
                    wv.reload();
                }
                Propagation::Stop
            }
            (true, false, true, Key::u | Key::U) => {
                ctx_key.adblocker.refresh_lists();
                Propagation::Stop
            }
            (true, false, false, Key::Tab) => {
                ctx_key.cycle_tab(1);
                Propagation::Stop
            }
            (true, false, true, Key::ISO_Left_Tab | Key::Tab) => {
                ctx_key.cycle_tab(-1);
                Propagation::Stop
            }
            (false, true, false, Key::Left) => {
                if let Some(wv) = ctx_key.active_webview() {
                    if wv.can_go_back() {
                        wv.go_back();
                    }
                }
                Propagation::Stop
            }
            (false, true, false, Key::Right) => {
                if let Some(wv) = ctx_key.active_webview() {
                    if wv.can_go_forward() {
                        wv.go_forward();
                    }
                }
                Propagation::Stop
            }
            _ => Propagation::Proceed,
        }
    });
    window.add_controller(key_ctrl);

    ctx.open_tab(NEWTAB_URL);
    window.present();
}

fn main() {
    let app = Application::builder().application_id(APP_ID).build();
    app.connect_activate(build_ui);
    app.run();
}
