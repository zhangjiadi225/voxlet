mod commands;

use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        commands::print_usage();
        process::exit(1);
    };
    if matches!(cmd.as_str(), "-V" | "--version") {
        println!("Voxlet {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if matches!(cmd.as_str(), "-h" | "--help" | "help") {
        if let Some(target) = args.get(1) {
            if let Err(err) = commands::print_command_help(target) {
                eprintln!("error: {err}");
                process::exit(1);
            }
        } else {
            commands::print_usage();
        }
        return;
    }
    if let Err(err) = commands::dispatch(cmd, &args[1..]) {
        eprintln!("error: {err}");
        process::exit(1);
    }
}
