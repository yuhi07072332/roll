use std::{
    fmt::Display,
    io::{self, Read, Write},
    path::PathBuf,
    process::ExitCode,
    sync::mpsc::{self, Receiver, Sender},
    thread,
};

use anyhow::{Context, bail};

use clap::Parser;

use crossterm::{
    event::{self, Event as TermEvent, MouseEvent, MouseEventKind},
    style::{Color, Stylize},
    tty::IsTty,
};

use buffer::{BYTES_PER_READ, Buffer};
use pager::Pager;
use screen::Screen;
use search::{Direction, SearchState};
use terminal::{ScreenSize, TerminalGuard};
use window::{LineWrap, Window};

use crate::{input::Action, screen::Frame, window::WindowConfig};

pub mod log;

mod buffer;
mod input;
mod pager;
mod screen;
mod search;
mod terminal;
mod util;
mod view;
mod window;

fn main() -> ExitCode {
    #[cfg(debug_assertions)]
    log::init_logger();

    if let Err(err) = init() {
        print_error(err);
        return ExitCode::FAILURE;
    }

    ExitCode::SUCCESS
}

pub fn print_error(message: impl Display) {
    eprintln!("{} {message}", "error:".with(Color::Red).bold());
}

#[derive(Parser, Debug)]
#[command(name = "roll")]
#[command(version = "0.1.0")]
struct Args {
    #[arg(short = 'F', long)]
    quit_if_one_screen: bool, // TODO:

    #[arg(short = 'n', long)]
    line_numbers: bool,

    #[arg(short = 'w', long)]
    soft_wrap: bool,

    #[arg(short = 'W', long)]
    hard_wrap: bool,

    #[arg(id = "PATH/TO/FILE")]
    file_path: Option<PathBuf>,
}

enum Event {
    Terminal(TermEvent),
    BufferRead { n: usize, bytes: Box<[u8]> },
    BufferEof,
}

enum Mode {
    Normal,
    Input(InputBox),
}

enum InputAction {
    Search(Direction),
}

enum InputResult {
    Continue(InputBox),
    Cancel,
    Submit { input: String, action: InputAction },
}

struct InputBox {
    input: String,
    prefix: Option<String>,
    action: InputAction,
}

impl InputBox {
    fn new(action: InputAction) -> InputBox {
        InputBox {
            input: String::new(),
            prefix: None,
            action,
        }
    }

    fn prefix(self, prefix: String) -> Self {
        InputBox {
            input: self.input,
            prefix: Some(prefix),
            action: self.action,
        }
    }
}

pub fn init() -> anyhow::Result<()> {
    let args = Args::parse();

    let (tx, rx) = mpsc::channel::<Event>();

    let (buffer, read_pipe_input_thread) = match &args.file_path {
        Some(path) => {
            let buffer = Buffer::from_file(path).context(format!(
                "failed to read file: {}",
                path.to_string_lossy()
            ))?;
            (buffer, None)
        }
        None if io::stdin().is_tty() => {
            bail!("roll: missing file or piped input")
        }
        None => {
            let sender = tx.clone();
            let read_pipe_input_thread =
                Some(thread::spawn(move || read_pipe_input(sender)));
            (Buffer::from_stdin(), read_pipe_input_thread)
        }
    };

    let read_terminal_event_thread =
        thread::spawn(move || read_terminal_event(tx));

    let wrap = if args.hard_wrap {
        LineWrap::HardWrap
    } else if args.soft_wrap {
        LineWrap::SoftWrap
    } else {
        LineWrap::Disabled
    };

    let screen_size = terminal::size()?;

    let window_config = WindowConfig {
        line_numbers: args.line_numbers,
        wrap,
    };

    let pager = Pager::new(Window::new(buffer, window_config), screen_size);

    run_loop(pager, rx)?;

    if let Some(thread) = read_pipe_input_thread {
        thread.join().unwrap()?;
    }

    read_terminal_event_thread.join().unwrap()?;

    Ok(())
}

fn read_pipe_input(tx: Sender<Event>) -> anyhow::Result<()> {
    let mut stdin = io::stdin().lock();

    loop {
        let mut buf = [0u8; BYTES_PER_READ];
        let n = stdin.read(&mut buf)?;

        if n == 0 {
            break;
        }
        tx.send(Event::BufferRead {
            n,
            bytes: Box::new(buf),
        })?;
    }

    tx.send(Event::BufferEof)?;
    Ok(())
}

fn read_terminal_event(tx: Sender<Event>) -> anyhow::Result<()> {
    loop {
        tx.send(Event::Terminal(event::read()?))?;
    }
}

fn run_loop(mut pager: Pager, receiver: Receiver<Event>) -> anyhow::Result<()> {
    let _terminal = TerminalGuard::init()?;
    let mut screen = Screen::new();

    while !pager.should_quit {
        let frame = Frame {
            width: pager.screen_width,
            height: pager.screen_height,
            window: &pager.window(),
        };

        screen.draw_frame(&frame)?;
        match receiver.recv()? {
            Event::BufferRead { n, bytes } => {
                pager.window().buffer_mut().on_buffer_read(n, bytes);
            }
            Event::Terminal(TermEvent::Resize(width, height)) => {
                pager.screen_width = width as usize;
                pager.screen_height = height as usize;
            }
            Event::Terminal(ev) => { 
                if let Some(action) = input::on_user_input_event(
                    ev,
                    &mut pager.mode,
                    pager.text_input.as_mut()
                ) {
                    handle_action(&mut pager, action)
                }
            }
            Event::BufferEof => {
                pager.window().buffer_mut().on_buffer_eof();
            }
        }
    }

    Ok(())
}

fn handle_action(pager: &mut Pager, action: Action) {

}
