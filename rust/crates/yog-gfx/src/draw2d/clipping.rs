//! Whole-glyph clipping for draw targets without a text scissor.

use yog_graphics::Rect;

/// GUI-pixel tolerance for clipping at rounded edges.
pub const CLIP_SLACK: f32 = 0.5;

/// Whether a vertical span fits within the optional clip rectangle.
pub fn fits_vertical(clip: Option<Rect>, y: f32, height: f32) -> bool {
    clip.is_none_or(|c| y >= c.y - CLIP_SLACK && y + height <= c.y + c.h + CLIP_SLACK)
}

/// Return the visible whole Unicode scalars and adjusted horizontal origin.
/// `width` measures the supplied text in the same GUI coordinates as `clip`.
/// The result borrows the original string and a fully visible line is measured once.
pub fn clip_text(
    clip: Rect,
    mut text: &str,
    mut x: f32,
    width: impl Fn(&str) -> f32,
) -> Option<(&str, f32)> {
    while x < clip.x - CLIP_SLACK {
        let ch = text.chars().next()?;
        let bytes = ch.len_utf8();
        x += width(&text[..bytes]);
        text = &text[bytes..];
    }
    while !text.is_empty() && x + width(text) > clip.x + clip.w + CLIP_SLACK {
        let (end, _) = text.char_indices().next_back()?;
        text = &text[..end];
    }
    (!text.is_empty()).then_some((text, x))
}
