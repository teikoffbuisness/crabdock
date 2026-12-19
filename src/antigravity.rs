//! Local Antigravity hub. No proxy, redirects or persistent credentials.
use crate::limits::{Quota, Reading, now};
use serde_json::Value;
use std::{
    ffi::c_void,
    fs,
    ptr::null,
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use windows_sys::{
    Win32::{
        Foundation::{FILETIME, SYSTEMTIME},
        Networking::WinHttp::*,
        System::Time::SystemTimeToFileTime,
    },
    core::w,
};

#[derive(Default)]
pub struct Cache {
    reading: Reading,
    next: Option<Instant>,
    pending: Option<JoinHandle<Option<Reading>>>,
}
impl Cache {
    pub fn get(&mut self, open: bool) -> Reading {
        if !open {
            self.reading = Reading::default();
            self.next = None;
            return Reading::default();
        }
        if self.pending.as_ref().is_some_and(|h| h.is_finished()) {
            let data = self.pending.take().unwrap().join().ok().flatten();
            self.next =
                Some(Instant::now() + Duration::from_secs(if data.is_some() { 60 } else { 15 }));
            self.reading = data.unwrap_or_default();
        }
        if self.pending.is_none() && self.next.is_none_or(|t| Instant::now() >= t) {
            self.pending = Some(thread::spawn(fetch));
        }
        self.reading.visible = true;
        self.reading.clone()
    }
}
fn fetch() -> Option<Reading> {
    let root = std::path::PathBuf::from(std::env::var_os("USERPROFILE")?)
        .join(".gemini/antigravity/daemon");
    let mut files: Vec<_> = fs::read_dir(root)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            p.file_stem()?
                .to_str()?
                .strip_prefix("hub_")?
                .parse::<u16>()
                .ok()?;
            let m = e.metadata().ok()?;
            (p.extension()? == "json" && m.len() < 16384).then_some((m.modified().ok()?, p))
        })
        .collect();
    files.sort_unstable_by_key(|a| std::cmp::Reverse(a.0));
    files.first().and_then(|(_, p)| {
        let d: Value = serde_json::from_slice(&fs::read(p).ok()?).ok()?;
        let port = u16::try_from(d["httpPort"].as_u64()?).ok()?;
        let token = d["csrfToken"].as_str()?;
        if port < 1024 || token.is_empty() || !token.bytes().all(|b| b.is_ascii_graphic()) {
            return None;
        }
        parse(&request(port, token)?, now())
    })
}
struct Handle(*mut c_void);
impl Handle {
    fn new(p: *mut c_void) -> Option<Self> {
        (!p.is_null()).then(|| Self(p))
    }
}
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe {
            WinHttpCloseHandle(self.0);
        }
    }
}
fn request(port: u16, token: &str) -> Option<Value> {
    let headers = crate::pixels::wide(&format!(
        "Content-Type: application/json\r\nConnect-Protocol-Version: 1\r\nX-Codeium-Csrf-Token: {token}\r\n"
    ));
    let body =
        br#"{"metadata":{"ideName":"antigravity","extensionName":"antigravity","locale":"en"}}"#;
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("CrabDock"),
            WINHTTP_ACCESS_TYPE_NO_PROXY,
            null(),
            null(),
            0,
        ))?;
        if WinHttpSetTimeouts(session.0, 1000, 1000, 2000, 4000) == 0 {
            return None;
        }
        let conn = Handle::new(WinHttpConnect(session.0, w!("127.0.0.1"), port, 0))?;
        let req = Handle::new(WinHttpOpenRequest(
            conn.0,
            w!("POST"),
            w!("/exa.language_server_pb.LanguageServerService/GetUserStatus"),
            null(),
            null(),
            null(),
            0,
        ))?;
        let never = WINHTTP_OPTION_REDIRECT_POLICY_NEVER;
        let len = body.len() as u32;
        if WinHttpSetOption(
            req.0,
            WINHTTP_OPTION_REDIRECT_POLICY,
            (&raw const never).cast(),
            4,
        ) == 0
            || WinHttpSendRequest(
                req.0,
                headers.as_ptr(),
                u32::MAX,
                body.as_ptr().cast(),
                len,
                len,
                0,
            ) == 0
            || WinHttpReceiveResponse(req.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        let mut data = Vec::new();
        let mut buf = [0u8; 16384];
        while data.len() < 2 * 1024 * 1024 {
            let mut n = 0;
            if WinHttpReadData(req.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n) == 0 {
                return None;
            }
            if n == 0 {
                return serde_json::from_slice(&data).ok();
            }
            data.extend_from_slice(&buf[..n as usize]);
        }
        None
    }
}
fn utc(s: &str) -> Option<u64> {
    let mut fields = s.strip_suffix('Z')?.split(['-', 'T', ':', '.']);
    let mut next = || fields.next()?.parse::<u16>().ok();
    let st = SYSTEMTIME {
        wYear: next()?,
        wMonth: next()?,
        wDay: next()?,
        wHour: next()?,
        wMinute: next()?,
        wSecond: next()?,
        ..Default::default()
    };
    let mut ft = FILETIME::default();
    if unsafe { SystemTimeToFileTime(&st, &mut ft) } == 0 {
        return None;
    }
    let ticks = (u64::from(ft.dwHighDateTime) << 32) | u64::from(ft.dwLowDateTime);
    (ticks / 10_000_000).checked_sub(11644473600)
}
fn parse(data: &Value, at: u64) -> Option<Reading> {
    if let Some(r) = models(data, at) {
        return Some(r);
    }
    let plan = &data["userStatus"]["planStatus"];
    let credits = ["availablePromptCredits", "availableFlowCredits"].map(|key| {
        plan[key]
            .as_u64()
            .or_else(|| plan[key].as_str()?.parse().ok())
    });
    credits.iter().any(Option::is_some).then_some(Reading {
        visible: true,
        sampled: at,
        credits,
        ..Default::default()
    })
}
fn models(data: &Value, at: u64) -> Option<Reading> {
    let mut groups = Vec::new();
    for m in data["userStatus"]["cascadeModelConfigData"]["clientModelConfigs"].as_array()? {
        let info = &m["quotaInfo"];
        let Some(end) = info["resetTime"].as_str().and_then(utc).filter(|t| *t > at) else {
            continue;
        };
        let fraction = info["remainingFraction"].as_f64().unwrap_or(0.);
        if !(0.0..=1.).contains(&fraction) {
            continue;
        }
        let label = m["label"]
            .as_str()
            .unwrap_or("Model")
            .split(" (")
            .next()?
            .chars()
            .take(18)
            .collect::<String>();
        if let Some((_, _, name)) = groups
            .iter_mut()
            .find(|(t, f, _)| *t == end && *f == fraction)
        {
            if *name != label {
                *name = "Общая квота".to_string()
            }
        } else {
            groups.push((end, fraction, label))
        }
    }
    groups.sort_by(|a, b| a.1.total_cmp(&b.1));
    let mut r = Reading {
        visible: true,
        sampled: at,
        ..Default::default()
    };
    for (i, (end, fraction, name)) in groups.into_iter().take(2).enumerate() {
        r.models[i] = name;
        let q = Some(Quota {
            used: ((1. - fraction) * 100.).round() as u8,
            reset: Some(end),
            estimate: None,
        });
        if i == 0 { r.short = q } else { r.week = q }
    }
    r.short.is_some().then_some(r)
}
#[test]
#[ignore]
fn live_hub() {
    assert!(fetch().is_some())
}
#[test]
fn credit_only_response() {
    let data = serde_json::json!({"userStatus":{"planStatus":{"availablePromptCredits":500,"availableFlowCredits":"100"}}});
    let r = parse(&data, 0).unwrap();
    assert_eq!(r.credits, [Some(500), Some(100)]);
    assert!(r.short.is_none());
}
#[test]
fn shared_bucket() {
    let info =
        serde_json::json!({"remainingFraction":0.2896952,"resetTime":"2026-12-23T10:00:47Z"});
    let v = serde_json::json!({"userStatus":{"cascadeModelConfigData":{"clientModelConfigs":[{"label":"Gemini A","quotaInfo":info},{"label":"Gemini B","quotaInfo":info},{"quotaInfo":{}}]}}});
    let r = parse(&v, 0).unwrap();
    assert_eq!(r.short.unwrap().used, 71);
    assert!(r.week.is_none());
    assert_eq!(r.models[0], "Общая квота");
    assert_eq!(utc("1970-01-01T00:00:01Z"), Some(1));
    assert!(parse(&v, 1900000000).is_none());
}
