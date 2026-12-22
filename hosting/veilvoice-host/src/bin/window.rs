// SPDX-License-Identifier: GPL-3.0-or-later
//! `veilvoice-host-window`: the window on its own, with no console on Windows,
//! for double-clicking and for shortcuts.

#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

fn main() -> std::process::ExitCode {
    match veilvoice_host::gui::run() {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(_) => std::process::ExitCode::FAILURE,
    }
}
