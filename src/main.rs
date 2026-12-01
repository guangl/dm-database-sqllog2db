//! Binary entry point; command handling lives in the library.

mod plugin_info;

use dm_database_sqllog2db::cli;

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if matches!(args.as_slice(), [arg] if arg == "--dameng-plugin-info") {
        plugin_info::print();
        return;
    }
    if cli::completion::handle(&args) {
        return;
    }
    let code = cli::run();
    if code != 0 {
        std::process::exit(code);
    }
}
