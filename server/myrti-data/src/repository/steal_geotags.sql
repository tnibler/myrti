-- Must have run steal_geotags_setup.sql and created table WorkingAssets, view IncludeAllAssets before.
WITH MaxTimeDiff(max_time_diff) AS (
  VALUES (2 * 60 * 60 * 1000)
)
, WorkingDirs AS (
    SELECT DISTINCT AssetFile.directory AS directory
    FROM Asset INNER JOIN AssetFile ON AssetFile.file_id = Asset.rep_file_id
    WHERE (SELECT all_assets FROM IncludeAllAssets) = 0
      AND Asset.asset_id IN (SELECT WorkingAssets.asset_id FROM WorkingAssets)
)
, AssetMergeFields AS (
  SELECT Asset.asset_id
    , Asset.taken_date
    , Asset.geotag_source_id
    , Asset.geotag_link_type
    , AssetGeotag.gps_lat_float
    , AssetGeotag.gps_lon_float
    , AssetGeotag.gps_source
    -- assets are only matched within directories
    , AssetFile.directory
    , device.device_make
    , device.device_model
    , device.device_ident
  FROM Asset INNER JOIN AssetFile ON Asset.rep_file_id = AssetFile.file_id
  INNER JOIN AssetFileDevice device ON device.file_id = AssetFile.file_id
  LEFT JOIN AssetGeotag ON COALESCE(Asset.geotag_source_id, Asset.asset_id) = AssetGeotag.asset_id
  WHERE (
    (SELECT all_assets FROM IncludeAllAssets) = 1 
    OR AssetFile.directory IN (SELECT directory FROM WorkingDirs)
  )
  AND (device.device_make, device.device_model, device.device_ident) IS NOT (NULL, NULL, NULL)
)
, candidate AS (
  SELECT COALESCE(src.geotag_source_id, src.asset_id) AS src_id
  , dst.asset_id AS dst_id
  , dst.taken_date - src.taken_date AS time_diff
  , src.gps_lat_float AS lat
  , src.gps_lon_float AS lon
  , dst.geotag_source_id AS old_geotag_source_id
  FROM AssetMergeFields src CROSS JOIN AssetMergeFields dst 
  ON (src.directory, src.device_make, src.device_model, src.device_ident) IS (dst.directory, dst.device_make, dst.device_model, dst.device_ident)
    AND src.asset_id IS NOT dst.asset_id
  WHERE src.gps_lat_float IS NOT NULL AND src.gps_lon_float IS NOT NULL AND src.gps_source IS NOT 2 -- src must have a valid geotag
  AND src.geotag_link_type IS NOT 2 -- only owned or maually linked geotags can be adopted, no transitive automatic links
  -- no sharing geotags if timestamps are further apart than this
  AND ABS(time_diff) < (SELECT MaxTimeDiff.max_time_diff FROM MaxTimeDiff)
  AND dst.geotag_link_type IS NOT 1 -- don't overwrite a manually set geotag
  AND (
    dst.gps_lat_float IS NULL OR dst.gps_lon_float IS NULL
    OR dst.geotag_link_type IS 0 -- autolinked geotag
    OR dst.gps_source IS 2 -- invalid geotag
  )
)
, best_diff AS (
  SELECT src_id, dst_id, time_diff, lat, lon, time_diff
  , MIN(time_diff) FILTER (WHERE time_diff >= 0) OVER (PARTITION BY dst_id) AS best_before_diff
  , MAX(time_diff) FILTER (WHERE time_diff < 0) OVER (PARTITION BY dst_id) AS best_after_diff
  FROM candidate
)
  -- link geotag if the source asset was taken within a very short time of the destination asset,
  -- or the previous and next assets with geotags are close in terms of distance and time
, before_after AS (
  SELECT COALESCE(best_before.dst_id, best_after.dst_id) AS dst_id
  , best_before.src_id AS src_before
  , best_before.time_diff AS diff_before
  , best_after.src_id AS src_after
  , best_after.time_diff AS diff_after
  , MIN(COALESCE(best_before.time_diff, -best_after.time_diff), COALESCE(-best_after.time_diff, best_before.time_diff)) AS best_diff
  , 2 * 6371000
        * asin(sqrt(
            pow(sin((radians(best_before.lat) - radians(best_after.lat)) / 2), 2)
            + cos(radians(best_before.lat))
            * cos(radians(best_after.lat))
            * pow(sin((radians(best_before.lon) - radians(best_after.lon)) / 2), 2)
        )) AS distance
  FROM best_diff best_before FULL OUTER JOIN best_diff best_after
  ON best_before.dst_id = best_after.dst_id
  AND (best_before.time_diff = best_before.best_before_diff)
  AND (best_after.time_diff = best_after.best_after_diff)
  WHERE COALESCE(best_before.time_diff, 0) >= 0 AND COALESCE(best_after.time_diff, -1) < 0
)
, best_match AS (
  SELECT dst_id
  , CASE WHEN diff_before = best_diff
      THEN src_before
      ELSE src_after
    END AS src_id
  FROM before_after
  WHERE best_diff < 20 * 60 * 1000
  OR (best_diff < (SELECT MaxTimeDiff.max_time_diff FROM MaxTimeDiff) AND distance < 2000)
)
UPDATE Asset
SET geotag_source_id = best_match.src_id
  , geotag_link_type = 0
FROM best_match
WHERE Asset.asset_id = best_match.dst_id
AND Asset.geotag_source_id IS NOT best_match.src_id
RETURNING asset_id, geotag_source_id;
