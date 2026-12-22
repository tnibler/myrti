DROP TABLE IF EXISTS MetadataSchema;

CREATE TABLE MetadataSchema (
  file_id INTEGER PRIMARY KEY NOT NULL REFERENCES AssetFile(file_id)
  , md_schema TEXT NOT NULL
) STRICT;

WITH RECURSIVE Tree AS (
  SELECT AssetFile.file_id, jt.id, jt.parent, jt.key, jt.type
  FROM AssetFile, json_tree(json_extract(json(AssetFile.exiftool_output), '$[0]')) jt
  WHERE (jt.parent IS NOT 0 OR jt.key NOT IN ('SourceFile', 'ExifTool'))
  AND (lower(jt.key) NOT LIKE 'gps%')
)
, LeafKeys AS (
  SELECT file_id, id, parent, key, NULL AS fields
  FROM Tree
  WHERE type NOT IN ('object', 'array')
  AND parent IS NOT NULL
  UNION ALL
  SELECT parent.file_id, parent.id, parent.parent
  , parent.key, (
      SELECT json_group_array(child.key ORDER BY child.key)
      FROM Tree child
      WHERE child.file_id = parent.file_id
      AND child.parent = parent.id
  ) AS fields
  FROM Tree parent
  WHERE parent.type = 'object'
)
INSERT INTO MetadataSchema(file_id, md_schema)
SELECT file_id, json_group_object(key, json(fields))
FROM LeafKeys
WHERE parent = 0
GROUP BY file_id;

WITH AssetMergeFields AS (
  SELECT Asset.asset_id
    , Asset.taken_date
    , Asset.geotag_source_id
    , Asset.geotag_link_type
    -- assets are only matched within directories
    , substr(file_path, 1, length(file_path) - length(json_extract(exiftool_output, "$[0].File.FileName"))) AS must_match
    -- these fields mostly uniquely identify a device
    , json_array(
        json_extract(exiftool_output, '$[0].EXIF.Make')
        , json_extract(exiftool_output, '$[0].EXIF.Model')
        , json_extract(exiftool_output, '$[0].QuickTime.Author')
        , json_extract(exiftool_output, '$[0].QuickTime.AndroidVersion')
        -- Gopro
        , json_extract(exiftool_output, '$[0].APP6.Model')
        , json_extract(exiftool_output, '$[0].APP6.CameraSerialNumber')
        , json_extract(exiftool_output, '$[0].QuickTime.SerialNumberHash')
        , json_extract(exiftool_output, '$[0].QuickTime.LensSerialNumber')
        -- Samsung
        , json_extract(exiftool_output, '$[0].MakerNotes.SamsungModel')
      ) AS match_any_1
    -- sometimes there is no device information, if metadata has the exact same fields that's a good clue too
    , MetadataSchema.md_schema AS match_any_2
  FROM Asset INNER JOIN AssetFile ON Asset.rep_file_id = AssetFile.file_id
  INNER JOIN MetadataSchema ON Asset.rep_file_id = MetadataSchema.file_id
)
, src AS (
  SELECT * FROM AssetMergeFields amf
  INNER JOIN AssetGeotag ON amf.asset_id = AssetGeotag.asset_id -- only owned geotags can be adopted, no transitive links
  WHERE AssetGeotag.gps_source != 2 AND AssetGeotag.gps_latitude IS NOT NULL AND AssetGeotag.gps_longitude IS NOT NULL
)
, dst AS (
  SELECT * FROM AssetMergeFields amf
  WHERE NOT EXISTS (
    SELECT 1 FROM AssetGeotag WHERE 
    (amf.asset_id = AssetGeotag.asset_id OR amf.geotag_link_type = 1)
    AND AssetGeotag.gps_source IN (0, 1)
  )
)
, candidate AS (
  SELECT src.asset_id AS src_id
  , dst.asset_id AS dst_id
  , dst.taken_date - src.taken_date AS time_diff
  , src.gps_lat_float AS lat
  , src.gps_lon_float AS lon
  FROM src, dst
  WHERE src.must_match = dst.must_match
  AND (src.match_any_1 = dst.match_any_1 OR src.match_any_2 = dst.match_any_2)
  -- no sharing geotags if timestamps are further apart than this
  AND ABS(time_diff) < 2 * 60 * 60 * 1000
)
, best_before AS (
  SELECT src_id, dst_id, time_diff, lat, lon
  , MIN(time_diff) OVER (PARTITION BY dst_id) AS best_time_diff
  FROM candidate
  WHERE time_diff >= 0
)
, best_after AS (
  SELECT src_id, dst_id, time_diff, lat, lon
  , MAX(time_diff) OVER (PARTITION BY dst_id) AS best_time_diff
  FROM candidate
  WHERE time_diff < 0
)
  -- link geotag if the source asset was taken within a very short time of the destination asset,
  -- or the previous and next assets with geotags are close in terms of distance and time
, before_after AS (
  SELECT COALESCE(best_before.dst_id, best_after.dst_id) AS dst_id
  , best_before.src_id AS src_before
  , best_before.time_diff AS diff_before
  , best_after.src_id AS src_after
  , best_after.time_diff AS diff_after
  , MIN(COALESCE(best_before.time_diff, -best_after.time_diff), -best_after.time_diff) AS best_diff
  , 2 * 6371000
        * asin(sqrt(
            pow(sin((radians(best_before.lat) - radians(best_after.lat)) / 2), 2)
            + cos(radians(best_before.lat))
            * cos(radians(best_after.lat))
            * pow(sin((radians(best_before.lon) - radians(best_before.lon)) / 2), 2)
        )) AS distance
  FROM best_before FULL OUTER JOIN best_after
  ON best_before.dst_id = best_after.dst_id OR best_after.dst_id IS NULL OR best_before.dst_id IS NULL
  WHERE (best_before.time_diff = best_before.best_time_diff OR best_before.time_diff IS NULL)
  AND (best_after.time_diff = best_after.best_time_diff OR best_after.time_diff IS NULL)
)
, best_match AS (
  SELECT dst_id
  , CASE WHEN diff_before = best_diff
      THEN src_before
      ELSE src_after
    END AS src_id
  FROM before_after
  WHERE best_diff < 20 * 60 * 1000
  OR (best_diff < 60 * 60 * 1000 AND distance < 2000)
)
UPDATE Asset
SET geotag_source_id = best_match.src_id
  , geotag_link_type = 0
FROM best_match
WHERE Asset.asset_id = best_match.dst_id
RETURNING asset_id, geotag_source_id;
