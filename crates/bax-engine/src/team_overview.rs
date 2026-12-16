//! Current roster aggregates from the local report archive.
mod loadouts;

use crate::{UnitPreference, radar_distribution::PlayerTotals};
use bax_core::{
    MatchId, PlayerId, Team,
    report::UnitClass,
    unit_catalog::{self, LoadoutCatalogs, UnitCountry},
};
use bax_store::{ReportDeployments, Store};
use loadouts::{LoadoutRanking, LoadoutTotals, NuclearEstimate};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, hash_map::Entry};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum TeamFaction {
    Us,
    Ru,
    Mixed,
}

impl TeamFaction {
    fn includes(self, country: UnitCountry) -> bool {
        matches!(
            (self, country),
            (Self::Us, UnitCountry::Us) | (Self::Ru, UnitCountry::Ru) | (Self::Mixed, _)
        )
    }
}

#[derive(Debug, Deserialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TeamFactionChoices {
    pub alpha: Option<TeamFaction>,
    pub bravo: Option<TeamFaction>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct TeamOverview {
    team: Team,
    faction: Option<TeamFaction>,
    faction_confirmed: bool,
    roster_size: u32,
    sampled_players: u32,
    combat: [Option<f64>; 4],
    combat_samples: [u32; 4],
    preference: Option<UnitPreference>,
    deployed: LoadoutRanking,
    opening: LoadoutRanking,
    nuclear: Option<NuclearEstimate>,
}

pub(crate) fn from_history(
    store: &Store,
    id: MatchId,
    choices: TeamFactionChoices,
) -> Result<Vec<TeamOverview>, String> {
    let report = store
        .report(id)
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "战报尚未归档".to_owned())?;
    let info = serde_json::from_str::<bax_batrace::model::MatchReportResponse>(&report.raw)
        .map_err(|e| e.to_string())?
        .match_info
        .ok_or_else(|| "战报是空的".to_owned())?;
    let roster = |team| {
        let mut ids: Vec<_> = info
            .players()
            .filter(|(id, player)| id.0 > 0 && player.team() == Some(team))
            .map(|(id, _)| id)
            .collect();
        ids.sort_unstable();
        ids.dedup();
        ids
    };
    from_archive(
        store,
        id,
        &roster(Team::Alpha),
        &roster(Team::Bravo),
        choices,
    )
    .map_err(|e| e.to_string())
}

pub(crate) fn from_archive(
    store: &Store,
    match_id: MatchId,
    alpha: &[PlayerId],
    bravo: &[PlayerId],
    choices: TeamFactionChoices,
) -> bax_store::Result<Vec<TeamOverview>> {
    let logged = store.match_record(match_id)?;
    let version = logged
        .as_ref()
        .and_then(|game| game.game_version.as_deref());
    let evidence: HashMap<PlayerId, HashSet<UnitCountry>> = store
        .report_deployments(match_id, version)?
        .into_iter()
        .map(|(id, units)| {
            let countries = units
                .iter()
                .filter_map(|unit| unit_catalog::country(version, unit.model))
                .collect();
            (id, countries)
        })
        .collect();
    let mut reports = HashMap::new();
    [
        (Team::Alpha, alpha, choices.alpha),
        (Team::Bravo, bravo, choices.bravo),
    ]
    .into_iter()
    .map(|(team, roster, choice)| {
        let confirmed = confirmed_faction(roster, &evidence);
        summarize_team(
            store,
            match_id,
            team,
            roster,
            confirmed.or(choice),
            confirmed.is_some(),
            &mut reports,
        )
    })
    .collect()
}

fn confirmed_faction(
    roster: &[PlayerId],
    evidence: &HashMap<PlayerId, HashSet<UnitCountry>>,
) -> Option<TeamFaction> {
    let mut countries = HashSet::new();
    let mut all_known = !roster.is_empty();
    for id in roster {
        if let Some(known) = evidence.get(id).filter(|known| !known.is_empty()) {
            countries.extend(known.iter().copied());
        } else {
            all_known = false;
        }
    }
    if countries.len() == 2 {
        Some(TeamFaction::Mixed)
    } else if all_known {
        countries.into_iter().next().map(|country| match country {
            UnitCountry::Us => TeamFaction::Us,
            UnitCountry::Ru => TeamFaction::Ru,
        })
    } else {
        None
    }
}

fn summarize_team(
    store: &Store,
    current: MatchId,
    team: Team,
    roster: &[PlayerId],
    faction: Option<TeamFaction>,
    faction_confirmed: bool,
    reports: &mut HashMap<MatchId, (ReportDeployments, LoadoutCatalogs)>,
) -> bax_store::Result<TeamOverview> {
    let mut combat_sums = [0.; 4];
    let mut combat_players = [0; 4];
    let mut combat_samples = [0; 4];
    let mut preference_players = 0;
    let mut preference = UnitPreference {
        percents: Default::default(),
        games: 0,
    };
    let mut sampled_players = 0;
    let mut loadouts = LoadoutTotals::default();
    let mut nuclear = NuclearEstimate::default();

    for &id in roster {
        let mut totals = PlayerTotals::default();
        let mut recent = Vec::new();
        let ranking_samples_before = loadouts.samples();
        store.visit_player_overview_games(id, |game, start, _| {
            if game.match_id == current {
                return;
            }
            totals.add_combat(&game);
            let Some(faction) = faction else { return };
            let version = game.game_version.as_deref();
            let kinds = unit_catalog::kinds(version);
            let eligible = |model| {
                unit_catalog::country(version, model)
                    .is_some_and(|country| faction.includes(country))
            };
            if let Some(values) = &game.model_values {
                totals
                    .preference
                    .add_game(values.iter().filter_map(|(&model, &score)| {
                        let unit = kinds.get(&model).filter(|_| score > 0 && eligible(model))?;
                        Some((UnitClass::of(unit.category, unit.role), score))
                    }));
            }
            if recent.len() < 20 {
                recent.push((game.match_id, game.game_version, start));
            }
        })?;
        if let Some(faction) = faction {
            let mut hits = 0;
            let mut samples = 0;
            for (id_of_game, version, start) in recent {
                let version = version.as_deref();
                let (report, catalogs) = match reports.entry(id_of_game) {
                    Entry::Occupied(entry) => entry.into_mut(),
                    Entry::Vacant(entry) => {
                        let report = store.report_deployments(id_of_game, version)?;
                        let catalogs = LoadoutCatalogs::for_report(
                            version,
                            report.values().flatten().map(|unit| {
                                (unit.model, unit.options.as_deref().unwrap_or_default())
                            }),
                        );
                        entry.insert((report, catalogs))
                    }
                };
                if let Some(units) = report.get(&id)
                    && let Some(used) = loadouts.add_game(faction, version, catalogs, start, units)
                {
                    hits += u32::from(used);
                    samples += 1;
                }
            }
            nuclear.add_player(hits, samples);
        }
        for (i, value) in totals.combat_means().into_iter().enumerate() {
            if let Some(value) = value {
                combat_sums[i] += value;
                combat_players[i] += 1;
            }
        }
        for (sum, games) in combat_samples.iter_mut().zip(totals.combat_samples()) {
            *sum += games;
        }
        let player_preference = totals.preference.preference();
        let has_samples = totals.combat_games > 0
            || player_preference.is_some()
            || ranking_samples_before != loadouts.samples();
        sampled_players += u32::from(has_samples);
        if let Some(player) = player_preference {
            preference_players += 1;
            preference.games += player.games;
            for (class, percent) in player.percents {
                *preference.percents.entry(class).or_default() += percent;
            }
        }
    }
    for percent in preference.percents.values_mut() {
        *percent /= f64::from(preference_players);
    }
    let (deployed, opening) = loadouts.rankings();
    Ok(TeamOverview {
        team,
        faction,
        faction_confirmed,
        roster_size: roster.len() as u32,
        sampled_players,
        combat: std::array::from_fn(|i| {
            (combat_players[i] > 0).then(|| combat_sums[i] / f64::from(combat_players[i]))
        }),
        combat_samples,
        preference: (preference_players > 0).then_some(preference),
        deployed,
        opening,
        nuclear: faction.map(|_| nuclear),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use bax_core::Timestamp;
    use bax_store::ReportMeta;
    use serde_json::{Value, json};

    fn archive(store: &mut Store, id: u64, players: Value, custom: bool) -> bax_store::Result<()> {
        let start = Timestamp::from_millis(1_000_000);
        let mut raw = json!({ "matchInfo": { "Data": players } });
        if custom {
            raw["matchInfo"]["Type"] = json!(1);
        }
        store.save_report(
            MatchId(id),
            &raw.to_string(),
            ReportMeta {
                start_time: Some(start),
                duration_secs: Some(900),
                ..Default::default()
            },
            start,
        )
    }

    #[test]
    fn unversioned_loadouts_use_other_players_catalog_evidence() -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        archive(
            &mut store,
            1,
            json!({
                "1": {"UnitData": {"a":{"Id":233,"OptionIds":[548],"Cost":250}}},
                "2": {"UnitData": {"b":{"Id":615,"OptionIds":[3033,3035],"Cost":140}}}
            }),
            false,
        )?;
        let teams = from_archive(
            &store,
            MatchId(2),
            &[PlayerId(1), PlayerId(2)],
            &[],
            TeamFactionChoices {
                alpha: Some(TeamFaction::Ru),
                bravo: None,
            },
        )?;
        let team = serde_json::to_value(&teams[0]).expect("serialize team");
        let rows = &team["deployed"]["top"];
        assert_eq!(rows[0]["configuration"][0], "武器系统 · Pantsir-SV");
        assert_eq!(rows[1]["configuration"][1], "装甲组件 · 接触1(K-1)反应装甲");
        Ok(())
    }

    #[test]
    fn air_choices_follow_caption_order_and_keep_same_price_variants_separate()
    -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        archive(
            &mut store,
            1,
            json!({
                "1": {"UnitData": {
                    "a":{"Id":169,"OptionIds":[1118,1129,2000],"Cost":335,"SpawnTime":1010},
                    "b":{"Id":169,"OptionIds":[1117,1129,1999],"Cost":335,"SpawnTime":1015}
                }}
            }),
            false,
        )?;
        let teams = from_archive(
            &store,
            MatchId(2),
            &[PlayerId(1)],
            &[],
            TeamFactionChoices {
                alpha: Some(TeamFaction::Ru),
                bravo: None,
            },
        )?;
        let team = serde_json::to_value(&teams[0]).expect("serialize team");
        for board in ["deployed", "opening"] {
            let rows = team[board]["top"].as_array().expect("ranked units");
            assert_eq!(rows.len(), 2);
            for row in rows {
                assert_eq!(row["cost"], 335);
                assert_eq!(row["configuration"][1], "内侧挂架 · 2x R-37, 2x R-77");
                let ids = if row["variantKey"] == "169:[1118, 1129, 2000]" {
                    json!([2000, 1129, 1118])
                } else {
                    json!([1999, 1129, 1117])
                };
                assert_eq!(row["airOptionIds"], ids);
            }
        }
        Ok(())
    }

    #[test]
    fn ground_loadouts_keep_names_and_typical_cost_separate_from_total() -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        archive(
            &mut store,
            1,
            json!({
                "1": {"UnitData": {
                    "a":{"Id":29,"OptionIds":[19],"Cost":70,"SpawnTime":1010},
                    "b":{"Id":29,"OptionIds":[19],"Cost":70,"SpawnTime":1020},
                    "c":{"Id":29,"OptionIds":[19],"Cost":60,"SpawnTime":1059}
                }}
            }),
            false,
        )?;
        let teams = from_archive(
            &store,
            MatchId(2),
            &[PlayerId(1)],
            &[],
            TeamFactionChoices {
                alpha: Some(TeamFaction::Us),
                bravo: None,
            },
        )?;
        let team = serde_json::to_value(&teams[0]).expect("serialize team");
        for board in ["deployed", "opening"] {
            let row = &team[board]["top"][0];
            assert_eq!(row["cost"], 70);
            assert!(
                row["configuration"][0]
                    .as_str()
                    .expect("configuration label")
                    .contains("A2")
            );
        }
        assert_eq!(team["deployed"]["top"][0]["score"], 200);
        Ok(())
    }

    #[test]
    fn history_uses_report_roster_without_live_match_or_log() -> Result<(), String> {
        let mut store = Store::open_in_memory().map_err(|e| e.to_string())?;
        archive(
            &mut store,
            42,
            json!({
                "11": {"TeamId":0, "UnitData":{"a":{"Id":29,"Cost":100}}},
                "12": {"TeamId":1},
                "13": {"TeamId":1},
                "14": {"TeamId":100},
                "-1": {"TeamId":0}
            }),
            false,
        )
        .map_err(|e| e.to_string())?;
        let teams = from_history(
            &store,
            MatchId(42),
            TeamFactionChoices {
                alpha: None,
                bravo: None,
            },
        )?;
        assert_eq!((teams[0].roster_size, teams[1].roster_size), (1, 2));
        assert_eq!(teams[0].sampled_players, 0);
        assert!(teams[0].faction_confirmed);
        Ok(())
    }

    #[test]
    fn filters_before_aggregating_and_weights_each_teammate_equally() -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        for id in 1..=3 {
            archive(
                &mut store,
                id,
                json!({
                    "1": {"DestructionScore":300, "UnitData":{
                        "a":{"Id":29,"Cost":100,"SpawnTime":990},
                        "b":{"Id":29,"Cost":100,"SpawnTime":1001},
                        "c":{"Id":31,"Cost":1000,"SpawnTime":1001},
                        "d":{"Id":999999,"Cost":10000,"SpawnTime":1001}
                    }}
                }),
                false,
            )?;
        }
        archive(
            &mut store,
            4,
            json!({
                "2":{"DestructionScore":900,"UnitData":{"a":{"Id":57,"Cost":100,"SpawnTime":1060}}},
                "4":{"TeamId":1,"UnitData":{"b":{"Id":31,"Cost":300,"SpawnTime":1100}}}
            }),
            false,
        )?;
        archive(
            &mut store,
            5,
            json!({
                "1":{"UnitData":{"a":{"Id":57,"Cost":10000,"SpawnTime":1000}}}
            }),
            true,
        )?;
        let result = from_archive(
            &store,
            MatchId(99),
            &[PlayerId(1), PlayerId(2), PlayerId(3)],
            &[PlayerId(4)],
            TeamFactionChoices {
                alpha: Some(TeamFaction::Us),
                bravo: Some(TeamFaction::Ru),
            },
        )?;
        let alpha = &result[0];
        assert_eq!(alpha.combat[0], Some(1800.));
        assert_eq!(alpha.combat_samples[0], 4);
        assert_eq!((alpha.sampled_players, alpha.roster_size), (2, 3));
        let preference = alpha.preference.as_ref().expect("team preference");
        assert_eq!(preference.games, 4);
        assert_eq!(preference.percents[&UnitClass::Recon], 50.);
        assert_eq!(preference.percents[&UnitClass::Infantry], 50.);
        assert_eq!(preference.percents[&UnitClass::AirDefense], 0.);
        let deployed = serde_json::to_value(&alpha.deployed).expect("serialize deployments");
        let opening = serde_json::to_value(&alpha.opening).expect("serialize opening");
        assert_eq!(deployed["totalScore"], 700);
        assert_eq!(
            deployed["top"]
                .as_array()
                .expect("top deployed units")
                .len(),
            2
        );
        assert_eq!(deployed["top"][0]["unit"]["id"], 29);
        assert_eq!(opening["samples"], 4);
        assert_eq!(
            opening["top"].as_array().expect("top opening units").len(),
            1
        );
        assert_eq!(opening["top"][0]["games"], 3);
        let bravo = serde_json::to_value(&result[1].deployed).expect("serialize deployments");
        assert_eq!(bravo["top"][0]["unit"]["id"], 31);
        Ok(())
    }

    #[test]
    fn report_confirmation_handles_mirrors_mixed_and_incomplete_rosters() -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        let current = MatchId(99);
        let alpha = [PlayerId(1), PlayerId(2)];
        let bravo = [PlayerId(3)];
        let choices = || TeamFactionChoices {
            alpha: Some(TeamFaction::Ru),
            bravo: None,
        };
        let waiting = from_archive(&store, current, &alpha, &bravo, choices())?;
        assert_eq!(
            (waiting[0].faction, waiting[0].faction_confirmed),
            (Some(TeamFaction::Ru), false)
        );
        assert_eq!(waiting[1].faction, None);

        archive(
            &mut store,
            99,
            json!({
                "1":{"UnitData":{"a":{"Id":29,"Cost":100}}},
                "3":{"TeamId":1,"UnitData":{"b":{"Id":57,"Cost":100}}},
                "5":{"TeamId":100,"UnitData":{"c":{"Id":31,"Cost":100}}}
            }),
            false,
        )?;
        let incomplete = from_archive(&store, current, &alpha, &bravo, choices())?;
        assert!(!incomplete[0].faction_confirmed);
        assert_eq!(incomplete[1].faction, Some(TeamFaction::Us));
        assert!(incomplete[1].faction_confirmed);
        assert_eq!(incomplete[1].sampled_players, 0);

        for (model, expected) in [(57, TeamFaction::Us), (31, TeamFaction::Mixed)] {
            archive(
                &mut store,
                99,
                json!({
                    "1":{"UnitData":{"a":{"Id":29,"Cost":100}}},
                    "2":{"UnitData":{"b":{"Id":model,"Cost":100}}},
                    "3":{"TeamId":1,"UnitData":{"c":{"Id":57,"Cost":100}}}
                }),
                false,
            )?;
            let result = from_archive(&store, current, &alpha, &bravo, choices())?;
            assert_eq!(result[0].faction, Some(expected));
            assert!(result[0].faction_confirmed);
            assert_eq!(result[1].faction, Some(TeamFaction::Us));
        }
        Ok(())
    }

    #[test]
    fn custom_rosters_mix_independently_and_use_configured_ranked_deployments()
    -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        for id in 1..=6 {
            let mut us = json!({"Id":293,"OptionIds":[1024],"Cost":100,"SpawnTime":1050});
            if id == 1 {
                us["OptionIds"] = json!([1026, 1026]);
            } else if id == 2 {
                us.as_object_mut()
                    .expect("unit fixture")
                    .remove("OptionIds");
            }
            archive(
                &mut store,
                id,
                json!({
                    "1":{"UnitData":{"us":us}},
                    "2":{"UnitData":{"ru":{"Id":317,"OptionIds":[if id == 1 {1740} else {1398}],"Cost":200,"SpawnTime":1050}}},
                    "3":{"TeamId":1,"UnitData":{
                        "usb":{"Id":299,"OptionIds":[if id == 1 {1083} else {1082}],"Cost":300,"SpawnTime":1050},
                        "rus":{"Id":702,"Cost":400,"SpawnTime":1050}
                    }}
                }),
                false,
            )?;
        }
        archive(
            &mut store,
            99,
            json!({
                "1":{"UnitData":{"a":{"Id":29,"Cost":100}}},
                "2":{"UnitData":{"b":{"Id":31,"Cost":100}}},
                "3":{"TeamId":1,"UnitData":{"c":{"Id":57,"Cost":100}}}
            }),
            true,
        )?;
        let result = from_archive(
            &store,
            MatchId(99),
            &[PlayerId(1), PlayerId(2)],
            &[PlayerId(3)],
            TeamFactionChoices {
                alpha: Some(TeamFaction::Us),
                bravo: Some(TeamFaction::Ru),
            },
        )?;
        let alpha = serde_json::to_value(&result[0]).expect("serialize alpha");
        let bravo = serde_json::to_value(&result[1]).expect("serialize bravo");
        assert_eq!(alpha["faction"], "mixed");
        assert_eq!(bravo["faction"], "us");
        assert_eq!(alpha["nuclear"]["samples"], 11);
        assert_eq!(bravo["nuclear"]["samples"], 6);
        assert!(
            (alpha["nuclear"]["chance"].as_f64().expect("alpha chance") - 1. / 3.).abs() < 1e-9
        );
        assert!(
            (bravo["nuclear"]["chance"].as_f64().expect("bravo chance") - 1. / 6.).abs() < 1e-9
        );
        for board in ["deployed", "opening"] {
            let variants = alpha[board]["top"].as_array().expect("ranked variants");
            assert!(
                variants
                    .iter()
                    .any(|row| row["variantKey"] == "293:[1026]" && row["games"] == 1)
            );
            assert!(
                variants
                    .iter()
                    .any(|row| row["variantKey"] == "293:[1024]" && row["games"] == 4)
            );
            assert!(variants.iter().any(|row| row["variantKey"] == "293:unknown" && row["configuration"].is_null()));
            assert!(
                bravo[board]["top"]
                    .as_array()
                    .expect("loadout array")
                    .iter()
                    .all(|row| row["unit"]["id"] == 299)
            );
        }
        Ok(())
    }

    #[test]
    fn limits_each_ranking_to_twenty_and_keeps_both_countries_in_mixed() -> bax_store::Result<()> {
        let mut store = Store::open_in_memory()?;
        archive(
            &mut store,
            1,
            json!({
                "1":{"UnitData":{"a":{"Id":57,"Cost":99999,"SpawnTime":1000}}}
            }),
            false,
        )?;
        for id in 2..=21 {
            archive(
                &mut store,
                id,
                json!({
                    "1":{"UnitData":{"a":{"Id":29,"Cost":30,"SpawnTime":1000}}},
                    "2":{"UnitData":{"b":{"Id":31,"Cost":50,"SpawnTime":1001}}}
                }),
                false,
            )?;
        }
        let result = from_archive(
            &store,
            MatchId(99),
            &[PlayerId(1), PlayerId(2)],
            &[],
            TeamFactionChoices {
                alpha: Some(TeamFaction::Mixed),
                bravo: None,
            },
        )?;
        let alpha = &result[0];
        assert_eq!(
            alpha.preference.as_ref().expect("team preference").games,
            41
        );
        for ranking in [&alpha.deployed, &alpha.opening] {
            let ranking = serde_json::to_value(ranking).expect("serialize ranking");
            assert_eq!(ranking["samples"], 40);
            let top = ranking["top"].as_array().expect("ranked units");
            assert_eq!(top.len(), 2);
            assert!(top.iter().any(|m| m["unit"]["id"] == 29));
            assert!(top.iter().any(|m| m["unit"]["id"] == 31));
        }
        Ok(())
    }
}
