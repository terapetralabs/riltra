// SPDX-License-Identifier: Apache-2.0
//! A slow `git` for tests. While `hold_ms.txt` next to it says more than 0, it keeps a real
//! `git hash-object --stdin` running for that long, so a query is provably in the middle of
//! Git, then runs the requested command with the real git named in `real_git.txt`.

use std::process::{Command, Stdio};

fn main() {
    let dir = std::env::current_exe().expect("exe");
    let dir = dir.parent().expect("dir");
    let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
    let real = read("real_git.txt").trim().to_string();
    let mut hold: u64 = read("hold_ms.txt").trim().parse().unwrap_or(0);
    // `hold_env.txt` names a variable: then only calls that carry it are held.
    let only = read("hold_env.txt").trim().to_string();
    if !only.is_empty() && std::env::var_os(&only).is_none() {
        hold = 0;
    }
    if hold > 0 {
        // Needs no repository: callers name theirs with `-C`, not the working directory.
        let held = Command::new(&real)
            .args(["hash-object", "--stdin"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        std::thread::sleep(std::time::Duration::from_millis(hold));
        if let Ok(mut child) = held {
            drop(child.stdin.take());
            let _ = child.wait();
        }
    }
    let status = Command::new(&real)
        .args(std::env::args_os().skip(1))
        .status()
        .expect("real git");
    std::process::exit(status.code().unwrap_or(1));
}
