CREATE TABLE RevGeocodeResult (
  result_id INTEGER PRIMARY KEY NOT NULL
  , provider TEXT NOT NULL
  , request_lat REAL NOT NULL
  , request_lon REAL NOT NULL
  , request_data BLOB
  , response TEXT NOT NULL
  , is_error INTEGER NOT NULL
  -- bounding box of result feature
  , lat_min REAL
  , lon_min REAL
  , lat_max REAL
  , lon_max REAL
  , timestamp INTEGER NOT NULL DEFAULT (unixepoch())
  , CONSTRAINT valid_coord_range CHECK (
      -180.0 <= MIN(request_lon, lon_min, lon_max)
      AND MAX(request_lon, lon_min, lon_max) <= 180.0
      AND -90.0 <= MIN(request_lat, lat_min, lat_max)
      AND MAX(request_lat, lat_min, lat_max) <= 90.0
  )
  , CONSTRAINT nullable_bbox CHECK (
      (lat_min IS NULL AND lat_max IS NULL AND lon_min IS NUlL AND lon_max IS NULL AND is_error = 1)
      OR (lat_min IS NOT NULL AND lat_max IS NOT NULL AND lon_min IS NOT NUlL AND lon_max IS NOT NULL AND is_error = 0)
  )
) STRICT;

CREATE VIRTUAL TABLE RevGeocodeIndex USING rtree(
    result_id
    , request_lat_min
    , request_lat_max
    , request_lon_min
    , request_lon_max
);

CREATE TABLE AssetGeocode (
   asset_id INTEGER PRIMARY KEY NOT NULL
   , geocode_result_id INTEGER NOT NULL
   , FOREIGN KEY (asset_id) REFERENCES Asset(asset_id)
   , FOREIGN KEY (geocode_result_id) REFERENCES RevGeocodeResult(result_id)
) STRICT;
