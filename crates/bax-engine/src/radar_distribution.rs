use crate::unit_preferences::{self, Shares};
use bax_core::{MatchId, PlayerId, report::UnitClass};
use bax_store::Store;
use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

const MIN_COMBAT_SCORE_SECS: i64 = 15 * 60;

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
struct AxisDistribution {
    values: Vec<f64>,
    player_games: u64,
    matches: usize,
}

impl AxisDistribution {
    fn push(&mut self, mean: f64, games: u32) {
        self.values.push(mean);
        self.player_games += u64::from(games);
    }
}

#[derive(Debug, Default, Serialize)]
pub struct RadarDistributions {
    #[serde(flatten)]
    combat: BTreeMap<&'static str, AxisDistribution>,
    #[serde(flatten)]
    preferences: BTreeMap<UnitClass, AxisDistribution>,
}

#[derive(Default)]
pub(super) struct PlayerTotals {
    pub(super) destruction_per_45: f64,
    pub(super) destruction_games: u32,
    pub(super) objectives: f64,
    pub(super) loss_per_45: f64,
    pub(super) loss_games: u32,
    pub(super) combat_games: u32,
    pub(super) efficiency: f64,
    pub(super) efficiency_games: u32,
    pub(super) preference: Shares,
}

impl PlayerTotals {
    /// Flags identify eligible matches for destruction, loss, efficiency and unit preferences.
    pub(super) fn add(
        &mut self,
        game: &bax_store::RadarGame,
        catalog: &std::collections::HashMap<i64, bax_core::report::UnitKind>,
    ) -> (bool, bool, bool, bool) {
        let (destruction, loss, efficiency) = self.add_combat(game);
        let preference = game
            .model_values
            .as_ref()
            .and_then(|models| unit_preferences::class_values(catalog, models))
            .is_some_and(|values| self.preference.add_game(values.into_iter()));
        (destruction, loss, efficiency, preference)
    }

    pub(super) fn add_combat(&mut self, game: &bax_store::RadarGame) -> (bool, bool, bool) {
        if game.deployed <= 0 {
            return (false, false, false);
        }
        self.add_scores(
            game.duration_secs,
            game.destruction_score,
            game.objectives,
            game.loss_score,
            game.spawned_score,
        )
    }

    pub(super) fn add_scores(
        &mut self,
        duration_secs: Option<i64>,
        destruction_score: Option<i64>,
        objectives: i64,
        loss_score: Option<i64>,
        spawned_score: Option<i64>,
    ) -> (bool, bool, bool) {
        let mut loss = false;
        let mut destruction = false;
        let mut efficiency = false;
        self.combat_games += 1;
        let score_secs = duration_secs.filter(|s| *s >= MIN_COMBAT_SCORE_SECS);
        if let (Some(score), Some(seconds)) = (destruction_score.filter(|s| *s >= 0), score_secs) {
            destruction = true;
            self.destruction_per_45 += score as f64 * 2700. / seconds as f64;
            self.destruction_games += 1;
        }
        self.objectives += objectives as f64;
        if let (Some(score), Some(seconds)) = (loss_score.filter(|s| *s >= 0), score_secs) {
            self.loss_per_45 += score as f64 * 2700. / seconds as f64;
            self.loss_games += 1;
            loss = true;
        }
        if let (Some(score), Some(seconds)) = (
            spawned_score.filter(|s| *s >= 0),
            duration_secs.filter(|s| *s > 0),
        ) {
            self.efficiency_games += 1;
            self.efficiency += score as f64 * 60. / seconds as f64;
            efficiency = true;
        }
        (destruction, loss, efficiency)
    }

    pub(super) fn combat_samples(&self) -> [u32; 4] {
        [
            self.destruction_games,
            self.combat_games,
            self.loss_games,
            self.efficiency_games,
        ]
    }

    pub(super) fn combat_means(&self) -> [Option<f64>; 4] {
        let sums = [
            self.destruction_per_45,
            self.objectives,
            self.loss_per_45,
            self.efficiency,
        ];
        let samples = self.combat_samples();
        std::array::from_fn(|i| (samples[i] > 0).then(|| sums[i] / f64::from(samples[i])))
    }
}

pub(crate) fn from_archive(store: &Store) -> bax_store::Result<RadarDistributions> {
    let mut totals = BTreeMap::<PlayerId, PlayerTotals>::new();
    let mut combat_matches = HashSet::<MatchId>::new();
    let mut loss_matches = HashSet::new();
    let mut destruction_matches = HashSet::new();
    let mut efficiency_matches = HashSet::new();
    let mut preference_matches = HashSet::new();
    store.visit_radar_games(|game| {
        let player = totals.entry(game.player).or_default();
        let (destruction, loss, efficiency, preference) = player.add(
            &game,
            bax_core::unit_catalog::kinds(game.game_version.as_deref()),
        );
        if game.deployed > 0 {
            combat_matches.insert(game.match_id);
            if destruction {
                destruction_matches.insert(game.match_id);
            }
        }
        if loss {
            loss_matches.insert(game.match_id);
        }
        if efficiency {
            efficiency_matches.insert(game.match_id);
        }
        if preference {
            preference_matches.insert(game.match_id);
        }
    })?;
    let mut result = RadarDistributions::default();
    for p in totals.into_values() {
        if p.destruction_games > 0 {
            result.combat.entry("destructionPer45").or_default().push(
                p.destruction_per_45 / f64::from(p.destruction_games),
                p.destruction_games,
            );
        }
        if p.combat_games > 0 {
            result
                .combat
                .entry("objectives")
                .or_default()
                .push(p.objectives / f64::from(p.combat_games), p.combat_games);
        }
        if p.loss_games > 0 {
            result
                .combat
                .entry("lossPer45")
                .or_default()
                .push(p.loss_per_45 / f64::from(p.loss_games), p.loss_games);
        }
        if p.efficiency_games > 0 {
            result.combat.entry("efficiency").or_default().push(
                p.efficiency / f64::from(p.efficiency_games),
                p.efficiency_games,
            );
        }
        if let Some(pref) = p.preference.preference() {
            for (class, value) in pref.percents {
                result
                    .preferences
                    .entry(class)
                    .or_default()
                    .push(value, pref.games);
            }
        }
    }
    for (key, axis) in &mut result.combat {
        axis.matches = match *key {
            "efficiency" => efficiency_matches.len(),
            "destructionPer45" => destruction_matches.len(),
            "lossPer45" => loss_matches.len(),
            _ => combat_matches.len(),
        };
        axis.values.sort_unstable_by(f64::total_cmp);
    }
    for axis in result.preferences.values_mut() {
        axis.matches = preference_matches.len();
        axis.values.sort_unstable_by(f64::total_cmp);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use bax_core::Timestamp;

    #[test]
    fn player_means_use_only_eligible_games_for_each_axis() -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        let at = Timestamp::from_millis(1000);
        let first = r#"{"matchInfo":{"TotalPlayTimeInSec":900,"Data":{
            "1":{"Destruction":10,"DestructionScore":1500,"LossesScore":600,"TotalSpawnedUnitScore":90,"UnitData":{"a":{"Id":29,"Cost":30},"b":{"Id":57,"Cost":70}}},
            "2":{"Destruction":20,"Losses":3,"UnitData":{"c":{"Id":29,"Cost":100}}},
            "4":{"UnitData":{"g":{"Id":999,"Cost":10}}}
        }}}"#;
        let second = r#"{"matchInfo":{"Data":{
            "1":{"Destruction":30,"UnitData":{"d":{"Id":57,"Cost":200}}},
            "3":{"UnitData":{"e":{"Id":999,"Cost":100}}}
        }}}"#;
        let short = r#"{"matchInfo":{"TotalPlayTimeInSec":899,"Data":{"99":{"DestructionScore":9900,"LossesScore":9000,"TotalSpawnedUnitScore":899,"UnitData":{"a":{"Id":999,"Cost":100}}}}}}"#;
        for (id, raw, duration_secs) in [
            (1, first, Some(900)),
            (2, second, None),
            (3, short, Some(899)),
        ] {
            let meta = bax_store::ReportMeta {
                duration_secs,
                ..Default::default()
            };
            store.save_report_with_players(MatchId(id), raw, meta, at)?;
        }
        let dist = from_archive(&store)?;
        let recon = &dist.preferences[&UnitClass::Recon];
        assert_eq!(recon.values, [15., 100.]);
        assert_eq!((recon.player_games, recon.matches), (3, 2));
        let loss = &dist.combat["lossPer45"];
        assert_eq!(
            (loss.values.as_slice(), loss.player_games, loss.matches),
            (&[0., 1800.][..], 2, 1)
        );
        let scores = &dist.combat["destructionPer45"];
        assert_eq!(scores.values, [0., 4500.]);
        assert_eq!((scores.player_games, scores.matches), (2, 1));
        assert_eq!(dist.combat["efficiency"].values, [6., 60.]);
        Ok(())
    }
}
