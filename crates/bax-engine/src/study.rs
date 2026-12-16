//! 只缓存最近一个账号；个人与全部历史共享不可变记录，按提交的比赛 ID 刷新。
//! 仍在执行的查询保留自己的快照；本地录像始终按需核实，状态不进缓存。
mod aggregate;
mod model;
mod query;
mod queue;
#[cfg(test)]
mod tests;

use crate::TeamFaction;
use bax_core::{
    MatchId, PlayerId, Timestamp,
    unit_catalog::{self, UnitCountry},
};
use bax_store::{
    MatchMode, Relation, ReportState, Store,
    study::{QueueMode, StudyCursor, StudyGame, StudyMember},
};
use chrono::{Local, TimeZone};
pub use model::*;
use std::{collections::BTreeSet, sync::Arc};

#[derive(Debug)]
struct Record {
    row: StudyRow,
    members: Vec<StudyMember>,
    class_values: Vec<(bax_core::report::UnitClass, i64)>,
    day: Option<String>,
    log_map: Option<String>,
}

fn local_day(at: Timestamp) -> Option<String> {
    Local
        .timestamp_millis_opt(at.as_millis())
        .single()
        .map(|t| t.date_naive().to_string())
}

fn faction(units: &BTreeSet<i64>, version: Option<&str>) -> Option<TeamFaction> {
    let mut result = None;
    for country in units
        .iter()
        .filter_map(|&u| unit_catalog::country(version, u))
    {
        let side = match country {
            UnitCountry::Ru => TeamFaction::Ru,
            UnitCountry::Us => TeamFaction::Us,
        };
        if result.is_some_and(|f| f != side) {
            return Some(TeamFaction::Mixed);
        }
        result = Some(side);
    }
    result
}

impl Record {
    fn from_game(g: StudyGame) -> bax_store::Result<Self> {
        let playing = g.self_team.filter(|team| team.is_playing());
        let won = playing.zip(g.winner).map(|(team, winner)| team == winner);
        let outcome = match won {
            Some(true) => StudyOutcome::Win,
            Some(false) => StudyOutcome::Loss,
            None if matches!(g.report, ReportState::Cancelled) => StudyOutcome::Cancelled,
            None if playing.is_some() && g.is_draw => StudyOutcome::Draw,
            None => StudyOutcome::Unknown,
        };
        let ranked = g.mode == MatchMode::Ranked && playing.is_some();
        let version = g.version.as_deref();
        let units = if playing.is_some() {
            g.unit_ids
                .as_deref()
                .map(serde_json::from_str::<BTreeSet<i64>>)
                .transpose()
                .map_err(|e| bax_store::StoreError::Corrupt(e.to_string()))?
                .unwrap_or_default()
        } else {
            BTreeSet::new()
        };
        let specs = if units.is_empty() {
            vec![]
        } else {
            crate::specs::infer(&units, version).unwrap_or_default()
        };
        let faction = faction(&units, version);
        let class_values = g
            .model_values
            .as_deref()
            .filter(|_| ranked)
            .and_then(|raw| serde_json::from_str(raw).ok())
            .and_then(|models| {
                crate::unit_preferences::class_values(unit_catalog::kinds(version), &models)
            })
            .unwrap_or_default()
            .into_iter()
            .collect();
        Ok(Self {
            day: g.at.and_then(local_day),
            log_map: g.log_map.clone(),
            row: StudyRow {
                match_id: g.id,
                at: g.at,
                map: crate::postmatch::map_name(g.map_id, g.log_map),
                phase: g.phase,
                self_team: g.self_team,
                won,
                players: g.members.len() as u32,
                duration_ms: g.duration_ms,
                report: g.report,
                is_draw: g.is_draw,
                self_id: g.self_id,
                has_local_log: g.has_log,
                mode: g.mode,
                outcome,
                version: g.version,
                specs,
                faction,
                rating_before: g.rating_before.filter(|v| ranked && v.is_finite()),
                rating_after: g.rating_after.filter(|v| ranked && v.is_finite()),
                rating_delta: g.rating_delta.filter(|v| ranked && v.is_finite()),
                performance: g.performance,
                detected_queue: QueueMode::Unknown,
                journal: g.journal,
            },
            members: g.members,
            class_values,
        })
    }
    fn relation(&self, member: &StudyMember) -> Relation {
        match (self.row.self_team, member.team) {
            (Some(a), Some(b))
                if a.is_playing() && b.is_playing() && self.row.self_id != Some(member.id) =>
            {
                if a == b {
                    Relation::Teammate
                } else {
                    Relation::Opponent
                }
            }
            _ => Relation::Other,
        }
    }
}

#[derive(Debug)]
pub(crate) struct StudyIndex {
    personal: bool,
    account: Option<PlayerId>,
    facets: StudyFacets,
    records: Vec<Arc<Record>>,
}

impl StudyIndex {
    fn new(
        personal: bool,
        account: Option<PlayerId>,
        accounts: Vec<StudyAccount>,
        records: Vec<Arc<Record>>,
    ) -> Self {
        let rows = records.iter().map(|game| &game.row);
        let facets = StudyFacets {
            accounts,
            maps: distinct(rows.clone().filter_map(|r| r.map.as_ref())),
            versions: distinct(rows.clone().filter_map(|r| r.version.as_ref())),
            tags: distinct(rows.clone().flat_map(|r| &r.journal.tags)),
            specs: distinct(rows.clone().map(|r| &r.specs).filter(|s| !s.is_empty())),
            factions: distinct(rows.filter_map(|r| r.faction.as_ref())),
        };
        Self {
            personal,
            account,
            facets,
            records,
        }
    }
}

#[derive(Debug)]
pub(crate) struct StudyReader {
    db: Store,
    cache: StudyCache,
}

impl StudyReader {
    pub(crate) fn open(path: &std::path::Path) -> bax_store::Result<Self> {
        Ok(Self {
            db: Store::open_read_only(path)?,
            cache: StudyCache::default(),
        })
    }
    pub(crate) fn set_log_dir(&mut self, dir: Option<std::path::PathBuf>) {
        if self.cache.queues.dir != dir {
            self.cache = StudyCache::default();
            self.cache.queues.dir = dir;
        }
    }
    pub(crate) fn load(&mut self, filter: &StudyFilter) -> bax_store::Result<Arc<StudyIndex>> {
        self.cache.load(&self.db, filter)
    }
}

#[derive(Debug)]
struct StudyViews {
    revision: (i64, u64),
    cursor: Option<StudyCursor>,
    history: Arc<StudyIndex>,
    personal: Arc<StudyIndex>,
}

impl StudyViews {
    fn get(&self, f: &StudyFilter) -> Arc<StudyIndex> {
        Arc::clone(if f.personal || f.account_id.is_some() {
            &self.personal
        } else {
            &self.history
        })
    }
}

#[derive(Default, Debug)]
struct StudyCache {
    views: Option<StudyViews>,
    queues: queue::QueueIndex,
}
impl StudyCache {
    fn load(&mut self, db: &Store, f: &StudyFilter) -> bax_store::Result<Arc<StudyIndex>> {
        let revision = db.study_revision()?;
        if let Some(old) = &self.views
            && old.revision == revision
            && old.history.account
                == f.account_id
                    .or_else(|| old.history.facets.accounts.first().map(|a| a.id))
        {
            return Ok(old.get(f));
        }
        let snapshot =
            db.study_refresh(f.account_id, self.views.as_ref().and_then(|c| c.cursor))?;
        let accounts: Vec<_> = snapshot
            .accounts
            .into_iter()
            .map(|(id, name)| StudyAccount { id, name })
            .collect();
        let mut records = Vec::new();
        if let (Some(old), Some(changed)) = (&mut self.views, &snapshot.changed) {
            if changed.is_empty() && old.history.facets.accounts == accounts {
                old.revision = revision;
                return Ok(old.get(f));
            }
            records.extend(
                old.history
                    .records
                    .iter()
                    .filter(|game| !changed.contains(&game.row.match_id))
                    .cloned(),
            );
        }
        // 每次刷新最多读取 64 MiB，优先最近的比赛，已索引文件复用。
        self.queues.budget = 64 * 1024 * 1024;
        for game in snapshot.games {
            let detected = self.queues.detect(db, &game);
            let mut record = Record::from_game(game)?;
            record.row.detected_queue = detected;
            records.push(Arc::new(record));
        }
        if snapshot.changed.is_some() {
            // 与 SQLite 的 played DESC, id DESC 保持同序（未知时间最后）。
            records.sort_unstable_by_key(|game| {
                std::cmp::Reverse((game.row.at, game.row.match_id.get() as i64))
            });
        }
        let account = snapshot.account;
        let mine = records
            .iter()
            .filter(|game| {
                account.is_some()
                    && game.row.self_id == account
                    && game.row.self_team.is_some_and(bax_core::Team::is_playing)
            })
            .cloned()
            .collect();
        let views = StudyViews {
            revision,
            cursor: snapshot.cursor,
            history: Arc::new(StudyIndex::new(false, account, accounts.clone(), records)),
            personal: Arc::new(StudyIndex::new(true, account, accounts, mine)),
        };
        let index = views.get(f);
        self.views = Some(views);
        Ok(index)
    }
}

fn distinct<'a, T: Ord + Clone + 'a>(iter: impl Iterator<Item = &'a T>) -> Vec<T> {
    iter.collect::<BTreeSet<_>>().into_iter().cloned().collect()
}
