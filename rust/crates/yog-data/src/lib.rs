//! Yog Data: Substrate Data (one model, text, binary, frames and schemas)
//! with Yog's domain declared over it — the kinds of content, tags, mod
//! resources, translation keys, texts players read, images and colours.
//! See `docs/design/yog-data.md`.
//!
//! Everything of Substrate Data is here as it is (`yog_data::Value`,
//! `yog_data::Schema`, `yog_data::to_bytes`); Yog's own types are the
//! modules below.

pub use substrate_data::*;

mod built_in;
mod color;
mod content;
mod data_limits;
mod expected;
pub mod export;
pub mod found;
mod game_value;
mod image;
mod meaning;
pub mod nbt;
mod res;
mod shown;
pub mod snbt;
mod tag;
pub mod ydata;

pub use built_in::built_in;
pub use color::Color;
pub use content::{BlockId, EntityId, ItemId, RecipeId, kinds};
pub use data_limits::DataLimits;
pub use expected::expected;
pub use game_value::{DataCompound, DataKind, DataList, DataValue};
pub use image::Image;
pub use meaning::Meaning;
pub use res::{Res, is_key as is_res_key};
pub use shown::{Lang, Text, TextOf};
pub use tag::{AnyRefOrTag, ItemIdOrTag, OneOrTag, TagId};
