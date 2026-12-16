-- 一个 ID 只出现一次。特定账号排除明确属于其他本机账号的日志；
-- 无账号限定时保留本机全部日志，并追加当前本人独有的远端战报。
WITH ids AS (
    SELECT id, COALESCE(self_id,?1) AS own FROM matches
    WHERE NOT ?2 OR self_id IS NULL OR self_id=?1
    UNION ALL
    SELECT i.match_id, i.player_id FROM report_player_units i
    WHERE i.player_id=?1 AND i.team_id IN (0,1)
      AND NOT EXISTS (SELECT 1 FROM matches m WHERE m.id=i.match_id)
)
SELECT g.id, COALESCE(r.start_time,m.start_at,m.discovered_at) AS played,
       m.id IS NOT NULL, COALESCE(m.phase,'ended'), m.map, r.map_id,
       CASE WHEN r.duration_secs>=0 THEN r.duration_secs*1000
            WHEN m.ended_at>=m.start_at THEN m.ended_at-m.start_at END,
       COALESCE(c.mode,CASE
           WHEN m.has_ai OR lower(substr(m.scenario,-9))='_skirmish' THEN 'pve'
           WHEN m.self_team='spectators' OR EXISTS (
               SELECT 1 FROM match_players p WHERE p.match_id=g.id AND p.team='spectators'
           ) THEN 'custom' ELSE 'unknown' END),
       m.game_version, COALESCE(m.self_id,i.player_id,l.player_id), COALESCE(m.self_team,l.team), i.team_id,
       r.fetched_at, g.id IN (SELECT id FROM cancelled_matches), q.attempts,q.next_at,q.last_error,
       r.winner,COALESCE(b.is_draw,0),i.unit_ids,i.rating_before,i.rating_after,i.rating_delta,
       i.kills,i.losses,i.objectives,i.supplied_allies,i.destruction_score,i.loss_score,i.spawned_score,
       j.body
FROM ids g
LEFT JOIN matches m ON m.id=g.id
LEFT JOIN match_reports r ON r.match_id=g.id
LEFT JOIN report_modes b ON b.match_id=g.id
LEFT JOIN classified_reports c ON c.match_id=g.id
LEFT JOIN report_queue q ON q.match_id=g.id
LEFT JOIN report_player_units i ON i.match_id=g.id AND i.player_id=g.own
LEFT JOIN match_players l ON l.match_id=g.id AND l.player_id=g.own
LEFT JOIN match_journals j ON j.match_id=g.id
ORDER BY played DESC,g.id DESC
