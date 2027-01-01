use std::cell::Cell;
use yog_gfx::Rect;
use yog_gfx::draw2d::{clip_text, fits_vertical};

fn measure(s: &str) -> f32 {
    s.chars().map(|c| if c == '界' { 8.0 } else { 5.0 }).sum()
}

fn reference(clip: Rect, text: &str, x: f32) -> Option<(&str, f32)> {
    let mut bounds: Vec<_> = text.char_indices().map(|(i, _)| i).collect();
    bounds.push(text.len());
    let mut first = 0;
    let mut last = bounds.len() - 1;
    let mut origin = x;
    while first < last && origin < clip.x - 0.5 {
        origin += measure(&text[bounds[first]..bounds[first + 1]]);
        first += 1;
    }
    while first < last
        && origin + measure(&text[bounds[first]..bounds[last]]) > clip.x + clip.w + 0.5
    {
        last -= 1;
    }
    (first < last).then(|| (&text[bounds[first]..bounds[last]], origin))
}

#[test]
fn clipping_matches_whole_scalar_reference() {
    for line in ["", "a", "Ж界é文", "ASCII text", "界界界", "a\u{301}🌱"] {
        for start in -48..49 {
            for size in 0..25 {
                let clip = Rect::from_edges(0.0, 0.0, size as f32, 20.0);
                let x = start as f32 * 0.5;
                assert_eq!(clip_text(clip, line, x, measure), reference(clip, line, x));
            }
        }
    }
}

#[test]
fn visible_slice_has_no_copy_and_one_measurement() {
    let text = String::from("Hello");
    let count = Cell::new(0);
    let clip = Rect::from_edges(0.0, 0.0, 30.0, 20.0);
    let (slice, origin) = clip_text(clip, &text, 0.0, |s| {
        count.set(count.get() + 1);
        measure(s)
    })
    .expect("whole line visible");
    assert_eq!((slice, origin, count.get()), (text.as_str(), 0.0, 1));
    assert_eq!(slice.as_ptr(), text.as_ptr());
    assert_eq!(clip_text(clip, &text, 31.0, measure), None);
}

#[test]
fn partial_labels_use_real_metrics_and_vertical_slack() {
    let clip = Rect::from_edges(0.0, 0.0, 15.0, 20.0);
    assert_eq!(clip_text(clip, "Ж界é文", -6.0, measure), Some(("é", 7.0)));
    assert!(fits_vertical(Some(clip), -0.5, 21.0));
    assert!(!fits_vertical(Some(clip), -0.51, 10.0));
    assert!(!fits_vertical(Some(clip), 0.0, 20.51));
    assert!(fits_vertical(None, -50.0, 100.0));
}
