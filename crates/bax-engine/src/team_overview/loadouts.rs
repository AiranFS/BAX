use super::TeamFaction;
use crate::engine::OpeningUnit;
use bax_core::{Timestamp, report::UnitClass, unit_catalog};
use bax_store::ReportDeployment;
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};

const TEAM_RANKING_LIMIT: usize = 10;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub(super) struct RankedLoadout {
    variant_key: String,
    // 与 configuration 逐项对齐，旧版含义不同的选项留空。
    #[serde(skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    air_option_ids: Option<Vec<Option<i64>>>,
    unit: OpeningUnit,
    configuration: Option<Vec<String>>,
    thumbnail: Option<String>,
    cost: Option<i64>,
    games: u32,
    score: i64,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub(super) struct LoadoutRanking {
    pub(super) samples: u32,
    total_score: i64,
    top: Vec<RankedLoadout>,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub(super) struct NuclearEstimate {
    chance: Option<f64>,
    players: u32,
    samples: u32,
    observed_samples: u32,
}

impl NuclearEstimate {
    pub(super) fn add_player(&mut self, hits: u32, samples: u32) {
        self.observed_samples += samples;
        if samples >= 5 {
            let no_previous_deployment = 1. - self.chance.unwrap_or(0.);
            self.chance =
                Some(1. - no_previous_deployment * (1. - f64::from(hits) / f64::from(samples)));
            self.players += 1;
            self.samples += samples;
        }
    }
}

#[derive(Default)]
pub(super) struct LoadoutTotals {
    variants: BTreeMap<String, Variant>,
    deployed: RankingTotals,
    opening: RankingTotals,
}

struct Variant {
    air_option_ids: Option<Vec<Option<i64>>>,
    costs: BTreeMap<i64, u32>,
    unit: OpeningUnit,
    configuration: Option<Vec<String>>,
    thumbnail: Option<String>,
}

impl Variant {
    fn from_deployment(
        deployment: &ReportDeployment,
        version: Option<&str>,
        catalogs: &unit_catalog::LoadoutCatalogs,
    ) -> (String, Self) {
        let model = deployment.model;
        let options = deployment.options.as_deref();
        let appearance = catalogs.appearance(model, options);
        let key = appearance.as_ref().map_or_else(
            || format!("{model}:unknown"),
            |_| format!("{model}:{:?}", options.unwrap_or_default()),
        );
        let mut unit = OpeningUnit::from_catalog(model, unit_catalog::kinds(version).get(&model));
        let (configuration, thumbnail) = if let Some(appearance) = appearance {
            unit.name = appearance.name;
            (Some(appearance.configuration), appearance.thumbnail)
        } else {
            (
                None,
                unit_catalog::appearance(version, model, &[]).and_then(|a| a.thumbnail),
            )
        };
        // The forecast mount table is versioned independently. Only forward recorded
        // choices whose model and original caption agree with that exact table.
        let air_option_ids = match unit.class {
            UnitClass::Jet | UnitClass::Helicopter => configuration.as_ref().map(|captions| {
                let catalog = unit_catalog::exact(Some("1.5.0.1")).expect("air forecast catalog");
                captions
                    .iter()
                    .map(|caption| {
                        options
                            .unwrap_or_default()
                            .iter()
                            .copied()
                            .find(|&id| catalog.option_caption(model, id) == Some(caption.as_str()))
                    })
                    .collect()
            }),
            _ => None,
        };
        (
            key,
            Self {
                air_option_ids,
                costs: BTreeMap::new(),
                unit,
                configuration,
                thumbnail,
            },
        )
    }

    fn ranked(&self, variant_key: String, games: u32, score: i64) -> RankedLoadout {
        RankedLoadout {
            variant_key,
            air_option_ids: self.air_option_ids.clone(),
            unit: self.unit.clone(),
            // Use the most frequent single deployment price, not the sum for the game.
            cost: self
                .costs
                .iter()
                .max_by_key(|(_, count)| *count)
                .map(|(&cost, _)| cost),
            configuration: self.configuration.clone(),
            thumbnail: self.thumbnail.clone(),
            games,
            score,
        }
    }
}

#[derive(Default)]
struct RankingTotals {
    samples: u32,
    total_score: i64,
    entries: BTreeMap<String, (u32, i64)>,
}

impl RankingTotals {
    fn record(&mut self, key: String, score: i64) {
        let (games, total) = self.entries.entry(key).or_default();
        *games += 1;
        *total = total.saturating_add(score);
        self.total_score = self.total_score.saturating_add(score);
    }

    fn ranking(self, variants: &BTreeMap<String, Variant>, by_opening: bool) -> LoadoutRanking {
        let metric = |(_, (games, score)): &(String, (u32, i64))| {
            if by_opening {
                i64::from(*games)
            } else {
                *score
            }
        };
        let mut entries: Vec<_> = self.entries.into_iter().collect();
        entries.sort_unstable_by_key(|entry| std::cmp::Reverse(metric(entry)));
        // Keep cutoff ties for the UI's locale-aware ordering.
        let cutoff = entries.get(TEAM_RANKING_LIMIT - 1).map_or(0, metric);
        LoadoutRanking {
            samples: self.samples,
            total_score: self.total_score,
            top: entries
                .into_iter()
                .take_while(|e| metric(e) >= cutoff)
                .map(|(key, (games, score))| {
                    let variant = &variants[&key];
                    variant.ranked(key, games, score)
                })
                .collect(),
        }
    }
}

impl LoadoutTotals {
    pub(super) fn samples(&self) -> (u32, u32) {
        (self.deployed.samples, self.opening.samples)
    }

    pub(super) fn add_game(
        &mut self,
        faction: TeamFaction,
        version: Option<&str>,
        catalogs: &unit_catalog::LoadoutCatalogs,
        start: Option<Timestamp>,
        deployments: &[ReportDeployment],
    ) -> Option<bool> {
        let eligible: Vec<_> = deployments
            .iter()
            .filter(|unit| {
                unit_catalog::country(version, unit.model)
                    .is_some_and(|country| faction.includes(country))
            })
            .collect();
        if eligible.is_empty() {
            return None;
        }

        let priced = eligible.iter().all(|unit| unit.value.is_some());
        let cutoff = start.map(|time| time.as_millis() / 1000 + 60);
        let timed = cutoff.is_some() && eligible.iter().any(|unit| unit.spawned_at.is_some());
        let mut deployed = BTreeMap::<_, i64>::new();
        let mut opening = BTreeSet::new();
        let mut nuclear = false;
        let mut unknown = false;
        for unit in eligible {
            match unit_catalog::nuclear_aircraft_loadout(
                version,
                unit.model,
                unit.options.as_deref(),
            ) {
                Some(true) => nuclear = true,
                Some(false) => {}
                None => unknown = true,
            }
            let score = unit.value.filter(|&value| priced && value > 0);
            let opened = unit
                .spawned_at
                .zip(cutoff)
                .is_some_and(|(time, end)| time < end);
            if score.is_none() && !opened {
                continue;
            }
            let (key, variant) = Variant::from_deployment(unit, version, catalogs);
            let variant = self.variants.entry(key.clone()).or_insert(variant);
            if let Some(cost) = unit.value {
                *variant.costs.entry(cost).or_default() += 1;
            }
            if let Some(score) = score {
                let total = deployed.entry(key.clone()).or_default();
                *total = total.saturating_add(score);
            }
            if opened {
                opening.insert(key);
            }
        }
        if !deployed.is_empty() {
            self.deployed.samples += 1;
            for (key, score) in deployed {
                self.deployed.record(key, score);
            }
        }
        if timed {
            self.opening.samples += 1;
            for key in opening {
                self.opening.record(key, 0);
            }
        }
        (nuclear || !unknown).then_some(nuclear)
    }

    pub(super) fn rankings(self) -> (LoadoutRanking, LoadoutRanking) {
        (
            self.deployed.ranking(&self.variants, false),
            self.opening.ranking(&self.variants, true),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn older_caption_does_not_get_the_reused_forecast_option() {
        let deployment = ReportDeployment {
            model: 307,
            options: Some(vec![1217]),
            spawned_at: None,
            value: None,
        };
        for (version, expected) in [
            ("1.2.2.1", None),
            ("1.3.0", Some(1217)),
            ("1.5.0.1", Some(1217)),
        ] {
            let catalogs =
                unit_catalog::LoadoutCatalogs::for_report(Some(version), std::iter::empty());
            let (_, variant) = Variant::from_deployment(&deployment, Some(version), &catalogs);
            assert_eq!(variant.air_option_ids, Some(vec![expected]));
            assert!(variant.configuration.is_some());
        }
    }
}
