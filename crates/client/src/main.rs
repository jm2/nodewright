// SPDX-License-Identifier: GPL-3.0-or-later
//! Nodewright, the game client.
//!
//! ```text
//! nodewright                          the main menu
//! nodewright --ai N                   straight into a game against N AI
//! nodewright --host [--humans N]      host on the LAN (others join you)
//! nodewright --join ADDR [--fp HEX]   join a host by address
//! nodewright --find                   join the first open game on the LAN
//! ```
//!
//! Every mode talks to an authoritative server (in-process for solo and
//! host) through the same protocol (ADR 0004).

// Release builds on Windows open no console window next to the game. Output
// can still be redirected (`nodewright.exe --help > help.txt`).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [flag, dir] = &args[..]
        && flag == "--write-sounds"
    {
        return match client::write_sounds(std::path::Path::new(dir)) {
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("can't write the sounds to {dir}: {e}");
                ExitCode::FAILURE
            }
        };
    }
    match client::Launch::from_args(args) {
        Ok(launch) => {
            client::run(launch);
            ExitCode::SUCCESS
        }
        Err(client::ArgError::Help) => {
            println!("{}", client::USAGE);
            ExitCode::SUCCESS
        }
        Err(client::ArgError::Bad(why)) => {
            eprintln!("{why}");
            ExitCode::from(2)
        }
    }
}
