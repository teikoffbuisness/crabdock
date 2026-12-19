use crate::{
    core::{Box2 as B, Config, Theme},
    limits::{Limits, percent},
    media::Track,
    pixels,
};
use std::path::Path as FilePath;
use tiny_skia::*;

type Ink = [u8; 4];
const WHITE: Ink = [255, 255, 255, 255];
fn alpha(mut c: Ink, a: u8) -> Ink {
    c[3] = a;
    c
}
fn color(c: Ink) -> Color {
    Color::from_rgba8(c[0], c[1], c[2], c[3])
}
pub fn accent(c: &Config) -> Ink {
    let [r, g, b] = c.rgb();
    [r, g, b, 255]
}
fn paint(c: Ink) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color(c));
    p
}
fn rounded(b: B, r: f32) -> tiny_skia::Path {
    let (x, y, u, v) = (b.x, b.y, b.x + b.w, b.y + b.h);
    let r = r.min(b.w * 0.5).min(b.h * 0.5);
    let k = r * 0.448;
    let mut p = PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(u - r, y);
    p.cubic_to(u - k, y, u, y + k, u, y + r);
    p.line_to(u, v - r);
    p.cubic_to(u, v - k, u - k, v, u - r, v);
    p.line_to(x + r, v);
    p.cubic_to(x + k, v, x, v - k, x, v - r);
    p.line_to(x, y + r);
    p.cubic_to(x, y + k, x + k, y, x + r, y);
    p.close();
    p.finish().unwrap()
}

pub struct Canvas {
    pub image: Pixmap,
    s: f32,
    t: Transform,
}
impl Canvas {
    fn new(w: f32, h: f32, s: f32) -> Self {
        Self {
            image: Pixmap::new((w * s).ceil() as u32, (h * s).ceil() as u32).unwrap(),
            s,
            t: Transform::from_scale(s, s),
        }
    }
    fn fill(&mut self, b: B, r: f32, c: Ink) {
        if b.w > 0. && b.h > 0. {
            self.image
                .fill_path(&rounded(b, r), &paint(c), FillRule::Winding, self.t, None)
        }
    }
    fn stroke(&mut self, b: B, r: f32, c: Ink) {
        self.image.stroke_path(
            &rounded(b, r),
            &paint(c),
            &Stroke {
                width: 1.,
                ..Default::default()
            },
            self.t,
            None,
        )
    }
    fn text(&mut self, s: &str, b: B, size: f32, bold: bool, center: bool, ink: Ink) {
        if s.is_empty() {
            return;
        }
        if let Some(label) = pixels::label(
            s,
            (b.w * self.s).round() as _,
            (b.h * self.s).round() as _,
            (size * self.s).round() as _,
            bold,
            center,
            ink,
        ) {
            self.image.draw_pixmap(
                (b.x * self.s).round() as _,
                (b.y * self.s).round() as _,
                label.as_ref().as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
        }
    }
    fn stamp(&mut self, p: &Pixmap, b: B, pixel: bool) {
        let t = Transform::from_row(
            b.w * self.s / p.width() as f32,
            0.,
            0.,
            b.h * self.s / p.height() as f32,
            (b.x * self.s).round(),
            (b.y * self.s).round(),
        );
        let brush = PixmapPaint {
            quality: if pixel {
                FilterQuality::Nearest
            } else {
                FilterQuality::Bilinear
            },
            ..Default::default()
        };
        self.image.draw_pixmap(0, 0, p.as_ref(), &brush, t, None);
    }
    fn ring(&mut self, x: f32, y: f32, r: f32, level: Option<f32>, ink: Ink) {
        let style = Stroke {
            width: 2.6,
            line_cap: LineCap::Round,
            ..Default::default()
        };
        self.image.stroke_path(
            &PathBuilder::from_circle(x, y, r).unwrap(),
            &paint(alpha(ink, 56)),
            &style,
            self.t,
            None,
        );
        if let Some(n) = level
            && n >= 0.5
        {
            // Smooth arc clockwise from twelve o'clock.
            let sweep = n.min(100.) / 100. * std::f32::consts::TAU;
            let steps = ((sweep / std::f32::consts::TAU) * 96.).ceil().max(2.) as usize;
            let mut p = PathBuilder::new();
            p.move_to(x, y - r);
            for j in 1..=steps {
                let a = sweep * j as f32 / steps as f32;
                p.line_to(x + r * a.sin(), y - r * a.cos());
            }
            self.image
                .stroke_path(&p.finish().unwrap(), &paint(ink), &style, self.t, None);
        }
    }
    fn triangle(&mut self, x: f32, y: f32, d: f32, c: Ink) {
        let mut p = PathBuilder::new();
        p.move_to(x - d * 5., y - 7.);
        p.line_to(x + d * 6., y);
        p.line_to(x - d * 5., y + 7.);
        p.close();
        self.image.fill_path(
            &p.finish().unwrap(),
            &paint(c),
            FillRule::Winding,
            self.t,
            None,
        );
    }
}

mod island;
mod providers;
pub use island::Island;

pub struct Crab {
    frames: Vec<Pixmap>,
}
impl Crab {
    pub fn load(path: &FilePath) -> Option<Self> {
        if path.metadata().ok()?.len() > 4 * 1024 * 1024 {
            return None;
        }
        let bytes = std::fs::read(path).ok()?;
        let w = u32::from_be_bytes(bytes.get(16..20)?.try_into().ok()?);
        let h = u32::from_be_bytes(bytes.get(20..24)?.try_into().ok()?);
        let preview = w.is_multiple_of(154) && h.is_multiple_of(15) && w / 154 == h / 15;
        if !(8..=2048).contains(&w) || (!preview && !w.is_multiple_of(8)) || !(1..=256).contains(&h)
        {
            return None;
        }
        let sheet = Pixmap::decode_png(&bytes).ok()?;
        let cols = if preview { 7 } else { 8 };
        let indices = if preview {
            [0, 1, 0, 3, 1, 1, 5, 6]
        } else {
            [0, 1, 2, 3, 4, 5, 6, 7]
        };
        let frames = indices
            .into_iter()
            .map(|i| sheet.clone_rect(IntRect::from_xywh((i * w / cols) as i32, 0, w / cols, h)?))
            .collect::<Option<Vec<_>>>()?;
        Some(Self { frames })
    }
    pub fn builtin() -> Self {
        let frames = (0..8)
            .map(|i| {
                let mut a = Canvas::new(22., 16., 1.);
                let shell = [253, 95, 71, 255];
                let shade = [187, 50, 50, 255];
                let highlight = [255, 162, 107, 255];
                let eye = [48, 26, 43, 255];
                let asleep = i / 2 == 2;
                let up = i / 2 == 3;
                let step = i / 2 == 1;
                let dy = if asleep {
                    2.
                } else if i % 2 == 1 && !step {
                    1.
                } else {
                    0.
                };
                let mut px = |x: f32, y: f32, w: f32, h: f32, c| a.fill(B::new(x, y, w, h), 0., c);
                for leg in 0..3 {
                    let x = 4. + leg as f32 * 2.;
                    let k = if step && (i + leg) % 2 == 0 { 1. } else { 0. };
                    for u in [x - k, 20. - x + k] {
                        px(u, 11. + dy, 2., 4. - dy - k, shade);
                        px(u, 14. - k, 2., 1., shell);
                    }
                }
                for side in [0., 17.] {
                    let y = if up { 0. } else { 4. + dy };
                    px(side + 2., y + 4., 1., 6. + dy - y, shell);
                    px(side, y + 1., 5., 3., shell);
                    px(side + 1., y + 4., 3., 1., shade);
                    px(side, y, 2., 2., highlight);
                    px(side + 3., y, 2., 2., highlight);
                    px(side + 2., y + 1., 1., 1., eye);
                    px(if side == 0. { 3. } else { 16. }, 9. + dy, 3., 2., shade);
                }
                px(6., 5. + dy, 10., 8., shade);
                px(5., 6. + dy, 12., 6., shell);
                px(6., 5. + dy, 10., 2., highlight);
                px(7., 11. + dy, 8., 1., highlight);
                for x in [7., 13.] {
                    if asleep {
                        px(x, 8. + dy, 2., 1., eye)
                    } else {
                        px(x, 3. + dy, 2., 4., shell);
                        px(x, 2. + dy, 2., 3., eye);
                        px(x, 2. + dy, 1., 1., WHITE)
                    }
                }
                px(10., 8. + dy, 2., if up { 2. } else { 1. }, eye);
                if asleep {
                    let x = 15. + (i % 2) as f32;
                    px(x, 1., 4., 1., WHITE);
                    px(x + 2., 2., 1., 1., WHITE);
                    px(x + 1., 3., 1., 1., WHITE);
                    px(x, 4., 4., 1., WHITE)
                }
                a.image
            })
            .collect();
        Self { frames }
    }
    pub fn companion(
        &self,
        i: usize,
        s: f32,
        mark: Option<crate::muelle::motion::Emote>,
    ) -> Pixmap {
        use crate::muelle::motion::Emote;
        let mut a = Canvas::new(42., 23., s);
        a.stamp(&self.frames[i % 8], B::new(0., 0., 31., 21.), true);
        if let Some(m) = mark {
            let (rows, ink) = match m {
                Emote::Heart => (
                    [
                        "0110110", "1111111", "1111111", "0111110", "0011100", "0001000",
                    ],
                    [255, 87, 113, 255],
                ),
                Emote::Drop => (
                    [
                        "0001000", "0011100", "0011100", "0111110", "0111110", "0011100",
                    ],
                    [98, 194, 253, 255],
                ),
                Emote::Sleep => (
                    [
                        "0111110", "0000100", "0001000", "0010000", "0100000", "0111110",
                    ],
                    WHITE,
                ),
            };
            for (y, line) in rows.iter().enumerate() {
                for (x, b) in line.bytes().enumerate() {
                    if b == b'1' {
                        a.fill(
                            B::new(31. + x as f32 * 1.5, y as f32 * 1.5, 1.5, 1.5),
                            0.,
                            ink,
                        );
                    }
                }
            }
        }
        a.image
    }
    pub fn draw(&self, i: usize, s: f32) -> Pixmap {
        let mut a = Canvas::new(44., 32., s);
        a.stamp(&self.frames[i % 8], B::new(0., 0., 44., 32.), true);
        a.image
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sprite_is_transparent_and_animated() {
        let art = Crab::builtin();
        let p = art.draw(0, 1.);
        assert_eq!(p.data()[3], 0);
        assert!(p.data().contains(&255));
        assert_ne!(art.draw(2, 1.), art.draw(3, 1.));
        assert_ne!(art.draw(4, 1.), art.draw(6, 1.));
    }
    #[test]
    fn preview_strip_has_seven_frames() {
        let filename =
            std::env::temp_dir().join(format!("crabdock-test-{}.png", std::process::id()));
        let mut test = Pixmap::new(616, 60).unwrap();
        for (i, p) in test.pixels_mut().iter_mut().enumerate() {
            *p = PremultipliedColorU8::from_rgba((i % 616 / 88) as u8, 0, 0, 255).unwrap()
        }
        test.save_png(&filename).unwrap();
        let crab = Crab::load(&filename).unwrap();
        std::fs::remove_file(&filename).unwrap();
        assert_eq!(crab.frames[3].data()[0], 3);
        assert_eq!(crab.frames[6].data()[0], 5);
    }
    /// `cargo test previews -- --ignored` writes the island states to .qa/.
    #[test]
    #[ignore]
    fn previews() {
        use crate::limits::{Quota, Reading};
        let now = crate::limits::now();
        let q = |used, h: u64| {
            Some(Quota {
                used,
                reset: Some(now + h * 3600 + 1200),
                estimate: None,
            })
        };
        let row = |a, b| Reading {
            credits: Default::default(),
            models: Default::default(),
            visible: true,
            short: q(a, 2),
            week: q(b, 70),
            sampled: now - 120,
        };
        let limits = [row(38, 61), row(28, 12), Reading::default()];
        let mut track = Track::default();
        track.title = "Прошёл ивент на сервере".into();
        track.artist = "Канал про игры".into();
        track.source = "YouTube".into();
        track.playing = true;
        track.elapsed = 74;
        track.duration = 612;
        let mut art = Pixmap::new(96, 96).unwrap();
        art.fill(Color::from_rgba8(232, 228, 220, 255));
        let mut ink = Paint::default();
        ink.set_color_rgba8(24, 22, 26, 255);
        art.fill_rect(
            Rect::from_xywh(20., 14., 56., 74.).unwrap(),
            &ink,
            Transform::identity(),
            None,
        );
        ink.set_color_rgba8(226, 92, 52, 255);
        art.fill_rect(
            Rect::from_xywh(26., 58., 22., 20.).unwrap(),
            &ink,
            Transform::identity(),
            None,
        );
        track.cover = Some(std::sync::Arc::new(art));
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".qa");
        std::fs::create_dir_all(&dir).unwrap();
        for (name, panel, open) in [
            ("closed", crate::muelle::layout::Island::Music, 0.),
            ("half", crate::muelle::layout::Island::Music, 0.5),
            ("music", crate::muelle::layout::Island::Music, 1.),
            ("usage", crate::muelle::layout::Island::Usage, 1.),
        ] {
            let p = Island {
                solo: 0.,
                c: &Config::default(),
                track: &track,
                limits: &limits,
                time: "19:20",
                toast: None,
                open,
                hover: None,
                panel,
                levels: [12, 26, 18, 8],
                agents: [true, false, false],
                phase: 0.3,
                gauge: settled(&limits, &Config::default()),
                bump: [[(0, 0.); 2]; 3],
            }
            .draw(1.5);
            let mut bg = Pixmap::new(p.width() + 60, p.height() + 30).unwrap();
            bg.fill(Color::from_rgba8(58, 92, 128, 255));
            bg.draw_pixmap(
                30,
                0,
                p.as_ref(),
                &PixmapPaint::default(),
                Transform::identity(),
                None,
            );
            bg.save_png(dir.join(format!("preview-{name}.png")))
                .unwrap();
        }
    }
    fn save_preview(p: &Pixmap, path: &std::path::Path) {
        let mut bg = Pixmap::new(p.width() + 60, p.height() + 30).unwrap();
        bg.fill(Color::from_rgba8(58, 92, 128, 255));
        bg.draw_pixmap(
            30,
            0,
            p.as_ref(),
            &PixmapPaint::default(),
            Transform::identity(),
            None,
        );
        bg.save_png(path).unwrap();
    }
    /// Gauges already settled on the readings, as after the count-up.
    fn settled(l: &Limits, c: &Config) -> [[f32; 2]; 3] {
        std::array::from_fn(|i| {
            [&l[i].short, &l[i].week].map(|q| {
                q.as_ref()
                    .map_or(0., |q| f32::from(q.display(c.show_remaining)))
            })
        })
    }
    /// `cargo test usage_previews -- --ignored` writes Usage panel states to .qa/.
    #[test]
    #[ignore]
    fn usage_previews() {
        use crate::core::Theme;
        use crate::limits::{Quota, Reading};
        let now = crate::limits::now();
        let exact = |used, secs: u64| {
            Some(Quota {
                used,
                reset: Some(now + secs),
                estimate: None,
            })
        };
        let claude = Reading {
            credits: Default::default(),
            models: Default::default(),
            visible: true,
            short: Some(Quota {
                used: 51,
                reset: None,
                estimate: Some(now + 2 * 3600 + 19 * 60),
            }),
            week: exact(97, 31 * 3600),
            sampled: now - 6 * 60,
        };
        let codex = Reading {
            credits: Default::default(),
            models: Default::default(),
            visible: true,
            short: exact(28, 3 * 3600 + 40 * 60),
            week: exact(12, 4 * 86400 + 5 * 3600),
            sampled: now - 60,
        };
        let default_limits = [claude.clone(), codex.clone(), Reading::default()];
        let single = [claude.clone(), Reading::default(), Reading::default()];
        let nodata = [
            Reading {
                credits: Default::default(),
                models: Default::default(),
                visible: true,
                short: None,
                week: None,
                sampled: 0,
            },
            Reading::default(),
            Reading::default(),
        ];
        let dark = Config::default();
        let remaining = Config {
            show_remaining: true,
            ..Config::default()
        };
        let light = Config {
            theme: Theme::Light,
            ..Config::default()
        };
        let track = Track::default();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(".qa");
        std::fs::create_dir_all(&dir).unwrap();
        let quiet = [[(0, 0.); 2]; 3];
        // Claude's 5 h just jumped 38 → 51 and is still counting up.
        let jump = [[(13, 0.8), (1, 0.8)], [(0, 0.); 2], [(0, 0.); 2]];
        for (name, c, limits, agents, phase, bump) in [
            ("default", &dark, &default_limits, [false; 3], 0., quiet),
            ("working", &dark, &default_limits, [true; 3], 0.4, quiet),
            ("single", &dark, &single, [false; 3], 0., quiet),
            (
                "remaining",
                &remaining,
                &default_limits,
                [false; 3],
                0.,
                quiet,
            ),
            ("light", &light, &default_limits, [false; 3], 0., quiet),
            ("nodata", &dark, &nodata, [false; 3], 0., quiet),
            ("bump", &dark, &default_limits, [false; 3], 0., jump),
        ] {
            let mut gauge = settled(limits, c);
            if name == "bump" {
                gauge[0][0] = 46.;
            }
            let p = Island {
                solo: 0.,
                c,
                track: &track,
                limits,
                time: "19:20",
                toast: None,
                open: 1.,
                hover: None,
                panel: crate::muelle::layout::Island::Usage,
                levels: [0; 4],
                agents,
                phase,
                gauge,
                bump,
            }
            .draw(1.5);
            save_preview(&p, &dir.join(format!("usage-{name}.png")));
        }
    }
    #[test]
    fn compact_modes_preserve_hover_targets() {
        let c = Config {
            compact: true,
            ..Default::default()
        };
        let mut limits = Limits::default();
        for r in &mut limits {
            r.visible = true;
        }
        let mut track = Track::default();
        track.title = "Пытаюсь увеличить длину названия видео в плеере".into();
        let mut island = Island {
            solo: 0.,
            c: &c,
            track: &track,
            limits: &limits,
            time: "09:41",
            toast: None,
            open: 0.,
            hover: None,
            panel: crate::muelle::layout::Island::Usage,
            levels: [0; 4],
            agents: [false; 3],
            phase: 0.,
            gauge: [[0.; 2]; 3],
            bump: [[(0, 0.); 2]; 3],
        };
        for count in 0..=3 {
            let mut subset = limits.clone();
            for (i, r) in subset.iter_mut().enumerate() {
                r.visible = match count {
                    1 => i == 1,
                    _ => i < count,
                };
                r.short = Some(crate::limits::Quota::default());
            }
            let sample = Island {
                solo: if count == 0 { 1. } else { 0. },
                limits: &subset,
                agents: [false, true, false],
                gauge: [[25.; 2]; 3],
                ..island
            };
            let p = sample.draw(1.);
            assert_eq!(p.width(), [268, 166, 242, 318][count]);
            if std::env::var_os("CRABDOCK_PREVIEW").is_some() {
                p.save_png(format!(".qa/mini-{count}.png")).unwrap();
            }
        }
        let normal = Config::default();
        let mut single = limits.clone();
        single[0].visible = false;
        single[2].visible = false;
        for (cfg, start, end) in [(&normal, 367, 390), (&c, 166, 268)] {
            let mut last = start;
            for n in [0, 10, 20, 30, 40, 50, 60, 70, 80, 90, 95, 98, 99, 100] {
                let sample = Island {
                    c: cfg,
                    limits: &single,
                    solo: n as f32 / 100.,
                    ..island
                };
                let p = sample.draw(1.);
                assert!(p.width() >= last && p.width() <= end);
                last = p.width();
            }
            assert_eq!(last, end);
        }
        assert_eq!(island.split(), -85.);
        island.open = 1.;
        assert_eq!(island.draw(1.).width(), 464);
        let empty = Limits::default();
        island.limits = &empty;
        assert!(island.split().is_infinite());
    }
    #[test]
    fn island_rasterizes_at_fractional_dpi() {
        let p = Island {
            solo: 0.,
            c: &Config::default(),
            track: &Track::default(),
            limits: &Limits::default(),
            time: "19:20",
            toast: None,
            open: 1.,
            hover: None,
            panel: crate::muelle::layout::Island::Usage,
            levels: [0; 4],
            agents: [false; 3],
            phase: 0.,
            gauge: [[0.; 2]; 3],
            bump: [[(0, 0.); 2]; 3],
        }
        .draw(1.25);
        assert_eq!(p.width(), 580);
        assert_eq!(p.data().last().copied(), Some(0));
    }
}
pub mod glass;
