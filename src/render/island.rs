// Copyright (c) 2026 Muelle contributors. MIT, see THIRD-PARTY-NOTICES.txt.
// Adapted from crafter-station/Muelle @ 0e9251c61ad026835f8a59d8a04be04d297934ff.
//! Backend port of gfx::island_shape, the compact row, usage rows and
//! classic transport panel from apps/dock/src/menubar. Units are DIPs.
use super::*;
use crate::muelle::layout::{Island as Panel, *};

const COMPACT_SLOT: f32 = 76.;
const CLAUDE: Ink = [217, 119, 87, 255];
const CODEX: Ink = [135, 190, 245, 255];
const AG: Ink = [93, 211, 164, 255];
const COLORS: [Ink; 3] = [CLAUDE, CODEX, AG];
const NAMES: [&str; 3] = ["Claude", "Codex", "Antigravity"];
/// Bars and figures at 90 % and above.
const WARN: Ink = [255, 84, 104, 255];
const USAGE_TOP: f32 = 42.;
fn card_height(i: usize, u: &crate::limits::Reading) -> f32 {
    if i == 2 && u.week.is_none() {
        USAGE_CARD - 36.
    } else {
        USAGE_CARD
    }
}
const USAGE_CARD: f32 = 140.;
const USAGE_GAP: f32 = 10.;

fn island_shape(width: f32, height: f32) -> Path {
    island_outline(width, height, true)
}
/// The notch silhouette. Without `closed` it is the visible rim only: the
/// sides and bottom, not the top edge glued to the screen border.
fn island_outline(width: f32, height: f32, closed: bool) -> Path {
    let shoulder = 12f32.min(width / 5.).min(height / 2.);
    let corner = 22f32.min(width / 2. - shoulder).min(height - shoulder);
    let mut sink = PathBuilder::new();
    if closed {
        sink.move_to(0., 0.);
        sink.line_to(width, 0.);
    } else {
        sink.move_to(width, 0.);
    }
    sink.cubic_to(
        width - shoulder,
        0.,
        width - shoulder,
        shoulder * 0.7,
        width - shoulder,
        shoulder,
    );
    sink.line_to(width - shoulder, height - corner);
    sink.cubic_to(
        width - shoulder,
        height - corner * 0.35,
        width - shoulder - corner * 0.35,
        height,
        width - shoulder - corner,
        height,
    );
    sink.line_to(shoulder + corner, height);
    sink.cubic_to(
        shoulder + corner * 0.35,
        height,
        shoulder,
        height - corner * 0.35,
        shoulder,
        height - corner,
    );
    sink.line_to(shoulder, shoulder);
    sink.cubic_to(shoulder, shoulder * 0.7, shoulder, 0., 0., 0.);
    if closed {
        sink.close();
    }
    sink.finish().unwrap()
}
fn mix(a: Ink, b: Ink, t: f32) -> Ink {
    let m = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    [m(a[0], b[0]), m(a[1], b[1]), m(a[2], b[2]), 255]
}
/// The cover's dominant vivid colour, pushed to a tone that reads on the island.
fn cover_tint(p: &Pixmap) -> Option<Ink> {
    let (mut sum, mut total) = ([0f32; 3], 0f32);
    for px in p.pixels().iter().step_by(3) {
        let c = px.demultiply();
        if c.alpha() < 200 {
            continue;
        }
        let rgb = [c.red(), c.green(), c.blue()].map(f32::from);
        let hi = rgb[0].max(rgb[1]).max(rgb[2]);
        let lo = rgb[0].min(rgb[1]).min(rgb[2]);
        let sat = (hi - lo) / 255.;
        let weight = sat * sat * (0.25 + hi / 255.) + 0.002;
        for i in 0..3 {
            sum[i] += rgb[i] * weight;
        }
        total += weight;
    }
    if total <= 0. {
        return None;
    }
    let avg = sum.map(|v| v / total);
    let mean = (avg[0] + avg[1] + avg[2]) / 3.;
    let vivid = avg.map(|v| (mean + (v - mean) * 1.4).max(0.));
    let hi = vivid[0].max(vivid[1]).max(vivid[2]);
    if hi < 8. {
        return None;
    }
    let k = 225. / hi;
    let c = vivid.map(|v| (v * k).clamp(0., 255.) as u8);
    Some([c[0], c[1], c[2], 255])
}
fn clock(t: u64) -> String {
    format!("{}:{:02}", t / 60, t % 60)
}
fn provider(a: &mut Canvas, index: usize, b: B, light: bool) {
    if let Some(p) = providers::icon(index, light) {
        a.stamp(p, b, false)
    } else {
        a.text(["Cl", "Cx", "Ag"][index], b, 12., true, true, COLORS[index]);
    }
}
pub struct Island<'a> {
    pub c: &'a Config,
    pub track: &'a Track,
    pub limits: &'a Limits,
    pub time: &'a str,
    pub toast: Option<&'a str>,
    pub open: f32,
    pub solo: f32,
    pub panel: Panel,
    pub hover: Option<usize>,
    pub levels: [u8; 4],
    /// Claude Code, Codex: working right now.
    pub agents: [bool; 3],
    /// Seconds, for small looping animations.
    pub phase: f32,
    /// Limits as drawn, easing towards the readings: [provider][5 h, 7 d].
    pub gauge: [[f32; 2]; 3],
    /// Last change and what is left of its flash (1 → 0).
    pub bump: [[(i16, f32); 2]; 3],
}
impl Island<'_> {
    fn ink(&self) -> Ink {
        if self.c.theme == Theme::Light {
            [27, 34, 45, 255]
        } else {
            [248, 249, 252, 255]
        }
    }
    pub fn music_width(track: &Track) -> f32 {
        if track.title.is_empty() {
            return 100.;
        }
        let label = pixels::text_width(&track.title, 13., true) + 3.;
        let max_text = 214. - 18. - 18. - 5. - VISUALIZER_ROOM - 12.;
        (18. + 18. + 5. + label.min(max_text) + VISUALIZER_ROOM + 12.)
            .clamp(100., 214.)
            .ceil()
    }
    fn count(&self) -> usize {
        self.limits
            .iter()
            .filter(|r| r.visible && self.c.limits)
            .count()
    }
    fn spans(&self) -> (Span, Option<Span>) {
        let (base, usage) = self.base_spans();
        if self.solo == 0. {
            return (base, usage);
        }
        let wide = if self.c.compact { 268. } else { 390. };
        let width = base.width() + (wide - base.width()) * self.solo;
        let extra = usage.map_or(0., |u| u.right - base.right) * (1. - self.solo);
        let left = 600. - (width + extra) * 0.5;
        let music = Span {
            left,
            right: left + width,
        };
        (
            music,
            usage.filter(|_| extra > 0.).map(|_| Span {
                left: music.right + 8. * (1. - self.solo),
                right: music.right + extra,
            }),
        )
    }
    fn base_spans(&self) -> (Span, Option<Span>) {
        let count = self.count();
        if self.c.compact {
            let w = if count == 0 { 86. } else { 70. };
            let right = if count == 0 {
                0.
            } else {
                count as f32 * COMPACT_SLOT + 20.
            };
            let left = 600. - (w + right) * 0.5;
            let music = Span {
                left,
                right: left + w,
            };
            return (
                music,
                (count > 0).then_some(Span {
                    left: music.right + 8.,
                    right: left + w + right,
                }),
            );
        }
        let [(_, music), (_, usage)] = trigger_layout_sized(
            Span {
                left: 0.,
                right: 1200.,
            },
            600.,
            1.,
            Some(Self::music_width(self.track)),
            count,
        );
        (music.unwrap(), usage)
    }
    pub fn split(&self) -> f32 {
        let (music, usage) = self.spans();
        usage.map_or(f32::INFINITY, |u| (music.right + u.left) * 0.5 - 600.)
    }
    /// Colour of the playing artwork, or the configured accent.
    fn tint(&self) -> Ink {
        self.track
            .cover
            .as_deref()
            .and_then(cover_tint)
            .unwrap_or_else(|| accent(self.c))
    }
    fn bg(&self) -> Ink {
        if self.c.theme == Theme::Light {
            [247, 249, 252, 255]
        } else {
            [10, 12, 17, 255]
        }
    }
    /// Transport buttons, relative to the panel centre: previous, play, next.
    fn button(i: usize) -> B {
        let size = if i == 1 { 42. } else { 36. };
        B::new(
            (i as f32 - 1.) * 58. - size / 2.,
            HEIGHT + 158. - size / 2.,
            size,
            size,
        )
    }
    pub fn hit(panel: Panel, x: f32, y: f32) -> Option<usize> {
        (panel == Panel::Music)
            .then(|| (0..3).find(|i| Self::button(*i).contains(x, y)))
            .flatten()
    }
    fn compact_player(&self, a: &mut Canvas, music: Span) {
        let left = music.left;
        let width = music.width();
        let ink = self.ink();
        let track = self.track;
        let active = !track.title.is_empty();
        if self.c.compact {
            if active {
                let x = left + 24.;
                if let Some(cover) = &track.cover {
                    let mut tile = Canvas::new(18., 18., a.s);
                    tile.stamp(cover, B::new(0., 0., 18., 18.), false);
                    let mut mask = Mask::new(tile.image.width(), tile.image.height()).unwrap();
                    mask.fill_path(
                        &rounded(B::new(0., 0., 18., 18.), 5.),
                        FillRule::Winding,
                        true,
                        tile.t,
                    );
                    tile.image.apply_mask(&mask);
                    a.stamp(&tile.image, B::new(x, 5., 18., 18.), false);
                } else {
                    a.text("♫", B::new(x, 0., 18., HEIGHT), 16., true, true, ink);
                }
                let tint = accent(self.c);
                let viz = left + width - 22. - 16. * self.solo;
                let title_width = viz - x - 32.;
                if title_width > 18. {
                    a.text(
                        &track.title,
                        B::new(x + 25., 0., title_width, HEIGHT),
                        13.,
                        true,
                        false,
                        alpha(ink, ((title_width - 18.) * 8.).min(255.) as u8),
                    );
                }
                if track.playing {
                    for (i, level) in self.levels.iter().enumerate() {
                        let h = ([5., 11., 8., 5.][i] + f32::from(*level) * 0.22)
                            .min(16.)
                            .round();
                        a.fill(
                            B::new(viz + i as f32 * 4., (HEIGHT - h) * 0.5, 2., h),
                            1.,
                            tint,
                        )
                    }
                } else {
                    for dx in [3., 9.] {
                        a.fill(B::new(viz + dx, 9., 3., 10.), 1.5, alpha(ink, 200))
                    }
                }
            } else {
                let shift = if self.count() == 0 { 0. } else { 9. };
                a.text(
                    self.time,
                    B::new(left + shift, 0., width, HEIGHT),
                    14.,
                    true,
                    true,
                    ink,
                )
            }
            return;
        }
        let side = 18.;
        let x = 23. + side;
        let right_pad = if self.count() > 0 {
            12. + 10. * self.solo
        } else {
            22.
        };
        let viz_room = if active { VISUALIZER_ROOM } else { 0. };
        let note_x = left + 18.;
        if let Some(cover) = &track.cover {
            let mut round = Canvas::new(18., 18., a.s);
            round.stamp(cover, B::new(0., 0., 18., 18.), false);
            let mut mask = Mask::new(round.image.width(), round.image.height()).unwrap();
            mask.fill_path(
                &PathBuilder::from_circle(9., 9., 9.).unwrap(),
                FillRule::Winding,
                true,
                round.t,
            );
            round.image.apply_mask(&mask);
            a.stamp(&round.image, B::new(note_x, 5., side, side), false);
        } else if !active {
            a.stroke(B::new(note_x + 2., 7., 14., 14.), 7., ink);
            a.fill(B::new(note_x + 8.5, 9., 1.2, 5.5), 0.6, ink);
            a.fill(B::new(note_x + 8.5, 13.5, 4., 1.2), 0.6, ink);
        } else {
            a.text("♫", B::new(note_x, 0., 18., HEIGHT), 16., true, true, ink)
        }
        a.text(
            if active { &track.title } else { self.time },
            B::new(left + x, 0., width - x - viz_room - right_pad, HEIGHT),
            if active { 13. } else { 15. },
            true,
            false,
            ink,
        );
        if active {
            let bars = if track.playing {
                mix(self.tint(), ink, 0.25)
            } else {
                alpha(ink, 110)
            };
            let viz_left = left + width - right_pad - 14.;
            for (i, level) in self.levels.iter().enumerate() {
                let scale = 0.2 + f32::from((*level).min(32)) * 0.025;
                let h = 12. * scale;
                a.fill(
                    B::new(viz_left + i as f32 * 4., (HEIGHT - h) / 2., 2., h),
                    1.,
                    bars,
                )
            }
        }
    }
    /// The figure as drawn: counts towards the reading after a change.
    fn amount(&self, i: usize, j: usize, q: &Option<crate::limits::Quota>) -> String {
        if q.is_some() {
            format!("{}%", self.gauge[i][j].round() as i32)
        } else {
            percent(q, self.c.show_remaining)
        }
    }
    fn compact_usage(&self, a: &mut Canvas, span: Span) {
        let inset = 13.;
        let half = (span.width() - 2. * inset) / self.count() as f32;
        let ink = self.ink();
        for (slot, (index, usage)) in self
            .limits
            .iter()
            .enumerate()
            .filter(|(_, r)| r.visible)
            .enumerate()
        {
            let left = span.left + inset + slot as f32 * half;
            if self.c.compact {
                let x = span.left + slot as f32 * COMPACT_SLOT + 8.;
                let light = self.c.theme == Theme::Light;
                provider(a, index, B::new(x, 5., 18., 18.), light);
                let value = usage
                    .credits
                    .iter()
                    .flatten()
                    .next()
                    .map_or_else(|| self.amount(index, 0, &usage.short), |n| n.to_string());
                let text = if self.agents[index] {
                    let tint = [CLAUDE, accent(self.c), AG][index];
                    mix(ink, tint, 0.58 + 0.20 * (self.phase * 4.).sin())
                } else {
                    ink
                };
                a.text(
                    &value,
                    B::new(x + 23., 0., 44., HEIGHT),
                    14.,
                    true,
                    false,
                    text,
                );
                continue;
            }
            let start = left + 21.;
            if self.agents[index] {
                // Three dots in a travelling wave, like someone typing.
                let ink = [CLAUDE, accent(self.c), AG][index];
                for j in 0..3 {
                    let t = self.phase * 7. - j as f32 * 0.9;
                    let up = t.sin().max(0.);
                    a.fill(
                        B::new(left + 3. + j as f32 * 5., 12.5 - up * 3., 3., 3.),
                        1.5,
                        alpha(ink, 120 + (up * 135.) as u8),
                    );
                }
            }
            provider(
                a,
                index,
                B::new(start, 5., 18., 18.),
                self.c.theme == Theme::Light,
            );
            let q = &usage.short;
            let tint = [CLAUDE, accent(self.c), AG][index];
            if let Some(n) = usage.credits.iter().flatten().next() {
                a.text(
                    &format!("{n} кр."),
                    B::new(start + 24., 0., 74., HEIGHT),
                    13.,
                    true,
                    false,
                    ink,
                );
                continue;
            }
            let flash = self.bump[index][0].1;
            a.text(
                &self.amount(index, 0, q),
                B::new(start + 25., 0., 46., HEIGHT),
                14.,
                true,
                false,
                mix(ink, tint, (flash * 1.6).min(1.)),
            );
            if q.is_some() {
                let (x, r) = (left + half - 16. - 9., 7.);
                if flash > 0. {
                    // A ripple leaving the ring when the reading changes.
                    let grow = 1. - flash;
                    a.image.stroke_path(
                        &PathBuilder::from_circle(x, 14., r + 2. + grow * 5.).unwrap(),
                        &paint(alpha(tint, (flash * flash * 200.) as u8)),
                        &Stroke {
                            width: 2.,
                            ..Default::default()
                        },
                        a.t,
                        None,
                    );
                }
                a.ring(x, 14., r, Some(self.gauge[index][0]), tint);
            }
        }
    }
    /// One provider card: identity on top, the 5-hour and weekly windows below.
    fn draw_usage_panel(&self, a: &mut Canvas, body: Span) {
        let (left, width) = (body.left, body.width());
        let light = self.c.theme == Theme::Light;
        let ink = self.ink();
        let grey = alpha(ink, if light { 150 } else { 140 });
        a.text(
            "Лимиты ИИ",
            B::new(left + 18., HEIGHT + 12., 180., 20.),
            13.,
            true,
            false,
            alpha(ink, 170),
        );
        let mode = if self.c.show_remaining {
            "% осталось"
        } else {
            "% использовано"
        };
        let n = pixels::text_width(mode, 12., false) + 4.;
        a.text(
            mode,
            B::new(left + width - 18. - n, HEIGHT + 14., n, 18.),
            12.,
            false,
            false,
            grey,
        );
        let mut y = HEIGHT + USAGE_TOP;
        for (i, u) in self.limits.iter().enumerate().filter(|(_, r)| r.visible) {
            let tint = [CLAUDE, accent(self.c), AG][i];
            let card = B::new(left + 10., y, width - 20., card_height(i, u));
            a.fill(card, 16., alpha(ink, if light { 6 } else { 14 }));
            a.stroke(card, 16., alpha(ink, if light { 22 } else { 18 }));
            let (cx, right) = (card.x + 14., card.x + card.w - 14.);
            let tile = B::new(cx, y + 14., 36., 36.);
            a.fill(tile, 11., alpha(tint, if light { 36 } else { 46 }));
            provider(a, i, B::new(tile.x + 7., tile.y + 7., 22., 22.), light);
            a.text(
                NAMES[i],
                B::new(cx + 48., y + 13., 160., 21.),
                16.,
                true,
                false,
                ink,
            );
            let age = u.age();
            let age = if u.sampled == 0 {
                age
            } else {
                if u.credits.iter().any(Option::is_some) {
                    format!("Остаток • {age}")
                } else {
                    format!("обновлено {age}")
                }
            };
            a.text(
                &age,
                B::new(cx + 48., y + 34., 200., 16.),
                12.,
                false,
                false,
                grey,
            );
            if self.agents[i] {
                // "Working" pill with the same travelling dots as the compact row.
                let pill = B::new(right - 92., y + 21., 92., 22.);
                a.fill(pill, 11., alpha(tint, if light { 34 } else { 44 }));
                a.stroke(pill, 11., alpha(tint, 70));
                for j in 0..3 {
                    let up = (self.phase * 7. - j as f32 * 0.9).sin().max(0.);
                    a.fill(
                        B::new(pill.x + 11. + j as f32 * 5., pill.y + 9.5 - up * 3., 3., 3.),
                        1.5,
                        alpha(tint, 160 + (up * 95.) as u8),
                    );
                }
                a.text(
                    "работает",
                    B::new(pill.x + 28., pill.y, pill.w - 32., pill.h),
                    11.5,
                    true,
                    false,
                    if light {
                        mix(tint, [0, 0, 0, 255], 0.35)
                    } else {
                        mix(tint, [255, 255, 255, 255], 0.35)
                    },
                );
            }
            if u.credits.iter().any(Option::is_some) {
                for (j, credit) in u.credits.iter().enumerate() {
                    if let Some(n) = credit {
                        let x = cx + j as f32 * (right - cx + 8.) / 2.;
                        let w = (right - cx - 8.) / 2.;
                        a.fill(B::new(x, y + 59., w, 33.), 9., alpha(tint, 24));
                        a.text(
                            &format!("{}   {n} кр.", ["Prompt", "Flow"][j]),
                            B::new(x, y + 59., w, 33.),
                            13.,
                            true,
                            true,
                            ink,
                        );
                    }
                }
                y += card.h + USAGE_GAP;
                continue;
            }
            for (j, (q, label)) in [(&u.short, "5 часов"), (&u.week, "7 дней")]
                .into_iter()
                .enumerate()
            {
                let label = if i == 2 {
                    if j == 1 && q.is_none() {
                        continue;
                    }
                    if q.is_none() {
                        "Квота"
                    } else {
                        &u.models[j]
                    }
                } else {
                    label
                };
                let my = y + 62. + j as f32 * 36.;
                let hot = q.as_ref().is_some_and(|q| q.used >= 90);
                let warn = if light {
                    mix(WARN, [0, 0, 0, 255], 0.15)
                } else {
                    WARN
                };
                let fill = if hot { warn } else { tint };
                let label_ink = if hot {
                    warn
                } else if q.is_none() {
                    grey
                } else {
                    alpha(ink, 215)
                };
                // One column for both reset captions.
                let w = if i == 2 {
                    108.
                } else {
                    ["5 часов", "7 дней"]
                        .map(|l| pixels::text_width(l, 12.5, false))
                        .into_iter()
                        .fold(0., f32::max)
                        + 3.
                };
                a.text(label, B::new(cx, my, w, 18.), 12.5, false, false, label_ink);
                if let Some(q) = q
                    && (q.reset.is_some() || q.estimate.is_some())
                {
                    let msg = format!(
                        "сброс через {}{}",
                        if q.reset.is_none() { "≈" } else { "" },
                        q.countdown()
                    );
                    a.text(
                        &msg,
                        B::new(cx + w + 8., my + 1., right - cx - w - 110., 17.),
                        12.,
                        false,
                        false,
                        grey,
                    );
                }
                let amount = self.amount(i, j, q);
                let (delta, flash) = self.bump[i][j];
                if flash > 0. && delta != 0 {
                    // "+13%" chip that fades out beside the figure.
                    let chip = format!("{}{}%", if delta > 0 { "+" } else { "−" }, delta.abs());
                    let cw = pixels::text_width(&chip, 11., true) + 14.;
                    let nw = pixels::text_width(&amount, 14., true);
                    let fade = (flash * 2.).min(1.);
                    let b = B::new(right - nw - 8. - cw, my, cw, 18.);
                    a.fill(
                        b,
                        9.,
                        alpha(tint, (fade * if light { 40. } else { 52. }) as u8),
                    );
                    a.text(
                        &chip,
                        b,
                        11.,
                        true,
                        true,
                        alpha(
                            if light {
                                mix(tint, [0, 0, 0, 255], 0.3)
                            } else {
                                mix(tint, [255, 255, 255, 255], 0.3)
                            },
                            (fade * 255.) as u8,
                        ),
                    );
                }
                let n = pixels::text_width(&amount, 14., true) + 3.;
                a.text(
                    &amount,
                    B::new(right - n + 3., my - 1., n, 20.),
                    14.,
                    true,
                    false,
                    if hot {
                        warn
                    } else if q.is_none() {
                        grey
                    } else {
                        ink
                    },
                );
                let bar = B::new(cx, my + 22., right - cx, 6.);
                let track = if hot {
                    alpha(warn, 40)
                } else if q.is_none() {
                    alpha(ink, 14)
                } else {
                    alpha(ink, if light { 26 } else { 30 })
                };
                a.fill(bar, 3., track);
                if q.is_some() {
                    let share = self.gauge[i][j] / 100.;
                    if share > 0. {
                        a.fill(
                            B::new(bar.x, bar.y, (bar.w * share).max(6.), bar.h),
                            3.,
                            fill,
                        );
                    }
                }
            }
            y += card.h + USAGE_GAP;
        }
    }
    fn player(&self, a: &mut Canvas, body: Span) {
        let t = self.track;
        let ink = self.ink();
        let grey = alpha(ink, 200);
        let left = body.left;
        let width = body.width();
        let center = left + width / 2.;
        let pad = 24.;
        // Artwork tile with soft corners, or a tinted placeholder.
        let tile = B::new(left + pad, HEIGHT + 14., 72., 72.);
        let tint = self.tint();
        // Soft halo in the artwork's colour.
        for k in 1..=6 {
            let g = k as f32 * 2.5;
            a.fill(
                B::new(
                    tile.x - g,
                    tile.y - g + 2.,
                    tile.w + 2. * g,
                    tile.h + 2. * g,
                ),
                14. + g,
                alpha(tint, 16 - 2 * k as u8),
            );
        }
        if let Some(cover) = &t.cover {
            let mut round = Canvas::new(tile.w, tile.h, a.s);
            round.stamp(cover, B::new(0., 0., tile.w, tile.h), false);
            let mut mask = Mask::new(round.image.width(), round.image.height()).unwrap();
            mask.fill_path(
                &rounded(B::new(0., 0., tile.w, tile.h), 14.),
                FillRule::Winding,
                true,
                round.t,
            );
            round.image.apply_mask(&mask);
            a.stamp(&round.image, tile, false);
        } else {
            a.fill(tile, 14., alpha(ink, 22));
            a.text("♫", tile, 30., true, true, alpha(ink, 170))
        }
        a.stroke(tile, 14., alpha(ink, 26));
        let text_left = tile.x + tile.w + 16.;
        let text_width = left + width - pad - text_left;
        let source = if t.source.is_empty() {
            "Сейчас играет"
        } else {
            &t.source
        };
        let dot = alpha(tint, if t.playing { 255 } else { 120 });
        a.fill(B::new(text_left, HEIGHT + 24., 6., 6.), 3., dot);
        a.text(
            source,
            B::new(text_left + 12., HEIGHT + 18., text_width - 12., 18.),
            12.,
            true,
            false,
            alpha(ink, 150),
        );
        a.text(
            if t.title.is_empty() {
                "Нет воспроизведения"
            } else {
                &t.title
            },
            B::new(text_left, HEIGHT + 40., text_width, 22.),
            16.,
            true,
            false,
            ink,
        );
        a.text(
            &t.artist,
            B::new(text_left, HEIGHT + 63., text_width, 18.),
            13.,
            false,
            false,
            grey,
        );
        // Timeline: elapsed · bar · duration on one row.
        if t.duration > 0 {
            let row = HEIGHT + 111.;
            let label = 44.;
            let bar = B::new(left + pad + label, row - 2., width - 2. * (pad + label), 4.);
            a.fill(bar, 2., alpha(ink, 40));
            let share = t.elapsed.min(t.duration) as f32 / t.duration as f32;
            let played = if self.c.theme == Theme::Light {
                mix(tint, [0, 0, 0, 255], 0.25)
            } else {
                mix(tint, [255, 255, 255, 255], 0.3)
            };
            a.fill(B::new(bar.x, bar.y, bar.w * share, bar.h), 2., played);
            a.fill(
                B::new(bar.x + bar.w * share - 5., row - 5., 10., 10.),
                5.,
                ink,
            );
            a.text(
                &clock(t.elapsed),
                B::new(left + pad, row - 9., label - 8., 18.),
                12.,
                false,
                false,
                grey,
            );
            let end = clock(t.duration);
            let n = pixels::text_width(&end, 12., false) + 3.;
            a.text(
                &end,
                B::new(left + width - pad - n, row - 9., n, 18.),
                12.,
                false,
                false,
                grey,
            )
        }
        let bg = self.bg();
        for i in 0..3 {
            let b = Self::button(i);
            let b = B::new(center + b.x, b.y, b.w, b.h);
            let r = b.w / 2.;
            let hover = self.hover == Some(i);
            let icon = if i == 1 {
                a.fill(b, r, alpha(ink, if hover { 255 } else { 235 }));
                bg
            } else {
                if hover {
                    a.fill(b, r, alpha(ink, 36));
                }
                ink
            };
            let (x, y) = (b.x + r, b.y + r);
            if i == 1 && t.playing {
                for dx in [-6., 2.] {
                    a.fill(B::new(x + dx, y - 7., 4., 14.), 1.5, icon)
                }
            } else {
                let d = if i == 0 { -1. } else { 1. };
                a.triangle(x + if i == 1 { 1. } else { -d }, y, d, icon);
                if i != 1 {
                    a.fill(B::new(x + d * 6. - 1., y - 7., 2.5, 14.), 1., icon)
                }
            }
        }
    }
    pub fn draw(&self, s: f32) -> Pixmap {
        self.draw_at(s, self.open)
    }
    pub fn transition_frame(&self, s: f32, cache: &mut Option<Pixmap>) -> Pixmap {
        if self.open <= 0. || self.open >= 1. {
            *cache = None;
            return self.draw(s);
        }
        // Only the silhouette changes while opening or closing. Clip a single
        // full-resolution panel instead of laying out all its labels every frame.
        let full = cache.get_or_insert_with(|| self.draw_at(s, 1.));
        let (music, usage) = self.spans();
        let closed = usage.unwrap_or(music).right - music.left;
        let size = |base: f32, end: u32| {
            (base * s + (end as f32 - base * s) * self.open)
                .round()
                .clamp(1., end as f32) as u32
        };
        let w = size(closed, full.width());
        let h = size(HEIGHT, full.height());
        let rect = IntRect::from_xywh(((full.width() - w) / 2) as i32, 0, w, h).unwrap();
        let mut frame = full.clone_rect(rect).unwrap();
        let mut mask = Mask::new(w, h).unwrap();
        mask.fill_path(
            &island_shape(w as f32 / s, h as f32 / s),
            FillRule::Winding,
            true,
            Transform::from_scale(s, s),
        );
        frame.apply_mask(&mask);
        frame
    }
    fn draw_at(&self, s: f32, open: f32) -> Pixmap {
        let bounds = Span {
            left: 0.,
            right: 1200.,
        };
        let (music, usage) = self.spans();
        let row = Span {
            left: music.left,
            right: usage.unwrap_or(music).right,
        };
        let span = merged_span(row, ISLAND_EXPANDED_WIDTH, bounds.width(), 1.);
        let height = if self.toast.is_some() {
            46.
        } else if self.panel == Panel::Usage {
            USAGE_TOP
                + 12.
                + self
                    .limits
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.visible)
                    .map(|(i, r)| card_height(i, r) + USAGE_GAP)
                    .sum::<f32>()
                - USAGE_GAP
        } else {
            192.
        };
        let closed = Reveal {
            left: row.left,
            width: row.width(),
            height: HEIGHT,
        };
        let opened = Reveal {
            left: span.left,
            width: span.width(),
            height: HEIGHT + height,
        };
        let visible = closed.towards(opened, open);
        let mut a = Canvas::new(visible.width, visible.height, s);
        let bg = self.bg();
        let light = self.c.theme == Theme::Light;
        let shape = island_shape(visible.width, visible.height);
        // Near-black at the screen edge, a touch lifted towards the bottom.
        let lift = |c: u8, d: i16| (i16::from(c) + d).clamp(0, 255) as u8;
        let d = if light { -7 } else { 10 };
        let mut bottom = [lift(bg[0], d), lift(bg[1], d), lift(bg[2], d + 3), 255];
        if self.panel == Panel::Music && self.toast.is_none() && !self.track.title.is_empty() {
            // Wash the open player in the artwork's colour.
            bottom = mix(bottom, self.tint(), if light { 0.12 } else { 0.2 });
        }
        let shader = LinearGradient::new(
            Point::from_xy(0., HEIGHT * 0.5),
            Point::from_xy(0., visible.height.max(HEIGHT + 1.)),
            vec![
                GradientStop::new(0., color(bg)),
                GradientStop::new(1., color(bottom)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap_or_else(|| Shader::SolidColor(color(bg)));
        let fill = Paint {
            shader,
            anti_alias: true,
            ..Default::default()
        };
        a.image
            .fill_path(&shape, &fill, FillRule::Winding, a.t, None);
        a.image.stroke_path(
            &island_outline(visible.width, visible.height - 0.5, false),
            &paint(if light {
                [0, 0, 0, 26]
            } else {
                [255, 255, 255, 30]
            }),
            &Stroke {
                width: 1.,
                ..Default::default()
            },
            a.t,
            None,
        );
        let local = |span: Span| Span {
            left: span.left - visible.left,
            right: span.right - visible.left,
        };
        if open > 0.03 {
            let body = local(content_span(span, 1.));
            if let Some(msg) = self.toast {
                a.text(
                    msg,
                    B::new(body.left + 16., HEIGHT + 3., body.width() - 32., 35.),
                    13.,
                    true,
                    true,
                    self.ink(),
                )
            } else if self.panel == Panel::Usage {
                self.draw_usage_panel(&mut a, body)
            } else {
                self.player(&mut a, body)
            }
        }
        self.compact_player(&mut a, local(music));
        if let Some(u) = usage {
            let x = ((music.right + u.left) / 2.).round() - visible.left;
            if self.solo == 0. {
                a.fill(B::new(x, 7., 1., HEIGHT - 14.), 0., alpha(self.ink(), 37));
                self.compact_usage(&mut a, local(u));
            } else {
                // Reveal the original row through a growing clip. Never squeeze icons or text.
                let full = self.base_spans().1.unwrap().width();
                let opacity = (u.width() / full).clamp(0., 1.);
                let mut layer = Canvas::new(u.width(), HEIGHT, s);
                self.compact_usage(
                    &mut layer,
                    Span {
                        left: 0.,
                        right: full,
                    },
                );
                a.fill(
                    B::new(x, 7., 1., HEIGHT - 14.),
                    0.,
                    alpha(self.ink(), (37. * opacity) as u8),
                );
                a.image.draw_pixmap(
                    (local(u).left * s).round() as i32,
                    0,
                    layer.image.as_ref(),
                    &PixmapPaint {
                        opacity,
                        ..Default::default()
                    },
                    Transform::identity(),
                    None,
                );
            }
        }
        if (open > 0. && open < 1.) || (self.solo > 0. && self.solo < 1.) {
            let mut mask = Mask::new(a.image.width(), a.image.height()).unwrap();
            mask.fill_path(&shape, FillRule::Winding, true, a.t);
            a.image.apply_mask(&mask)
        }
        a.image
    }
}
