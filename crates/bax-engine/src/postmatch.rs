//! 战报的解读：把接口模型转成核心库的输入，加上日志里的信息，交给界面。

use std::collections::{BTreeMap, HashMap};

use bax_batrace::model::MatchInfo;
use bax_core::report::{self, MatchAnalysis, PlayerInput, ReportInput, UnitInput};
use bax_core::unit_catalog;
use bax_core::{MatchId, PlayerId, Team, Timestamp};
use bax_store::study::merged_team;
use bax_store::{ReportMeta, Store};
use serde::Serialize;

#[cfg(all(test, feature = "ts"))]
mod palette;
mod supply;

/// 一场比赛的战后分析，界面按需读取。
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchReportView {
    pub match_id: MatchId,
    pub supply: Vec<supply::SupplyPlayer>,
    pub mode: crate::MatchMode,
    pub spectators: Vec<ReportSpectator>,
    pub ai_players: [u32; 2],
    /// 仅由这一场战报推导出的专精。
    pub specs: BTreeMap<PlayerId, Vec<crate::specs::SpecPreference>>,
    pub analysis: Option<MatchAnalysis>,
    /// 日志里的地图名。
    pub map: Option<String>,
    pub self_id: Option<PlayerId>,
    pub self_team: Option<Team>,
    pub fetched_at: Timestamp,
    pub is_draw: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct ReportSpectator {
    pub id: PlayerId,
    pub name: Option<String>,
}

/// STB fight IDs from BA Hub backend/src/data/constants.ts and locally matched logs.
/// Display strings use the game's Simplified Chinese map_loc entries.
pub(crate) fn map_name(id: Option<i64>, logged: Option<String>) -> Option<String> {
    let Some(id) = id else { return logged };
    let name = match id {
        1 => "测试地图",
        3 => "波罗的斯克半岛",
        4 => "黑海岸",
        5 => "里加机场",
        6 => "蜿蜒之河",
        7 => "考纳斯水坝",
        8 => "寒水港",
        9 => "契卡洛夫斯克空军基地",
        10 => "死亡公路",
        11 => "死亡中心",
        12 => "石油热潮",
        13 => "苏瓦乌基走廊",
        14 => "叶尔加瓦",
        15 => "纳尔瓦冰雪城堡",
        16 => "克莱佩达裂谷",
        17 => "鲁达森林",
        20 => "风啸湾",
        21 => "切尔尼亚霍夫斯克",
        22 => "伊格纳利纳核电站",
        23 => "加里宁格勒",
        25 => "卡达加军事基地",
        26 => "核动力列宁号",
        28 => "煤山",
        30 => "塔林要塞",
        _ => return logged,
    };
    Some(name.to_owned())
}

/// 摘出列表要用的几项。
pub(crate) fn report_meta(info: &MatchInfo) -> ReportMeta {
    ReportMeta {
        start_time: info.start_time.map(Timestamp::from_secs),
        duration_secs: info.total_play_time_in_sec,
        map_id: info.map_id,
        winner: info.winner(),
    }
}

fn unit_metrics(unit: &bax_batrace::model::UnitInstance) -> report::UnitMetrics {
    let damage = |v: Option<f64>| v.unwrap_or_default().max(0.0);
    report::UnitMetrics {
        buildings: unit.building_destroyed_count.unwrap_or_default().max(0),
        damage_received: damage(unit.total_damage_received),
        friendly_damage_dealt: damage(unit.total_damage_friendly_fire_dealt),
        friendly_damage_received: damage(unit.total_damage_received_by_friendly_fire),
        self_damage: damage(unit.total_self_damage_dealt),
        self_destroyed: u32::from(unit.self_destruction.unwrap_or_default()),
        airdropped: u32::from(unit.was_airdropped.unwrap_or_default()),
        supply: unit.total_supply_points_consumed.unwrap_or_default().max(0),
    }
}

fn refund_in_match(time: Option<i64>, spawn: Option<i64>, end: Option<i64>) -> Option<i64> {
    time.filter(|&t| {
        t > 0 && spawn.is_none_or(|s| t >= s) && end.filter(|&e| e > 0).is_none_or(|e| t <= e)
    })
}

fn report_input(
    id: MatchId,
    info: &MatchInfo,
    version: Option<&str>,
    teams: &BTreeMap<PlayerId, Team>,
) -> ReportInput {
    // The compact records are on recipients, including people who handed the unit back.
    let mut received = HashMap::<_, Vec<_>>::new();
    for (recipient, player) in info.players() {
        for (key, copy) in &player.transferred_units {
            received
                .entry(key)
                .or_default()
                .push((recipient, teams.get(&recipient), copy));
        }
    }
    let players = info
        .players()
        .map(|(pid, p)| PlayerInput {
            name: p.name.clone(),
            team: teams.get(&pid).copied(),
            old_rating: p.old_rating,
            new_rating: p.new_rating,
            spawned_score: p.total_spawned_unit_score,
            refunded_score: p.total_refunded_unit_score,
            destruction: p.destruction,
            losses: p.losses,
            destruction_score: p.destruction_score,
            losses_score: p.losses_score,
            damage_dealt: p.damage_dealt,
            damage_received: p.damage_received,
            objectives: p.objectives_captured,
            supply_consumed: p.supply_points_consumed,
            supply_from_allies: p.supply_points_consumed_from_allies,
            supply_by_allies: p.supply_points_consumed_by_allies,
            supply_captured: p.supply_captured,
            supply_airdropped: p.supply_airdropped,
            deserter: p.deserter.unwrap_or(false),
            units: p
                .unit_data
                .iter()
                .filter_map(|(key, u)| {
                    let refunded = u.was_refunded.unwrap_or(false);
                    let end = u.death_time.filter(|&t| t > 0);
                    Some(UnitInput {
                        transfer_recipients: received
                            .get(key)
                            .into_iter()
                            .flatten()
                            .filter(|(other, team, copy)| {
                                *other != pid
                                    && team.is_some()
                                    && *team == teams.get(&pid)
                                    && copy.id == u.id
                                    && copy
                                        .spawn_time
                                        .zip(u.spawn_time)
                                        .is_none_or(|(a, b)| a == b)
                            })
                            .map(|(id, _, _)| *id)
                            .collect(),
                        last_controller: None,
                        actual_cost: u.cost,
                        destruction_score: None,
                        loadout: if version == Some(crate::cooldowns::VERSION) {
                            crate::cooldowns::report_loadout(u.id?, &u.option_ids)
                        } else {
                            bax_core::loadout::price(version, u.id?, &u.option_ids).map(|points| {
                                report::LoadoutStats {
                                    points,
                                    death_cooldown_secs: None,
                                }
                            })
                        },
                        metrics: unit_metrics(u),
                        key: key.clone(),
                        option_ids: u.option_ids.clone(),
                        appearance: unit_catalog::appearance(version, u.id?, &u.option_ids),
                        unit_id: u.id?,
                        spawn_time: u.spawn_time,
                        death_time: end.filter(|_| !refunded),
                        refund_time: refund_in_match(
                            end.filter(|_| refunded),
                            u.spawn_time,
                            info.end_time,
                        ),
                        kills: u.killed_count,
                        damage_dealt: u.total_damage_dealt,
                        refunded,
                        airdropped: u.was_airdropped.unwrap_or(false),
                    })
                })
                .collect(),
            ..PlayerInput::new(pid)
        })
        .collect();
    ReportInput {
        start_time: info.start_time,
        end_time: info.end_time,
        duration_secs: info.total_play_time_in_sec,
        map_id: info.map_id,
        winner: info.winner(),
        alpha_points: info.team_match_points.and_then(|p| p.alpha),
        bravo_points: info.team_match_points.and_then(|p| p.bravo),
        players,
        ..ReportInput::new(id)
    }
}

/// 从长期库读出一场比赛的战报并统计。没有战报时为 `None`。
pub(crate) fn load_view(
    store: &Store,
    id: MatchId,
    replay: &crate::replay::ReplayAnalysis,
) -> Result<Option<MatchReportView>, String> {
    if store.report_cancelled(id).map_err(|e| e.to_string())? {
        return Ok(None);
    }
    let Some(bax_store::IndexedReport {
        report: stored,
        mode,
        units: deployed,
        mut teams,
    }) = store.indexed_report(id).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let info: MatchInfo =
        serde_json::from_str::<bax_batrace::model::MatchReportResponse>(&stored.raw)
            .map_err(|e| format!("战报无法解析：{e}"))?
            .match_info
            .ok_or_else(|| "战报是空的".to_owned())?;

    let record = store.match_record(id).map_err(|e| e.to_string())?;
    let roster = store.match_players(id).map_err(|e| e.to_string())?;
    // 名单和摘要可能来自同局不同次写入。三处证据中任一明确观战均保留；
    // 参赛者按索引队伍、日志名单、日志摘要顺序补齐缺失数据。
    for member in &roster {
        if let Some(team) = merged_team(member.team, teams.get(&member.player).copied()) {
            teams.insert(member.player, team);
        }
    }
    let self_id = record.as_ref().and_then(|m| m.self_id);
    let self_team = merged_team(
        record.as_ref().and_then(|m| m.self_team),
        self_id.and_then(|id| teams.get(&id).copied()),
    );
    if let (Some(id), Some(team)) = (self_id, self_team) {
        teams.insert(id, team);
    }
    let mut spectators: BTreeMap<_, _> = info
        .players()
        .filter(|(id, _)| teams.get(id) == Some(&Team::Spectators))
        .map(|(id, p)| (id, p.name.clone()))
        .collect();
    for p in roster
        .iter()
        .filter(|p| teams.get(&p.player) == Some(&Team::Spectators))
    {
        let name = spectators.entry(p.player).or_default();
        if name.is_none() {
            *name = p.log_name.clone();
        }
    }
    let mut ai_players = [0; 2];
    for (key, player) in &info.data {
        if player
            .id
            .or_else(|| key.parse().ok())
            .is_some_and(|id| id < 0)
        {
            match player.team() {
                Some(Team::Alpha) => ai_players[0] += 1,
                Some(Team::Bravo) => ai_players[1] += 1,
                _ => {}
            }
        }
    }

    let mut view = MatchReportView {
        is_draw: info.winner_team == Some(101) && info.victory_level == Some(40),
        match_id: id,
        mode,
        spectators: spectators
            .into_iter()
            .map(|(id, name)| ReportSpectator { id, name })
            .collect(),
        ai_players,
        specs: BTreeMap::new(),
        analysis: None,
        supply: Vec::new(),
        map: record.as_ref().and_then(|m| m.map.clone()),
        self_id,
        self_team,
        fetched_at: stored.fetched_at,
    };
    if !matches!(mode, crate::MatchMode::Ranked | crate::MatchMode::Custom) {
        return Ok(Some(view));
    }
    let version = replay.game_version.as_deref().or_else(|| {
        record
            .as_ref()
            .and_then(|record| record.game_version.as_deref())
    });
    let kinds = unit_catalog::kinds(version);
    let mut input = report_input(id, &info, version, &teams);
    let online = crate::replay::cached_unit_values(store, id)?;
    let match_end = input.end_time.filter(|&t| t > 0);
    for p in &mut input.players {
        for u in &mut p.units {
            if let Ok(key) = u.key.parse::<i64>() {
                let mut matches = [&replay.units, &online]
                    .into_iter()
                    .filter_map(|values| values.get(&key))
                    .filter(|v| v.unit_id == u.unit_id);
                u.actual_cost = matches.clone().find_map(|v| v.cost).or(u.actual_cost);
                u.destruction_score = matches.clone().find_map(|v| v.destruction_score);
                if u.refunded {
                    u.refund_time = u.refund_time.or_else(|| {
                        matches
                            .find_map(|v| refund_in_match(v.refund_time, u.spawn_time, match_end))
                    });
                } else {
                    u.death_time = matches.find_map(|v| v.death_time).or(u.death_time);
                }
            }
            if let Some(changes) = replay.lifetimes.controllers(&u.key, u.unit_id, p.id) {
                for &recipient in changes {
                    if recipient != p.id && !u.transfer_recipients.contains(&recipient) {
                        u.transfer_recipients.push(recipient);
                    }
                }
                u.last_controller = changes.last().copied();
            }
            if u.refunded
                && u.refund_time.is_none()
                && let (Some(spawn), Some(seconds)) = (
                    u.spawn_time.filter(|&s| s > 0),
                    replay.lifetimes.duration(&u.key, u.unit_id),
                )
            {
                u.refund_time = spawn
                    .checked_add(seconds)
                    .filter(|&at| match_end.is_none_or(|end| at <= end));
            }
        }
    }
    input.players.retain(|p| p.team != Some(Team::Spectators));
    if mode == crate::MatchMode::Ranked {
        view.specs = input
            .players
            .iter()
            .filter_map(|p| {
                Some((
                    p.id,
                    crate::specs::infer(deployed.get(&p.id)?, version)?
                        .into_iter()
                        .map(|id| crate::specs::entry(vec![id], 1))
                        .collect(),
                ))
            })
            .collect();
    }
    let mut analysis = report::analyze(&input, kinds);
    // 战报里没有名字的，用档案或日志里的名字补上
    for p in &mut analysis.players {
        if p.name.is_none()
            && let Ok(Some(record)) = store.player(p.id)
        {
            p.name = record.display_name().map(str::to_owned);
        }
    }
    view.supply = supply::consumption(&info, &analysis, kinds, version);
    view.analysis = Some(analysis);
    Ok(Some(view))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dlc4_map_names_match_the_replay_ids() {
        assert_eq!(map_name(Some(26), None).as_deref(), Some("核动力列宁号"));
        assert_eq!(map_name(Some(30), None).as_deref(), Some("塔林要塞"));
    }

    const REPORT: &str = include_str!("../../../fixtures/batrace/match_report.json");

    #[test]
    fn an_unversioned_archive_gets_offline_metadata_but_no_catalog_price() {
        let mut store = Store::open_in_memory().expect("库");
        let raw = r#"{"matchInfo":{"Data":{"11":{"UnitData":{"a":{"Id":3}}},"22":{"TeamId":1}}}}"#;
        store
            .save_report(
                MatchId(70),
                raw,
                Default::default(),
                Timestamp::from_secs(50),
            )
            .expect("归档");
        let view = load_view(&store, MatchId(70), &Default::default())
            .expect("读取")
            .expect("战报");
        let analysis = view.analysis.expect("多人战报");
        assert_eq!(analysis.unit_names[&3], "BMP-3");
        let player = analysis
            .players
            .iter()
            .find(|p| p.id == PlayerId(11))
            .expect("玩家 11");
        assert_eq!(player.composition[0].class, report::UnitClass::Ifv);
        assert_eq!(player.composition[0].value, 0);
    }

    #[test]
    fn archived_estimates_use_the_replay_version_and_keep_recorded_costs() {
        let mut store = Store::open_in_memory().expect("库");
        let raw = r#"{"matchInfo":{"Data":{"11":{"UnitData":{"a":{"Id":20},"b":{"Id":20,"Cost":37}}},"22":{"TeamId":1}}}}"#;
        let id = MatchId(71);
        store
            .save_report(id, raw, Default::default(), Timestamp::from_secs(50))
            .expect("归档");
        let deployed_value = |version: &str| {
            let replay = crate::replay::ReplayAnalysis {
                game_version: Some(version.into()),
                ..Default::default()
            };
            let analysis = load_view(&store, id, &replay)
                .expect("读取")
                .expect("战报")
                .analysis
                .expect("多人战报");
            analysis
                .players
                .iter()
                .find(|p| p.id == PlayerId(11))
                .expect("玩家 11")
                .composition[0]
                .value
        };
        assert_eq!(deployed_value("1.1.0.2"), 137);
        assert_eq!(deployed_value("1.3.0"), 147);
        assert_eq!(deployed_value("1.3.1"), 37);
    }

    #[test]
    fn report_end_times_distinguish_refunds_deaths_and_missing_values() {
        let info = serde_json::from_value(
            serde_json::json!({"EndTime":140,"Data": {"1": {"UnitData": {
                "10": {"Id":3, "SpawnTime":100, "WasRefunded":true, "DeathTime":120},
                "11": {"Id":3, "SpawnTime":100, "WasRefunded":true, "DeathTime":0},
                "12": {"Id":3, "SpawnTime":100, "WasRefunded":true, "DeathTime":99},
                "13": {"Id":3, "SpawnTime":100, "DeathTime":130},
                "14": {"Id":3, "SpawnTime":100, "WasRefunded":true, "DeathTime":144}
            }}}}),
        )
        .expect("测试战报");
        let input = report_input(
            MatchId(1),
            &info,
            None,
            &[(PlayerId(1), Team::Alpha)].into(),
        );
        let ends: BTreeMap<_, _> = input.players[0]
            .units
            .iter()
            .map(|u| (u.key.as_str(), (u.refund_time, u.death_time)))
            .collect();
        assert_eq!(ends["10"], (Some(120), None));
        assert_eq!(ends["11"], (None, None));
        assert_eq!(ends["12"], (None, None));
        assert_eq!(ends["13"], (None, Some(130)));
        assert_eq!(ends["14"], (None, None));
    }

    #[test]
    fn supplies_follow_the_consumer_even_without_a_spawn_time() {
        let mut store = Store::open_in_memory().expect("库");
        let raw = serde_json::json!({"matchInfo":{"Data":{
            "11":{"TransferredUnits":{"a":{"Id":3}}},
            "22":{"SupplyPointsConsumed":90,"SupplyPointsConsumedFromAllies":15,
                  "SupplyPointsConsumedByAllies":12,"UnitData":{
                      "a":{"Id":3,"TotalSupplyPointsConsumed":60,"KilledCount":3,"WasRefunded":true,
                           "WasAirdropped":true,"BuildingDestroyedCount":2,"TotalDamageReceived":23.75},
                      "b":{"Id":3,"TotalSupplyPointsConsumed":20,"DeathTime":1040,"TotalDamageReceived":-1},
                      "c":{"Id":3,"KilledCount":5}}},
            "33":{"TeamId":1,"UnitData":{"b":{"Id":3,"TotalSupplyPointsConsumed":35}}}
        }}}).to_string();
        store
            .save_report(
                MatchId(77),
                &raw,
                Default::default(),
                Timestamp::from_secs(10),
            )
            .expect("归档");
        let view = load_view(&store, MatchId(77), &Default::default())
            .expect("读取")
            .expect("战报");
        let by_id: BTreeMap<_, _> = view.supply.iter().map(|p| (p.id, p)).collect();
        assert_eq!(by_id.len(), 3);
        assert_eq!((by_id[&11].consumed, by_id[&33].consumed), (0, 35));
        let p = by_id[&22];
        assert_eq!((p.consumed, p.from_allies, p.by_allies), (90, 15, 12));
        let model = p.models.iter().find(|m| m.id == Some(3)).expect("具体型号");
        assert_eq!(model.points, 80);
        let usage = model.activity.as_ref().expect("参与消耗的实例");
        assert_eq!(
            (usage.count, usage.kills, usage.refunded, usage.dead),
            (2, 3, 1, 1)
        );
        assert_eq!(usage.metrics.damage_received, 23.75);
        assert_eq!(
            (
                usage.metrics.buildings,
                usage.metrics.airdropped,
                usage.metrics.supply
            ),
            (2, 1, 80)
        );
        let sender = view
            .analysis
            .as_ref()
            .expect("多人战报")
            .players
            .iter()
            .find(|p| p.id.get() == 22)
            .expect("原出兵者");
        let sent = &sender.units[0];
        assert_eq!(
            (
                sent.count,
                sent.transferred,
                sent.kills,
                sent.refunded,
                sent.metrics.supply
            ),
            (3, 1, 8, 1, 80)
        );
        assert!(
            p.models
                .iter()
                .find(|m| m.id.is_none())
                .expect("未归类")
                .activity
                .is_none()
        );
        assert_eq!(
            p.models
                .iter()
                .find(|m| m.id.is_none())
                .expect("未归类")
                .points,
            10
        );
    }

    #[test]
    fn custom_reports_show_match_details_but_stay_out_of_player_statistics() {
        let mut store = Store::open_in_memory().expect("验证数据");
        let raw = serde_json::json!({"matchInfo": {"Type": 1, "Data": {
            "101": {"Name": "Ash", "TeamId": 0, "SupplyPointsConsumed": 75,
                    "UnitData": {"a": {"Id": 3, "SpawnTime": 100, "TotalSupplyPointsConsumed": 75}}},
            "102": {"Name": "Birch", "TeamId": 1},
            "103": {"Name": "Cedar", "TeamId": 100}
        }}})
        .to_string();
        store
            .save_report(
                MatchId(9_000_001),
                &raw,
                ReportMeta::default(),
                Timestamp::from_secs(1),
            )
            .expect("验证数据");
        let view = load_view(&store, MatchId(9_000_001), &Default::default())
            .expect("验证数据")
            .expect("验证数据");
        assert_eq!(view.mode, crate::MatchMode::Custom);
        let analysis = view.analysis.expect("自定义单场战报");
        assert_eq!(analysis.players.len(), 2);
        assert_eq!(analysis.sorties.len(), 1);
        assert!(view.supply.iter().any(|p| p.id == 101 && p.consumed == 75));
        assert!(view.specs.is_empty());
        assert!(
            store
                .recent_player_units(PlayerId(101), 20)
                .expect("多人样本")
                .is_empty()
        );
        assert_eq!(
            view.spectators,
            vec![ReportSpectator {
                id: PlayerId(103),
                name: Some("Cedar".into())
            }]
        );
    }

    #[test]
    fn pve_reports_count_ai_without_creating_human_players() {
        let mut store = Store::open_in_memory().expect("验证数据");
        let raw = serde_json::json!({"matchInfo": {"Data": {
            "101": {"Name": "Ash"}, "-2": {"Id": -2, "TeamId": 1}, "-3": {"TeamId": 1}
        }}})
        .to_string();
        store
            .save_report(
                MatchId(9_000_002),
                &raw,
                ReportMeta::default(),
                Timestamp::from_secs(1),
            )
            .expect("验证数据");
        let view = load_view(&store, MatchId(9_000_002), &Default::default())
            .expect("验证数据")
            .expect("验证数据");
        assert_eq!(view.mode, crate::MatchMode::Pve);
        assert_eq!(view.ai_players, [0, 2]);
        assert!(view.analysis.is_none() && view.supply.is_empty() && view.specs.is_empty());
    }

    #[test]
    fn cached_option_ids_reach_the_report_without_refetching() {
        let raw = serde_json::json!({"matchInfo": {
            "StartTime": 1000, "TotalPlayTimeInSec": 600,
            "Data": {"101": {"Id": 101, "UnitData": {
                "base": {"Id": 3, "SpawnTime": 1003, "OptionIds": []},
                "upgrade": {"Id": 3, "SpawnTime": 1003, "OptionIds": [471]}
            }}}
        }})
        .to_string();
        let mut store = Store::open_in_memory().expect("库");
        store
            .save_report(
                MatchId(1),
                &raw,
                ReportMeta::default(),
                Timestamp::from_secs(2000),
            )
            .expect("缓存");
        let view = load_view(&store, MatchId(1), &Default::default())
            .expect("解析")
            .expect("战报");
        let analysis = view.analysis.expect("多人战报");
        let units = &analysis.players[0].units;
        assert_eq!(units.len(), 2);
        assert!(units.iter().any(|u| u.unit_name == "BMP-3"));
        assert!(units.iter().any(|u| u.unit_name == "BMP-3M Epokha"));
        assert!(
            analysis
                .sorties
                .iter()
                .any(|u| u.thumbnail.as_deref() == Some("RU_BMP3_EPOKHA-Label.webp"))
        );
    }

    #[test]
    fn the_fixture_report_converts_and_analyzes() {
        let info = serde_json::from_str::<bax_batrace::model::MatchReportResponse>(REPORT)
            .expect("战报")
            .match_info
            .expect("有内容");
        let teams = info
            .players()
            .filter_map(|(id, p)| p.team().map(|t| (id, t)))
            .collect();
        let input = report_input(MatchId(1), &info, None, &teams);
        assert!(!input.players.is_empty());
        let analysis = report::analyze(&input, unit_catalog::kinds(None));
        assert_eq!(analysis.players.len(), input.players.len());
        let sorties: u32 = analysis.players.iter().map(|p| p.sorties).sum();
        let instances: usize = input.players.iter().map(|p| p.units.len()).sum();
        assert_eq!(sorties as usize, instances, "每个实例都算到某个出兵者名下");
    }

    #[test]
    fn a_stored_report_loads_into_a_view() {
        let mut store = Store::open_in_memory().expect("长期库");
        let raw = r#"{"matchInfo":{"Data":{"101":{"UnitData":{"a":{"Id":3,"SpawnTime":100}}}}}}"#;
        let info = serde_json::from_str::<bax_batrace::model::MatchReportResponse>(raw)
            .expect("战报")
            .match_info
            .expect("有内容");
        store
            .save_report(
                MatchId(1),
                raw,
                report_meta(&info),
                Timestamp::from_secs(10),
            )
            .expect("存战报");
        let view = load_view(&store, MatchId(1), &Default::default())
            .expect("读")
            .expect("有战报");
        assert_eq!(view.fetched_at, Timestamp::from_secs(10));
        assert!(
            !view.analysis.expect("多人战报").catalog_complete,
            "版本未知且没有记录价格时成本不完整"
        );

        assert!(
            load_view(&store, MatchId(2), &Default::default())
                .expect("读")
                .is_none()
        );
    }
}
