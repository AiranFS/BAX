//! 本机的一次性公告与公开封禁榜状态变化。
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};
use bax_core::{Phase, PlayerId};
use bax_store::Store;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State, Window};
use tokio::sync::Notify;

use crate::app::{AppState, MAIN_LABEL};

const KEY: &str = "notices.ledger.v1";
const PERIOD: u64 = 6 * 3600;
const RETRY: u64 = 15 * 60;
// 公告随应用发行；ID 一经发布即保持稳定。标题和正文同时在 en.json 登记。
type Bulletin = (
    Option<&'static str>,
    &'static str,
    &'static str,
    &'static str,
);
// 首个正式版的信件正文及署名由 SpecialNoticeDialog 按此 ID 排版。
const BULLETINS: &[Bulletin] = &[(
    Some("1.0.0"),
    "release-1.0.0",
    "🎉 BAX v1.0.0 正式版发布",
    "BAX 终于迎来了第一个正式版本！",
)];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Notice {
    id: String,
    #[serde(flatten)]
    body: NoticeBody,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
enum NoticeBody {
    Release {
        title: String,
        text: String,
    },
    Bans {
        players: Vec<(PlayerId, String)>,
        checked_at: u64,
    },
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BanReminder {
    id: PlayerId,
    name: String,
    checked_at: Option<u64>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
struct Ledger {
    enabled: bool,
    #[serde(default)]
    all_bans: bool,
    generation: u64,
    last_success: Option<u64>,
    previous_board: BTreeSet<PlayerId>,
    notified: BTreeSet<PlayerId>,
    #[serde(default)]
    history: Option<Vec<BanReminder>>,
    seen_releases: BTreeSet<String>,
    sequence: u64,
    pending: VecDeque<Notice>,
}

impl Ledger {
    fn load_history(&mut self, db: &Store) -> Result<()> {
        if self.history.is_some() {
            return Ok(());
        }
        // 旧版只保存去重 ID，入队就写入。排除仍在排队的批次，时间留空。
        let mut ids = self.notified.clone();
        for notice in &self.pending {
            if let NoticeBody::Bans { players, .. } = &notice.body {
                for (id, _) in players {
                    ids.remove(id);
                }
            }
        }
        let mut history = Vec::new();
        for id in ids {
            let player = db.player(id)?;
            let name = match player.as_ref().and_then(|p| p.display_name()) {
                Some(name) => name.to_owned(),
                None => db.report_player_name(id)?.unwrap_or_default(),
            };
            history.push(BanReminder {
                id,
                name,
                checked_at: None,
            });
        }
        self.history = Some(history);
        Ok(())
    }

    fn configure(&mut self, db: &Store, enabled: bool, all_bans: bool) -> Result<bool> {
        if (self.enabled, self.all_bans) == (enabled, all_bans) {
            return Ok(false);
        }
        self.set_enabled(enabled);
        self.all_bans = all_bans;
        self.restrict_pending(db)?;
        Ok(true)
    }

    // 旧版排队的提醒和切回同场范围前的提醒也要按当前范围展示。
    fn restrict_pending(&mut self, db: &Store) -> Result<()> {
        if self.all_bans {
            return Ok(());
        }
        for notice in &mut self.pending {
            if let NoticeBody::Bans { players, .. } = &mut notice.body {
                let met = db.encountered_player_ids(players.iter().map(|p| p.0))?;
                players.retain(|(id, _)| {
                    if met.contains(id) {
                        return true;
                    }
                    self.notified.remove(id);
                    false
                });
            }
        }
        self.pending
            .retain(|n| !matches!(&n.body, NoticeBody::Bans { players, .. } if players.is_empty()));
        Ok(())
    }

    fn set_enabled(&mut self, enabled: bool) {
        if self.enabled != enabled {
            self.enabled = enabled;
            self.generation += 1;
            self.last_success = None;
            self.previous_board.clear();
            self.pending.clear();
        }
    }

    fn observe(
        &mut self,
        known: &BTreeSet<PlayerId>,
        board: &BTreeMap<PlayerId, String>,
        now: u64,
    ) {
        let mut players = Vec::new();
        for id in known {
            if self.last_success.is_some()
                && !self.previous_board.contains(id)
                && let Some(name) = board.get(id)
                && self.notified.insert(*id)
            {
                players.push((*id, name.clone()));
            }
        }
        if !players.is_empty() {
            self.sequence += 1;
            self.pending.push_back(Notice {
                id: format!("ban-batch-{}", self.sequence),
                body: NoticeBody::Bans {
                    players,
                    checked_at: now,
                },
            });
        }
        self.last_success = Some(now);
        self.previous_board = board.keys().copied().collect();
    }

    fn next(&self, version: &str, safe: bool) -> Option<Notice> {
        self.next_from(version, safe, BULLETINS)
    }
    fn next_from(&self, version: &str, safe: bool, catalog: &[Bulletin]) -> Option<Notice> {
        if !safe {
            return None;
        }
        if let Some(&(.., id, title, text)) = catalog.iter().find(|(v, id, ..)| {
            v.is_none_or(|target| target == version) && !self.seen_releases.contains(*id)
        }) {
            return Some(Notice {
                id: id.into(),
                body: NoticeBody::Release {
                    title: title.into(),
                    text: text.into(),
                },
            });
        }
        self.pending.front().cloned()
    }

    fn presented(&mut self, id: &str) {
        if self.pending.front().is_some_and(|n| n.id == id) {
            if let Some(Notice {
                body:
                    NoticeBody::Bans {
                        players,
                        checked_at,
                    },
                ..
            }) = self.pending.pop_front()
            {
                let history = self.history.get_or_insert_default();
                history.splice(
                    ..0,
                    players.into_iter().map(|(id, name)| BanReminder {
                        id,
                        name,
                        checked_at: Some(checked_at),
                    }),
                );
            }
        } else {
            self.seen_releases.insert(id.into());
        }
    }
}

#[derive(Debug)]
pub struct Notices {
    inner: Mutex<(Store, Ledger)>,
    wake: Notify,
    display: Notify,
    auto_open: bool,
}

impl Notices {
    pub fn load(dir: &Path, auto_open: bool) -> Result<Self> {
        let store = Store::open(&bax_engine::store_path(dir))?;
        let mut ledger: Ledger = store.setting(KEY)?.unwrap_or_default();
        ledger.load_history(&store)?;
        ledger.restrict_pending(&store)?;
        Ok(Self {
            inner: Mutex::new((store, ledger)),
            wake: Notify::new(),
            display: Notify::new(),
            auto_open,
        })
    }

    fn history(&self) -> Result<Vec<BanReminder>> {
        let lock = self.inner.lock().map_err(|_| anyhow!("公告状态不可用"))?;
        let (db, state) = &*lock;
        let history = state.history.as_deref().unwrap_or_default();
        if state.all_bans {
            return Ok(history.to_vec());
        }
        let met = db.encountered_player_ids(history.iter().map(|p| p.id))?;
        Ok(history
            .iter()
            .filter(|p| met.contains(&p.id))
            .cloned()
            .collect())
    }

    /// 队列、基线及去重记录以单条 SQL 提交。落盘失败时继续使用原状态。
    fn change(&self, update: impl FnOnce(&Store, &mut Ledger) -> Result<bool>) -> Result<()> {
        let mut lock = self.inner.lock().map_err(|_| anyhow!("公告状态不可用"))?;
        let (db, ledger) = &mut *lock;
        let mut next = ledger.clone();
        if update(db, &mut next)? {
            db.set_setting(KEY, &next)?;
            *ledger = next;
        }
        Ok(())
    }

    fn record(&self, generation: u64, board: &BTreeMap<PlayerId, String>, at: u64) -> Result<()> {
        self.change(|db, state| {
            if !state.enabled || state.generation != generation {
                return Ok(false);
            }
            // 首次只保存整榜。以后只为新增上榜的 ID 做本机索引查询。
            let candidates = board.keys().copied().filter(|id| {
                state.last_success.is_some()
                    && !state.previous_board.contains(id)
                    && !state.notified.contains(id)
            });
            let eligible = if state.all_bans {
                candidates.collect()
            } else {
                db.encountered_player_ids(candidates)?
            };
            state.observe(&eligible, board, at);
            Ok(true)
        })
    }
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Gate {
    ready: bool,
    manual: bool,
    replay: bool,
    phase: Option<Phase>,
}

impl Gate {
    fn read(s: &bax_engine::Snapshot) -> Self {
        Self {
            ready: s.log.ready,
            manual: s.log.selected_file.is_some(),
            replay: s.replay.is_some(),
            phase: s.current.as_ref().map(|m| m.phase),
        }
    }
    fn safe(self, game_closed: impl FnOnce() -> bool) -> bool {
        (self.ready && !self.manual && !self.replay && self.phase.is_none_or(|p| p == Phase::Ended))
            || game_closed()
    }
}

fn game_closed() -> bool {
    #[cfg(windows)]
    {
        crate::win32::running_apps().is_ok_and(|apps| !apps.game)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// 仅展示任务写 AppStatus.notice。返回（有待展示、需等待游戏退出）。
fn publish(app: &AppHandle, notices: &Notices, gate: Gate) -> (bool, bool) {
    let version = env!("CARGO_PKG_VERSION");
    let Ok(lock) = notices.inner.lock() else {
        return (false, false);
    };
    let enabled = lock.1.enabled;
    let all_bans = lock.1.all_bans;
    let next = lock.1.next(version, true);
    drop(lock);
    let pending = next.is_some();
    let next = next.filter(|_| gate.safe(game_closed));
    let deferred = pending && next.is_none();
    let state = app.state::<AppState>();
    let previous = state.status();
    if previous.notice != next
        || previous.ban_monitor_enabled != enabled
        || previous.ban_monitor_all != all_bans
    {
        let should_open = next.is_some() && previous.notice != next && notices.auto_open;
        state.update_status(app, |s| {
            s.notice = next;
            s.ban_monitor_enabled = enabled;
            s.ban_monitor_all = all_bans;
        });
        if should_open {
            crate::app::show_main_window(app);
        }
    }
    (pending, deferred)
}

pub fn start(app: AppHandle) {
    let monitor = app.clone();
    tauri::async_runtime::spawn(async move {
        let notices = monitor.state::<Notices>();
        loop {
            let at = now();
            let (enabled, generation, last) = match notices.inner.lock() {
                Ok(l) => (l.1.enabled, l.1.generation, l.1.last_success),
                Err(_) => return,
            };
            let mut wait = PERIOD;
            if enabled {
                let due = last.map_or(at, |t| t.saturating_add(PERIOD));
                if due <= at {
                    match monitor.state::<AppState>().engine.ban_board().await {
                        Ok(board) => {
                            let saved = notices.record(generation, &board, now());
                            if saved.is_err() {
                                tracing::warn!("保存封禁榜同步结果失败");
                                wait = RETRY;
                            } else {
                                notices.display.notify_one();
                            }
                        }
                        Err(e) => {
                            wait = RETRY.max(e.retry_after().map_or(0, |d| d.as_secs()));
                            tracing::warn!(kind = ?e.kind(), "封禁榜同步未完成");
                        }
                    }
                } else {
                    wait = (due - at).min(PERIOD);
                }
            }
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(wait)), if enabled => (),
                _ = notices.wake.notified() => (),
            }
        }
    });
    tauri::async_runtime::spawn(async move {
        let notices = app.state::<Notices>();
        let mut snapshots = app.state::<AppState>().engine.subscribe();
        loop {
            let gate = Gate::read(&snapshots.borrow_and_update());
            let (pending, deferred) = publish(&app, &notices, gate);
            tokio::select! {
                _ = notices.display.notified() => (),
                changed = snapshots.wait_for(|s| Gate::read(s) != gate), if pending => {
                    if changed.is_err() { return; }
                },
                // 未配置日志、正在补读或日志停在对局中，游戏关闭时也可解除等待。
                _ = tokio::time::sleep(Duration::from_secs(15)), if deferred => (),
            }
        }
    });
}

#[tauri::command]
pub fn ban_history(notices: State<'_, Notices>) -> Result<Vec<BanReminder>, String> {
    notices.history().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_ban_monitor(
    notices: State<'_, Notices>,
    enabled: bool,
    all_bans: bool,
) -> Result<(), String> {
    notices
        .change(|db, s| s.configure(db, enabled, all_bans))
        .map_err(|e| e.to_string())?;
    notices.wake.notify_one();
    notices.display.notify_one();
    Ok(())
}

/// 仅允许主窗口打开公告中内置的两个页面。
#[tauri::command]
pub fn open_notice_link(window: Window, url: String) -> Result<(), String> {
    if window.label() != MAIN_LABEL
        || !matches!(
            url.as_str(),
            "https://github.com/JohnJinHM/BAX" | "https://space.bilibili.com/241071743"
        )
    {
        return Err("无效的公告链接".into());
    }
    std::process::Command::new("explorer.exe")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub fn notice_presented(
    window: Window,
    notices: State<'_, Notices>,
    id: String,
) -> Result<(), String> {
    if window.label() != MAIN_LABEL {
        return Err("只在主窗口显示公告".into());
    }
    notices
        .change(|_, s| {
            if s.next(env!("CARGO_PKG_VERSION"), true)
                .is_none_or(|n| n.id != id)
            {
                return Ok(false);
            }
            s.presented(&id);
            Ok(true)
        })
        .map_err(|e| e.to_string())?;
    notices.display.notify_one();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use bax_core::PlayerId;
    use std::collections::{BTreeMap, BTreeSet};
    fn board(ids: &[u64]) -> BTreeMap<PlayerId, String> {
        ids.iter()
            .map(|id| (PlayerId(*id), format!("Finch-{id}")))
            .collect()
    }
    fn known(ids: &[u64]) -> BTreeSet<PlayerId> {
        ids.iter().copied().map(PlayerId).collect()
    }

    fn record_encounter(db: &mut Store) -> Result<()> {
        use bax_core::{
            LogEvent, MatchId, RoomKind, RoomStatus, RosterEntry, Team, Timestamp, Tracker,
        };
        let mut tracker = Tracker::default();
        let at = Timestamp::from_secs(1);
        tracker.apply(at, &LogEvent::Persona { name: "Me".into() });
        tracker.apply(
            at,
            &LogEvent::RoomEntered {
                room: RoomKind::GameRoom,
                match_id: MatchId(12),
                status: Some(RoomStatus::WaitClients),
            },
        );
        tracker.apply(
            at,
            &LogEvent::PlayerList {
                players: vec![
                    RosterEntry {
                        id: PlayerId(3),
                        name: Some("Elm".into()),
                        team: Team::Alpha,
                    },
                    RosterEntry {
                        id: PlayerId(4),
                        name: Some("Me".into()),
                        team: Team::Bravo,
                    },
                ],
            },
        );
        db.record_match(tracker.current().expect("对局"))?;
        Ok(())
    }

    #[test]
    fn first_stable_letter_waits_for_safe_display_and_survives_restart_as_read() {
        let mut ledger = Ledger::default();
        assert!(ledger.next("0.7.1", true).is_none());
        assert!(ledger.next("1.0.0", false).is_none());
        let letter = ledger.next("1.0.0", true).expect("1.0 release letter");
        assert_eq!(letter.id, "release-1.0.0");
        assert!(matches!(letter.body, NoticeBody::Release { .. }));
        ledger.presented(&letter.id);
        let restart: Ledger =
            serde_json::from_value(serde_json::to_value(ledger).expect("save")).expect("load");
        assert!(restart.next("1.0.0", true).is_none());
    }

    #[test]
    fn targeted_release_is_claimed_once_and_only_after_safe_presentation() {
        let catalog = &[(Some("1.0"), "example", "Title", "Text")];
        let mut state = Ledger::default();
        assert!(state.next_from("9.9.9", true, catalog).is_none());
        assert!(state.next_from("1.0", false, catalog).is_none());
        let notice = state.next_from("1.0", true, catalog).expect("目标版本公告");
        state.presented(&notice.id);
        let restart: Ledger =
            serde_json::from_value(serde_json::to_value(state).expect("保存")).expect("重启");
        assert!(restart.next_from("1.0", true, catalog).is_none());
    }

    #[test]
    fn sqlite_restarts_preserve_pending_and_discard_failed_or_stale_sync() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let notices = Notices::load(dir.path(), false)?;
        let mut db = Store::open(&bax_engine::store_path(dir.path()))?;
        record_encounter(&mut db)?;
        db.save_player_identity(PlayerId(1), "Swift", None, None)?;
        db.save_report(
            bax_core::MatchId(91),
            r#"{"matchInfo":{"Data":{"2":{}}}}"#,
            Default::default(),
            bax_core::Timestamp::from_millis(7),
        )?;
        notices.change(|_, l| {
            l.set_enabled(true);
            Ok(true)
        })?;
        notices.record(1, &board(&[8]), 10)?;
        // 旧启用周期的迟到结果和本机处理失败的结果都不得改变已有基线。
        notices.record(0, &board(&[1, 2]), 15)?;
        assert!(
            notices
                .change(|db, l| {
                    l.observe(&db.encountered_player_ids([PlayerId(3)])?, &board(&[3]), 16);
                    Err(anyhow!("模拟处理失败"))
                })
                .is_err()
        );
        drop(notices);
        let notices = Notices::load(dir.path(), false)?;
        {
            let l = notices.inner.lock().expect("读状态");
            assert!(l.1.pending.is_empty());
            assert_eq!(l.1.last_success, Some(10));
        }
        notices.record(1, &board(&[1, 2, 3, 4, 8]), 20)?;
        drop(notices);
        let notices = Notices::load(dir.path(), false)?;
        let result = notices
            .inner
            .lock()
            .expect("读状态")
            .1
            .next("test", true)
            .expect("待展示公告");
        assert!(
            matches!(result.body, NoticeBody::Bans { players, .. } if players == [(PlayerId(3), "Finch-3".into())])
        );
        assert!(notices.history()?.is_empty(), "待展示批次不进入历史");
        notices.change(|_, l| {
            l.presented(&result.id);
            Ok(true)
        })?;
        drop(notices);
        let notices = Notices::load(dir.path(), false)?;
        let history = notices.history()?;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].name, "Finch-3");
        assert_eq!(history[0].checked_at, Some(20));
        assert!(
            notices
                .inner
                .lock()
                .expect("读状态")
                .1
                .next("test", true)
                .is_none()
        );
        Ok(())
    }

    #[test]
    fn full_board_opt_in_keeps_baseline_and_scopes_history_and_pending() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Store::open(&bax_engine::store_path(dir.path()))?;
        record_encounter(&mut db)?;
        let notices = Notices::load(dir.path(), false)?;
        notices.change(|db, s| s.configure(db, true, false))?;
        notices.record(1, &board(&[10]), 10)?;
        notices.change(|db, s| s.configure(db, true, true))?;
        drop(notices);
        let notices = Notices::load(dir.path(), false)?;
        notices.record(1, &board(&[10, 11]), 20)?;
        notices.change(|_, s| {
            s.presented("ban-batch-1");
            Ok(true)
        })?;
        let history = notices.history()?;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].id, PlayerId(11));
        notices.record(1, &board(&[3, 10, 11, 12]), 30)?;
        notices.change(|db, s| s.configure(db, true, false))?;
        assert!(notices.history()?.is_empty());
        notices.change(|_, s| {
            let batch = s.next("test", true).expect("保留同场玩家");
            assert!(matches!(batch.body, NoticeBody::Bans { players, .. } if players == [(PlayerId(3), "Finch-3".into())]));
            s.presented(&batch.id);
            Ok(true)
        })?;
        assert_eq!(notices.history()?.len(), 1);
        notices.change(|db, s| s.configure(db, true, true))?;
        assert_eq!(notices.history()?.len(), 2);
        Ok(())
    }

    #[test]
    fn legacy_ids_exclude_pending_and_keep_local_names_after_disabling() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let mut db = Store::open(&bax_engine::store_path(dir.path()))?;
        record_encounter(&mut db)?;
        let mut old = Ledger::default();
        old.set_enabled(true);
        old.notified.insert(PlayerId(3));
        old.observe(&known(&[2]), &board(&[3]), 10);
        old.observe(&known(&[2]), &board(&[2, 3]), 20);
        let mut json = serde_json::to_value(old)?;
        json.as_object_mut().expect("ledger").remove("history");
        json.as_object_mut().expect("ledger").remove("all_bans");
        db.set_setting(KEY, &json)?;
        let notices = Notices::load(dir.path(), false)?;
        notices.change(|_, l| {
            assert!(l.pending.is_empty());
            l.set_enabled(false);
            Ok(true)
        })?;
        drop(notices);
        let history = Notices::load(dir.path(), false)?.history()?;
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].name, "Elm");
        assert_eq!(history[0].checked_at, None);
        Ok(())
    }

    #[test]
    fn untargeted_special_notice_keeps_the_same_seen_id_across_releases() {
        let catalog: &[Bulletin] = &[(None, "example-service-notice", "例", "示例")];
        let mut ledger = Ledger::default();
        let notice = ledger.next_from("1.0", true, catalog).expect("通用公告");
        assert_eq!(notice.id, "example-service-notice");
        ledger.presented(&notice.id);
        assert!(ledger.next_from("1.1", true, catalog).is_none());
    }

    #[test]
    fn playing_backfilling_and_selecting_an_old_log_wait_until_idle() {
        for gate in [
            Gate {
                ready: false,
                manual: false,
                replay: false,
                phase: None,
            },
            Gate {
                ready: true,
                manual: true,
                replay: false,
                phase: None,
            },
            Gate {
                ready: true,
                manual: false,
                replay: true,
                phase: None,
            },
            Gate {
                ready: true,
                manual: false,
                replay: false,
                phase: Some(Phase::InBattle),
            },
        ] {
            assert!(!gate.safe(|| false));
            assert!(gate.safe(|| true));
        }
        assert!(
            Gate {
                ready: true,
                manual: false,
                replay: false,
                phase: Some(Phase::Ended)
            }
            .safe(|| false)
        );
    }

    #[test]
    fn monitor_diffs_full_boards_including_new_archive_entries_and_survives_restart() {
        let mut state = Ledger::default();
        assert!(!state.enabled);
        state.set_enabled(true);
        state.observe(&known(&[1, 2, 3, 4]), &board(&[1, 6, 9]), 10);
        assert!(state.next("9.9.9", true).is_none());
        // 两次同步之间才收录 5 和 6。5 新上榜应提醒；6 原已在榜保持安静。
        state.observe(&known(&[1, 2, 3, 4, 5, 6]), &board(&[1, 2, 3, 5, 6, 9]), 20);
        assert!(state.next("9.9.9", false).is_none());
        let mut restart: Ledger =
            serde_json::from_value(serde_json::to_value(state).expect("保存")).expect("重启");
        let result = restart.next("9.9.9", true).expect("变化");
        let NoticeBody::Bans {
            players,
            checked_at,
        } = result.body
        else {
            panic!("封禁批次")
        };
        assert_eq!(checked_at, 20);
        assert_eq!(
            players,
            [
                (PlayerId(2), "Finch-2".into()),
                (PlayerId(3), "Finch-3".into()),
                (PlayerId(5), "Finch-5".into())
            ]
        );
        restart.presented(&result.id);
        restart.observe(&known(&[1, 2, 3, 4, 5]), &board(&[1, 5]), 30);
        restart.observe(&known(&[1, 2, 3, 4, 5]), &board(&[1, 2, 3, 5]), 40);
        assert!(restart.next("9.9.9", true).is_none());
        restart.set_enabled(false);
        restart.set_enabled(true);
        restart.observe(&known(&[1, 2, 3, 4, 5]), &board(&[4]), 50);
        assert!(restart.next("9.9.9", true).is_none());
    }
}
