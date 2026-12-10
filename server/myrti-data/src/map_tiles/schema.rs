diesel::table! {
    TileData (tile_data_id) {
        tile_data_id -> BigInt,
        tile_data -> Blob
    }
}

diesel::table! {
    TileRef (tile_z, tile_x, tile_y) {
        tile_data_id -> BigInt,
        tile_z -> BigInt,
        tile_x -> BigInt,
        tile_y -> BigInt,
    }
}

diesel::table! {
    Metadata (key) {
        key -> Text,
        value -> Nullable<Text>,
    }
}

diesel::view! {
    Tile {
        tile_z -> BigInt,
        tile_x -> BigInt,
        tile_y -> BigInt,
        tile_data -> Blob,
    }
}

diesel::allow_tables_to_appear_in_same_query!(TileData, TileRef, Tile);
