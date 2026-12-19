DROP TRIGGER GeoIndex_Insert_Asset;
DROP TRIGGER GeoIndex_Delete_Asset;
DROP TRIGGER GeoIndex_Update_Asset;

CREATE TABLE AssetGeotag (
  asset_id INTEGER PRIMARY KEY NOT NULL
  -- 0: coordinates from EXIF data
  -- 1: coordinates set by user, can be null if manually cleared
  , gps_source INTEGER NOT NULL
  -- latitude and longitude are stored multiplied by 1e9
  , gps_latitude INTEGER
  , gps_longitude INTEGER
  , gps_lat_float REAL GENERATED ALWAYS AS (
      CASE WHEN gps_latitude IS NOT NULL 
        THEN CAST(gps_latitude AS REAL) * 1E-9
        ELSE NULL
      END
    ) VIRTUAL
  , gps_lon_float REAL GENERATED ALWAYS AS (
      CASE WHEN gps_longitude IS NOT NULL 
        THEN CAST(gps_longitude AS REAL) * 1E-9
        ELSE NULL
      END
    ) VIRTUAL
  , FOREIGN KEY (asset_id) REFERENCES Asset(asset_id)
  , CONSTRAINT gps_range CHECK (
      -180_000_000_000 <= gps_longitude
      AND gps_longitude <= 180_000_000_000
      AND -90_000_000_000 <= gps_latitude
      AND gps_latitude <= 90_000_000_000 
  )
  , CONSTRAINT opt_cols_gps CHECK (
      (gps_latitude IS NULL) = (gps_longitude IS NULL)
  )
  , CONSTRAINT enum_gps_source CHECK (
      (gps_source IN (0, 2) AND (gps_latitude IS NOT NULL AND gps_longitude IS NOT NULL))
      OR gps_source = 1
  )
) STRICT;

INSERT INTO AssetGeotag(asset_id, gps_source, gps_latitude, gps_longitude)
SELECT asset_id, gps_source, gps_latitude, gps_longitude
FROM Asset
WHERE gps_latitude IS NOT NULL AND gps_longitude IS NOT NULL
AND (gps_latitude != 0 OR gps_longitude != 0);

ALTER TABLE Asset DROP CONSTRAINT enum_gps_source;
ALTER TABLE Asset DROP CONSTRAINT opt_cols_gps;
ALTER TABLE Asset DROP CONSTRAINT gps_range;
ALTER TABLE Asset DROP COLUMN gps_lat_float;
ALTER TABLE Asset DROP COLUMN gps_lon_float;
ALTER TABLE Asset DROP COLUMN gps_latitude;
ALTER TABLE Asset DROP COLUMN gps_longitude;
ALTER TABLE Asset DROP COLUMN gps_source;

ALTER TABLE Asset ADD COLUMN geotag_source_id INTEGER REFERENCES AssetGeotag(asset_id);
-- NULL: no link, geotag comes from this asset
-- 0: automatic link
-- 1: user link or link deleted by user
ALTER TABLE Asset ADD COLUMN geotag_link_type INTEGER;

ALTER TABLE Asset ADD CONSTRAINT valid_geotag_source CHECK (
  geotag_source_id IS NOT asset_id
  AND (geotag_link_type IN (NULL, 0, 1))
  AND (geotag_link_type != 0 OR geotag_source_id IS NOT NULL)
);

DELETE FROM GeoIndex;

CREATE TRIGGER GeoIndex_Insert_AssetGeotag
AFTER INSERT
ON AssetGeotag
BEGIN
  INSERT INTO GeoIndex(asset_id, lat_min, lat_max, lon_min, lon_max, rep_file_id, is_hidden)
  SELECT Asset.asset_id
  , AssetGeotag.gps_lat_float
  , AssetGeotag.gps_lat_float
  , AssetGeotag.gps_lon_float
  , AssetGeotag.gps_lon_float
  , Asset.rep_file_id
  , Asset.is_hidden
  FROM AssetGeotag INNER JOIN Asset
  ON AssetGeotag.asset_id = COALESCE(Asset.geotag_source_id, Asset.asset_id)
  WHERE AssetGeotag.asset_id = NEW.asset_id
  AND AssetGeotag.gps_latitude IS NOT NULL 
  AND AssetGeotag.gps_longitude IS NOT NULL;
END;

CREATE TRIGGER GeoIndex_Update_Asset
AFTER UPDATE OF geotag_source_id, is_hidden, rep_file_id
ON Asset
BEGIN
  DELETE FROM GeoIndex WHERE GeoIndex.asset_id = NEW.asset_id;
  INSERT INTO GeoIndex(asset_id, lat_min, lat_max, lon_min, lon_max, rep_file_id, is_hidden)
  SELECT NEW.asset_id
  , AssetGeotag.gps_lat_float
  , AssetGeotag.gps_lat_float
  , AssetGeotag.gps_lon_float
  , AssetGeotag.gps_lon_float
  , NEW.rep_file_id
  , NEW.is_hidden
  FROM AssetGeotag
  WHERE COALESCE(NEW.geotag_source_id, NEW.asset_id) = AssetGeotag.asset_id
  AND AssetGeotag.gps_latitude IS NOT NULL AND AssetGeotag.gps_longitude IS NOT NULL;
END;

CREATE TRIGGER GeoIndex_Update_Geotag
AFTER UPDATE OF gps_latitude, gps_longitude
ON AssetGeotag
BEGIN
  UPDATE GeoIndex
  SET lat_min = NEW.gps_lat_float
  , lat_max = NEW.gps_lat_float
  , lon_min = NEW.gps_lon_float
  , lon_max = NEW.gps_lon_float
  WHERE GeoIndex.asset_id IN (
    SELECT Asset.asset_id FROM Asset
    WHERE Asset.geotag_source_id = NEW.asset_id
  );
  DELETE FROM GeoIndex WHERE NOT EXISTS (
    SELECT 1 FROM AssetGeotag 
    WHERE AssetGeotag.gps_latitude IS NOT NULL AND AssetGeotag.gps_longitude IS NOT NULL
    AND AssetGeotag.asset_id = GeoIndex.asset_id
  );
END;

CREATE TRIGGER GeoIndex_Delete_Asset
BEFORE DELETE
ON Asset
BEGIN
    DELETE FROM GeoIndex WHERE GeoIndex.asset_id = OLD.asset_id;
END;

INSERT INTO GeoIndex(asset_id, lat_min, lat_max, lon_min, lon_max, rep_file_id, is_hidden)
SELECT Asset.asset_id
, AssetGeotag.gps_lat_float
, AssetGeotag.gps_lat_float
, AssetGeotag.gps_lon_float
, AssetGeotag.gps_lon_float
, Asset.rep_file_id
, Asset.is_hidden
FROM AssetGeotag INNER JOIN Asset
ON COALESCE(Asset.geotag_source_id, Asset.asset_id) = AssetGeotag.asset_id
WHERE AssetGeotag.gps_latitude IS NOT NULL AND AssetGeotag.gps_longitude IS NOT NULL;
