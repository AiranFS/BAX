//! 个人战绩与历史使用同一个不可变索引。切换账号或任一连接提交后重建。
//! 只保留最近一次范围；本地录像始终按需核实，状态不进缓存。
mod aggregate;
mod model;
mod query;
#[cfg(test)]
mod tests;

use crate::TeamFaction;
use bax_core::{
    MatchId, PlayerId, Timestamp,
    unit_catalog::{self, UnitCountry},
};
use bax_store::{
    MatchMode, Relation, ReportState, Store,
    study::{QueueMode, StudyGame, StudyMember},
};
use chrono::{Local, TimeZone};
pub use model::*;
use std::{collections::BTreeSet, sync::Arc};

#[derive(Debug)]
struct Record {
    row: StudyRow,
    members: Vec<StudyMember>,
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
                journal: g.journal,
            },
            members: g.members,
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
    revision: (i64, u64),
    personal: bool,
    account: Option<PlayerId>,
    facets: StudyFacets,
    records: Vec<Record>,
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
    pub(crate) fn load(&mut self, filter: &StudyFilter) -> bax_store::Result<Arc<StudyIndex>> {
        self.cache.load(&self.db, filter)
    }
}

#[derive(Default, Debug)]
struct StudyCache(Option<Arc<StudyIndex>>);
impl StudyCache {
    fn load(&mut self, db: &Store, f: &StudyFilter) -> bax_store::Result<Arc<StudyIndex>> {
        let revision = db.study_revision()?;
        let personal = f.personal || f.account_id.is_some();
        if let Some(index) = &self.0
            && index.revision == revision
            && index.personal == personal
            && index.account
                == f.account_id
                    .or_else(|| index.facets.accounts.first().map(|a| a.id))
        {
            return Ok(Arc::clone(index));
        }
        let snapshot = db.study_snapshot(f.account_id, personal)?;
        let records = snapshot
            .games
            .into_iter()
            .map(Record::from_game)
            .collect::<bax_store::Result<Vec<_>>>()?;
        let rows = records.iter().map(|game| &game.row);
        let facets = StudyFacets {
            accounts: snapshot
                .accounts
                .into_iter()
                .map(|(id, name)| StudyAccount { id, name })
                .collect(),
            maps: distinct(rows.clone().filter_map(|r| r.map.as_ref())),
            versions: distinct(rows.clone().filter_map(|r| r.version.as_ref())),
            tags: distinct(rows.clone().flat_map(|r| &r.journal.tags)),
            specs: distinct(rows.clone().map(|r| &r.specs).filter(|s| !s.is_empty())),
            factions: distinct(rows.filter_map(|r| r.faction.as_ref())),
        };
        let index = Arc::new(StudyIndex {
            revision,
            personal,
            account: snapshot.account,
            facets,
            records,
        });
        self.0 = Some(Arc::clone(&index));
        Ok(index)
    }
}

fn distinct<'a, T: Ord + Clone + 'a>(iter: impl Iterator<Item = &'a T>) -> Vec<T> {
    iter.collect::<BTreeSet<_>>().into_iter().cloned().collect()
}
