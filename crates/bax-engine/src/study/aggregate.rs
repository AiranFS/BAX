use super::*;
use crate::{radar_distribution::PlayerTotals, unit_preferences::CLASSES};
use std::collections::{BTreeMap, HashMap};

impl StudyTotals {
    pub(super) fn add(&mut self, r: &StudyRow) {
        self.total += 1;
        match r.outcome {
            StudyOutcome::Win => self.wins += 1,
            StudyOutcome::Loss => self.losses += 1,
            StudyOutcome::Draw => self.draws += 1,
            StudyOutcome::Cancelled => self.cancelled += 1,
            StudyOutcome::Unknown => self.unknown += 1,
        }
        let decided = self.wins + self.losses;
        self.win_rate = (decided > 0).then(|| f64::from(self.wins) / f64::from(decided));
        self.dated += u32::from(r.at.is_some());
        self.ready += u32::from(matches!(r.report, ReportState::Ready { .. }));
        self.remote_only += u32::from(!r.has_local_log);
        self.performance_samples += u32::from(r.performance.is_some());
        self.identified_specs += u32::from(!r.specs.is_empty());
        self.identified_faction += u32::from(r.faction.is_some());
        self.known_version += u32::from(r.version.is_some());
        self.known_queue += u32::from(r.queue() != QueueMode::Unknown);
        if let Some(delta) = r.rating_delta {
            self.rated += 1;
            *self.rating_delta.get_or_insert(0.0) += delta;
        }
        for rating in [r.rating_before, r.rating_after].into_iter().flatten() {
            self.peak_rating = Some(self.peak_rating.map_or(rating, |peak| peak.max(rating)));
        }
    }
}

impl CareerPerformance {
    fn add(&mut self, p: &bax_store::FightPerformance) {
        self.kills += p.kills;
        self.losses += p.losses;
        self.objectives += p.objectives;
        self.supplied_allies += p.supplied_allies;
        if let Some(v) = p.destruction_score {
            self.destruction_score += v;
            self.destruction_score_samples += 1;
        }
        if let Some(v) = p.loss_score {
            self.loss_score += v;
            self.loss_score_samples += 1;
        }
        if let (Some(destruction), Some(loss)) = (p.destruction_score, p.loss_score) {
            self.paired_destruction_score += destruction;
            self.paired_loss_score += loss;
            self.value_ratio_samples += 1;
        }
        if let Some(v) = p.spawned_score {
            self.spawned_score += v;
            self.spawned_score_samples += 1;
        }
    }
}

impl CareerPerformance {
    fn percentiles(
        &self,
        games: u32,
        peers: &HashMap<PlayerId, (CareerPerformance, u32)>,
    ) -> CareerPercentiles {
        let mean = |sum: i64, n: u32| (n > 0).then(|| sum as f64 / f64::from(n));
        let destruction = |p: &Self, _: u32| mean(p.destruction_score, p.destruction_score_samples);
        let loss = |p: &Self, _: u32| mean(p.loss_score, p.loss_score_samples);
        // 一人一票，平手只计入分母；两种损失取负后同样按越大越好比较。
        let rank = |metric: &dyn Fn(&Self, u32) -> Option<f64>| {
            let mut rank = CareerPercentile::default();
            if let Some(mine) = metric(self, games) {
                for (p, n) in peers.values() {
                    if let Some(other) = metric(p, *n) {
                        rank.players += 1;
                        rank.beaten += u32::from(mine > other);
                    }
                }
            }
            rank
        };
        CareerPercentiles {
            kills: rank(&|p, n| mean(p.kills, n)),
            losses: rank(&|p, n| mean(p.losses, n).map(|v| -v)),
            objectives: rank(&|p, n| mean(p.objectives, n)),
            supplied_allies: rank(&|p, n| mean(p.supplied_allies, n)),
            destruction_score: rank(&destruction),
            loss_score: rank(&|p, n| loss(p, n).map(|v| -v)),
            spawned_score: rank(&|p, _| mean(p.spawned_score, p.spawned_score_samples)),
            value_ratio: rank(&|p, _| {
                (p.paired_loss_score > 0)
                    .then(|| p.paired_destruction_score as f64 / p.paired_loss_score as f64)
            }),
        }
    }
}

impl From<PlayerTotals> for CareerRadar {
    fn from(totals: PlayerTotals) -> Self {
        let combat = totals.combat_means();
        let preference = totals.preference.preference();
        Self {
            combat,
            games: totals.combat_games,
            destruction_games: totals.destruction_games,
            loss_games: totals.loss_games,
            efficiency_games: totals.efficiency_games,
            preference_games: preference.as_ref().map_or(0, |p| p.games),
            preferences: CLASSES.map(|class| preference.as_ref().map(|p| p.percents[&class])),
        }
    }
}

impl CareerStreaks {
    /// 按最早到最近遍历已知日期；平局、取消和未知结果均中断序列。
    fn record(&mut self, outcome: StudyOutcome) {
        self.current = match outcome {
            StudyOutcome::Win => self.current.max(0) + 1,
            StudyOutcome::Loss => self.current.min(0) - 1,
            _ => 0,
        };
        self.longest_win = self.longest_win.max(self.current.max(0) as u32);
        self.longest_loss = self.longest_loss.max(self.current.min(0).unsigned_abs());
    }
}

fn groups<T>(map: BTreeMap<T, StudyTotals>) -> Vec<CareerGroup<T>> {
    map.into_iter()
        .map(|(key, totals)| CareerGroup { key, totals })
        .collect()
}

impl StudyIndex {
    pub(crate) fn summary(
        &self,
        f: &StudyFilter,
        probe: impl Fn(MatchId) -> bool,
    ) -> CareerSummary {
        let mut result = CareerSummary {
            filter: self.resolved(f),
            facets: self.facets.clone(),
            ..Default::default()
        };
        let mut radar = PlayerTotals::default();
        let mut daily = BTreeMap::<_, StudyTotals>::new();
        let mut maps = BTreeMap::<_, StudyTotals>::new();
        let mut versions = BTreeMap::<_, StudyTotals>::new();
        let mut specs = BTreeMap::<_, StudyTotals>::new();
        let mut factions = BTreeMap::<_, StudyTotals>::new();
        let mut queues = BTreeMap::<_, StudyTotals>::new();
        let mut peers = HashMap::<_, (CareerPerformance, u32)>::new();
        let mut teammates = HashMap::new();
        let mut outcomes = Vec::new();
        self.visit(f, probe, Some(&mut result.coverage), |game| {
            let r = &game.row;
            result.totals.add(r);
            if let Some(day) = &game.day {
                daily.entry(day.clone()).or_default().add(r);
                outcomes.push(r.outcome);
                if r.rating_before.is_some() || r.rating_after.is_some() {
                    result.ratings.push(bax_store::MatchRating {
                        match_id: r.match_id,
                        at: r.at,
                        before: r.rating_before,
                        after: r.rating_after,
                    });
                }
            }
            if let Some(map) = &r.map {
                maps.entry(map.clone()).or_default().add(r);
            }
            if let Some(v) = &r.version {
                versions.entry(v.clone()).or_default().add(r);
            }
            if !r.specs.is_empty() {
                specs.entry(r.specs.clone()).or_default().add(r);
            }
            if let Some(side) = r.faction {
                factions.entry(side).or_default().add(r);
            }
            queues.entry(r.queue()).or_default().add(r);
            if let Some(p) = &r.performance {
                result.performance.add(p);
            }
            if r.mode == MatchMode::Ranked {
                if let Some(p) = &r.performance {
                    radar.add_scores(
                        r.duration_ms.map(|ms| ms / 1000),
                        p.destruction_score,
                        p.objectives,
                        p.loss_score,
                        p.spawned_score,
                    );
                }
                radar.preference.add_game(game.class_values.iter().copied());
            }
            for member in &game.members {
                if r.performance.is_some()
                    && Some(member.id) != r.self_id
                    && let Some(p) = &member.performance
                {
                    let (totals, games) = peers.entry(member.id).or_default();
                    totals.add(p);
                    *games += 1;
                }
                if game.relation(member) != Relation::Teammate {
                    continue;
                }
                let teammate = teammates
                    .entry(member.id)
                    .or_insert_with(|| CareerTeammate {
                        id: member.id,
                        name: None,
                        totals: StudyTotals::default(),
                    });
                if teammate.name.is_none() {
                    teammate.name.clone_from(&member.name);
                }
                teammate.totals.add(r);
            }
        });
        for outcome in outcomes.into_iter().rev() {
            result.streaks.record(outcome);
        }
        result.percentiles = result
            .performance
            .percentiles(result.totals.performance_samples, &peers);
        result.radar = radar.into();
        result.ratings.reverse();
        result.daily = groups(daily);
        result.maps = groups(maps);
        result.specs = groups(specs);
        result.versions = groups(versions);
        result.factions = groups(factions);
        result.queues = groups(queues);
        result.teammates = teammates.into_values().collect();
        result
            .teammates
            .sort_unstable_by_key(|t| (std::cmp::Reverse(t.totals.total), t.id));
        result.teammates.truncate(50);
        result
    }
}
