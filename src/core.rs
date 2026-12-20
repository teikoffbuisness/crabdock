use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    Dark,
    Light,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Monitors {
    #[default]
    Primary,
    All,
}
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub animation_speed: f32,
    pub island: bool,
    pub compact: bool,
    pub hide_tray: bool,
    pub browser_hide: bool,
    pub crab: bool,
    pub sprite_path: Option<PathBuf>,
    pub theme: Theme,
    pub accent: String,
    pub monitors: Monitors,
    pub limits: bool,
    pub claude: bool,
    pub codex: bool,
    pub antigravity: bool,
    pub show_remaining: bool,
    pub notifications: bool,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            animation_speed: 1.,
            island: true,
            compact: false,
            hide_tray: false,
            browser_hide: true,
            crab: true,
            sprite_path: None,
            theme: Theme::Dark,
            accent: "#87BEF5".into(),
            monitors: Monitors::Primary,
            limits: true,
            claude: true,
            codex: true,
            antigravity: true,
            show_remaining: false,
            notifications: true,
        }
    }
}
impl Config {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let c: Self =
            serde_json::from_str(raw.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        if !(0.25..=3.).contains(&c.animation_speed) {
            return Err("animation_speed 0.25–3".into());
        }
        if c.accent.len() != 7
            || !c.accent.starts_with('#')
            || !c.accent[1..].bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Err("accent #RRGGBB".into());
        }
        Ok(c)
    }
    pub fn load(path: &Path) -> Result<Self, String> {
        if fs::metadata(path).map_err(|e| e.to_string())?.len() > 512 * 1024 {
            return Err("Config > 512 KiB".into());
        }
        Self::parse(&fs::read_to_string(path).map_err(|e| e.to_string())?)
    }
    pub fn save(&self, path: &Path) -> io::Result<()> {
        let data = serde_json::to_string_pretty(self)?;
        Self::parse(&data).map_err(io::Error::other)?;
        let tmp = path.with_extension(format!("{}.tmp", std::process::id()));
        fs::write(&tmp, data + "\n")?;
        fs::rename(tmp, path)
    }
    pub fn rgb(&self) -> [u8; 3] {
        let n = u32::from_str_radix(&self.accent[1..], 16).unwrap_or(0x87BEF5);
        [(n >> 16) as u8, (n >> 8) as u8, n as u8]
    }
}

#[derive(Default)]
pub struct Spring {
    pub x: f32,
    v: f32,
}
impl Spring {
    pub fn step(&mut self, target: f32, dt: f32) -> bool {
        let mut t = dt.min(0.1);
        while t > 0. {
            let d = t.min(0.008);
            self.v += ((target - self.x) * 420. - self.v * 34.) * d;
            self.x += d * self.v;
            t -= d;
        }
        if (target - self.x).abs() < 0.001 && self.v.abs() < 0.01 {
            self.x = target;
            self.v = 0.;
            false
        } else {
            true
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Box2 {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
impl Box2 {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn example_matches_defaults() {
        assert_eq!(
            Config::parse(include_str!("../config.example.json")).unwrap(),
            Config::default()
        );
        assert_eq!(Config::parse("{}").unwrap(), Config::default());
    }
    #[test]
    fn partial_and_unicode() {
        let c = Config::parse(
            r##"{"sprite_path":"Краб.png","accent":"#aa77FF","theme":"light","monitors":"all"}"##,
        )
        .unwrap();
        assert_eq!(c.rgb(), [170, 119, 255]);
        assert_eq!(c.theme, Theme::Light);
        assert_eq!(c.monitors, Monitors::All);
        assert_eq!(
            c,
            Config::parse(&serde_json::to_string(&c).unwrap()).unwrap()
        )
    }
    #[test]
    fn invalid_json_does_not_reset() {
        for t in [
            r#"{"theme":0}"#,
            r#"{"animation_speed":-1}"#,
            r#"{"accent":"tomato"}"#,
            r#"{"islad":true}"#,
            r#"{"sprite_path":false}"#,
            "{",
        ] {
            assert!(Config::parse(t).is_err(), "{t}")
        }
    }
    #[test]
    fn spring_settles_after_delayed_frames() {
        let mut s = Spring::default();
        for goal in [1., 0., 1.] {
            for _ in 0..200 {
                s.step(goal, 0.016);
            }
            assert_eq!(s.x, goal);
        }
    }
}
