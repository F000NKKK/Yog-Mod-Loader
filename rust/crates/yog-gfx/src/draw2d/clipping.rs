//! Whole-glyph clipping for draw targets without a text scissor.

use yog_graphics::{Rect, Vec2};

use super::Canvas2D;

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

/// Restricts drawing to the supplied viewport. A text line is drawn only
/// where complete glyphs fit. Coordinates and measurements remain in GUI pixels.
pub struct ClippedCanvas<'a> {
    canvas: &'a dyn Canvas2D,
    bounds: Rect,
    line_height: f32,
}

impl<'a> ClippedCanvas<'a> {
    pub fn new(canvas: &'a dyn Canvas2D, bounds: Rect, line_height: f32) -> Self {
        Self {
            canvas,
            bounds,
            line_height,
        }
    }

    pub fn bounds(&self) -> Rect {
        self.bounds
    }

    pub fn at(&self, local: Vec2) -> Vec2 {
        Vec2::new(self.bounds.x + local.x, self.bounds.y + local.y)
    }
}

impl Canvas2D for ClippedCanvas<'_> {
    fn fill(&self, min: Vec2, max: Vec2, color: u32) {
        let min = Vec2::new(min.x.max(self.bounds.x), min.y.max(self.bounds.y));
        let max = Vec2::new(
            max.x.min(self.bounds.right()),
            max.y.min(self.bounds.bottom()),
        );
        if max.x > min.x && max.y > min.y {
            self.canvas.fill(min, max, color);
        }
    }

    fn measure(&self, text: &str) -> f32 {
        self.canvas.measure(text)
    }

    fn text(&self, text: &str, at: Vec2, scale: f32, color: u32) {
        if !fits_vertical(Some(self.bounds), at.y, self.line_height * scale) {
            return;
        }
        let width = |t: &str| self.canvas.measure(t) * scale;
        if let Some((visible, x)) = clip_text(self.bounds, text, at.x, width) {
            self.canvas.text(visible, Vec2::new(x, at.y), scale, color);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Debug, PartialEq)]
    enum Command {
        Fill(Vec2, Vec2, u32),
        Text(String, Vec2, f32, u32),
    }

    #[derive(Default)]
    struct Recorder(RefCell<Vec<Command>>);

    impl Canvas2D for Recorder {
        fn fill(&self, min: Vec2, max: Vec2, color: u32) {
            self.0.borrow_mut().push(Command::Fill(min, max, color));
        }

        fn measure(&self, text: &str) -> f32 {
            text.chars().count() as f32 * 3.0
        }

        fn text(&self, text: &str, at: Vec2, scale: f32, color: u32) {
            self.0
                .borrow_mut()
                .push(Command::Text(text.to_owned(), at, scale, color));
        }
    }

    #[test]
    fn clipped_canvas_preserves_glyphs_coordinates_and_order() {
        let recorder = Recorder::default();
        let bounds = Rect::from_edges(10.0, 20.0, 22.0, 36.0);
        let canvas = ClippedCanvas::new(&recorder, bounds, 8.0);
        assert_eq!(canvas.at(Vec2::new(1.0, 2.0)), Vec2::new(11.0, 22.0));
        assert_eq!(canvas.measure("ёж"), 6.0);
        canvas.fill(Vec2::new(1.0, 21.0), Vec2::new(30.0, 50.0), 1);
        canvas.fill(Vec2::new(22.0, 22.0), Vec2::new(30.0, 30.0), 2);
        canvas.text("абвгде", Vec2::new(7.0, 20.0), 1.0, 3);
        canvas.text("not visible", Vec2::new(10.0, 29.0), 1.0, 4);
        canvas.text("аб", Vec2::new(10.0, 20.0), 2.0, 5);
        assert_eq!(
            recorder.0.into_inner(),
            [
                Command::Fill(Vec2::new(10.0, 21.0), Vec2::new(22.0, 36.0), 1),
                Command::Text("бвгд".to_owned(), Vec2::new(10.0, 20.0), 1.0, 3),
                Command::Text("аб".to_owned(), Vec2::new(10.0, 20.0), 2.0, 5),
            ]
        );
    }
}
