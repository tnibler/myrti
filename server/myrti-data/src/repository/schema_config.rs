diesel::table! {
    IgnorePathGlob (glob_id) {
        glob_id -> BigInt,
        root_dir_id -> Nullable<BigInt>,
        pattern -> Text,
        is_include -> Integer,
    }
}

diesel::table! {
    VideoQualityLadder (rung_id) {
        rung_id -> BigInt,
        size -> Integer,
        bitrate -> BigInt,
    }
}

diesel::table! {
    DisableVideoTranscodingGlob (glob_id) {
        glob_id -> BigInt,
        root_dir_id -> Nullable<BigInt>,
        pattern -> Text,
        is_include -> Integer,
        kind -> Integer,
    }
}

diesel::table! {
    AcceptableVideoCodec (codec_name) {
        codec_name -> Text,
    }
}

diesel::table! {
    AcceptableAudioCodec (codec_name) {
        codec_name -> Text,
    }
}
