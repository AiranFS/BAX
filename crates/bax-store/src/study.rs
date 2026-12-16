//! 比赛研究：只在归档或迁移时从原文补齐平局和 ELO，阅读路径使用索引。
mod projection;
use crate::Store;
use crate::{Result, StoreError, store::id_to_db};
use bax_core::MatchId;
pub use projection::{StudyGame, StudyMember, StudySnapshot, merged_team};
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
