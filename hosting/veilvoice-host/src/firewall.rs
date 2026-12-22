// SPDX-License-Identifier: GPL-3.0-or-later
//! A temporary Windows Firewall rule, for sharing the site on your network.
//!
//! Only needed when the site listens beyond this computer (`--lan`). The rule
//! is added only after you say yes, and it is as narrow as Windows allows:
//! inbound TCP, this program only, the chosen port only, devices on your own
//! subnet only, and the Private network profile only, so it does nothing on
//! public Wi-Fi.
//!
//! Adding and removing a rule needs administrator rights, so each change goes
//! through `netsh` started with Windows' own elevation prompt. The rule is
//! removed when the site stops, including the idle shut-off, and any rule
//! left behind by a crash is removed on the next start.
//!
//! Without the rule, Windows would show its own firewall prompt when the
//! program first listens on the network, and saying yes there makes a
//! permanent rule. So LAN mode does not start unless this rule is in place.

use crate::ask::{Ask, Question};
use std::path::Path;

/// The rule's name, which is also how it is found again to be removed.
pub const RULE_NAME: &str = "VeilVoice site (temporary)";

/// The `netsh` arguments that add the rule.
pub fn add_arguments(port: u16, program: &Path) -> Result<String, String> {
    let program = program
        .to_str()
        .ok_or("the program's path is not valid text")?;
    if program.contains('"') || program.chars().any(char::is_control) {
        return Err(
            "the program's path contains characters a firewall rule cannot hold".to_owned(),
        );
    }
    Ok(format!(
        "advfirewall firewall add rule name=\"{RULE_NAME}\" dir=in action=allow protocol=TCP localport={port} remoteip=localsubnet program=\"{program}\" profile=private enable=yes"
    ))
}

/// The `netsh` arguments that remove the rule.
pub fn delete_arguments() -> String {
    format!("advfirewall firewall delete rule name=\"{RULE_NAME}\"")
}

/// The environment variable that carries netsh's arguments to PowerShell.
pub const ARGUMENTS_VARIABLE: &str = "VEILVOICE_HOST_NETSH";

/// The environment variable that carries netsh's full path to PowerShell.
pub const NETSH_VARIABLE: &str = "VEILVOICE_HOST_NETSH_PATH";

/// The PowerShell command that runs netsh through the elevation prompt and
/// returns its exit code.
///
/// It is fixed text. The program path and arguments reach it through
/// environment variables, never pasted into the command, so no quote in a
/// folder name (PowerShell treats four kinds of quote mark as quotes) can
/// change what runs.
pub const ELEVATED_COMMAND: &str = "$p = Start-Process -FilePath $env:VEILVOICE_HOST_NETSH_PATH -ArgumentList $env:VEILVOICE_HOST_NETSH -Verb RunAs -WindowStyle Hidden -Wait -PassThru; exit $p.ExitCode";

/// The question asked before the rule is added.
pub fn question(port: u16) -> Question {
    Question {
        action: format!("Add a temporary Windows Firewall rule for port {port}"),
        why: "So other devices on your private network can open the site. Windows will ask for administrator rights.".to_owned(),
        gives: "The site on your other devices. The rule covers only this program on this port on private networks, and is removed when the site stops.".to_owned(),
    }
}

/// Run `netsh` elevated. Windows only.
#[cfg(windows)]
fn run_elevated(netsh_arguments: &str) -> Result<(), String> {
    let mut command = std::process::Command::new(crate::programs::system32(
        r"WindowsPowerShell\v1.0\powershell.exe",
    ));
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Restricted",
            "-Command",
            ELEVATED_COMMAND,
        ])
        .env(ARGUMENTS_VARIABLE, netsh_arguments)
        .env(NETSH_VARIABLE, crate::programs::system32("netsh.exe"));
    crate::gate::hide_window(&mut command);
    let status = command
        .status()
        .map_err(|e| format!("could not start PowerShell: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(
            "Windows did not change the firewall rule (the prompt may have been declined)"
                .to_owned(),
        )
    }
}

/// Whether the rule exists. Reading rules needs no elevation.
#[cfg(windows)]
pub fn exists() -> bool {
    use std::os::windows::process::CommandExt;
    let mut command = std::process::Command::new(crate::programs::system32("netsh.exe"));
    // Passed as written: netsh reads name="..." itself, and the standard
    // quoting would wrap the whole token in a second pair of quotes.
    command.raw_arg(format!(
        "advfirewall firewall show rule name=\"{RULE_NAME}\""
    ));
    command
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    crate::gate::hide_window(&mut command);
    command.status().is_ok_and(|s| s.success())
}

#[cfg(not(windows))]
pub fn exists() -> bool {
    false
}

/// The rule while it exists. Dropping it removes the rule.
pub struct Rule {
    active: bool,
}

impl Rule {
    /// Ask, then add the rule. On anything but Windows there is nothing to do.
    pub fn open(port: u16, ask: &dyn Ask) -> Result<Self, String> {
        #[cfg(windows)]
        {
            let program = std::env::current_exe()
                .map_err(|e| format!("cannot find this program's path: {e}"))?;
            let arguments = add_arguments(port, &program)?;
            if !ask.ask(&question(port)) {
                return Err(
                    "the firewall rule was not allowed, so the site stays on this computer only"
                        .to_owned(),
                );
            }
            run_elevated(&arguments)?;
            Ok(Self { active: true })
        }
        #[cfg(not(windows))]
        {
            let _ = (port, ask);
            Ok(Self { active: false })
        }
    }

    /// Remove the rule now.
    pub fn close(mut self) -> Result<(), String> {
        self.active = false;
        remove()
    }
}

impl Drop for Rule {
    fn drop(&mut self) {
        if self.active {
            let _ = remove();
        }
    }
}

/// Remove the rule if it is there.
pub fn remove() -> Result<(), String> {
    #[cfg(windows)]
    {
        if exists() {
            return run_elevated(&delete_arguments());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rule_is_limited_to_this_program_port_and_private_networks() {
        let args = add_arguments(8720, Path::new(r"C:\Tools\veilvoice-host.exe")).unwrap();
        assert!(args.contains("localport=8720"));
        assert!(args.contains(r#"program="C:\Tools\veilvoice-host.exe""#));
        assert!(args.contains("profile=private"));
        assert!(args.contains("dir=in"));
        assert!(args.contains(&format!("name=\"{RULE_NAME}\"")));
    }

    #[test]
    fn a_path_that_could_break_out_of_the_quotes_is_refused() {
        assert!(add_arguments(8720, Path::new("C:\\a\" profile=any \"b.exe")).is_err());
        assert!(add_arguments(8720, Path::new("C:\\a\nb.exe")).is_err());
    }

    #[test]
    fn the_powershell_command_holds_no_path_or_argument() {
        // Everything variable arrives through the environment, so a quote
        // mark of any kind in a folder name cannot end a string early.
        assert!(ELEVATED_COMMAND.contains(&format!("$env:{ARGUMENTS_VARIABLE}")));
        assert!(ELEVATED_COMMAND.contains(&format!("$env:{NETSH_VARIABLE}")));
        assert!(!ELEVATED_COMMAND.contains('\''));
        assert!(!ELEVATED_COMMAND.contains('"'));
    }

    #[test]
    fn the_rule_only_lets_in_this_subnet() {
        let args = add_arguments(8720, Path::new("C:\\Ryder\u{2019}s apps\\x.exe")).unwrap();
        assert!(args.contains("remoteip=localsubnet"));
    }

    #[test]
    fn delete_names_the_same_rule() {
        assert!(delete_arguments().contains(RULE_NAME));
    }

    #[test]
    fn the_question_says_when_the_rule_goes() {
        assert!(question(8720).gives.contains("removed when the site stops"));
    }
}
