// SPDX-License-Identifier: Apache-2.0
//! A command that runs longer than its time is ended before the call returns.
use airk_process::bounded_command::capture;
use std::{
    process::Command,
    time::{Duration, Instant},
};

/// A system program that runs for a minute.
fn slow() -> Command {
    if cfg!(windows) {
        let mut ping =
            Command::new(airk_process::bounded_command::windows_tool("PING.EXE").unwrap());
        ping.args(["-n", "60", "127.0.0.1"]);
        ping
    } else {
        let mut sleep = Command::new("/bin/sleep");
        sleep.arg("60");
        sleep
    }
}

#[test]
fn a_command_past_its_time_is_an_error_at_once() {
    let started = Instant::now();
    let result = capture(&mut slow(), None, Duration::from_millis(300));
    let Err(error) = result else {
        panic!("the command ended within its time");
    };
    assert!(error.to_string().contains("deadline"), "{error:#}");
    assert!(started.elapsed() < Duration::from_secs(30));
}
