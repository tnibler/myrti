CREATE TABLE TileData (
  tile_data_id INTEGER PRIMARY KEY NOT NULL
  , tile_data BLOB NOT NULL
) STRICT;

CREATE TABLE TileRef (
  tile_z INTEGER NOT NULL
  , tile_x INTEGER NOT NULL
  , tile_y INTEGER NOT NULL
  , tile_data_id INTEGER NOT NULL
  , PRIMARY KEY (tile_z, tile_x, tile_y)
  , FOREIGN KEY (tile_data_id) REFERENCES TileData(tile_data_id)
  , CONSTRAINT valid_zoom CHECK (tile_z >= 0 AND tile_z < 128)
  , CONSTRAINT valid_x CHECK (tile_x >= 0 AND tile_x < POW(2, tile_z))
  , CONSTRAINT valid_y CHECK (tile_y >= 0 AND tile_y < POW(2, tile_z))
) WITHOUT ROWID, STRICT;

CREATE VIEW Tile AS
SELECT TileRef.tile_z
, TileRef.tile_x
, TileRef.tile_y
, TileData.tile_data
FROM TileRef, TileData WHERE TileData.tile_data_id = TileRef.tile_data_id;

CREATE UNIQUE INDEX index_tileref on TileRef(tile_z, tile_x, tile_y);

CREATE TABLE Metadata (
  key TEXT PRIMARY KEY NOT NULL
  , value TEXT
) STRICT;
