#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

//! The selection of the processes below a root process, which the WebView2 tests use to find the
//! test program's own processes (DESIGN.md §4.6). Windows records a process's parent id when the
//! process starts and gives the ids of ended processes to new ones, so a recorded parent id can
//! name a newer process: a process counts as a child only if it started no earlier than its
//! recorded parent.
//!
//! The listings and creation times are synthetic: small ids, plain numbers, made-up names. The
//! last test reads the real process list, with a child process it starts itself.

mod support;

/// The pids that `below` finds in a synthetic listing, sorted. `rows` are (pid, recorded parent,
/// exe name); `times` are (pid, creation time, or None when it can't be read), and a pid missing
/// from `times` can't be read either. Expands inside a test, which imports the support module's
/// names.
macro_rules! found {
    ($rows:expr, $root:expr, $root_created:expr, $times:expr) => {{
        use crate::support::process_tree::{Process, below};

        let rows: &[(u32, u32, &str)] = $rows;
        let times: &[(u32, Option<u64>)] = $times;
        let processes: Vec<Process> = rows
            .iter()
            .map(|&(pid, parent, name)| Process {
                pid,
                parent,
                name: name.to_string(),
            })
            .collect();
        let created = |pid: u32| {
            times
                .iter()
                .find(|&&(listed, _)| listed == pid)
                .and_then(|&(_, time)| time)
        };
        let mut pids: Vec<u32> = below(&processes, $root, $root_created, created)
            .iter()
            .map(|process| process.pid)
            .collect();
        pids.sort_unstable();
        pids
    }};
}

#[test]
fn children_created_after_their_parents_are_below_the_root() {
    let rows = [
        (100, 50, "test.exe"),
        (200, 100, "child.exe"),
        (300, 200, "grandchild.exe"),
        (400, 1, "other.exe"),
    ];
    let times = [(200, Some(20)), (300, Some(30)), (400, Some(5))];
    assert_eq!(found!(&rows, 100, 10, &times), [200, 300]);
}

#[test]
fn an_older_tree_below_a_reused_parent_id_is_not_adopted() {
    // 500 started at 10 below an earlier process with id 100, which ended; the test program took
    // the id at 50. 500, 600 and 700 still record 100 as their ancestor.
    let rows = [
        (100, 7, "test.exe"),
        (500, 100, "daemon.exe"),
        (600, 500, "agent.exe"),
        (700, 600, "worker.exe"),
        (200, 100, "msedgewebview2.exe"),
    ];
    let times = [(500, Some(10)), (600, Some(20)), (700, Some(30)), (200, Some(60))];
    assert_eq!(found!(&rows, 100, 50, &times), [200]);
}

#[test]
fn a_reused_parent_id_deeper_in_the_tree_is_caught() {
    // 800 started at 25 below an earlier process with id 300, which ended; the tree's 300 took the
    // id at 30. 800 is newer than the root and than 200, but older than its recorded parent.
    let rows = [
        (100, 7, "test.exe"),
        (200, 100, "browser.exe"),
        (300, 200, "helper.exe"),
        (800, 300, "foreign.exe"),
    ];
    let times = [(200, Some(20)), (300, Some(30)), (800, Some(25))];
    assert_eq!(found!(&rows, 100, 10, &times), [200, 300]);
}

#[test]
fn a_child_created_in_the_same_instant_as_its_parent_counts() {
    let rows = [(100, 7, "test.exe"), (200, 100, "child.exe")];
    let times = [(200, Some(10))];
    assert_eq!(found!(&rows, 100, 10, &times), [200]);
}

#[test]
fn a_process_whose_creation_time_cant_be_read_is_left_out_with_its_tree() {
    let rows = [
        (100, 7, "test.exe"),
        (200, 100, "protected.exe"),
        (300, 200, "child.exe"),
    ];
    let times = [(200, None), (300, Some(30))];
    assert_eq!(found!(&rows, 100, 10, &times), Vec::<u32>::new());
}

#[test]
fn the_listing_order_does_not_matter() {
    let rows = [
        (300, 200, "grandchild.exe"),
        (400, 1, "other.exe"),
        (200, 100, "child.exe"),
        (100, 50, "test.exe"),
    ];
    let times = [(200, Some(20)), (300, Some(30)), (400, Some(5))];
    assert_eq!(found!(&rows, 100, 10, &times), [200, 300]);
}

#[test]
fn the_root_is_never_below_itself() {
    // The test program's recorded parent id belonged to a process that ended; the id now names the
    // test program's own grandchild.
    let rows = [
        (100, 300, "test.exe"),
        (200, 100, "child.exe"),
        (300, 200, "grandchild.exe"),
    ];
    let times = [(100, Some(10)), (200, Some(20)), (300, Some(30))];
    assert_eq!(found!(&rows, 100, 10, &times), [200, 300]);
}

#[test]
fn creation_times_are_asked_only_for_children_of_the_tree_and_once_each() {
    use crate::support::process_tree::{Process, below};

    let mut processes: Vec<Process> = [
        (100, 7, "test.exe"),
        (500, 100, "daemon.exe"),
        (600, 500, "agent.exe"),
        (700, 600, "worker.exe"),
        (200, 100, "msedgewebview2.exe"),
    ]
    .iter()
    .map(|&(pid, parent, name)| Process {
        pid,
        parent,
        name: name.to_string(),
    })
    .collect();
    // 20 unrelated processes: 1000 below 1, each of the others below the one before it.
    processes.extend((1000..1020).map(|pid| Process {
        pid,
        parent: if pid == 1000 { 1 } else { pid - 1 },
        name: "other.exe".to_string(),
    }));
    let times = [(500, 10), (600, 20), (700, 30), (200, 60)];
    let mut asked: Vec<u32> = Vec::new();
    let found: Vec<u32> = below(&processes, 100, 50, |pid| {
        asked.push(pid);
        times
            .iter()
            .find(|&&(listed, _)| listed == pid)
            .map(|&(_, time)| time)
    })
    .iter()
    .map(|process| process.pid)
    .collect();
    asked.sort_unstable();
    assert_eq!(found, [200]);
    assert_eq!(
        asked,
        [200, 500],
        "only the processes whose recorded parent is in the tree, each once"
    );
}

#[cfg(windows)]
#[test]
fn a_child_of_the_test_program_is_below_it() {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use std::time::{SystemTime, UNIX_EPOCH};

    use crate::support::process_tree::{below, created, list};

    /// The child gets no console window.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    /// Creation times count 100 ns units from 1601; the Unix epoch is this many units later.
    const UNIX_EPOCH_UNITS: u64 = 116_444_736_000_000_000;
    /// One day in 100 ns units.
    const DAY_UNITS: u64 = 864_000_000_000;

    let root = std::process::id();
    // cmd.exe waits for commands on its piped input until it is killed.
    let mut child = Command::new("cmd.exe")
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .expect("cmd.exe starts");
    let pid = child.id();
    let root_created = created(root);
    let child_created = created(pid);
    let processes = list();
    let below_root: Option<Vec<u32>> = match (&processes, root_created) {
        (Ok(processes), Some(time)) => Some(
            below(processes, root, time, created)
                .iter()
                .map(|process| process.pid)
                .collect(),
        ),
        _ => None,
    };
    let since_unix_epoch = SystemTime::now().duration_since(UNIX_EPOCH);
    let _ = child.kill();
    let _ = child.wait();

    let now = UNIX_EPOCH_UNITS + u64::try_from(since_unix_epoch.unwrap().as_nanos() / 100).unwrap();
    let root_created = root_created.expect("the test program's creation time can be read");
    assert!(
        root_created <= now && now - root_created < DAY_UNITS,
        "the test program started within the last day: created {root_created}, now {now}"
    );
    assert!(
        child_created.is_some_and(|time| root_created <= time && time <= now),
        "the child started after the test program: test program {root_created}, child {child_created:?}"
    );
    let processes = processes.expect("the processes can be listed");
    assert!(
        processes.iter().any(|process| process.pid == pid
            && process.parent == root
            && process.name.eq_ignore_ascii_case("cmd.exe")),
        "the listing has the child, with the test program as its parent"
    );
    assert!(
        below_root.expect("the tree can be read").contains(&pid),
        "the child is below the test program"
    );
}
