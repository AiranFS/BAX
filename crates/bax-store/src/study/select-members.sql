-- 战报缺人时补本机名单，同时保留日志名和最新名字供检索。
SELECT i.player_id,l.team,i.team_id,i.report_name,l.log_name,p.name
FROM report_player_units i
LEFT JOIN match_players l USING(match_id,player_id)
LEFT JOIN players p ON p.id=i.player_id
WHERE i.match_id=?1
UNION ALL
SELECT l.player_id,l.team,NULL,NULL,l.log_name,p.name
FROM match_players l
LEFT JOIN players p ON p.id=l.player_id
WHERE l.match_id=?1 AND NOT EXISTS (
    SELECT 1 FROM report_player_units i WHERE i.match_id=?1 AND i.player_id=l.player_id
)
