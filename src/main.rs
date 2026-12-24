use std::{
    process::ExitCode,
    fmt::Display,
};

use crossterm::style::{Color, Stylize};

use roll::log;

pub fn print_error(message: impl Display) {
    eprintln!("{} {message}", "error:".with(Color::Red).bold());
}

fn main() -> ExitCode {
    #[cfg(debug_assertions)]
    log::init_logger();

    if let Err(err) = roll::init() {
        print_error(err);
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}
