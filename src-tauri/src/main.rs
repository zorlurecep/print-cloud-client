//! Print Cloud Client - Entry Point
//!
//! This is the main entry point for the application.
//! It parses command-line arguments and delegates to lib::run().

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(
    all(not(debug_assertions), target_os = "windows"),
    windows_subsystem = "windows"
)]
#![cfg_attr(
    all(debug_assertions, target_os = "windows"),
    windows_subsystem = "console"
)]

use clap::Parser;
use print_cloud_client::LogLevel;

#[derive(Parser, Debug)]
#[command(name = "print-cloud-client")]
#[command(about = "Desktop client for Print Cloud Gateway")]
#[command(version)]
struct Args {
    /// Set the log level
    #[arg(short = 'v', long = "verbosity", default_value = "info")]
    log_level: LogLevel,
}

fn main() {
    let args = Args::parse();
    let log_level: String = args.log_level.into();

    let _guard = print_cloud_client::run(log_level);
    drop(_guard); // explicit drop to flush log buffers before process exit
}
