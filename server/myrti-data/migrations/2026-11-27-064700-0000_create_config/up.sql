CREATE TABLE IgnorePathGlob (
  glob_id INTEGER PRIMARY KEY NOT NULL
  , root_dir_id INTEGER
  , pattern TEXT NOT NULL
  , is_include INTEGER NOT NULL
  , CONSTRAINT bool_is_include CHECK (is_include IN (0, 1))
  , CONSTRAINT nonempty_pattern CHECK (pattern <> '')
  , UNIQUE (root_dir_id, pattern)
  , FOREIGN KEY (root_dir_id) REFERENCES AssetRootDir(asset_root_dir_id)
) STRICT;

CREATE TABLE VideoQualityLadder (
  rung_id INTEGER PRIMARY KEY NOT NULL
  , size INTEGER NOT NULL CHECK (size > 0)
  , bitrate INTEGER NOT NULL CHECK (bitrate > 0)
) STRICT;

INSERT INTO VideoQualityLadder(size, bitrate) VALUES
  (1080, 3500)
  , (764, 1800)
  , (372, 600)
;

CREATE TABLE DisableVideoTranscodingGlob(
  glob_id INTEGER PRIMARY KEY NOT NULL
  , root_dir_id INTEGER
  , pattern TEXT NOT NULL
  , is_include INTEGER NOT NULL
  -- 0: only disable representation ladder
  -- 1: also disable transcoding original even if codec not supported
  , kind INTEGER NOT NULL
  , CONSTRAINT bool_is_include CHECK (is_include IN (0, 1))
  , CONSTRAINT nonempty_pattern CHECK (pattern <> '')
  , CONSTRAINT enum_glob_kind CHECK (kind IN (0, 1))
  , CONSTRAINT unique_pattern UNIQUE (root_dir_id, pattern)
  , FOREIGN KEY (root_dir_id) REFERENCES AssetRootDir(asset_root_dir_id)
) STRICT;

CREATE UNIQUE INDEX index_unique_disable_video_transcoding_globs_all_roots ON DisableVideoTranscodingGlob(pattern)
WHERE root_dir_id IS NULL;

INSERT INTO DisableVideoTranscodingGlob(pattern, is_include, kind) VALUES ('*', 0, 1);
