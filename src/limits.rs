//! Use passive, local readings. No authentication, requests or chat history database.
use serde_json::Value;
use std::{
    env,
    fs::{self, File},
    io::{Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quota {
    pub used: u8,
    pub reset: Option<u64>,
    pub estimate: Option<u64>,
}
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub struct Reading {
    pub credits: [Option<u64>; 2],
    pub models: [String; 2],
    pub visible: bool,
    pub short: Option<Quota>,
    pub week: Option<Quota>,
    pub sampled: u64,
}
pub type Limits = [Reading; 3];
impl Reading {
    fn fresh(mut self, at: u64) -> Option<Self> {
        if self.sampled > at + 120 {
            return None;
        }
        for (q, span) in [(&mut self.short, 18000), (&mut self.week, 604800)] {
            if q.as_ref()
                .is_some_and(|v| v.reset.unwrap_or(self.sampled.saturating_add(span)) <= at)
            {
                *q = None;
            }
        }
        (self.short.is_some() || self.week.is_some()).then_some(self)
    }
    pub fn age(&self) -> String {
        if self.sampled == 0 {
            return "нет данных".into();
        }
        let min = now().saturating_sub(self.sampled) / 60;
        match min {
            0 => "сейчас".into(),
            1..60 => format!("{min} мин назад"),
            _ => format!("{} ч назад", min / 60),
        }
    }
}
impl Quota {
    pub fn display(&self, remaining: bool) -> u8 {
        if remaining {
            100 - self.used
        } else {
            self.used
        }
    }
    pub fn countdown(&self) -> String {
        let Some(time) = self.reset.or(self.estimate) else {
            return String::new();
        };
        let minutes = time.saturating_sub(now()).div_ceil(60);
        match minutes {
            0..60 => format!("{minutes} мин"),
            60..1440 => format!("{} ч {} м", minutes / 60, minutes % 60),
            _ => format!("{} д {} ч", minutes / 1440, minutes % 1440 / 60),
        }
    }
}
fn quota(percent: &Value, reset: Option<u64>) -> Option<Quota> {
    let n = percent.as_f64()?;
    (0.0..=100.).contains(&n).then_some(Quota {
        used: n.round() as u8,
        reset,
        estimate: None,
    })
}
fn desktop(data: &Value, at: u64) -> Option<Reading> {
    if data["version"] != 2 {
        return None;
    }
    let s = data["samples"]
        .as_array()?
        .iter()
        .max_by_key(|s| s["t"].as_u64())?;
    let sampled = s["t"].as_u64()? / 1000;
    // The desktop history contains percentages only. Find the first
    // nonzero sample after a clear rollover within the same organization.
    let mut history: Vec<_> = data["samples"]
        .as_array()?
        .iter()
        .filter(|v| v["org"] == s["org"])
        .filter_map(|v| Some((v["t"].as_u64()? / 1000, &v["u"])))
        .collect();
    history.sort_unstable_by_key(|v| v.0);
    let window = |key: &str, span: u64| {
        let mut q = quota(&s["u"][key], None)?;
        let mut prev = None;
        for &(time, u) in &history {
            let Some(n) = u[key].as_f64() else { continue };
            if n == 0. {
                q.estimate = None;
            } else if prev.is_some_and(|p: f64| p == 0. || p > n + 1.) {
                q.estimate = time.checked_add(span).filter(|&end| end > at);
            }
            prev = Some(n);
        }
        Some(q)
    };
    Reading {
        credits: Default::default(),
        models: Default::default(),
        visible: false,
        sampled,
        short: window("fh", 18000),
        week: window("sd", 604800),
    }
    .fresh(at)
}
fn code(data: &Value, sampled: u64, at: u64) -> Option<Reading> {
    let parse = |v: &Value| quota(&v["used_percentage"], v["resets_at"].as_u64());
    Reading {
        credits: Default::default(),
        models: Default::default(),
        visible: false,
        sampled,
        short: parse(&data["five_hour"]),
        week: parse(&data["seven_day"]),
    }
    .fresh(at)
}
fn codex_line(line: &[u8], sampled: u64, at: u64) -> Option<Reading> {
    if line.len() > 32768 || !line.windows(13).any(|s| s == b"\"token_count\"") {
        return None;
    }
    let event: Value = serde_json::from_slice(line).ok()?;
    let p = &event["payload"];
    let r = &p["rate_limits"];
    if event["type"] != "event_msg"
        || p["type"] != "token_count"
        || r["limit_id"].as_str().is_some_and(|s| s != "codex")
    {
        return None;
    }
    let mut out = Reading {
        sampled,
        ..Default::default()
    };
    for w in [&r["primary"], &r["secondary"]] {
        let q = quota(&w["used_percent"], w["resets_at"].as_u64());
        match w["window_minutes"].as_u64() {
            Some(300) => out.short = q,
            Some(10080) => out.week = q,
            _ => {}
        }
    }
    out.fresh(at)
}

fn most_recent(folder: &Path, depth: u8, files: &mut Vec<(SystemTime, PathBuf)>) {
    let Ok(entries) = fs::read_dir(folder) else {
        return;
    };
    let mut folders = Vec::new();
    for entry in entries.flatten().take(4096) {
        let path = entry.path();
        if depth > 0 {
            if entry
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|b| b.is_ascii_digit())
                && entry.file_type().is_ok_and(|t| t.is_dir())
            {
                folders.push(path)
            }
        } else if path.extension().is_some_and(|s| s == "jsonl")
            && let Ok(t) = entry.metadata().and_then(|m| m.modified())
        {
            files.push((t, path));
        }
    }
    folders.sort_unstable();
    for dir in folders.iter().rev().take(2) {
        most_recent(dir, depth - 1, files);
    }
}
fn codex(root: &Path, at: u64) -> Option<Reading> {
    let mut files = Vec::new();
    most_recent(&root.join("sessions"), 3, &mut files);
    files.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    for (modified, path) in files.into_iter().take(6) {
        let Ok(mut file) = File::open(path) else {
            continue;
        };
        let start = file.metadata().ok()?.len().saturating_sub(384 * 1024);
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut tail = Vec::new();
        file.take(384 * 1024).read_to_end(&mut tail).ok()?;
        let stamp = modified.duration_since(UNIX_EPOCH).ok()?.as_secs();
        if let Some(reading) = tail
            .rsplit(|b| *b == b'\n')
            .find_map(|line| codex_line(line, stamp, at))
        {
            return Some(reading);
        }
    }
    None
}
fn codex_home() -> PathBuf {
    env::var_os("CODEX_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| path("USERPROFILE").join(".codex"))
}
/// Whether Claude Code and Codex are working right now: an agent appends to
/// its session log while it thinks and runs tools. Only file times are read.
pub fn busy(open: [bool; 3]) -> [bool; 3] {
    let recent = |t: SystemTime| {
        SystemTime::now()
            .duration_since(t)
            .map_or(true, |d| d.as_secs() < 25)
    };
    let claude_root = env::var_os("CLAUDE_CONFIG_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| path("USERPROFILE").join(".claude"))
        .join("projects");
    // A session log per project, and subagent logs under <session>/subagents.
    let fresh_log = |dir: &Path| {
        fs::read_dir(dir).is_ok_and(|files| {
            files.flatten().take(4096).any(|f| {
                f.file_name().to_string_lossy().ends_with(".jsonl")
                    && f.metadata().and_then(|m| m.modified()).is_ok_and(recent)
            })
        })
    };
    let claude = open[0]
        && fs::read_dir(claude_root).is_ok_and(|projects| {
            projects.flatten().take(2048).any(|project| {
                let dir = project.path();
                fresh_log(&dir)
                    || fs::read_dir(&dir).is_ok_and(|sessions| {
                        sessions.flatten().take(4096).any(|s| {
                            s.file_type().is_ok_and(|t| t.is_dir())
                                && s.metadata().and_then(|m| m.modified()).is_ok_and(recent)
                                && fresh_log(&s.path().join("subagents"))
                        })
                    })
            })
        });
    let mut files = Vec::new();
    if open[1] {
        most_recent(&codex_home().join("sessions"), 3, &mut files);
    }
    let codex = files.iter().any(|(t, _)| recent(*t));
    [claude, codex, false]
}
/// Cheap change detector over the files `read` uses: only their times.
/// The worker re-reads limits the moment this changes.
pub fn stamp(dir: &Path, open: [bool; 3]) -> u64 {
    let mut h = 0u64;
    let mut add = |t: Option<SystemTime>| {
        if let Some(d) = t.and_then(|t| t.duration_since(UNIX_EPOCH).ok()) {
            h = h.rotate_left(13) ^ d.as_nanos() as u64;
        }
    };
    let time = |p: &Path| fs::metadata(p).and_then(|m| m.modified()).ok();
    if open[0] {
        add(time(
            &path("APPDATA").join("Claude/plan-usage-history.json"),
        ));
        add(time(&dir.join("claude-limits.json")));
    }
    let mut files = Vec::new();
    if open[1] {
        most_recent(&codex_home().join("sessions"), 3, &mut files);
    }
    add(files.iter().map(|f| f.0).max());
    h
}
fn path(var: &str) -> PathBuf {
    env::var_os(var).map(PathBuf::from).unwrap_or_default()
}
fn claude(config_dir: &Path, at: u64) -> Option<Reading> {
    let mut candidates = vec![path("APPDATA").join("Claude")];
    let local = path("LOCALAPPDATA");
    for base in ["Claude-Data", "Packages"] {
        if let Ok(entries) = fs::read_dir(local.join(base)) {
            for e in entries
                .flatten()
                .filter(|e| {
                    e.file_name()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with("claude_")
                })
                .take(8)
            {
                candidates.push(if base == "Packages" {
                    e.path().join("LocalCache/Roaming/Claude")
                } else {
                    e.path()
                });
            }
        }
    }
    let history = candidates.into_iter().filter_map(|dir| {
        let file = File::open(dir.join("plan-usage-history.json")).ok()?;
        let data = serde_json::from_reader(file.take(2 * 1024 * 1024)).ok()?;
        desktop(&data, at)
    });
    let status = File::open(config_dir.join("claude-limits.json"))
        .ok()
        .and_then(|file| {
            let sampled = file
                .metadata()
                .ok()?
                .modified()
                .ok()?
                .duration_since(UNIX_EPOCH)
                .ok()?
                .as_secs();
            let data = serde_json::from_reader(file.take(8192)).ok()?;
            code(&data, sampled, at)
        });
    let latest = history.max_by_key(|r| r.sampled);
    if let (Some(mut desktop), Some(status)) = (latest.clone(), status.as_ref())
        && desktop.sampled > status.sampled
    {
        for (q, source) in [
            (&mut desktop.short, &status.short),
            (&mut desktop.week, &status.week),
        ] {
            if let (Some(q), Some(src)) = (q, source)
                && q.used == src.used
                && src.reset.is_some()
            {
                q.reset = src.reset;
                q.estimate = None;
            }
        }
        return Some(desktop);
    }
    status.or(latest)
}
pub fn read(dir: &Path, open: [bool; 3]) -> Limits {
    let root = codex_home();
    let at = now();
    std::array::from_fn(|i| {
        if !open[i] || i == 2 {
            return Reading::default();
        }
        let mut r = if i == 0 {
            claude(dir, at)
        } else {
            codex(&root, at)
        }
        .unwrap_or_default();
        r.visible = true;
        r
    })
}
/// Optional Claude Code statusLine adapter. Persist only the four quota fields.
pub fn status_line(dir: &Path) -> Option<String> {
    let input: Value = serde_json::from_reader(std::io::stdin().take(512 * 1024)).ok()?;
    let usage = code(&input["rate_limits"], now(), now())?;
    let clean = |q: &Option<Quota>| {
        q.as_ref()
            .map(|v| serde_json::json!({"used_percentage":v.used,"resets_at":v.reset}))
    };
    let data = serde_json::json!({"five_hour":clean(&usage.short),"seven_day":clean(&usage.week)});
    fs::write(dir.join("claude-limits.json"), data.to_string()).ok()?;
    Some(format!(
        "Claude  5h {}   7d {}",
        percent(&usage.short, false),
        percent(&usage.week, false)
    ))
}
pub fn percent(q: &Option<Quota>, remaining: bool) -> String {
    q.as_ref()
        .map_or_else(|| "—".into(), |v| format!("{}%", v.display(remaining)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn estimates_require_evidence_and_follow_each_window() {
        let v = json!({"version":2,"samples":[
            {"t":1000,"org":"a","u":{"fh":0,"sd":0}},
            {"t":2000,"org":"a","u":{"fh":40,"sd":20}},
            {"t":3000,"org":"b","u":{"fh":0,"sd":0}},
            {"t":4000,"org":"a","u":{"fh":2,"sd":22}}]});
        let r = desktop(&v, 5).unwrap();
        assert_eq!(r.short.unwrap().estimate, Some(18004));
        assert_eq!(r.week.unwrap().estimate, Some(604802));
        assert_eq!(desktop(&v, 18004).unwrap().short, None);
    }
    #[test]
    fn desktop_latest_and_expiry() {
        let v = json!({"version":2,"samples":[{"t":5000,"u":{"fh":37,"sd":95}},{"t":2000,"u":{"fh":3}}]});
        let r = desktop(&v, 10).unwrap();
        assert_eq!(percent(&r.short, false), "37%");
        assert_eq!(percent(&r.week, true), "5%");
        assert_eq!(desktop(&v, 20000).unwrap().short, None);
        assert_eq!(desktop(&v, 605000), None);
    }
    #[test]
    fn status_line_validates_percentages() {
        let v = json!({"five_hour":{"used_percentage":1.8,"resets_at":5000},"seven_day":{"used_percentage":101}});
        assert_eq!(code(&v, 100, 200).unwrap().short.unwrap().used, 2);
        assert_eq!(code(&v, 100, 5000), None)
    }
    #[test]
    fn codex_uses_only_real_events() {
        let mut v = json!({"type":"event_msg","payload":{"type":"token_count","rate_limits":{"primary":{"used_percent":78,"resets_at":1200,"window_minutes":300}}}});
        let read = |v: &Value, t| codex_line(v.to_string().as_bytes(), 700, t);
        assert_eq!(read(&v, 800).unwrap().short.unwrap().used, 78);
        assert!(read(&v, 1200).is_none());
        v["payload"]["type"] = json!("message");
        assert!(read(&v, 800).is_none())
    }
}
