use super::*;
use bax_core::{Connection, MatchState, Phase, RosterEntry, Team, Timeline};
use bax_store::study::MatchJournal;
use bax_store::{ReportMeta, Store};
use std::cell::Cell;

fn t(i: i64) -> Timestamp {
    Timestamp::from_millis(1_700_000_000_000 + i * 1000)
}
fn local(store: &mut Store, id: u64, me: Option<u64>, side: Team) -> bax_store::Result<()> {
    store.record_match(&MatchState {
        match_id: MatchId(id),
        phase: Phase::Ended,
        connection: Connection::Disconnected,
        rejoined: false,
        map: Some("日志地图".into()),
        scenario: None,
        deck: None,
        game_version: Some("1.3.0".into()),
        early: vec![],
        connecting_names: vec![],
        has_ai: false,
        self_name: None,
        self_id: me.map(PlayerId),
        roster: vec![
            RosterEntry {
                id: PlayerId(me.unwrap_or(31)),
                name: Some("Flint".into()),
                team: side,
            },
            RosterEntry {
                id: PlayerId(42),
                name: Some("Brook".into()),
                team: Team::Alpha,
            },
        ],
        clock: None,
        times: Timeline {
            discovered_at: t(id as i64 + 5000),
            loading_at: None,
            game_room_at: None,
            scenario_loaded_at: None,
            ended_at: None,
            left_at: None,
        },
        end_cause: None,
    })
}
fn remote(
    store: &mut Store,
    id: u64,
    at: Option<Timestamp>,
    winner: Option<Team>,
) -> bax_store::Result<()> {
    store.save_report(MatchId(id),r#"{"matchInfo":{"Data":{
        "31":{"Name":"Flint","TeamId":1,"UnitData":{"a":{"Id":4},"b":{"Id":12}},"OldRating":1510,"NewRating":1521,"Destruction":3,"DestructionScore":700,"Losses":2},
        "42":{"Name":"Brook","TeamId":1},"53":{"Name":"Ford"}
    }}}"#,ReportMeta{start_time:at,duration_secs:Some(600),map_id:Some(5),winner}, t(999))
}
fn never(_: MatchId) -> bool {
    panic!("无录像条件时不应探测")
}
#[test]
fn study_merges_accounts_without_counting_remote_spectators_or_strangers() -> bax_store::Result<()>
{
    let mut db = Store::open_in_memory()?;
    db.set_setting("self.playerId", &PlayerId(31))?;
    local(&mut db, 1, Some(31), Team::Alpha)?;
    remote(&mut db, 1, Some(t(1)), Some(Team::Bravo))?;
    remote(&mut db, 2, None, Some(Team::Alpha))?;
    local(&mut db, 3, Some(31), Team::Spectators)?;
    local(&mut db, 4, Some(91), Team::Alpha)?;
    db.save_report(
        MatchId(5),
        r#"{"matchInfo":{"Data":{"31":{"TeamId":100}}}}"#,
        Default::default(),
        t(5),
    )?;
    db.save_report(
        MatchId(6),
        r#"{"matchInfo":{"Data":{"91":{"TeamId":1},"42":{}}}}"#,
        Default::default(),
        t(6),
    )?;
    let mut cache = StudyCache::default();
    let f = StudyFilter::default().career();
    let index = cache.load(&db, &f)?;
    let summary = index.summary(&f, never);
    assert_eq!(summary.totals.total, 2);
    assert_eq!(summary.filter.account_id, Some(PlayerId(31)));
    assert_eq!(summary.facets.accounts.len(), 2);
    assert_eq!(summary.coverage.total, 2);
    assert_eq!(summary.totals.dated, 1);
    assert_eq!(summary.totals.win_rate, Some(0.5));
    let page = index.page(&summary.filter, 100, 0, never);
    assert_eq!(page.total, 2);
    assert_eq!(page.rows[0].self_team, Some(Team::Bravo));
    assert_eq!(page.rows[0].at, Some(t(1)));
    assert_eq!(page.rows[1].at, None);
    assert_eq!(page.rows[1].outcome, StudyOutcome::Loss);
    assert_eq!(page.rows[1].self_team, Some(Team::Bravo));
    assert_eq!(page.rows[1].map.as_deref(), Some("里加机场"));
    assert!(!page.rows[1].has_local_log);
    let teammate = StudyFilter {
        player: Some(PlayerId(42)),
        relation: Some(Relation::Teammate),
        ..summary.filter.clone()
    };
    assert_eq!(index.page(&teammate, 100, 0, never).total, 2);
    let other = StudyFilter {
        account_id: Some(PlayerId(91)),
        ..f.clone()
    };
    assert_eq!(
        cache.load(&db, &other)?.summary(&other, never).totals.total,
        1
    );
    let stranger = StudyFilter {
        account_id: Some(PlayerId(42)),
        ..f
    };
    assert_eq!(
        cache
            .load(&db, &stranger)?
            .summary(&stranger, never)
            .totals
            .total,
        0
    );
    let all = StudyFilter::default();
    let history = cache.load(&db, &all)?.page(&all, 100, 0, never);
    assert_eq!(history.total, 4);
    assert!(
        history
            .rows
            .iter()
            .any(|r| r.self_team == Some(Team::Spectators))
    );
    Ok(())
}

#[test]
fn study_exact_match_intersects_text_and_does_not_match_a_player_id() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    local(&mut db, 42, Some(31), Team::Bravo)?;
    local(&mut db, 99, Some(31), Team::Bravo)?;
    let mut f: StudyFilter =
        serde_json::from_str(r#"{"matchId":42,"query":"42"}"#).expect("精确比赛号筛选");
    let index = StudyCache::default().load(&db, &f)?;
    let page = index.page(&f, 1, 0, never);
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].match_id, MatchId(42));
    f.query = Some("Brook".into());
    assert_eq!(index.page(&f, 1, 0, never).total, 1);
    f.query = Some("unrelated".into());
    assert_eq!(index.page(&f, 1, 0, never).total, 0);
    f.query = None;
    f.favorite = Some(true);
    assert_eq!(index.page(&f, 1, 0, never).total, 0);
    Ok(())
}

#[test]
fn study_aggregates_before_paging_and_intersects_every_filter() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    for id in 1..=123 {
        local(&mut db, id, Some(31), Team::Bravo)?;
        remote(&mut db, id, Some(t(id as i64)), Some(Team::Bravo))?;
        db.save_match_journal(
            MatchId(id),
            MatchJournal {
                favorite: true,
                note: "开局试验".into(),
                tags: vec!["重点".into()],
                queue: QueueMode::Solo,
                ..Default::default()
            },
        )?;
    }
    let f = StudyFilter {
        account_id: Some(PlayerId(31)),
        from: Some(t(2)),
        to: Some(t(123)),
        mode: Some(MatchMode::Ranked),
        map: Some("里加机场".into()),
        version: Some("1.3.0".into()),
        faction: Some(TeamFaction::Ru),
        specs: Some(vec![8, 12]),
        player: Some(PlayerId(53)),
        relation: Some(Relation::Opponent),
        query: Some("airport".into()),
        outcome: Some(StudyOutcome::Win),
        report: Some(StudyReport::Ready),
        has_replay: Some(true),
        favorite: Some(true),
        tag: Some("重点".into()),
        note: Some("试验".into()),
        queue: Some(QueueMode::Solo),
        ..Default::default()
    };
    let index = StudyCache::default().load(&db, &f)?;
    let calls = Cell::new(0);
    let replay = |_: MatchId| {
        calls.set(calls.get() + 1);
        true
    };
    let StudyPage { total, rows, .. } = index.page(&f, 100, 0, replay);
    assert_eq!(total, 121);
    assert_eq!(rows.len(), 100);
    assert_eq!(calls.get(), 121);
    assert_eq!(rows[0].match_id, MatchId(122));
    assert_eq!(rows[0].duration_ms, Some(600_000));
    let more = index.page(&f, 100, 100, replay);
    assert_eq!(more.rows.len(), 21);
    assert_eq!(more.rows.last().expect("尾页").match_id, MatchId(2));
    let summary = index.summary(&f, replay);
    assert_eq!(summary.maps[0].totals.total, total);
    assert_eq!(summary.teammates[0].id, PlayerId(42));
    assert_eq!(summary.teammates[0].totals.total, total);
    assert_eq!(summary.radar.games, 121);
    assert_eq!(summary.radar.combat, [None, Some(0.), None, None]);
    assert_eq!(summary.radar.preferences, [None; 8]);
    assert_eq!(summary.performance.kills, 363);
    assert_eq!(summary.performance.loss_score_samples, 0);
    assert_eq!(summary.totals.rating_delta, Some(1331.0));
    assert_eq!(summary.totals.peak_rating, Some(1521.0));
    assert_eq!(summary.streaks.longest_win, total);
    assert_eq!(summary.ratings.len(), 121);
    let drill = StudyFilter {
        day: Some(summary.daily[0].key.clone()),
        ..summary.filter
    };
    assert_eq!(
        index.page(&drill, 100, 0, replay).total,
        summary.daily[0].totals.total
    );
    assert_eq!(index.export(&f, replay).len(), 121);
    assert!(index.export(&f, |_| false).is_empty());
    for mismatch in [
        StudyFilter {
            faction: Some(TeamFaction::Us),
            ..f.clone()
        },
        StudyFilter {
            map: Some("日志地图".into()),
            ..f.clone()
        },
        StudyFilter {
            mode: Some(MatchMode::Pve),
            ..f.clone()
        },
        StudyFilter {
            outcome: Some(StudyOutcome::Draw),
            ..f.clone()
        },
        StudyFilter {
            specs: Some(vec![8, 13]),
            ..f.clone()
        },
        StudyFilter {
            version: Some("1.0".into()),
            ..f.clone()
        },
        StudyFilter {
            relation: Some(Relation::Teammate),
            ..f.clone()
        },
        StudyFilter {
            queue: Some(QueueMode::Unknown),
            ..f.clone()
        },
        StudyFilter {
            report: Some(StudyReport::Missing),
            ..f.clone()
        },
        StudyFilter {
            favorite: Some(false),
            ..f.clone()
        },
        StudyFilter {
            tag: Some("待查".into()),
            ..f.clone()
        },
        StudyFilter {
            note: Some("中局".into()),
            ..f.clone()
        },
    ] {
        assert_eq!(index.page(&mismatch, 100, 0, never).total, 0);
    }
    Ok(())
}

#[test]
fn study_frequent_players_are_not_accounts_and_other_connection_commits_refresh()
-> bax_store::Result<()> {
    let temp = tempfile::tempdir().expect("temp");
    let path = temp.path().join("archive.db");
    let mut db = Store::open(&path)?;
    for id in 1..=6 {
        local(&mut db, id, None, Team::Bravo)?;
        remote(&mut db, id, Some(t(1)), Some(Team::Bravo))?;
    }
    let mut reader = StudyReader::open(&path)?;
    let f = StudyFilter::default().career();
    let summary = reader.load(&f)?.summary(&f, never);
    assert!(summary.facets.accounts.is_empty());
    assert_eq!(summary.totals.total, 0);
    db.set_setting("self.playerId", &PlayerId(31))?;
    let summary = reader.load(&f)?.summary(&f, never);
    assert_eq!(summary.totals.wins, 6);
    db.save_match_journal(
        MatchId(3),
        MatchJournal {
            favorite: true,
            ..Default::default()
        },
    )?;
    let filter = StudyFilter {
        favorite: Some(true),
        ..summary.filter
    };
    assert_eq!(
        reader.load(&filter)?.export(&filter, never)[0].match_id,
        MatchId(3)
    );
    db.set_setting("self.playerId", &PlayerId(53))?;
    let next = reader.load(&f)?.summary(&f, never);
    assert_eq!(next.filter.account_id, Some(PlayerId(53)));
    assert_eq!(next.totals.losses, 6);
    Ok(())
}

#[test]
fn study_reuses_rosters_across_ui_writes_journal_edits_and_scope_switches() -> bax_store::Result<()>
{
    let temp = tempfile::tempdir().expect("temp");
    let path = temp.path().join("edits.db");
    let mut writer = Store::open(&path)?;
    writer.set_setting("self.playerId", &PlayerId(31))?;
    local(&mut writer, 1, Some(31), Team::Bravo)?;
    remote(&mut writer, 1, Some(t(1)), Some(Team::Bravo))?;
    remote(&mut writer, 2, Some(t(2)), Some(Team::Alpha))?;
    local(&mut writer, 3, Some(91), Team::Alpha)?;
    writer.save_match_journal(
        MatchId(3),
        MatchJournal {
            tags: vec!["另一账号".into()],
            ..Default::default()
        },
    )?;
    let mut reader = StudyReader::open(&path)?;
    let history = StudyFilter::default();
    let initial = reader.load(&history)?;
    assert_eq!(initial.page(&history, 100, 0, never).total, 3);
    // 保留首份快照，检查未变更名单的实际分配是否复用；避免用毫秒阈值判断性能。
    let roster = |index: &StudyIndex| {
        let old = index
            .records
            .iter()
            .find(|g| g.row.match_id == MatchId(1))
            .expect("保留的比赛");
        assert_eq!(old.members.len(), 3);
        old.members.as_ptr()
    };
    writer.set_setting("ui.fontScale", &130)?;
    let after_ui = reader.load(&history)?;
    assert_eq!(roster(&after_ui), roster(&initial), "修改字号不应重建名单");
    let career = StudyFilter::default().career();
    let mine = reader.load(&career)?;
    assert_eq!(
        roster(&mine),
        roster(&initial),
        "同一账号切换范围应复用名单"
    );
    let summary = mine.summary(&career, never);
    assert_eq!(summary.totals.total, 2);
    assert!(summary.facets.tags.is_empty());
    let saved = writer.save_match_journal(
        MatchId(2),
        MatchJournal {
            favorite: true,
            tags: vec!["回看".into()],
            note: "中局".into(),
            bookmarks: vec![bax_store::study::MatchBookmark {
                at_seconds: 123,
                note: "复盘".into(),
            }],
            ..Default::default()
        },
    )?;
    let filter = StudyFilter {
        favorite: Some(true),
        tag: Some("回看".into()),
        note: Some("中局".into()),
        ..summary.filter
    };
    let edited = reader.load(&filter)?;
    assert_eq!(roster(&edited), roster(&initial), "改笔记不应重建其他比赛");
    let page = edited.page(&filter, 100, 0, never);
    assert_eq!(page.total, 1);
    assert_eq!(page.rows[0].match_id, MatchId(2));
    assert_eq!(page.rows[0].journal, saved);
    assert_eq!(page.facets.tags, ["回看"]);
    assert_eq!(edited.summary(&filter, never).totals.losses, 1);
    assert!(
        mine.export(&filter, never).is_empty(),
        "旧读者应保留自己的快照"
    );
    let back = reader.load(&history)?;
    assert_eq!(roster(&back), roster(&initial));
    assert_eq!(
        back.page(&history, 100, 0, never).facets.tags,
        ["另一账号", "回看"]
    );
    writer.save_match_journal(
        MatchId(2),
        MatchJournal {
            revision: saved.revision,
            ..Default::default()
        },
    )?;
    let cleared = reader.load(&filter)?;
    assert!(cleared.export(&filter, never).is_empty());
    assert!(cleared.summary(&filter, never).facets.tags.is_empty());
    Ok(())
}

#[test]
fn study_new_profiles_only_refresh_games_where_the_player_appears() -> bax_store::Result<()> {
    let temp = tempfile::tempdir().expect("temp");
    let path = temp.path().join("names.db");
    let mut db = Store::open(&path)?;
    db.set_setting("self.playerId", &PlayerId(31))?;
    local(&mut db, 1, Some(31), Team::Alpha)?;
    remote(&mut db, 2, Some(t(2)), Some(Team::Alpha))?;
    let mut reader = StudyReader::open(&path)?;
    let mine = StudyFilter::default().career();
    let named = |name: &str| StudyFilter {
        query: Some(name.into()),
        ..mine.clone()
    };
    let before = reader.load(&mine)?;
    assert_eq!(before.records.len(), 2);
    assert_eq!(before.records[0].row.match_id, MatchId(1));
    db.save_viewed_player(PlayerId(900), "Unrelated", None, None, t(3))?;
    let unrelated = reader.load(&mine)?;
    assert!(unrelated.export(&named("Unrelated"), never).is_empty());
    assert!(Arc::ptr_eq(&unrelated, &before), "无交集的玩家不应重建战绩");

    let mut profile = bax_store::ProfileUpdate {
        id: PlayerId(53),
        name: Some("Sunbeam".into()),
        steam_id: None,
        level: None,
        rating: None,
        rank: None,
        rating_games: None,
        raw_json: "{}".into(),
    };
    db.save_profile(&profile, t(4))?;
    let first = reader.load(&mine)?;
    assert_eq!(
        first.export(&named("sunbeam"), never)[0].match_id,
        MatchId(2)
    );
    assert!(Arc::ptr_eq(&first.records[0], &before.records[0]));
    profile.name = Some("Breeze".into());
    db.save_profile(&profile, t(5))?;
    let renamed = reader.load(&mine)?;
    assert!(renamed.export(&named("sunbeam"), never).is_empty());
    assert_eq!(renamed.export(&named("breeze"), never).len(), 1);
    assert_eq!(renamed.export(&named("ford"), never).len(), 1);
    assert_eq!(first.export(&named("sunbeam"), never).len(), 1);
    assert!(Arc::ptr_eq(&renamed.records[0], &before.records[0]));
    db.save_profile(&profile, t(6))?;
    assert!(Arc::ptr_eq(&reader.load(&mine)?, &renamed));
    Ok(())
}

#[test]
fn study_refreshes_names_matches_queue_roster_reports_and_account_across_connections()
-> bax_store::Result<()> {
    let temp = tempfile::tempdir().expect("temp");
    let path = temp.path().join("changes.db");
    let mut db = Store::open(&path)?;
    let mut reader = StudyReader::open(&path)?;
    db.set_setting("self.playerId", &PlayerId(31))?;
    remote(&mut db, 1, Some(t(1)), Some(Team::Bravo))?;
    let mine = StudyFilter {
        personal: true,
        ..Default::default()
    };
    let named = StudyFilter {
        query: Some("renamed".into()),
        ..mine.clone()
    };
    assert!(reader.load(&named)?.export(&named, never).is_empty());
    db.save_profile(
        &bax_store::ProfileUpdate {
            id: PlayerId(42),
            name: Some("Renamed".into()),
            steam_id: None,
            level: None,
            rating: None,
            rank: None,
            rating_games: None,
            raw_json: "{}".into(),
        },
        t(1),
    )?;
    let base = reader.load(&named)?;
    assert_eq!(base.export(&named, never).len(), 1);
    local(&mut db, 2, Some(31), Team::Bravo)?;
    let inserted = reader.load(&mine)?;
    let rows = inserted.export(&mine, never);
    assert_eq!(rows.len(), 2);
    assert_eq!((rows[0].match_id, rows[0].won), (MatchId(2), None));
    assert_eq!(
        inserted.records[1].members.as_ptr(),
        base.records[0].members.as_ptr(),
        "新增日志应复用既有战报"
    );
    db.request_report(MatchId(2), t(2))?;
    let pending = StudyFilter {
        report: Some(StudyReport::Pending),
        ..mine.clone()
    };
    assert_eq!(
        reader.load(&pending)?.export(&pending, never)[0].match_id,
        MatchId(2)
    );
    remote(&mut db, 2, Some(t(0)), Some(Team::Alpha))?;
    let archived = reader.load(&mine)?;
    assert!(archived.export(&pending, never).is_empty());
    let rows = archived.export(&mine, never);
    assert_eq!((rows[1].match_id, rows[1].won), (MatchId(2), Some(false)));
    assert_eq!(rows[1].players, 3);
    assert_eq!(rows[1].specs, [8, 12]);
    local(&mut db, 2, None, Team::Spectators)?;
    let observed = reader.load(&mine)?;
    assert_eq!(observed.export(&mine, never).len(), 1);
    db.save_report(
        MatchId(1),
        r#"{"matchInfo":{"Data":{"91":{"TeamId":1}}}}"#,
        Default::default(),
        t(3),
    )?;
    assert!(reader.load(&mine)?.export(&mine, never).is_empty());
    db.set_setting("self.playerId", &PlayerId(91))?;
    let switched = reader.load(&mine)?.page(&mine, 100, 0, never);
    assert_eq!(switched.filter.account_id, Some(PlayerId(91)));
    assert_eq!(switched.total, 1);
    assert_eq!(switched.rows[0].self_id, Some(PlayerId(91)));
    let explicit = StudyFilter {
        account_id: Some(PlayerId(91)),
        ..mine.clone()
    };
    db.remove_setting("self.playerId")?;
    assert!(reader.load(&explicit)?.export(&explicit, never).is_empty());
    assert!(reader.load(&mine)?.export(&mine, never).is_empty());
    Ok(())
}

#[test]
fn study_refresh_after_many_edits_and_reopening_a_writer_keeps_the_first_change()
-> bax_store::Result<()> {
    let temp = tempfile::tempdir().expect("temp");
    let path = temp.path().join("many.db");
    let mut db = Store::open(&path)?;
    local(&mut db, 1, Some(31), Team::Bravo)?;
    let f = StudyFilter {
        favorite: Some(true),
        ..Default::default()
    };
    let mut reader = StudyReader::open(&path)?;
    assert!(reader.load(&f)?.export(&f, never).is_empty());
    db.save_match_journal(
        MatchId(1),
        MatchJournal {
            favorite: true,
            ..Default::default()
        },
    )?;
    drop(db);
    let mut writer = Store::open(&path)?;
    for id in 2..=600 {
        writer.request_report(MatchId(id), t(1))?;
    }
    assert_eq!(reader.load(&f)?.export(&f, never)[0].match_id, MatchId(1));
    assert_eq!(
        StudyReader::open(&path)?.load(&f)?.export(&f, never).len(),
        1
    );
    Ok(())
}

#[test]
fn study_separates_draw_unknown_and_zero_with_coverage_and_streaks() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    local(&mut db, 1, Some(31), Team::Bravo)?;
    local(&mut db, 2, Some(31), Team::Bravo)?;
    db.request_report(MatchId(2), t(1))?;
    db.save_report(MatchId(3),r#"{"matchInfo":{"Data":{"31":{"OldRating":1500,"NewRating":1500}},"VictoryLevel":40,"WinnerTeam":101}}"#,
       ReportMeta{start_time:Some(t(3)),..Default::default()},t(10))?;
    db.save_report(
        MatchId(4),
        r#"{"matchInfo":{"Data":{"31":{}},"WinnerTeam":101}}"#,
        ReportMeta {
            start_time: Some(t(4)),
            ..Default::default()
        },
        t(10),
    )?;
    let filter = StudyFilter::default().career();
    let mut cache = StudyCache::default();
    let summary = cache.load(&db, &filter)?.summary(&filter, never);
    assert_eq!((summary.totals.draws, summary.totals.unknown), (1, 1));
    assert_eq!(summary.totals.win_rate, None);
    assert_eq!(summary.totals.rating_delta, Some(0.0));
    assert_eq!(summary.totals.rated, 1);
    assert_eq!(summary.coverage.total, 4);
    assert_eq!(summary.queues[0].key, QueueMode::Unknown);
    assert_eq!(summary.queues[0].totals.total, 2);
    let pending = StudyFilter {
        personal: true,
        report: Some(StudyReport::Pending),
        ..Default::default()
    };
    assert_eq!(
        cache
            .load(&db, &pending)?
            .page(&pending, 100, 0, never)
            .total,
        1
    );
    for id in 5..=8 {
        remote(
            &mut db,
            id,
            Some(t(id as i64)),
            Some(if id == 5 { Team::Bravo } else { Team::Alpha }),
        )?;
    }
    let updated = cache.load(&db, &filter)?.summary(&filter, never);
    assert_eq!(updated.totals.win_rate, Some(0.25));
    assert_eq!(updated.streaks.current, -3);
    assert_eq!(updated.streaks.longest_loss, 3);
    Ok(())
}

#[test]
fn study_mixed_sources_match_the_report_perspective() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    for (id, logged, reported, expected) in [
        (71, Team::Alpha, Some(1), Team::Bravo),
        (72, Team::Bravo, None, Team::Alpha),
        (73, Team::Spectators, Some(1), Team::Spectators),
        (74, Team::Alpha, Some(100), Team::Spectators),
    ] {
        local(&mut db, id, Some(31), logged)?;
        let mut actor = serde_json::json!({"Name":"Flint"});
        if let Some(team) = reported {
            actor["TeamId"] = team.into();
        }
        let raw=serde_json::json!({"matchInfo":{"MapId":5,"Data":{"31":actor,"42":{"TeamId":1},"53":{}}}}).to_string();
        db.save_report(
            MatchId(id),
            &raw,
            ReportMeta {
                map_id: Some(5),
                ..Default::default()
            },
            t(10),
        )?;
        let view = crate::postmatch::load_view(&db, MatchId(id), &Default::default())
            .expect("read")
            .expect("view");
        assert_eq!(view.self_team, Some(expected));

        let analysis = view.analysis.expect("analysis");
        let seat = analysis.players.iter().find(|p| p.id == PlayerId(31));
        assert_eq!(
            seat.and_then(|p| p.team),
            expected.is_playing().then_some(expected)
        );
    }
    let f = StudyFilter {
        personal: true,
        ..Default::default()
    };
    let page = StudyCache::default().load(&db, &f)?.page(&f, 100, 0, never);
    assert_eq!(page.total, 2);
    Ok(())
}

#[test]
fn study_spectator_in_either_log_source_survives_a_partial_second_write() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    for (id, first, second) in [
        (80, Team::Alpha, Team::Spectators),
        (81, Team::Spectators, Team::Alpha),
    ] {
        local(&mut db, id, Some(31), first)?;
        local(&mut db, id, None, second)?;
        remote(&mut db, id, Some(t(100)), Some(Team::Alpha))?;
        let f = StudyFilter {
            mode: Some(MatchMode::Custom),
            ..Default::default()
        }
        .career();
        let summary = StudyCache::default().load(&db, &f)?.summary(&f, never);
        assert_eq!((summary.totals.total, summary.coverage.total), (0, 0));
        let view = crate::postmatch::load_view(&db, MatchId(id), &Default::default())
            .expect("report")
            .expect("view");
        assert_eq!(view.self_team, Some(Team::Spectators));
        assert!(view.spectators.iter().any(|p| p.id == PlayerId(31)));
        assert!(
            view.analysis
                .expect("analysis")
                .players
                .iter()
                .all(|p| p.id != PlayerId(31))
        );
    }
    let history = StudyFilter::default();
    let rows = StudyCache::default()
        .load(&db, &history)?
        .export(&history, never);
    assert_eq!(rows.len(), 2);
    assert!(
        rows.iter()
            .all(|r| r.self_team == Some(Team::Spectators) && r.won.is_none())
    );
    Ok(())
}

#[test]
fn study_null_team_uses_the_log_but_omitted_team_is_alpha() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    for (id, actor, expected) in [
        (82, serde_json::json!({"TeamId":null}), Team::Bravo),
        (83, serde_json::json!({}), Team::Alpha),
    ] {
        local(&mut db, id, Some(31), Team::Bravo)?;
        let raw=serde_json::json!({"matchInfo":{"WinnerTeam":1,"Data":{"31":actor,"42":{"TeamId":1},"53":{"TeamId":null,"SupplyPointsConsumed":25}}}}).to_string();
        db.save_report(
            MatchId(id),
            &raw,
            ReportMeta {
                winner: Some(Team::Bravo),
                ..Default::default()
            },
            t(100),
        )?;
        let f = StudyFilter {
            query: Some(id.to_string()),
            ..Default::default()
        }
        .career();
        let rows = StudyCache::default().load(&db, &f)?.export(&f, never);
        assert_eq!(rows[0].self_team, Some(expected));
        assert_eq!(rows[0].won, Some(expected == Team::Bravo));
        let view = crate::postmatch::load_view(&db, MatchId(id), &Default::default())
            .expect("report")
            .expect("view");
        assert_eq!(view.self_team, Some(expected));
        assert!(
            view.supply.iter().all(|p| p.id != 53),
            "无队伍证据的成员不归入 Alpha"
        );
        let analysis = view.analysis.expect("analysis");
        assert_eq!(
            analysis
                .players
                .iter()
                .find(|p| p.id == PlayerId(53))
                .expect("unknown")
                .team,
            None
        );
        let seat = analysis
            .players
            .iter()
            .find(|p| p.id == PlayerId(31))
            .expect("self");
        assert_eq!(seat.team, Some(expected));
    }
    Ok(())
}

/// cargo test -p bax-engine --lib study_benchmark -- --ignored --nocapture
#[test]
#[ignore = "使用临时库构造 50,000 场战报并测量热读 P95"]
fn study_benchmark() -> bax_store::Result<()> {
    benchmark(&[100, 1000, 10_000, 50_000], false)
}

#[test]
#[ignore = "使用临时万场库测量跨连接反复编辑后的首屏与档案读取"]
fn study_benchmark_edits() -> bax_store::Result<()> {
    benchmark(&[10_000], true)
}

fn benchmark(sizes: &[u32], edits: bool) -> bax_store::Result<()> {
    use std::time::Instant;
    fn p95(n: usize, mut run: impl FnMut()) -> f64 {
        let mut samples = Vec::new();
        for _ in 0..n {
            let start = Instant::now();
            run();
            samples.push(start.elapsed());
        }
        samples.sort();
        samples[(n * 95).div_ceil(100) - 1].as_secs_f64() * 1000.0
    }
    let temp = tempfile::tempdir().expect("temp");
    let path = temp.path().join("sample.db");
    let mut db = Store::open(&path)?;
    let reader = Store::open_read_only(&path)?;
    let mut data = serde_json::Map::new();
    for id in 31..41 {
        data.insert(id.to_string(),serde_json::json!({"Name":format!("Sample-{id}"),"TeamId":id%2,
            "OldRating":1510,"NewRating":1521,"UnitData":{"a":{"Id":4},"b":{"Id":12}},"Destruction":3,"Losses":2}));
    }
    let raw = serde_json::json!({"matchInfo":{"Data":data}}).to_string();
    let mut done = 0;
    for &n in sizes {
        let build = Instant::now();
        for id in done + 1..=n {
            local(&mut db, id.into(), Some(31), Team::Bravo)?;
            db.save_report(
                MatchId(id.into()),
                &raw,
                ReportMeta {
                    start_time: Some(t(i64::from(id) * 1800)),
                    map_id: Some(5),
                    winner: Some(Team::Bravo),
                    duration_secs: Some(1800),
                },
                t(123),
            )?;
        }
        done = n;
        eprintln!("study {n}: fill {:.2} s", build.elapsed().as_secs_f64());
        let f = StudyFilter::default();
        let mut cache = StudyCache::default();
        let start = Instant::now();
        assert_eq!(cache.load(&reader, &f)?.page(&f, 100, 0, never).total, n);
        let cold = start.elapsed().as_secs_f64() * 1000.0;
        let mut page = |offset: u32| {
            let result = cache
                .load(&reader, &f)
                .expect("index")
                .page(&f, 100, offset, never);
            assert_eq!(result.total, n);
            assert_eq!(result.rows.len(), 100);
        };
        let first = p95(40, || page(0));
        let last = p95(40, || page(n - 100));
        let career = StudyFilter::default().career();
        let read = || reader.match_ratings(PlayerId(31)).expect("ratings");
        assert_eq!(read().len(), n as usize);
        let ratings = p95(20, || {
            std::hint::black_box(read());
        });
        if edits {
            let mut scale = 100;
            let ui = p95(20, || {
                scale += 1;
                db.set_setting("ui.fontScale", &scale).expect("write");
                let page = cache
                    .load(&reader, &f)
                    .expect("index")
                    .page(&f, 100, 0, never);
                assert_eq!(page.total, n);
            });
            let mut journal = MatchJournal::default();
            let edit = p95(20, || {
                journal.favorite = !journal.favorite;
                journal.tags = vec!["回看".into()];
                journal = db
                    .save_match_journal(MatchId(1), journal.clone())
                    .expect("edit");
                let filter = StudyFilter {
                    favorite: Some(true),
                    tag: Some("回看".into()),
                    ..Default::default()
                };
                let page = cache
                    .load(&reader, &filter)
                    .expect("index")
                    .page(&filter, 100, 0, never);
                assert_eq!(page.total, u32::from(journal.favorite));
            });
            let mut personal = false;
            let switch = p95(20, || {
                personal = !personal;
                let filter = if personal { &career } else { &f };
                let page = cache
                    .load(&reader, filter)
                    .expect("index")
                    .page(filter, 100, 0, never);
                assert_eq!(page.total, n);
            });
            let profile = p95(20, || {
                assert_eq!(read().len(), n as usize);
                assert_eq!(
                    reader.co_players(PlayerId(31)).expect("co-players").len(),
                    10
                );
            });
            eprintln!(
                "study {n}: P95 ui+page {ui:.2}, journal+filter {edit:.2}, switch {switch:.2}, match_ratings+co_players {profile:.2} ms"
            );
        }
        let mut summary = || {
            let result = cache
                .load(&reader, &career)
                .expect("index")
                .summary(&career, never);
            assert_eq!(result.totals.total, n);
        };
        summary();
        let stats = p95(20, summary);
        eprintln!(
            "study {n}: cold {cold:.2} ms; P95 first {first:.2}, last {last:.2}, career {stats:.2}, match_ratings {ratings:.2} ms"
        );
    }
    Ok(())
}

#[test]
fn career_radar_includes_remote_performance_without_deployment() -> bax_store::Result<()> {
    use bax_core::report::UnitClass;
    let mut db = Store::open_in_memory()?;
    db.set_setting("self.playerId", &PlayerId(31))?;
    let model = |class| {
        *unit_catalog::kinds(None)
            .iter()
            .find(|(_, k)| UnitClass::of(k.category, k.role) == class)
            .expect("catalog contains a unit for the requested class")
            .0
    };
    for (id, seconds, units) in [
        (1, 900, serde_json::json!({})),
        (
            2,
            600,
            serde_json::json!({"a":{"Id":model(UnitClass::Jet),"Cost":100}}),
        ),
        (
            3,
            600,
            serde_json::json!({"a":{"Id":model(UnitClass::Tank),"Cost":300}}),
        ),
    ] {
        let raw = serde_json::json!({"matchInfo":{"Data":{"31":{
            "TeamId":1,"OldRating":1500,"NewRating":1511,"UnitData":units,
            "DestructionScore":100*id,"LossesScore":50,"ObjectivesCaptured":id,"TotalSpawnedUnitScore":900
        },"42":{"TeamId":0}}}});
        db.save_report(
            MatchId(id),
            &raw.to_string(),
            ReportMeta {
                duration_secs: Some(seconds),
                start_time: Some(t(id as i64)),
                ..Default::default()
            },
            t(999),
        )?;
    }
    let f = StudyFilter::default().career();
    let radar = StudyCache::default()
        .load(&db, &f)?
        .summary(&f, never)
        .radar;
    assert_eq!(radar.games, 3);
    assert_eq!(
        (
            radar.destruction_games,
            radar.loss_games,
            radar.efficiency_games
        ),
        (1, 1, 3)
    );
    assert_eq!(radar.combat, [Some(300.), Some(2.), Some(150.), Some(80.)]);
    assert_eq!(radar.preference_games, 2);
    assert_eq!(
        radar.preferences,
        [0., 0., 0., 50., 0., 0., 0., 50.].map(Some)
    );
    Ok(())
}

#[test]
fn study_queue_tracks_search_lobby_and_respects_journal() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    let dir = tempfile::tempdir().expect("temp");
    let path = dir.path().join("Gamelog__test.log");
    let mut log = String::new();
    for (id, member) in [(1, 42), (2, 42), (3, 53), (4, 42), (5, 42), (6, 42)] {
        local(&mut db, id, Some(31), Team::Alpha)?;
        db.set_setting(&format!("log.matchFiles.{id}"), &[&path])?;
        if id != 4 {
            log.push_str("Log: [LOBBY] Enter to lobby (id: 7). Status Pending\n");
        }
        log.push_str(&format!(
            "Log: Incoming client A:B:{member} to lobby (id: 7)\n"
        ));
        if id == 2 {
            log.push_str("Log: Outgoing client A:B:42 exit from lobby (id: 7\n");
        }
        let status = if id == 5 { "Launching" } else { "Searching" };
        let room = if id == 6 { "GameRoom" } else { "WaitingRoom" };
        log.push_str(&format!("Log: Lobby - OnMultiplayerRoomCreated UDP\nLog: Exit lobby (id: 7) and clear state. Last status = {status}\nLog: [NET_ROOM] Network lifecycle | Stage=Game | Action=Entered | RoomType={room} | FightId={id} | Status=WaitClients\n"));
    }
    std::fs::write(path, log).expect("log");
    let mut cache = StudyCache::default();
    cache.queues.dir = Some(dir.path().into());
    let f = StudyFilter::default();
    let index = cache.load(&db, &f)?;
    assert_eq!(index.summary(&f, never).totals.known_queue, 2);
    let solo = StudyFilter {
        queue: Some(QueueMode::Solo),
        ..Default::default()
    };
    assert_eq!(
        index.page(&solo, 100, 0, never).rows[0].match_id,
        MatchId(2)
    );
    db.save_match_journal(
        MatchId(1),
        MatchJournal {
            queue: QueueMode::Solo,
            ..Default::default()
        },
    )?;
    let index = cache.load(&db, &solo)?;
    assert_eq!(index.summary(&solo, never).queues[0].totals.total, 2);
    Ok(())
}

#[test]
fn study_percentiles_compare_filtered_player_means() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    db.set_setting("self.playerId", &PlayerId(31))?;
    for id in 1..=2 {
        local(&mut db, id, Some(31), Team::Bravo)?;
        let data = serde_json::json!({"matchInfo":{"Data":{
            "31":{"TeamId":1,"Destruction":4,"Losses":2,"DestructionScore":600,"LossesScore":300},
            "42":{"TeamId":1,"Destruction":if id == 1 { 2 } else { 6 },"Losses":3,"DestructionScore":400,"LossesScore":500},
            "53":{"TeamId":0,"Destruction":1,"Losses":1,"DestructionScore":200},
            "54":{"TeamId":100}
        }}});
        db.save_report(MatchId(id), &data.to_string(), Default::default(), t(999))?;
    }
    let mut f = StudyFilter {
        personal: true,
        ..Default::default()
    };
    let index = StudyCache::default().load(&db, &f)?;
    let p = index.summary(&f, never).percentiles;
    assert_eq!((p.kills.beaten, p.kills.players), (1, 2));
    assert_eq!((p.losses.beaten, p.losses.players), (1, 2));
    assert_eq!((p.loss_score.beaten, p.loss_score.players), (1, 1));
    assert_eq!((p.value_ratio.beaten, p.value_ratio.players), (1, 1));
    assert_eq!(p.objectives.beaten, 0);
    f.match_id = Some(MatchId(1));
    assert_eq!(index.summary(&f, never).percentiles.kills.beaten, 2);
    Ok(())
}

#[test]
fn study_value_ratio_requires_paired_scores_for_self_and_peers() -> bax_store::Result<()> {
    let mut db = Store::open_in_memory()?;
    db.set_setting("self.playerId", &PlayerId(31))?;
    for id in 1..=4 {
        local(&mut db, id, Some(31), Team::Alpha)?;
        let mine = match id {
            1 => serde_json::json!({"Destruction": 8, "Losses": 3, "DestructionScore": 4000}),
            2 => serde_json::json!({"Destruction": 2, "Losses": 3, "LossesScore": 1000}),
            3 => serde_json::json!({"DestructionScore": 300, "LossesScore": 200}),
            _ => serde_json::json!({"DestructionScore": 100, "LossesScore": 0}),
        };
        let data = serde_json::json!({"matchInfo":{"Data":{
            "31": mine,
            "42":{"DestructionScore":250,"LossesScore":100},
            "53":{"TeamId":1,"Destruction":1,"Losses":1,
                "DestructionScore":if id == 1 {Some(100)} else {None},
                "LossesScore":if id == 2 {Some(200)} else {None}}
        }}});
        db.save_report(
            MatchId(id),
            &data.to_string(),
            ReportMeta {
                start_time: Some(t(id as i64)),
                ..Default::default()
            },
            t(999),
        )?;
    }
    let mut f = StudyFilter {
        personal: true,
        to: Some(t(3)),
        ..Default::default()
    };
    let index = StudyCache::default().load(&db, &f)?;
    let sparse = index.summary(&f, never);
    assert_eq!(sparse.percentiles.value_ratio.players, 0);
    assert_eq!(sparse.performance.value_ratio_samples, 0);
    assert_eq!(sparse.performance.destruction_score, 4000);
    assert_eq!(sparse.performance.loss_score, 1000);
    f.to = None;
    let full = index.summary(&f, never);
    let p = full.performance;
    assert_eq!(
        (
            p.paired_destruction_score,
            p.paired_loss_score,
            p.value_ratio_samples
        ),
        (400, 200, 2)
    );
    let rank = full.percentiles.value_ratio;
    assert_eq!((rank.beaten, rank.players), (0, 1));
    Ok(())
}
