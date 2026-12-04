mod action;
mod app;
mod apps;
mod cli;
mod entry;
mod fsops;
mod icons;
mod jobs;
mod keymap;
mod overlay;
mod preview;
mod ui;

use std::io;
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;

use crossterm::cursor::Show;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

use app::{App, Launch};

fn main() -> ExitCode {
    let args = match cli::parse(std::env::args_os().skip(1)) {
        Ok(cli::Parsed::Run(args)) => args,
        Ok(cli::Parsed::Help) => {
            println!("lazyfm {}\n{}", env!("CARGO_PKG_VERSION"), cli::HELP);
            return ExitCode::SUCCESS;
        }
        Ok(cli::Parsed::Version) => {
            println!("lazyfm {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        Err(msg) => {
            eprintln!("lazyfm: {msg}\ntry 'lazyfm --help'");
            return ExitCode::from(2);
        }
    };
    // check the path before taking over the terminal, so errors are readable.
    let start = match args.path.as_deref().map(std::fs::canonicalize).transpose() {
        Ok(start) => start,
        Err(err) => {
            let path = args.path.unwrap_or_default();
            eprintln!("lazyfm: {}: {err}", path.display());
            return ExitCode::from(2);
        }
    };

    let cwd = match tui(start) {
        Ok(cwd) => cwd,
        Err(err) => {
            eprintln!("lazyfm: {err}");
            return ExitCode::FAILURE;
        }
    };
    if let Some(file) = args.cwd_file
        && let Err(err) = std::fs::write(&file, cwd.as_os_str().as_bytes())
    {
        eprintln!("lazyfm: couldn't write {}: {err}", file.display());
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

/// Run the ui. Returns the folder the active tab ended up in.
fn tui(start: Option<PathBuf>) -> io::Result<PathBuf> {
    let mut terminal = ratatui::init();
    // ratatui::init's panic hook restores raw mode and the main screen, but
    // not mouse capture, which would leave the terminal printing escape codes
    // on every mouse move. wrap it so that gets turned off too.
    let ratatui_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = execute!(io::stdout(), DisableMouseCapture);
        ratatui_hook(info);
    }));
    let _ = execute!(io::stdout(), EnableMouseCapture);
    let result = run(&mut terminal, start);
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal, start: Option<PathBuf>) -> io::Result<PathBuf> {
    let mut app = App::open(start);
    while !app.should_quit {
        app.tick();
        terminal.draw(|frame| ui::draw(frame, &mut app))?;
        // redraw more often while a job is running, so its progress moves.
        let wait = if app.job.is_some() { 100 } else { 250 };
        if event::poll(Duration::from_millis(wait))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => app.handle_key(key),
                Event::Mouse(mouse) => app.handle_mouse(mouse),
                Event::Resize(_, _) => {}
                _ => {}
            }
        }
        if let Some(launch) = app.pending.take() {
            let result = run_in_terminal(terminal, &launch);
            app.finished_launch(&launch, result);
        }
    }
    Ok(app.tab().cwd.clone())
}

/// Give the terminal to a program like nvim: leave the alternate screen and
/// raw mode, run it with our stdin/stdout, wait for it, then take the
/// terminal back and force a full redraw.
fn run_in_terminal(
    terminal: &mut ratatui::DefaultTerminal,
    launch: &Launch,
) -> io::Result<std::process::ExitStatus> {
    execute!(
        io::stdout(),
        DisableMouseCapture,
        LeaveAlternateScreen,
        Show
    )?;
    disable_raw_mode()?;

    let status = Command::new(&launch.cmd.program)
        .args(&launch.cmd.args)
        .arg(&launch.path)
        .status();

    enable_raw_mode()?;
    execute!(
        io::stdout(),
        EnterAlternateScreen,
        Clear(ClearType::All),
        EnableMouseCapture
    )?;
    // ratatui only draws what changed since its last frame, but the screen
    // is blank now. drawing one empty frame makes its idea of the screen
    // match, so the next real draw repaints everything. (Terminal::clear
    // would do it too, but it asks the terminal for the cursor position,
    // which stalls on terminals that don't answer.)
    terminal.draw(|_| {})?;
    status
}
