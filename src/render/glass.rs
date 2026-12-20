use super::*;
use crate::core::Monitors;
pub const W: f32 = 608.;
pub const H: f32 = 710.;
const MINT: Ink = [120, 241, 215, 255];
const TEXT: Ink = [246, 248, 255, 255];
const DIM: Ink = [190, 200, 220, 255];
const DARK: Ink = [11, 31, 39, 255];
pub const PALETTE: [&str; 5] = ["#87BEF5", "#78F1D7", "#BB9AFF", "#FF93BC", "#FFAD72"];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Close,
    Normal,
    Compact,
    Limits,
    Claude,
    Codex,
    Ag,
    Remaining,
    Island,
    Crab,
    Startup,
    HideTray,
    BrowserShow,
    BrowserHide,
    Notify,
    Light,
    All,
    Minus,
    Plus,
    Color(usize),
    Custom,
    Sprite,
    Clear,
    Cancel,
    Save,
}
pub type Regions = Vec<(Action, B)>;
fn gradient(a: &mut Canvas, b: B, r: f32, from: Ink, to: Ink) {
    let shader = LinearGradient::new(
        Point::from_xy(b.x, b.y),
        Point::from_xy(b.x + b.w * 0.25, b.y + b.h),
        vec![
            GradientStop::new(0., color(from)),
            GradientStop::new(1., color(to)),
        ],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    a.image.fill_path(
        &rounded(b, r),
        &Paint {
            shader,
            ..Default::default()
        },
        FillRule::Winding,
        a.t,
        None,
    );
}
fn pane(a: &mut Canvas, b: B, r: f32, active: bool) {
    gradient(
        a,
        b,
        r,
        if active {
            [109, 241, 229, 56]
        } else {
            alpha(WHITE, 26)
        },
        if active {
            [54, 187, 188, 25]
        } else {
            alpha(WHITE, 10)
        },
    );
    a.stroke(
        b,
        r,
        if active {
            alpha(MINT, 205)
        } else {
            alpha(WHITE, 42)
        },
    );
}
fn backdrop(a: &mut Canvas) {
    let rect = B::new(1., 1., W - 2., H - 2.);
    let frame = rounded(rect, 28.);
    gradient(a, rect, 28., [17, 28, 50, 247], [13, 15, 26, 247]);
    for (x, y, r, c) in [
        (30., -40., 365., [29, 204, 203, 105]),
        (560., 20., 330., [115, 88, 237, 131]),
        (60., 690., 335., [64, 98, 214, 70]),
        (616., 590., 280., [12, 159, 183, 50]),
    ] {
        let p = Point::from_xy(x, y);
        let shader = RadialGradient::new(
            p,
            0.,
            p,
            r,
            vec![
                GradientStop::new(0., color(c)),
                GradientStop::new(1., color(alpha(c, 0))),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap();
        a.image.fill_path(
            &frame,
            &Paint {
                shader,
                ..Default::default()
            },
            FillRule::Winding,
            a.t,
            None,
        );
    }
    // A fine light ribbon which bends across the glass behind the two previews.
    for i in 0..42 {
        let f = i as f32 / 42.;
        let mut p = PathBuilder::new();
        p.move_to(2., 124. + f * 88.);
        p.cubic_to(
            224.,
            235. - f * 96.,
            376.,
            -28. + f * 120.,
            606.,
            89. + f * 72.,
        );
        a.image.stroke_path(
            &p.finish().unwrap(),
            &paint([148, 209, 255, if i == 0 { 44 } else { 10 }]),
            &Stroke {
                width: 1.6,
                ..Default::default()
            },
            a.t,
            None,
        );
    }
    a.stroke(rect, 28., alpha(WHITE, 68))
}
fn preview(a: &mut Canvas, x: f32, mini: bool, on: bool) {
    let b = B::new(x, 94., 274., 106.);
    pane(a, b, 18., on);
    let width = if mini { 113. } else { 204. };
    let l = x + 137. - width / 2.;
    let y = 117.;
    a.fill(B::new(x + 17., y - 1., 240., 1.), 0., alpha(WHITE, 55));
    a.fill(B::new(l, y, width, 26.), 12., [7, 10, 17, 255]);
    a.fill(B::new(l, y, width, 12.), 0., [7, 10, 17, 255]);
    a.text("9:41", B::new(l + 10., y, 32., 26.), 12., true, true, WHITE);
    let mut cx = l + 50.;
    if !mini {
        for (i, h) in [6., 14., 9., 12.].into_iter().enumerate() {
            a.fill(
                B::new(cx + i as f32 * 4., y + 13. - h / 2., 2., h),
                1.,
                MINT,
            )
        }
        cx += 27.;
    }
    for c in [[252, 155, 113, 255], [146, 197, 255, 255]] {
        a.ring(cx + 6., y + 13., 5., Some(67.), c);
        if !mini {
            a.fill(B::new(cx + 18., y + 11., 29., 4.), 2., alpha(WHITE, 161));
        }
        cx += if mini { 29. } else { 60. };
    }
    a.text(
        if mini {
            "Компактный"
        } else {
            "Обычный"
        },
        B::new(x, 155., 274., 28.),
        16.,
        true,
        true,
        if on { MINT } else { TEXT },
    );
    if on {
        a.fill(B::new(x + 241., 161., 17., 17.), 9., MINT);
        a.text("✓", B::new(x + 241., 160., 17., 18.), 13., true, true, DARK);
    }
}
fn switch(a: &mut Canvas, x: f32, y: f32, on: bool) {
    let b = B::new(x, y, 38., 22.);
    gradient(
        a,
        b,
        11.,
        if on {
            [159, 255, 229, 255]
        } else {
            [85, 95, 119, 220]
        },
        if on {
            [66, 210, 192, 255]
        } else {
            [51, 60, 78, 210]
        },
    );
    a.stroke(b, 11., alpha(WHITE, 48));
    let x = if on { x + 19. } else { x + 3. };
    a.fill(B::new(x, y + 4., 16., 16.), 8., [0, 0, 0, 60]);
    a.fill(B::new(x, y + 3., 16., 16.), 8., WHITE);
}
pub fn render(
    c: &Config,
    s: f32,
    hover: Option<Action>,
    applied: bool,
    startup: bool,
) -> (Pixmap, Regions) {
    use Action::*;
    let mut a = Canvas::new(W, H, s);
    let mut regions = vec![];
    let mut hit = |id, b| {
        regions.push((id, b));
        Some(id) == hover
    };
    backdrop(&mut a);
    pane(&mut a, B::new(24., 23., 48., 48.), 16., false);
    a.stamp(
        &super::Crab::builtin().draw(0, 1.),
        B::new(29., 33., 38., 28.),
        true,
    );
    a.text(
        "CrabDock",
        B::new(86., 18., 235., 34.),
        25.,
        true,
        false,
        TEXT,
    );
    a.text(
        "Настройки островка",
        B::new(87., 51., 234., 19.),
        14.,
        false,
        false,
        DIM,
    );
    a.text(
        "В развёрнутом браузере",
        B::new(277., 12., 252., 21.),
        13.,
        true,
        true,
        DIM,
    );
    pane(&mut a, B::new(277., 36., 252., 36.), 18., false);
    for (action, label, x, selected) in [
        (BrowserShow, "Показывать", 280., !c.browser_hide),
        (BrowserHide, "Скрывать", 403., c.browser_hide),
    ] {
        let b = B::new(x, 39., 123., 30.);
        let hot = hit(action, b);
        if selected {
            a.fill(b, 15., MINT)
        } else if hot {
            a.fill(b, 15., alpha(WHITE, 25))
        }
        a.text(
            label,
            b,
            14.,
            true,
            true,
            if selected { DARK } else { TEXT },
        );
    }
    let close = B::new(550., 30., 32., 32.);
    let hot = hit(Close, close);
    a.fill(close, 16., alpha(WHITE, if hot { 56 } else { 21 }));
    a.text("×", close, 22., false, true, TEXT);
    for (id, x, mini) in [(Normal, 24., false), (Compact, 310., true)] {
        preview(&mut a, x, mini, c.compact == mini);
        if hit(id, B::new(x, 94., 274., 106.)) {
            a.fill(B::new(x, 94., 274., 106.), 18., alpha(WHITE, 14))
        }
    }
    let groups = [
        (
            "Лимиты ИИ",
            [
                (Limits, "Показывать лимиты", c.limits),
                (Claude, "Claude", c.claude),
                (Codex, "Codex", c.codex),
                (Ag, "Antigravity", c.antigravity),
                (Remaining, "Показывать остаток", c.show_remaining),
            ],
        ),
        (
            "Интерфейс",
            [
                (Island, "Островок", c.island),
                (Crab, "Пиксельный краб", c.crab),
                (Notify, "Уведомления", c.notifications),
                (Light, "Светлый островок", c.theme == Theme::Light),
                (All, "Все мониторы", c.monitors == Monitors::All),
            ],
        ),
    ];
    for (col, (title, rows)) in groups.into_iter().enumerate() {
        let x = 24. + 286. * col as f32;
        pane(&mut a, B::new(x, 214., 274., 254.), 19., false);
        a.text(
            title,
            B::new(x + 18., 225., 235., 27.),
            17.,
            true,
            false,
            TEXT,
        );
        for (i, (id, label, on)) in rows.into_iter().enumerate() {
            let y = 257. + 40. * i as f32;
            let row = B::new(x + 9., y, 256., 40.);
            if hit(id, row) {
                a.fill(row, 11., alpha(WHITE, 16))
            }
            if i > 0 {
                a.fill(B::new(x + 18., y, 238., 1.), 0., alpha(WHITE, 19))
            }
            let icon = col == 0 && (1..=3).contains(&i);
            if icon {
                let tile = B::new(x + 18., y + 11., 18., 18.);
                if let Some(p) = providers::icon(i - 1, false) {
                    a.stamp(p, tile, false)
                } else {
                    a.text(["", "Cl", "Cx", "Ag"][i], tile, 12., true, true, MINT)
                }
            }
            let pad = if icon { 46. } else { 18. };
            a.text(
                label,
                B::new(x + pad, y, 208. - pad, 40.),
                15.,
                false,
                false,
                TEXT,
            );
            switch(&mut a, x + 218., y + 9., on);
        }
    }
    pane(&mut a, B::new(24., 482., 560., 114.), 19., false);
    a.text(
        "Акцент",
        B::new(42., 492., 75., 35.),
        14.,
        true,
        false,
        TEXT,
    );
    for (i, hex) in PALETTE.iter().enumerate() {
        let x = 114. + i as f32 * 30.;
        let rgb = u32::from_str_radix(&hex[1..], 16).unwrap();
        let b = B::new(x, 500., 20., 20.);
        let hot = hit(Color(i), B::new(x - 4., 496., 28., 28.));
        if hot || c.accent.eq_ignore_ascii_case(hex) {
            a.stroke(B::new(x - 3., 497., 26., 26.), 13., WHITE)
        }
        a.fill(
            b,
            10.,
            [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8, 255],
        );
    }
    let custom = B::new(264., 498., 24., 24.);
    pane(&mut a, custom, 12., hit(Custom, custom));
    a.text("+", custom, 17., true, true, accent(c));
    a.text(
        "Скорость",
        B::new(328., 492., 90., 35.),
        14.,
        true,
        false,
        TEXT,
    );
    for (id, label, x) in [(Minus, "−", 440.), (Plus, "+", 537.)] {
        let b = B::new(x, 496., 28., 28.);
        pane(&mut a, b, 14., hit(id, b));
        a.text(label, b, 17., true, true, TEXT);
    }
    a.text(
        &format!("{}×", c.animation_speed),
        B::new(468., 493., 69., 34.),
        14.,
        true,
        true,
        TEXT,
    );
    a.fill(B::new(42., 537., 524., 1.), 0., alpha(WHITE, 22));
    a.text(
        "Спрайт краба",
        B::new(42., 541., 123., 49.),
        14.,
        true,
        false,
        TEXT,
    );
    let name = c
        .sprite_path
        .as_deref()
        .and_then(|p| p.file_name()?.to_str())
        .unwrap_or("Стандартный");
    a.text(name, B::new(173., 541., 172., 49.), 14., false, false, DIM);
    for (id, label, b) in [
        (Sprite, "Выбрать PNG", B::new(446., 550., 120., 31.)),
        (Clear, "Сбросить", B::new(355., 550., 86., 31.)),
        (Cancel, "Отмена", B::new(320., 631., 106., 41.)),
        (
            Save,
            if applied {
                "✓  Применено"
            } else {
                "Применить"
            },
            B::new(438., 631., 146., 41.),
        ),
    ] {
        if id == Clear && c.sprite_path.is_none() {
            continue;
        }
        let hot = hit(id, b);
        if id == Save {
            gradient(
                &mut a,
                b,
                21.,
                if hot { WHITE } else { [171, 255, 237, 255] },
                MINT,
            )
        } else {
            pane(&mut a, b, b.h / 2., hot)
        }
        a.text(
            label,
            b,
            if b.h > 32. { 15. } else { 13. },
            true,
            true,
            if id == Save { DARK } else { TEXT },
        )
    }
    for (id, label, on, y) in [
        (Startup, "Запускать при входе в Windows", startup, 615.),
        (HideTray, "Скрыть значок в трее", c.hide_tray, 653.),
    ] {
        let row = B::new(24., y, 286., 36.);
        if hit(id, row) {
            a.fill(row, 18., alpha(WHITE, 16))
        }
        switch(&mut a, 32., y + 7., on);
        a.text(label, B::new(81., y, 226., 36.), 14., false, false, TEXT);
    }
    (a.image, regions)
}
#[test]
fn preview_settings() {
    let (p, regions) = render(&Config::default(), 1., None, false, false);
    assert_eq!(regions.len(), 28);
    if std::env::var_os("CRABDOCK_PREVIEW").is_some() && std::path::Path::new(".qa").exists() {
        p.save_png(".qa/glass.png").unwrap()
    }
}
