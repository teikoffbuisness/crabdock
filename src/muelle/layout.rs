// Copyright (c) 2026 Muelle contributors. MIT, see THIRD-PARTY-NOTICES.txt.
// Adapted from crafter-station/Muelle @ 0e9251c61ad026835f8a59d8a04be04d297934ff.
//! apps/dock/src/menubar/{island,merged}.rs
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Island {
    Music,
    #[default]
    Usage,
}
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub left: f32,
    pub right: f32,
}
impl Span {
    pub fn width(self) -> f32 {
        self.right - self.left
    }
}
const ISLAND_SINGLE_WIDTH: f32 = 145.;
const SHOULDER: f32 = 12.;
pub const HEIGHT: f32 = 28.;
pub const ISLAND_HOVER_DELAY_MS: u64 = 150;
pub const ISLAND_EXPANDED_WIDTH: f32 = 440.;
pub const VISUALIZER_ROOM: f32 = 22.;
pub fn trigger_layout_sized(
    bounds: Span,
    center: f32,
    scale: f32,
    music_desired: Option<f32>,
    providers: usize,
) -> [(Island, Option<Span>); 2] {
    let px = |v: f32| (v * scale).round();
    let mut result = [(Island::Music, None), (Island::Usage, None)];
    let music = music_desired.is_some();
    let gap = if music && providers > 0 { px(8.0) } else { 0.0 };
    let music_width = music_desired
        .map(|w| w.clamp(px(92.0), px(214.0)))
        .unwrap_or(0.0);
    let usage_width = match providers {
        0 => 0.0,
        1 => px(ISLAND_SINGLE_WIDTH),
        count => px(134.0 * count as f32),
    };
    let total = music_width + usage_width;
    let available = (bounds.width() - gap).min(total);
    if total == 0.0 || available < px(if gap > 0.0 { 85.0 } else { 42.0 }) {
        return result;
    }
    let music_width = if gap > 0.0 {
        (available * music_width / total)
            .round()
            .clamp(px(42.0), available - px(42.0))
    } else if music {
        available
    } else {
        0.0
    };
    let left = (center - (available + gap) / 2.0)
        .clamp(
            bounds.left,
            (bounds.right - available - gap).max(bounds.left),
        )
        .round();
    if music {
        result[0].1 = Some(Span {
            left,
            right: left + music_width,
        });
    }
    if providers > 0 {
        result[1].1 = Some(Span {
            left: left + music_width + gap,
            right: left + available + gap,
        });
    }
    result
}
/// As wide as the island or what the popup needs, whichever is more, centred
/// on the island and kept on the screen.
pub fn merged_span(island: Span, content: f32, width: f32, scale: f32) -> Span {
    let wide = (content.max(island.width()) + 2.0 * (SHOULDER * scale).round()).min(width);
    let left = ((island.left + island.right - wide) / 2.0)
        .clamp(0.0, width - wide)
        .round();
    Span {
        left,
        right: left + wide.round(),
    }
}

/// The part of the grown notch between its shoulders.
pub fn content_span(merged: Span, scale: f32) -> Span {
    let shoulder = (SHOULDER * scale).round();
    Span {
        left: merged.left + shoulder,
        right: merged.right - shoulder,
    }
}
/// The part of the grown notch in view, from the screen edge down.
#[derive(Clone, Copy)]
pub struct Reveal {
    pub left: f32,
    pub width: f32,
    pub height: f32,
}

impl Reveal {
    /// `share` of the way from this one to `other`.
    pub fn towards(self, other: Reveal, share: f32) -> Reveal {
        let mix = |from: f32, to: f32| from + (to - from) * share;
        Reveal {
            left: mix(self.left, other.left),
            width: mix(self.width, other.width),
            height: mix(self.height, other.height),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn centered_notch() {
        let parts = trigger_layout_sized(
            Span {
                left: 0.,
                right: 1920.,
            },
            960.,
            1.,
            Some(194.),
            2,
        );
        assert_eq!(parts[0].1.unwrap().left, 725.);
        assert_eq!(parts[1].1.unwrap().right, 1195.);
    }
}
