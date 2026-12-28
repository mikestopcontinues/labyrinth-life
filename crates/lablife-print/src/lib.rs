//! Print-production pipeline for Labyrinth Life:
//! - Deterministic 120-card honeycomb layout, 384-tile triangular lattice, and unique 6-chip loops
//! - Spanning-tree 120-card maze-back generator respecting rotated center logo cutouts
//! - Unified `Card_N` (`90,090 / 84,084`) game-face, maze-back, and 16-power style-guide SVG renderers
//! - Pure-Rust PNG encoder and async The Game Crafter (`reqwest`) shipper
#![forbid(unsafe_code)]

pub mod error;
pub mod heap;
pub mod layout;
pub mod logo_cutout;
pub mod maze;
pub mod raster;
pub mod svg_game;
pub mod svg_maze;
pub mod tgc;
mod tgc_retry;
mod tgc_ship;

pub use error::{PrintError, PrintResult};
pub use heap::IndexedMinHeap;
pub use layout::{
    ChipLoop, ChipLoopInc, ChipLoopRegistry, Edge, EdgeKind, HexCoord, Joint, LayoutCard,
    MAZE_CHIPS, MazeChipDef, TileDir, build_layout_cards, build_layout_tiles, chip_loop_key,
    normalize_chip_loop, tile_direction,
};
pub use logo_cutout::{
    MAZE_LOGO_CUTOUT_HALF_H, MAZE_LOGO_CUTOUT_HALF_W, does_segment_intersect_logo_cutout,
    is_point_in_logo_cutout,
};
pub use maze::{GeneratedMaze, GeneratedMazeCard, MazeSegment, generate_maze};
pub use raster::{encode_rgba_png, rasterize_svg_file_to_png, rasterize_svg_file_to_png_async};
pub use svg_game::{render_game_card_svg, render_style_guide_svg};
pub use svg_maze::{missing_maze_chips, render_maze_card_svg};
pub use tgc::{
    DEFAULT_TGC_BASE_URL, TGC_CARD_PNG_HEIGHT, TGC_CARD_PNG_WIDTH, TgcCard, TgcClient, TgcConfig,
    TgcDeck, TgcFile, TgcFolder, ship_deck, ship_deck_with_async_rasterizer, ship_deck_with_client,
    ship_deck_with_rasterizer,
};
