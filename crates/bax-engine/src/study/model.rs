use crate::TeamFaction;
use bax_core::{MatchId, Phase, PlayerId, Team, Timestamp};
use bax_store::{
    FightPerformance, MatchMode, Relation, ReportState,
    study::{MatchJournal, QueueMode},
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StudyOutcome {
    Win,
    Loss,
    Draw,
    Cancelled,
    Unknown,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum StudyReport {
    Ready,
    Missing,
    Pending,
    GaveUp,
    None,
    Cancelled,
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StudyFilter {
    pub personal: bool,
    pub account_id: Option<PlayerId>,
    pub from: Option<Timestamp>,
    pub to: Option<Timestamp>,
    pub day: Option<String>,
    pub query: Option<String>,
    // 直接打开历史中较早的比赛时补读单行，与原搜索词取交集。
    pub match_id: Option<MatchId>,
    pub mode: Option<MatchMode>,
    pub map: Option<String>,
    pub version: Option<String>,
    pub faction: Option<TeamFaction>,
    pub specs: Option<Vec<u32>>,
    pub spec: Option<u32>,
    pub player: Option<PlayerId>,
    pub relation: Option<Relation>,
    pub teammate_id: Option<PlayerId>,
    pub outcome: Option<StudyOutcome>,
    pub report: Option<StudyReport>,
    pub has_replay: Option<bool>,
    pub favorite: Option<bool>,
    pub tag: Option<String>,
    pub note: Option<String>,
    pub has_note: Option<bool>,
    pub queue: Option<QueueMode>,
}
impl StudyFilter {
    pub(crate) fn career(mut self) -> Self {
        self.personal = true;
        self.mode.get_or_insert(MatchMode::Ranked);
        self
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StudyAccount {
    pub id: PlayerId,
    pub name: Option<String>,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StudyFacets {
    pub accounts: Vec<StudyAccount>,
    pub maps: Vec<String>,
    pub versions: Vec<String>,
    pub specs: Vec<Vec<u32>>,
    pub tags: Vec<String>,
    pub factions: Vec<TeamFaction>,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StudyTotals {
    pub total: u32,
    pub wins: u32,
    pub losses: u32,
    pub draws: u32,
    pub cancelled: u32,
    pub unknown: u32,
    pub win_rate: Option<f64>,
    pub ready: u32,
    pub dated: u32,
    pub remote_only: u32,
    pub rated: u32,
    pub rating_delta: Option<f64>,
    pub peak_rating: Option<f64>,
    pub performance_samples: u32,
    pub identified_specs: u32,
    pub identified_faction: u32,
    pub known_version: u32,
    pub known_queue: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StudyRow {
    pub match_id: MatchId,
    pub at: Option<Timestamp>,
    pub map: Option<String>,
    pub phase: Phase,
    pub self_team: Option<Team>,
    pub won: Option<bool>,
    pub players: u32,
    pub duration_ms: Option<i64>,
    pub report: ReportState,
    pub is_draw: bool,
    pub self_id: Option<PlayerId>,
    pub has_local_log: bool,
    pub mode: MatchMode,
    pub outcome: StudyOutcome,
    pub version: Option<String>,
    pub specs: Vec<u32>,
    pub faction: Option<TeamFaction>,
    pub rating_before: Option<f64>,
    pub rating_after: Option<f64>,
    pub rating_delta: Option<f64>,
    pub performance: Option<FightPerformance>,
    pub detected_queue: QueueMode,
    pub journal: MatchJournal,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct StudyPage {
    pub filter: StudyFilter,
    pub facets: StudyFacets,
    pub total: u32,
    pub totals: StudyTotals,
    pub rows: Vec<StudyRow>,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerSummary {
    pub filter: StudyFilter,
    pub facets: StudyFacets,
    pub totals: StudyTotals,
    pub coverage: StudyTotals,
    pub daily: Vec<CareerGroup<String>>,
    pub maps: Vec<CareerGroup<String>>,
    pub versions: Vec<CareerGroup<String>>,
    pub specs: Vec<CareerGroup<Vec<u32>>>,
    pub factions: Vec<CareerGroup<TeamFaction>>,
    pub queues: Vec<CareerGroup<QueueMode>>,
    pub teammates: Vec<CareerTeammate>,
    pub ratings: Vec<bax_store::MatchRating>,
    pub performance: CareerPerformance,
    pub percentiles: CareerPercentiles,
    pub streaks: CareerStreaks,
    pub radar: CareerRadar,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerRadar {
    #[cfg_attr(feature = "ts", ts(type = "(number | null)[]"))]
    pub combat: [Option<f64>; 4],
    #[cfg_attr(feature = "ts", ts(type = "(number | null)[]"))]
    pub preferences: [Option<f64>; 8],
    pub games: u32,
    pub destruction_games: u32,
    pub loss_games: u32,
    pub efficiency_games: u32,
    pub preference_games: u32,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerGroup<T> {
    pub key: T,
    pub totals: StudyTotals,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerTeammate {
    pub id: PlayerId,
    pub name: Option<String>,
    pub totals: StudyTotals,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerPerformance {
    pub kills: i64,
    pub losses: i64,
    pub objectives: i64,
    pub supplied_allies: i64,
    pub destruction_score: i64,
    pub destruction_score_samples: u32,
    pub loss_score: i64,
    pub loss_score_samples: u32,
    pub spawned_score: i64,
    pub spawned_score_samples: u32,
    // 仅累计同场同时有摧毁分和损失分的记录；独立场均仍各用自己的样本。
    pub paired_destruction_score: i64,
    pub paired_loss_score: i64,
    pub value_ratio_samples: u32,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerStreaks {
    pub longest_win: u32,
    pub longest_loss: u32,
    pub current: i32,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerPercentile {
    pub beaten: u32,
    pub players: u32,
}

#[derive(Debug, Default, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct CareerPercentiles {
    pub kills: CareerPercentile,
    pub losses: CareerPercentile,
    pub objectives: CareerPercentile,
    pub supplied_allies: CareerPercentile,
    pub destruction_score: CareerPercentile,
    pub loss_score: CareerPercentile,
    pub spawned_score: CareerPercentile,
    pub value_ratio: CareerPercentile,
}
