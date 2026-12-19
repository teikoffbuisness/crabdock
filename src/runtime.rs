use crate::{
    core::Config,
    limits::Limits,
    media::{self, Control, Track},
    render::Crab,
    view::{Hit, Scene, View},
    win::{self, Event, Tray},
    worker::{self, Request},
};
use std::{
    path::Path,
    time::{Duration, Instant},
};
use windows_sys::Win32::{Foundation::SYSTEMTIME, System::SystemInformation::GetLocalTime};

fn clock() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) }
    format!("{:02}:{:02}", t.wHour, t.wMinute)
}

fn dirty(views: &mut [View]) {
    for v in views {
        v.island_changed();
    }
}
fn sprite(c: &Config, dir: &Path) -> Crab {
    Crab::load(&dir.join(c.sprite_path.as_deref().unwrap_or(Path::new("crab.png"))))
        .unwrap_or_else(Crab::builtin)
}
fn make_views(c: &Config) -> Result<Vec<View>, String> {
    win::screens(c.monitors)
        .into_iter()
        .map(View::new)
        .collect()
}
fn menu(concealed: bool, hotkey: bool) -> i32 {
    let toggle = match (concealed, hotkey) {
        (true, true) => "Показать островок\tCtrl+Alt+H",
        (true, false) => "Показать островок",
        (false, true) => "Скрыть островок\tCtrl+Alt+H",
        (false, false) => "Скрыть островок",
    };
    let mut items = Vec::new();
    items.extend([
        (4, toggle),
        (0, ""),
        (1, "Настройки…"),
        (2, "Перечитать конфиг"),
        (0, ""),
        (3, "Выйти из CrabDock"),
    ]);
    win::menu(&items)
}

pub fn run(dir: &Path) -> Result<(), String> {
    let path = dir.join("config.json");
    if !path.exists() {
        Config::default().save(&path).map_err(|e| e.to_string())?
    }
    let mut config = Config::load(&path).unwrap_or_default();
    let host = win::init()?;
    let mut tray = (!config.hide_tray).then(|| Tray::new(host.h));
    let hotkey = win::hotkey(&host);
    let meter = crate::muelle::audio_meter::Watch::new(host.h as isize, 0x8000 + 54);
    let (refresh, snapshots) = worker::start(path.clone(), config.clone());
    let (control, media) = media::start();
    let mut art = sprite(&config, dir);
    let mut views = make_views(&config)?;

    let mut track = Track::default();
    let mut limits = Limits::default();
    let mut agents = [false; 3];
    let mut time = clock();
    let mut last = Instant::now();
    let mut display_check = last;
    let mut concealed = false;
    let mut toast: Option<(String, Instant)> = None;
    let mut pending = true;
    let mut last_clock = last;
    let mut running = true;
    while running && win::poll() {
        for event in win::events() {
            let command = match event {
                Event::Quit => {
                    running = false;
                    break;
                }
                Event::Restart => {
                    if let Some(icon) = &tray {
                        icon.add();
                    }
                    pending = true;
                    continue;
                }
                Event::DeviceChange => {
                    if let Some(m) = &meter {
                        m.rebind()
                    }
                    continue;
                }
                Event::Displays => {
                    display_check = Instant::now();
                    continue;
                }
                Event::Settings => 1,
                Event::Toggle => 4,
                Event::Menu => menu(concealed, hotkey),
                Event::Click(h, right, x, y) => {
                    let Some(v) = views.iter_mut().find(|v| v.owns(h)) else {
                        continue;
                    };
                    match v.click(h, right, x, y) {
                        Hit::Media(c) => {
                            let _ = control.try_send(c);
                            continue;
                        }
                        Hit::Menu => menu(concealed, hotkey),
                        Hit::Handled => continue,
                    }
                }
            };
            match command {
                1 => {
                    crate::settings::open(path.clone());
                }
                2 => {
                    let _ = refresh.try_send(Request::Reload);
                }
                3 => {
                    running = false;
                    break;
                }
                4 => concealed = !concealed,
                _ => {}
            }
        }
        if !running {
            break;
        }
        let now = Instant::now();
        if now.duration_since(last_clock) >= Duration::from_secs(1) {
            let new = clock();
            last_clock = now;
            if new != time {
                time = new;
                dirty(&mut views);
            }
        }
        while let Ok(snap) = snapshots.try_recv() {
            if let Some(c) = snap.config {
                if config.hide_tray != c.hide_tray {
                    tray = (!c.hide_tray).then(|| Tray::new(host.h));
                }
                // Preserve the current player width when a provider is toggled.
                let keep_views = Config {
                    hide_tray: c.hide_tray,
                    claude: c.claude,
                    codex: c.codex,
                    antigravity: c.antigravity,
                    limits: c.limits,
                    ..config.clone()
                } == c
                    && config != c;
                config = c;
                if keep_views {
                    dirty(&mut views);
                } else {
                    art = sprite(&config, dir);
                    views = make_views(&config)?;
                    pending = true;
                }
            }
            if snap.error.is_some() {
                toast = Some((
                    "Ошибка config.json • сохранены прежние настройки".into(),
                    now,
                ));
            }
            if snap.agents != agents {
                agents = snap.agents;
                dirty(&mut views);
            }
            if snap.limits != limits {
                for i in 0..3 {
                    if let (Some(a), Some(b)) = (&limits[i].short, &snap.limits[i].short)
                        && ((a.used < 90 && b.used >= 90) || (a.used < 100 && b.used == 100))
                    {
                        toast = Some((
                            format!(
                                "{} • использовано {}%",
                                ["Claude", "Codex", "Antigravity"][i],
                                b.used
                            ),
                            now,
                        ));
                    }
                }
                for (before, after) in limits.iter().zip(&snap.limits) {
                    use crate::muelle::motion::Act;
                    if let (Some(a), Some(b)) = (&before.short, &after.short) {
                        let action = if b.used == 100 && a.used < 100 {
                            Act::Exhausted
                        } else if b.used >= 90 && a.used < 90 {
                            Act::Nervous
                        } else if b.used <= 1 && a.used >= 20 {
                            Act::Fresh
                        } else {
                            continue;
                        };
                        for v in &mut views {
                            v.react(action);
                        }
                    }
                }
                limits = snap.limits;
                dirty(&mut views);
            }
        }
        if pending {
            let _ = control.try_send(Control::Observe(config.island, config.notifications));
            display_check = now + Duration::from_millis(500);
            pending = false;
        }
        if now >= display_check {
            let screens = win::screens(config.monitors);
            if !views.iter().map(|v| v.screen).eq(screens) {
                views = make_views(&config)?;
            }
            display_check = now + Duration::from_secs(4);
        }
        while let Ok(update) = media.try_recv() {
            if track != update.track {
                track = update.track;
                dirty(&mut views);
            }
            if let Some(msg) = update.toast {
                toast = Some((msg, now));
            }
        }
        if let Some((_, start)) = &toast {
            if now.duration_since(*start) > Duration::from_secs(4) {
                toast = None;
                dirty(&mut views)
            } else if *start >= last {
                dirty(&mut views)
            }
        }
        let levels = if let Some(m) = &meter {
            m.set_active(config.island && track.playing && !concealed);
            m.levels()
        } else {
            [0; 4]
        };
        let scene = Scene {
            levels,
            config: &config,
            agents,
            track: &track,
            limits: &limits,
            art: &art,
            toast: toast.as_ref().map(|(s, _)| s.as_str()),
            clock: &time,
            cursor: win::cursor(),
            now,
            dt: now.duration_since(last).as_secs_f32().min(0.15),
            expand: toast.is_some(),
            concealed,
        };
        last = now;
        let delay = views
            .iter_mut()
            .map(|v| v.update(&scene))
            .min()
            .unwrap_or(200);
        // Pace moving frames against the desktop compositor. A plain 16 ms
        // message timeout can round up to two Windows timer ticks.
        if delay == 16
            && unsafe { windows_sys::Win32::Graphics::Dwm::DwmFlush() } >= 0
            && now.elapsed() >= Duration::from_millis(2)
        {
            continue;
        }
        let elapsed = now.elapsed().as_millis() as u32;
        win::wait(delay.saturating_sub(elapsed).max(1));
    }
    drop(views);

    Ok(())
}
