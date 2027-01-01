// SPDX-License-Identifier: Apache-2.0
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};

/// Runs the binary with a time limit, so a walk, read or pipe that never ends
/// fails the test. Output goes to files in `home`, so a full pipe cannot stall
/// the child and only riltra's own git pipes can deadlock.
pub fn riltra_within(limit: Duration, home: &Path, args: &[&str]) -> (i32, String, String) {
    let out_path = home.join("stdout.txt");
    let err_path = home.join("stderr.txt");
    let mut child = Command::new(env!("CARGO_BIN_EXE_riltra"))
        .args(args)
        .env("RILTRA_HOME", home)
        .stdout(std::fs::File::create(&out_path).unwrap())
        .stderr(std::fs::File::create(&err_path).unwrap())
        .spawn()
        .expect("spawn riltra");
    let deadline = Instant::now() + limit;
    loop {
        if let Some(status) = child.try_wait().expect("poll riltra") {
            let out = std::fs::read_to_string(&out_path).unwrap();
            let err = std::fs::read_to_string(&err_path).unwrap();
            assert!(!err.contains("panicked"), "{args:?}: {err}");
            return (status.code().unwrap_or(-1), out, err);
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("riltra did not finish within {limit:?}: {args:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}
