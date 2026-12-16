//! 战后战报：原文归档、待获取队列、参考数据和比赛记录列表。
//!
//! 战报原文按接口返回的样子整份保存，口径变了可以重新解析。待获取队列跨重启保留：
//! 应用在战报出来之前退出，下次启动接着等。

use std::collections::{BTreeMap, BTreeSet};

use bax_core::{MatchId, Phase, PlayerId, Team, Timestamp};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;

use crate::Result;
use crate::store::{Store, id_from_db, id_to_db, phase_from_db, team_from_db, team_to_db};

pub use values::{ReportDeployment, ReportDeployments};

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchRating {
    pub match_id: MatchId,
    pub at: Option<Timestamp>,
    pub before: Option<f64>,
    pub after: Option<f64>,
}

const MAP_NAMES_EN: &str = include_str!("reports/maps-en.json");

/// Shared with history search and the frontend. Keep custom scenario names intact.
pub fn english_map_name(name: &str) -> &str {
    static NAMES: std::sync::LazyLock<BTreeMap<String, String>> =
        std::sync::LazyLock::new(|| serde_json::from_str(MAP_NAMES_EN).expect("bundled map names"));
    NAMES.get(name).map(String::as_str).unwrap_or(name)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StoredRaw {
    pub raw: String,
    pub fetched_at: Timestamp,
}

#[derive(Debug)]
pub struct RecentPlayerUnits {
    pub match_id: MatchId,
    pub units: BTreeSet<i64>,
    pub game_version: Option<String>,
}

/// 同一数据库快照中的战报原文和出兵单位。
#[derive(Debug)]
pub struct IndexedReport {
    pub report: StoredRaw,
    pub mode: MatchMode,
    pub units: BTreeMap<PlayerId, BTreeSet<i64>>,
    /// 复用归档时的队伍投影：TeamId 缺键为 Alpha，显式 null 或非法值未知。
    pub teams: BTreeMap<PlayerId, Team>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum MatchMode {
    Unknown,
    Ranked,
    Custom,
    Pve,
}

impl rusqlite::types::FromSql for MatchMode {
    fn column_result(value: rusqlite::types::ValueRef<'_>) -> rusqlite::types::FromSqlResult<Self> {
        match value.as_str()? {
            "ranked" => Ok(Self::Ranked),
            "custom" => Ok(Self::Custom),
            "pve" => Ok(Self::Pve),
            "unknown" => Ok(Self::Unknown),
            _ => Err(rusqlite::types::FromSqlError::InvalidType),
        }
    }
}

/// 从战报里摘出来、列表要用的几项。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ReportMeta {
    pub start_time: Option<Timestamp>,
    pub duration_secs: Option<i64>,
    pub map_id: Option<i64>,
    pub winner: Option<Team>,
}

/// 一份战报是什么时候取到的。用于验证 3：战报在 `last_miss_at` 之后、`fetched_at` 之前出现。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReportTiming {
    pub fetched_at: Timestamp,
    /// 开始等待的时刻（通常是比赛结束）；没经过队列直接取到的为 `None`。
    pub queued_at: Option<Timestamp>,
    /// 取到之前失败了几次。
    pub attempts: u32,
    /// 最后一次没取到的时刻。
    pub last_miss_at: Option<Timestamp>,
}

/// 待获取队列里的一场比赛。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QueuedReport {
    pub match_id: MatchId,
    /// 开始等待的时刻：比赛结束，或者手动请求的时刻。重试间隔从这里算起。
    pub queued_at: Timestamp,
    pub attempts: u32,
    /// 下一次尝试的时刻；`None` 表示已经放弃。
    pub next_at: Option<Timestamp>,
    pub last_error: Option<String>,
    /// 从计时起点到比赛结束有多久，毫秒；两者缺一时为 `None`。很短说明比赛没有真正打起来。
    pub battle_ms: Option<i64>,
}

/// 一场比赛的战报状态。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "state",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum ReportState {
    /// 有结束信号且在准备阶段附近取消，不请求战报。
    Cancelled,
    /// 没有战报，也不在等。
    None,
    /// 在等，`next_at` 再试。
    Pending {
        attempts: u32,
        next_at: Timestamp,
    },
    /// 试了足够多次仍然没有，不再自动尝试。
    GaveUp {
        attempts: u32,
        last_error: Option<String>,
    },
    Ready {
        fetched_at: Timestamp,
    },
}

/// 比赛记录列表里的一行。
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct HistoryRow {
    pub match_id: MatchId,
    /// 发现这场比赛的时刻。
    pub at: Timestamp,
    pub map: Option<String>,
    pub phase: Phase,
    pub self_team: Option<Team>,
    /// 本方是否获胜；没有战报或者不知道本方队伍时为 `None`。
    pub won: Option<bool>,
    /// 名单人数。
    pub players: u32,
    /// 从开局到结束的毫秒数；有战报时以战报为准。
    pub duration_ms: Option<i64>,
    pub report: ReportState,
    pub is_draw: bool,
}

pub(crate) mod values;

const INDEX_UNITS: &str = include_str!("reports/index-units.sql");
const INDEX_COMBAT_SCORES: &str = include_str!("reports/index-combat-scores.sql");

pub(crate) fn backfill_combat_scores(conn: &Connection) -> Result<()> {
    let mut reports = conn.prepare("SELECT match_id, raw FROM match_reports")?;
    let mut index = conn.prepare(INDEX_COMBAT_SCORES)?;
    let mut rows = reports.query([])?;
    while let Some(row) = rows.next()? {
        index.execute(params![row.get::<_, i64>(0)?, row.get::<_, String>(1)?])?;
    }
    Ok(())
}

fn indexed_units(row: &rusqlite::Row<'_>) -> Result<BTreeSet<i64>> {
    serde_json::from_str(&row.get::<_, String>(1)?)
        .map_err(|e| crate::StoreError::Corrupt(e.to_string()))
}

pub(crate) fn backfill_player_units(conn: &Connection) -> Result<()> {
    let mut reports = conn.prepare("SELECT match_id, start_time, raw FROM match_reports")?;
    let mut rows = reports.query([])?;
    let mut index = conn.prepare(INDEX_UNITS)?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let start: Option<i64> = row.get(1)?;
        let raw: String = row.get(2)?;
        index.execute(params![id, start, raw])?;
    }
    Ok(())
}

/// Repair both projections in the migration transaction; keep raw reports and fetch times.
pub(crate) fn reindex_transfers(conn: &Connection) -> Result<()> {
    let mut reports = conn.prepare(
        r#"SELECT match_id, start_time, raw FROM match_reports
        WHERE instr(raw, '"TransferredUnits"') > 0 OR instr(raw, '\u') > 0"#,
    )?;
    let mut rows = reports.query([])?;
    let mut index = conn.prepare(INDEX_UNITS)?;
    while let Some(row) = rows.next()? {
        let id: i64 = row.get(0)?;
        let raw: String = row.get(2)?;
        index.execute(params![id, row.get::<_, Option<i64>>(1)?, raw])?;
        conn.execute(
            "UPDATE report_player_units SET model_values=NULL WHERE match_id=?1",
            [id],
        )?;
        values::saved(conn, id, &raw)?;
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FightMember {
    pub id: PlayerId,
    pub name: Option<String>,
    pub team: Option<Team>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct FightPerformance {
    pub kills: i64,
    pub destruction_score: Option<i64>,
    pub loss_score: Option<i64>,
    pub losses: i64,
    pub objectives: i64,
    pub supplied_allies: i64,
    // 官方累计出兵分，含回收架次。
    pub spawned_score: Option<i64>,
}

#[derive(Debug)]
pub struct RadarGame {
    pub player: PlayerId,
    pub match_id: MatchId,
    pub game_version: Option<String>,
    pub deployed: i64,
    pub destruction_score: Option<i64>,
    pub objectives: i64,
    pub loss_score: Option<i64>,
    pub spawned_score: Option<i64>,
    pub duration_secs: Option<i64>,
    pub model_values: Option<BTreeMap<i64, i64>>,
}

#[derive(Debug)]
pub struct StoredPlayerFight {
    pub mode: MatchMode,
    pub roster: Vec<FightMember>,
    pub winner: Option<Team>,
    pub is_draw: bool,
    pub performance: FightPerformance,
    /// Unit id, original deployment count, earliest Unix spawn second.
    pub deployment: Vec<(i64, u32, Option<i64>)>,
    pub model_values: Option<BTreeMap<i64, i64>>,
    pub id: MatchId,
    pub game_version: Option<String>,
    pub has_local_log: bool,
    pub played_together: bool,
    pub relation: Option<crate::Relation>,
    pub start: Option<Timestamp>,
    pub duration_secs: Option<i64>,
    pub map_id: Option<i64>,
    pub log_map: Option<String>,
    pub team: Option<Team>,
    pub won: Option<bool>,
    pub rating_delta: Option<f64>,
    pub units: BTreeSet<i64>,
}

fn first_fight_query_key(id: PlayerId) -> String {
    format!("players.firstFightQueryPending.{}", id.get())
}

/// (Model ID, deployment count, first spawn in Unix seconds).
pub type ModelDeployment = (i64, u32, Option<i64>);

impl Store {
    /// Scan ranked participants without reading the original reports or their rosters.
    pub fn visit_radar_games(&self, mut visit: impl FnMut(RadarGame)) -> Result<()> {
        self.scan_radar_games(None, |game, _, _| visit(game))
    }

    /// One player's games, newest first. Only the recent model rankings need the deployment details.
    pub fn visit_player_overview_games(
        &self,
        id: PlayerId,
        visit: impl FnMut(RadarGame, Option<Timestamp>, &[ModelDeployment]),
    ) -> Result<()> {
        self.scan_radar_games(Some(id), visit)
    }

    fn scan_radar_games(
        &self,
        player: Option<PlayerId>,
        mut visit: impl FnMut(RadarGame, Option<Timestamp>, &[ModelDeployment]),
    ) -> Result<()> {
        let (deployment_column, scope) = if player.is_some() {
            (
                "i.deployment",
                "AND i.player_id=?1 ORDER BY i.start_time DESC, i.match_id DESC",
            )
        } else {
            (
                "(SELECT COALESCE(SUM(json_extract(value, '$[1]')), 0) FROM json_each(i.deployment))",
                "",
            )
        };
        let sql = format!(
            "SELECT i.player_id, i.match_id, i.destruction_score, i.objectives, i.loss_score, i.spawned_score,
                    r.duration_secs, i.model_values, {deployment_column}, r.start_time, m.game_version
             FROM report_player_units i JOIN match_reports r USING(match_id)
             JOIN classified_reports c USING(match_id)
             LEFT JOIN matches m ON m.id=i.match_id
             LEFT JOIN match_players mp ON mp.match_id=i.match_id AND mp.player_id=i.player_id
             WHERE c.mode='ranked' AND COALESCE(mp.team, CASE i.team_id WHEN 0 THEN 'alpha'
                       WHEN 1 THEN 'bravo' END) IN ('alpha','bravo') {scope}"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let mut rows = stmt.query(rusqlite::params_from_iter(
            player.map(|id| id_to_db(id.get())),
        ))?;
        while let Some(row) = rows.next()? {
            let models: Option<String> = row.get(7)?;
            let model_values = models
                .as_deref()
                .map(serde_json::from_str)
                .transpose()
                .map_err(|e| crate::StoreError::Corrupt(e.to_string()))?;
            let mut deployments: Vec<ModelDeployment> = Vec::new();
            let deployed = if player.is_some() {
                deployments = serde_json::from_str(&row.get::<_, String>(8)?)
                    .map_err(|e| crate::StoreError::Corrupt(e.to_string()))?;
                deployments.iter().map(|d| i64::from(d.1)).sum()
            } else {
                row.get(8)?
            };
            visit(
                RadarGame {
                    player: PlayerId(id_from_db(row.get(0)?)),
                    match_id: MatchId(id_from_db(row.get(1)?)),
                    game_version: row.get(10)?,
                    destruction_score: row.get(2)?,
                    objectives: row.get(3)?,
                    loss_score: row.get(4)?,
                    spawned_score: row.get(5)?,
                    duration_secs: row.get(6)?,
                    model_values,
                    deployed,
                },
                row.get::<_, Option<i64>>(9)?.map(Timestamp::from_millis),
                &deployments,
            );
        }
        Ok(())
    }

    /// 逐场读取参战玩家已完整定价的型号总价值，跳过缺价场次。
    pub fn visit_ranked_values(
        &self,
        ids: &[PlayerId],
        mut visit: impl FnMut(PlayerId, BTreeMap<i64, i64>, Option<String>),
    ) -> Result<()> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT i.player_id, i.model_values, m.game_version FROM report_player_units i
             JOIN classified_reports c USING(match_id)
             LEFT JOIN matches m ON m.id=i.match_id
             LEFT JOIN match_players mp ON mp.match_id=i.match_id AND mp.player_id=i.player_id
             WHERE i.player_id IN (SELECT value FROM json_each(?1)) AND c.mode='ranked'
               AND COALESCE(mp.team, CASE i.team_id WHEN 0 THEN 'alpha' WHEN 1 THEN 'bravo' END)
                   IN ('alpha','bravo') AND i.model_values IS NOT NULL",
        )?;
        let ids: Vec<_> = ids.iter().map(|id| id_to_db(id.get())).collect();
        let mut rows = stmt.query([serde_json::json!(ids).to_string()])?;
        while let Some(row) = rows.next()? {
            let deployment = serde_json::from_str(&row.get::<_, String>(1)?)
                .map_err(|e| crate::StoreError::Corrupt(e.to_string()))?;
            visit(PlayerId(id_from_db(row.get(0)?)), deployment, row.get(2)?);
        }
        Ok(())
    }

    pub fn record_fight_query(&mut self, id: PlayerId, at: Timestamp) -> Result<()> {
        let tx = self.conn.transaction()?;
        // 已有查询记录沿用原状态。首次查询若断网或中断，保留资料页的提示。
        tx.execute(
            "INSERT OR IGNORE INTO settings(key, value)
             SELECT ?1, 'true' WHERE NOT EXISTS (SELECT 1 FROM player_fight_queries WHERE player_id = ?2)",
            params![first_fight_query_key(id), id_to_db(id.get())],
        )?;
        tx.execute(
            "INSERT INTO player_fight_queries(player_id, queried_at) VALUES (?1, ?2)
             ON CONFLICT(player_id) DO UPDATE SET queried_at = MAX(queried_at, excluded.queried_at)",
            params![id_to_db(id.get()), at.as_millis()],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn first_fight_query_pending(&self, id: PlayerId) -> Result<bool> {
        Ok(self
            .setting::<bool>(&first_fight_query_key(id))?
            .unwrap_or(false))
    }

    pub fn confirm_fight_query(&mut self, id: PlayerId) -> Result<()> {
        self.remove_setting(&first_fight_query_key(id)).map(|_| ())
    }

    pub fn last_fight_query(&self, id: PlayerId) -> Result<Option<Timestamp>> {
        let at = self
            .conn
            .query_row(
                "SELECT queried_at FROM player_fight_queries WHERE player_id = ?1",
                [id_to_db(id.get())],
                |row| row.get(0),
            )
            .optional()?;
        Ok(at.map(Timestamp::from_millis))
    }

    pub fn player_fights(
        &self,
        id: PlayerId,
        self_id: Option<PlayerId>,
    ) -> Result<Vec<StoredPlayerFight>> {
        let mut stmt = self.conn.prepare_cached(concat!(
            "SELECT i.match_id, CASE WHEN c.mode = 'ranked' THEN i.unit_ids ELSE '[]' END, r.start_time, r.duration_secs, r.map_id, m.map,
                    COALESCE(mp.team, CASE i.team_id WHEN 0 THEN 'alpha' WHEN 1 THEN 'bravo'
                           WHEN 100 THEN 'spectators' END), r.winner, i.rating_delta, m.id IS NOT NULL,
                    COALESCE(m.self_id, ?2) <> i.player_id AND
                        (own.player_id IS NOT NULL OR own_log.player_id IS NOT NULL), CASE WHEN c.mode = 'ranked' THEN i.deployment ELSE '[]' END,
                    COALESCE(m.self_team, own_log.team, CASE own.team_id WHEN 0 THEN 'alpha' WHEN 1 THEN 'bravo' END),
                    i.kills, i.losses, i.objectives, i.supplied_allies,
                    (SELECT json_group_array(json_object('id', s.player_id,
                             'name', COALESCE(s.report_name, log.log_name, profile.name, profile.last_log_name),
                             'team', COALESCE(log.team, CASE s.team_id WHEN 0 THEN 'alpha'
                                      WHEN 1 THEN 'bravo' WHEN 100 THEN 'spectators' END)))
                     FROM report_player_units s
                     LEFT JOIN match_players log ON log.match_id=s.match_id AND log.player_id=s.player_id
                     LEFT JOIN players profile ON profile.id=s.player_id WHERE s.match_id=i.match_id), i.spawned_score, c.mode, ",
             include_str!("reports/is-draw.sql"),
             ", i.model_values, i.destruction_score, i.loss_score, m.game_version FROM report_player_units i JOIN match_reports r USING(match_id)
             JOIN classified_reports c USING(match_id)
             LEFT JOIN matches m ON m.id=i.match_id
             LEFT JOIN match_players mp ON mp.match_id=i.match_id AND mp.player_id=i.player_id
             LEFT JOIN report_player_units own ON own.match_id=i.match_id AND own.player_id=COALESCE(m.self_id, ?2)
             LEFT JOIN match_players own_log ON own_log.match_id=i.match_id AND own_log.player_id=COALESCE(m.self_id, ?2)
             WHERE i.player_id=?1 ORDER BY i.start_time DESC, i.match_id DESC",
        ))?;
        let mut rows = stmt.query(params![
            id_to_db(id.get()),
            self_id.map(|p| id_to_db(p.get()))
        ])?;
        let mut fights = Vec::new();
        while let Some(row) = rows.next()? {
            let team = row
                .get::<_, Option<String>>(6)?
                .as_deref()
                .map(team_from_db)
                .transpose()?;
            let winner = row
                .get::<_, Option<String>>(7)?
                .as_deref()
                .map(team_from_db)
                .transpose()?;
            let won = team
                .filter(|t| t.is_playing())
                .zip(winner)
                .map(|(a, b)| a == b);
            let played_together = row.get::<_, Option<bool>>(10)?.unwrap_or(false);
            let own_team = row
                .get::<_, Option<String>>(12)?
                .as_deref()
                .map(team_from_db)
                .transpose()?;
            let relation = played_together.then(|| match (team, own_team) {
                (Some(a), Some(b)) if a.is_playing() && b.is_playing() => {
                    if a == b {
                        crate::Relation::Teammate
                    } else {
                        crate::Relation::Opponent
                    }
                }
                _ => crate::Relation::Other,
            });
            fights.push(StoredPlayerFight {
                mode: row.get(19)?,
                is_draw: row.get(20)?,
                winner,
                roster: serde_json::from_str(&row.get::<_, String>(17)?)
                    .map_err(|e| crate::StoreError::Corrupt(e.to_string()))?,
                performance: FightPerformance {
                    kills: row.get(13)?,
                    destruction_score: row.get(22)?,
                    loss_score: row.get(23)?,
                    losses: row.get(14)?,
                    objectives: row.get(15)?,
                    supplied_allies: row.get(16)?,
                    spawned_score: row.get(18)?,
                },
                model_values: row
                    .get::<_, Option<String>>(21)?
                    .map(|raw| serde_json::from_str(&raw))
                    .transpose()
                    .map_err(|e| crate::StoreError::Corrupt(e.to_string()))?,
                deployment: serde_json::from_str(&row.get::<_, String>(11)?)
                    .map_err(|e| crate::StoreError::Corrupt(e.to_string()))?,
                id: MatchId(id_from_db(row.get(0)?)),
                game_version: row.get(24)?,
                has_local_log: row.get(9)?,
                played_together,
                relation,
                units: indexed_units(row)?,
                start: row.get::<_, Option<i64>>(2)?.map(Timestamp::from_millis),
                duration_secs: row.get(3)?,
                map_id: row.get(4)?,
                log_map: row.get(5)?,
                team,
                won,
                rating_delta: row.get(8)?,
            });
        }
        Ok(fights)
    }

    /// 玩家最近已有的完整战报，不依赖同场日志是否存在。
    pub fn recent_player_reports(
        &self,
        id: bax_core::PlayerId,
        limit: u32,
    ) -> Result<Vec<(MatchId, String)>> {
        let mut stmt = self.conn.prepare(
            "SELECT i.match_id, r.raw FROM report_player_units i JOIN match_reports r USING(match_id)
             WHERE i.player_id = ?1 ORDER BY i.start_time DESC, i.match_id DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![id_to_db(id.get()), limit], |r| {
            Ok((MatchId(id_from_db(r.get(0)?)), r.get(1)?))
        })?;
        rows.map(|r| r.map_err(Into::into)).collect()
    }

    /// Lightweight keys for the air predictor. Fetch a raw report only when its stamp changes.
    pub fn air_history_keys(
        &self,
        player: Option<PlayerId>,
        since: i64,
        before: i64,
        exclude: MatchId,
        limit: u32,
    ) -> Result<Vec<(MatchId, i64)>> {
        // Keep the personal path on report_units_by_player; an optional OR here scans the
        // entire archive once per opponent, including unrelated large report pages.
        let sql = if player.is_some() {
            "SELECT i.match_id,r.fetched_at FROM report_player_units i
             JOIN match_reports r USING(match_id) JOIN report_modes m USING(match_id)
             WHERE i.player_id=?4 AND i.start_time>=?1 AND i.start_time<?2 AND i.match_id<>?3
             AND m.raw_mode='ranked' AND r.fetched_at<?2
             ORDER BY i.start_time DESC,i.match_id DESC LIMIT ?5"
        } else {
            "SELECT r.match_id,r.fetched_at FROM match_reports r JOIN report_modes m USING(match_id)
             WHERE m.raw_mode='ranked' AND r.start_time>=?1 AND r.start_time<?2 AND r.fetched_at<?2 AND r.match_id<>?3
             ORDER BY r.start_time DESC,r.match_id DESC LIMIT ?5"
        };
        let mut stmt = self.conn.prepare_cached(sql)?;
        let rows = stmt.query_map(
            params![
                since,
                before,
                id_to_db(exclude.get()),
                player.map(|p| id_to_db(p.get())),
                limit
            ],
            |r| Ok((MatchId(id_from_db(r.get(0)?)), r.get(1)?)),
        )?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(Into::into)
    }

    pub fn match_ratings(&self, id: PlayerId) -> Result<Vec<MatchRating>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT i.match_id, i.start_time, i.rating_before, i.rating_after
             FROM report_player_units i JOIN classified_reports c USING(match_id)
             WHERE i.player_id = ?1 AND c.mode = 'ranked' AND i.team_id IN (0,1)
             ORDER BY i.start_time, i.match_id",
        )?;
        let rows = stmt.query_map([id_to_db(id.get())], |row| {
            Ok(MatchRating {
                match_id: MatchId(id_from_db(row.get(0)?)),
                at: row.get::<_, Option<i64>>(1)?.map(Timestamp::from_millis),
                before: row.get(2)?,
                after: row.get(3)?,
            })
        })?;
        rows.collect::<rusqlite::Result<_>>().map_err(Into::into)
    }

    pub fn rated_player_report_ids(&self, id: PlayerId) -> Result<Vec<MatchId>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT i.match_id FROM report_player_units i JOIN classified_reports c USING(match_id)
             WHERE i.player_id = ?1 AND c.mode = 'ranked' AND abs(i.rating_delta) >= 0.01
             ORDER BY i.start_time DESC, i.match_id DESC",
        )?;
        let rows = stmt.query_map([id_to_db(id.get())], |row| {
            Ok(MatchId(id_from_db(row.get(0)?)))
        })?;
        rows.map(|row| row.map_err(Into::into)).collect()
    }

    /// 最近各场的原出兵单位类型，包含没有可识别单位的场次。
    pub fn recent_player_units(&self, id: PlayerId, limit: u32) -> Result<Vec<RecentPlayerUnits>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT i.match_id, i.unit_ids, m.game_version FROM report_player_units i JOIN classified_reports c USING(match_id)
             LEFT JOIN matches m ON m.id=i.match_id
             WHERE i.player_id = ?1 AND c.mode = 'ranked' ORDER BY i.start_time DESC, i.match_id DESC LIMIT ?2",
        )?;
        let mut rows = stmt.query(params![id_to_db(id.get()), limit])?;
        let mut reports = Vec::new();
        while let Some(row) = rows.next()? {
            reports.push(RecentPlayerUnits {
                match_id: MatchId(id_from_db(row.get(0)?)),
                units: indexed_units(row)?,
                game_version: row.get(2)?,
            });
        }
        Ok(reports)
    }

    pub fn report_mode(&self, id: MatchId) -> Result<Option<MatchMode>> {
        Ok(self
            .conn
            .query_row(
                "SELECT mode FROM classified_reports WHERE match_id=?1",
                [id_to_db(id.get())],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn indexed_report(&self, id: MatchId) -> Result<Option<IndexedReport>> {
        let tx = self.conn.unchecked_transaction()?;
        let Some(report) = self.report(id)? else {
            return Ok(None);
        };
        let mode = self.report_mode(id)?.unwrap_or(MatchMode::Unknown);
        let mut stmt = self.conn.prepare_cached(
            "SELECT player_id, unit_ids, team_id FROM report_player_units WHERE match_id = ?1",
        )?;
        let mut rows = stmt.query([id_to_db(id.get())])?;
        let mut players = BTreeMap::new();
        let mut teams = BTreeMap::new();
        while let Some(row) = rows.next()? {
            let id = PlayerId(id_from_db(row.get(0)?));
            players.insert(id, indexed_units(row)?);
            if let Some(team) = row.get::<_, Option<i64>>(2)?.and_then(Team::from_api_id) {
                teams.insert(id, team);
            }
        }
        drop(rows);
        tx.commit()?;
        Ok(Some(IndexedReport {
            report,
            mode,
            units: players,
            teams,
        }))
    }
    pub fn report_cancelled(&self, id: MatchId) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM cancelled_matches WHERE id = ?1)",
            [id_to_db(id.get())],
            |row| row.get(0),
        )?)
    }

    /// 保存一份战报原文，并把这场比赛移出待获取队列。
    pub fn save_report(
        &mut self,
        id: MatchId,
        raw: &str,
        meta: ReportMeta,
        at: Timestamp,
    ) -> Result<()> {
        self.save_report_with_players(id, raw, meta, at).map(|_| ())
    }

    /// 返回本次写入影响的玩家，包括替换旧战报时移除的成员。
    pub fn save_report_with_players(
        &mut self,
        id: MatchId,
        raw: &str,
        meta: ReportMeta,
        at: Timestamp,
    ) -> Result<BTreeSet<PlayerId>> {
        let tx = self
            .conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        // 队列里记着等了多久、失败过几次，一并留下（验证 3 要用）
        let queued: Option<(i64, u32, i64)> = tx
            .query_row(
                "SELECT queued_at, attempts, updated_at FROM report_queue WHERE match_id = ?1",
                [id_to_db(id.get())],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .optional()?;
        let (queued_at, attempts, last_miss_at) = match queued {
            Some((queued_at, attempts, updated_at)) => (
                Some(queued_at),
                attempts,
                (attempts > 0).then_some(updated_at),
            ),
            None => (None, 0, None),
        };
        tx.execute(
            "INSERT INTO match_reports(match_id, raw, fetched_at, start_time, duration_secs, map_id,
                                       winner, queued_at, attempts, last_miss_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
             ON CONFLICT(match_id) DO UPDATE SET
                 raw = excluded.raw, fetched_at = excluded.fetched_at,
                 start_time = excluded.start_time, duration_secs = excluded.duration_secs,
                 map_id = excluded.map_id, winner = excluded.winner,
                 queued_at = COALESCE(excluded.queued_at, match_reports.queued_at),
                 attempts = CASE WHEN excluded.queued_at IS NULL THEN match_reports.attempts
                                 ELSE excluded.attempts END,
                 last_miss_at = CASE WHEN excluded.queued_at IS NULL THEN match_reports.last_miss_at
                                     ELSE excluded.last_miss_at END",
            params![
                id_to_db(id.get()),
                raw,
                at.as_millis(),
                meta.start_time.map(Timestamp::as_millis),
                meta.duration_secs,
                meta.map_id,
                meta.winner.map(team_to_db),
                queued_at,
                attempts,
                last_miss_at,
            ],
        )?;
        tx.prepare_cached(concat!(
            include_str!("reports/index-modes.sql"),
            " WHERE match_id = ?1"
        ))?
        .execute([id_to_db(id.get())])?;
        tx.execute(
            "DELETE FROM report_queue WHERE match_id = ?1",
            [id_to_db(id.get())],
        )?;
        let mut players = BTreeSet::new();
        {
            let mut remove = tx.prepare_cached(
                "DELETE FROM report_player_units WHERE match_id = ?1 RETURNING player_id",
            )?;
            let mut removed = remove.query([id_to_db(id.get())])?;
            while let Some(row) = removed.next()? {
                players.insert(PlayerId(id_from_db(row.get(0)?)));
            }
            let mut index = tx.prepare_cached(concat!(
                include_str!("reports/index-units.sql"),
                " RETURNING player_id"
            ))?;
            let mut added = index.query(params![
                id_to_db(id.get()),
                meta.start_time.map(Timestamp::as_millis),
                raw
            ])?;
            while let Some(row) = added.next()? {
                players.insert(PlayerId(id_from_db(row.get(0)?)));
            }
        }
        tx.prepare_cached(INDEX_COMBAT_SCORES)?
            .execute(params![id_to_db(id.get()), raw])?;
        crate::study::index_report(&tx, id_to_db(id.get()), raw)?;
        values::saved(&tx, id_to_db(id.get()), raw)?;
        tx.commit()?;
        Ok(players)
    }

    /// 一场比赛的战报原文。
    pub fn report(&self, id: MatchId) -> Result<Option<StoredRaw>> {
        Ok(self
            .conn
            .query_row(
                "SELECT raw, fetched_at FROM match_reports WHERE match_id = ?1",
                [id_to_db(id.get())],
                |row| {
                    Ok(StoredRaw {
                        raw: row.get(0)?,
                        fetched_at: Timestamp::from_millis(row.get(1)?),
                    })
                },
            )
            .optional()?)
    }

    pub fn report_deployments(
        &self,
        id: MatchId,
        version: Option<&str>,
    ) -> Result<ReportDeployments> {
        Ok(self
            .report(id)?
            .map_or_else(ReportDeployments::new, |report| {
                values::report_deployments(&report.raw, version)
            }))
    }

    /// 一份战报是什么时候取到的。
    pub fn report_timing(&self, id: MatchId) -> Result<Option<ReportTiming>> {
        Ok(self
            .conn
            .query_row(
                "SELECT fetched_at, queued_at, attempts, last_miss_at FROM match_reports
                 WHERE match_id = ?1",
                [id_to_db(id.get())],
                |row| {
                    Ok(ReportTiming {
                        fetched_at: Timestamp::from_millis(row.get(0)?),
                        queued_at: row.get::<_, Option<i64>>(1)?.map(Timestamp::from_millis),
                        attempts: row.get::<_, Option<u32>>(2)?.unwrap_or(0),
                        last_miss_at: row.get::<_, Option<i64>>(3)?.map(Timestamp::from_millis),
                    })
                },
            )
            .optional()?)
    }

    /// 归档的战报数。
    pub fn report_count(&self) -> Result<u32> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM match_reports", [], |row| row.get(0))?)
    }

    pub fn has_report(&self, id: MatchId) -> Result<bool> {
        Ok(self
            .conn
            .query_row(
                "SELECT 1 FROM match_reports WHERE match_id = ?1",
                [id_to_db(id.get())],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// 比赛结束后排队等战报。已经有战报或已经在队列里时不做任何事，返回假。
    pub fn queue_report(
        &mut self,
        id: MatchId,
        queued_at: Timestamp,
        next_at: Timestamp,
    ) -> Result<bool> {
        if self.has_report(id)? || self.report_cancelled(id)? {
            return Ok(false);
        }
        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO report_queue(match_id, queued_at, attempts, next_at, updated_at)
             VALUES (?1, ?2, 0, ?3, ?2)",
            params![
                id_to_db(id.get()),
                queued_at.as_millis(),
                next_at.as_millis()
            ],
        )?;
        Ok(inserted > 0)
    }

    /// 手动请求：立刻再试，重试间隔从现在重新算。已经有战报时返回假。
    pub fn request_report(&mut self, id: MatchId, now: Timestamp) -> Result<bool> {
        if self.has_report(id)? || self.report_cancelled(id)? {
            return Ok(false);
        }
        self.conn.execute(
            "INSERT INTO report_queue(match_id, queued_at, attempts, next_at, updated_at)
             VALUES (?1, ?2, 0, ?2, ?2)
             ON CONFLICT(match_id) DO UPDATE SET
                 queued_at = excluded.queued_at, attempts = 0,
                 next_at = excluded.next_at, updated_at = excluded.updated_at",
            params![id_to_db(id.get()), now.as_millis()],
        )?;
        Ok(true)
    }

    /// 到时间该试的比赛，最早的在前。
    pub fn due_reports(&self, now: Timestamp, limit: u32) -> Result<Vec<QueuedReport>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT q.match_id, q.queued_at, q.attempts, q.next_at, q.last_error,
                    m.ended_at - m.start_at
             FROM report_queue q LEFT JOIN matches m ON m.id = q.match_id
             WHERE q.next_at IS NOT NULL AND q.next_at <= ?1
               AND q.match_id NOT IN (SELECT id FROM cancelled_matches)
             ORDER BY q.next_at, q.match_id LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![now.as_millis(), limit], queued_from_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 队列里最早的下一次尝试。
    pub fn next_report_due(&self) -> Result<Option<Timestamp>> {
        Ok(self
            .conn
            .query_row(
                "SELECT MIN(next_at) FROM report_queue WHERE next_at IS NOT NULL
                 AND match_id NOT IN (SELECT id FROM cancelled_matches)",
                [],
                |row| row.get::<_, Option<i64>>(0),
            )?
            .map(Timestamp::from_millis))
    }

    /// 还在等的比赛数，不含已经放弃的。
    pub fn pending_reports(&self) -> Result<u32> {
        Ok(self.conn.query_row(
            "SELECT COUNT(*) FROM report_queue WHERE next_at IS NOT NULL
                 AND match_id NOT IN (SELECT id FROM cancelled_matches)",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn queued_report(&self, id: MatchId) -> Result<Option<QueuedReport>> {
        Ok(self
            .conn
            .query_row(
                "SELECT q.match_id, q.queued_at, q.attempts, q.next_at, q.last_error,
                        m.ended_at - m.start_at
                 FROM report_queue q LEFT JOIN matches m ON m.id = q.match_id
                 WHERE q.match_id = ?1",
                [id_to_db(id.get())],
                queued_from_row,
            )
            .optional()?)
    }

    /// 记下一次没有拿到战报。`next_at` 为 `None` 表示放弃。
    pub fn report_attempt_failed(
        &mut self,
        id: MatchId,
        attempts: u32,
        next_at: Option<Timestamp>,
        error: &str,
        now: Timestamp,
    ) -> Result<()> {
        self.conn.execute(
            "UPDATE report_queue SET attempts = ?2, next_at = ?3, last_error = ?4, updated_at = ?5
             WHERE match_id = ?1",
            params![
                id_to_db(id.get()),
                attempts,
                next_at.map(Timestamp::as_millis),
                error,
                now.as_millis()
            ],
        )?;
        Ok(())
    }

    /// 打起来了、已经结束、却既没有战报也不在队列里的比赛，结束得晚的在前：
    /// 比赛、结束时刻、从计时起点到结束的毫秒数。
    /// 用于启动时补上应用没开着时结束的比赛。
    pub fn unreported_matches(
        &self,
        ended_since: Timestamp,
        limit: u32,
    ) -> Result<Vec<(MatchId, Timestamp, i64)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT m.id, m.ended_at, m.ended_at - m.start_at FROM matches m
             WHERE m.ended_at IS NOT NULL AND m.ended_at >= ?1 AND m.start_at IS NOT NULL
               AND m.id NOT IN (SELECT id FROM cancelled_matches)
               AND NOT EXISTS (SELECT 1 FROM match_reports r WHERE r.match_id = m.id)
               AND NOT EXISTS (SELECT 1 FROM report_queue q WHERE q.match_id = m.id)
             ORDER BY m.ended_at DESC LIMIT ?2",
        )?;
        let rows = stmt.query_map(params![ended_since.as_millis(), limit], |row| {
            Ok((
                MatchId(id_from_db(row.get(0)?)),
                Timestamp::from_millis(row.get(1)?),
                row.get(2)?,
            ))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 参考数据的原文。
    pub fn reference(&self, key: &str) -> Result<Option<StoredRaw>> {
        Ok(self
            .conn
            .query_row(
                "SELECT raw, fetched_at FROM reference_data WHERE key = ?1",
                [key],
                |row| {
                    Ok(StoredRaw {
                        raw: row.get(0)?,
                        fetched_at: Timestamp::from_millis(row.get(1)?),
                    })
                },
            )
            .optional()?)
    }

    pub fn set_reference(&mut self, key: &str, raw: &str, at: Timestamp) -> Result<()> {
        self.conn.execute(
            "INSERT INTO reference_data(key, raw, fetched_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET raw = excluded.raw, fetched_at = excluded.fetched_at",
            params![key, raw, at.as_millis()],
        )?;
        Ok(())
    }

    /// 比赛记录，新的在前。
    pub fn match_history(&self, limit: u32, offset: u32) -> Result<Vec<HistoryRow>> {
        self.search_match_history(limit, offset, "", None)
    }

    pub fn search_match_history(
        &self,
        limit: u32,
        offset: u32,
        query: &str,
        player: Option<PlayerId>,
    ) -> Result<Vec<HistoryRow>> {
        let query = query.trim();
        let exact_id = query.parse::<u64>().ok().map(id_to_db);
        let pattern = crate::archive::like_pattern(query);
        let mut stmt = self.conn.prepare_cached(concat!(
            "SELECT m.id, m.discovered_at, m.map, m.phase, m.self_team, m.start_at, m.ended_at,
                    (SELECT COUNT(*) FROM match_players mp WHERE mp.match_id = m.id),
                    r.fetched_at, r.duration_secs, r.winner,
                    q.attempts, q.next_at, q.last_error,
                    m.id IN (SELECT id FROM cancelled_matches), ",
             include_str!("reports/is-draw.sql"),
             " FROM matches m
             LEFT JOIN match_reports r ON r.match_id = m.id
             LEFT JOIN report_queue q ON q.match_id = m.id
             WHERE (?3 IS NULL OR m.id IN (SELECT match_id FROM match_players WHERE player_id = ?3))
               AND (?4 = '' OR m.id = ?5 OR m.map LIKE ?6 ESCAPE '\\'
                    OR m.map IN (SELECT key FROM json_each(?7) WHERE value LIKE ?6 ESCAPE '\\')
                    OR EXISTS (SELECT 1 FROM match_players mp LEFT JOIN players p ON p.id = mp.player_id
                               WHERE mp.match_id = m.id AND (mp.player_id = ?5 OR mp.log_name LIKE ?6 ESCAPE '\\'
                                    OR p.name LIKE ?6 ESCAPE '\\')))
             ORDER BY m.discovered_at DESC, m.id DESC
             LIMIT ?1 OFFSET ?2",
        ))?;
        let rows = stmt.query_map(
            params![
                limit,
                offset,
                player.map(|id| id_to_db(id.get())),
                query,
                exact_id,
                pattern,
                MAP_NAMES_EN
            ],
            |row| {
                Ok(RawHistory {
                    id: row.get(0)?,
                    at: row.get(1)?,
                    map: row.get(2)?,
                    phase: row.get(3)?,
                    self_team: row.get(4)?,
                    start_at: row.get(5)?,
                    ended_at: row.get(6)?,
                    players: row.get(7)?,
                    fetched_at: row.get(8)?,
                    report_secs: row.get(9)?,
                    winner: row.get(10)?,
                    attempts: row.get(11)?,
                    next_at: row.get(12)?,
                    last_error: row.get(13)?,
                    cancelled: row.get(14)?,
                    is_draw: row.get(15)?,
                })
            },
        )?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?.decode()?);
        }
        Ok(out)
    }
}

fn queued_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<QueuedReport> {
    Ok(QueuedReport {
        match_id: MatchId(id_from_db(row.get(0)?)),
        queued_at: Timestamp::from_millis(row.get(1)?),
        attempts: row.get(2)?,
        next_at: row.get::<_, Option<i64>>(3)?.map(Timestamp::from_millis),
        last_error: row.get(4)?,
        battle_ms: row.get(5)?,
    })
}

struct RawHistory {
    cancelled: bool,
    is_draw: bool,
    id: i64,
    at: i64,
    map: Option<String>,
    phase: String,
    self_team: Option<String>,
    start_at: Option<i64>,
    ended_at: Option<i64>,
    players: u32,
    fetched_at: Option<i64>,
    report_secs: Option<i64>,
    winner: Option<String>,
    attempts: Option<u32>,
    next_at: Option<i64>,
    last_error: Option<String>,
}

impl RawHistory {
    fn decode(self) -> Result<HistoryRow> {
        let self_team = self.self_team.as_deref().map(team_from_db).transpose()?;
        let winner = self.winner.as_deref().map(team_from_db).transpose()?;
        let won = match (self_team, winner) {
            (Some(me), Some(w)) if me.is_playing() => Some(me == w),
            _ => None,
        };
        let report = if self.cancelled {
            ReportState::Cancelled
        } else {
            match (self.fetched_at, self.attempts) {
                (Some(at), _) => ReportState::Ready {
                    fetched_at: Timestamp::from_millis(at),
                },
                (None, Some(attempts)) => match self.next_at {
                    Some(next) => ReportState::Pending {
                        attempts,
                        next_at: Timestamp::from_millis(next),
                    },
                    None => ReportState::GaveUp {
                        attempts,
                        last_error: self.last_error,
                    },
                },
                (None, None) => ReportState::None,
            }
        };
        let duration_ms =
            self.report_secs
                .map(|s| s * 1000)
                .or(match (self.start_at, self.ended_at) {
                    (Some(start), Some(end)) if end >= start => Some(end - start),
                    _ => None,
                });
        Ok(HistoryRow {
            match_id: MatchId(id_from_db(self.id)),
            at: Timestamp::from_millis(self.at),
            map: self.map,
            phase: phase_from_db(&self.phase)?,
            self_team,
            won,
            is_draw: self.is_draw,
            players: self.players,
            duration_ms,
            report,
        })
    }
}

#[cfg(test)]
mod tests;
