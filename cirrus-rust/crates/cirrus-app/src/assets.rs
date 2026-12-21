//! Image assets for the `.uix` page.
//!
//! core-ui resolves `<img src="...">` through its asset store, not through the
//! network, so every NetEase cover has to be downloaded and registered as a
//! blob first. Names are derived from the URL so the same cover always maps to
//! the same asset, and `ui_asset_invalidate` tells core-ui to retry an `<img>`
//! that failed before the download finished.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use core_ui::AssetStore;

pub struct AssetCache {
    store: AssetStore,
    agent: ureq::Agent,
    ready: Mutex<HashSet<String>>,
    inflight: Mutex<HashSet<String>>,
}

impl AssetCache {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            store: AssetStore::new(),
            agent: ureq::AgentBuilder::new()
                .timeout(std::time::Duration::from_secs(20))
                .build(),
            ready: Mutex::new(HashSet::new()),
            inflight: Mutex::new(HashSet::new()),
        })
    }

    /// Stable, filesystem-safe asset name for `url` at `size` px.
    pub fn name_for(url: &str, size: u32) -> String {
        let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
        for byte in url.as_bytes().iter().chain(size.to_string().as_bytes()) {
            hash ^= *byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        format!("c{hash:016x}.img")
    }

    pub fn is_ready(&self, name: &str) -> bool {
        self.ready.lock().unwrap().contains(name)
    }

    /// Registers raw bytes (already-decoded image or SVG text).
    pub fn register(&self, name: &str, bytes: Vec<u8>) {
        if bytes.is_empty() {
            return;
        }
        self.store.register(name, bytes);
        self.ready.lock().unwrap().insert(name.to_string());
    }

    /// Returns the asset name synchronously and downloads in the background.
    /// Safe to call from the UI thread: it never blocks on the network.
    pub fn ensure_cover(self: &Arc<Self>, url: &str, size: u32) -> String {
        let url = cirrus_net::model::normalize_image_url(url);
        if url.is_empty() {
            return String::new();
        }
        let name = Self::name_for(&url, size);
        if self.is_ready(&name) {
            return name;
        }

        {
            let mut inflight = self.inflight.lock().unwrap();
            if !inflight.insert(name.clone()) {
                return name; // already downloading
            }
        }

        let this = Arc::clone(self);
        let remote = cirrus_net::resized(&url, size);
        let thread_name = name.clone();
        std::thread::Builder::new()
            .name(format!("cover-{thread_name}"))
            .spawn(move || {
                let downloaded = this
                    .agent
                    .get(&remote)
                    .set("Referer", "https://music.163.com")
                    .call()
                    .ok()
                    .and_then(|response| {
                        let mut buffer = Vec::new();
                        std::io::copy(&mut response.into_reader(), &mut buffer)
                            .ok()
                            .map(|_| buffer)
                    });

                if let Some(bytes) = downloaded {
                    this.register(&thread_name, bytes);
                }
                this.inflight.lock().unwrap().remove(&thread_name);
            })
            .ok();

        name
    }

    /// Convenience wrapper for square covers used in lists.
    pub fn cover(self: &Arc<Self>, url: &str) -> String {
        self.ensure_cover(url, 224)
    }
}
