CREATE TABLE VideoQualityLadder (
  size INTEGER NOT NULL CHECK (size > 0)
  , bitrate INTEGER NOT NULL CHECK (bitrate > 0)
) STRICT;

INSERT INTO VideoQualityLadder(size, bitrate) VALUES
  (1080, 3500)
  , (764, 1800)
  , (372, 600)
;
