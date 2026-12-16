-- 一个 ID 只出现一次。特定账号排除明确属于其他本机账号的日志；
-- 无账号限定时保留本机全部日志，并追加当前本人独有的远端战报。
WITH ids AS (
    SELECT id FROM matches WHERE ?3 IS NULL
    UNION ALL
    SELECT i.match_id FROM report_player_units i
    WHERE ?3 IS NULL AND i.player_id=?1 AND i.team_id IN (0,1)
      AND NOT EXISTS (SELECT 1 FROM matches m WHERE m.id=i.match_id)
    UNION ALL
    -- 增量从变更表按序号定位，模式和取消状态也按单局查，避免物化全库视图。
    SELECT DISTINCT match_id FROM study_changes WHERE seq>?3
)
SELECT g.id, COALESCE(r.start_time,m.start_at,m.discovered_at) AS played,
       m.id IS NOT NULL, COALESCE(m.phase,'ended'), m.map, r.map_id,
       CASE WHEN r.duration_secs>=0 THEN r.duration_secs*1000
            WHEN m.ended_at>=m.start_at THEN m.ended_at-m.start_at END,
       COALESCE((SELECT c.mode FROM classified_reports c WHERE c.match_id=g.id),CASE
           WHEN m.has_ai OR lower(substr(m.scenario,-9))='_skirmish' THEN 'pve'
           WHEN m.self_team='spectators' OR EXISTS (
               SELECT 1 FROM match_players p WHERE p.match_id=g.id AND p.team='spectators'
           ) THEN 'custom' ELSE 'unknown' END),
       m.game_version, COALESCE(m.self_id,i.player_id,l.player_id), l.team, i.team_id,
       r.fetched_at, EXISTS (SELECT 1 FROM cancelled_matches WHERE id=g.id), q.attempts,q.next_at,q.last_error,
       r.winner,COALESCE(b.is_draw,0),i.unit_ids,i.rating_before,i.rating_after,i.rating_delta,
       i.kills,i.losses,i.objectives,i.supplied_allies,i.destruction_score,i.loss_score,i.spawned_score,
       j.body,m.self_team,i.model_values,m.self_id IS NOT NULL
FROM ids g
LEFT JOIN matches m ON m.id=g.id
LEFT JOIN match_reports r ON r.match_id=g.id
LEFT JOIN report_modes b ON b.match_id=g.id
LEFT JOIN report_queue q ON q.match_id=g.id
LEFT JOIN report_player_units i ON i.match_id=g.id AND i.player_id=COALESCE(m.self_id,?1)
LEFT JOIN match_players l ON l.match_id=g.id AND l.player_id=COALESCE(m.self_id,?1)
LEFT JOIN match_journals j ON j.match_id=g.id
WHERE (NOT ?2 OR m.self_id IS NULL OR m.self_id=?1)
  AND (m.id IS NOT NULL OR i.team_id IN (0,1))
ORDER BY played DESC,g.id DESC
