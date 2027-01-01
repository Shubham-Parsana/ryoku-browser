use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime};

use adblock::lists::{FilterSet, ParseOptions};
use gtk4::prelude::*;
use gtk4::{gio, glib, Button};
use webkit6::{UserContentFilter, UserContentFilterStore, UserContentManager};

const MAX_RULES_PER_LIST: usize = 45_000;
const REFRESH_AFTER: Duration = Duration::from_secs(7 * 24 * 60 * 60);

const FILTER_LISTS: &[(&str, &str)] = &[
    ("easylist", "https://easylist.to/easylist/easylist.txt"),
    ("easyprivacy", "https://easylist.to/easylist/easyprivacy.txt"),
];

struct AdBlockState {
    enabled: bool,
    filters: Vec<UserContentFilter>,
    loaded_count: usize,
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
        let blocker = Self {
            ucm,
            store,
            cache_dir,
            shield_btn,
            state: Rc::new(RefCell::new(AdBlockState {
                enabled: true,
                filters: Vec::new(),
                loaded_count: 0,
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
        let enabled = {
            let mut st = self.state.borrow_mut();
            st.enabled = !st.enabled;
            st.enabled
        };

        if enabled {
            let filters = self.state.borrow().filters.clone();
            for f in &filters {
                self.ucm.add_filter(f);
            }
        } else {
            self.ucm.remove_all_filters();
        }

        self.update_button();
        enabled
    }

    pub fn refresh_lists(&self) {
        self.shield_btn
            .set_tooltip_text(Some("Ryoku Shield: refreshing EasyList & EasyPrivacy..."));
        self.load_all(true);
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
                self.shield_btn.set_tooltip_text(Some(&format!(
                    "Ryoku Shield ON ({}/{} lists active) — click to pause",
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
        let enabled = {
            let mut st = self.state.borrow_mut();
            st.filters.push(filter.clone());
            st.loaded_count += 1;
            st.enabled
        };
        if enabled {
            self.ucm.add_filter(&filter);
        }
        self.update_button();
    }

    fn mark_failed(&self, id: &str, err: &str) {
        eprintln!("[adblock] {id} failed: {err}");
        self.state.borrow_mut().loaded_count += 1;
        self.update_button();
    }

    fn load_all(&self, force_download: bool) {
        {
            let mut st = self.state.borrow_mut();
            st.filters.clear();
            st.loaded_count = 0;
        }
        self.ucm.remove_all_filters();
        self.update_button();

        for &(id, url) in FILTER_LISTS {
            let txt_path = self.cache_dir.join(format!("{id}.txt"));
            let cache_fresh = !force_download && is_file_fresh(&txt_path);

            if cache_fresh {
                // Fast path: load already-compiled WebKit bytecode straight from disk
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

    // `debug_info = true` is required by adblock-rust to convert rules to content-blocking JSON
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
