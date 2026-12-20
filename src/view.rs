use crate::muelle::{
    layout::{HEIGHT, ISLAND_HOVER_DELAY_MS, Island as Panel},
    motion::{Act, Emote, Script},
};
use crate::{
    core::{Config, Spring},
    limits::Limits,
    media::{Control, Track},
    render::{Crab, Island},
    win::{Screen, Window},
};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, POINT};
pub struct Scene<'a> {
    pub config: &'a Config,
    pub track: &'a Track,
    pub limits: &'a Limits,
    pub art: &'a Crab,
    pub toast: Option<&'a str>,
    pub clock: &'a str,
    pub cursor: POINT,
    pub now: Instant,
    pub dt: f32,
    pub expand: bool,
    /// Session-only "hide the island" toggle (tray click / Ctrl+Alt+H).
    pub concealed: bool,
    pub levels: [u8; 4],
    /// Claude Code, Codex: working right now.
    pub agents: [bool; 3],
}

impl Scene<'_> {
    /// Whether the island shows a "working" indicator that needs frames.
    fn ticking(&self) -> bool {
        self.config.island
            && self.config.limits
            && (0..3).any(|i| self.agents[i] && self.limits[i].visible)
    }
}
// A reversible time-based curve with zero velocity at both endpoints.
#[derive(Default)]
struct RevealMotion {
    x: f32,
    phase: f32,
}
impl RevealMotion {
    fn step(&mut self, goal: f32, dt: f32) -> bool {
        let rate = if goal == 0. { -1. / 0.175 } else { 1. / 0.215 };
        self.phase = (self.phase + dt * rate).clamp(0., 1.);
        self.x = self.phase * self.phase * (3. - 2. * self.phase);
        self.phase != goal
    }
}
#[derive(Default)]
struct TabGuard {
    dwell: Option<(Instant, i32)>,
    visible: bool,
}
impl TabGuard {
    fn show(&mut self, now: Instant, edge: Option<i32>, over: bool, pressed: bool) -> bool {
        if self.visible {
            self.visible = over || edge.is_some();
        } else if let Some(x) = edge.filter(|_| !pressed) {
            let (since, start) = self.dwell.get_or_insert((now, x));
            if start.abs_diff(x) > 5 {
                self.dwell = Some((now, x))
            } else if now.duration_since(*since) >= Duration::from_millis(320) {
                self.visible = true;
                self.dwell = None;
            }
        } else {
            self.dwell = None
        }
        self.visible
    }
}
pub struct View {
    browser: bool,
    guard: TabGuard,
    pub screen: Screen,
    pet: Window,
    island: Window,
    hidden: bool,
    check_at: Instant,
    island_dirty: bool,
    open: RevealMotion,
    solo: RevealMotion,
    outgoing: Limits,
    transition: Option<tiny_skia::Pixmap>,
    /// 0 = slid up off the top edge, 1 = fully visible.
    reveal: Spring,
    buttons: Option<usize>,
    expanded_until: Instant,
    phase: f32,
    last_frame: usize,
    pet_time: f64,
    pet_x: f32,
    pet_dir: f32,
    split: f32,
    panel: Panel,
    trigger: Option<Panel>,
    entered: Instant,
    levels: [u8; 4],
    act: Option<(Act, Script, f32)>,
    emote: Option<Emote>,
    tap: bool,
    /// Limits as drawn, [provider][5 h, 7 d], easing towards the readings.
    gauge: [[f32; 2]; 3],
    seen: [[Option<f32>; 2]; 3],
    /// Last change per gauge and how much of its flash is left (1 → 0).
    bump: [[(i16, f32); 2]; 3],
    /// The crab only drops in now and then: 0 = off screen, 1 = here.
    peek: Spring,
    visit_until: Instant,
    next_visit: Instant,
    seed: u64,
}
pub enum Hit {
    Menu,
    Media(Control),
    Handled,
}
impl View {
    pub fn new(screen: Screen) -> Result<Self, String> {
        let now = Instant::now();
        Ok(Self {
            screen,
            pet: Window::new("CrabDock.Crab", true)?,
            island: Window::new("CrabDock.Island", true)?,
            hidden: false,
            browser: false,
            guard: TabGuard::default(),
            check_at: now,
            island_dirty: true,
            open: RevealMotion::default(),
            solo: RevealMotion::default(),
            outgoing: Limits::default(),
            transition: None,
            reveal: Spring::default(),
            buttons: None,
            expanded_until: now,
            phase: 0.,
            last_frame: 99,
            pet_time: 0.,
            pet_x: 0.,
            pet_dir: 1.,
            split: 0.,
            peek: Spring::default(),
            gauge: [[0.; 2]; 3],
            seen: [[None; 2]; 3],
            bump: [[(0, 0.); 2]; 3],
            // The startup greeting is the first visit.
            visit_until: now + Duration::from_secs(9),
            next_visit: now + Duration::from_secs(120),
            seed: std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0x9E37_79B9, |d| d.as_nanos() as u64)
                | 1,
            panel: Panel::Usage,
            trigger: None,
            entered: now,
            levels: [0; 4],
            act: Some((Act::Greeting, Script::new(Act::Greeting, 148., 31.), 0.)),
            emote: None,
            tap: false,
        })
    }
    pub fn island_changed(&mut self) {
        self.transition = None;
        self.island_dirty = true;
    }
    pub fn click(&mut self, h: HWND, right: bool, x: i32, y: i32) -> Hit {
        let s = self.screen.scale;
        let (u, v) = (x as f32 / s, y as f32 / s);
        if h == self.pet.h && !right {
            self.tap = true;
            return Hit::Handled;
        }
        if right {
            return Hit::Menu;
        }
        if h == self.island.h {
            let center = (self.island.rect.right - self.island.rect.left) as f32 / (2. * s);
            let x = u - center;
            if v < HEIGHT {
                self.transition = None;
                self.panel = if x < self.split {
                    Panel::Music
                } else {
                    Panel::Usage
                };
                self.island_dirty = true;
                self.expanded_until = Instant::now() + Duration::from_secs(4);
            } else if self.open.x > 0.9
                && let Some(i) = Island::hit(self.panel, x, v)
            {
                return Hit::Media(match i {
                    0 => Control::Previous,
                    1 => Control::Toggle,
                    _ => Control::Next,
                });
            }
        }
        Hit::Handled
    }
    pub fn owns(&self, h: HWND) -> bool {
        h == self.pet.h || h == self.island.h
    }
    fn hide(&mut self) {
        self.pet.hide();
        self.island.hide();
        self.island_dirty = true;
        self.last_frame = 99;
    }
    pub fn update(&mut self, f: &Scene) -> u32 {
        if f.now >= self.check_at {
            self.check_at = f.now + Duration::from_millis(240);
            self.hidden = self.screen.full();
            self.browser = f.config.browser_hide && !self.hidden && self.screen.browser_tabs();
            if !self.browser || f.concealed {
                self.guard = TabGuard::default();
            }
        }
        if self.hidden {
            self.hide();
            return 180;
        }
        if self.browser && !f.concealed {
            use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
            let x = f.cursor.x - self.screen.center();
            let edge = (f.cursor.y == self.screen.y && x.abs() <= (54. * self.screen.scale) as i32)
                .then_some(x);
            let held = edge.is_some()
                && [VK_LBUTTON, VK_RBUTTON, VK_MBUTTON]
                    .into_iter()
                    .any(|k| unsafe { GetAsyncKeyState(k as i32) < 0 });
            if !self.guard.show(
                f.now,
                edge,
                self.island.contains(f.cursor) || self.pet.contains(f.cursor),
                held,
            ) {
                if self.reveal.x != 0. || self.open.x != 0. {
                    self.reveal = Spring::default();
                    self.open = RevealMotion::default();
                    self.expanded_until = f.now;
                    self.trigger = None;
                    self.transition = None;
                }
                self.hide();
                return if edge.is_some() { 16 } else { 65 };
            }
        }
        let dt = f.dt * f.config.animation_speed;
        let sliding = self
            .reveal
            .step(if f.concealed { 0. } else { 1. }, dt.min(0.034));
        if f.concealed && self.reveal.x <= 0.001 {
            self.hide();
            return 250;
        }
        if sliding {
            self.island_dirty = true;
        }
        self.phase = (self.phase + dt) % 600.;
        let mut fast = self.update_island(f, dt) || sliding;
        let walking = self.companion(f, dt, &mut fast) || f.ticking();
        if fast {
            16
        } else if self.open.x > 0. {
            25
        } else if walking {
            42
        } else {
            115
        }
    }
    fn update_island(&mut self, f: &Scene, dt: f32) -> bool {
        if !f.config.island {
            self.island.hide();
            return false;
        }
        let p = f.cursor;
        let s = self.screen.scale;
        let inside = !f.concealed && self.island.contains(p);
        let now = f.now;
        let x = (p.x - self.screen.center()) as f32 / s;
        let y = (p.y - self.screen.y) as f32 / s;
        let empty = !f.limits.iter().any(|r| r.visible) || !f.config.limits;
        let target = if empty && !f.track.title.is_empty() {
            1.
        } else {
            0.
        };
        let before = self.solo.x;
        let resizing = self.solo.step(target, dt.min(0.03) * 0.78);
        if before != self.solo.x {
            self.island_dirty = true;
            self.transition = None;
        }
        if !empty && self.outgoing != *f.limits {
            self.outgoing = f.limits.clone();
        }
        let exiting = empty && resizing && target == 1.;
        if empty && !exiting {
            self.outgoing = Limits::default();
        }
        if empty {
            self.split = f32::INFINITY;
            self.panel = Panel::Music;
        }
        let trigger = if inside && y < HEIGHT {
            Some(if x < self.split {
                Panel::Music
            } else {
                Panel::Usage
            })
        } else {
            None
        };
        if trigger != self.trigger {
            self.entered = now;
            self.trigger = trigger;
        }
        let pending = trigger.is_some()
            && now.saturating_duration_since(self.entered)
                < Duration::from_millis(ISLAND_HOVER_DELAY_MS);
        if let Some(t) = trigger
            && !pending
        {
            if self.panel != t {
                self.transition = None;
                self.panel = t;
                self.island_dirty = true;
            }
            self.expanded_until = now + Duration::from_millis(95);
        } else if inside && self.open.x > 0.4 {
            self.expanded_until = now + Duration::from_millis(95);
        }
        let goal = if !f.concealed && (f.expand || now < self.expanded_until) {
            1.
        } else {
            0.
        };
        let old = self.open.x;
        let mut anim = self.open.step(goal, dt.min(0.05))
            || pending
            || (self.open.x > 0. && !inside && !f.expand);
        if self.ease_gauges(f, dt) {
            anim = true;
            self.island_dirty = true;
        }
        let btn = if inside && self.open.x > 0.9 {
            Island::hit(self.panel, x, y)
        } else {
            None
        };
        // The "agent is working" dots move every frame.
        let working = f.ticking();
        if working || old != self.open.x || self.buttons != btn || self.levels != f.levels {
            self.island_dirty = true
        }
        self.buttons = btn;
        self.levels = f.levels;
        if self.island_dirty {
            let island = Island {
                c: f.config,
                track: f.track,
                limits: if exiting { &self.outgoing } else { f.limits },
                solo: self.solo.x,
                time: f.clock,
                toast: f.toast,
                open: self.open.x.clamp(0., 1.),
                panel: self.panel,
                hover: btn,
                levels: f.levels,
                agents: f.agents,
                phase: self.phase,
                gauge: self.gauge,
                bump: self.bump,
            };
            let pix = island.transition_frame(s, &mut self.transition);
            self.split = if empty { f32::INFINITY } else { island.split() };
            let slide = (self.slide() * (pix.height() + 2) as f32) as i32;
            self.island.draw(
                &pix,
                self.screen.center() - pix.width() as i32 / 2,
                self.screen.y - slide,
            );
            self.island_dirty = false;
        }
        anim || resizing
    }
    /// Count the drawn limits up or down to the readings; flash on a change.
    fn ease_gauges(&mut self, f: &Scene, dt: f32) -> bool {
        let mut moving = false;
        for i in 0..3 {
            let u = &f.limits[i];
            for (j, q) in [&u.short, &u.week].into_iter().enumerate() {
                let target = q
                    .as_ref()
                    .map(|q| f32::from(q.display(f.config.show_remaining)));
                if let (Some(old), Some(new)) = (self.seen[i][j], target)
                    && old != new
                {
                    self.bump[i][j] = ((new - old) as i16, 1.);
                }
                if target.is_some() {
                    self.seen[i][j] = target;
                }
                let goal = target.unwrap_or(0.);
                let g = &mut self.gauge[i][j];
                *g += (goal - *g) * (1. - (-dt * 3.2).exp());
                if (goal - *g).abs() < 0.05 {
                    *g = goal;
                } else {
                    moving = true;
                }
                let b = &mut self.bump[i][j].1;
                if *b > 0. {
                    *b = (*b - dt / 3.5).max(0.);
                    moving = true;
                }
            }
        }
        moving
    }
    /// How far (0..1+) the widgets are pushed up off the top edge.
    fn slide(&self) -> f32 {
        (1. - self.reveal.x).max(0.)
    }
    pub fn react(&mut self, act: Act) {
        self.act = Some((act, Script::new(act, 148., 31.), 0.));
        // Limit events summon the crab if it is away.
        let stay = Instant::now() + Duration::from_secs(7);
        self.visit_until = self.visit_until.max(stay);
    }
    /// xorshift: a number in `lo..hi`.
    fn roll(&mut self, lo: f32, hi: f32) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        lo + (hi - lo) * (self.seed % 10_000) as f32 / 10_000.
    }
    fn companion(&mut self, f: &Scene, dt: f32, fast: &mut bool) -> bool {
        if !f.config.crab || !f.config.island {
            self.pet.hide();
            return false;
        }
        let s = self.screen.scale;
        let mut lift = 0.;
        let mut shake = 0.;
        let mut mark = None;
        let mut walking = false;
        let mut frame = 0;
        if self.tap {
            self.react(Act::Tidy);
            self.tap = false;
        }
        let now = f.now;
        if now >= self.next_visit && now >= self.visit_until {
            // Drop in somewhere along the strip and scuttle about for a bit.
            let stay = self.roll(7., 13.);
            let gap = self.roll(90., 300.);
            self.visit_until = now + Duration::from_secs_f32(stay);
            self.next_visit = self.visit_until + Duration::from_secs_f32(gap);
            self.pet_x = self.roll(0., 117.);
            self.pet_dir = if self.roll(0., 1.) < 0.5 { -1. } else { 1. };
            self.pet_time = 0.;
            self.last_frame = 99;
        }
        let visiting = now < self.visit_until || self.act.is_some();
        let dropping = self
            .peek
            .step(if visiting { 1. } else { 0. }, dt.min(0.034));
        if !visiting && self.peek.x <= 0.001 {
            self.pet.hide();
            self.last_frame = 99;
            return false;
        }
        *fast |= dropping;
        self.pet_time += dt as f64;
        if let Some((kind, script, t)) = &mut self.act {
            *t += dt;
            if matches!(kind, Act::Greeting | Act::Sleepy) {
                self.pet_x = script.x_at(*t);
            }
            (frame, lift, shake, mark) = script.pose(*t);
            walking = matches!(frame, 2 | 3);
            *fast |= lift > 0. || shake != 0.;
            if *t >= script.seconds {
                self.act = None;
            }
        } else if f.track.playing && f.levels.iter().any(|&l| l >= 4) {
            // Music: stay put and dance, claws pumping, bobbing with the beat.
            let beat = f.levels.iter().map(|&l| f32::from(l.min(32))).sum::<f32>() / 128.;
            lift = (beat * 8.).min(5.);
            shake = (self.phase * 5.).sin() * 2.5;
            frame = if ((self.phase * 4.) as usize).is_multiple_of(2) {
                6
            } else {
                0
            };
            walking = true;
        } else if self.pet_time % 3.2 < 2.4 && !self.pet.contains(f.cursor) {
            // Short dashes with little pauses in between.
            self.pet_x += dt * 85. * self.pet_dir;
            if self.pet_x >= 117. || self.pet_x <= 0. {
                self.pet_dir = -self.pet_dir;
                self.pet_x = self.pet_x.clamp(0., 117.)
            }
            frame = 2 + (self.phase * 12.) as usize % 2;
            walking = true;
        } else if self.pet_time.fract() < 0.15 {
            frame = 1
        }
        let left = (self.island.rect.right + (6. * s) as i32)
            .min(self.screen.x + self.screen.w - (150. * s) as i32);
        let x = left + ((self.pet_x + shake) * s) as i32;
        let y = self.screen.y + ((6. - lift.min(6.)) * s).round() as i32
            - ((self.slide() + (1. - self.peek.x).max(0.)) * 30. * s) as i32;
        if frame != self.last_frame || self.emote != mark {
            self.pet.draw(&f.art.companion(frame, s, mark), x, y);
            self.last_frame = frame;
            self.emote = mark;
        } else {
            self.pet
                .place(x, y, (42. * s).ceil() as i32, (23. * s).ceil() as i32);
        }
        walking
    }
}

#[test]
fn tabs_allow_clicks_and_drag_before_deliberate_reveal() {
    let t = Instant::now();
    let mut g = TabGuard::default();
    let mut tick = |ms, x, over, pressed| g.show(t + Duration::from_millis(ms), x, over, pressed);
    assert!(!tick(0, Some(0), true, false));
    assert!(!tick(200, Some(0), false, true));
    assert!(!tick(600, Some(0), false, true));
    assert!(!tick(610, Some(0), false, false));
    assert!(!tick(900, Some(20), false, false));
    assert!(tick(1250, Some(20), false, false));
    assert!(tick(1300, None, true, false));
    assert!(!tick(1400, None, false, false));
}
