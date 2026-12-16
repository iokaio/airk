// SPDX-License-Identifier: Apache-2.0

use super::release_login_console;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Console::{GetConsoleProcessList, GetConsoleWindow};
use windows_sys::Win32::System::Threading::{CREATE_NEW_CONSOLE, DETACHED_PROCESS};
use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, PostMessageW, WM_CLOSE};

const TIMEOUT: Duration = Duration::from_secs(10);
const FIXTURE: &str = "setup_role::login_console_tests::login_console_fixture";
const KEEPER: &str = "setup_role::login_console_tests::login_console_keeper";

struct Fixture(Child);

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn command(test: &str) -> Command {
    let mut process = Command::new(std::env::current_exe().unwrap());
    process
        .args(["--ignored", "--exact", test, "--nocapture"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit());
    process
}

fn observations(child: &mut Child) -> Receiver<String> {
    let (sender, receiver) = mpsc::channel();
    let stdout = child.stdout.take().unwrap();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(observation) = line.strip_prefix("console-fixture ") {
                let _ = sender.send(observation.to_owned());
            }
        }
    });
    receiver
}

fn next(observations: &Receiver<String>) -> String {
    observations
        .recv_timeout(TIMEOUT)
        .expect("fixture observation")
}

fn attached_count() -> u32 {
    let mut pids = [0; 4];
    // SAFETY: the output buffer holds the stated number of process IDs.
    unsafe { GetConsoleProcessList(pids.as_mut_ptr(), pids.len() as u32) }
}

fn console_window() -> HWND {
    // SAFETY: GetConsoleWindow takes no arguments.
    unsafe { GetConsoleWindow() }
}

fn wait_for_window_close(window: HWND) {
    let deadline = Instant::now() + TIMEOUT;
    // SAFETY: IsWindow checks the numeric window handle without dereferencing it.
    while unsafe { IsWindow(window) } != 0 {
        assert!(
            Instant::now() < deadline,
            "private console window stayed open"
        );
        std::thread::yield_now();
    }
}

#[test]
#[ignore = "private process fixture"]
fn login_console_keeper() {
    assert_ne!(attached_count(), 0);
    println!("console-fixture keeper attached");
    let _ = std::io::stdin().read_line(&mut String::new());
}

#[test]
#[ignore = "private process fixture"]
fn login_console_fixture() {
    // Windows Terminal owns the console streams in the interactive witness.
    // A loopback socket lets the witness keep measuring after that host closes.
    if let Ok(witness) = std::env::var("AIRK_TEST_LOGIN_CONSOLE_WITNESS") {
        let mut socket = TcpStream::connect(witness).unwrap();
        socket.set_read_timeout(Some(TIMEOUT)).unwrap();
        writeln!(
            socket,
            "terminal {} {}",
            std::env::var_os("WT_SESSION").is_some(),
            std::process::id()
        )
        .unwrap();
        run_login_fixture(BufReader::new(socket.try_clone().unwrap()), socket);
    } else {
        run_login_fixture(std::io::stdin().lock(), std::io::stdout().lock());
    }
}

fn run_login_fixture(mut input: impl BufRead, mut output: impl Write) {
    let mut keeper = std::env::var_os("AIRK_TEST_SHARED_LOGIN_CONSOLE").map(|_| {
        let mut keeper = Fixture(command(KEEPER).spawn().unwrap());
        assert_eq!(next(&observations(&mut keeper.0)), "keeper attached");
        keeper
    });
    writeln!(
        output,
        "console-fixture before {} {}",
        attached_count(),
        console_window() as usize
    )
    .unwrap();
    release_login_console().unwrap();
    writeln!(
        output,
        "console-fixture after {} {}",
        attached_count(),
        console_window() as usize
    )
    .unwrap();
    output.flush().unwrap();

    let mut request = String::new();
    input.read_line(&mut request).unwrap();
    if let Some(keeper) = keeper.as_mut() {
        let status = keeper.0.wait().unwrap();
        writeln!(output, "console-fixture keeper exited {status}").unwrap();
    }
    if !request.is_empty() {
        writeln!(output, "console-fixture still running").unwrap();
    }
}

#[test]
fn service_login_releases_new_console_and_survives_host_close() {
    for (flags, shared) in [
        (CREATE_NEW_CONSOLE, false),
        (CREATE_NEW_CONSOLE, true),
        (DETACHED_PROCESS, false),
    ] {
        let mut process = command(FIXTURE);
        process.creation_flags(flags);
        process.env_remove("AIRK_TEST_SHARED_LOGIN_CONSOLE");
        if shared {
            process.env("AIRK_TEST_SHARED_LOGIN_CONSOLE", "1");
        }
        let mut fixture = Fixture(process.spawn().unwrap());
        let observations = observations(&mut fixture.0);
        let before = next(&observations);
        let mut fields = before.split_whitespace();
        assert_eq!(fields.next(), Some("before"));
        let count: u32 = fields.next().unwrap().parse().unwrap();
        let window = fields.next().unwrap().parse::<usize>().unwrap() as HWND;
        if flags == DETACHED_PROCESS {
            assert_eq!(count, 0);
            assert!(window.is_null());
        } else {
            assert!(count >= if shared { 2 } else { 1 });
            assert!(!window.is_null());
        }
        assert_eq!(next(&observations), "after 0 0");
        assert!(fixture.0.try_wait().unwrap().is_none());

        let request = if shared {
            // SAFETY: the isolated fixture just reported its own console HWND.
            assert_ne!(unsafe { PostMessageW(window, WM_CLOSE, 0, 0) }, 0);
            "host close posted"
        } else {
            if !window.is_null() {
                wait_for_window_close(window);
            }
            "check service is alive"
        };
        eprintln!("private console (shared={shared}, initial clients={count}): {request}");
        writeln!(fixture.0.stdin.as_mut().unwrap(), "{request}").unwrap();
        if shared {
            assert!(next(&observations).starts_with("keeper exited "));
            wait_for_window_close(window);
        }
        assert_eq!(next(&observations), "still running");
        assert!(fixture.0.wait().unwrap().success());
    }
}
