// SPDX-License-Identifier: Apache-2.0
//! Disposable installed client image for the Unix setup-parent regression.
use std::{io::Read, process::Command};

fn main() {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next().expect("setup image or --hold is required");
    if first == "--hold" {
        let mut byte = [0];
        std::io::stdin()
            .read(&mut byte)
            .expect("wait for fixture release");
    } else if first == "--version" {
        let version = option_env!("AIRK_TEST_CLIENT_VERSION").expect("fixture version");
        println!("airk {version}");
    } else {
        println!("waiting client process {}", std::process::id());
        let status = Command::new(first)
            .args(arguments)
            .status()
            .expect("run the native setup fixture");
        std::process::exit(status.code().unwrap_or(1));
    }
}
