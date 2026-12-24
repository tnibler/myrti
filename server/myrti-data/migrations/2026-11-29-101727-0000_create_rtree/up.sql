CREATE VIRTUAL TABLE GeoIndex USING rtree(
    asset_id
    , lat_min
    , lat_max
    , lon_min
    , lon_max
    , +rep_file_id INTEGER
    , +is_hidden INTEGER
);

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

CREATE TRIGGER GeoIndex_Update_AssetGeotag
AFTER UPDATE OF gps_latitude, gps_longitude
ON AssetGeotag
BEGIN
  DELETE FROM GeoIndex
  WHERE asset_id IN (
    SELECT Asset.asset_id
    FROM Asset
    WHERE COALESCE(Asset.geotag_source_id, Asset.asset_id) = NEW.asset_id
  );

  INSERT INTO GeoIndex(
    asset_id, lat_min, lat_max, lon_min, lon_max, rep_file_id, is_hidden
  )
  SELECT
    Asset.asset_id,
    NEW.gps_lat_float,
    NEW.gps_lat_float,
    NEW.gps_lon_float,
    NEW.gps_lon_float,
    Asset.rep_file_id,
    Asset.is_hidden
  FROM Asset
  WHERE COALESCE(Asset.geotag_source_id, Asset.asset_id) = NEW.asset_id
    AND NEW.gps_latitude IS NOT NULL
    AND NEW.gps_longitude IS NOT NULL;
END;

CREATE TRIGGER GeoIndex_Delete_Asset
BEFORE DELETE
ON Asset
BEGIN
  DELETE FROM GeoIndex WHERE GeoIndex.asset_id = OLD.asset_id;
END;

CREATE TRIGGER GeoIndex_Delete_AssetGeotag
BEFORE DELETE
ON AssetGeotag
BEGIN
  DELETE FROM GeoIndex
  WHERE asset_id IN (
    SELECT Asset.asset_id
    FROM Asset
    WHERE COALESCE(Asset.geotag_source_id, Asset.asset_id) = OLD.asset_id
  );
END;
