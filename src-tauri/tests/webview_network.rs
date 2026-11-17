#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![cfg(windows)]

//! The settings window's WebView2 opens no network endpoint (DESIGN.md §4.6).
//!
//! The window is built twice, hidden and unfocused, in one new WebView2 folder: a first start, then
//! a later start, because WebView2 connects differently on each. Every 50 ms the test lists the test
//! program's process tree and Windows' TCP and UDP tables, and fails on any TCP endpoint owned by a
//! process in the tree, and on any UDP endpoint that is still there one sample later (WebView2's IPv6
//! reachability check opens a UDP socket that sends nothing and closes within a millisecond).
//!
//! The page is never loaded: the test build has no dev server, so its dev URL is removed and the
//! navigation handler refuses the app URL; WebView2's own traffic does not depend on the page. The
//! test needs a network connection to show anything: offline, nothing connects and it passes on any
//! code. Every wait polls with a deadline and only fails the test; the controller always tells the
//! app to exit, so a failure never hangs.

mod support;

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use support::TempDir;

/// How often the test samples the process tree and the endpoint tables.
const SAMPLE: Duration = Duration::from_millis(50);
/// How long each start is watched from its first WebView2 process.
const WATCH: Duration = Duration::from_secs(10);
/// How long one step may take.
const STEP_DEADLINE: Duration = Duration::from_secs(30);

#[link(name = "iphlpapi", kind = "raw-dylib")]
unsafe extern "system" {
    /// Windows' TCP endpoints with their owning process ids.
    fn GetExtendedTcpTable(
        table: *mut c_void,
        size: *mut u32,
        order: i32,
        family: u32,
        class: i32,
        reserved: u32,
    ) -> u32;
    /// Windows' UDP endpoints with their owning process ids.
    fn GetExtendedUdpTable(
        table: *mut c_void,
        size: *mut u32,
        order: i32,
        family: u32,
        class: i32,
        reserved: u32,
    ) -> u32;
}

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
const TCP_TABLE_OWNER_PID_ALL: i32 = 5;
const UDP_TABLE_OWNER_PID: i32 = 1;
const NO_ERROR: u32 = 0;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
enum Family {
    V4,
    V6,
}

impl Family {
    fn code(self) -> u32 {
        match self {
            Family::V4 => AF_INET,
            Family::V6 => AF_INET6,
        }
    }

    fn digit(self) -> char {
        match self {
            Family::V4 => '4',
            Family::V6 => '6',
        }
    }
}

/// A TCP endpoint of a process in the tree.
struct TcpRow {
    pid: u32,
    family: Family,
    local_port: u16,
    remote: SocketAddr,
    state: u32,
}

/// A UDP endpoint of a process in the tree.
struct UdpRow {
    pid: u32,
    family: Family,
    local: IpAddr,
    local_port: u16,
}

/// One look at the test program's process tree and its endpoints.
struct Sample {
    /// Every process in the tree, with its role.
    roles: HashMap<u32, String>,
    /// The number of `msedgewebview2.exe` processes in the tree.
    webviews: usize,
    tcp: Vec<TcpRow>,
    udp: Vec<UdpRow>,
}

/// Read one endpoint table as u32 words (they keep the buffer aligned). `call` calls the table
/// function with a buffer (null for the first call) and its size in bytes.
fn read_table(
    function: &str,
    family: Family,
    call: impl Fn(*mut c_void, &mut u32) -> u32,
) -> Result<Vec<u32>, String> {
    let fail = |code: u32| format!("{function} (family {}) failed with code {code}", family.code());
    let mut size = 0u32;
    let first = call(std::ptr::null_mut(), &mut size);
    if first != ERROR_INSUFFICIENT_BUFFER {
        return Err(fail(first));
    }
    for _ in 0..5 {
        let mut words = vec![0u32; size.div_ceil(4) as usize];
        size = u32::try_from(words.len() * 4).map_err(|_| fail(ERROR_INSUFFICIENT_BUFFER))?;
        match call(words.as_mut_ptr().cast(), &mut size) {
            NO_ERROR => return Ok(words),
            // The table grew between the calls: try again with the new size.
            ERROR_INSUFFICIENT_BUFFER => {}
            code => return Err(fail(code)),
        }
    }
    Err(format!(
        "{function} (family {}): the table kept growing over 5 attempts",
        family.code()
    ))
}

/// The rows of a table read by `read_table`: word 0 is the row count, rows follow from word 1.
fn rows<'a>(
    function: &str,
    family: Family,
    words: &'a [u32],
    row_words: usize,
) -> Result<std::slice::ChunksExact<'a, u32>, String> {
    let count = words.first().copied().unwrap_or(0) as usize;
    let end = 1 + count * row_words;
    if words.is_empty() || end > words.len() {
        return Err(format!(
            "{function} (family {}): {count} rows don't fit in {} words",
            family.code(),
            words.len()
        ));
    }
    Ok(words[1..end].chunks_exact(row_words))
}

fn ipv4(word: u32) -> IpAddr {
    IpAddr::V4(Ipv4Addr::from(word.to_ne_bytes()))
}

fn ipv6(words: &[u32]) -> IpAddr {
    let mut bytes = [0u8; 16];
    for (chunk, word) in bytes.as_chunks_mut::<4>().0.iter_mut().zip(words) {
        *chunk = word.to_ne_bytes();
    }
    IpAddr::V6(Ipv6Addr::from(bytes))
}

fn port(word: u32) -> u16 {
    let b = word.to_ne_bytes();
    u16::from_be_bytes([b[0], b[1]])
}

fn tcp_table(family: Family) -> Result<Vec<TcpRow>, String> {
    let function = "GetExtendedTcpTable";
    let words = read_table(function, family, |table, size| {
        // SAFETY: `table` is null or points to a live buffer of at least `size` bytes, and `size`
        // is a live u32; the function writes only within that buffer.
        unsafe { GetExtendedTcpTable(table, size, 0, family.code(), TCP_TABLE_OWNER_PID_ALL, 0) }
    })?;
    let row_words = match family {
        Family::V4 => 6,
        Family::V6 => 14,
    };
    Ok(rows(function, family, &words, row_words)?
        .map(|row| match family {
            Family::V4 => TcpRow {
                pid: row[5],
                family,
                local_port: port(row[2]),
                remote: SocketAddr::new(ipv4(row[3]), port(row[4])),
                state: row[0],
            },
            Family::V6 => TcpRow {
                pid: row[13],
                family,
                local_port: port(row[5]),
                remote: SocketAddr::new(ipv6(&row[6..10]), port(row[11])),
                state: row[12],
            },
        })
        .collect())
}

fn udp_table(family: Family) -> Result<Vec<UdpRow>, String> {
    let function = "GetExtendedUdpTable";
    let words = read_table(function, family, |table, size| {
        // SAFETY: `table` is null or points to a live buffer of at least `size` bytes, and `size`
        // is a live u32; the function writes only within that buffer.
        unsafe { GetExtendedUdpTable(table, size, 0, family.code(), UDP_TABLE_OWNER_PID, 0) }
    })?;
    let row_words = match family {
        Family::V4 => 3,
        Family::V6 => 7,
    };
    Ok(rows(function, family, &words, row_words)?
        .map(|row| match family {
            Family::V4 => UdpRow {
                pid: row[2],
                family,
                local: ipv4(row[0]),
                local_port: port(row[1]),
            },
            Family::V6 => UdpRow {
                pid: row[6],
                family,
                local: ipv6(&row[0..4]),
                local_port: port(row[5]),
            },
        })
        .collect())
}

/// Every process on the PC: (pid, parent pid, exe name).
fn processes() -> Result<Vec<(u32, u32, String)>, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };

    // SAFETY: a plain call; the returned handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|error| format!("listing the processes failed: {error}"))?;
    let mut processes: Vec<(u32, u32, String)> = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: the snapshot handle is open and `entry` is a live, sized PROCESSENTRY32W.
    let first = unsafe { Process32FirstW(snapshot, &mut entry) };
    let failed = first.as_ref().err().map(ToString::to_string);
    let mut next = first;
    while next.is_ok() {
        let length = entry
            .szExeFile
            .iter()
            .position(|&unit| unit == 0)
            .unwrap_or(entry.szExeFile.len());
        processes.push((
            entry.th32ProcessID,
            entry.th32ParentProcessID,
            String::from_utf16_lossy(&entry.szExeFile[..length]),
        ));
        // SAFETY: as above.
        next = unsafe { Process32NextW(snapshot, &mut entry) };
    }
    // SAFETY: the handle came from CreateToolhelp32Snapshot and is closed once.
    let _ = unsafe { CloseHandle(snapshot) };
    match failed {
        Some(error) => Err(format!("listing the processes failed: {error}")),
        None => Ok(processes),
    }
}

/// The test program's process tree and the endpoints its processes own. Any failure is an error:
/// a failed read is never "no endpoints".
fn sample() -> Result<Sample, String> {
    let root = std::process::id();
    let processes = processes()?;

    let mut roles: HashMap<u32, String> = HashMap::from([(root, "test program".to_string())]);
    let mut webviews = 0;
    let mut grown = true;
    while grown {
        grown = false;
        for (process, parent, name) in &processes {
            if roles.contains_key(parent) && !roles.contains_key(process) {
                let role = if !name.eq_ignore_ascii_case("msedgewebview2.exe") {
                    name.clone()
                } else if *parent == root {
                    "browser".to_string()
                } else {
                    "helper".to_string()
                };
                if name.eq_ignore_ascii_case("msedgewebview2.exe") {
                    webviews += 1;
                }
                roles.insert(*process, role);
                grown = true;
            }
        }
    }

    let mut tcp = Vec::new();
    let mut udp = Vec::new();
    for family in [Family::V4, Family::V6] {
        tcp.extend(
            tcp_table(family)?
                .into_iter()
                .filter(|row| roles.contains_key(&row.pid)),
        );
        udp.extend(
            udp_table(family)?
                .into_iter()
                .filter(|row| roles.contains_key(&row.pid)),
        );
    }
    Ok(Sample {
        roles,
        webviews,
        tcp,
        udp,
    })
}

fn tcp_state(state: u32) -> String {
    let name = match state {
        1 => "CLOSED",
        2 => "LISTEN",
        3 => "SYN_SENT",
        4 => "SYN_RCVD",
        5 => "ESTABLISHED",
        6 => "FIN_WAIT1",
        7 => "FIN_WAIT2",
        8 => "CLOSE_WAIT",
        9 => "CLOSING",
        10 => "LAST_ACK",
        11 => "TIME_WAIT",
        12 => "DELETE_TCB",
        _ => return state.to_string(),
    };
    name.to_string()
}

/// A TCP endpoint is reported once per (pid, family, local port, remote address, remote port).
type TcpKey = (u32, Family, u16, SocketAddr);
/// A UDP endpoint: (pid, family, local address, local port).
type UdpKey = (u32, Family, IpAddr, u16);

/// Sees every sample and keeps the findings. No local address goes into a finding: it is the PC's
/// own address.
struct Recorder {
    start: u32,
    requested: Instant,
    tcp_seen: HashSet<TcpKey>,
    udp_seen: HashSet<UdpKey>,
    previous_udp: HashSet<UdpKey>,
    findings: Vec<String>,
}

impl Recorder {
    fn new() -> Self {
        Self {
            start: 0,
            requested: Instant::now(),
            tcp_seen: HashSet::new(),
            udp_seen: HashSet::new(),
            previous_udp: HashSet::new(),
            findings: Vec::new(),
        }
    }

    /// Start `n`'s build is about to be requested.
    fn begin(&mut self, n: u32) {
        self.start = n;
        self.requested = Instant::now();
    }

    fn record(&mut self, sample: &Sample) {
        let ms = self.requested.elapsed().as_millis();
        let n = self.start;
        let role = |pid: u32| sample.roles.get(&pid).map_or("?", String::as_str);
        for row in &sample.tcp {
            if self
                .tcp_seen
                .insert((row.pid, row.family, row.local_port, row.remote))
            {
                self.findings.push(format!(
                    "start {n} +{ms} ms: {} (pid {}) TCP -> {} state {}",
                    role(row.pid),
                    row.pid,
                    row.remote,
                    tcp_state(row.state)
                ));
            }
        }
        let current: HashSet<UdpKey> = sample
            .udp
            .iter()
            .map(|row| (row.pid, row.family, row.local, row.local_port))
            .collect();
        for key in &current {
            let (pid, family, _, local_port) = *key;
            if self.previous_udp.contains(key) && self.udp_seen.insert(*key) {
                self.findings.push(format!(
                    "start {n} +{ms} ms: {} (pid {pid}) UDP{} local port {local_port}, open across two samples",
                    role(pid),
                    family.digit()
                ));
            }
        }
        self.previous_udp = current;
    }
}

#[test]
fn settings_window_webview_opens_no_connection() {
    use tauri::{AppHandle, Manager, Wry};
    use yaw_core::appearance::Theme;
    use yaw_shell::bridge::{SETTINGS, is_open, keep_running, window};

    /// Take a sample and give it to the recorder.
    fn look(recorder: &mut Recorder, n: u32) -> Result<Sample, String> {
        let sample = sample().map_err(|error| format!("start {n}: {error}"))?;
        recorder.record(&sample);
        Ok(sample)
    }

    /// The controller's steps for the two starts; the first failure ends them.
    fn steps(handle: &AppHandle<Wry>, folder: &Path, recorder: &mut Recorder) -> Result<(), String> {
        for n in 1..=2u32 {
            // 1-2. Request the build on the main thread.
            recorder.begin(n);
            let requested = Instant::now();
            let (built_tx, built_rx) = mpsc::channel::<Result<(), String>>();
            let (main, path) = (handle.clone(), folder.to_path_buf());
            handle
                .run_on_main_thread(move || {
                    let built = window(&main, path, Theme::Dark)
                        .visible(false)
                        .focused(false)
                        .build()
                        .map(|_| ())
                        .map_err(|error| error.to_string());
                    let _ = built_tx.send(built);
                })
                .map_err(|error| format!("start {n}: the main thread is gone: {error}"))?;

            // 3. Watch the start for WATCH from its first WebView2 process.
            let mut built = false;
            let mut first_webview: Option<Instant> = None;
            loop {
                let sample = look(recorder, n)?;
                if first_webview.is_none() && sample.webviews > 0 {
                    first_webview = Some(Instant::now());
                }
                match built_rx.try_recv() {
                    Ok(Ok(())) => built = true,
                    Ok(Err(error)) => return Err(format!("start {n}: building the window failed: {error}")),
                    Err(_) => {}
                }
                match first_webview {
                    Some(first) if built && first.elapsed() >= WATCH => break,
                    Some(_) if built => {}
                    _ if requested.elapsed() >= STEP_DEADLINE => {
                        return Err(if built {
                            format!("start {n}: no WebView2 process started below the test")
                        } else {
                            format!("start {n}: the main thread didn't build the window")
                        });
                    }
                    _ => {}
                }
                thread::sleep(SAMPLE);
            }

            // 4. The first start uses the given folder.
            if n == 1 && !folder.join("EBWebView").exists() {
                return Err("start 1: WebView2 didn't use the given folder".to_string());
            }

            // 5. Close the window.
            handle
                .get_webview_window(SETTINGS)
                .ok_or_else(|| format!("start {n}: the settings window doesn't exist"))?
                .close()
                .map_err(|error| format!("start {n}: closing the window failed: {error}"))?;

            // 6. Its WebView2 processes end.
            let closed = Instant::now();
            loop {
                let sample = look(recorder, n)?;
                if sample.webviews == 0 && !is_open(handle) {
                    break;
                }
                if closed.elapsed() >= STEP_DEADLINE {
                    return Err(format!("start {n}: WebView2 didn't end after the window closed"));
                }
                thread::sleep(SAMPLE);
            }
        }
        Ok(())
    }

    let dir = TempDir::new();
    let folder: PathBuf = dir.join("WebView2");
    let mut context = tauri::generate_context!();
    // No dev server in tests: the page URL becomes http://tauri.localhost/.
    context.config_mut().build.dev_url = None;
    let (outcome_tx, outcome_rx) = mpsc::channel::<(Result<(), String>, Vec<String>)>();

    let app = tauri::Builder::default()
        .any_thread()
        .setup({
            let folder = folder.clone();
            move |app| {
                let handle = app.handle().clone();
                thread::spawn(move || {
                    let mut recorder = Recorder::new();
                    let outcome = steps(&handle, &folder, &mut recorder);
                    let code = if outcome.is_ok() { 0 } else { 1 };
                    let _ = outcome_tx.send((outcome, recorder.findings));
                    handle.exit(code);
                });
                Ok(())
            }
        })
        .build(context)
        .expect("the app builds");
    let code = app.run_return(|_, event| keep_running(&event));

    let (outcome, findings) = outcome_rx
        .recv_timeout(STEP_DEADLINE)
        .expect("the controller reports its outcome");
    assert_eq!(outcome, Ok(()), "every step passes");
    assert!(
        findings.is_empty(),
        "the settings window's WebView2 opened network endpoints:\n{}",
        findings.join("\n")
    );
    assert_eq!(code, 0, "the app exits with the controller's code");
    std::fs::remove_dir_all(&folder).expect("WebView2 released its folder");
}
