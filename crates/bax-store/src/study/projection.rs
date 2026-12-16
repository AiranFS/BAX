use super::{MatchJournal, decode};
use crate::{
    FightPerformance, MatchMode, ReportState, Result, Store,
    store::{id_from_db, id_to_db, phase_from_db, team_from_db},
};
use bax_core::{MatchId, Phase, PlayerId, Team, Timestamp};
use rusqlite::{Row, params};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug)]
pub struct StudyCursor {
    seq: i64,
    account: Option<PlayerId>,
    personal_only: bool,
}

#[derive(Debug)]
pub struct StudySnapshot {
    /// 当前明确记录的账号在首位，其余按最近一次日志时间排列。
    pub accounts: Vec<(PlayerId, Option<String>)>,
    pub account: Option<PlayerId>,
    pub games: Vec<StudyGame>,
    pub cursor: Option<StudyCursor>,
    /// 完整快照为 None；增量先移除这些旧记录，再并入 games（可能已不再可见）。
    pub changed: Option<BTreeSet<MatchId>>,
}

#[derive(Debug)]
pub struct StudyGame {
    pub id: MatchId,
    pub at: Option<Timestamp>,
    pub has_log: bool,
    pub has_logged_self: bool,
    pub phase: Phase,
    pub log_map: Option<String>,
    pub map_id: Option<i64>,
    pub duration_ms: Option<i64>,
    pub mode: MatchMode,
    pub version: Option<String>,
    pub self_id: Option<PlayerId>,
    pub self_team: Option<Team>,
    pub winner: Option<Team>,
    pub is_draw: bool,
    pub report: ReportState,
    pub unit_ids: Option<String>,
    pub model_values: Option<String>,
    pub rating_before: Option<f64>,
    pub rating_after: Option<f64>,
    pub rating_delta: Option<f64>,
    pub performance: Option<FightPerformance>,
    pub journal: MatchJournal,
    pub members: Vec<StudyMember>,
}

#[derive(Debug)]
pub struct StudyMember {
    pub id: PlayerId,
    pub team: Option<Team>,
    pub name: Option<String>,
    pub aliases: Vec<String>,
    pub performance: Option<FightPerformance>,
}

fn player_id(id: i64) -> PlayerId {
    PlayerId(id_from_db(id))
}
fn logged_team(row: &Row<'_>, index: usize) -> Result<Option<Team>> {
    row.get::<_, Option<String>>(index)?
        .as_deref()
        .map(team_from_db)
        .transpose()
}

fn side(row: &Row<'_>, log: usize, report: usize) -> Result<Option<Team>> {
    let from_log = logged_team(row, log)?;
    let team = row
        .get::<_, Option<i64>>(report)?
        .and_then(Team::from_api_id);
    Ok(merged_team(from_log, team))
}

/// 两处任一确认观战都优先排除；普通队伍战报优先，缺失才用日志。
pub fn merged_team(log: Option<Team>, report: Option<Team>) -> Option<Team> {
    if log == Some(Team::Spectators) {
        log
    } else {
        report.or(log)
    }
}

// select-games 与 select-members 的七列表现数据顺序一致。
fn read_performance(
    row: &Row<'_>,
    base: usize,
    team: Option<Team>,
) -> Result<Option<FightPerformance>> {
    Ok(match row.get(base)? {
        Some(kills) if team.is_some_and(Team::is_playing) => Some(FightPerformance {
            kills,
            losses: row.get(base + 1)?,
            objectives: row.get(base + 2)?,
            supplied_allies: row.get(base + 3)?,
            destruction_score: row.get(base + 4)?,
            loss_score: row.get(base + 5)?,
            spawned_score: row.get(base + 6)?,
        }),
        _ => None,
    })
}

fn game(row: &Row<'_>) -> Result<StudyGame> {
    // 分次写入可能只更新名单或摘要之一，两份日志证据都要参与观战判断。
    let self_team = merged_team(logged_team(row, 31)?, side(row, 10, 11)?);
    let report = if let Some(at) = row.get::<_, Option<i64>>(12)? {
        ReportState::Ready {
            fetched_at: Timestamp::from_millis(at),
        }
    } else if row.get::<_, bool>(13)? {
        ReportState::Cancelled
    } else if let Some(attempts) = row.get(14)? {
        match row.get(15)? {
            Some(t) => ReportState::Pending {
                attempts,
                next_at: Timestamp::from_millis(t),
            },
            None => ReportState::GaveUp {
                attempts,
                last_error: row.get(16)?,
            },
        }
    } else {
        ReportState::None
    };
    let performance = read_performance(row, 23, self_team)?;
    Ok(StudyGame {
        id: MatchId(id_from_db(row.get(0)?)),
        at: row.get::<_, Option<i64>>(1)?.map(Timestamp::from_millis),
        has_log: row.get(2)?,
        has_logged_self: row.get(33)?,
        phase: phase_from_db(&row.get::<_, String>(3)?)?,
        log_map: row.get(4)?,
        map_id: row.get(5)?,
        duration_ms: row.get(6)?,
        mode: row.get(7)?,
        version: row.get(8)?,
        self_id: row.get::<_, Option<i64>>(9)?.map(player_id),
        self_team,
        winner: row
            .get::<_, Option<String>>(17)?
            .as_deref()
            .map(team_from_db)
            .transpose()?,
        is_draw: row.get(18)?,
        unit_ids: row.get(19)?,
        model_values: row.get(32)?,
        rating_before: row.get(20)?,
        rating_after: row.get(21)?,
        rating_delta: row.get(22)?,
        performance,
        report,
        journal: row
            .get::<_, Option<String>>(30)?
            .as_deref()
            .map(decode)
            .transpose()?
            .unwrap_or_default(),
        members: Vec::new(),
    })
}

impl Store {
    /// 只在同一连接上比较：data_version 捕获其他连接的提交，total_changes 捕获本连接的修改。
    pub fn study_revision(&self) -> Result<(i64, u64)> {
        Ok((
            self.conn
                .query_row("PRAGMA data_version", [], |row| row.get(0))?,
            self.conn.total_changes(),
        ))
    }

    fn study_accounts(&self) -> Result<Vec<(PlayerId, Option<String>)>> {
        let active = self
            .setting::<PlayerId>("self.playerId")?
            .map(|id| id_to_db(id.get()));
        let mut stmt = self.conn.prepare_cached(
            "WITH known AS (SELECT self_id AS id,MAX(discovered_at) AS at FROM matches WHERE self_id>0 GROUP BY self_id
             UNION ALL SELECT ?1,NULL WHERE ?1>0)
             SELECT k.id,COALESCE(NULLIF(p.name,''),p.last_log_name,
                (SELECT report_name FROM report_player_units i WHERE i.player_id=k.id AND report_name IS NOT NULL
                 ORDER BY start_time DESC,match_id DESC LIMIT 1))
             FROM known k LEFT JOIN players p ON p.id=k.id GROUP BY k.id
             ORDER BY k.id IS ?1 DESC,MAX(k.at) DESC,k.id")?;
        Ok(stmt
            .query_map([active], |r| Ok((player_id(r.get(0)?), r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// 账号列表、日志、名单、战报及备注来自同一读事务；只接受有明确本机证据的账号。
    pub fn study_snapshot(
        &self,
        requested: Option<PlayerId>,
        personal: bool,
    ) -> Result<StudySnapshot> {
        self.read_study(requested, personal || requested.is_some(), None)
    }

    /// 默认账号一次获取全部历史，供个人与历史共享。其他账号仍只读本人参赛对局。
    pub fn study_refresh(
        &self,
        requested: Option<PlayerId>,
        previous: Option<StudyCursor>,
    ) -> Result<StudySnapshot> {
        self.read_study(requested, false, previous)
    }

    fn read_study(
        &self,
        requested: Option<PlayerId>,
        personal_only: bool,
        previous: Option<StudyCursor>,
    ) -> Result<StudySnapshot> {
        let _tx = self.conn.unchecked_transaction()?;
        let accounts = self.study_accounts()?;
        let default = accounts.first().map(|a| a.0);
        let account = requested.or(default);
        let personal = personal_only || account != default;
        let mut snapshot = StudySnapshot {
            account,
            accounts,
            games: Vec::new(),
            cursor: None,
            changed: None,
        };
        if personal && !snapshot.accounts.iter().any(|a| Some(a.0) == account) {
            return Ok(snapshot);
        }
        let (first, seq): (i64, i64) = self.conn.query_row(
            "SELECT COALESCE(MIN(seq),1), COALESCE(MAX(seq),0) FROM study_changes",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        snapshot.cursor = Some(StudyCursor {
            seq,
            account,
            personal_only: personal,
        });
        let mut since = None;
        if let Some(old) = previous
            && old.account == account
            && old.personal_only == personal
            && (first - 1..=seq).contains(&old.seq)
        {
            let mut changes = self
                .conn
                .prepare_cached("SELECT DISTINCT match_id FROM study_changes WHERE seq>?1")?;
            snapshot.changed = changes
                .query_map([old.seq], |row| {
                    Ok(row
                        .get::<_, Option<i64>>(0)?
                        .map(|id| MatchId(id_from_db(id))))
                })?
                .collect::<rusqlite::Result<Option<_>>>()?;
            if let Some(changed) = &snapshot.changed {
                if changed.is_empty() {
                    return Ok(snapshot);
                }
                since = Some(old.seq);
            }
        }
        let mut select = self.conn.prepare_cached(include_str!("select-games.sql"))?;
        let mut roster = self
            .conn
            .prepare_cached(include_str!("select-members.sql"))?;
        let mut rows = select.query(params![
            account.map(|id| id_to_db(id.get())),
            personal,
            since
        ])?;
        while let Some(row) = rows.next()? {
            let mut game = game(row)?;
            if (personal || !game.has_log)
                && (game.self_id != account || !game.self_team.is_some_and(Team::is_playing))
            {
                continue;
            }
            let mut members = roster.query([id_to_db(game.id.get())])?;
            while let Some(member) = members.next()? {
                let mut names = [
                    member.get::<_, Option<String>>(3)?,
                    member.get(4)?,
                    member.get(5)?,
                ]
                .into_iter()
                .flatten();
                let name = names.next();
                let aliases = names.filter(|n| Some(n) != name.as_ref()).collect();
                let id = player_id(member.get(0)?);
                let team = if Some(id) == game.self_id {
                    game.self_team
                } else {
                    side(member, 1, 2)?
                };
                game.members.push(StudyMember {
                    id,
                    team,
                    performance: read_performance(member, 6, team)?,
                    name,
                    aliases,
                });
            }
            snapshot.games.push(game);
        }
        Ok(snapshot)
    }
}
