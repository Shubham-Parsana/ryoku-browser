use std::cell::RefCell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use adblock::lists::{FilterSet, ParseOptions};
use adblock::Engine;
use gtk4::prelude::*;
use gtk4::{gio, glib, Button};
use webkit6::{
    UserContentFilter, UserContentFilterStore, UserContentInjectedFrames, UserContentManager,
    UserStyleLevel, UserStyleSheet,
};

const MAX_RULES_PER_LIST: usize = 45_000;
const REFRESH_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);

const FILTER_LISTS: &[(&str, &str)] = &[
    (
        "easylist",
        "https://easylist.to/easylist/easylist.txt"
    ),
    (
        "easyprivacy",
        "https://easylist.to/easylist/easyprivacy.txt"
    ),
];

const GENERIC_AD_CSS: &str = r#"
ins.adsbygoogle,
iframe[id^="google_ads_iframe"],
iframe[src*="doubleclick.net"],
iframe[src*="googlesyndication.com"],
div[id^="div-gpt-ad"],
div[id^="google_ads_iframe"],
.adsbygoogle,
.ad-slot,
.ad-banner,
.ad-container,
.ad-wrapper,
.advertisement,
[data-ad-slot],
[data-google-query-id],
#taboola-below-article-thumbnails,
.OUTBRAIN,
ytd-ad-slot-renderer,
ytd-in-feed-ad-layout-renderer,
ytd-display-ad-renderer,
ytd-promoted-sparkles-web-renderer,
ytd-banner-promo-renderer,
ytd-statement-banner-renderer,
#masthead-ad,
#player-ads,
.ytp-ad-overlay-container,
.ytp-ad-text-overlay {
  display: none !important;
}
"#;

struct AdBlockState {
    enabled: bool,
    filters: Vec<UserContentFilter>,
    loaded_count: usize,
    engine: Option<Engine>,
    generic_sheet: UserStyleSheet,
    host_sheets: Vec<UserStyleSheet>,
    injected_hosts: HashSet<String>,
    pending_urls: Vec<String>,
}

#[derive(Clone)]
pub struct AdBlocker {
    ucm: UserContentManager,
    store: UserContentFilterStore,
    cache_dir: PathBuf,
    shield_btn: Button,
    state: Rc<RefCell<AdBlockState>>,
}

impl AdBlocker {
    pub fn new(ucm: UserContentManager, shield_btn: Button) -> Self {
        let home = std::env::var("HOME").unwrap_or_else(|_| ".".into());
        let cache_dir = PathBuf::from(home).join(".cache/ryoku-browser/adblock");
        let store_dir = cache_dir.join("webkit-store");
        let _ = std::fs::create_dir_all(&store_dir);

        let store = UserContentFilterStore::new(&store_dir.to_string_lossy());
        let generic_sheet = UserStyleSheet::new(
            GENERIC_AD_CSS,
            UserContentInjectedFrames::AllFrames,
            UserStyleLevel::User,
            &[],
            &[],
        );

        let blocker = Self {
            ucm,
            store,
            cache_dir,
            shield_btn,
            state: Rc::new(RefCell::new(AdBlockState {
                enabled: true,
                filters: Vec::new(),
                loaded_count: 0,
                engine: None,
                generic_sheet,
                host_sheets: Vec::new(),
                injected_hosts: HashSet::new(),
                pending_urls: Vec::new(),
            })),
        };

        blocker.load_all(false);
        blocker
    }

    #[allow(dead_code)]
    pub fn is_enabled(&self) -> bool {
        self.state.borrow().enabled
    }

    pub fn toggle(&self) -> bool {
        let (enabled, filters, generic_sheet, host_sheets) = {
            let mut st = self.state.borrow_mut();
            st.enabled = !st.enabled;
            (
                st.enabled,
                st.filters.clone(),
                st.generic_sheet.clone(),
                st.host_sheets.clone(),
            )
        };

        if enabled {
            for f in &filters {
                self.ucm.add_filter(f);
            }
            self.ucm.add_style_sheet(&generic_sheet);
            for s in &host_sheets {
                self.ucm.add_style_sheet(s);
            }
        } else {
            self.ucm.remove_all_filters();
            self.ucm.remove_all_style_sheets();
        }

        self.update_button();
        enabled
    }

    pub fn refresh_lists(&self) {
        self.shield_btn
            .set_tooltip_text(Some("Ryoku Shield: refreshing EasyList & EasyPrivacy..."));
        self.load_all(true);
    }

    pub fn apply_cosmetic_for_url(&self, url: &str) {
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return;
        }
        let Some(host) = extract_host(url) else {
            return;
        };

        let sheet_to_attach = {
            let mut st = self.state.borrow_mut();
            if st.injected_hosts.contains(&host) {
                return;
            }
            let Some(engine) = st.engine.as_ref() else {
                if !st.pending_urls.iter().any(|u| u == url) {
                    st.pending_urls.push(url.to_string());
                }
                return;
            };

            let resources = engine.url_cosmetic_resources(url);
            st.injected_hosts.insert(host.clone());

            let Some(css) = build_cosmetic_css(&resources.hide_selectors) else {
                return;
            };

            let pattern = format!("*://{host}/*");
            let sheet = UserStyleSheet::new(
                &css,
                UserContentInjectedFrames::AllFrames,
                UserStyleLevel::User,
                &[pattern.as_str()],
                &[],
            );
            eprintln!(
                "[adblock] cosmetic rules for {host}: {} selectors",
                resources.hide_selectors.len()
            );
            st.host_sheets.push(sheet.clone());
            if st.enabled {
                Some(sheet)
            } else {
                None
            }
        };

        if let Some(sheet) = sheet_to_attach {
            self.ucm.add_style_sheet(&sheet);
        }
    }

    fn update_button(&self) {
        let st = self.state.borrow();
        let total = FILTER_LISTS.len();

        if st.enabled {
            self.shield_btn.set_icon_name("security-high-symbolic");
            self.shield_btn.add_css_class("ryoku-shield-on");
            if st.loaded_count < total {
                self.shield_btn.set_tooltip_text(Some(&format!(
                    "Ryoku Shield ON (loading {}/{total} lists...)",
                    st.loaded_count
                )));
            } else {
                let cosmetic = if st.engine.is_some() {
                    "+ cosmetic engine"
                } else {
                    "+ building cosmetic rules..."
                };
                self.shield_btn.set_tooltip_text(Some(&format!(
                    "Ryoku Shield ON ({}/{} lists {cosmetic}) — click to pause",
                    st.filters.len(),
                    total
                )));
            }
        } else {
            self.shield_btn.set_icon_name("security-low-symbolic");
            self.shield_btn.remove_css_class("ryoku-shield-on");
            self.shield_btn
                .set_tooltip_text(Some("Ryoku Shield OFF — click to enable"));
        }
    }

    fn attach_compiled(&self, filter: UserContentFilter) {
        let (enabled, all_done) = {
            let mut st = self.state.borrow_mut();
            st.filters.push(filter.clone());
            st.loaded_count += 1;
            (st.enabled, st.loaded_count == FILTER_LISTS.len())
        };
        if enabled {
            self.ucm.add_filter(&filter);
        }
        self.update_button();
        if all_done {
            self.build_cosmetic_engine();
        }
    }

    fn mark_failed(&self, id: &str, err: &str) {
        eprintln!("[adblock] {id} failed: {err}");
        let all_done = {
            let mut st = self.state.borrow_mut();
            st.loaded_count += 1;
            st.loaded_count == FILTER_LISTS.len()
        };
        self.update_button();
        if all_done {
            self.build_cosmetic_engine();
        }
    }

    fn build_cosmetic_engine(&self) {
        let paths: Vec<PathBuf> = FILTER_LISTS
            .iter()
            .map(|(id, _)| self.cache_dir.join(format!("{id}.txt")))
            .collect();

        let this = self.clone();
        glib::MainContext::default().spawn_local(async move {
            let res = gio::spawn_blocking(move || {
                let mut cosmetic_rules = String::new();
                for path in paths {
                    if let Ok(text) = std::fs::read_to_string(&path) {
                        for line in text.lines() {
                            let trimmed = line.trim();
                            if !trimmed.is_empty()
                                && !trimmed.starts_with('!')
                                && (trimmed.contains("##") || trimmed.contains("#@#"))
                            {
                                cosmetic_rules.push_str(trimmed);
                                cosmetic_rules.push('\n');
                            }
                        }
                    }
                }
                cosmetic_rules
            })
            .await;

            if let Ok(cosmetic_rules) = res {
                if cosmetic_rules.is_empty() {
                    return;
                }
                let mut set = FilterSet::new(false);
                set.add_filter_list(cosmetic_rules, ParseOptions::default());
                let engine = Engine::new_with_filter_set_no_optimize(set);

                let pending = {
                    let mut st = this.state.borrow_mut();
                    st.engine = Some(engine);
                    std::mem::take(&mut st.pending_urls)
                };
                eprintln!("[adblock] Layer 2 cosmetic engine ready");
                this.update_button();
                for url in pending {
                    this.apply_cosmetic_for_url(&url);
                }
            }
        });
    }

    fn load_all(&self, force_download: bool) {
        let (enabled, generic_sheet) = {
            let mut st = self.state.borrow_mut();
            st.filters.clear();
            st.loaded_count = 0;
            st.engine = None;
            st.host_sheets.clear();
            st.injected_hosts.clear();
            (st.enabled, st.generic_sheet.clone())
        };

        self.ucm.remove_all_filters();
        self.ucm.remove_all_style_sheets();
        if enabled {
            self.ucm.add_style_sheet(&generic_sheet);
        }
        self.update_button();

        for &(id, url) in FILTER_LISTS {
            let txt_path = self.cache_dir.join(format!("{id}.txt"));
            let cache_fresh = !force_download && is_file_fresh(&txt_path);

            if cache_fresh {
                let this = self.clone();
                let id_owned = id.to_string();
                let url_owned = url.to_string();
                self.store.load(id, gio::Cancellable::NONE, move |res| {
                    match res {
                        Ok(filter) => this.attach_compiled(filter),
                        Err(_) => this.fetch_and_compile(id_owned, url_owned, txt_path, false),
                    }
                });
            } else {
                self.fetch_and_compile(
                    id.to_string(),
                    url.to_string(),
                    txt_path,
                    force_download,
                );
            }
        }
    }

    fn fetch_and_compile(
        &self,
        id: String,
        url: String,
        txt_path: PathBuf,
        force_download: bool,
    ) {
        let this = self.clone();
        glib::MainContext::default().spawn_local(async move {
            let id_bg = id.clone();
            let compiled = gio::spawn_blocking(move || {
                download_and_convert(&id_bg, &url, &txt_path, force_download)
            })
            .await;

            match compiled {
                Ok(Ok(json_bytes)) => {
                    let bytes = glib::Bytes::from_owned(json_bytes);
                    let this_save = this.clone();
                    let id_save = id.clone();
                    this.store
                        .save(&id, &bytes, gio::Cancellable::NONE, move |res| match res {
                            Ok(filter) => this_save.attach_compiled(filter),
                            Err(e) => this_save.mark_failed(&id_save, &e.to_string()),
                        });
                }
                Ok(Err(e)) => this.mark_failed(&id, &e),
                Err(e) => this.mark_failed(&id, &format!("worker join error: {e:?}")),
            }
        });
    }
}

fn extract_host(url: &str) -> Option<String> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?;
    let authority = rest.split('/').next()?;
    let host = authority.split('@').next_back()?.split(':').next()?;
    if host.is_empty() || !host.contains('.') {
        return None;
    }
    Some(host.to_ascii_lowercase())
}

fn build_cosmetic_css(selectors: &HashSet<String>) -> Option<String> {
    let mut css = String::new();
    for sel in selectors {
        let s = sel.trim();
        if s.is_empty()
            || s.contains(":-abp-")
            || s.contains(":has-text(")
            || s.contains(":xpath(")
            || s.contains(":style(")
            || s.contains(":upward(")
            || s.contains(":matches-css(")
            || s.contains('{')
            || s.contains('}')
        {
            continue;
        }
        css.push_str(s);
        css.push_str(" { display: none !important; }\n");
    }
    if css.is_empty() {
        None
    } else {
        Some(css)
    }
}

fn is_file_fresh(path: &Path) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let Ok(modified) = meta.modified() else {
        return false;
    };
    SystemTime::now()
        .duration_since(modified)
        .map(|age| age < REFRESH_AFTER)
        .unwrap_or(false)
}

fn download_and_convert(
    id: &str,
    url: &str,
    txt_path: &Path,
    force_download: bool,
) -> Result<Vec<u8>, String> {
    let raw_list = if !force_download && is_file_fresh(txt_path) {
        std::fs::read_to_string(txt_path).map_err(|e| format!("cache read error: {e}"))?
    } else {
        eprintln!("[adblock] downloading {id} from {url}...");
        let resp = ureq::get(url)
            .timeout(Duration::from_secs(20))
            .call()
            .map_err(|e| format!("http error: {e}"))?;
        let text = resp
            .into_string()
            .map_err(|e| format!("body read error: {e}"))?;
        let _ = std::fs::write(txt_path, &text);
        text
    };

    let mut filter_set = FilterSet::new(true);
    filter_set.add_filter_list(raw_list, ParseOptions::default());

    let (mut rules, _) = filter_set
        .into_content_blocking()
        .map_err(|_| "failed to convert filter set into content-blocking rules".to_string())?;

    if rules.len() > MAX_RULES_PER_LIST {
        rules.truncate(MAX_RULES_PER_LIST);
    }

    eprintln!("[adblock] compiled {id}: {} WebKit rules", rules.len());
    serde_json::to_vec(&rules).map_err(|e| format!("json serialize error: {e}"))
}
