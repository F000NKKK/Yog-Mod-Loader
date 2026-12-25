//! Native debugger metadata shared by the compiler and object reader.
pub const SOURCE_MAP_FEATURE: &str = "debug-source-map";
pub const SOURCE_MAP_SECTION: &str = ".yogmap";
pub const SOURCE_MAP_MACH_SECTION: &str = "__yogmap";
pub const SOURCE_MAP_MACH_SEGMENT: &str = "__DATA";
pub const SOURCE_MAP_SYMBOL: &str = "__YOG_SCRIPT_SOURCE_MAP_V1";
/// Eight bytes, followed by a little-endian u32 JSON byte length.
pub const SOURCE_MAP_MAGIC: &[u8; 8] = b"YOGMAP01";
