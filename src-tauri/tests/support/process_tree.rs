//! The processes below a root process, for the tests that watch the test program's WebView2
//! processes (DESIGN.md §4.6).
//!
//! Windows records a process's parent id when the process starts and never updates it, and it gives
//! the id of an ended process to a new one. A recorded parent id can therefore name a newer process
//! that took the id after the real parent ended, and following recorded parent ids alone adopts the
//! older process and everything below it. So a process counts as a child only if it started no
//! earlier than its recorded parent. Creation times are wall-clock times: a child started while the
//! clock was set back past its parent's start would be left out.

use std::collections::{HashMap, HashSet};

/// A listed process: its id, the parent id Windows recorded when it started, and its exe name.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: u32,
    pub parent: u32,
    pub name: String,
}

/// The processes below `root` in `processes`, without `root` itself, in the order they are found.
///
/// A process is below `root` when its recorded parent is `root` or below it, and it started no
/// earlier than that parent. `root_created` is the root's creation time; `created` gives another
/// process's creation time in the same unit, or None when it can't be read. A process whose
/// creation time can't be read is left out with everything below it: it has ended, or it belongs to
/// another user or is protected, like the orphans of an ended system process. `created` is asked
/// only about processes whose recorded parent is in the tree, and at most once about each.
pub fn below(
    processes: &[Process],
    root: u32,
    root_created: u64,
    mut created: impl FnMut(u32) -> Option<u64>,
) -> Vec<&Process> {
    let mut times: HashMap<u32, u64> = HashMap::from([(root, root_created)]);
    let mut asked: HashSet<u32> = HashSet::new();
    let mut found = Vec::new();
    let mut grown = true;
    while grown {
        grown = false;
        for process in processes {
            if times.contains_key(&process.pid) {
                continue;
            }
            let Some(&parent_created) = times.get(&process.parent) else {
                continue;
            };
            if !asked.insert(process.pid) {
                continue;
            }
            if let Some(time) = created(process.pid).filter(|&time| time >= parent_created) {
                times.insert(process.pid, time);
                found.push(process);
                grown = true;
            }
        }
    }
    found
}

/// Every process on the PC, from a Toolhelp snapshot.
#[cfg(windows)]
pub fn list() -> Result<Vec<Process>, String> {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
    };

    // SAFETY: a plain call; the returned handle is closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }
        .map_err(|error| format!("listing the processes failed: {error}"))?;
    let mut processes = Vec::new();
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
        processes.push(Process {
            pid: entry.th32ProcessID,
            parent: entry.th32ParentProcessID,
            name: String::from_utf16_lossy(&entry.szExeFile[..length]),
        });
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

/// A process's creation time in 100 ns units since 1601 (UTC), or None when Windows doesn't let
/// the test open the process: it has ended, or it belongs to another user or is protected.
#[cfg(windows)]
pub fn created(pid: u32) -> Option<u64> {
    use windows::Win32::Foundation::{CloseHandle, FILETIME};
    use windows::Win32::System::Threading::{
        GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
    };

    // SAFETY: a plain call; the returned handle is closed below.
    let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut creation = FILETIME::default();
    let (mut exit, mut kernel, mut user) = (FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: the handle is open with a query right, and the four FILETIMEs are live.
    let read = unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) };
    // SAFETY: the handle came from OpenProcess and is closed once.
    let _ = unsafe { CloseHandle(process) };
    read.ok()?;
    Some((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}
