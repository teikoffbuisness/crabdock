use crate::{
    core::Config,
    limits::{self, Limits},
};
use std::{
    fs,
    path::PathBuf,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
pub struct Snapshot {
    pub limits: Limits,
    pub error: Option<String>,
    pub config: Option<Config>,
    /// Claude Code, Codex: working right now.
    pub agents: [bool; 3],
}
pub enum Request {
    Reload,
}
pub fn start(path: PathBuf, mut config: Config) -> (SyncSender<Request>, Receiver<Snapshot>) {
    let (send, requests) = mpsc::sync_channel(4);
    let (tx, rx) = mpsc::sync_channel(2);
    thread::spawn(move || {
        let mut limits = Limits::default();
        let mut previous = [false; 3];
        let mut next = Instant::now();
        let mut stamp = None;
        let mut reload = true;
        let mut sources = 0;
        let mut ag = crate::antigravity::Cache::default();
        let mut was_busy = [false; 3];
        let dir = path.parent().unwrap().to_path_buf();
        loop {
            let mut error = None;
            let mut changed = None;
            let modified = fs::metadata(&path).and_then(|m| m.modified()).ok();
            if stamp != modified || reload {
                stamp = modified;
                match Config::load(&path) {
                    Ok(c) => {
                        config = c.clone();
                        changed = Some(c);

                        next = Instant::now();
                    }
                    Err(e) => error = Some(e),
                }
            }
            let open = if config.island && config.limits {
                let found = open_clients();
                let enabled = [config.claude, config.codex, config.antigravity];
                std::array::from_fn(|i| found[i] && enabled[i])
            } else {
                [false; 3]
            };
            let watch = open.contains(&true);
            let agents = if watch {
                limits::busy(open)
            } else {
                [false; 3]
            };
            // Re-read as soon as a source file changes or an agent finishes
            // a turn; the timer is only a fallback.
            let fresh = if watch { limits::stamp(&dir, open) } else { 0 };
            let finished = (0..3).any(|i| was_busy[i] && !agents[i]);
            was_busy = agents;
            if open != previous || fresh != sources || finished || Instant::now() >= next {
                previous = open;
                sources = fresh;
                if watch {
                    limits = limits::read(&dir, open);
                } else {
                    limits = Default::default()
                }
                next = Instant::now() + Duration::from_secs(60);
            }
            limits[2] = ag.get(open[2]);
            if tx
                .send(Snapshot {
                    limits: limits.clone(),
                    error,
                    config: changed,
                    agents,
                })
                .is_err()
            {
                break;
            }
            reload = match requests.recv_timeout(Duration::from_millis(950)) {
                Ok(Request::Reload) => true,
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
                _ => false,
            };
        }
    });
    (send, rx)
}

fn client(path: &str) -> Option<usize> {
    let path = path.to_ascii_lowercase();
    match path.rsplit('\\').next()? {
        "antigravity.exe" => Some(2),
        "claude.exe" => Some(0),
        "codex.exe" if !path.contains(r"\resources\") => Some(1),
        "chatgpt.exe" if path.contains(r"\openai.codex_") => Some(1),
        _ => None,
    }
}

/// Which AI clients are running, including ones minimised to the tray:
/// a process scan, not a window scan.
fn open_clients() -> [bool; 3] {
    use windows_sys::Win32::{
        Foundation::*, System::Diagnostics::ToolHelp::*, System::Threading::*,
    };
    let mut found = [false; 3];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return found;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(snap, &mut entry) != 0;
        while more && !found.iter().all(|&v| v) {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            // Cheap filter on the bare name before opening the process.
            if client(&name).is_some() || name.eq_ignore_ascii_case("chatgpt.exe") {
                let process =
                    OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, entry.th32ProcessID);
                if !process.is_null() {
                    let mut buf = [0u16; 1024];
                    let mut n = buf.len() as u32;
                    let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut n);
                    CloseHandle(process);
                    if ok != 0
                        && let Some(i) = client(&String::from_utf16_lossy(&buf[..n as usize]))
                    {
                        found[i] = true;
                    }
                }
            }
            more = Process32NextW(snap, &mut entry) != 0;
        }
        CloseHandle(snap);
    }
    found
}

#[test]
fn distinguishes_desktop_clients_from_helpers() {
    assert_eq!(client(r"C:\Apps\Claude.exe"), Some(0));
    assert_eq!(
        client(r"C:\WindowsApps\OpenAI.Codex_26\app\ChatGPT.exe"),
        Some(1)
    );
    assert_eq!(client(r"C:\Apps\ChatGPT.exe"), None);
    assert_eq!(client(r"C:\app\resources\codex.exe"), None);
}
