//! Entry point for `evoker-walls` — standalone TUI & CLI wallpaper browser for Evoker Shell.

mod cli;
mod collections;
mod env;
mod http;
mod model;
mod packs;
mod providers;
mod tui;

use std::process::ExitCode;

use crate::env::{WallsConfig, WallsPaths};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("evoker-walls: {err}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: &[String]) -> Result<(), String> {
    match args.first().map(String::as_str) {
        Some("-h" | "--help" | "help") => {
            print!("{}", cli::HELP_TEXT);
            Ok(())
        }
        Some("-V" | "--version") => {
            println!("evoker-walls {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        _ => {
            let paths = WallsPaths::from_env()?;
            let mut cfg = WallsConfig::load_or_default(&paths.walls_config_file);
            if args.iter().any(|a| a == "--allow-nsfw") {
                cfg.allow_nsfw = true;
            }
            match args.first().map(String::as_str) {
                None => tui::run_tui(paths, cfg, None),
                Some("--allow-nsfw") => tui::run_tui(paths, cfg, None),
                Some("tui") => {
                    let words: Vec<&str> = args[1..]
                        .iter()
                        .map(String::as_str)
                        .filter(|a| *a != "--allow-nsfw")
                        .collect();
                    let q = (!words.is_empty()).then(|| words.join(" "));
                    tui::run_tui(paths, cfg, q)
                }
                Some("search") => cli::run_search(&paths, &cfg, &args[1..]),
                Some("download") => cli::run_download(&paths, &args[1..]),
                Some("pack") => cli::run_pack(&paths, &cfg, &args[1..]),
                Some("collection") => cli::run_collection(&paths, &args[1..]),
                Some("init-config") => {
                    cfg.save_0600(&paths.walls_config_file)?;
                    println!("saved 0600 config: {}", paths.walls_config_file.display());
                    Ok(())
                }
                Some("info") => cli::run_info(&paths, args.iter().any(|a| a == "--json")),
                Some(other) => Err(format!(
                    "unknown subcommand '{other}' (try `evoker-walls --help`)"
                )),
            }
        }
    }
}
