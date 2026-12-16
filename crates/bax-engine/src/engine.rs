//! 引擎的对外句柄。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bax_batrace::{ApiError, BatraceClient};
use bax_core::reminder::{self, ReminderRule};
use bax_core::{MatchId, PlayerId, Team};
use bax_gamelog::LogZone;
use bax_store::{HistoryRow, PlayerHit, Store, StoreError};
use serde::Serialize;
use tokio::sync::{Notify, mpsc, oneshot, watch};
use tokio::task::JoinHandle;

use crate::api_requests::RequestMeter;
use crate::clock::Clock;
use crate::config::EngineConfig;
use crate::logthread::LogSource;
use crate::player::{PlayerDetail, ProfileLookup};
use crate::postmatch::{self, MatchReportView};
use crate::reports::{ReportTiming, ReportWorker};
use crate::session::{Command, LOG_DIR_KEY, Parts, REMINDERS_KEY, SELF_ID_KEY, Session, UI_PREFIX};
use crate::snapshot::Snapshot;
use crate::{CareerSummary, MatchJournal, StudyFilter, StudyPage, StudyRow};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct DataHealth {
    pub archive: bax_store::study::ArchiveHealth,
    pub cache_bytes: Option<u64>,
    pub replay_bytes: Option<u64>,
}

/// 启动失败的原因。
#[derive(Debug, thiserror::Error)]
pub enum EngineError {
    #[error("无法打开长期库：{0}")]
    Store(#[from] StoreError),
    #[error("接口客户端配置错误：{0}")]
    Api(#[from] ApiError),
}

/// 命令没有执行。
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum CommandError {
    #[error("引擎已经停止")]
    Stopped,
    /// 命令被拒绝，内容是给使用者看的原因。
    #[error("{0}")]
    Rejected(String),
}

/// 保留原始计数，界面按当前语言显示同步结果。
#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FightSyncSummary {
    pub stopped: bool,
    pub saved: usize,
    pub reused: usize,
    pub skipped: usize,
    pub failure: Option<String>,
}

/// 一次历史日志导入的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ImportSummary {
    /// 读完的日志文件数。
    pub files: u32,
    /// 写入长期库的不同比赛数。
    pub matches: u32,
    /// 读不了或写不进去的文件数。
    pub failed: u32,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct BadgeProfile {
    pub rank: Option<i64>,
    pub level: Option<i64>,
    pub rating: Option<f64>,
    pub trace_count: Option<u32>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FightClass {
    pub class: bax_core::report::UnitClass,
    pub count: u32,
    pub value: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct OpeningUnit {
    pub id: i64,
    pub name: String,
    pub class: bax_core::report::UnitClass,
}

impl OpeningUnit {
    pub(super) fn from_catalog(id: i64, kind: Option<&bax_core::report::UnitKind>) -> Self {
        Self {
            id,
            class: kind.map_or(bax_core::report::UnitClass::Other, |k| {
                bax_core::report::UnitClass::of(k.category, k.role)
            }),
            name: kind
                .and_then(|k| k.name.clone())
                .unwrap_or_else(|| format!("单位 #{id}")),
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlayerFight {
    pub mode: crate::MatchMode,
    pub roster: Vec<bax_store::FightMember>,
    pub winner: Option<bax_core::Team>,
    pub performance: Option<bax_store::FightPerformance>,
    pub deployed_units: Vec<OpeningUnit>,
    pub composition: Vec<FightClass>,
    /// Distinct opening units, or None when timing or deployments are unavailable.
    pub opening: Option<Vec<OpeningUnit>>,
    pub model_values: Option<BTreeMap<i64, i64>>,
    pub match_id: MatchId,
    pub has_local_log: bool,
    pub played_together: bool,
    pub relation: Option<bax_store::Relation>,
    pub start: Option<bax_core::Timestamp>,
    pub duration_secs: Option<i64>,
    pub map: Option<String>,
    pub team: Option<bax_core::Team>,
    pub won: Option<bool>,
    pub is_draw: bool,
    pub rating_delta: Option<f64>,
    pub specs: Vec<crate::specs::SpecPreference>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlayerFightArchive {
    pub sync: FightSyncState,
    pub has_synced_fights: bool,
    pub last_queried_at: Option<bax_core::Timestamp>,
    pub fights: Vec<PlayerFight>,
}

/// Successful coverage of the recent 20, independent of the last query attempt.
#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FightSyncState {
    pub completed_at: Option<bax_core::Timestamp>,
    pub retry_at: Option<bax_core::Timestamp>,
}

impl FightSyncState {
    fn key(id: PlayerId) -> String {
        format!("players.recentFightSync.{id}")
    }
    fn read(store: &Store, id: PlayerId) -> Result<Self, StoreError> {
        Ok(store.setting(&Self::key(id))?.unwrap_or_default())
    }
}

fn fight_retry_ms(err: &ApiError) -> i64 {
    let delay = if err.is_transient() {
        60_000
    } else {
        30 * 60_000
    };
    let requested = err
        .retry_after()
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
    requested.max(delay)
}

type FightSearches = Mutex<BTreeMap<PlayerId, watch::Sender<bool>>>;
struct FightSearch<'a> {
    jobs: &'a FightSearches,
    id: PlayerId,
}
impl Drop for FightSearch<'_> {
    fn drop(&mut self) {
        self.jobs.lock().expect("fight searches").remove(&self.id);
    }
}

/// 正在运行的引擎。丢弃句柄会让引擎停下；需要等它收尾时用 [`Engine::shutdown`]。
#[derive(Debug)]
pub struct Engine {
    commands: mpsc::Sender<Command>,
    snapshots: watch::Receiver<Arc<Snapshot>>,
    task: JoinHandle<()>,
    /// 单独刷新一名玩家时直接用它发请求，不占用会话。
    client: BatraceClient,
    request_meter: Arc<RequestMeter>,
    store_path: PathBuf,
    log_index: Arc<Mutex<crate::match_files::LogIndex>>,
    replay_availability: Arc<crate::replay::ReplayAvailability>,
    study: Arc<Mutex<crate::study::StudyReader>>,
    log_zone: LogZone,
    /// 战后归档任务。
    reports: JoinHandle<()>,
    spec_reports: JoinHandle<()>,
    /// 为名单上的玩家取比赛摘要、供实力评级使用的任务。
    strength_feeds: JoinHandle<()>,
    fight_searches: FightSearches,
    archive_events: mpsc::UnboundedSender<crate::reports::ReportEvent>,
    report_notify: Arc<Notify>,
    /// 首屏查询单独使用只读连接，避免排在批量评级、队伍画像或校准之后。
    foreground: Arc<Mutex<Store>>,
    /// 后台统计与按需写入，不经过对局会话。
    reader: Arc<Mutex<Store>>,
    /// 实力评级的单场结果缓存。
    strength: Arc<crate::strength::Cache>,
    clock: Arc<dyn Clock>,
}

impl Engine {
    pub async fn ban_board(&self) -> Result<BTreeMap<PlayerId, String>, ApiError> {
        self.client.ban_board().await
    }

    pub async fn check_data_sources(&self) -> Vec<bax_batrace::client::SourceCheck> {
        self.client.check_sources().await
    }

    pub async fn api_request_counts(&self) -> Result<bax_store::ApiRequestCounts, CommandError> {
        let meter = Arc::clone(&self.request_meter);
        tokio::task::spawn_blocking(move || meter.counts())
            .await
            .map_err(|err| CommandError::Rejected(err.to_string()))?
    }

    pub async fn search_batrace_players(
        &self,
        query: &str,
    ) -> Result<bax_batrace::model::PlayerSearchResponse, CommandError> {
        let query = query.trim();
        if query.is_empty() {
            return Ok(Default::default());
        }
        self.client
            .search_players(query)
            .await
            .map(|response| response.data)
            .map_err(|error| CommandError::Rejected(error.to_string()))
    }

    /// 保存已打开的搜索结果，即使后续 STB 刷新失败也能从本地重试。
    pub async fn save_batrace_player(
        &self,
        hit: crate::PlayerSearchHit,
    ) -> Result<(), CommandError> {
        if hit.id == 0 {
            return Err(CommandError::Rejected("玩家 ID 无效".into()));
        }
        let at = self.clock.now();
        self.read(move |store| {
            store
                .save_viewed_player(
                    PlayerId(hit.id),
                    &hit.name,
                    hit.steam_id.as_deref(),
                    hit.level,
                    at,
                )
                .map_err(|err| err.to_string())
        })
        .await
    }

    /// 用本机账号隔离用户手动确认的开局队友。
    pub async fn roster_teammates(
        &self,
        owner: PlayerId,
        changes: BTreeMap<PlayerId, bool>,
    ) -> Result<std::collections::BTreeSet<PlayerId>, CommandError> {
        if owner.get() == 0 {
            return Err(CommandError::Rejected("玩家 ID 无效".into()));
        }
        self.read(move |store| {
            store
                .roster_teammates(owner, &changes)
                .map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn cached_badge_profiles(
        &self,
        ids: Vec<PlayerId>,
    ) -> Result<BTreeMap<PlayerId, BadgeProfile>, CommandError> {
        self.read(move |store| {
            let players = store.players(&ids).map_err(|e| e.to_string())?;
            Ok(players
                .into_iter()
                .map(|p| {
                    (
                        p.id,
                        BadgeProfile {
                            rank: p.rank,
                            level: p.level,
                            rating: p.rating,
                            trace_count: p.trace_count,
                        },
                    )
                })
                .collect())
        })
        .await
    }

    /// 打开长期库并启动引擎。必须在 tokio 运行时里调用。
    pub fn start(config: EngineConfig, clock: Arc<dyn Clock>) -> Result<Engine, EngineError> {
        let started = Instant::now();
        let store = Store::open(&config.store_path).inspect_err(|err| {
            tracing::error!(store = %config.store_path.display(), error = %err, "无法打开长期库");
        })?;
        let store_path = config.store_path.clone();
        let log_zone = config.log_zone;
        let request_meter = Arc::new(RequestMeter::new(
            store_path.parent().unwrap_or(Path::new(".")),
            Arc::clone(&clock),
        ));
        let client =
            BatraceClient::new(config.api.clone())?.with_request_observer(request_meter.clone());

        let saved_source = store.setting::<LogSource>(LOG_DIR_KEY).ok().flatten();
        let log_dir_source = match (&config.log_dir, &saved_source) {
            (Some(_), _) => "启动参数",
            (None, Some(_)) => "设置",
            (None, None) => "自动定位",
        };
        let log_source = config
            .log_dir
            .clone()
            .map(LogSource::Directory)
            .or(saved_source);
        let self_hint = remembered_self(&store);
        let rules = saved_rules(&store);
        let ui = saved_ui_settings(&store);

        let config_store = config.store_path.clone();
        let (snapshot_tx, snapshots) = watch::channel(Arc::new(Snapshot::initial()));
        let (commands, command_rx) = mpsc::channel(16);

        // 战后归档与按需读取各用自己的连接；WAL 下读写互不阻塞
        let report_notify = Arc::new(Notify::new());
        let (report_tx, report_rx) = mpsc::unbounded_channel();
        let spec_store = Store::open(&config.store_path)?;
        let spec_events = report_tx.clone();
        let strength = Arc::new(crate::strength::Cache::default());
        let strength_store = Store::open(&config.store_path)?;
        let strength_events = report_tx.clone();
        let worker = ReportWorker {
            store: Store::open(&config.store_path)?,
            client: client.clone(),
            clock: Arc::clone(&clock),
            timing: ReportTiming::from_config(&config),
            notify: Arc::clone(&report_notify),
            events: report_tx.clone(),
        };
        let reader = Arc::new(Mutex::new(Store::open(&config.store_path)?));
        let foreground = Arc::new(Mutex::new(Store::open_read_only(&config.store_path)?));

        let study = Arc::new(Mutex::new(crate::study::StudyReader::open(
            &config.store_path,
        )?));
        let session = Session::new(Parts {
            config,
            clock: Arc::clone(&clock),
            store,
            client: client.clone(),
            log_source,
            self_hint,
            rules,
            ui,
            snapshot_tx,
            report_notify: Arc::clone(&report_notify),
            report_rx,
        });
        let task = tokio::spawn(session.run(command_rx));
        let reports = tokio::spawn(worker.run());
        let spec_reports = tokio::spawn(crate::spec_worker::run(
            spec_store,
            client.clone(),
            Arc::clone(&clock),
            snapshots.clone(),
            spec_events,
        ));
        let strength_feeds = tokio::spawn(crate::strength_worker::run(
            strength_store,
            client.clone(),
            Arc::clone(&clock),
            Arc::clone(&strength),
            snapshots.clone(),
            strength_events,
        ));
        tracing::info!(
            store = %config_store.display(),
            log_dir_source = %log_dir_source,
            elapsed_ms = started.elapsed().as_millis() as u64,
            "引擎启动"
        );
        Ok(Engine {
            commands,
            snapshots,
            task,
            client,
            request_meter,
            store_path,
            log_index: Default::default(),
            log_zone,
            reports,
            spec_reports,
            strength_feeds,
            fight_searches: Mutex::default(),
            replay_availability: Arc::default(),
            study,
            archive_events: report_tx,
            report_notify,
            reader,
            foreground,
            strength,
            clock,
        })
    }

    /// 最新的快照。
    pub fn snapshot(&self) -> Arc<Snapshot> {
        Arc::clone(&self.snapshots.borrow())
    }

    /// 订阅快照。接收端只保留最新的一份，处理得慢不会积压。
    pub fn subscribe(&self) -> watch::Receiver<Arc<Snapshot>> {
        self.snapshots.clone()
    }

    pub async fn game_stopped_during_replay(&self, id: MatchId) -> Result<(), CommandError> {
        self.send(Command::GameStoppedDuringReplay(id)).await
    }

    /// 重新获取当前比赛全部玩家的资料。
    pub async fn refresh_players(&self) -> Result<(), CommandError> {
        self.send(Command::RefreshPlayers).await
    }

    /// 改用另一个日志目录并记住这个选择；`None` 表示改回自动定位。
    /// 返回时新的日志线程已经启动，当前比赛的状态已经清空。
    pub async fn set_log_dir(&self, dir: Option<PathBuf>) -> Result<(), CommandError> {
        if let Some(path) = dir.clone() {
            tokio::task::spawn_blocking(move || std::fs::read_dir(path).map(drop))
                .await
                .map_err(|e| CommandError::Rejected(e.to_string()))?
                .map_err(|e| CommandError::Rejected(format!("无法读取所选目录：{e}")))?;
        }
        self.set_log_source(dir.map(LogSource::Directory)).await
    }

    pub async fn set_log_file(&self, file: PathBuf) -> Result<(), CommandError> {
        let file = tokio::task::spawn_blocking(move || {
            std::fs::File::open(&file).and_then(|handle| {
                if handle.metadata()?.is_file() {
                    Ok(file)
                } else {
                    Err(std::io::Error::other("所选路径不是文件"))
                }
            })
        })
        .await
        .map_err(|e| CommandError::Rejected(e.to_string()))?
        .map_err(|e| CommandError::Rejected(format!("无法读取所选文件：{e}")))?;
        self.set_log_source(Some(LogSource::File { file })).await
    }

    async fn set_log_source(&self, source: Option<LogSource>) -> Result<(), CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::SetLogSource { source, done }).await?;
        reply(wait).await
    }

    /// 替换全部提醒规则并保存。
    pub async fn set_reminders(&self, rules: Vec<ReminderRule>) -> Result<(), CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::SetReminders { rules, done }).await?;
        reply(wait).await
    }

    pub async fn reserve_reminder_id(&self) -> Result<u32, CommandError> {
        self.read(|store| store.reserve_reminder_id().map_err(|e| e.to_string()))
            .await
    }

    /// 手动校准当前比赛的计时：此刻处于正式开局后 `elapsed_ms` 毫秒，准备阶段里为负数。
    pub async fn calibrate(&self, elapsed_ms: i64) -> Result<(), CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::Calibrate { elapsed_ms, done }).await?;
        reply(wait).await
    }

    /// 保存一项界面设置。键必须以 `ui.` 开头；值为 `null` 时删除这一项。
    pub async fn set_ui_setting(
        &self,
        key: impl Into<String>,
        value: serde_json::Value,
    ) -> Result<(), CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::SetUiSetting {
            key: key.into(),
            value,
            done,
        })
        .await?;
        reply(wait).await
    }

    /// 一名玩家的完整档案；长期库里没有这名玩家时为 `None`。
    pub async fn player_detail(&self, id: PlayerId) -> Result<Option<PlayerDetail>, CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::PlayerDetail { id, done }).await?;
        reply_with(wait).await
    }

    /// 按名字或 ID 查找玩家；查询为空时列出最近见过的玩家。
    pub async fn search_players(
        &self,
        query: impl Into<String>,
        limit: u32,
    ) -> Result<Vec<PlayerHit>, CommandError> {
        self.search_players_filtered(query, limit, 0, "recent".into(), "all".into())
            .await
    }

    pub async fn search_players_filtered(
        &self,
        query: impl Into<String>,
        limit: u32,
        offset: u32,
        sort: String,
        filter: String,
    ) -> Result<Vec<PlayerHit>, CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::SearchPlayers {
            query: query.into(),
            limit,
            offset,
            sort,
            filter,
            done,
        })
        .await?;
        reply_with(wait).await
    }

    pub async fn set_player_favorite(
        &self,
        id: PlayerId,
        favorite: bool,
    ) -> Result<(), CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::SetPlayerFavorite { id, favorite, done })
            .await?;
        reply(wait).await
    }

    /// 保存一名玩家的备注；内容为空时删除。
    pub async fn set_note(
        &self,
        id: PlayerId,
        body: impl Into<String>,
    ) -> Result<(), CommandError> {
        let (done, wait) = oneshot::channel();
        self.send(Command::SetNote {
            id,
            body: body.into(),
            done,
        })
        .await?;
        reply(wait).await
    }

    /// 立即从接口取一次这名玩家的资料并保存，不管他在不在当前比赛里。
    pub async fn refresh_player(&self, id: PlayerId) -> Result<(), CommandError> {
        let lookup = ProfileLookup::fetch(&self.client, id, self.clock.now(), |_| {}).await;
        let (done, wait) = oneshot::channel();
        self.send(Command::SaveProfile {
            id,
            lookup: Box::new(lookup),
            done,
        })
        .await?;
        reply(wait).await
    }

    /// 把当前日志目录里的全部历史日志导入长期库，用于统计以前同场的次数。
    ///
    /// 在后台线程里用另一个数据库连接导入，不阻塞对局会话；完成后刷新当前比赛的同场次数。
    /// 重复导入不会产生重复记录。
    pub async fn import_history(&self) -> Result<ImportSummary, CommandError> {
        let dir = self
            .snapshot()
            .log
            .dir
            .clone()
            .map(PathBuf::from)
            .ok_or_else(|| CommandError::Rejected("还没有找到日志目录".to_owned()))?;
        let files = tokio::task::spawn_blocking(move || bax_gamelog::tail::list_log_files(&dir))
            .await
            .map_err(|err| CommandError::Rejected(err.to_string()))?
            .map_err(|err| CommandError::Rejected(err.to_string()))?;
        self.import_log_files(files).await
    }

    pub async fn import_log_files(
        &self,
        files: Vec<PathBuf>,
    ) -> Result<ImportSummary, CommandError> {
        let store_path = self.store_path.clone();
        let zone = self.log_zone;
        let summary = tokio::task::spawn_blocking(move || -> Result<ImportSummary, String> {
            let mut store = Store::open(&store_path).map_err(|e| e.to_string())?;
            let report = crate::history::import_logs(&mut store, &files, zone, |_, _| {});
            Ok(ImportSummary {
                files: report.files as u32,
                matches: report.matches as u32,
                failed: report.failed.len() as u32,
            })
        })
        .await
        .map_err(|err| CommandError::Rejected(err.to_string()))?
        .map_err(CommandError::Rejected)?;
        tracing::info!(
            files = summary.files,
            matches = summary.matches,
            failed = summary.failed,
            "历史日志导入完成"
        );
        self.send(Command::ReloadArchive).await?;
        Ok(summary)
    }

    pub async fn player_overview(
        &self,
        id: PlayerId,
    ) -> Result<crate::PlayerOverview, CommandError> {
        self.read(move |store| {
            crate::player_overview::from_archive(store, id).map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn match_team_overview(
        &self,
        id: MatchId,
        choices: crate::TeamFactionChoices,
        history: bool,
    ) -> Result<Vec<crate::TeamOverview>, CommandError> {
        if history {
            return self
                .read(move |store| crate::team_overview::from_history(store, id, choices))
                .await;
        }
        let snapshot = self.snapshot();
        let Some(current) = snapshot
            .current
            .as_ref()
            .filter(|m| m.match_id == id && m.roster_known)
        else {
            return Ok(Vec::new());
        };
        let roster = |team| {
            let mut ids: Vec<_> = current
                .players
                .iter()
                .filter(|p| p.id.0 > 0 && p.team == Some(team))
                .map(|p| p.id)
                .collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        };
        let alpha = roster(Team::Alpha);
        let bravo = roster(Team::Bravo);
        self.read(move |store| {
            crate::team_overview::from_archive(store, id, &alpha, &bravo, choices)
                .map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn player_fights(&self, id: PlayerId) -> Result<PlayerFightArchive, CommandError> {
        let self_id = self.snapshot().self_id;
        Self::read_on(&self.foreground, move |store| {
            let last_queried_at = store.last_fight_query(id).map_err(|err| err.to_string())?;
            let rows = store
                .player_fights(id, self_id)
                .map_err(|err| err.to_string())?;
            let fights = rows
                .into_iter()
                .map(|row| {
                    let version = row.game_version.as_deref();
                    let catalog = bax_core::unit_catalog::kinds(version);
                    let specs = crate::specs::infer(&row.units, version)
                        .into_iter()
                        .flatten()
                        .map(|id| crate::specs::entry(vec![id], 1))
                        .collect();
                    let model_values = row
                        .model_values
                        .filter(|_| row.mode == crate::MatchMode::Ranked);
                    let values = model_values
                        .as_ref()
                        .and_then(|models| crate::unit_preferences::class_values(catalog, models));
                    let mut composition = BTreeMap::new();
                    let mut opening = Vec::new();
                    let mut deployed_units = Vec::new();
                    let start = row.start.map(|s| s.as_millis() / 1000);
                    let mut timed = false;
                    for (unit, n, spawned) in row.deployment {
                        let model = OpeningUnit::from_catalog(unit, catalog.get(&unit));
                        let class = model.class;
                        let share = composition.entry(class).or_insert(FightClass {
                            class,
                            count: 0,
                            value: values.as_ref().and_then(|v| v.get(&class).copied()),
                        });
                        share.count += n;
                        if let Some((at, begin)) = spawned.zip(start) {
                            timed = true;
                            if at < begin + 180 {
                                opening.push(model.clone());
                            }
                        }
                        deployed_units.push(model);
                    }
                    PlayerFight {
                        mode: row.mode,
                        composition: composition.into_values().collect(),
                        opening: timed.then_some(opening),
                        deployed_units,
                        model_values,
                        performance: (row.mode == crate::MatchMode::Ranked)
                            .then_some(row.performance),
                        winner: row.winner,
                        is_draw: row.is_draw,
                        roster: row.roster,
                        match_id: row.id,
                        has_local_log: row.has_local_log,
                        played_together: row.played_together,
                        relation: row.relation,
                        start: row.start,
                        duration_secs: row.duration_secs,
                        map: crate::postmatch::map_name(row.map_id, row.log_map),
                        won: row.won,
                        team: row.team,
                        rating_delta: row
                            .rating_delta
                            .filter(|_| row.mode == crate::MatchMode::Ranked),
                        specs,
                    }
                })
                .collect();
            Ok(PlayerFightArchive {
                sync: FightSyncState::read(store, id).map_err(|e| e.to_string())?,
                has_synced_fights: last_queried_at.is_some()
                    && !store
                        .first_fight_query_pending(id)
                        .map_err(|e| e.to_string())?,
                last_queried_at,
                fights,
            })
        })
        .await
    }

    pub async fn radar_distributions(&self) -> Result<crate::RadarDistributions, CommandError> {
        self.read(|store| crate::radar_distribution::from_archive(store).map_err(|e| e.to_string()))
            .await
    }

    pub async fn unit_preferences(
        &self,
        ids: Vec<PlayerId>,
    ) -> Result<BTreeMap<PlayerId, crate::UnitPreference>, CommandError> {
        self.read(move |store| {
            crate::unit_preferences::preferences(store, &ids).map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn maggot_scores(
        &self,
        ids: Vec<PlayerId>,
    ) -> Result<BTreeMap<PlayerId, f64>, CommandError> {
        self.read(move |store| crate::maggot::scores(store, ids).map_err(|err| err.to_string()))
            .await
    }

    /// 实力评级：生涯统计加本地归档的有效排位战报，见 [`crate::StrengthRating`]。
    /// 在玩家档案主动刷新比赛摘要（BATrace，最多两页），与生涯统计和本地战报合在一起重算评级。
    ///
    /// 摘要只留在内存里；之后 [`Engine::strength_ratings`] 给出的评级也包含它。
    pub async fn lookup_strength(
        &self,
        id: PlayerId,
    ) -> Result<Option<crate::StrengthRating>, CommandError> {
        let cache = Arc::clone(&self.strength);
        let local_ids = self
            .read(move |store| {
                crate::strength::local_sample_ids(store, &cache, id).map_err(|err| err.to_string())
            })
            .await?;
        let (feed, _) = crate::strength::fetch_feed(&self.client, id, &local_ids)
            .await
            .map_err(|error| CommandError::Rejected(error.to_string()))?;
        self.strength.set_feed(id, feed, self.clock.now());
        let cache = Arc::clone(&self.strength);
        self.read(move |store| {
            crate::strength::ratings(store, &cache, vec![id])
                .map(|mut ratings| ratings.remove(&id))
                .map_err(|err| err.to_string())
        })
        .await
    }

    pub async fn strength_ratings(
        &self,
        ids: Vec<PlayerId>,
    ) -> Result<BTreeMap<PlayerId, crate::StrengthRating>, CommandError> {
        let cache = Arc::clone(&self.strength);
        self.read(move |store| {
            crate::strength::ratings(store, &cache, ids).map_err(|err| err.to_string())
        })
        .await
    }

    pub fn stop_player_fights(&self, id: PlayerId) {
        if let Some(stop) = self.fight_searches.lock().expect("fight searches").get(&id) {
            stop.send_replace(true);
        }
    }

    async fn record_fight_sync(
        &self,
        id: PlayerId,
        retry_ms: Option<i64>,
    ) -> Result<(), CommandError> {
        let now = self.clock.now();
        self.read(move |store| {
            let mut state = FightSyncState::read(store, id).map_err(|e| e.to_string())?;
            state.retry_at = retry_ms.map(|ms| now.plus_millis(ms));
            if retry_ms.is_none() {
                state.completed_at = Some(now);
            }
            store
                .set_setting(&FightSyncState::key(id), &state)
                .map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn sync_player_fights(
        &self,
        id: PlayerId,
        limit: u32,
    ) -> Result<FightSyncSummary, CommandError> {
        if !(1..=100).contains(&limit) {
            return Err(CommandError::Rejected("查询数量须为 1 至 100 场".into()));
        }
        let (tx, mut stop) = watch::channel(false);
        {
            let mut jobs = self.fight_searches.lock().expect("fight searches");
            let std::collections::btree_map::Entry::Vacant(slot) = jobs.entry(id) else {
                return Err(CommandError::Rejected("该玩家的查询正在进行".into()));
            };
            slot.insert(tx);
        }
        let _job = FightSearch {
            jobs: &self.fight_searches,
            id,
        };
        let queried_at = self.clock.now();
        self.read(move |store| {
            store
                .record_fight_query(id, queried_at)
                .map_err(|err| err.to_string())
        })
        .await?;
        let ids = tokio::select! {biased;
            _=stop.changed()=>return Ok(FightSyncSummary { stopped: true, ..Default::default() }),
            r=self.client.recent_fights(id)=>match r {
                Ok(ids) => ids,
                Err(err) => {
                    self.record_fight_sync(id, Some(fight_retry_ms(&err))).await?;
                    return Err(CommandError::Rejected(err.to_string()));
                }
            },
        };
        let recent_count = ids.len().min(20);
        let ids: Vec<_> = ids.into_iter().take(limit as usize).collect();
        let total = ids.len();
        let (ids, existing) = self
            .read(move |s| {
                let mut existing = std::collections::BTreeSet::new();
                for mid in &ids {
                    if s.has_report(*mid).map_err(|e| e.to_string())? {
                        existing.insert(*mid);
                    }
                }
                Ok((ids, existing))
            })
            .await?;
        let mut saved = 0;
        let mut reused = 0;
        let mut failure = None;
        let mut retry_ms = 0;
        let mut recent_complete = 0;
        for (index, mid) in ids.into_iter().enumerate() {
            if *stop.borrow() {
                break;
            }
            if existing.contains(&mid) {
                reused += 1;
                recent_complete += usize::from(index < recent_count);
                continue;
            }
            let report = tokio::select! {biased;
                _=stop.changed()=>break,
                report=self.client.match_report(mid)=>report,
            };
            match report {
                Ok(r) if r.data.players().any(|(player, _)| player == id) => {
                    self.archive_fetched_report(mid, r).await?;
                    saved += 1;
                    recent_complete += usize::from(index < recent_count);
                }
                Ok(_) => {
                    failure = Some("战报名单与玩家不符".into());
                    retry_ms = retry_ms.max(30 * 60_000);
                }
                Err(e) => {
                    retry_ms = retry_ms.max(fight_retry_ms(&e));
                    failure = Some(e.to_string());
                    if e.is_transient() {
                        break;
                    }
                }
            }
            tokio::select! {biased;
                _=stop.changed()=>break,
                _=tokio::time::sleep(std::time::Duration::from_millis(120))=>{},
            }
        }
        if saved + reused > 0 || (total == 0 && !*stop.borrow()) {
            self.read(move |store| store.confirm_fight_query(id).map_err(|e| e.to_string()))
                .await?;
        }
        if !*stop.borrow() && recent_complete == recent_count {
            self.record_fight_sync(id, None).await?;
        } else if failure.is_some() {
            self.record_fight_sync(id, Some(retry_ms)).await?;
        }
        Ok(FightSyncSummary {
            stopped: *stop.borrow(),
            saved,
            reused,
            skipped: total - saved - reused,
            failure,
        })
    }

    // 只读连接单独串行填充索引；释放锁后再运行聚合与本地回放核实。
    async fn read_study<T: Send + 'static>(
        &self,
        filter: StudyFilter,
        query: impl FnOnce(&crate::study::StudyIndex, &StudyFilter, &dyn Fn(MatchId) -> bool) -> T
        + Send
        + 'static,
    ) -> Result<T, CommandError> {
        let reader = Arc::clone(&self.study);
        let dir = self.snapshot().log.dir.as_ref().map(PathBuf::from);
        let replay = Arc::clone(&self.replay_availability);
        let cache = self.store_path.with_file_name("replays");
        tokio::task::spawn_blocking(move || {
            let mut study = reader
                .lock()
                .map_err(|_| CommandError::Rejected("战绩读取连接不可用".into()))?;
            study.set_log_dir(dir);
            let index = study
                .load(&filter)
                .map_err(|e| CommandError::Rejected(e.to_string()))?;
            drop(study);
            let game = crate::replay::game_dir();
            let probe = replay.batch(&cache, game.as_deref());
            Ok(query(&index, &filter, &probe))
        })
        .await
        .map_err(|e| CommandError::Rejected(e.to_string()))?
    }

    pub async fn study_page(
        &self,
        filter: StudyFilter,
        limit: u32,
        offset: u32,
    ) -> Result<StudyPage, CommandError> {
        self.read_study(filter, move |index, f, probe| {
            index.page(f, limit, offset, probe)
        })
        .await
    }

    pub async fn study_export(&self, filter: StudyFilter) -> Result<Vec<StudyRow>, CommandError> {
        self.read_study(filter, |index, f, probe| index.export(f, probe))
            .await
    }

    pub async fn career_summary(&self, filter: StudyFilter) -> Result<CareerSummary, CommandError> {
        self.read_study(filter.career(), |index, f, probe| index.summary(f, probe))
            .await
    }

    pub async fn match_journal(&self, id: MatchId) -> Result<MatchJournal, CommandError> {
        Self::read_on(&self.foreground, move |db| {
            db.match_journal(id).map_err(|e| e.to_string())
        })
        .await
    }

    pub async fn save_match_journal(
        &self,
        id: MatchId,
        journal: MatchJournal,
    ) -> Result<MatchJournal, CommandError> {
        self.read(move |db| {
            db.save_match_journal(id, journal)
                .map_err(|e| e.to_string())
        })
        .await
    }

    /// 比赛记录，新的在前，带战报状态。
    pub async fn match_history(
        &self,
        limit: u32,
        offset: u32,
    ) -> Result<Vec<HistoryRow>, CommandError> {
        self.search_match_history(limit, offset, String::new(), None)
            .await
    }

    pub async fn search_match_history(
        &self,
        limit: u32,
        offset: u32,
        query: String,
        player: Option<PlayerId>,
    ) -> Result<Vec<HistoryRow>, CommandError> {
        Self::read_on(&self.foreground, move |store| {
            store
                .search_match_history(limit.min(500), offset, &query, player)
                .map_err(|e| e.to_string())
        })
        .await
    }

    /// 一场比赛的战后分析；还没有战报时为 `None`。
    pub async fn match_report(&self, id: MatchId) -> Result<Option<MatchReportView>, CommandError> {
        let cache = self.store_path.with_file_name("replays");
        let replay = tokio::task::spawn_blocking(move || {
            crate::replay::local_analysis(&cache, crate::replay::game_dir().as_deref(), id)
        })
        .await
        .map_err(|err| CommandError::Rejected(err.to_string()))?;
        Self::read_on(&self.foreground, move |store| {
            postmatch::load_view(store, id, &replay)
        })
        .await
    }

    pub async fn match_destructions(
        &self,
        id: MatchId,
    ) -> Result<Option<crate::replay::MatchDestructions>, String> {
        let Some(model) = self.client.replay_meta::<crate::replay::Model>(id).await? else {
            return Ok(None);
        };
        let at = self.clock.now();
        self.read(move |store| model.archived_destructions(id, store, at).map(Some))
            .await
            .map_err(|e| e.to_string())
    }

    pub async fn match_replay(
        &self,
        id: MatchId,
    ) -> Result<Option<crate::replay::MatchReplay>, String> {
        let cache = self.store_path.with_file_name("replays");
        tokio::task::spawn_blocking(move || {
            crate::replay::local(&cache, crate::replay::game_dir().as_deref(), id)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    /// 本场回放整理成的场景；本机没有回放时为 `None`。
    pub async fn replay_scene(
        &self,
        id: MatchId,
    ) -> Result<Option<crate::replay_scene::ReplaySceneFile>, String> {
        let cache = self.store_path.with_file_name("replays");
        tokio::task::spawn_blocking(move || {
            crate::replay::local_scene(&cache, crate::replay::game_dir().as_deref(), id)
        })
        .await
        .map_err(|e| e.to_string())?
    }

    pub async fn import_replay(
        &self,
        path: PathBuf,
    ) -> Result<crate::replay_scene::ReplaySceneFile, String> {
        let cache = self.store_path.with_file_name("replays");
        tokio::task::spawn_blocking(move || crate::replay::import(&cache, &path))
            .await
            .map_err(|e| e.to_string())?
    }

    pub async fn has_match_replay(&self, id: MatchId) -> bool {
        let cache = self.store_path.with_file_name("replays");
        let index = Arc::clone(&self.replay_availability);
        tokio::task::spawn_blocking(move || {
            index.has_local(&cache, crate::replay::game_dir().as_deref(), id)
        })
        .await
        .unwrap_or(false)
    }

    pub async fn download_replay(
        &self,
        id: MatchId,
    ) -> Result<crate::replay_scene::ReplaySceneFile, String> {
        let cache = self.store_path.with_file_name("replays");
        let staged = crate::replay::stage(&cache)?;
        let mut file = tokio::fs::File::from_std(staged.reopen().map_err(|e| e.to_string())?);
        self.client.download_replay(id, &mut file).await?;
        drop(file);
        tokio::task::spawn_blocking(move || crate::replay::publish(staged, &cache, Some(id)))
            .await
            .map_err(|e| e.to_string())?
    }

    /// 定位所选比赛的原始日志。原件缺失时导出已有战报，或按同一对局号获取战报。
    pub async fn match_file(&self, id: MatchId) -> Result<crate::MatchFile, CommandError> {
        let mut known = self
            .read(move |s| s.match_log_files(id).map_err(|e| e.to_string()))
            .await?;
        let snapshot = self.snapshot();
        known.extend(
            snapshot
                .log
                .selected_file
                .iter()
                .chain(&snapshot.log.file)
                .map(PathBuf::from),
        );
        let dir = snapshot.log.dir.as_ref().map(PathBuf::from);
        let index = Arc::clone(&self.log_index);
        let local = tokio::task::spawn_blocking(move || {
            let mut index = index
                .lock()
                .map_err(|_| CommandError::Rejected("无法读取日志索引".into()))?;
            Ok(index.locate(id, known, dir.as_deref()))
        })
        .await
        .map_err(|e| CommandError::Rejected(e.to_string()))??;
        if let Some(path) = local {
            return Ok(crate::MatchFile::GameLog(path));
        }
        self.report_file(id).await.map(crate::MatchFile::Report)
    }

    /// 导出本场战报。玩家档案和本地比赛记录共用相同的归档。
    pub async fn report_file(&self, id: MatchId) -> Result<PathBuf, CommandError> {
        let raw = self.read_or_fetch_report(id).await?;
        let dir = self.store_path.with_file_name("match-reports");
        tokio::task::spawn_blocking(move || crate::match_files::export_report(&dir, id, &raw))
            .await
            .map_err(|e| CommandError::Rejected(e.to_string()))?
            .map_err(|e| CommandError::Rejected(format!("保存战报文件失败：{e}")))
    }

    pub async fn lookup_match_report(&self, id: MatchId) -> Result<(), CommandError> {
        self.read_or_fetch_report(id).await.map(drop)
    }

    async fn read_or_fetch_report(&self, id: MatchId) -> Result<String, CommandError> {
        let archived = self
            .read(move |store| {
                if store.report_cancelled(id).map_err(|e| e.to_string())? {
                    return Err("准备阶段已取消，这场比赛没有战报。".into());
                }
                store.report(id).map_err(|e| e.to_string())
            })
            .await?;
        let raw = match archived {
            Some(report) => report.raw,
            None => {
                let report = self
                    .client
                    .match_report(id)
                    .await
                    .map_err(|e| CommandError::Rejected(format!("战报下载失败：{e}")))?;
                self.archive_fetched_report(id, report).await?
            }
        };
        Ok(raw)
    }

    async fn archive_fetched_report(
        &self,
        id: MatchId,
        report: bax_batrace::Fetched<bax_batrace::model::MatchInfo>,
    ) -> Result<String, CommandError> {
        let now = self.clock.now();
        let (event, raw) = self
            .read(move |store| {
                let players = store
                    .save_report_with_players(
                        id,
                        &report.raw,
                        postmatch::report_meta(&report.data),
                        now,
                    )
                    .map_err(|e| e.to_string())?;
                Ok((
                    crate::reports::ReportEvent {
                        pending: store.pending_reports().map_err(|e| e.to_string())?,
                        archived: Some((id, players)),
                    },
                    report.raw,
                ))
            })
            .await?;
        let _ = self.archive_events.send(event);
        Ok(raw)
    }

    pub async fn data_health(&self) -> Result<DataHealth, CommandError> {
        let now = self.clock.now();
        let path = self.store_path.clone();
        self.read(move |store| {
            let cache = crate::cache_path(path.parent().unwrap_or(Path::new(".")));
            Ok(DataHealth {
                archive: store.archive_health(now).map_err(|e| e.to_string())?,
                cache_bytes: match cache.metadata() {
                    Ok(info) => Some(info.len()),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => Some(0),
                    Err(_) => None,
                },
                replay_bytes: replay_cache_bytes(&path.with_file_name("replays")),
            })
        })
        .await
    }

    pub async fn retry_missing_reports(&self) -> Result<u32, CommandError> {
        let now = self.clock.now();
        let (queued, pending) = self
            .read(move |store| {
                let queued = store
                    .retry_missing_reports(now)
                    .map_err(|e| e.to_string())?;
                Ok((queued, store.pending_reports().map_err(|e| e.to_string())?))
            })
            .await?;
        if queued > 0 {
            let _ = self.archive_events.send(crate::reports::ReportEvent {
                pending,
                archived: None,
            });
            self.report_notify.notify_one();
        }
        Ok(queued)
    }

    /// 立即去取一场比赛的战报；取不到时按时间表继续等。已经有战报时什么也不做。
    pub async fn fetch_report(&self, id: MatchId) -> Result<(), CommandError> {
        let now = self.clock.now();
        let queued = self
            .read(move |store| store.request_report(id, now).map_err(|e| e.to_string()))
            .await?;
        if queued {
            tracing::info!(match_id = %id, "手动请求战报");
            self.report_notify.notify_one();
        }
        Ok(())
    }

    /// 在阻塞线程池里用读取连接做一件事。
    async fn read<T, F>(&self, f: F) -> Result<T, CommandError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T, String> + Send + 'static,
    {
        Self::read_on(&self.reader, f).await
    }

    async fn read_on<T, F>(connection: &Arc<Mutex<Store>>, f: F) -> Result<T, CommandError>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T, String> + Send + 'static,
    {
        let reader = Arc::clone(connection);
        tokio::task::spawn_blocking(move || {
            let mut store = reader.lock().map_err(|_| "读取连接不可用".to_owned())?;
            f(&mut store)
        })
        .await
        .map_err(|err| CommandError::Rejected(err.to_string()))?
        .map_err(CommandError::Rejected)
    }

    /// 停下引擎，等它收尾。
    pub async fn shutdown(self) {
        let Engine {
            commands,
            task,
            reports,
            spec_reports,
            strength_feeds,
            ..
        } = self;
        drop(commands);
        let _ = task.await;
        // 会话停下后归档任务会自己退出；正在等网络的请求不必等完
        reports.abort();
        spec_reports.abort();
        strength_feeds.abort();
        let _ = reports.await;
        let _ = spec_reports.await;
        let _ = strength_feeds.await;
    }

    async fn send(&self, command: Command) -> Result<(), CommandError> {
        self.commands
            .send(command)
            .await
            .map_err(|_| CommandError::Stopped)
    }
}

async fn reply(wait: oneshot::Receiver<Result<(), String>>) -> Result<(), CommandError> {
    match wait.await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(reason)) => Err(CommandError::Rejected(reason)),
        Err(_) => Err(CommandError::Stopped),
    }
}

async fn reply_with<T>(wait: oneshot::Receiver<Result<T, String>>) -> Result<T, CommandError> {
    match wait.await {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(reason)) => Err(CommandError::Rejected(reason)),
        Err(_) => Err(CommandError::Stopped),
    }
}

/// 以前记住的本机玩家 ID；没有记过时，从历史名单里推断。
///
/// 本机玩家出现在自己的每一场比赛里，所以出现场次接近比赛总数的那个 ID 就是本机玩家。
fn remembered_self(store: &Store) -> Option<PlayerId> {
    if let Ok(Some(id)) = store.setting::<PlayerId>(SELF_ID_KEY) {
        return Some(id);
    }
    let (id, count, total) = store.most_common_player().ok().flatten()?;
    (count >= 5 && u64::from(count) * 10 >= u64::from(total) * 8).then_some(id)
}

/// 保存的提醒规则；没有保存过，或者保存的内容不合法时用默认规则。
fn saved_rules(store: &Store) -> Vec<ReminderRule> {
    match store.setting::<Vec<ReminderRule>>(REMINDERS_KEY) {
        Ok(Some(rules)) if reminder::validate(&rules).is_ok() => rules,
        Ok(None) => reminder::default_rules(),
        Ok(Some(_)) | Err(_) => {
            tracing::warn!("保存的提醒规则无法使用，改用默认规则");
            reminder::default_rules()
        }
    }
}

fn saved_ui_settings(store: &Store) -> BTreeMap<String, serde_json::Value> {
    let rows = store.settings_with_prefix(UI_PREFIX).unwrap_or_else(|err| {
        tracing::warn!(error = %err, "读取界面设置失败");
        Vec::new()
    });
    rows.into_iter()
        .filter_map(|(key, raw)| Some((key, serde_json::from_str(&raw).ok()?)))
        .collect()
}

/// 只取本机已缓存的回放包大小，不打开游戏目录，不解析文件内容。
fn replay_cache_bytes(dir: &Path) -> Option<u64> {
    let files = match std::fs::read_dir(dir) {
        Ok(files) => files,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Some(0),
        Err(_) => return None,
    };
    let mut total = 0;
    for file in files {
        let file = file.ok()?;
        let name = file.file_name();
        let name = name.to_string_lossy();
        if name.starts_with("fight_")
            && name.ends_with(".replay.zip")
            && file.file_type().ok()?.is_file()
        {
            total += file.metadata().ok()?.len();
        }
    }
    Some(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn history_and_player_archive_do_not_wait_for_background_statistics() {
        use std::time::Duration;
        let dir = tempfile::tempdir().expect("create test directory");
        let mut config = EngineConfig::new(dir.path());
        config.log_dir = Some(dir.path().into());
        let engine =
            Engine::start(config, Arc::new(crate::SystemClock)).expect("start test engine");
        let (started, ready) = oneshot::channel();
        let (release, wait) = std::sync::mpsc::channel();
        let background = engine.read(move |_| {
            started.send(()).expect("signal background task start");
            wait.recv_timeout(Duration::from_secs(5))
                .expect("wait for foreground queries");
            Ok(())
        });
        let foreground = async {
            ready.await.expect("background task started");
            let result = tokio::time::timeout(Duration::from_secs(2), async {
                assert!(
                    engine
                        .match_history(1, 0)
                        .await
                        .expect("read match history")
                        .is_empty()
                );
                assert!(
                    engine
                        .player_fights(PlayerId(42))
                        .await
                        .expect("read player fights")
                        .fights
                        .is_empty()
                );
            })
            .await;
            release.send(()).expect("release background task");
            result
        };
        let (background, foreground) = tokio::join!(background, foreground);
        engine.shutdown().await;
        background.expect("background task completed");
        foreground.expect("首屏查询被后台统计阻塞");
    }

    #[tokio::test]
    async fn study_query_releases_reader_before_processing_snapshot() {
        let dir = tempfile::tempdir().expect("temp");
        let mut config = EngineConfig::new(dir.path());
        config.log_dir = Some(dir.path().into());
        let engine = Engine::start(config, Arc::new(crate::SystemClock)).expect("engine");
        let reader = Arc::clone(&engine.study);
        let available = engine
            .read_study(StudyFilter::default(), move |_, _, _| {
                reader.try_lock().is_ok()
            })
            .await
            .expect("snapshot");
        engine.shutdown().await;
        assert!(
            available,
            "a slow replay filter must not block a second study read"
        );
    }

    #[test]
    fn health_replay_cache_counts_only_cached_replay_files() -> std::io::Result<()> {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("replays");
        assert_eq!(replay_cache_bytes(&path), Some(0));
        std::fs::create_dir(&path)?;
        std::fs::write(path.join("fight_12.replay.zip"), b"cached")?;
        std::fs::write(path.join("temp"), b"ignored")?;
        assert_eq!(replay_cache_bytes(&path), Some(6));
        Ok(())
    }
}
