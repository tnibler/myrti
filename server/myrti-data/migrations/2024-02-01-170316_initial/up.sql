CREATE TABLE AssetRootDir (
  asset_root_dir_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , path TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE DataDir (
  id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , path TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE AssetSeries (
  series_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  -- 0 unknown
  -- 1 burst shot
  -- 2 timelapse
  , series_type INTEGER NOT NULL
  , is_auto INTEGER NOT NULL
  , CONSTRAINT boolean_is_auto CHECK (is_auto IN (0, 1))
) STRICT;

CREATE TABLE Asset (
  asset_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  -- 1=Image, 2=Video
  , asset_type INTEGER NOT NULL
    CONSTRAINT enum_asset_type CHECK (asset_type IN (1, 2))
  , rep_file_id INTEGER NOT NULL UNIQUE
  , is_hidden INTEGER NOT NULL
    CONSTRAINT enum_is_hidden CHECK (is_hidden IN (0, 1))

  -- UTC timestamp in milliseconds since UNIX epoch
  , taken_date INTEGER NOT NULL
  -- "+03:00"
  , timezone_offset TEXT
  , timezone_info INTEGER NOT NULL

  , series_id INTEGER
  , is_series_selection INTEGER
    CONSTRAINT opt_cols_series CHECK ((series_id IS NULL) IS (is_series_selection IS NULL) AND is_series_selection IN (0, 1, NULL))

  , geotag_source_id INTEGER
  -- NULL: no link, geotag comes from this asset
  -- 0: automatic link
  -- 1: user link or link deleted by user
  , geotag_link_type INTEGER

  -- these are just to make some foreign keys work
  , CONSTRAINT unique_asset_type UNIQUE(asset_id, asset_type)
  , CONSTRAINT unique_asset_series UNIQUE(asset_id, series_id)

  -- timezone_offset NULL is only valid for timezone_info=UtcCertain, and NoTimestamp I guess?
  , CONSTRAINT enum_timezone_info CHECK (timezone_info IN (1, 2, 3, 4, 5, 6) AND (timezone_info IN (2, 6) OR timezone_offset IS NOT NULL))
  , FOREIGN KEY (rep_file_id, asset_type) REFERENCES AssetFile(file_id, asset_type)
  , UNIQUE(rep_file_id)
  , UNIQUE(rep_file_id, asset_type)
  , FOREIGN KEY (series_id) REFERENCES AssetSeries(series_id)
  , FOREIGN KEY (geotag_source_id) REFERENCES AssetGeotag(asset_id) DEFERRABLE INITIALLY DEFERRED
  , CONSTRAINT valid_geotag_source CHECK (
    geotag_source_id IS NOT asset_id
    AND (geotag_link_type IN (NULL, 0, 1))
    AND (geotag_link_type != 0 OR geotag_source_id IS NOT NULL)
  )
);

CREATE TABLE AssetFile (
  file_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  -- 1=Image, 2=Video
  , asset_type INTEGER NOT NULL
    CONSTRAINT enum_asset_type CHECK (asset_type IN (1, 2))
  , root_dir_id INTEGER NOT NULL
  , asset_id INTEGER NOT NULL
  , merge_reason INTEGER DEFAULT NULL
  , directory TEXT NOT NULL
  , filename TEXT NOT NULL
  , file_type TEXT NOT NULL -- FileType from exiftool
  , hash BLOB UNIQUE NOT NULL
  -- UTC timestamp in milliseconds since UNIX epoch
  , added_at INTEGER NOT NULL
  , deleted_on_disk INTEGER NOT NULL DEFAULT 0
    CONSTRAINT bool_deleted_on_disk CHECK (deleted_on_disk IN (0, 1))
  -- last time the file was checked on disk
  , verified_at INTEGER NOT NULL
    CONSTRAINT valid_verified_at CHECK (verified_at >= added_at)
  -- width and height of the image/video as it is displayed, all metadata taken into account
  , width INTEGER NOT NULL
  , height INTEGER NOT NULL
  -- rotation correction applied after exif/metadata rotation if that's still wrong
  , rotation_correction INTEGER NOT NULL DEFAULT 0
    CONSTRAINT enum_rotation_correction CHECK(rotation_correction IN (0, 1, 2, 3))
  -- 0: Nothing, 1: Horizontal, 2: Vertical, 3: Both
  , mirror_correction INTEGER NOT NULL DEFAULT 0
    CONSTRAINT enum_mirror_correction CHECK(mirror_correction IN (0, 1, 2, 3))
  , thumb_hash TEXT
  , exiftool_output TEXT NOT NULL
    CONSTRAINT valid_exiftool_json CHECK (
      json_type(exiftool_output) = 'array'
      AND json_type(exiftool_output, '$[0]') IS 'object'
      AND json_type(exiftool_output, '$[1]') IS 'object'
    )

  , file_path TEXT GENERATED ALWAYS AS (CASE WHEN directory = '' THEN filename ELSE CONCAT(directory, '/', filename) END) VIRTUAL
  , file_ext TEXT GENERATED ALWAYS AS (json_extract(exiftool_output, '$[0].File.FileTypeExtension')) VIRTUAL
  , file_stem TEXT GENERATED ALWAYS AS (
      CASE
         WHEN filename LIKE '%.' || file_ext
         THEN substr(filename, 1, length(filename) - length(file_ext) - 1)
         ELSE filename
       END
    ) STORED

  , FOREIGN KEY (asset_id, asset_type) REFERENCES Asset(asset_id, asset_type) DEFERRABLE INITIALLY DEFERRED
  , FOREIGN KEY (root_dir_id) REFERENCES AssetRootDir(asset_root_dir_id)
  , CONSTRAINT unique_path UNIQUE(root_dir_id, directory, filename)
  , CONSTRAINT unique_hash UNIQUE(hash)
  -- FKs in Video/ImageAsset need to reference a candidate key in Asset.
  -- Any set of columns (asset_id, ...) obviously fulfills that, but sqlite doesn't know so it needs an explicit index
  , CONSTRAINT unique_file_id_asset_id UNIQUE(file_id, asset_id)
  , CONSTRAINT unique_file_id_asset_type UNIQUE(file_id, asset_type)
) STRICT;

CREATE TABLE VideoFile (
  file_id INTEGER PRIMARY KEY NOT NULL
  , asset_type INTEGER NOT NULL DEFAULT 2
    CONSTRAINT const_asset_type CHECK (asset_type = 2)
  , ffprobe_output BLOB NOT NULL
  , video_codec_name TEXT NOT NULL
  , video_bitrate INTEGER
  , video_duration_ms INTEGER
  , audio_codec_name TEXT
  , frame_rate_num INTEGER
    CONSTRAINT valid_frame_rate_num CHECK(frame_rate_num IS NULL OR frame_rate_num > 0)
  , frame_rate_denom INTEGER
    CONSTRAINT valid_frame_rate_denom CHECK(frame_rate_denom IS NULL OR frame_rate_denom > 0)

  -- NULL: unknown
  -- 0: not streamable
  -- 1: video
  -- 2: audio
  -- 3: video+audio
  , original_streaming INTEGER
    CONSTRAINT enum_original_streaming CHECK(original_streaming IN (0, 1, 2, 3))
  , dash_index_disabled INTEGER NOT NULL
    CONSTRAINT bool_dash_index_disabled CHECK(dash_index_disabled IN (0, 1))
  -- NULL: unknown
  -- 0: DASH index not created, segmenter not run
  -- 1: DASH index created
  -- 2: regular DASH segmented
  , original_streaming_state INTEGER
    CONSTRAINT enum_original_streaming_state CHECK(original_streaming_state IN (NULL, 0, 1))
  -- interval in milliseconds
  , max_iframe_interval INTEGER

  , CONSTRAINT opt_cols_frame_rate CHECK((frame_rate_num IS NULL) = (frame_rate_denom IS NULL))
  , CONSTRAINT valid_original_streaming CHECK (
    CASE
      WHEN original_streaming IS NULL THEN original_streaming_state IS NULL
      WHEN original_streaming IS 0 THEN original_streaming_state IS NULL
      ELSE 1
    END
    AND CASE
      WHEN original_streaming_state IS 1 THEN dash_index_disabled IS 0
      WHEN original_streaming_state IS 2 THEN dash_index_disabled IS 1
      ELSE 1
    END
  )
  , UNIQUE(file_id)
  , FOREIGN KEY (file_id, asset_type) REFERENCES AssetFile(file_id, asset_type) DEFERRABLE INITIALLY DEFERRED
) STRICT;

CREATE TABLE ImageFile (
  file_id INTEGER PRIMARY KEY NOT NULL
  , asset_type INTEGER NOT NULL DEFAULT 1
    CONSTRAINT const_asset_type CHECK (asset_type = 1)
  , image_format_name TEXT NOT NULL
  , UNIQUE(file_id)
  , FOREIGN KEY (file_id, asset_type) REFERENCES AssetFile(file_id, asset_type) DEFERRABLE INITIALLY DEFERRED
) STRICT;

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

-- Extracted metadata used to identify files from the same camera, not necessarily primarily for display.
CREATE TABLE AssetFileDevice (
 file_id INTEGER PRIMARY KEY NOT NULL
 , asset_id INTEGER NOT NULL
 , directory TEXT NOT NULL
 , device_make TEXT
 , device_model TEXT
 , device_ident TEXT
 , lens_make TEXT
 , lens_model TEXT
 , lens_ident TEXT
 , FOREIGN KEY (file_id, asset_id, directory) REFERENCES AssetFile(file_id, asset_id, directory)
 , CONSTRAINT nonemtpy_strings CHECK (
     trim(device_make) != '' AND trim(device_model) != '' AND trim(device_ident) != ''
     AND trim(lens_make) != '' AND trim(lens_model) != '' AND trim(lens_ident) != ''
   )
) STRICT;
CREATE UNIQUE INDEX index_assetfile_file_asset_directory ON AssetFile(file_id, asset_id, directory);
CREATE INDEX index_AssetFile_directory ON AssetFile(directory);
CREATE INDEX index_AssetFileDevice_device ON AssetFileDevice(directory, device_make, device_model, device_ident);

CREATE TABLE DuplicateFile (
  dup_file_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , file_id INTEGER NOT NULL
  , root_dir_id INTEGER NOT NULL
  , file_path TEXT NOT NULL
  , added_at INTEGER NOT NULL
  -- last time the file was checked on disk
  , verified_at INTEGER NOT NULL
    CONSTRAINT valid_verified_at CHECK (verified_at >= added_at)
  , FOREIGN KEY (file_id) REFERENCES AssetFile(file_id)
  , FOREIGN KEY (root_dir_id) REFERENCES AssetRootDir(asset_root_dir_id)
  , UNIQUE(root_dir_id, file_path)
) STRICT;

CREATE TABLE AssetThumbnail (
  thumbnail_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , file_id INTEGER NOT NULL
  -- 0 = large original aspect ratio, 1 = small cropped square
  , ty INTEGER NOT NULL
    CONSTRAINT bool_ty CHECK(ty IN (0, 1))
  , width INTEGER NOT NULL
    CONSTRAINT valid_width CHECK(width > 0)
  , height INTEGER NOT NULL
    CONSTRAINT valid_height CHECK(height > 0)
  , format_name TEXT NOT NULL
  , FOREIGN KEY (file_id) REFERENCES AssetFile(file_id)
  , CONSTRAINT unique_thumbnail UNIQUE(file_id, ty, width, height, format_name)
) STRICT;

CREATE TABLE VideoRepresentation (
  video_repr_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , file_id INTEGER NOT NULL
  , name TEXT NOT NULL
    CONSTRAINT valid_name CHECK(NAME != '')
  , codec_name TEXT NOT NULL
  , width INTEGER
  , height INTEGER
  , bitrate_cap INTEGER
  , bitrate_final INTEGER
  , created_status INTEGER NOT NULL
    CONSTRAINT enum_created_status CHECK(created_status IN (0, 1))
  , CONSTRAINT opt_cols_status CHECK(created_status = 0 OR (
      width IS NOT NULL
      AND height IS NOT NULL
      AND bitrate_final IS NOT NULL
  ))
  , FOREIGN KEY (file_id) REFERENCES VideoFile(file_id)
) STRICT;

CREATE TABLE AudioRepresentation (
  audio_repr_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , file_id INTEGER NOT NULL
  , name TEXT NOT NULL
    CONSTRAINT valid_name CHECK(NAME != '')
  , codec_name TEXT NOT NULL
  , created_status INTEGER NOT NULL
    CONSTRAINT enum_created_status CHECK(created_status IN (0, 1))
  , FOREIGN KEY (file_id) REFERENCES VideoFile(file_id)
) STRICT;

CREATE TABLE ImageRepresentation (
  image_repr_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  -- 0: created automatically
  -- ?: for example in-camera jpeg bundled in raw file
  , repr_type INTEGER NOT NULL DEFAULT 0
  , file_id INTEGER NOT NULL
  , format_name TEXT NOT NULL
  , width INTEGER NOT NULL
  , height INTEGER NOT NULL
  , file_size INTEGER NOT NULL
  , file_key TEXT NOT NULL
  , FOREIGN KEY (file_id) REFERENCES ImageFile(file_id)
) STRICT;

CREATE VIEW ImageRepresentationsJson AS
SELECT ImageRepresentation.file_id
, json_group_array(
    json_object(
        'id', CAST(ImageRepresentation.image_repr_id AS TEXT)
        , 'format', ImageRepresentation.format_name
        , 'width', ImageRepresentation.width
        , 'height', ImageRepresentation.height
        , 'size', ImageRepresentation.file_size
    )
) AS image_representations
FROM ImageRepresentation
GROUP BY ImageRepresentation.file_id;

CREATE TABLE AlbumThumbnail (
  thumbnail_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , album_id INTEGER NOT NULL
  , format_name TEXT NOT NULL
  , width INTEGER NOT NULL
  , height INTEGER NOT NULL
  , file_key TEXT NOT NULL
  , FOREIGN KEY (album_id) REFERENCES Album(album_id)
  , UNIQUE (album_id, format_name, width, height)
  , UNIQUE (file_key)
) STRICT;

CREATE TABLE Album (
  album_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , name TEXT
  , description TEXT
  -- UTC timestamp in milliseconds since UNIX epoch
  , created_at INTEGER NOT NULL
  -- UTC timestamp in milliseconds since UNIX epoch
  , changed_at INTEGER NOT NULL
) STRICT;

-- -- surrogate key here because
-- -- https://dba.seriesexchange.com/a/761
CREATE TABLE AlbumItem (
  album_item_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , album_id INTEGER NOT NULL
  -- 1 = asset, 2 = text
  , ty INTEGER NOT NULL
  , asset_id INTEGER
  , text TEXT
  , idx INTEGER NOT NULL
  , UNIQUE(album_id, idx)
  , CONSTRAINT valid_type_data CHECK(
    (ty = 1 AND asset_id IS NOT NULL AND text IS NULL)
    OR
    (ty = 2 AND asset_id IS NULL AND text IS NOT NULL)
  )
  , FOREIGN KEY (album_id) REFERENCES Album(album_id)
  , FOREIGN KEY (asset_id) REFERENCES Asset(asset_id)
) STRICT;

CREATE INDEX album_id_index ON AlbumItem(album_id);

CREATE TABLE TimelineGroup (
  timeline_group_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , name TEXT
  -- UTC timestamp in milliseconds since UNIX epoch
  , created_at INTEGER NOT NULL
  -- UTC timestamp in milliseconds since UNIX epoch
  , changed_at INTEGER NOT NULL
) STRICT;

CREATE TABLE TimelineGroupItem (
  timeline_group_item_id INTEGER PRIMARY KEY AUTOINCREMENT NOT NULL
  , group_id INTEGER NOT NULL
  , asset_id INTEGER
  , series_id INTEGER
  , CONSTRAINT opt_cols_asset_series CHECK ((asset_id IS NOT NULL) OR (series_id IS NOT NULL))
  -- an Asset can only belong to one TimelineGroup
  , CONSTRAINT unique_asset UNIQUE(asset_id)
  -- Assets in an AssetSeries can not be part of different groups
  , CONSTRAINT unique_group_series UNIQUE(group_id, series_id)
  , CONSTRAINT unique_asset_series UNIQUE(asset_id, series_id)
  , CONSTRAINT foreign_asset_series FOREIGN KEY (asset_id, series_id) REFERENCES Asset(asset_id, series_id)
  , FOREIGN KEY (group_id) REFERENCES TimelineGroup(timeline_group_id)
) STRICT;

CREATE TABLE DashSegmentCache (
  dash_cache_id INTEGER PRIMARY KEY NOT NULL
  , file_id INTEGER NOT NULL
  , file_name TEXT NOT NULL
  , size INTEGER
  -- 0: creation started, not finished
  -- 1: created
  , status INTEGER NOT NULL
    CONSTRAINT enum_status CHECK(status IN (0, 1))
  , created_at INTEGER NOT NULL DEFAULT (unixepoch())
  , accessed_at INTEGER NOT NULL DEFAULT (unixepoch())
  , UNIQUE(file_id, file_name)
  , CONSTRAINT valid_status_size CHECK((status = 0 AND size IS NULL) OR (status = 1 AND size IS NOT NULL))
  , CONSTRAINT opt_cols_size CHECK(size IS NULL OR size > 0)
  , FOREIGN KEY (file_id) REFERENCES VideoFile(file_id)
) STRICT;

CREATE TRIGGER DashSegmentCache_Update_Accessed
AFTER UPDATE OF accessed_at
ON DashSegmentCache
BEGIN
  UPDATE DashSegmentCache SET accessed_at = (unixepoch())
  WHERE DashSegmentCache.file_id = NEW.file_id
  AND DashSegmentCache.file_name = NEW.file_name;
END;

-- =================== Configuration =======================

CREATE TABLE AcceptableVideoCodec (
  codec_name TEXT PRIMARY KEY NOT NULL
  , CONSTRAINT is_lowercase CHECK(LOWER(codec_name) = codec_name)
) STRICT;

CREATE TABLE AcceptableAudioCodec (
  codec_name TEXT PRIMARY KEY NOT NULL
  , CONSTRAINT is_lowercase CHECK(LOWER(codec_name) = codec_name)
) STRICT;

-- Assets in an AssetSeries can not belong to different TimelineGroups, so if one asset in a series is part of a group,
-- then logically the entire series is in the group. The view encapsulates that logic.
CREATE VIEW AssetsInTimelineGroup AS
SELECT COALESCE(series_group.asset_id, asset_group.asset_id) AS asset_id
	, TimelineGroupItem.group_id AS group_id
FROM TimelineGroupItem
LEFT JOIN Asset series_group ON series_group.series_id = TimelineGroupItem.series_id
LEFT JOIN Asset asset_group ON asset_group.asset_id = TimelineGroupItem.asset_id;

CREATE UNIQUE INDEX index_asset_repfile ON Asset(rep_file_id);
CREATE INDEX index_asset_date ON Asset(taken_date);
CREATE INDEX index_thumbnail_file ON AssetThumbnail(file_id);
CREATE INDEX index_imagerepr_file ON ImageRepresentation(file_id);
CREATE INDEX index_audiorepr_file ON AudioRepresentation(file_id);
CREATE INDEX index_videorepr_file ON VideoRepresentation(file_id);
CREATE INDEX index_asset_series ON Asset(series_id);
CREATE INDEX index_assetfile_asset ON AssetFile(asset_id);
CREATE INDEX index_timelinegroupitem_asset ON TimelineGroupItem(asset_id);
CREATE INDEX index_timelinegroupitem_group ON TimelineGroupItem(group_id);
CREATE INDEX index_timelinegroupitem_series ON TimelineGroupItem(series_id);
CREATE INDEX index_imagerepresentation_file_id ON ImageRepresentation(file_id);
CREATE INDEX index_videorepresentation_file_id ON VideoRepresentation(file_id);
CREATE INDEX index_dashcache_file_id_name ON DashSegmentCache(file_id, file_name);

CREATE INDEX index_asset_geotag_id ON Asset(COALESCE(geotag_source_id, asset_id));
CREATE INDEX index_asset_geotag_source_id ON Asset(geotag_source_id);
