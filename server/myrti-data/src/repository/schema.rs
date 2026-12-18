use crate::repository::schema_config;

diesel::table! {
    Album (album_id) {
        album_id -> BigInt,
        name -> Nullable<Text>,
        description -> Nullable<Text>,
        created_at -> BigInt,
        changed_at -> BigInt,
    }
}

diesel::table! {
    AlbumItem (album_item_id) {
        album_item_id -> BigInt,
        album_id -> BigInt,
        ty -> Integer,
        asset_id -> Nullable<BigInt>,
        text -> Nullable<Text>,
        idx -> Integer,
    }
}

diesel::table! {
    Asset (asset_id) {
        asset_id -> BigInt,
        asset_type -> Integer,
        rep_file_id -> BigInt,
        is_hidden -> Integer,
        taken_date -> BigInt,
        timezone_offset -> Nullable<Text>,
        timezone_info -> Integer,
        series_id -> Nullable<BigInt>,
        is_series_selection -> Nullable<Integer>,
        geotag_source_id -> Nullable<BigInt>,
    }
}

diesel::table! {
    AssetGeotag (asset_id) {
        asset_id -> BigInt,
        gps_source -> Integer,
        gps_latitude -> Nullable<BigInt>,
        gps_longitude -> Nullable<BigInt>,
    }
}

diesel::table! {
    AssetFile (file_id) {
        file_id -> BigInt,
        asset_id -> BigInt,
        asset_type -> Integer,
        root_dir_id -> BigInt,
        file_path -> Text,
        file_type -> Text,
        hash -> Binary,
        added_at -> BigInt,
        verified_at -> BigInt,
        deleted_on_disk -> Integer,
        width -> Integer,
        height -> Integer,
        rotation_correction -> Integer,
        mirror_correction -> Integer,
        thumb_hash -> Nullable<Text>,
        exiftool_output -> Blob,
    }
}

diesel::table! {
    VideoFile (file_id) {
        file_id -> BigInt,
        asset_type -> Integer,
        ffprobe_output -> Binary,
        video_codec_name -> Text,
        video_bitrate -> Nullable<BigInt>,
        video_duration_ms -> Nullable<BigInt>,
        audio_codec_name -> Nullable<Text>,
        original_streaming -> Nullable<Integer>,
        dash_index_disabled -> Integer,
        original_streaming_state -> Nullable<Integer>,
        max_iframe_interval -> Nullable<Integer>,
        frame_rate_num -> Nullable<Integer>,
        frame_rate_denom -> Nullable<Integer>,
    }
}

diesel::table! {
    ImageFile (file_id) {
        file_id -> BigInt,
        asset_type -> Integer,
        image_format_name -> Text,
    }
}

diesel::table! {
    AssetRootDir (asset_root_dir_id) {
        asset_root_dir_id -> BigInt,
        path -> Text,
    }
}

diesel::table! {
    AssetThumbnail (thumbnail_id) {
        thumbnail_id -> BigInt,
        file_id -> BigInt,
        ty -> Integer,
        width -> Integer,
        height -> Integer,
        format_name -> Text,
    }
}

diesel::table! {
    AudioRepresentation (audio_repr_id) {
        audio_repr_id -> BigInt,
        file_id -> BigInt,
        name -> Text,
        created_status -> Integer,
        codec_name -> Text,
    }
}

diesel::table! {
    DataDir (id) {
        id -> Integer,
        path -> Text,
    }
}

diesel::table! {
    DuplicateFile (dup_file_id) {
        dup_file_id -> BigInt,
        file_id -> BigInt,
        root_dir_id -> BigInt,
        file_path -> Text,
        added_at -> BigInt,
        verified_at -> BigInt,
    }
}

diesel::table! {
    ImageRepresentation (image_repr_id) {
        image_repr_id -> BigInt,
        file_id -> BigInt,
        format_name -> Text,
        width -> Integer,
        height -> Integer,
        file_size -> BigInt,
        file_key -> Text,
    }
}

diesel::table! {
    AlbumThumbnail (thumbnail_id) {
        thumbnail_id -> BigInt,
        album_id -> BigInt,
        format_name -> Text,
        width -> Integer,
        height -> Integer,
        file_key -> Text,
    }
}

diesel::table! {
    AssetSeries (series_id) {
        series_id -> BigInt,
        series_type -> Integer,
        is_auto -> Integer,
    }
}

diesel::table! {
    DeletedAutoAssetSeries (id) {
        id -> BigInt,
        asset_id -> BigInt,
        series_id -> BigInt,
    }
}

diesel::table! {
    TimelineGroup (timeline_group_id) {
        timeline_group_id -> BigInt,
        name -> Nullable<Text>,
        created_at -> BigInt,
        changed_at -> BigInt,
    }
}

diesel::table! {
    TimelineGroupItem (timeline_group_item_id) {
        timeline_group_item_id -> BigInt,
        group_id -> BigInt,
        asset_id -> Nullable<BigInt>,
        series_id -> Nullable<BigInt>,
    }
}

diesel::table! {
    AssetsInTimelineGroup (asset_id) {
        group_id -> BigInt,
        asset_id -> BigInt,
    }
}

diesel::table! {
    TimelineMonth(timeline_month_id)  {
        timeline_month_id -> BigInt,
        start_of_month -> BigInt,
        section_idx -> BigInt,
        num_assets -> Integer,
        total_width -> Double,
    }
}

diesel::table! {
    TimelineSection (section_idx) {
        section_idx -> BigInt,
        section_len -> Integer,
        total_width -> Double,
        digest -> BigInt,
    }
}

diesel::table! {
    VideoRepresentation (video_repr_id) {
        video_repr_id -> BigInt,
        file_id -> BigInt,
        name -> Text,
        created_status -> Integer,
        codec_name -> Text,
        width -> Nullable<Integer>,
        height -> Nullable<Integer>,
        bitrate_cap -> Nullable<BigInt>,
        bitrate_final -> Nullable<BigInt>,
    }
}

diesel::table! {
    TimelineItem (asset_id) {
        asset_id -> BigInt,
        taken_date -> BigInt,
        series_id -> Nullable<BigInt>,
        series_date -> Nullable<BigInt>,
        group_id -> Nullable<BigInt>,
        group_date -> Nullable<BigInt>,
        sort_date -> BigInt,
        segment_date -> Text,
        section_idx -> BigInt,
        segment_id -> Integer,
        segment_split_idx -> Nullable<Integer>,
        is_dirty -> Integer,
        start_of_month -> BigInt,
    }
}

diesel::table! {
    DashSegmentCache (dash_cache_id) {
        dash_cache_id -> BigInt,
        file_id -> BigInt,
        file_name -> Text,
        size -> Nullable<BigInt>,
        status -> Integer,
        created_at -> BigInt,
        accessed_at -> BigInt,
    }
}

diesel::table! {
    GeoIndex (asset_id) {
        asset_id -> BigInt,
        lat_min -> Double,
        lat_max -> Double,
        lon_min -> Double,
        lon_max -> Double,
        rep_file_id -> BigInt,
        is_hidden -> Integer,
    }
}

diesel::table! {
    RevGeocodeResult (result_id) {
        result_id -> BigInt,
        provider -> Text,
        request_lat -> Double,
        request_lon -> Double,
        request_data -> Nullable<Binary>,
        response -> Text,
        is_error -> Integer,
        lat_min -> Nullable<Double>,
        lon_min -> Nullable<Double>,
        lat_max -> Nullable<Double>,
        lon_max -> Nullable<Double>,
    }
}

diesel::table! {
    RevGeocodeIndex (result_id) {
        result_id -> BigInt,
        request_lat_min -> Double,
        request_lon_min -> Double,
        request_lat_max -> Double,
        request_lon_max -> Double,
    }
}

diesel::table! {
    AssetGeocode (asset_id) {
        asset_id -> BigInt,
        geocode_result_id -> BigInt,
    }
}

diesel::view! {
    ImageRepresentationsJson {
        file_id -> BigInt,
        image_representations -> Text,
    }
}

diesel::joinable!(AlbumItem -> Album (album_id));
diesel::joinable!(AlbumItem -> Asset (asset_id));
diesel::joinable!(AlbumThumbnail -> Album (album_id));
diesel::joinable!(AssetFile -> AssetRootDir (root_dir_id));
diesel::joinable!(Asset -> AssetSeries (series_id));
diesel::joinable!(VideoFile -> AssetFile (file_id));
diesel::joinable!(ImageFile -> AssetFile (file_id));
diesel::joinable!(AssetThumbnail -> AssetFile (file_id));
diesel::joinable!(AudioRepresentation -> VideoFile (file_id));
diesel::joinable!(DuplicateFile -> AssetFile (file_id));
diesel::joinable!(DuplicateFile -> AssetRootDir (root_dir_id));
diesel::joinable!(ImageRepresentation -> ImageFile (file_id));
diesel::joinable!(TimelineItem -> Asset (asset_id));
diesel::joinable!(TimelineGroupItem -> TimelineGroup (group_id));
diesel::joinable!(VideoRepresentation -> VideoFile (file_id));
diesel::joinable!(DeletedAutoAssetSeries -> Asset (asset_id));
diesel::joinable!(AssetsInTimelineGroup -> Asset (asset_id));
diesel::joinable!(AssetsInTimelineGroup -> TimelineGroup (group_id));
diesel::joinable!(GeoIndex -> Asset (asset_id));
diesel::joinable!(GeoIndex -> TimelineItem (asset_id));
diesel::joinable!(RevGeocodeIndex -> RevGeocodeResult (result_id));
diesel::joinable!(AssetGeocode -> Asset (asset_id));
diesel::joinable!(AssetGeocode -> TimelineItem (asset_id));
diesel::joinable!(AssetGeocode -> RevGeocodeResult (geocode_result_id));

diesel::allow_tables_to_appear_in_same_query!(
    Album,
    AlbumItem,
    AlbumThumbnail,
    Asset,
    AssetFile,
    AssetGeocode,
    AssetRootDir,
    AssetThumbnail,
    AudioRepresentation,
    DataDir,
    DuplicateFile,
    ImageFile,
    ImageRepresentation,
    TimelineGroup,
    TimelineGroupItem,
    AssetSeries,
    VideoRepresentation,
    TimelineSection,
    TimelineMonth,
    DeletedAutoAssetSeries,
    AssetGeotag,
    VideoFile,
    TimelineItem,
    AssetsInTimelineGroup,
    GeoIndex,
    ImageRepresentationsJson,
    schema_config::AcceptableVideoCodec,
    schema_config::AcceptableAudioCodec,
    schema_config::VideoQualityLadder,
    RevGeocodeResult,
    RevGeocodeIndex,
);
