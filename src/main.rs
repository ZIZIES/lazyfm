mod action;
mod app;
mod apps;
mod entry;
mod fsops;
mod icons;
mod jobs;
mod keymap;
mod overlay;
mod ui;

use std::io;
use std::process::Command;
use std::time::Duration;

use crossterm::cursor::Show;
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};

use app::{App, Launch};

fn main() -> io::Result<()> {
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
    let result = run(&mut terminal);
    let _ = execute!(io::stdout(), DisableMouseCapture);
    ratatui::restore();
    result
}

fn run(terminal: &mut ratatui::DefaultTerminal) -> io::Result<()> {
    let mut app = App::new()?;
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
    Ok(())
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
