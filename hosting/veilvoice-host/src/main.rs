// SPDX-License-Identifier: GPL-3.0-or-later
//! `veilvoice-host`: the command line, the interactive menu, and the window.

#![forbid(unsafe_code)]

use clap::Parser;
use std::io::IsTerminal;
use std::process::ExitCode;
use veilvoice_host::ask::{Ask, InAdvance, Terminal};
use veilvoice_host::cli::{Cli, Command, FirewallAction};
use veilvoice_host::gate::{Gate, System};
use veilvoice_host::repo::Repo;
use veilvoice_host::settings::Settings;
use veilvoice_host::{art, firewall, gui, menu, palette, run, vps};

fn main() -> ExitCode {
    let cli = Cli::parse();
    let result = match cli.command {
        None if std::io::stdin().is_terminal() && std::io::stdout().is_terminal() => menu::run(),
        None | Some(Command::Window) => gui::run(),
        Some(Command::Start(args)) => start(&args),
        Some(Command::Check {
            repo,
            allow_network,
        }) => check(repo.as_deref(), allow_network),
        Some(Command::Firewall {
            action: FirewallAction::Close,
        }) => firewall::remove().map(|()| println!("No temporary firewall rule is left.")),
        Some(Command::VpsUnit {
            program,
            repo,
            cert,
            key,
        }) => vps::unit(&program, &repo, &cert, &key).map(|unit| print!("{unit}")),
        Some(Command::Palettes) => {
            let (palettes, problems) =
                palette::all(veilvoice_host::settings::palette_folder().as_deref());
            for p in &palettes {
                println!(
                    "{:<20} {}{}",
                    p.id,
                    p.name,
                    if p.id == palette::DEFAULT {
                        "  (default)"
                    } else {
                        ""
                    }
                );
            }
            for problem in problems {
                eprintln!("skipped: {problem}");
            }
            Ok(())
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("veilvoice-host: {e}");
            ExitCode::FAILURE
        }
    }
}

fn asker(allow_network: bool) -> Box<dyn Ask> {
    if allow_network {
        Box::new(InAdvance)
    } else {
        Box::new(Terminal)
    }
}

fn start(args: &veilvoice_host::cli::StartArgs) -> Result<(), String> {
    let settings = Settings::load();
    let options = args.options(&settings);
    if options.mode == run::Mode::Local && art::use_colour() {
        let (palettes, _) = palette::all(veilvoice_host::settings::palette_folder().as_deref());
        print!(
            "{}",
            art::render(Some(palette::pick(&palettes, &settings.theme)))
        );
    } else if options.mode == run::Mode::Local {
        print!("{}", art::render(None));
    }
    let stop = run::stop_signal();
    let stopped = run::start(
        &options,
        asker(args.allow_network).as_ref(),
        &mut |line| println!("  {line}"),
        &mut |url| println!("\nServing at {url}  (Ctrl+C stops it)"),
        stop,
    )?;
    println!("{}", run::stopped_message(stopped, options.idle));
    Ok(())
}

fn check(repo: Option<&std::path::Path>, allow_network: bool) -> Result<(), String> {
    let repo = Repo::locate(repo)?;
    let passed =
        Gate::new(&repo.root, &System)?.run(asker(allow_network).as_ref(), &mut |line| {
            println!("  {line}");
        })?;
    println!(
        "Release {} is in place at {}; this build can serve it.",
        passed.tag, passed.head
    );
    Ok(())
}
