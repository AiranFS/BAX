//! 仅使用本机排队大厅；战报里的 TeamId 只用于核对成员。
use super::*;
use std::{
    collections::HashMap,
    fs::File,
    io::{self, BufRead, BufReader},
    path::{Path, PathBuf},
    time::SystemTime,
};

impl StudyRow {
    pub(super) fn queue(&self) -> QueueMode {
        match self.journal.queue {
            QueueMode::Unknown => self.detected_queue,
            manual => manual,
        }
    }
}

type Parties = HashMap<MatchId, BTreeSet<PlayerId>>;
#[derive(Default, Debug)]
pub(super) struct QueueIndex {
    pub(super) dir: Option<PathBuf>,
    pub(super) budget: u64,
    files: HashMap<PathBuf, (u64, SystemTime, Parties)>,
}

impl QueueIndex {
    pub(super) fn detect(&mut self, db: &Store, game: &StudyGame) -> QueueMode {
        let (Some(me), Some(team)) = (game.self_id, game.self_team.filter(|t| t.is_playing()))
        else {
            return QueueMode::Unknown;
        };
        if !game.has_logged_self
            || self.dir.is_none()
            || matches!(game.mode, MatchMode::Custom | MatchMode::Pve)
        {
            return QueueMode::Unknown;
        }
        let mut found = None;
        for path in db.match_log_files(game.id).unwrap_or_default() {
            let Some(peers) = self.lookup(&path, game.id) else {
                continue;
            };
            if peers.len() > 4
                || peers.iter().any(|p| {
                    *p == me
                        || !game
                            .members
                            .iter()
                            .any(|m| m.id == *p && m.team == Some(team))
                })
                || found.as_ref().is_some_and(|old| old != peers)
            {
                return QueueMode::Unknown;
            }
            found = Some(peers.clone());
        }
        match found {
            Some(peers) if peers.is_empty() => QueueMode::Solo,
            Some(_) => QueueMode::Party,
            None => QueueMode::Unknown,
        }
    }

    fn lookup(&mut self, path: &Path, id: MatchId) -> Option<&BTreeSet<PlayerId>> {
        let dir = self.dir.as_deref()?;
        let name = path.file_name()?.to_str()?;
        if !bax_gamelog::is_log_file_name(name) || name.contains(':') {
            return None;
        }
        // 只在当前配置的日志目录内按文件名查找，数据库路径仅作为来源索引。
        let path = dir.join(name);
        let path = path.as_path();
        let meta = path.symlink_metadata().ok()?;
        if !meta.is_file() || meta.len() > 16 * 1024 * 1024 {
            return None;
        }
        let modified = meta.modified().ok()?;
        if self
            .files
            .get(path)
            .is_none_or(|(size, time, _)| (*size, *time) != (meta.len(), modified))
        {
            self.budget = self.budget.checked_sub(meta.len())?;
            let parties = scan(BufReader::with_capacity(65536, File::open(path).ok()?)).ok()?;
            self.files
                .insert(path.to_owned(), (meta.len(), modified, parties));
        }
        self.files.get(path)?.2.get(&id)
    }
}

#[derive(Default)]
struct Lobby {
    id: u64,
    peers: BTreeSet<PlayerId>,
    created: bool,
}

fn lobby_id(s: &str) -> Option<u64> {
    s.strip_prefix("(id: ")?.trim_end_matches(')').parse().ok()
}

impl Lobby {
    // 进出事件只列其他成员；昵称可能包含冒号。缺失入队事件时放弃这一轮。
    fn member(&mut self, s: &str, join: bool) -> Option<()> {
        let (client, id) = s.rsplit_once(if join {
            " to lobby "
        } else {
            " exit from lobby "
        })?;
        if lobby_id(id)? != self.id {
            return None;
        }
        let player = PlayerId(client.rsplit_once(':')?.1.parse().ok()?);
        if join {
            self.peers.insert(player);
        } else if !self.peers.remove(&player) {
            return None;
        }
        Some(())
    }
}

fn scan(mut reader: impl BufRead) -> io::Result<Parties> {
    let mut parties = Parties::new();
    let mut lobby: Option<Lobby> = None;
    let mut pending = None;
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader.read_until(b'\n', &mut line)? == 0 {
            break;
        }
        let Some(raw) = line.strip_prefix(b"Log: ") else {
            continue;
        };
        let Ok(s) = std::str::from_utf8(raw) else {
            continue;
        };
        let s = s.trim_end();
        if let Some(rest) = s.strip_prefix("[LOBBY] Enter to lobby ") {
            pending = None;
            lobby = rest
                .strip_suffix(". Status Pending")
                .and_then(lobby_id)
                .map(|id| Lobby {
                    id,
                    ..Default::default()
                });
        } else if let Some(active) = &mut lobby {
            if let Some(client) = s.strip_prefix("Incoming client ") {
                if active.member(client, true).is_none() {
                    lobby = None
                }
            } else if let Some(client) = s.strip_prefix("Outgoing client ") {
                if active.member(client, false).is_none() {
                    lobby = None
                }
            } else if s.starts_with("Lobby - OnMultiplayerRoomCreated") {
                active.created = true;
            } else if let Some(exit) = s.strip_prefix("Exit lobby ") {
                let id = exit
                    .strip_suffix(" and clear state. Last status = Searching")
                    .and_then(lobby_id);
                pending = lobby
                    .take()
                    .filter(|l| l.created && Some(l.id) == id)
                    .map(|l| l.peers);
            }
        } else if pending.is_some()
            && let Some(id) = bax_gamelog::parse::match_id_on_line(&line)
        {
            // 只接首个等待室，跳过直接进入游戏房间的重连。
            if let Some(peers) = pending.take()
                && (s.contains("WaitingRoom entered, fight id:")
                    || (s.contains("Action=Entered |") && s.contains("RoomType=WaitingRoom |")))
            {
                parties.insert(id, peers);
            }
        }
    }
    Ok(parties)
}
