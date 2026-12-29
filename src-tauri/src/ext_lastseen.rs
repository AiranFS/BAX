//! 最后目击扩展。桌面端只消费引擎快照，图形资源交给独立运行时。
#![forbid(unsafe_code)]

use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use bax_core::{Connection, Phase};
use bax_engine::Snapshot;
use lastseen::{PreviewFrame, Runtime, Settings};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tauri::menu::{CheckMenuItem, Menu, MenuItem, Submenu};
use tauri::{AppHandle, Manager};
use tokio::sync::{Notify, watch};

use super::AppState;
use crate::{overlay, replay_label_colors};

const KEY: &str = "ui.lastseen";
const REFRESH: Duration = Duration::from_secs(10);
type Colors = [[u8; 3]; 11];

fn default_inference_backend() -> String {
    "auto".to_owned()
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub(super) struct Options {
    backend: String,
    #[serde(default = "default_inference_backend")]
    inference_backend: String,
    target_fps: u32,
    ttl_sec: f32,
    overrides: [Option<[u8; 3]>; 11],
    #[serde(default)]
    exclusions: Vec<[f32; 4]>,
}

impl Default for Options {
    fn default() -> Self {
        let s = Settings::default();
        Self {
            backend: s.backend,
            inference_backend: s.inference_backend,
            target_fps: s.target_fps,
            ttl_sec: s.ttl_sec,
            overrides: [None; 11],
            exclusions: s.exclusions,
        }
    }
}

impl Options {
    fn valid(&self) -> bool {
        matches!(self.backend.as_str(), "dxgi" | "wgc")
            && (15..=240).contains(&self.target_fps)
            && (1.0..=120.0).contains(&self.ttl_sec)
            && Settings::valid_vision(&self.inference_backend, &self.exclusions)
    }

    fn read(snapshot: &Snapshot) -> Self {
        snapshot
            .ui
            .get(KEY)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .filter(Self::valid)
            .unwrap_or_default()
    }

    fn colors(&self, game: Colors) -> Colors {
        std::array::from_fn(|i| self.overrides[i].unwrap_or(game[i]))
    }
}

// 复用上游已校验的公开序列化结果，避免访问私有字段或重复读注册表。
fn decode_colors(v: &Value) -> Option<Colors> {
    let mut slots = [&v["self"], &v["transferred"]]
        .into_iter()
        .chain(v["allies"].as_array()?)
        .chain(v["enemies"].as_array()?);
    let mut rgb = [[0; 3]; 11];
    for slot in &mut rgb {
        let hex = slots.next()?.as_str()?.strip_prefix('#')?;
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        for (i, c) in slot.iter_mut().enumerate() {
            *c = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok()?;
        }
    }
    Some(rgb)
}

fn game_colors() -> Option<Colors> {
    decode_colors(&serde_json::to_value(replay_label_colors::read()?).ok()?)
}

fn eligible(auto_log: bool, replay: bool, phase: Phase, connection: Connection) -> bool {
    auto_log
        && !replay
        && connection == Connection::Connected
        && matches!(phase, Phase::Deployment | Phase::InBattle)
}

fn map_key(name: &str) -> &str {
    // 上游的中英文别名中有两种缺少运行时匹配用的关键字。
    match name.trim() {
        "蜿蜒之河" => "green_forest_day",
        s if s.eq_ignore_ascii_case("Narva Ice Fortress") => "snow_high_contrast",
        s => s,
    }
}

fn physical_rect(x: i32, y: i32, w: u32, h: u32) -> Option<[i32; 4]> {
    if w == 0 || h == 0 {
        return None;
    }
    Some([x, y, x.checked_add_unsigned(w)?, y.checked_add_unsigned(h)?])
}

fn exclusion(app: &AppHandle) -> Option<[i32; 4]> {
    let window = app.get_webview_window(overlay::LABEL)?;
    #[cfg(windows)]
    if !crate::win32::window_state(window.hwnd().ok()?.0)?.shown() {
        return None;
    }
    #[cfg(not(windows))]
    if !window.is_visible().ok()? || window.is_minimized().ok()? {
        return None;
    }
    let position = window.outer_position().ok()?;
    let size = window.outer_size().ok()?;
    physical_rect(position.x, position.y, size.width, size.height)
}

#[derive(Default)]
struct Session {
    enabled: bool,
    closed: bool,
    game: Option<Colors>,
    fresh: bool,
    refresh: Option<Instant>,
    battle: Option<(u64, i64)>,
    runtime: Option<Runtime>,
    applied: Option<Settings>,
    failure: Option<String>,
    menu_error: Option<String>,
}

impl Session {
    fn stop(&mut self) {
        if let Some(mut runtime) = self.runtime.take() {
            runtime.clear();
            runtime.stop();
        }
        self.applied = None;
        self.battle = None;
    }

    fn refresh_colors(&mut self) {
        let next = game_colors();
        self.fresh = next.is_some();
        self.game = next.or(self.game);
        self.refresh = Some(Instant::now() + REFRESH);
    }

    fn colors(&self) -> Colors {
        self.game.unwrap_or_else(|| Settings::default().colors)
    }

    fn apply(
        &mut self,
        id: (u64, i64),
        map: &str,
        prefs: Options,
        rect: Option<[i32; 4]>,
        model_path: &std::path::Path,
    ) {
        if self.battle != Some(id) {
            self.stop();
            self.battle = Some(id);
            self.refresh = None;
        }
        if self.refresh.is_none_or(|t| Instant::now() >= t) {
            self.refresh_colors();
        }
        let settings = Settings {
            colors: prefs.colors(self.colors()),
            backend: prefs.backend,
            inference_backend: prefs.inference_backend,
            exclusions: prefs.exclusions,
            target_fps: prefs.target_fps,
            ttl_sec: prefs.ttl_sec,
            map: map_key(map).to_owned(),
            exclude_screen: rect,
            model_path: model_path.to_owned(),
        };
        if self.applied.as_ref() == Some(&settings) {
            return;
        }
        let result = match self.runtime.as_mut() {
            Some(runtime) => {
                if self
                    .applied
                    .as_ref()
                    .is_some_and(|s| s.colors != settings.colors || s.map != settings.map)
                {
                    runtime.clear();
                }
                runtime.update(settings.clone())
            }
            None => Runtime::start(settings.clone()).map(|runtime| self.runtime = Some(runtime)),
        };
        match result {
            Ok(()) => {
                self.applied = Some(settings);
                self.failure = None;
            }
            Err(error) => {
                self.stop();
                self.enabled = false;
                self.failure = Some(error.to_string());
            }
        }
    }
}

#[derive(Default)]
struct Bridge {
    session: Mutex<Session>,
    save: tokio::sync::Mutex<()>,
    wake: Notify,
}

impl Bridge {
    fn lock(&self) -> MutexGuard<'_, Session> {
        self.session.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Tray {
    enabled: CheckMenuItem<tauri::Wry>,
    dxgi: CheckMenuItem<tauri::Wry>,
    wgc: CheckMenuItem<tauri::Wry>,
}

fn sync_menu(app: &AppHandle) {
    let Some(tray) = app.try_state::<Tray>() else {
        return;
    };
    let enabled = app.state::<Bridge>().lock().enabled;
    let prefs = Options::read(&app.state::<AppState>().engine.snapshot());
    let _ = tray.enabled.set_checked(enabled);
    let _ = tray.dxgi.set_checked(prefs.backend == "dxgi");
    let _ = tray.wgc.set_checked(prefs.backend == "wgc");
}

fn install_menu(app: &AppHandle) -> tauri::Result<()> {
    let check = |id, text| CheckMenuItem::with_id(app, id, text, true, false, None::<&str>);
    let tray = Tray {
        enabled: check("ls-enable", "启用 / Enable")?,
        dxgi: check("ls-dxgi", "DXGI")?,
        wgc: check("ls-wgc", "WGC")?,
    };
    let clear = MenuItem::with_id(app, "ls-clear", "清除标记 / Clear", true, None::<&str>)?;
    let submenu = Submenu::with_items(
        app,
        "最后目击 / Last seen",
        true,
        &[&tray.enabled, &clear, &tray.dxgi, &tray.wgc],
    )?;
    app.state::<Menu<tauri::Wry>>().insert(&submenu, 4)?;
    app.manage(tray);
    sync_menu(app);
    app.on_menu_event(|app, event| {
        let action = match event.id().as_ref() {
            "ls-enable" => Action::Toggle,
            "ls-clear" => Action::Clear,
            "ls-dxgi" => Action::Backend("dxgi".into()),
            "ls-wgc" => Action::Backend("wgc".into()),
            _ => return,
        };
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            let error = control(&app, action).await.err();
            app.state::<Bridge>().lock().menu_error = error;
            sync_menu(&app);
        });
    });
    Ok(())
}

fn tick(app: &AppHandle, snapshot: &Snapshot, model: &std::path::Path) -> Option<Duration> {
    let bridge = app.state::<Bridge>();
    let active = snapshot.current.as_ref().filter(|m| {
        eligible(
            snapshot.log.selected_file.is_none(),
            snapshot.replay.is_some(),
            m.phase,
            m.connection,
        )
    });
    let Some(m) = active.filter(|_| bridge.lock().enabled) else {
        bridge.lock().stop();
        return None;
    };
    #[cfg(windows)]
    if crate::win32::overlay_game_rect(None).is_none() {
        bridge.lock().stop();
        return Some(Duration::from_millis(500));
    }
    // 窗口查询可能切换至主线程，切勿在持有运行时锁期间调用。
    let rect = exclusion(app);
    let mut session = bridge.lock();
    if session.closed || !session.enabled {
        session.stop();
        return None;
    }
    session.apply(
        (m.match_id.0, m.discovered_at.as_millis()),
        m.map.as_deref().unwrap_or_default(),
        Options::read(snapshot),
        rect,
        model,
    );
    if !session.enabled {
        drop(session);
        sync_menu(app);
        return None;
    }
    Some(Duration::from_millis(100))
}

fn autostart_requested() -> bool {
    std::env::var("BAX_LASTSEEN_AUTOSTART")
        .ok()
        .is_some_and(|v| matches!(v.trim(), "1" | "true" | "TRUE"))
}

pub(super) fn install(app: &AppHandle, mut snapshots: watch::Receiver<Arc<Snapshot>>) {
    let bridge = Bridge::default();
    {
        let mut session = bridge.lock();
        session.refresh_colors();
        if autostart_requested() {
            session.enabled = true;
        }
    }
    app.manage(bridge);
    if let Err(error) = install_menu(app) {
        tracing::error!(error = %error, "添加最后目击托盘菜单失败");
        app.state::<Bridge>().lock().menu_error = Some(error.to_string());
    }
    let model = app
        .path()
        .resource_dir()
        .map(|p| p.join("models/lastseen.onnx"))
        .unwrap_or_default();
    let app_handle = app.clone();
    let result = std::thread::Builder::new()
        .name("bax-lastseen".into())
        .spawn(move || {
            tauri::async_runtime::block_on(async move {
                let app = app_handle;
                let bridge = app.state::<Bridge>();
                loop {
                    if bridge.lock().closed {
                        break;
                    }
                    let snapshot = snapshots.borrow_and_update().clone();
                    let delay = tick(&app, &snapshot, &model);
                    drop(snapshot);
                    tokio::select! {
                        _ = bridge.wake.notified() => (),
                        changed = snapshots.changed() => if changed.is_err() { break; },
                        _ = tokio::time::sleep(delay.unwrap_or(Duration::ZERO)), if delay.is_some() => (),
                    }
                }
                bridge.lock().stop();
            });
        });
    if let Err(error) = result {
        let bridge = app.state::<Bridge>();
        let mut session = bridge.lock();
        session.failure = Some(error.to_string());
        session.closed = true;
    }
}

pub(super) fn shutdown(app: &AppHandle) {
    // 工作线程可能还在等待主线程查询窗口，退出回调只等待独立的原生运行时。
    if let Some(bridge) = app.try_state::<Bridge>() {
        let mut session = bridge.lock();
        session.closed = true;
        session.stop();
        bridge.wake.notify_one();
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) enum Action {
    Toggle,
    Enable(bool),
    Clear,
    Refresh,
    Preview,
    Backend(String),
    Save(Options),
}

async fn control(app: &AppHandle, action: Action) -> Result<(), String> {
    let bridge = app.state::<Bridge>();
    match action {
        Action::Toggle | Action::Enable(_) => {
            let mut session = bridge.lock();
            if session.closed {
                return Err("扩展工作线程已停止".into());
            }
            session.enabled = if let Action::Enable(enabled) = action {
                enabled
            } else {
                !session.enabled
            };
            session.failure = None;
        }
        Action::Clear => {
            if let Some(runtime) = &mut bridge.lock().runtime {
                runtime.clear();
            }
        }
        Action::Refresh => bridge.lock().refresh_colors(),
        Action::Preview => return Err("预览请求须经控制入口执行".into()),
        Action::Backend(_) | Action::Save(_) => {
            let _save = bridge.save.lock().await;
            if bridge.lock().closed {
                return Err("扩展已停止".into());
            }
            let state = app.state::<AppState>();
            let options = match action {
                Action::Backend(backend) => Options {
                    backend,
                    ..Options::read(&state.engine.snapshot())
                },
                Action::Save(settings) => settings,
                _ => return Err("不支持的控制请求".into()),
            };
            if !options.valid() {
                return Err("请检查采集方式、推理后端、帧率、保留时长和排除区域".into());
            }
            state
                .engine
                .set_ui_setting(KEY, json!(options))
                .await
                .map_err(|e| e.to_string())?;
        }
    }
    bridge.wake.notify_one();
    Ok(())
}

#[tauri::command]
pub(super) fn lastseen_status(app: AppHandle) -> Value {
    let bridge = app.state::<Bridge>();
    let prefs = Options::read(&app.state::<AppState>().engine.snapshot());
    let s = bridge.lock();
    json!({
        "enabled":s.enabled, "options":prefs, "gameColors":s.colors(),
        "source":if s.fresh {"game"} else if s.game.is_some() {"cached"} else {"default"},
        "runtime":s.runtime.as_ref().map(Runtime::status), "error":s.failure,
        "trayError":s.menu_error, "exclusion":s.applied.as_ref().and_then(|p| p.exclude_screen),
    })
}

fn preview_json(frame: &PreviewFrame) -> Value {
    json!({
        "frame": frame.frame,
        "width": frame.width,
        "height": frame.height,
        "image": format!("data:image/png;base64,{}", STANDARD.encode(&frame.png)),
        "detections": frame.detections,
        "minimap": frame.minimap,
        "bax": frame.bax,
        "exclusions": frame.exclusions,
        "hud": frame.hud,
    })
}

#[tauri::command]
pub(super) async fn lastseen_control(app: AppHandle, action: Action) -> Result<Value, String> {
    if matches!(action, Action::Preview) {
        let handle = {
            let bridge = app.state::<Bridge>();
            let session = bridge.lock();
            if session.closed {
                return Err("扩展工作线程已停止".into());
            }
            session
                .runtime
                .as_ref()
                .map(Runtime::preview_handle)
                .ok_or_else(|| "当前未在运行最后目击，请先在对局中开启后再截取预览".to_owned())?
        };
        let frame =
            tauri::async_runtime::spawn_blocking(move || handle.capture(Duration::from_secs(15)))
                .await
                .map_err(|e| format!("预览任务异常: {e}"))?
                .map_err(|e| e.to_string())?;
        return Ok(preview_json(&frame));
    }
    control(&app, action).await?;
    sync_menu(&app);
    Ok(lastseen_status(app))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_live_deployment_and_battle_can_start() {
        for phase in [Phase::Deployment, Phase::InBattle] {
            assert!(eligible(true, false, phase, Connection::Connected));
            assert!(!eligible(false, false, phase, Connection::Connected));
            assert!(!eligible(true, true, phase, Connection::Connected));
            for conn in [Connection::Disconnected, Connection::Reconnecting] {
                assert!(!eligible(true, false, phase, conn));
            }
        }
        for phase in [Phase::Ended, Phase::WaitingRoom, Phase::Loading] {
            assert!(!eligible(true, false, phase, Connection::Connected));
        }
    }

    #[test]
    fn colors_keep_slot_order_and_only_override_selected() {
        let labels: replay_label_colors::ReplayLabelColors = serde_json::from_value(json!({
            "PlayerColor":"#0093FF", "TransferredUnitsColor":"#00BAFF",
            "AllyColors":["#004BFF","#8000FF","#00FFFF","#00FF67"],
            "EnemyColors":["#FF006F","#FFAA43","#FF6A02","#FAEB04","#F600FF"]
        }))
        .expect("测试配色");
        let mut value = json!(labels);
        let game = decode_colors(&value).expect("11 个槽");
        assert_eq!(game, Settings::default().colors);
        assert_eq!(game[3], [128, 0, 255]);
        assert_eq!(game[10], [246, 0, 255]);
        let mut prefs = Options::default();
        prefs.overrides[10] = Some([4, 5, 6]);
        let mut expected = game;
        expected[10] = [4, 5, 6];
        assert_eq!(prefs.colors(game), expected);
        value["enemies"][4] = json!("#xyzxyz");
        assert!(decode_colors(&value).is_none());
    }

    #[test]
    fn physical_screen_bounds_preserve_signed_origin() {
        assert_eq!(
            physical_rect(-1920, -80, 530, 230),
            Some([-1920, -80, -1390, 150])
        );
        assert!(physical_rect(0, 0, 0, 2).is_none());
        assert!(physical_rect(i32::MAX, 0, 1, 1).is_none());
    }

    #[test]
    fn options_are_validated_and_aliases_resolve() {
        let mut prefs = Options::default();
        assert!(prefs.valid());
        assert_eq!(prefs.backend, "dxgi");
        prefs.backend = "wgc".to_owned();
        prefs.ttl_sec = 120.;
        prefs.target_fps = 240;
        assert!(prefs.valid());
        prefs.target_fps = 241;
        assert!(!prefs.valid());
        prefs.target_fps = 15;
        prefs.ttl_sec = f32::NAN;
        assert!(!prefs.valid());
        assert!(
            serde_json::from_value::<Options>(
                json!({"backend":"dxgi","targetFps":60,"ttlSec":15.0,"overrides":[null]})
            )
            .is_err()
        );
        assert_eq!(map_key("蜿蜒之河"), "green_forest_day");
        assert_eq!(map_key(" Narva Ice Fortress "), "snow_high_contrast");
        assert_eq!(map_key("鲁达森林"), "鲁达森林");
    }

    #[test]
    fn options_support_legacy_json_and_validate_vision_fields() {
        let legacy: Options = serde_json::from_value(json!({
            "backend": "dxgi",
            "targetFps": 60,
            "ttlSec": 15.0,
            "overrides": [null, null, null, null, null, null, null, null, null, null, null]
        }))
        .expect("旧版配置应向后兼容");
        assert_eq!(legacy.inference_backend, "auto");
        assert!(legacy.exclusions.is_empty());
        assert!(legacy.valid());

        let mut custom = legacy.clone();
        custom.inference_backend = "cpu".into();
        custom.exclusions = vec![[0.1, 0.2, 0.3, 0.4]];
        assert!(custom.valid());
        custom.inference_backend = "directml".into();
        assert!(custom.valid());
        custom.inference_backend = "cuda".into();
        assert!(!custom.valid());

        custom.inference_backend = "auto".into();
        custom.exclusions = vec![[0.1, 0.2, 0.3, 0.4]; 17];
        assert!(!custom.valid());
        custom.exclusions = vec![[0.5, 0.2, 0.5, 0.4]];
        assert!(!custom.valid());

        let act: Action = serde_json::from_value(json!("preview")).expect("preview action");
        assert!(matches!(act, Action::Preview));

        let v = preview_json(&PreviewFrame {
            frame: 7,
            width: 960,
            height: 540,
            png: vec![1, 2, 3],
            detections: vec![[0.1, 0.2, 0.3, 0.4]],
            minimap: Some([0.0, 0.7, 0.2, 1.0]),
            bax: None,
            exclusions: vec![[0.2, 0.2, 0.4, 0.4]],
            hud: vec![[0.0, 0.0, 0.2, 0.4]],
        });
        assert_eq!(v["frame"], 7);
        assert_eq!(v["image"], "data:image/png;base64,AQID");
        assert_eq!(
            v["exclusions"].as_array().expect("exclusions 数组").len(),
            1
        );
    }
}
