use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use ratatui::Frame;
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Clear, List, ListItem, ListState, Paragraph, Wrap};

use crate::app::{App, Focus};
use crate::entry::Entry;
use crate::icons::{self, Kind};
use crate::overlay::{Confirm, Menu, Overlay, Prompt};
use crate::preview::Preview;

const LEFT_W: u16 = 26;
const RIGHT_W: u16 = 38;
const LOG_H: u16 = 6;
const SHOW_LEFT_AT: u16 = 50;
const SHOW_RIGHT_AT: u16 = 92;

pub fn draw(frame: &mut Frame, app: &mut App) {
    let area = frame.area();
    // the key bar grows to fit every key, but never eats more than a third of the screen.
    let status = status_lines(app, area.width);
    let status_h = (status.len() as u16).clamp(1, (area.height / 3).max(1));
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Min(1),
        Constraint::Length(status_h),
    ])
    .split(area);

    draw_tabbar(frame, rows[0], app);

    let body = Layout::vertical([Constraint::Min(6), Constraint::Length(LOG_H)]).split(rows[1]);
    draw_top(frame, body[0], app);
    draw_log(frame, body[1], app);

    frame.render_widget(Paragraph::new(status), rows[2]);

    if let Some(overlay) = &app.overlay {
        draw_overlay(frame, area, overlay);
    }
}

fn draw_overlay(frame: &mut Frame, area: Rect, overlay: &Overlay) {
    match overlay {
        Overlay::Menu(menu) => draw_menu(frame, area, menu),
        Overlay::Prompt(prompt) => draw_prompt(frame, area, prompt),
        Overlay::Confirm(confirm) => draw_confirm(frame, area, confirm),
        // typing a filter: shown in the main panel's border, not as a popup.
        Overlay::Filter => {}
    }
}

fn draw_menu(frame: &mut Frame, area: Rect, menu: &Menu) {
    let label_w = menu
        .items
        .iter()
        .map(|i| i.label.chars().count())
        .max()
        .unwrap_or(0);
    let width = (label_w.max(menu.title.chars().count()) as u16 + 6).min(area.width);
    let height = (menu.items.len() as u16 + 2).min(area.height);
    let popup = centered(area, width, height);
    frame.render_widget(Clear, popup);

    let items: Vec<ListItem> = menu
        .items
        .iter()
        .map(|i| ListItem::new(Line::from(i.label.clone())))
        .collect();
    let mut state = ListState::default();
    state.select(Some(menu.cursor));

    let list = List::new(items)
        .block(dialog(&menu.title))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD))
        .highlight_symbol("> ");
    frame.render_stateful_widget(list, popup, &mut state);
}

fn draw_prompt(frame: &mut Frame, area: Rect, prompt: &Prompt) {
    let width = ((prompt.label.chars().count().max(prompt.input.len()) as u16) + 6)
        .max(30) // room for the "enter confirm   esc cancel" hint
        .min(area.width);
    let popup = centered(area, width, 5);
    frame.render_widget(Clear, popup);

    let mut spans = Vec::new();
    for (i, ch) in prompt.input.iter().enumerate() {
        let glyph = ch.to_string();
        if i == prompt.cursor {
            spans.push(Span::styled(
                glyph,
                Style::default().fg(Color::Black).bg(Color::White),
            ));
        } else {
            spans.push(Span::raw(glyph));
        }
    }
    if prompt.cursor >= prompt.input.len() {
        spans.push(Span::styled(
            " ",
            Style::default().fg(Color::Black).bg(Color::White),
        ));
    }

    let lines = vec![
        Line::from(Span::styled(
            prompt.label.clone(),
            Style::default().fg(Color::Gray),
        )),
        Line::from(spans),
        Line::from(Span::styled(
            "enter confirm   esc cancel",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).block(dialog(&prompt.title)), popup);
}

fn draw_confirm(frame: &mut Frame, area: Rect, confirm: &Confirm) {
    let width = ((confirm.message.chars().count() as u16) + 4)
        .max(36)
        .min(area.width);
    let popup = centered(area, width, 6);
    frame.render_widget(Clear, popup);

    let lines = vec![
        Line::from(""),
        Line::from(confirm.message.clone()),
        Line::from(""),
        Line::from(Span::styled(
            "[y] yes        [n] no",
            Style::default().fg(Color::DarkGray),
        )),
    ];
    frame.render_widget(Paragraph::new(lines).block(dialog(&confirm.title)), popup);
}

fn dialog(title: &str) -> Block<'static> {
    Block::bordered()
        .border_type(BorderType::Rounded)
        .title(title.to_string())
        .border_style(Style::default().fg(Color::Green))
}

fn draw_top(frame: &mut Frame, area: Rect, app: &mut App) {
    let show_left = area.width >= SHOW_LEFT_AT;
    let show_right = area.width >= SHOW_RIGHT_AT;

    // the preview gets a third of a wide screen, but never less than RIGHT_W.
    let right_w = RIGHT_W.max(area.width / 3);
    let constraints: Vec<Constraint> = match (show_left, show_right) {
        (true, true) => vec![
            Constraint::Length(LEFT_W),
            Constraint::Min(20),
            Constraint::Length(right_w),
        ],
        (true, false) => vec![Constraint::Length(LEFT_W), Constraint::Min(20)],
        (false, true) => vec![Constraint::Min(20), Constraint::Length(right_w)],
        (false, false) => vec![Constraint::Min(10)],
    };
    if show_right {
        app.update_preview();
    }

    let cols = Layout::horizontal(constraints).split(area);
    let mut idx = 0;

    if show_left {
        draw_left(frame, cols[idx], app);
        idx += 1;
    }
    draw_main(frame, cols[idx], app);
    idx += 1;
    if show_right {
        draw_right(frame, cols[idx], app);
    }
}

fn draw_tabbar(frame: &mut Frame, area: Rect, app: &App) {
    let mut spans: Vec<Span> = vec![Span::styled(
        " lazyfm ",
        Style::default()
            .fg(Color::Black)
            .bg(Color::Green)
            .add_modifier(Modifier::BOLD),
    )];
    spans.push(Span::raw(" "));
    for (i, tab) in app.tabs.iter().enumerate() {
        let label = format!(" {}:{} ", i + 1, shorten(&tab.cwd));
        if i == app.active {
            spans.push(Span::styled(
                label,
                Style::default()
                    .fg(Color::Black)
                    .bg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            spans.push(Span::styled(label, Style::default().fg(Color::Gray)));
        }
        spans.push(Span::raw(" "));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn draw_left(frame: &mut Frame, area: Rect, app: &App) {
    if app.left_shows_places() {
        draw_places(frame, area, app);
    } else {
        draw_file_info(frame, area, app);
    }
}

fn draw_places(frame: &mut Frame, area: Rect, app: &App) {
    let focused = app.focus == Focus::Left;
    let items: Vec<ListItem> = app
        .sidebar
        .iter()
        .map(|p| {
            let line = Line::from(vec![
                Span::styled(
                    icons::glyph(app.settings.icons, &synth_dir(&p.path)),
                    Style::default().fg(Color::Blue),
                ),
                Span::raw(" "),
                Span::raw(p.name.clone()),
            ]);
            ListItem::new(line)
        })
        .collect();

    let mut state = ListState::default();
    state.select(Some(app.sidebar_cursor));

    let list = List::new(items)
        .block(panel("places", focused))
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD))
        .highlight_symbol("> ");

    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_file_info(frame: &mut Frame, area: Rect, app: &App) {
    let focused = app.focus == Focus::Left;
    let (title, text) = match app.tab().selected() {
        Some(e) => {
            // name, then art, then details: keeps the sprite near the top so long
            // wrapped details can't push it off the bottom of the panel.
            let mut lines = vec![Line::from(Span::styled(
                e.name.clone(),
                Style::default().add_modifier(Modifier::BOLD),
            ))];
            lines.extend(sprite_lines(icons::art(e), area.width));
            lines.push(Line::from(""));
            lines.extend(info_text(e));
            (format!(" file: {} ", icons::label(e)), lines)
        }
        None => (" file ".to_string(), vec![Line::from("nothing selected.")]),
    };
    frame.render_widget(
        Paragraph::new(text)
            .block(panel(&title, focused))
            .wrap(Wrap { trim: false }),
        area,
    );
}

/// two sprite rows per terminal row: '▀' with fg = top pixel, bg = bottom pixel.
fn sprite_lines(sprite: &icons::Sprite, width: u16) -> Vec<Line<'static>> {
    let inner = width.saturating_sub(2) as usize;
    let pad = " ".repeat(inner.saturating_sub(icons::SPRITE_W) / 2);
    sprite
        .chunks(2)
        .map(|pair| {
            let mut spans = vec![Span::raw(pad.clone())];
            for (top, bottom) in pair[0].chars().zip(pair[1].chars()) {
                spans.push(half_block(pixel(top), pixel(bottom)));
            }
            Line::from(spans)
        })
        .collect()
}

fn half_block(top: Option<Color>, bottom: Option<Color>) -> Span<'static> {
    match (top, bottom) {
        (None, None) => Span::raw(" "),
        (Some(t), None) => Span::styled("▀", Style::default().fg(t)),
        (None, Some(b)) => Span::styled("▄", Style::default().fg(b)),
        (Some(t), Some(b)) => Span::styled("▀", Style::default().fg(t).bg(b)),
    }
}

fn pixel(c: char) -> Option<Color> {
    icons::pixel_rgb(c).map(|[r, g, b]| Color::Rgb(r, g, b))
}

fn draw_main(frame: &mut Frame, area: Rect, app: &App) {
    let tab = app.tab();
    let focused = app.focus == Focus::Main;
    let mark_style = Style::default()
        .fg(Color::Yellow)
        .add_modifier(Modifier::BOLD);

    let items: Vec<ListItem> = tab
        .entries
        .iter()
        .map(|e| {
            let icon = icons::glyph(app.settings.icons, e);
            let marked = tab.marked.contains(&e.path);
            let line = Line::from(vec![
                Span::styled(if marked { "+" } else { " " }, mark_style),
                Span::styled(format!("{icon} "), icon_style(e)),
                Span::styled(
                    e.name.clone(),
                    if marked { mark_style } else { name_style(e) },
                ),
            ]);
            ListItem::new(line)
        })
        .collect();

    let title = format!(" {} ", shorten(&tab.cwd));
    let mut block = panel(&title, focused);
    if let Some(bottom) = main_bottom_title(app) {
        block = block.title_bottom(bottom);
    }
    let mut state = ListState::default();
    state.select(Some(tab.cursor));

    let list = List::new(items)
        .block(block)
        .highlight_style(Style::default().add_modifier(Modifier::REVERSED | Modifier::BOLD))
        .highlight_symbol(">");

    frame.render_stateful_widget(list, area, &mut state);
}

/// The main panel's bottom border: the filter (with a cursor while you're
/// typing it) and how many entries are marked.
fn main_bottom_title(app: &App) -> Option<Line<'static>> {
    let tab = app.tab();
    let typing = matches!(app.overlay, Some(Overlay::Filter));
    let mut spans = Vec::new();
    if typing || !tab.filter.is_empty() {
        let style = Style::default().fg(Color::Yellow);
        spans.push(Span::styled(format!(" /{}", tab.filter), style));
        if typing {
            spans.push(Span::styled(" ", style.add_modifier(Modifier::REVERSED)));
        }
        let shown = tab.entries.iter().filter(|e| e.name != "..").count();
        spans.push(Span::styled(
            format!(" {shown} match{} ", if shown == 1 { "" } else { "es" }),
            Style::default().fg(Color::DarkGray),
        ));
    }
    if !tab.marked.is_empty() {
        spans.push(Span::styled(
            format!(" {} marked ", tab.marked.len()),
            Style::default()
                .fg(Color::Yellow)
                .add_modifier(Modifier::BOLD),
        ));
    }
    (!spans.is_empty()).then(|| Line::from(spans))
}

fn draw_right(frame: &mut Frame, area: Rect, app: &App) {
    let focused = false;
    let tab = app.tab();
    let (dirs, files) = tab.counts();
    let dim = Style::default().fg(Color::DarkGray);
    let bold = Style::default().add_modifier(Modifier::BOLD);

    let mut summary = format!(
        "{dirs} folder{} · {files} file{}",
        if dirs == 1 { "" } else { "s" },
        if files == 1 { "" } else { "s" }
    );
    if let Some((free, _total)) = fs_space(&tab.cwd) {
        summary.push_str(&format!(" · {} free", human_size(free)));
    }
    let mut lines = vec![
        Line::from(Span::styled(shorten(&tab.cwd), bold)),
        Line::from(Span::styled(summary, dim)),
    ];

    if let Some(sel) = tab.selected().filter(|e| e.name != "..") {
        lines.push(Line::from(""));
        let mut header = vec![Span::styled(sel.name.clone(), bold)];
        if !sel.is_dir {
            header.push(Span::styled(format!("  {}", human_size(sel.size)), dim));
        }
        lines.push(Line::from(header));
        lines.extend(preview_lines(app));
    }

    frame.render_widget(Paragraph::new(lines).block(panel("preview", focused)), area);
}

fn preview_lines(app: &App) -> Vec<Line<'static>> {
    let dim = Style::default().fg(Color::DarkGray);
    match app.preview() {
        None | Some(Preview::Nothing) => Vec::new(),
        Some(Preview::Empty) => vec![Line::from(Span::styled("(empty)", dim))],
        Some(Preview::Binary) => vec![Line::from(Span::styled("binary file, no preview.", dim))],
        Some(Preview::Error(err)) => vec![Line::from(Span::styled(
            format!("can't preview: {err}"),
            Style::default().fg(Color::Red),
        ))],
        Some(Preview::Text(text)) => text
            .iter()
            .map(|l| Line::from(Span::styled(l.clone(), Style::default().fg(Color::Gray))))
            .collect(),
        Some(Preview::Folder { entries, more }) => {
            let mut lines: Vec<Line> = entries
                .iter()
                .map(|e| {
                    Line::from(vec![
                        Span::styled(
                            format!("{} ", icons::glyph(app.settings.icons, e)),
                            icon_style(e),
                        ),
                        Span::styled(e.name.clone(), name_style(e)),
                    ])
                })
                .collect();
            if *more > 0 {
                lines.push(Line::from(Span::styled(format!("...and {more} more"), dim)));
            }
            lines
        }
    }
}

fn draw_log(frame: &mut Frame, area: Rect, app: &App) {
    let progress = app.job.as_ref().map(job_line);
    let capacity =
        (area.height.saturating_sub(2) as usize).saturating_sub(usize::from(progress.is_some()));
    let start = app.log.len().saturating_sub(capacity);
    let mut lines: Vec<Line> = app.log[start..]
        .iter()
        .map(|m| Line::from(Span::styled(m.clone(), Style::default().fg(Color::Gray))))
        .collect();
    if let Some(progress) = progress {
        lines.push(progress);
    }
    frame.render_widget(Paragraph::new(lines).block(panel("log", false)), area);
}

/// "copying 2/5  45%  1.2 G of 2.6 G" for the running job.
fn job_line(job: &crate::jobs::Job) -> Line<'static> {
    let mut text = format!("{} {}/{}", job.kind.doing(), job.item + 1, job.items);
    if let Some(pct) = job.bytes.saturating_mul(100).checked_div(job.total) {
        let pct = pct.min(100);
        text.push_str(&format!(
            "  {pct}%  {} of {}",
            human_size(job.bytes),
            human_size(job.total)
        ));
    }
    text.push_str("...");
    Line::from(Span::styled(
        text,
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    ))
}

fn info_text(e: &Entry) -> Vec<Line<'static>> {
    let mut lines = vec![kv("kind", e.kind().to_string())];
    if e.is_symlink
        && let Ok(target) = std::fs::read_link(&e.path)
    {
        lines.push(kv("target", target.display().to_string()));
    }
    if !e.is_dir {
        lines.push(kv(
            "size",
            format!("{} ({} bytes)", human_size(e.size), e.size),
        ));
    }
    lines.push(kv(
        "perm",
        format!("{}{}", file_type_char(e), perm_string(e.mode)),
    ));
    lines.push(kv("owner", format!("uid {} gid {}", e.uid, e.gid)));
    if let Some(t) = e.mtime {
        lines.push(kv("mtime", format_time(t)));
    }
    lines.push(kv("path", e.path.display().to_string()));
    lines
}

fn kv(key: &str, value: String) -> Line<'static> {
    Line::from(vec![
        Span::styled(format!("{:<7}", key), Style::default().fg(Color::DarkGray)),
        Span::raw(value),
    ])
}

type Hint = (&'static str, &'static str);

const MAIN_KEYS: &[Hint] = &[
    ("j/k", "move"),
    ("g/G", "top/bottom"),
    ("^d/^u", "page"),
    ("enter/l", "open"),
    ("h/bksp", "parent"),
    ("m", "menu"),
    ("e", "edit"),
    ("/", "filter"),
    ("space", "mark"),
    ("esc", "unfilter/unmark"),
    ("tab/S-tab", "pane"),
    (".", "hidden"),
    ("r", "refresh"),
    ("n/^t", "new tab"),
    ("w", "close tab"),
    ("[/]", "prev/next tab"),
    ("i", "icons"),
    ("q", "quit"),
];

const MENU_KEYS: &[Hint] = &[("j/k", "move"), ("enter/l", "select"), ("esc/h", "back")];

const PROMPT_KEYS: &[Hint] = &[
    ("enter", "confirm"),
    ("esc", "cancel"),
    ("←/→", "cursor"),
    ("home/end", "jump"),
    ("bksp/del", "erase"),
];

const CONFIRM_KEYS: &[Hint] = &[("y", "yes"), ("n/esc/enter", "no")];

const FILTER_KEYS: &[Hint] = &[
    ("type", "filter"),
    ("↑/↓", "move"),
    ("enter", "done"),
    ("esc", "clear"),
    ("^u", "erase"),
];

/// the keys that do something right now: whatever owns the keyboard decides.
fn key_hints(app: &App) -> &'static [Hint] {
    match &app.overlay {
        Some(Overlay::Menu(_)) => MENU_KEYS,
        Some(Overlay::Prompt(_)) => PROMPT_KEYS,
        Some(Overlay::Confirm(_)) => CONFIRM_KEYS,
        Some(Overlay::Filter) => FILTER_KEYS,
        None => MAIN_KEYS,
    }
}

/// the bottom bar: every key hint, wrapped to `width`, with the tab/settings
/// readout right-aligned on the last line (or its own line if it won't fit).
fn status_lines(app: &App, width: u16) -> Vec<Line<'static>> {
    let width = width as usize;
    let mut lines = wrap_hints(key_hints(app), width);

    let info = format!(
        "tab {}/{}  hidden:{}  icons:{} ",
        app.active + 1,
        app.tabs.len(),
        if app.settings.show_hidden {
            "on"
        } else {
            "off"
        },
        app.settings.icons.label(),
    );
    let info_w = info.chars().count();
    let info = Span::styled(info, Style::default().fg(Color::DarkGray));
    let last_w = lines.last().map(Line::width).unwrap_or(0);
    match lines.last_mut() {
        Some(last) if last_w + 2 + info_w <= width => {
            last.spans
                .push(Span::raw(" ".repeat(width - last_w - info_w)));
            last.spans.push(info);
        }
        _ => lines.push(Line::from(vec![
            Span::raw(" ".repeat(width.saturating_sub(info_w))),
            info,
        ])),
    }
    lines
}

/// greedy word-wrap, but the "words" are whole hints so a key never gets
/// split from its description.
fn wrap_hints(hints: &[Hint], width: usize) -> Vec<Line<'static>> {
    let key_style = Style::default()
        .fg(Color::Green)
        .add_modifier(Modifier::BOLD);
    let desc_style = Style::default().fg(Color::Gray);

    let mut lines = Vec::new();
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for &(key, desc) in hints {
        let key = Span::styled(key, key_style);
        let desc = Span::styled(format!(" {desc}"), desc_style);
        let w = key.width() + desc.width();
        if !spans.is_empty() && used + 2 + w > width {
            lines.push(Line::from(std::mem::take(&mut spans)));
            used = 0;
        }
        // one space of margin at the start of a line, two between hints.
        let gap = if spans.is_empty() { 1 } else { 2 };
        spans.push(Span::raw(" ".repeat(gap)));
        spans.push(key);
        spans.push(desc);
        used += gap + w;
    }
    if !spans.is_empty() {
        lines.push(Line::from(spans));
    }
    lines
}

fn centered(area: Rect, w: u16, h: u16) -> Rect {
    let [popup] = Layout::horizontal([Constraint::Length(w.min(area.width))])
        .flex(Flex::Center)
        .areas(area);
    let [popup] = Layout::vertical([Constraint::Length(h.min(area.height))])
        .flex(Flex::Center)
        .areas(popup);
    popup
}

fn panel(title: &str, focused: bool) -> Block<'_> {
    let style = if focused {
        Style::default().fg(Color::Green)
    } else {
        Style::default().fg(Color::DarkGray)
    };
    Block::bordered()
        .border_type(BorderType::Rounded)
        .title(format!(" {} ", title))
        .border_style(style)
}

fn name_style(e: &Entry) -> Style {
    if e.is_symlink {
        Style::default().fg(Color::Cyan)
    } else if e.is_dir {
        Style::default().fg(Color::Blue)
    } else if e.is_exec {
        Style::default().fg(Color::Green)
    } else {
        Style::default()
    }
}

fn icon_style(e: &Entry) -> Style {
    let color = match icons::kind(e) {
        Kind::Dir => Color::Blue,
        Kind::Symlink => Color::Cyan,
        Kind::Exec | Kind::Git => Color::Green,
        Kind::C
        | Kind::H
        | Kind::Cpp
        | Kind::CSharp
        | Kind::Rust
        | Kind::Go
        | Kind::Zig
        | Kind::Asm
        | Kind::Wasm => Color::LightYellow,
        Kind::Python
        | Kind::Java
        | Kind::Kotlin
        | Kind::Scala
        | Kind::Ruby
        | Kind::Php
        | Kind::Lua
        | Kind::Swift => Color::LightRed,
        Kind::Js | Kind::Ts | Kind::React | Kind::Html | Kind::Css | Kind::Xml | Kind::Docker => {
            Color::LightCyan
        }
        Kind::Image | Kind::Video | Kind::Model => Color::Magenta,
        Kind::Audio => Color::LightGreen,
        Kind::Archive | Kind::Package | Kind::Iso | Kind::Torrent => Color::Yellow,
        Kind::Object | Kind::Library | Kind::Dll | Kind::Binary => Color::LightRed,
        Kind::Sql | Kind::Database => Color::Cyan,
        Kind::Lock | Kind::Certificate | Kind::License => Color::LightRed,
        Kind::Spreadsheet
        | Kind::Document
        | Kind::Presentation
        | Kind::Ebook
        | Kind::Pdf
        | Kind::Markdown => Color::LightBlue,
        Kind::Font => Color::LightMagenta,
        _ => Color::Gray,
    };
    Style::default().fg(color)
}

/// "/home/zion/code" -> "~/code". Compares whole path components, so
/// "/home/zion2" stays as it is.
fn shorten(path: &Path) -> String {
    let home = std::env::var_os("HOME").map(std::path::PathBuf::from);
    if let Some(home) = home.filter(|h| h.is_absolute() && h != Path::new("/"))
        && let Ok(rest) = path.strip_prefix(&home)
    {
        return if rest.as_os_str().is_empty() {
            "~".to_string()
        } else {
            format!("~/{}", rest.display())
        };
    }
    path.display().to_string()
}

fn synth_dir(path: &Path) -> Entry {
    Entry {
        name: path.display().to_string(),
        path: path.to_path_buf(),
        is_dir: true,
        is_symlink: false,
        is_exec: false,
        size: 0,
        mode: 0,
        uid: 0,
        gid: 0,
        mtime: None,
        looks_binary: false,
    }
}

fn file_type_char(e: &Entry) -> &'static str {
    if e.is_symlink {
        "l"
    } else if e.is_dir {
        "d"
    } else {
        "-"
    }
}

fn perm_string(mode: u32) -> String {
    let bits = [
        (0o400, 'r'),
        (0o200, 'w'),
        (0o100, 'x'),
        (0o040, 'r'),
        (0o020, 'w'),
        (0o010, 'x'),
        (0o004, 'r'),
        (0o002, 'w'),
        (0o001, 'x'),
    ];
    bits.iter()
        .map(|(bit, ch)| if mode & bit != 0 { *ch } else { '-' })
        .collect()
}

fn human_size(n: u64) -> String {
    const UNITS: [&str; 6] = ["B", "K", "M", "G", "T", "P"];
    let mut size = n as f64;
    let mut unit = 0;
    while size >= 1024.0 && unit < UNITS.len() - 1 {
        size /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{} B", n)
    } else {
        format!("{:.1} {}", size, UNITS[unit])
    }
}

fn fs_space(path: &Path) -> Option<(u64, u64)> {
    let c = CString::new(path.as_os_str().as_bytes()).ok()?;
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(c.as_ptr(), &mut st) };
    if rc != 0 {
        return None;
    }
    let bsize = st.f_frsize as u64;
    Some((st.f_bavail as u64 * bsize, st.f_blocks as u64 * bsize))
}

/// Local time, like `ls -l` shows it. Falls back to utc if the c library
/// can't work out the local time.
fn format_time(t: SystemTime) -> String {
    let secs = t
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let tt = secs as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    // localtime_r: the thread-safe localtime. fills `tm` from `tt` using the
    // system timezone (or $TZ).
    if !unsafe { libc::localtime_r(&raw const tt, &raw mut tm) }.is_null() {
        return format!(
            "{:04}-{:02}-{:02} {:02}:{:02}",
            tm.tm_year + 1900,
            tm.tm_mon + 1,
            tm.tm_mday,
            tm.tm_hour,
            tm.tm_min
        );
    }
    format_utc(secs)
}

fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86400);
    let rem = secs.rem_euclid(86400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02} utc",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60
    )
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = (z - era * 146097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(line: &Line) -> String {
        line.spans.iter().map(|s| s.content.as_ref()).collect()
    }

    #[test]
    fn shorten_only_strips_whole_components() {
        let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) else {
            return;
        };
        if home == Path::new("/") {
            return;
        }
        assert_eq!(shorten(&home), "~");
        assert_eq!(shorten(&home.join("code")), "~/code");
        let sibling = format!("{}2", home.display());
        assert_eq!(shorten(Path::new(&sibling)), sibling);
    }

    #[test]
    fn utc_fallback_formats_dates() {
        assert_eq!(format_utc(0), "1970-01-01 00:00 utc");
        assert_eq!(format_utc(1_764_806_400), "2025-12-04 00:00 utc");
    }

    #[test]
    fn hints_wrap_without_splitting_or_dropping_keys() {
        for width in [30, 50, 80, 120] {
            let lines = wrap_hints(MAIN_KEYS, width);
            assert!(
                lines.iter().all(|l| l.width() <= width),
                "overflow at {width}"
            );
            let joined: String = lines.iter().map(text).collect::<Vec<_>>().join("\n");
            for (key, desc) in MAIN_KEYS {
                assert!(
                    joined.contains(&format!("{key} {desc}")),
                    "{key} lost at {width}"
                );
            }
        }
        assert_eq!(wrap_hints(MAIN_KEYS, 1000).len(), 1);
    }
}
