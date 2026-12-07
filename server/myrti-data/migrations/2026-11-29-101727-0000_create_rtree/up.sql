CREATE VIRTUAL TABLE GeoIndex USING rtree(
    asset_id
    , lat_min
    , lat_max
    , lon_min
    , lon_max
    , +rep_file_id INTEGER
    , +is_hidden INTEGER
);

CREATE TRIGGER GeoIndex_Insert_Asset
AFTER INSERT
ON Asset
BEGIN
    INSERT INTO GeoIndex(asset_id, lat_min, lat_max, lon_min, lon_max, rep_file_id, is_hidden)
    SELECT Asset.asset_id
    , Asset.gps_lat_float
    , Asset.gps_lat_float
    , Asset.gps_lon_float
    , Asset.gps_lon_float
    , Asset.rep_file_id
    , Asset.is_hidden
    FROM Asset
    WHERE Asset.asset_id = NEW.asset_id
    AND Asset.gps_lat_float IS NOT NULL
    AND Asset.gps_lon_float IS NOT NULL;
END;

CREATE TRIGGER GeoIndex_Delete_Asset
BEFORE DELETE
ON Asset
BEGIN
    DELETE FROM GeoIndex WHERE GeoIndex.asset_id = OLD.asset_id;
END;

CREATE TRIGGER GeoIndex_Update_Asset
AFTER UPDATE OF gps_lat_float, gps_lon_float, is_hidden, rep_file_id
ON Asset
BEGIN
   UPDATE GeoIndex
   SET lat_min = NEW.gps_lat_float
   , lat_max = NEW.gps_lat_float
   , lon_min = NEW.gps_lon_float
   , lon_max = NEW.gps_lon_float
   , rep_file_id = NEW.rep_file_id
   , is_hidden = NEW.is_hidden
   WHERE GeoIndex.asset_id = NEW.asset_id;
END;
