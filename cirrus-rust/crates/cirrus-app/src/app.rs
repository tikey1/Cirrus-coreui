//! Application core: state, navigation, playback orchestration.
//!
//! Threading model
//! ---------------
//! * `Core` is only ever touched on the UI thread. Every mutation runs either in
//!   a `ui_page_watch` callback or inside `Window::invoke`.
//! * Network work happens on short-lived worker threads. A worker never takes
//!   the `Core` lock: it computes, then posts the result back through
//!   `Ui::invoke`, which is where the lock is taken and the page is updated.
//! * The playback engine runs on its own thread and only exposes atomics plus
//!   an event callback.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use cirrus_net::{
    fmt_duration, Api, AudioQuality, Playlist, QrState, Session, Track, TrackLyrics, User,
};
use cirrus_player::{Event as PlayerEvent, Player, PlayerStatus, RepeatMode};
use core_ui::Theme;
use serde_json::{json, Value};

use crate::assets::AssetCache;
use crate::paths;
use crate::ui::{Command, Ui};

const QR_ASSET: &str = "qrcode.svg";

// ---------------------------------------------------------------------------
// Settings
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Settings {
    pub theme: String,
    pub quality: i32,
    pub repeat: String,
    pub volume: f32,
    pub locale: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "dark".into(),
            quality: AudioQuality::Higher.index(),
            repeat: "sequential".into(),
            volume: 0.8,
            locale: "zh-CN".into(),
        }
    }
}

impl Settings {
    pub fn load() -> Self {
        std::fs::read(paths::settings_file())
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        if let Ok(json) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(paths::settings_file(), json);
        }
    }

    pub fn theme(&self) -> Theme {
        if self.theme == "light" {
            Theme::Light
        } else {
            Theme::Dark
        }
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

pub struct Detail {
    pub kind: String,
    pub id: u64,
    pub title: String,
    pub cover: String,
    pub subtitle: String,
    pub meta: String,
    pub desc: String,
    pub tracks: Vec<Track>,
    pub playlists: Vec<Playlist>,
}

#[derive(Default)]
pub struct State {
    pub page: String,
    pub logged_in: bool,
    pub user: Option<User>,
    pub queue: Vec<Track>,
    pub index: i64,
    pub current: Option<Track>,
    pub playing: bool,
    pub liked: HashSet<u64>,
    pub search_keyword: String,
    pub search_tab: String,
    pub detail: Option<Detail>,
    pub home_songs: Vec<Track>,
    pub search_songs: Vec<Track>,
    pub home_playlists: Vec<Playlist>,
    pub chart_playlists: Vec<Playlist>,
    pub browse_playlists: Vec<Playlist>,
    pub library_playlists: Vec<Playlist>,
    pub cloud_songs: Vec<Track>,
    pub history_songs: Vec<Track>,
    pub ready_home: bool,
    pub ready_chart: bool,
    pub ready_library: bool,
    pub ready_cloud: bool,
    pub ready_history: bool,
    pub login_hint: String,
}

pub struct Core {
    pub ui: Ui,
    pub api: Arc<Api>,
    pub player: Player,
    pub status: Arc<PlayerStatus>,
    pub assets: Arc<AssetCache>,
    pub settings: Settings,
    pub state: State,
    pub lyrics: TrackLyrics,
    pub alive: Arc<AtomicBool>,
    last_lyric_index: i64,
    shared: Weak<Mutex<Core>>,
}

impl Core {
    pub fn new(
        ui: Ui,
        api: Arc<Api>,
        player: Player,
        status: Arc<PlayerStatus>,
        assets: Arc<AssetCache>,
        alive: Arc<AtomicBool>,
    ) -> Self {
        let settings = Settings::load();
        Self {
            ui,
            api,
            player,
            status,
            assets,
            settings,
            state: State {
                page: "foryou".into(),
                search_tab: "song".into(),
                index: -1,
                ..State::default()
            },
            lyrics: TrackLyrics::default(),
            alive,
            last_lyric_index: -2,
            shared: Weak::new(),
        }
    }

    pub fn attach(shared: &Arc<Mutex<Core>>) {
        let weak = Arc::downgrade(shared);
        shared.lock().unwrap().shared = weak;
    }

    // -- startup -----------------------------------------------------------

    pub fn bootstrap(&mut self) {
        let session = Session::load(&paths::session_file());
        let logged_in = session.is_logged_in();
        self.api.set_session(session);
        self.state.logged_in = logged_in;

        self.push_all();

        if logged_in {
            self.fetch_account();
        }
        if !self.state.ready_home {
            self.fetch_home();
        }
    }

    fn fetch_account(&mut self) {
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        Self::spawn(ui, self.shared.clone(), api, |api| api.login_status(), |core, result| {
            match result {
                Ok(Some(user)) => core.apply_login(user),
                Ok(None) => {
                    core.state.logged_in = false;
                    core.ui.boolean("loggedIn", false);
                }
                Err(e) => core.ui.toast(&e.to_string()),
            }
        });
    }

    fn apply_login(&mut self, user: User) {
        let ui = self.ui;
        let avatar = self.assets.ensure_cover(&user.avatar, 96);
        self.state.logged_in = true;
        self.state.user = Some(user.clone());

        ui.boolean("loggedIn", true);
        ui.boolean("loginOpen", false);
        ui.text("userName", &user.name);
        ui.text("userAvatar", &avatar);
        ui.boolean("vip", user.vip);
        ui.toast(&format!("欢迎回来，{}", user.name));

        let mut session = self.api.session();
        session.set("__uid", &user.id.to_string());
        self.api.set_session(session.clone());
        let _ = session.save(&paths::session_file());

        self.state.ready_library = false;
        self.fetch_liked();
    }

    fn fetch_liked(&mut self) {
        let Some(uid) = self.api.user_id() else { return };
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        Self::spawn(ui, self.shared.clone(), api, move |api| api.like_list(uid), |core, result| {
            if let Ok(ids) = result {
                core.state.liked = ids.into_iter().collect();
                core.push_current();
            }
        });
    }

    // -- page data ---------------------------------------------------------

    fn fetch_home(&mut self) {
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        self.state.ready_home = true;
        ui.boolean("loading", true);

        Self::spawn(
            ui,
            self.shared.clone(),
            api,
            |api| {
                let songs = api.personalized_newsongs(12);
                let playlists = api.personalized_playlists(12);
                let charts = api.toplists();
                (songs, playlists, charts)
            },
            |core, (songs, playlists, charts)| {
                let ui = core.ui;
                if let Ok(items) = songs {
                    core.state.home_songs = items;
                    // core-ui has no reliable scroll container for v-show pages;
                    // keep the home view within the window height.
                    let visible = core.state.home_songs.len().min(4);
                    let views = core.view_tracks(&core.state.home_songs[..visible]);
                    ui.json("homeNewSongs", &views);
                }
                if let Ok(items) = playlists {
                    core.state.home_playlists = items;
                    let visible = core.state.home_playlists.len().min(4);
                    let views = core.view_playlists(&core.state.home_playlists[..visible]);
                    ui.json("homePlaylists", &views);
                }
                if let Ok(items) = charts {
                    core.state.chart_playlists = items;
                    let visible = core.state.chart_playlists.len().min(8);
                    let views = core.view_playlists(&core.state.chart_playlists[..visible]);
                    ui.json("charts", &views);
                }
                ui.boolean("loading", false);
            },
        );
    }

    fn fetch_browse(&mut self) {
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        ui.boolean("loading", true);
        Self::spawn(
            ui,
            self.shared.clone(),
            api,
            |api| api.personalized_playlists(36),
            |core, result| {
                let ui = core.ui;
                match result {
                    Ok(items) => {
                        core.state.browse_playlists = items;
                        let visible = core.state.browse_playlists.len().min(8);
                        let views = core.view_playlists(&core.state.browse_playlists[..visible]);
                        ui.json("homePlaylists", &views);
                    }
                    Err(e) => ui.toast(&e.to_string()),
                }
                ui.boolean("loading", false);
            },
        );
    }

    fn fetch_charts(&mut self) {
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        self.state.ready_chart = true;
        ui.boolean("loading", true);
        Self::spawn(ui, self.shared.clone(), api, |api| api.toplists(), |core, result| {
            let ui = core.ui;
            match result {
                Ok(items) => {
                    core.state.chart_playlists = items;
                    let visible = core.state.chart_playlists.len().min(8);
                    let views = core.view_playlists(&core.state.chart_playlists[..visible]);
                    ui.json("charts", &views);
                }
                Err(e) => ui.toast(&e.to_string()),
            }
            ui.boolean("loading", false);
        });
    }

    fn fetch_library(&mut self) {
        let Some(uid) = self.api.user_id() else {
            self.ui.toast("登录后可查看音乐库");
            return;
        };
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        self.state.ready_library = true;
        ui.boolean("loading", true);
        Self::spawn(
            ui,
            self.shared.clone(),
            api,
            move |api| (api.user_playlists(uid), api.like_list(uid)),
            |core, (playlists, liked)| {
                let ui = core.ui;
                match playlists {
                    Ok(items) => {
                        core.state.library_playlists = items;
                        let views = core.view_playlists(&core.state.library_playlists);
                        ui.json("libraryPlaylists", &views);
                    }
                    Err(e) => ui.toast(&e.to_string()),
                }
                if let Ok(ids) = liked {
                    core.state.liked = ids.into_iter().collect();
                    core.push_current();
                }
                ui.boolean("loading", false);
            },
        );
    }

    fn fetch_cloud(&mut self) {
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        self.state.ready_cloud = true;
        ui.boolean("loading", true);
        Self::spawn(ui, self.shared.clone(), api, |api| api.cloud_tracks(), |core, result| {
            let ui = core.ui;
            match result {
                Ok(items) => {
                    core.state.cloud_songs = items;
                    let views = core.view_tracks(&core.state.cloud_songs);
                    ui.json("cloudTracks", &views);
                }
                Err(e) => ui.toast(&e.to_string()),
            }
            ui.boolean("loading", false);
        });
    }

    fn fetch_history(&mut self) {
        let Some(uid) = self.api.user_id() else {
            self.ui.toast("登录后可查看最近播放");
            return;
        };
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        self.state.ready_history = true;
        ui.boolean("loading", true);
        Self::spawn(ui, self.shared.clone(), api, move |api| api.play_history(uid), |core, result| {
            let ui = core.ui;
            match result {
                Ok(items) => {
                    core.state.history_songs = items;
                    let views = core.view_tracks(&core.state.history_songs);
                    ui.json("historyTracks", &views);
                }
                Err(e) => ui.toast(&e.to_string()),
            }
            ui.boolean("loading", false);
        });
    }

    // -- detail pages ------------------------------------------------------

    fn open_detail(&mut self, kind: &str, id: u64) {
        let ui = self.ui;
        self.state.page = "detail".into();
        ui.text("page", "detail");
        ui.text("detailKind", kind);
        ui.boolean("loading", true);

        let api = Arc::clone(&self.api);
        let shared = self.shared.clone();

        match kind {
            "playlist" => Self::spawn(
                ui,
                shared,
                api,
                move |api| api.playlist_detail(id),
                |core, result| core.apply_playlist_detail(result),
            ),
            "album" => Self::spawn(
                ui,
                shared,
                api,
                move |api| api.album_detail(id),
                |core, result| match result {
                    Ok((album, tracks)) => {
                        core.state.detail = Some(Detail {
                            kind: "album".into(),
                            id: album.id,
                            title: album.name.clone(),
                            cover: core.assets.ensure_cover(&album.cover, 320),
                            subtitle: album.artist.clone(),
                            meta: format!("{} · {} 首", album.publish_date(), tracks.len()),
                            desc: album.description.clone(),
                            tracks,
                            playlists: Vec::new(),
                        });
                        core.push_detail();
                    }
                    Err(e) => core.fail_detail(&e.to_string()),
                },
            ),
            "artist" => Self::spawn(
                ui,
                shared,
                api,
                move |api| api.artist_detail(id),
                |core, result| match result {
                    Ok((artist, tracks)) => {
                        core.state.detail = Some(Detail {
                            kind: "artist".into(),
                            id: artist.id,
                            title: artist.name.clone(),
                            cover: core.assets.ensure_cover(&artist.cover, 320),
                            subtitle: format!("{} 位粉丝", artist.fan_count),
                            meta: format!("{} 张专辑 · 热门 50 首", artist.album_count),
                            desc: artist.brief.clone(),
                            tracks,
                            playlists: Vec::new(),
                        });
                        core.push_detail();
                    }
                    Err(e) => core.fail_detail(&e.to_string()),
                },
            ),
            "user" => Self::spawn(
                ui,
                shared,
                api,
                move |api| {
                    let user = api.user_detail(id)?;
                    let playlists = api.user_playlists(id)?;
                    Ok::<_, cirrus_net::Error>((user, playlists))
                },
                |core, result| match result {
                    Ok((user, playlists)) => {
                        core.state.detail = Some(Detail {
                            kind: "user".into(),
                            id: user.id,
                            title: user.name.clone(),
                            cover: core.assets.ensure_cover(&user.avatar, 320),
                            subtitle: user.signature.clone(),
                            meta: format!(
                                "{} 关注 · {} 粉丝 · {} 个歌单",
                                user.follows, user.followers, playlists.len()
                            ),
                            desc: String::new(),
                            tracks: Vec::new(),
                            playlists,
                        });
                        core.push_detail();
                    }
                    Err(e) => core.fail_detail(&e.to_string()),
                },
            ),
            other => {
                tracing_note(&format!("unsupported detail kind: {other}"));
                self.fail_detail("暂不支持该内容类型");
            }
        }
    }

    fn apply_playlist_detail(
        &mut self,
        result: cirrus_net::Result<(Playlist, Vec<Track>)>,
    ) {
        match result {
            Ok((playlist, tracks)) => {
                self.state.detail = Some(Detail {
                    kind: "playlist".into(),
                    id: playlist.id,
                    title: playlist.name.clone(),
                    cover: self.assets.ensure_cover(&playlist.cover, 320),
                    subtitle: playlist.creator.clone(),
                    meta: format!("{} 首 · {} 次播放", tracks.len(), playlist.play_count),
                    desc: playlist.description.clone(),
                    tracks,
                    playlists: Vec::new(),
                });
                self.push_detail();
            }
            Err(e) => self.fail_detail(&e.to_string()),
        }
    }

    fn fail_detail(&mut self, message: &str) {
        self.ui.toast(message);
        self.ui.boolean("loading", false);
        self.navigate("foryou");
    }

    fn push_detail(&self) {
        let ui = self.ui;
        let Some(detail) = &self.state.detail else { return };

        ui.boolean("loading", false);
        ui.text("detailKind", &detail.kind);
        ui.text("detailTitle", &detail.title);
        ui.text("detailCover", &detail.cover);
        ui.text("detailSubtitle", &detail.subtitle);
        ui.text("detailMeta", &detail.meta);
        ui.text("detailDesc", &detail.desc);

        let tracks = self.view_tracks(&detail.tracks);
        ui.json("detailTracks", &tracks);
        let playlists = self.view_playlists(&detail.playlists);
        ui.json("detailPlaylists", &playlists);
    }

    // -- search ------------------------------------------------------------

    fn do_search(&mut self, keyword: &str) {
        let keyword = keyword.trim().to_string();
        if keyword.is_empty() {
            return;
        }
        self.state.search_keyword = keyword.clone();
        self.state.page = "search".into();
        self.ui.text("page", "search");
        self.ui.text("searchKeyword", &keyword);
        self.fetch_search();
    }

    fn fetch_search(&mut self) {
        let keyword = self.state.search_keyword.clone();
        let tab = self.state.search_tab.clone();
        if keyword.is_empty() {
            return;
        }
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        ui.boolean("loading", true);
        Self::spawn(
            ui,
            self.shared.clone(),
            api,
            move |api| api.search(&keyword, &tab, 0, 50),
            |core, result| {
                let ui = core.ui;
                match result {
                    Ok(found) => {
                        let key = match core.state.search_tab.as_str() {
                            "playlist" => {
                                let views = core.view_playlists(&found.playlists);
                                ui.json("searchPlaylists", &views);
                                "searchPlaylists"
                            }
                            "album" => {
                                let views = core.view_albums(&found.albums);
                                ui.json("searchAlbums", &views);
                                "searchAlbums"
                            }
                            "artist" => {
                                let views = core.view_artists(&found.artists);
                                ui.json("searchArtists", &views);
                                "searchArtists"
                            }
                            "user" => {
                                let views = core.view_users(&found.users);
                                ui.json("searchUsers", &views);
                                "searchUsers"
                            }
                            _ => {
                                core.state.search_songs = found.songs;
                                let views = core.view_tracks(&core.state.search_songs);
                                ui.json("searchSongs", &views);
                                "searchSongs"
                            }
                        };
                        tracing_note(&format!("search updated {key}"));
                    }
                    Err(e) => ui.toast(&e.to_string()),
                }
                ui.boolean("loading", false);
            },
        );
    }

    // -- playback ----------------------------------------------------------

    /// Replaces the play queue with `source` and starts at `index`. This is what
    /// every `v-for` row click ultimately does.
    fn play_from(&mut self, source: &str, index: usize) {
        let tracks: Vec<Track> = match source {
            "homeSongs" => self.state.home_songs.clone(),
            "searchSongs" => self.state.search_songs.clone(),
            "cloud" => self.state.cloud_songs.clone(),
            "history" => self.state.history_songs.clone(),
            "detail" => self
                .state
                .detail
                .as_ref()
                .map(|detail| detail.tracks.clone())
                .unwrap_or_default(),
            _ => self.state.queue.clone(),
        };

        if tracks.is_empty() {
            return;
        }
        self.state.queue = tracks;
        let index = index.min(self.state.queue.len() - 1);
        self.play_at(index);
    }

    fn play_at(&mut self, index: usize) {
        if index >= self.state.queue.len() {
            return;
        }
        let track = self.state.queue[index].clone();
        self.state.index = index as i64;
        self.state.current = Some(track.clone());
        self.push_current();
        self.push_queue();
        self.load_and_play(track);
    }

    fn load_and_play(&mut self, track: Track) {
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        let quality = AudioQuality::from_index(self.settings.quality);
        let duration = track.duration;
        let track_id = track.id;

        ui.boolean("playing", false);
        ui.text("positionText", "00:00");
        ui.text("durationText", &fmt_duration(duration));
        ui.float("position", 0.0);
        ui.float("progressMs", 0.0);

        Self::spawn(
            ui,
            self.shared.clone(),
            api,
            move |api| {
                let url = api.song_url(track_id, quality)?;
                let path = cache_audio(&url, track_id, quality)?;
                let lyrics = api.lyrics(track_id).unwrap_or_default();
                Ok::<_, cirrus_net::Error>((path, lyrics))
            },
            move |core, result| match result {
                Ok((path, lyrics)) => {
                    core.apply_lyrics(lyrics);
                    core.player.load(&path, duration);
                    core.state.playing = true;
                    core.ui.boolean("playing", true);
                }
                Err(e) => {
                    core.ui.toast(&e.to_string());
                    core.state.playing = false;
                    core.ui.boolean("playing", false);
                }
            },
        );
    }

    fn apply_lyrics(&mut self, lyrics: TrackLyrics) {
        let ui = self.ui;
        self.lyrics = lyrics;
        self.last_lyric_index = -2;
        let payload = self.lyrics.to_view();
        ui.json("lyricLines", &payload);
        ui.boolean("hasLyrics", !self.lyrics.lines.is_empty());
    }

    fn toggle(&mut self) {
        if self.state.current.is_none() && self.state.queue.is_empty() {
            return;
        }
        if self.state.current.is_none() {
            self.play_at(0);
            return;
        }
        if self.status.is_playing() {
            self.player.pause();
            self.state.playing = false;
            self.ui.boolean("playing", false);
        } else {
            self.player.resume();
            self.state.playing = true;
            self.ui.boolean("playing", true);
        }
    }

    fn advance(&mut self, step: i64, auto: bool) {
        if self.state.queue.is_empty() {
            return;
        }
        let len = self.state.queue.len() as i64;
        let repeat = RepeatMode::parse(&self.settings.repeat);

        if auto && repeat == RepeatMode::RepeatOne {
            let track = self.state.queue[self.state.index.max(0) as usize].clone();
            self.load_and_play(track);
            return;
        }

        let mut next = if auto && repeat == RepeatMode::Shuffle {
            pseudo_random(len)
        } else {
            let mut candidate = self.state.index + step;
            if candidate >= len {
                if auto && repeat == RepeatMode::Sequential {
                    self.state.playing = false;
                    self.ui.boolean("playing", false);
                    return;
                }
                candidate = 0;
            }
            if candidate < 0 {
                candidate = len - 1;
            }
            candidate
        };
        if next < 0 || next >= len {
            next = 0;
        }
        self.play_at(next as usize);
    }

    fn toggle_like(&mut self) {
        let Some(track) = self.state.current.clone() else { return };
        if !self.state.logged_in {
            self.ui.toast("登录后才能收藏");
            return;
        }
        let liked = !self.state.liked.contains(&track.id);
        if liked {
            self.state.liked.insert(track.id);
        } else {
            self.state.liked.remove(&track.id);
        }
        self.ui.boolean("trackLiked", liked);

        let ui = self.ui;
        let api = Arc::clone(&self.api);
        let track_id = track.id;
        Self::spawn(
            ui,
            self.shared.clone(),
            api,
            move |api| api.set_like(track_id, liked),
            move |core, result| {
                if let Err(e) = result {
                    core.ui.toast(&format!("收藏失败：{e}"));
                    // Roll the optimistic update back.
                    if liked {
                        core.state.liked.remove(&track_id);
                    } else {
                        core.state.liked.insert(track_id);
                    }
                    core.push_current();
                }
            },
        );
    }

    // -- login -------------------------------------------------------------

    fn start_qr_login(&mut self) {
        let ui = self.ui;
        ui.boolean("loginOpen", true);
        ui.text("qrStatus", "正在获取二维码…");
        ui.boolean("qrReady", false);

        let api = Arc::clone(&self.api);
        Self::spawn(
            ui,
            self.shared.clone(),
            api,
            |api| api.qr_key(),
            |core, result| match result {
                Ok(key) => {
                    let login_url = format!("https://music.163.com/login?codekey={key}");
                    match qr_svg(&login_url) {
                        Some(svg) => {
                            core.assets.register(QR_ASSET, svg.into_bytes());
                            core.ui.text("qrImage", QR_ASSET);
                            core.ui.boolean("qrReady", true);
                            core.ui.text("qrStatus", "打开网易云音乐 App 扫码登录");
                            let ui = core.ui;
                            let shared = core.shared.clone();
                            let api = Arc::clone(&core.api);
                            poll_qr(ui, shared, api, key);
                        }
                        None => core.ui.text("qrStatus", "二维码生成失败"),
                    }
                }
                Err(e) => {
                    core.ui.text("qrStatus", &format!("获取二维码失败：{e}"));
                }
            },
        );
    }

    fn logout(&mut self) {
        let ui = self.ui;
        let api = Arc::clone(&self.api);
        Self::spawn(ui, self.shared.clone(), api, |api| api.logout(), |core, result| {
            if let Err(e) = result {
                core.ui.toast(&e.to_string());
            }
            let _ = std::fs::remove_file(paths::session_file());
            core.state.logged_in = false;
            core.state.user = None;
            core.state.liked.clear();
            core.state.ready_library = false;
            core.state.library_playlists.clear();
            core.ui.boolean("loggedIn", false);
            core.ui.text("userName", "");
            core.ui.text("userAvatar", "");
            core.ui.boolean("vip", false);
            core.ui.json("libraryPlaylists", &json!([]));
            core.ui.toast("已退出登录");
        });
    }

    // -- navigation --------------------------------------------------------

    fn navigate(&mut self, page: &str) {
        self.state.page = page.to_string();
        self.ui.text("page", page);
        self.ui.boolean("drawerOpen", false);

        match page {
            "foryou" => {
                if !self.state.ready_home {
                    self.fetch_home();
                } else {
                    // Browsing replaces the shared `homePlaylists` key; restore
                    // the compact home view when returning to the landing page.
                    let visible = self.state.home_songs.len().min(4);
                    let views = self.view_tracks(&self.state.home_songs[..visible]);
                    self.ui.json("homeNewSongs", &views);
                    let visible = self.state.home_playlists.len().min(4);
                    let views = self.view_playlists(&self.state.home_playlists[..visible]);
                    self.ui.json("homePlaylists", &views);
                }
            }
            "browse" => self.fetch_browse(),
            "chart" => {
                if !self.state.ready_chart {
                    self.fetch_charts();
                }
            }
            "library" => {
                if !self.state.ready_library {
                    self.fetch_library();
                }
            }
            "cloud" => {
                if !self.state.ready_cloud {
                    self.fetch_cloud();
                }
            }
            "history" => {
                if !self.state.ready_history {
                    self.fetch_history();
                }
            }
            "search" => {
                if !self.state.search_keyword.is_empty() {
                    self.fetch_search();
                }
            }
            _ => {}
        }
    }

    pub fn handle(&mut self, command: Command) {
        match command {
            Command::Navigate(page) => self.navigate(&page),
            Command::OpenDetail { kind, id } => self.open_detail(&kind, id),
            Command::OpenSelf => match self.api.user_id() {
                Some(uid) => self.open_detail("user", uid),
                None => self.ui.toast("请先登录"),
            },
            Command::PlayFrom { source, index } => self.play_from(&source, index),
            Command::PlayId(id) => {
                if let Some(position) = self.state.queue.iter().position(|t| t.id == id) {
                    self.play_at(position);
                }
            }
            Command::Toggle => self.toggle(),
            Command::Next => self.advance(1, false),
            Command::Prev => self.advance(-1, false),
            Command::Seek(ratio) => {
                self.player.seek_ratio(ratio);
                self.ui.float("progressMs", ratio * 1000.0);
            }
            Command::Volume(value) => {
                let volume = (value / 100.0).clamp(0.0, 1.0) as f32;
                self.settings.volume = volume;
                self.player.set_volume(volume);
                self.ui.float("volume", value);
                self.settings.save();
            }
            Command::Search(keyword) => self.do_search(&keyword),
            Command::SearchTab(tab) => {
                if tab != self.state.search_tab {
                    self.state.search_tab = tab.clone();
                    self.ui.text("searchTab", &tab);
                    self.fetch_search();
                }
            }
            Command::ToggleLike => self.toggle_like(),
            Command::LoginQr => self.start_qr_login(),
            Command::Logout => self.logout(),
            Command::SetQuality(index) => {
                self.settings.quality = index;
                self.ui.integer("quality", index);
                self.ui
                    .text("qualityLabel", AudioQuality::from_index(index).label());
                self.settings.save();
            }
            Command::SetRepeat(value) => {
                self.settings.repeat = value.clone();
                let mode = RepeatMode::parse(&value);
                self.ui.text("repeat", mode.as_str());
                self.ui.text("repeatLabel", mode.label());
                self.settings.save();
            }
            Command::ToggleTheme => {
                let next = self.settings.theme().toggled();
                self.settings.theme = next.as_str().to_string();
                core_ui::set_theme(next);
                self.ui.text("theme", next.as_str());
                self.settings.save();
            }
            Command::SetLocale(locale) => {
                self.settings.locale = locale.clone();
                self.ui.page.set_locale(&locale);
                self.settings.save();
            }
            Command::Refresh => {
                let page = self.state.page.clone();
                match page.as_str() {
                    "foryou" => {
                        self.state.ready_home = false;
                        self.fetch_home();
                    }
                    "chart" => {
                        self.state.ready_chart = false;
                        self.fetch_charts();
                    }
                    "cloud" => {
                        self.state.ready_cloud = false;
                        self.fetch_cloud();
                    }
                    "library" => {
                        self.state.ready_library = false;
                        self.fetch_library();
                    }
                    "history" => {
                        self.state.ready_history = false;
                        self.fetch_history();
                    }
                    _ => self.fetch_search(),
                }
            }
            Command::ToggleDrawer(open) => self.ui.boolean("drawerOpen", open),
            Command::PlayAll => {
                // On a detail page "play all" means that page's track list, not
                // whatever queue happened to be loaded before.
                if self.state.page == "detail" {
                    self.play_from("detail", 0);
                } else if !self.state.queue.is_empty() {
                    self.play_at(0);
                }
            }
            Command::Scrobble { .. } => {}
        }
    }

    // -- ticks / events ----------------------------------------------------

    pub fn on_tick(&mut self) {
        let ui = self.ui;
        let position = self.status.position_ms();
        let duration = self.status.duration_ms();
        let playing = self.status.is_playing();

        if playing != self.state.playing {
            self.state.playing = playing;
            ui.boolean("playing", playing);
        }

        ui.float("position", position as f64 / 1000.0);
        ui.float(
            "progressMs",
            if duration > 0 {
                position as f64 / duration as f64 * 1000.0
            } else {
                0.0
            },
        );
        ui.text("positionText", &fmt_duration(position));
        if duration > 0 {
            ui.text("durationText", &fmt_duration(duration));
        }

        let index = self.lyrics.active_index(position);
        if index != self.last_lyric_index {
            self.last_lyric_index = index;
            ui.integer("lyricIndex", index as i32);
        }
    }

    pub fn on_player_event(&mut self, event: PlayerEvent) {
        match event {
            PlayerEvent::Ended => self.advance(1, true),
            PlayerEvent::Failed(message) => {
                self.ui.toast(&message);
                self.state.playing = false;
                self.ui.boolean("playing", false);
            }
            _ => {}
        }
    }

    // -- pushing -----------------------------------------------------------

    pub fn push_all(&mut self) {
        let ui = self.ui;
        let settings = self.settings.clone();

        ui.text("page", &self.state.page);
        ui.text("theme", &settings.theme);
        ui.integer("quality", settings.quality);
        ui.text(
            "qualityLabel",
            AudioQuality::from_index(settings.quality).label(),
        );
        let repeat = RepeatMode::parse(&settings.repeat);
        ui.text("repeat", repeat.as_str());
        ui.text("repeatLabel", repeat.label());
        ui.float("volume", settings.volume as f64 * 100.0);
        ui.text("locale", &settings.locale);
        ui.text("appVersion", env!("CARGO_PKG_VERSION"));

        ui.boolean("loggedIn", self.state.logged_in);
        ui.boolean("loginOpen", false);
        ui.boolean("qrReady", false);
        ui.boolean("playing", false);
        ui.boolean("loading", false);
        ui.boolean("hasLyrics", false);
        ui.float("position", 0.0);
        ui.float("progressMs", 0.0);
        ui.text("positionText", "00:00");
        ui.text("durationText", "00:00");
        ui.text("searchKeyword", &self.state.search_keyword);
        ui.text("searchTab", &self.state.search_tab);
        ui.json("lyricLines", &json!([]));
        ui.integer("lyricIndex", -1);

        if let Some(user) = self.state.user.clone() {
            let avatar = self.assets.ensure_cover(&user.avatar, 96);
            ui.text("userName", &user.name);
            ui.text("userAvatar", &avatar);
            ui.boolean("vip", user.vip);
        }

        for key in [
            "homeNewSongs",
            "homePlaylists",
            "charts",
            "libraryPlaylists",
            "cloudTracks",
            "historyTracks",
            "searchSongs",
            "searchPlaylists",
            "searchAlbums",
            "searchArtists",
            "searchUsers",
            "detailTracks",
            "detailPlaylists",
            "queue",
        ] {
            ui.json(key, &json!([]));
        }
    }

    fn push_current(&self) {
        let ui = self.ui;
        let Some(track) = &self.state.current else { return };
        let cover = self.assets.ensure_cover(&track.cover, 320);
        ui.text("trackName", &track.name);
        ui.text("trackArtists", &track.artists);
        ui.text("trackAlbum", &track.album);
        ui.text("trackCover", &cover);
        ui.boolean("trackLiked", self.state.liked.contains(&track.id));
        ui.text("trackDuration", &fmt_duration(track.duration));
    }

    fn push_queue(&self) {
        let ui = self.ui;
        let items: Vec<Value> = self
            .state
            .queue
            .iter()
            .enumerate()
            .map(|(index, track)| {
                let cover = self.assets.cover(&track.cover);
                let mut view = track.to_view(&cover, self.state.liked.contains(&track.id));
                view["index"] = json!(index);
                view["active"] = json!(index as i64 == self.state.index);
                view
            })
            .collect();
        ui.json("queue", &Value::Array(items));
        ui.integer("queueIndex", self.state.index as i32);
    }

    // -- view helpers ------------------------------------------------------

    fn view_tracks(&self, tracks: &[Track]) -> Value {
        let items: Vec<Value> = tracks
            .iter()
            .enumerate()
            .map(|(index, track)| {
                let cover = self.assets.cover(&track.cover);
                let mut view = track.to_view(&cover, self.state.liked.contains(&track.id));
                view["index"] = json!(index);
                view
            })
            .collect();
        Value::Array(items)
    }

    fn view_playlists(&self, playlists: &[Playlist]) -> Value {
        let items: Vec<Value> = playlists
            .iter()
            .map(|playlist| {
                let cover = self.assets.ensure_cover(&playlist.cover, 224);
                playlist.to_view(&cover)
            })
            .collect();
        Value::Array(items)
    }

    fn view_albums(&self, albums: &[cirrus_net::Album]) -> Value {
        let items: Vec<Value> = albums
            .iter()
            .map(|album| {
                let cover = self.assets.ensure_cover(&album.cover, 224);
                album.to_view(&cover)
            })
            .collect();
        Value::Array(items)
    }

    fn view_artists(&self, artists: &[cirrus_net::Artist]) -> Value {
        let items: Vec<Value> = artists
            .iter()
            .map(|artist| {
                let cover = self.assets.ensure_cover(&artist.cover, 224);
                artist.to_view(&cover)
            })
            .collect();
        Value::Array(items)
    }

    fn view_users(&self, users: &[User]) -> Value {
        let items: Vec<Value> = users
            .iter()
            .map(|user| {
                let avatar = self.assets.ensure_cover(&user.avatar, 224);
                user.to_view(&avatar)
            })
            .collect();
        Value::Array(items)
    }

    // -- worker plumbing ---------------------------------------------------

    fn spawn<T, J, A>(
        ui: Ui,
        shared: Weak<Mutex<Core>>,
        api: Arc<Api>,
        job: J,
        apply: A,
    ) where
        T: Send + 'static,
        J: FnOnce(&Api) -> T + Send + 'static,
        A: FnOnce(&mut Core, T) + Send + 'static,
    {
        std::thread::Builder::new()
            .name("cirrus-net".into())
            .spawn(move || {
                let result = job(&api);
                ui.invoke(move || {
                    if let Some(shared) = shared.upgrade() {
                        if let Ok(mut core) = shared.lock() {
                            apply(&mut core, result);
                        }
                    }
                });
            })
            .ok();
    }
}

// ---------------------------------------------------------------------------
// Free helpers
// ---------------------------------------------------------------------------

fn tracing_note(message: &str) {
    // Deliberately tiny: the .NET build used Serilog; a single line on stderr is
    // enough for a tool that ships with no diagnostics UI.
    eprintln!("[cirrus] {message}");
}

fn pseudo_random(len: i64) -> i64 {
    use std::time::{SystemTime, UNIX_EPOCH};
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.subsec_nanos() as i64)
        .unwrap_or(0);
    nanos % len.max(1)
}

/// Downloads an audio stream into the cache and returns the local path.
fn cache_audio(url: &str, track_id: u64, quality: AudioQuality) -> cirrus_net::Result<PathBuf> {
    let path_part = url.split('?').next().unwrap_or(url);
    let raw_ext = path_part
        .rsplit('.')
        .next()
        .unwrap_or("mp3")
        .to_ascii_lowercase();
    let extension = match raw_ext.as_str() {
        "flac" | "mp3" | "m4a" | "aac" | "wav" | "ogg" => raw_ext,
        _ => "mp3".to_string(),
    };

    let path = paths::audio_dir().join(format!("{track_id}-{}.{extension}", quality.level()));
    let usable = std::fs::metadata(&path)
        .map(|meta| meta.len() > 4096)
        .unwrap_or(false);
    if usable {
        return Ok(path);
    }

    let response = ureq::get(url)
        .set(
            "User-Agent",
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36",
        )
        .set("Referer", "https://music.163.com")
        .call()
        .map_err(|e| cirrus_net::Error::Network(e.to_string()))?;

    let temporary = path.with_extension("part");
    {
        let mut reader = response.into_reader();
        let mut file = std::fs::File::create(&temporary)?;
        std::io::copy(&mut reader, &mut file)?;
    }
    std::fs::rename(&temporary, &path)?;
    Ok(path)
}

fn qr_svg(content: &str) -> Option<String> {
    let code = qrcode::QrCode::new(content.as_bytes()).ok()?;
    Some(
        code.render::<qrcode::render::svg::Color>()
            .min_dimensions(232, 232)
            .quiet_zone(true)
            .dark_color(qrcode::render::svg::Color("#101014"))
            .light_color(qrcode::render::svg::Color("#ffffff"))
            .build(),
    )
}

/// Polls the scan state on a worker thread and reports back on the UI thread.
fn poll_qr(ui: Ui, shared: Weak<Mutex<Core>>, api: Arc<Api>, key: String) {
    std::thread::Builder::new()
        .name("cirrus-qr".into())
        .spawn(move || {
            let status = |text: String, ready: Option<bool>| {
                let shared = shared.clone();
                ui.invoke(move || {
                    if let Some(shared) = shared.upgrade() {
                        if let Ok(core) = shared.lock() {
                            core.ui.text("qrStatus", &text);
                            if let Some(ready) = ready {
                                core.ui.boolean("qrReady", ready);
                            }
                        }
                    }
                });
            };

            for _ in 0..90 {
                std::thread::sleep(Duration::from_secs(2));
                match api.qr_check(&key) {
                    Ok(QrState::Confirmed) => {
                        let shared = shared.clone();
                        ui.invoke(move || {
                            if let Some(shared) = shared.upgrade() {
                                if let Ok(mut core) = shared.lock() {
                                    core.ui.text("qrStatus", "登录成功");
                                    core.fetch_account();
                                }
                            }
                        });
                        return;
                    }
                    Ok(QrState::Scanned) => {
                        status("已扫码，请在手机上确认".into(), None);
                    }
                    Ok(QrState::Expired) => {
                        status("二维码已过期，请重新获取".into(), Some(false));
                        return;
                    }
                    Ok(QrState::Waiting) => {}
                    Err(_) => {}
                }
            }
        })
        .ok();
}
