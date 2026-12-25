mod commands;

use std::env;
use std::process;

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let Some(cmd) = args.first() else {
        commands::print_usage();
        process::exit(1);
    };
    if matches!(cmd.as_str(), "-h" | "--help" | "help") {
        commands::print_usage();
        return;
    }
    if let Err(err) = commands::dispatch(cmd, &args[1..]) {
        eprintln!("error: {err}");
        process::exit(1);
    }
}
