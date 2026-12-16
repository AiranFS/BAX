use super::*;
use bax_store::english_map_name;

impl StudyReport {
    fn matches(self, report: &ReportState) -> bool {
        match self {
            Self::Ready => matches!(report, ReportState::Ready { .. }),
            Self::Missing => !matches!(report, ReportState::Ready { .. } | ReportState::Cancelled),
            Self::Pending => matches!(report, ReportState::Pending { .. }),
            Self::GaveUp => matches!(report, ReportState::GaveUp { .. }),
            Self::None => matches!(report, ReportState::None),
            Self::Cancelled => matches!(report, ReportState::Cancelled),
        }
    }
}

struct Search<'a> {
    filter: &'a StudyFilter,
    query: String,
    id: Option<u64>,
    note: String,
}
impl<'a> Search<'a> {
    fn new(filter: &'a StudyFilter) -> Self {
        let text = |s: &Option<String>| s.as_deref().unwrap_or_default().trim().to_lowercase();
        let query = text(&filter.query);
        Self {
            filter,
            id: query.parse().ok(),
            query,
            note: text(&filter.note),
        }
    }
    fn text_matches(&self, g: &Record) -> bool {
        let contains = |s: &str| s.to_lowercase().contains(&self.query);
        self.query.is_empty()
            || self.id == Some(g.row.match_id.get())
            || [g.row.map.as_deref(), g.log_map.as_deref()]
                .into_iter()
                .flatten()
                .any(|m| contains(m) || contains(english_map_name(m)))
            || g.members.iter().any(|p| {
                self.id == Some(p.id.get())
                    || p.name.as_deref().is_some_and(contains)
                    || p.aliases.iter().any(|n| contains(n))
            })
    }
    fn matches(&self, g: &Record) -> bool {
        let f = self.filter;
        let r = &g.row;
        let j = &r.journal;
        f.match_id.is_none_or(|id| id == r.match_id)
            && f.from.is_none_or(|from| r.at.is_some_and(|at| at >= from))
            && f.to.is_none_or(|to| r.at.is_some_and(|at| at < to))
            && f.day.as_ref().is_none_or(|day| g.day.as_ref() == Some(day))
            && f.map.as_ref().is_none_or(|map| r.map.as_ref() == Some(map))
            && f.version
                .as_ref()
                .is_none_or(|v| r.version.as_ref() == Some(v))
            && f.faction.is_none_or(|side| r.faction == Some(side))
            && f.specs.as_ref().is_none_or(|s| s == &r.specs)
            && f.spec.is_none_or(|id| r.specs.contains(&id))
            && f.outcome.is_none_or(|o| r.outcome == o)
            && f.report.is_none_or(|state| state.matches(&r.report))
            && f.favorite.is_none_or(|flag| flag == j.favorite)
            && f.queue.is_none_or(|queue| r.queue() == queue)
            && f.tag.as_ref().is_none_or(|tag| j.tags.contains(tag))
            && f.has_note
                .is_none_or(|flag| flag != j.note.trim().is_empty())
            && (self.note.is_empty() || j.note.to_lowercase().contains(&self.note))
            && (f.player.is_none() && f.relation.is_none()
                || g.members.iter().any(|m| {
                    f.player.is_none_or(|id| m.id == id)
                        && f.relation.is_none_or(|rel| g.relation(m) == rel)
                }))
            && f.teammate_id.is_none_or(|id| {
                g.members
                    .iter()
                    .any(|m| m.id == id && g.relation(m) == Relation::Teammate)
            })
            && self.text_matches(g)
    }
}

impl StudyIndex {
    pub(super) fn resolved(&self, filter: &StudyFilter) -> StudyFilter {
        StudyFilter {
            personal: self.personal,
            account_id: self.account.filter(|_| self.personal),
            ..filter.clone()
        }
    }

    /// 对同一份记录只运行一次完整筛选。战绩另计其他模式的覆盖，录像探测放在所有廉价条件之后。
    pub(super) fn visit(
        &self,
        filter: &StudyFilter,
        probe: impl Fn(MatchId) -> bool,
        mut coverage: Option<&mut StudyTotals>,
        mut visit: impl FnMut(&Record),
    ) {
        let search = Search::new(filter);
        for record in &self.records {
            let row = &record.row;
            let mode = filter.mode.is_none_or(|m| m == row.mode);
            if (!mode && coverage.is_none()) || !search.matches(record) {
                continue;
            }
            if let Some(wanted) = filter.has_replay {
                let has = row.outcome != StudyOutcome::Cancelled && probe(row.match_id);
                if wanted != has {
                    continue;
                }
            }
            if let Some(totals) = &mut coverage {
                totals.add(row);
            }
            if mode {
                visit(record);
            }
        }
    }

    pub(crate) fn page(
        &self,
        f: &StudyFilter,
        limit: u32,
        offset: u32,
        probe: impl Fn(MatchId) -> bool,
    ) -> StudyPage {
        let mut page = StudyPage {
            filter: self.resolved(f),
            facets: self.facets.clone(),
            ..Default::default()
        };
        self.visit(f, probe, None, |game| {
            if page.totals.total >= offset && page.rows.len() < limit.min(500) as usize {
                page.rows.push(game.row.clone());
            }
            page.totals.add(&game.row);
        });
        page.total = page.totals.total;
        page
    }
    pub(crate) fn export(&self, f: &StudyFilter, probe: impl Fn(MatchId) -> bool) -> Vec<StudyRow> {
        let mut rows = Vec::new();
        self.visit(f, probe, None, |game| rows.push(game.row.clone()));
        rows
    }
}
