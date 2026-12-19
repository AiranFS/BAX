//! Compact per-match evidence shared by all roster members.
use bax_batrace::model::MatchInfo;
use bax_core::{
    MatchId, PlayerId, Team,
    report::{UnitClass, UnitKind},
};
use chrono::{DateTime, Local};
use serde::Serialize;
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct PlayerLabel {
    pub symbol: String,
    pub detail: String,
    #[serde(rename = "detailEn", skip_serializing_if = "Option::is_none")]
    #[cfg_attr(feature = "ts", ts(optional))]
    pub detail_en: Option<String>,
}
pub(crate) type Labels = BTreeMap<PlayerId, Vec<PlayerLabel>>;
#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) players: BTreeMap<PlayerId, Stats>,
    pub(crate) eligible_for_limits: bool,
    duration: i64,
    pub(crate) start: Option<i64>,
    pub(crate) map: Option<String>,
}
#[derive(Default)]
pub(crate) struct Stats {
    team: Option<Team>,
    kills: i64,
    spawns: usize,
    art: i64,
    wing: i64,
    fuel: i64,
    jet_fuel: i64,
    class_known: bool,
    score: Option<f64>,
    cooldown: Option<crate::cooldowns::Hit>,
}
impl Facts {
    pub(crate) fn ranked(
        m: &MatchInfo,
        catalog: &HashMap<i64, UnitKind>,
        mut eligible_for_limits: bool,
    ) -> Option<Self> {
        if m.match_type.unwrap_or(0) != 0 || m.data.len() != 10 {
            return None;
        }
        let mut players = BTreeMap::new();
        for (id, p) in m.players() {
            eligible_for_limits &= p.deserter != Some(true) && p.transferred_units.is_empty();
            let mut s = Stats {
                team: p.team(),
                spawns: p.unit_data.len(),
                class_known: !p.unit_data.is_empty(),
                score: p
                    .total_spawned_unit_score
                    .map(|v| v as f64 - 0.8 * p.total_refunded_unit_score.unwrap_or(0) as f64),
                ..Default::default()
            };
            for unit in p.unit_data.values() {
                let k = unit.killed_count.unwrap_or(0);
                let fuel = unit.total_supply_points_consumed.unwrap_or(0);
                s.kills += k;
                s.fuel += fuel;
                match unit
                    .id
                    .and_then(|id| catalog.get(&id))
                    .filter(|u| u.category.is_some())
                    .map(|u| UnitClass::of(u.category, u.role))
                {
                    Some(UnitClass::Artillery) => s.art += k,
                    Some(UnitClass::Jet) => {
                        s.wing += k;
                        s.jet_fuel += fuel
                    }
                    None if k > 0 || fuel > 0 => s.class_known = false,
                    _ => {}
                }
            }
            players.insert(id, s);
        }
        if [Team::Alpha, Team::Bravo]
            .into_iter()
            .any(|t| players.values().filter(|s| s.team == Some(t)).count() != 5)
        {
            return None;
        }
        Some(Self {
            players,
            eligible_for_limits,
            duration: m.total_play_time_in_sec.unwrap_or(0),
            start: m.start_time.filter(|t| *t > 0),
            map: crate::postmatch::map_name(m.map_id, None),
        })
    }

    pub(crate) fn apply_cooldowns(&mut self, hits: crate::cooldowns::Hits) {
        for (id, hit) in hits {
            if let Some(p) = self.players.get_mut(&id) {
                p.cooldown = Some(hit);
            }
        }
    }

    fn excess(&self, s: &Stats) -> Option<Description> {
        let cap = 1000.0 + 5.0 * self.duration as f64;
        let real = s.score?;
        if !self.eligible_for_limits
            || self.duration <= 0
            || real <= cap
            || self.players.values().any(|s| s.score.is_none())
            || self
                .players
                .values()
                .filter(|s| s.score.is_some_and(|v| v > cap))
                .count()
                >= 5
        {
            return None;
        }
        Some(Description::new(
            format!("净出兵 {real:.1} / 上限 {cap:.0}"),
            format!("Net deployment {real:.1} / limit {cap:.0}"),
        ))
    }
    fn remote(&self, id: PlayerId, s: &Stats) -> Option<Description> {
        if self.duration < 1500 || !s.class_known || s.kills == 0 {
            return None;
        }
        let weighted = s.art as f64 + 0.7 * s.wing as f64;
        let share = weighted / s.kills as f64;
        if weighted >= 30. && share >= 0.45 {
            return Some(Description::new(
                format!("远程折算击杀 {weighted:.1}，占 {:.0}%", share * 100.),
                format!(
                    "Weighted ranged kills: {weighted:.1} ({:.0}%)",
                    share * 100.
                ),
            ));
        }
        let ratio = s.art as f64 / s.kills as f64;
        if s.kills < 10 || ratio <= 0.4 {
            return None;
        }
        let mut best = 0.0_f64;
        for (_, mate) in self
            .players
            .iter()
            .filter(|(other, p)| **other != id && p.team == s.team)
        {
            if !mate.class_known || mate.kills == 0 {
                return None;
            }
            best = best.max(mate.art as f64 / mate.kills as f64);
        }
        (best <= 0.2 || ratio > 2. * best).then(|| {
            Description::new(
                format!(
                    "炮兵击杀占 {:.0}%，队友最高 {:.0}%",
                    ratio * 100.,
                    best * 100.
                ),
                format!(
                    "Artillery kill share: {:.0}% (highest ally: {:.0}%)",
                    ratio * 100.,
                    best * 100.
                ),
            )
        })
    }
    fn efficiency(&self, id: PlayerId, s: &Stats) -> Option<(f64, f64)> {
        if s.spawns < 5 {
            return None;
        }
        let others = self.players.iter().filter(|(other, _)| **other != id);
        let mut k = 0;
        let mut n = 0;
        for (_, p) in others {
            if p.spawns == 0 {
                return None;
            }
            k += p.kills;
            n += p.spawns
        }
        (k > 0).then(|| (s.kills as f64 / s.spawns as f64, k as f64 / n as f64))
    }
    fn air(&self, s: &Stats) -> Option<f64> {
        let mut total = 0;
        for p in self.players.values().filter(|p| p.team == s.team) {
            if p.spawns == 0 {
                return None;
            }
            total += p.fuel
        }
        (s.class_known && total > 0).then(|| s.jet_fuel as f64 / total as f64)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Member {
    pub id: PlayerId,
    pub side: Option<String>,
    pub enemy: bool,
    pub recent: Vec<MatchId>,
    pub name: String,
}
pub(crate) struct History {
    pub matches: Vec<MatchId>,
    pub first_three_known: bool,
}
/// Keep player names and match data separate from the two authored descriptions.
struct Description {
    zh: String,
    en: String,
}
impl Description {
    fn new(zh: impl Into<String>, en: impl Into<String>) -> Self {
        Self {
            zh: zh.into(),
            en: en.into(),
        }
    }

    fn join(parts: &[Self], separator: &str) -> Self {
        Self::new(
            parts
                .iter()
                .map(|p| p.zh.as_str())
                .collect::<Vec<_>>()
                .join(separator),
            parts
                .iter()
                .map(|p| p.en.as_str())
                .collect::<Vec<_>>()
                .join(separator),
        )
    }
}

fn add(labels: &mut Labels, id: PlayerId, symbol: &str, detail: Description) {
    labels.entry(id).or_default().push(PlayerLabel {
        symbol: symbol.into(),
        detail: format!("仅统计多人对战（5v5）。\n{}", detail.zh),
        detail_en: Some(format!(
            "Based on 5v5 multiplayer matches only.\n{}",
            detail.en
        )),
    })
}

fn with_games(
    mut rule: Description,
    mut games: Vec<(MatchId, &Facts, Description)>,
) -> Description {
    use std::fmt::Write;
    games.sort_by_key(|(id, game, _)| Reverse((game.start, *id)));
    if !games.is_empty() {
        rule.zh.push('\n');
        rule.en.push('\n');
    }
    for (id, game, value) in games {
        let date = game
            .start
            .and_then(|secs| DateTime::from_timestamp(secs, 0))
            .map(|t| t.with_timezone(&Local).format("%m/%d %H:%M").to_string());
        let map = game.map.as_deref();
        for (detail, date_fallback, map, match_label, score) in [
            (
                &mut rule.zh,
                "日期未知",
                map.unwrap_or("地图未知"),
                "对局 ID",
                value.zh,
            ),
            (
                &mut rule.en,
                "Unknown date",
                map.map(bax_store::english_map_name)
                    .unwrap_or("Unknown map"),
                "Match ID",
                value.en,
            ),
        ] {
            let date = date.as_deref().unwrap_or(date_fallback);
            let _ = write!(detail, "\n{date}  {map}  ·  {match_label} {id}");
            if !score.is_empty() {
                detail.push_str("  ·  ");
                detail.push_str(&score);
            }
        }
    }
    rule
}

pub(crate) fn evaluate_roster(
    members: &[Member],
    histories: &BTreeMap<PlayerId, History>,
    facts: &BTreeMap<MatchId, Option<Facts>>,
) -> (Labels, Vec<Vec<PlayerId>>) {
    let mut out = Labels::new();
    let mut air = Vec::new();
    let mut groups = BTreeMap::<Vec<PlayerId>, BTreeSet<MatchId>>::new();
    for member in members {
        let id = member.id;
        let Some(history) = histories.get(&id) else {
            continue;
        };
        let mut remote = vec![];
        let mut eff = vec![];
        let mut jets = vec![];
        let mut scores = vec![];
        let mut cooldowns = vec![];
        for (i, mid) in history.matches.iter().enumerate() {
            let Some(f) = facts.get(mid).and_then(Option::as_ref) else {
                continue;
            };
            let Some(s) = f.players.get(&id) else {
                continue;
            };
            if let Some(v) = f.excess(s) {
                scores.push((*mid, f, v));
            }
            if let Some(hit) = &s.cooldown {
                cooldowns.push((
                    *mid,
                    f,
                    Description::new(hit.detail(false), hit.detail(true)),
                ));
            }
            if let Some(v) = f.remote(id, s) {
                remote.push((*mid, f, v))
            }
            if let Some((mine, base)) = f.efficiency(id, s)
                && mine >= 0.8
                && mine >= 1.6 * base
            {
                eff.push((
                    *mid,
                    f,
                    Description::new(
                        format!("本人 {mine:.2} / 其余九人 {base:.2}"),
                        format!("Player {mine:.2} / other nine {base:.2}"),
                    ),
                ))
            }
            if i < 3
                && let Some(r) = f.air(s)
                && r > 0.4
            {
                let value = format!("{:.1}%", 100. * r);
                jets.push((*mid, f, Description::new(&value, &value)))
            }
            let mates: Vec<_> = members
                .iter()
                .filter(|m| {
                    m.id != id
                        && m.side == member.side
                        && f.players.get(&m.id).is_some_and(|p| p.team == s.team)
                })
                .collect();
            for mask in 1..1usize << mates.len() {
                let mut group = vec![id];
                group.extend(
                    mates
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| mask & (1 << i) != 0)
                        .map(|(_, m)| m.id),
                );
                group.sort();
                groups.entry(group).or_default().insert(*mid);
            }
        }
        if !scores.is_empty() || !cooldowns.is_empty() {
            let mut reasons = Vec::new();
            if !scores.is_empty() {
                let rule = Description::new(
                    "当前版本满编排位出兵分超限：出兵分 − 退款分 × 80% 超过 1000 + 5 × 对局秒数。",
                    "In full 5v5 ranked matches on the current version, deployment points minus 80% of refunds exceeded 1,000 plus five times match duration in seconds.",
                );
                reasons.push(with_games(rule, scores));
            }
            if !cooldowns.is_empty() {
                let rule = format!(
                    "最近最多 15 场有效排位中，当前版本有 {} 场满编对局出现单位冷却超限。单场超限即标「挂」。每场列出提前最多的一次出动。",
                    cooldowns.len()
                );
                reasons.push(with_games(Description::new(rule, format!("Units deployed before their cooldown expired in {} of the last 15 eligible ranked matches, counting only full 5v5 matches on the current version. A single match triggers the flag. Each entry shows the earliest deployment relative to its cooldown.", cooldowns.len())), cooldowns));
            }
            add(&mut out, id, "挂", Description::join(&reasons, "\n\n"));
        }
        if remote.len() >= 3 {
            add(
                &mut out,
                id,
                "远",
                with_games(
                    Description::new(
                        concat!(
                            "疑似透视挂。至少 3 场排位，每场至少 25 分钟。\n",
                            "每场满足以下任一项：\n",
                            "① 折算击杀至少 30，占本人击杀至少 45%。\n",
                            "　 折算击杀 = 炮兵击杀 ＋ 固定翼击杀 × 0.7\n",
                            "② 本人至少 10 杀，炮兵击杀占比超过 40%。\n",
                            "　 同时满足：队友最高炮兵占比不超过 20%，\n",
                            "　 或本人占比超过队友最高值的两倍。",
                        ),
                        "Possible use of map vision cheats. In at least three ranked matches lasting 25 minutes or more, either of these conditions held:\n① At least 30 weighted kills and at least 45% of personal kills, weighting artillery at 1 and fixed-wing at 0.7.\n② At least 10 personal kills, with artillery above 40% of kills and either no ally above 20% artillery kills or more than twice the highest allied share.",
                    ),
                    remote,
                ),
            )
        }
        if eff.len() >= 5 {
            add(
                &mut out,
                id,
                "效",
                with_games(
                    Description::new(
                        concat!(
                            "至少 5 场排位，每场同时满足：\n",
                            "① 派出至少 5 个单位。\n",
                            "② 每单位平均击杀至少 0.8 个敌人，\n",
                            "　 且达到同场其余九人平均值的 1.6 倍。",
                        ),
                        "In at least five ranked matches, the player deployed at least five units and averaged at least 0.8 kills per unit and at least 1.6 times the average of the other nine players.",
                    ),
                    eff,
                ),
            )
        }
        if member.enemy && history.first_three_known && jets.len() == 3 {
            air.push((member, jets))
        }
    }
    let mut cars: Vec<_> = groups
        .into_iter()
        .filter(|(g, ms)| ms.len() >= if g.len() == 5 { 2 } else { 3 })
        .collect();
    cars.sort_by_key(|(g, m)| {
        (
            std::cmp::Reverse(g.len()),
            std::cmp::Reverse(m.len()),
            g.clone(),
        )
    });
    let mut assigned = BTreeSet::new();
    let mut inferred = Vec::new();
    if members.iter().all(|m| m.side.is_none()) {
        for (ids, _) in &cars {
            if ids.iter().all(|id| !assigned.contains(id)) {
                assigned.extend(ids.iter().copied());
                inferred.push(ids.clone());
            }
        }
        return (out, inferred);
    }
    for member in members {
        if let Some((g, ms)) = cars.iter().find(|(g, _)| g.contains(&member.id)) {
            let names = members
                .iter()
                .filter(|m| g.contains(&m.id))
                .map(|m| m.name.as_str())
                .collect::<Vec<_>>()
                .join("\n• ");
            let games = ms
                .iter()
                .filter_map(|id| Some((*id, facts.get(id)?.as_ref()?, Description::new("", ""))))
                .collect();
            add(
                &mut out,
                member.id,
                "车",
                with_games(
                    Description::new(
                        format!(
                            "本局同队，且曾整组同队：\n2–4 人：至少 3 场\n5 人：至少 2 场\n\n疑似 {} 人车队 · 整组同队 {} 场\n• {names}",
                            g.len(),
                            ms.len()
                        ),
                        format!(
                            "On the same team now and in past matches. A group of 2–4 must have played together at least three times, or twice for five players.\n\nPossible party of {} · {} matches together\n• {names}",
                            g.len(),
                            ms.len()
                        ),
                    ),
                    games,
                ),
            );
        }
    }
    for (member, jets) in air {
        if let Some((g, _)) = cars.iter().find(|(g, _)| {
            g.len() >= 3
                && members
                    .iter()
                    .any(|m| m.side == member.side && g.contains(&m.id))
        }) {
            add(
                &mut out,
                member.id,
                "空",
                with_games(
                    Description::new(
                        format!(
                            "最近连续 3 场，本人固定翼飞机每场消耗全队超过 40% 的补给。\n本局敌方有疑似 {} 人车队（至少 3 人）。",
                            g.len()
                        ),
                        format!(
                            "In each of the last three matches, this player’s fixed-wing aircraft consumed more than 40% of team supplies. The opposing team has a possible party of {} (at least three).",
                            g.len()
                        ),
                    ),
                    jets,
                ),
            );
        }
    }
    (out, inferred)
}

#[cfg(test)]
pub(crate) fn evaluate(
    members: &[Member],
    histories: &BTreeMap<PlayerId, History>,
    facts: &BTreeMap<MatchId, Option<Facts>>,
) -> Labels {
    evaluate_roster(members, histories, facts).0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> Facts {
        let players = (1..=10)
            .map(|n| {
                (
                    PlayerId(n),
                    Stats {
                        team: Some(if n <= 5 { Team::Alpha } else { Team::Bravo }),
                        spawns: 10,
                        kills: if n == 1 { 40 } else { 3 },
                        art: if n == 1 { 32 } else { 0 },
                        class_known: true,
                        score: Some(if n == 1 { 10001.0 } else { 1000.0 }),
                        fuel: if n == 1 { 800 } else { 100 },
                        jet_fuel: if n == 1 { 720 } else { 0 },
                        ..Default::default()
                    },
                )
            })
            .collect();
        Facts {
            players,
            eligible_for_limits: true,
            duration: 1800,
            ..Default::default()
        }
    }
    #[test]
    fn evidence_pairs_every_hit_with_its_match_id_in_date_order() {
        let ids = (810001..=810005).map(MatchId).collect::<Vec<_>>();
        let facts = ids
            .iter()
            .enumerate()
            .map(|(i, id)| {
                let mut f = game();
                f.start = Some(1_750_000_000 + i as i64 * 86_400);
                f.map = Some(format!("地图{i}"));
                (*id, Some(f))
            })
            .collect();
        let members: Vec<_> = (1..=3)
            .map(|n| Member {
                id: PlayerId(n),
                side: Some("enemy".to_owned()),
                enemy: true,
                name: format!("玩家{n}"),
                recent: ids.clone(),
            })
            .collect();
        let histories = members
            .iter()
            .map(|m| {
                (
                    m.id,
                    History {
                        matches: ids.iter().rev().copied().collect(),
                        first_three_known: true,
                    },
                )
            })
            .collect();
        let labels = evaluate(&members, &histories, &facts);
        for b in &labels[&PlayerId(1)] {
            let rows: Vec<_> = b
                .detail
                .lines()
                .filter(|line| line.contains("地图"))
                .collect();
            assert_eq!(rows.len(), if b.symbol == "空" { 3 } else { 5 });
            for (line, (i, id)) in rows.iter().zip(ids.iter().enumerate().rev()) {
                assert!(line.contains(&format!("地图{i}  ·  对局 ID {id}")));
            }
        }
        let game = game();
        let description = with_games(
            Description::new("规则", "Rule"),
            vec![(ids[0], &game, Description::new("", ""))],
        );
        assert!(
            description
                .zh
                .contains("日期未知  地图未知  ·  对局 ID 810001")
        );
        assert!(
            description
                .en
                .contains("Unknown date  Unknown map  ·  Match ID 810001")
        );
    }

    #[test]
    fn evidence_uses_the_localized_map_in_each_language() {
        let mut game = game();
        game.map = Some("煤山".into());
        let text = with_games(
            Description::new("规则", "Rule"),
            vec![(MatchId(42), &game, Description::new("", ""))],
        );
        assert!(text.zh.contains("煤山"));
        assert!(text.en.contains("Coal Mountain"));
    }

    #[test]
    fn provisional_parties_require_repeated_same_team_and_do_not_emit_confirmed_labels() {
        let members: Vec<_> = (1..=8)
            .map(|n| Member {
                id: PlayerId(n),
                side: None,
                enemy: false,
                recent: Vec::new(),
                name: n.to_string(),
            })
            .collect();
        let mut facts = BTreeMap::new();
        for n in 1..=3 {
            facts.insert(MatchId(n), Some(game()));
            let histories = members
                .iter()
                .map(|m| {
                    (
                        m.id,
                        History {
                            matches: facts.keys().copied().collect(),
                            first_three_known: false,
                        },
                    )
                })
                .collect();
            let (labels, groups) = evaluate_roster(&members, &histories, &facts);
            let expected: Vec<Vec<PlayerId>> = match n {
                1 => vec![],
                2 => vec![(1..=5).map(PlayerId).collect()],
                _ => vec![
                    (1..=5).map(PlayerId).collect(),
                    (6..=8).map(PlayerId).collect(),
                ],
            };
            assert_eq!(groups, expected);
            assert!(
                labels
                    .values()
                    .flatten()
                    .all(|l| l.symbol != "车" && l.symbol != "空")
            );
        }
    }

    #[test]
    fn thresholds_use_distinct_matches_and_the_historical_team() {
        let ids = (1..=5).map(MatchId).collect::<Vec<_>>();
        let facts = ids.iter().map(|id| (*id, Some(game()))).collect();
        let members = (1..=3)
            .map(|n| Member {
                id: PlayerId(n),
                side: Some("enemy".into()),
                enemy: true,
                recent: ids.clone(),
                name: n.to_string(),
            })
            .collect::<Vec<_>>();
        let mut histories = members
            .iter()
            .map(|m| {
                (
                    m.id,
                    History {
                        matches: ids.clone(),
                        first_three_known: true,
                    },
                )
            })
            .collect();
        let symbols = |out: Labels| {
            out[&PlayerId(1)]
                .iter()
                .map(|b| b.symbol.as_str())
                .collect::<String>()
        };
        assert_eq!(
            symbols(evaluate(&members, &histories, &facts)),
            "挂远效车空"
        );
        histories
            .get_mut(&PlayerId(1))
            .expect("history")
            .matches
            .truncate(4);
        histories
            .get_mut(&PlayerId(1))
            .expect("history")
            .first_three_known = false;
        assert_eq!(symbols(evaluate(&members, &histories, &facts)), "挂远车");
        let mut split = members;
        split[2].side = Some("friendly".into());
        let result = evaluate(&split, &histories, &facts);
        assert!(
            result[&PlayerId(1)]
                .iter()
                .any(|b| b.symbol == "车" && b.detail.contains("2 人"))
        );
        assert!(!result.contains_key(&PlayerId(3)));
    }
    #[test]
    fn mixed_score_evidence_and_distinct_cd_games() {
        let id = PlayerId(1);
        let member = Member {
            id,
            side: None,
            enemy: true,
            recent: vec![],
            name: "演示".into(),
        };
        let ids: Vec<_> = (1..=3).map(MatchId).collect();
        let histories = [(
            id,
            History {
                matches: ids.clone(),
                first_three_known: true,
            },
        )]
        .into();
        let mut facts: BTreeMap<_, _> = ids.iter().map(|mid| (*mid, Some(game()))).collect();
        let label = |facts: &BTreeMap<_, _>| {
            evaluate(std::slice::from_ref(&member), &histories, facts)[&id][0].clone()
        };
        for f in facts.values_mut().flatten() {
            f.eligible_for_limits = false;
        }
        assert!(
            evaluate(std::slice::from_ref(&member), &histories, &facts)
                .get(&id)
                .is_none_or(|labels| labels
                    .iter()
                    .all(|l| !matches!(l.symbol.as_str(), "疑" | "挂")))
        );
        facts
            .get_mut(&ids[1])
            .expect("valid test fixture")
            .as_mut()
            .expect("valid test fixture")
            .eligible_for_limits = true;
        let badge = label(&facts);
        assert_eq!(badge.symbol, "挂");
        assert!(badge.detail.contains("对局 ID 2"));
        assert!(!badge.detail.contains("对局 ID 1"));
        assert!(!badge.detail.contains("对局 ID 3"));
        for f in facts.values_mut().flatten() {
            f.eligible_for_limits = true;
            f.players.get_mut(&id).expect("valid test fixture").score = Some(0.0);
        }
        for (i, mid) in ids.iter().enumerate() {
            facts
                .get_mut(mid)
                .expect("valid test fixture")
                .as_mut()
                .expect("valid test fixture")
                .players
                .get_mut(&id)
                .expect("valid test fixture")
                .cooldown = Some(crate::cooldowns::Hit {
                unit: 391,
                capacity: 2,
                spawn: 300,
                earliest: 400,
            });
            let badge = label(&facts);
            assert_eq!(badge.symbol, "挂");
            assert!(badge.detail.contains(&format!("有 {} 场", i + 1)));
        }
    }
    #[test]
    fn crowd_boundary_and_missing_team_stats_suppress_alerts() {
        let mut f = game();
        for id in 2..=5 {
            f.players.get_mut(&PlayerId(id)).expect("player").score = Some(10001.0);
        }
        assert!(f.excess(&f.players[&PlayerId(1)]).is_none());
        let mut f = game();
        let me = f.players.get_mut(&PlayerId(1)).expect("player");
        me.score = Some(10000.0);
        me.kills = 2;
        me.art = 1;
        assert!(f.excess(&f.players[&PlayerId(1)]).is_none());
        assert!(f.remote(PlayerId(1), &f.players[&PlayerId(1)]).is_none());
        let me = f.players.get_mut(&PlayerId(1)).expect("player");
        me.kills = 11;
        me.art = 6;
        assert!(f.remote(PlayerId(1), &f.players[&PlayerId(1)]).is_some());
        f.players.get_mut(&PlayerId(2)).expect("player").class_known = false;
        assert!(f.remote(PlayerId(1), &f.players[&PlayerId(1)]).is_none());
    }
}

#[cfg(test)]
mod replay;
