//! 比赛研究：只在归档或迁移时从原文补齐平局和 ELO，阅读路径使用索引。
mod projection;
use crate::Store;
use crate::{Result, StoreError, store::id_to_db};
use bax_core::MatchId;
pub use projection::{StudyCursor, StudyGame, StudyMember, StudySnapshot, merged_team};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub enum QueueMode {
    #[default]
    Unknown,
    Solo,
    Party,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchBookmark {
    pub at_seconds: u32,
    pub note: String,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
pub struct MatchJournal {
    pub revision: u32,
    pub favorite: bool,
    pub tags: Vec<String>,
    pub note: String,
    pub queue: QueueMode,
    pub bookmarks: Vec<MatchBookmark>,
}

const DRAW: &str = concat!(
    "UPDATE report_modes SET is_draw=(SELECT ",
    include_str!("reports/is-draw.sql"),
    " FROM match_reports r WHERE r.match_id=?1) WHERE match_id=?1"
);
const RATINGS: &str = include_str!("study/index-ratings.sql");

pub(crate) fn index_report(conn: &Connection, id: i64, raw: &str) -> Result<()> {
    conn.prepare_cached(DRAW)?.execute([id])?;
    conn.prepare_cached(RATINGS)?.execute(params![id, raw])?;
    Ok(())
}

pub(crate) fn backfill(conn: &Connection) -> Result<()> {
    let mut stmt = conn.prepare("SELECT match_id,raw FROM match_reports")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        index_report(
            conn,
            row.get(0)?,
            row.get_ref(1)?
                .as_str()
                .map_err(|e| StoreError::Corrupt(e.to_string()))?,
        )?;
    }
    Ok(())
}

/// v19：与业务表同一事务提交；NULL 表示改名等影响多场的变更。
/// 账号名称回退和 self.playerId 由读者在 data_version 变化时重新核实。
pub(crate) fn install_tracking(conn: &Connection) -> Result<()> {
    for table in [
        "matches",
        "match_players",
        "match_reports",
        "report_modes",
        "report_player_units",
        "report_queue",
        "match_journals",
    ] {
        let id = if table == "matches" { "id" } else { "match_id" };
        // 单位价格缓存批量回填只改 model_values，不参与战绩投影。
        let columns = if table == "report_player_units" {
            "OF match_id,player_id,start_time,unit_ids,team_id,rating_delta,report_name,
             kills,losses,objectives,supplied_allies,spawned_score,destruction_score,
             loss_score,rating_before,rating_after"
        } else {
            ""
        };
        conn.execute_batch(&format!(
            "CREATE TRIGGER study_{table}_insert AFTER INSERT ON {table}
             BEGIN INSERT INTO study_changes(match_id) VALUES (NEW.{id}); END;
             CREATE TRIGGER study_{table}_delete AFTER DELETE ON {table}
             BEGIN INSERT INTO study_changes(match_id) VALUES (OLD.{id}); END;
             CREATE TRIGGER study_{table}_update AFTER UPDATE {columns} ON {table}
             BEGIN INSERT INTO study_changes(match_id)
                 VALUES (CASE WHEN OLD.{id}=NEW.{id} THEN NEW.{id} END); END;"
        ))?;
    }
    conn.execute_batch(
        "CREATE TRIGGER study_players_insert AFTER INSERT ON players WHEN NEW.name IS NOT NULL
         BEGIN INSERT INTO study_changes(match_id) VALUES (NULL); END;
         CREATE TRIGGER study_players_delete AFTER DELETE ON players WHEN OLD.name IS NOT NULL
         BEGIN INSERT INTO study_changes(match_id) VALUES (NULL); END;
         CREATE TRIGGER study_players_update AFTER UPDATE ON players
         WHEN NEW.name IS NOT OLD.name OR NEW.id<>OLD.id
         BEGIN INSERT INTO study_changes(match_id) VALUES (NULL); END;",
    )?;
    Ok(())
}

fn decode(raw: &str) -> Result<MatchJournal> {
    serde_json::from_str(raw).map_err(|e| StoreError::Corrupt(e.to_string()))
}

impl Store {
    pub fn match_journal(&self, id: MatchId) -> Result<MatchJournal> {
        self.conn
            .query_row(
                "SELECT body FROM match_journals WHERE match_id=?1",
                [id_to_db(id.get())],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .as_deref()
            .map(decode)
            .transpose()
            .map(Option::unwrap_or_default)
    }

    /// 允许未记入本机日志的独立战报同样保存书签。写锁内比较版本，跨窗口过期提交不覆盖。
    pub fn save_match_journal(
        &mut self,
        id: MatchId,
        mut journal: MatchJournal,
    ) -> Result<MatchJournal> {
        let tx = rusqlite::Transaction::new_unchecked(
            &self.conn,
            rusqlite::TransactionBehavior::Immediate,
        )?;
        let old = self.match_journal(id)?;
        let expected = journal.revision;
        journal.revision = old.revision;
        if journal == old {
            return Ok(old);
        }
        if expected != old.revision {
            return Err(StoreError::JournalConflict);
        }
        journal.revision = old
            .revision
            .checked_add(1)
            .ok_or(StoreError::JournalConflict)?;
        let raw =
            serde_json::to_string(&journal).map_err(|e| StoreError::Corrupt(e.to_string()))?;
        tx.execute(
            "INSERT INTO match_journals(match_id,body) VALUES (?1,?2)
                   ON CONFLICT(match_id) DO UPDATE SET body=excluded.body",
            params![id_to_db(id.get()), raw],
        )?;
        tx.commit()?;
        Ok(journal)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ReportMeta, db, store::MIGRATIONS};
    use bax_core::{PlayerId, Team, Timestamp};

    #[test]
    fn study_unattributed_team_is_not_evidence_for_any_account() -> crate::Result<()> {
        let mut db = Store::open_in_memory()?;
        db.set_setting("self.playerId", &PlayerId(31))?;
        db.conn.execute(
            "INSERT INTO matches(id,discovered_at,phase,self_team) VALUES (799,1,'ended','alpha')",
            [],
        )?;
        assert!(
            db.study_snapshot(Some(PlayerId(31)), true)?
                .games
                .is_empty()
        );
        assert_eq!(db.study_snapshot(None, false)?.games.len(), 1);
        Ok(())
    }

    #[test]
    fn study_v18_upgrade_tracks_committed_changes_in_a_bounded_window() -> crate::Result<()> {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("tracking.db");
        {
            let old = db::open(Some(&path), &MIGRATIONS[..18], false)?;
            old.execute("INSERT INTO matches(id,discovered_at,phase,self_id,self_team) VALUES(7,1,'ended',31,'alpha')", [])?;
        }
        let mut writer = Store::open(&path)?;
        let reader = Store::open_read_only(&path)?;
        assert!(db::backup_path(&path, 18).is_file());
        let count = || {
            reader
                .conn
                .query_row("SELECT COUNT(*) FROM study_changes", [], |r| {
                    r.get::<_, i64>(0)
                })
        };
        writer.set_setting("ui.zoom", &130)?;
        {
            let tx = writer.conn.transaction()?;
            tx.execute("UPDATE matches SET map='新地图' WHERE id=7", [])?;
            tx.rollback()?;
        }
        assert_eq!(count()?, 0);
        for id in 8..=607 {
            writer.request_report(MatchId(id), Timestamp::from_secs(1))?;
        }
        assert!((1..=256).contains(&count()?));
        assert_eq!(reader.study_snapshot(None, true)?.games[0].id, MatchId(7));
        Ok(())
    }

    #[test]
    fn study_single_edit_avoids_full_table_scans_and_ignores_unit_price_updates()
    -> crate::Result<()> {
        let mut db = Store::open_in_memory()?;
        db.conn.execute_batch(
            "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<100)
             INSERT INTO matches(id, discovered_at, phase, self_id) SELECT n,n,'ended',31 FROM ids;
             INSERT INTO match_reports(match_id,raw,fetched_at) SELECT id,'{}',1 FROM matches;
             INSERT INTO report_modes(match_id,raw_mode) SELECT id,'ranked' FROM matches;
             INSERT INTO report_player_units(match_id,player_id,unit_ids,team_id)
             SELECT id,31,'[]',1 FROM matches;",
        )?;
        let seq = |s: &Store| {
            s.conn
                .query_row("SELECT MAX(seq) FROM study_changes", [], |r| {
                    r.get::<_, i64>(0)
                })
        };
        let before = seq(&db)?;
        db.save_match_journal(
            MatchId(7),
            MatchJournal {
                favorite: true,
                ..Default::default()
            },
        )?;
        let mut stmt = db.conn.prepare(include_str!("study/select-games.sql"))?;
        let ids = stmt
            .query_map(params![31, false, before], |row| row.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert_eq!(ids, [7]);
        assert_eq!(stmt.get_status(rusqlite::StatementStatus::FullscanStep), 0);
        let after = seq(&db)?;
        db.conn
            .execute("UPDATE report_player_units SET model_values='{}'", [])?;
        assert_eq!(seq(&db)?, after);
        Ok(())
    }

    #[test]
    fn study_ranked_mode_lookup_does_not_walk_each_logged_player() -> crate::Result<()> {
        let db = Store::open_in_memory()?;
        db.conn.execute_batch(
            "INSERT INTO matches(id,discovered_at,phase) VALUES (1,1,'ended');
             INSERT INTO match_reports(match_id,raw,fetched_at) VALUES(1,'{}',1);
             INSERT INTO report_modes(match_id,raw_mode) VALUES(1,'ranked');",
        )?;
        let steps = || -> crate::Result<i32> {
            let mut stmt = db
                .conn
                .prepare("SELECT mode FROM classified_reports WHERE match_id=1")?;
            let mode: String = stmt.query_row([], |r| r.get(0))?;
            assert_eq!(mode, "ranked");
            Ok(stmt.get_status(rusqlite::StatementStatus::VmStep))
        };
        let empty = steps()?;
        db.conn.execute_batch(
            "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<10)
             INSERT INTO match_players SELECT 1,n,n,'alpha','Log' FROM ids;",
        )?;
        assert_eq!(steps()?, empty);
        db.conn.execute(
            "UPDATE match_players SET team='spectators' WHERE player_id=9",
            [],
        )?;
        assert_eq!(db.report_mode(MatchId(1))?, Some(crate::MatchMode::Custom));
        Ok(())
    }

    #[test]
    fn study_v17_preserves_missing_zero_and_invalid_ratings() -> crate::Result<()> {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("partial.db");
        {
            let old = db::open(Some(&path), &MIGRATIONS[..17], false)?;
            for (id, raw) in [
                (
                    1,
                    r#"{"matchInfo":{"Data":{"31":{"OldRating":0,"NewRating":0}}}}"#,
                ),
                (
                    2,
                    r#"{"matchInfo":{"Data":{"slot":{"Id":31,"NewRating":99.5}}}}"#,
                ),
                (
                    3,
                    r#"{"matchInfo":{"Data":{"31":{"OldRating":"99","NewRating":null}}}}"#,
                ),
                (4, r#"{"matchInfo":{}}"#),
                (5, r#"{"matchInfo":{"Data":broken"#),
            ] {
                old.execute(
                    "INSERT INTO match_reports(match_id,raw,fetched_at) VALUES (?1,?2,1)",
                    params![id, raw],
                )?;
                old.execute("INSERT INTO report_modes VALUES (?1,'ranked')", [id])?;
                old.execute("INSERT INTO report_player_units(match_id,player_id,team_id,unit_ids) VALUES (?1,31,0,'[]')",[id])?;
            }
        }
        let db = Store::open(&path)?;
        let points = db.match_ratings(PlayerId(31))?;
        assert_eq!(
            points
                .iter()
                .map(|p| (p.before, p.after))
                .collect::<Vec<_>>(),
            [
                (Some(0.), Some(0.)),
                (None, Some(99.5)),
                (None, None),
                (None, None),
                (None, None)
            ]
        );
        assert!(db::backup_path(&path, 17).is_file());
        assert_eq!(
            db.report(MatchId(5))?.expect("保留原文").raw,
            r#"{"matchInfo":{"Data":broken"#
        );
        Ok(())
    }

    #[test]
    fn study_v19_name_changes_follow_log_and_report_membership() -> crate::Result<()> {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("names.db");
        {
            let old = db::open(Some(&path), &MIGRATIONS[..19], false)?;
            install_tracking(&old)?;
            old.execute_batch(
                "INSERT INTO matches(id,discovered_at,phase,self_id) VALUES(1,1,'ended',31),(2,2,'ended',31),(3,3,'ended',31);
                 INSERT INTO match_players VALUES(1,42,0,'alpha','Log'),(2,53,0,'alpha','Other');
                 INSERT INTO match_reports(match_id,raw,fetched_at) VALUES(3,'{}',1);
                 INSERT INTO report_player_units(match_id,player_id,unit_ids,report_name) VALUES(3,42,'[]','Report');"
            )?;
        }
        let mut writer = Store::open(&path)?;
        let reader = Store::open_read_only(&path)?;
        let before = reader.study_refresh(None, None)?;
        writer.save_viewed_player(PlayerId(42), "First", None, None, Timestamp::from_secs(1))?;
        let first = reader.study_refresh(None, before.cursor)?;
        assert_eq!(first.changed, Some([MatchId(1), MatchId(3)].into()));
        assert!(db::backup_path(&path, 19).is_file());
        // id 是 rowid 的别名。仅通过 UPDATE OF id 检查列名会遗漏这种主键变化。
        writer
            .conn
            .execute("UPDATE players SET rowid=53 WHERE id=42", [])?;
        let moved = reader.study_refresh(None, first.cursor)?;
        assert_eq!(
            moved.changed,
            Some([MatchId(1), MatchId(2), MatchId(3)].into())
        );
        assert!(
            moved
                .games
                .iter()
                .all(|g| g.members[0].aliases.iter().any(|n| n == "First") == (g.id == MatchId(2)))
        );
        writer.conn.execute("DELETE FROM players WHERE id=53", [])?;
        let deleted = reader.study_refresh(None, moved.cursor)?;
        assert_eq!(deleted.changed, Some([MatchId(2)].into()));
        assert!(deleted.games[0].members[0].aliases.is_empty());
        Ok(())
    }

    #[test]
    fn study_name_change_beyond_the_window_refreshes_every_match() -> crate::Result<()> {
        let db = Store::open_in_memory()?;
        db.conn.execute_batch(
            "WITH RECURSIVE ids(n) AS (SELECT 1 UNION ALL SELECT n+1 FROM ids WHERE n<500)
             INSERT INTO matches(id, discovered_at, phase, self_id) SELECT n,n,'ended',31 FROM ids;
             INSERT INTO match_players SELECT id,42,0,'alpha','Log' FROM matches;",
        )?;
        let before = db.study_refresh(None, None)?;
        db.save_player_identity(PlayerId(42), "New", None, None)?;
        let after = db.study_refresh(None, before.cursor)?;
        assert!(after.changed.is_none());
        assert_eq!(after.games.len(), 500);
        assert!(after.games.iter().all(|g| g.members[0].aliases == ["New"]));
        Ok(())
    }

    #[test]
    fn study_v17_projects_each_players_ratings_in_one_scan() -> crate::Result<()> {
        let dir = tempfile::tempdir().expect("temp");
        let path = dir.path().join("multi.db");
        let mut data = serde_json::Map::new();
        let units = (0..75)
            .map(|i| {
                (
                    i.to_string(),
                    serde_json::json!({"Id":4,"SpawnTime":i+100,"OptionIds":[1,2,3]}),
                )
            })
            .collect::<serde_json::Map<_, _>>();
        for i in 0..10 {
            let mut player =
                serde_json::json!({"OldRating":1200+i,"NewRating":1210+i,"UnitData":units});
            if i % 2 == 1 {
                player["Id"] = (41 + i).into();
            }
            data.insert(
                if i % 2 == 0 {
                    (41 + i).to_string()
                } else {
                    format!("slot{i}")
                },
                player,
            );
        }
        let raw = serde_json::json!({"matchInfo":{"Data":data}}).to_string();
        {
            let old = db::open(Some(&path), &MIGRATIONS[..17], false)?;
            old.execute(
                "INSERT INTO match_reports(match_id,raw,fetched_at) VALUES (701,?1,1)",
                [&raw],
            )?;
            old.execute("INSERT INTO report_modes VALUES (701,'ranked')", [])?;
            for i in 0..10 {
                old.execute("INSERT INTO report_player_units(match_id,player_id,team_id,unit_ids) VALUES (701,?1,0,'[4]')",[41+i])?;
            }
        }
        let db = Store::open(&path)?;
        for i in 0..10 {
            let rows = db.match_ratings(PlayerId(41 + i))?;
            assert_eq!(
                (rows[0].before, rows[0].after),
                (Some(1200.0 + i as f64), Some(1210.0 + i as f64))
            );
        }
        // 同一份大 JSON 按人反复扫描会显著拖慢迁移；用打包版 SQLite 的计划验证，避免定时断言。
        let plan = db
            .conn
            .prepare(&format!("EXPLAIN QUERY PLAN {RATINGS}"))?
            .query_map(params![701, raw], |r| r.get::<_, String>(3))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        assert!(
            plan.iter().any(|s| s.contains("MATERIALIZE people")),
            "{plan:?}"
        );
        Ok(())
    }

    #[test]
    fn study_profile_ratings_are_read_from_the_index() -> crate::Result<()> {
        let mut db = Store::open_in_memory()?;
        db.save_report(
            MatchId(81),
            r#"{"matchInfo":{"Data":{"31":{"OldRating":1531,"NewRating":1540}}}}"#,
            Default::default(),
            Timestamp::from_secs(123),
        )?;
        db.conn.execute("UPDATE match_reports SET raw='{}'", [])?;
        let point = &db.match_ratings(PlayerId(31))?[0];
        assert_eq!((point.before, point.after), (Some(1531.0), Some(1540.0)));
        Ok(())
    }
    #[test]
    fn study_upgrades_v17_and_refreshes_projection_without_losing_journal() -> crate::Result<()> {
        let temp = tempfile::tempdir().expect("temp");
        let path = temp.path().join("old.db");
        let id = MatchId(70001);
        let raw = r#"{"matchInfo":{"WinnerTeam":101,"VictoryLevel":40,"Data":{"31":{"TeamId":1,"OldRating":1234.5,"NewRating":1234.5}}}}"#;
        {
            let old = db::open(Some(&path), &MIGRATIONS[..17], false)?;
            old.execute(
                "INSERT INTO match_reports(match_id,raw,fetched_at) VALUES (70001,?1,1)",
                [raw],
            )?;
            old.execute("INSERT INTO report_modes VALUES (70001,'ranked')", [])?;
            old.execute("INSERT INTO report_player_units(match_id,player_id,unit_ids,team_id,rating_delta) VALUES (70001,31,'[]',1,0)", [])?;
            old.execute("INSERT INTO settings VALUES ('self.playerId','31')", [])?;
        }
        let mut store = Store::open(&path)?;
        assert!(db::schema_version(&store.conn)? >= 18);
        assert!(db::backup_path(&path, 17).is_file());
        let check = |s: &Store| -> crate::Result<(bool, Option<f64>, Option<f64>)> {
            Ok(s.conn.query_row("SELECT is_draw,rating_before,rating_after FROM report_modes JOIN report_player_units USING(match_id) WHERE match_id=70001",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?)))?)
        };
        assert_eq!(check(&store)?, (true, Some(1234.5), Some(1234.5)));
        let first = MatchJournal {
            bookmarks: vec![MatchBookmark {
                at_seconds: 27,
                note: "查时间线".into(),
            }],
            note: "第一段".into(),
            tags: vec!["练习".into()],
            ..Default::default()
        };
        let saved = store.save_match_journal(id, first.clone())?;
        assert_eq!(store.save_match_journal(id, first)?, saved);
        let mut other = Store::open(&path)?;
        let next = other.save_match_journal(
            id,
            MatchJournal {
                favorite: true,
                queue: QueueMode::Party,
                ..saved.clone()
            },
        )?;
        assert!(
            store
                .save_match_journal(
                    id,
                    MatchJournal {
                        note: "旧编辑".into(),
                        ..saved
                    }
                )
                .is_err()
        );
        store.save_report(
            id,
            r#"{"matchInfo":{"Data":{"31":{"NewRating":1240}}}}"#,
            ReportMeta {
                winner: Some(Team::Alpha),
                ..Default::default()
            },
            Timestamp::from_secs(45),
        )?;
        assert_eq!(check(&store)?, (false, None, Some(1240.0)));
        drop(other);
        drop(store);
        let reopened = Store::open(&path)?;
        assert_eq!(
            reopened.setting::<PlayerId>("self.playerId")?,
            Some(PlayerId(31))
        );
        assert_eq!(reopened.match_journal(id)?, next);
        assert_eq!(next.bookmarks[0].at_seconds, 27);
        assert_eq!(next.note, "第一段");
        assert!(next.favorite);
        Ok(())
    }
}
