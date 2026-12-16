-- 和 index-units.sql 使用同一玩家 ID。只投影实际出现的数值，不以零替代缺失快照。
-- jsonb_each 让内层投影直接读取二进制对象，避免逐个重新编码和解析含出兵明细的玩家 JSON。
WITH people AS MATERIALIZED (
    SELECT COALESCE(p.value ->> '$.Id',CAST(p.key AS INTEGER)) AS id,p.value AS data
    FROM jsonb_each(CASE WHEN json_valid(?2) THEN ?2 END, '$.matchInfo.Data') p
    WHERE p.type='object' AND (p.value ->> '$.Id' IS NOT NULL OR CAST(CAST(p.key AS INTEGER) AS TEXT)=trim(p.key))
)
UPDATE report_player_units AS i SET
    rating_before=CASE WHEN json_type(p.data,'$.OldRating') IN ('real','integer') THEN p.data ->> '$.OldRating' END,
    rating_after=CASE WHEN json_type(p.data,'$.NewRating') IN ('real','integer') THEN p.data ->> '$.NewRating' END
FROM people p WHERE i.match_id=?1 AND typeof(p.id)='integer' AND i.player_id=p.id
