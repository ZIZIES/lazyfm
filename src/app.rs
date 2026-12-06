use std::collections::BTreeSet;
use std::env;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseEvent, MouseEventKind};

use crate::action::Action;
use crate::apps::{self, Cmd};
use crate::entry::{self, Entry};
use crate::fsops;
use crate::icons::IconTheme;
use crate::jobs::{Finished, Item, Job, JobKind};
use crate::overlay::{
    Confirm, ConfirmKind, Menu, MenuAction, MenuItem, Overlay, Prompt, PromptKind,
};
use crate::preview::{self, Preview};

/// Which panel the keys go to. The preview on the right has nothing to
/// select, so it's not part of the cycle.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Left,
    Main,
}

impl Focus {
    fn other(self) -> Self {
        match self {
            Focus::Left => Focus::Main,
            Focus::Main => Focus::Left,
        }
    }
}

pub struct Tab {
    pub cwd: PathBuf,
    /// everything in the folder.
    all: Vec<Entry>,
    /// what's on screen: `all` minus whatever the filter hides.
    pub entries: Vec<Entry>,
    pub cursor: usize,
    /// case-insensitive substring filter (`/`). empty = show everything.
    pub filter: String,
    /// entries marked with space. per folder: cleared when you leave it.
    pub marked: BTreeSet<PathBuf>,
}

impl Tab {
    /// A tab showing `cwd`. If it can't be read the tab starts empty and the
    /// error comes back so the caller can say why.
    fn load(cwd: PathBuf, show_hidden: bool) -> (Tab, Option<io::Error>) {
        let mut tab = Tab {
            cwd,
            all: Vec::new(),
            entries: Vec::new(),
            cursor: 0,
            filter: String::new(),
            marked: BTreeSet::new(),
        };
        let err = tab.reload(show_hidden).err();
        (tab, err)
    }

    /// Re-read the folder. The cursor stays on the same file if it's still
    /// there; otherwise it stays at the same position (so after a delete it
    /// lands on the next entry). On error nothing changes.
    fn reload(&mut self, show_hidden: bool) -> io::Result<()> {
        let all = entry::read_dir(&self.cwd, show_hidden)?;
        self.marked.retain(|p| all.iter().any(|e| &e.path == p));
        self.all = all;
        self.apply_filter();
        Ok(())
    }

    /// Show a different folder: new listing, no filter, no marks.
    fn switch_to(&mut self, cwd: PathBuf, all: Vec<Entry>) {
        self.cwd = cwd;
        self.all = all;
        self.filter.clear();
        self.marked.clear();
        self.cursor = 0;
        self.apply_filter();
    }

    /// Rebuild `entries` from `all` and the filter, keeping the cursor on the
    /// same file when it's still visible.
    fn apply_filter(&mut self) {
        let keep = self.selected().map(|e| e.path.clone());
        let needle = self.filter.to_lowercase();
        self.entries = self
            .all
            .iter()
            .filter(|e| {
                needle.is_empty() || e.name == ".." || e.name.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        match keep.and_then(|p| self.entries.iter().position(|e| e.path == p)) {
            Some(i) => self.cursor = i,
            None => self.cursor = self.cursor.min(self.entries.len().saturating_sub(1)),
        }
    }

    /// While typing a filter: jump to the first match (skipping `..`).
    fn filter_changed(&mut self) {
        self.apply_filter();
        self.cursor = self
            .entries
            .iter()
            .position(|e| e.name != "..")
            .unwrap_or(0);
    }

    /// What an action applies to: the marked entries if there are any (in
    /// listing order), otherwise the entry under the cursor. Never `..`.
    pub fn targets(&self) -> Vec<Entry> {
        if self.marked.is_empty() {
            self.selected()
                .filter(|e| e.name != "..")
                .cloned()
                .into_iter()
                .collect()
        } else {
            self.all
                .iter()
                .filter(|e| self.marked.contains(&e.path))
                .cloned()
                .collect()
        }
    }

    pub fn selected(&self) -> Option<&Entry> {
        self.entries.get(self.cursor)
    }

    /// (folders, files) on screen, not counting `..`.
    pub fn counts(&self) -> (usize, usize) {
        let shown = self.entries.iter().filter(|e| e.name != "..");
        let (dirs, files): (Vec<&Entry>, Vec<&Entry>) = shown.partition(|e| e.is_dir);
        (dirs.len(), files.len())
    }
}

pub struct Place {
    pub name: String,
    pub path: PathBuf,
}

pub struct Settings {
    pub show_hidden: bool,
    pub icons: IconTheme,
}

#[derive(Clone)]
pub struct Clipboard {
    pub paths: Vec<PathBuf>,
    pub cut: bool,
}

/// A terminal program waiting to run. `App` doesn't own the terminal, so it
/// leaves this for the main loop, which steps aside, runs it, and comes back.
pub struct Launch {
    pub cmd: Cmd,
    pub path: PathBuf,
}

pub struct App {
    pub tabs: Vec<Tab>,
    pub active: usize,
    pub focus: Focus,
    pub sidebar: Vec<Place>,
    pub sidebar_cursor: usize,
    pub settings: Settings,
    pub should_quit: bool,
    pub overlay: Option<Overlay>,
    pub clipboard: Option<Clipboard>,
    pub log: Vec<String>,
    pub pending: Option<Launch>,
    /// the copy/move/trash/delete running in the background, if any.
    pub job: Option<Job>,
    /// the right panel's preview, and what it was made from.
    preview: Option<(preview::Key, Preview)>,
}

impl App {
    /// Start in the current folder.
    #[cfg(test)]
    pub fn new() -> io::Result<App> {
        Ok(App::open(None))
    }

    /// Start in `start` (a folder, or a file whose folder opens with the file
    /// selected), or the current folder when there's none.
    pub fn open(start: Option<PathBuf>) -> App {
        let home = env::var("HOME").unwrap_or_else(|_| "/".to_string());
        let (start, select) = match start {
            Some(path) if !path.is_dir() => match path.parent() {
                Some(parent) => (parent.to_path_buf(), Some(path)),
                None => (path, None),
            },
            Some(path) => (path, None),
            None => (
                env::current_dir().unwrap_or_else(|_| PathBuf::from(&home)),
                None,
            ),
        };
        let settings = Settings {
            show_hidden: false,
            icons: crate::icons::saved_theme(),
        };
        let sidebar = build_sidebar(&home);
        let (tab, err) = Tab::load(start, settings.show_hidden);
        let mut app = App {
            tabs: vec![tab],
            active: 0,
            focus: Focus::Main,
            sidebar,
            sidebar_cursor: 0,
            settings,
            should_quit: false,
            overlay: None,
            clipboard: None,
            log: Vec::new(),
            pending: None,
            job: None,
            preview: None,
        };
        app.set_status("welcome to lazyfm. the keys are down at the bottom.".to_string());
        if let Some(err) = err {
            let msg = format!("can't read {}: {err}", app.tab().cwd.display());
            app.set_status(msg);
        }
        if let Some(path) = select {
            app.select_path(&path);
        }
        app
    }

    pub fn tab(&self) -> &Tab {
        &self.tabs[self.active]
    }

    pub fn tab_mut(&mut self) -> &mut Tab {
        &mut self.tabs[self.active]
    }

    /// Make sure the preview matches the selection. Only touches the disk
    /// when the selection (or its mtime/size) changed.
    pub fn update_preview(&mut self) {
        let hidden = self.settings.show_hidden;
        let Some(entry) = self.tab().selected() else {
            self.preview = None;
            return;
        };
        let key = preview::Key::of(entry, hidden);
        if self.preview.as_ref().is_some_and(|(k, _)| *k == key) {
            return;
        }
        let loaded = preview::load(entry, hidden);
        self.preview = Some((key, loaded));
    }

    pub fn preview(&self) -> Option<&Preview> {
        self.preview.as_ref().map(|(_, p)| p)
    }

    pub fn left_shows_places(&self) -> bool {
        match self.tab().selected() {
            Some(e) => e.is_dir && !e.is_symlink,
            None => true,
        }
    }

    /// Add a line to the log panel (the last 200 are kept).
    pub fn set_status(&mut self, msg: String) {
        self.log.push(msg);
        if self.log.len() > 200 {
            self.log.drain(0..self.log.len() - 200);
        }
    }

    pub fn handle(&mut self, action: Action) {
        let action = match (self.focus, action) {
            (Focus::Left, Action::Down) if self.left_shows_places() => Action::SidebarDown,
            (Focus::Left, Action::Up) if self.left_shows_places() => Action::SidebarUp,
            (Focus::Left, Action::Enter) if self.left_shows_places() => Action::SidebarSelect,
            _ => action,
        };
        match action {
            Action::Quit => self.quit(),
            Action::Down => self.move_cursor(1),
            Action::Up => self.move_cursor(-1),
            Action::PageDown => self.move_cursor(20),
            Action::PageUp => self.move_cursor(-20),
            Action::Top => self.tab_mut().cursor = 0,
            Action::Bottom => {
                let last = self.tab().entries.len().saturating_sub(1);
                self.tab_mut().cursor = last;
            }
            Action::Enter => self.enter(),
            Action::Menu => self.open_menu(),
            Action::Edit => self.edit_selected(),
            Action::Filter => {
                self.focus = Focus::Main;
                self.overlay = Some(Overlay::Filter);
            }
            Action::Mark => self.toggle_mark(),
            Action::Escape => self.escape(),
            Action::Parent => self.go_parent(),
            Action::ToggleHidden => {
                self.settings.show_hidden = !self.settings.show_hidden;
                let hidden = self.settings.show_hidden;
                self.refresh_all();
                let msg = if hidden {
                    "hidden files: revealed. the skeletons are out."
                } else {
                    "hidden files: hidden again. tidy."
                };
                self.set_status(msg.to_string());
            }
            Action::Refresh => {
                self.refresh_all();
                self.set_status("refreshed. fresh off the disk.".to_string());
            }
            Action::FocusNext | Action::FocusPrev => self.focus = self.focus.other(),
            Action::SidebarDown => {
                if !self.sidebar.is_empty() {
                    self.sidebar_cursor = (self.sidebar_cursor + 1).min(self.sidebar.len() - 1);
                }
            }
            Action::SidebarUp => self.sidebar_cursor = self.sidebar_cursor.saturating_sub(1),
            Action::SidebarSelect => self.goto_place(),
            Action::NewTab => {
                let cwd = self.tab().cwd.clone();
                let hidden = self.settings.show_hidden;
                self.tabs.push(Tab::load(cwd, hidden).0);
                self.active = self.tabs.len() - 1;
                let msg = format!(
                    "tab {} opened. tabs in a terminal, very meta.",
                    self.active + 1
                );
                self.set_status(msg);
            }
            Action::CloseTab => {
                if self.tabs.len() > 1 {
                    self.tabs.remove(self.active);
                    if self.active >= self.tabs.len() {
                        self.active = self.tabs.len() - 1;
                    }
                    self.set_status("tab closed. no hard feelings.".to_string());
                } else {
                    self.set_status("last tab. can't close the only child.".to_string());
                }
            }
            Action::NextTab => {
                if !self.tabs.is_empty() {
                    self.active = (self.active + 1) % self.tabs.len();
                    self.refresh_tab(self.active);
                }
            }
            Action::PrevTab => {
                if !self.tabs.is_empty() {
                    self.active = (self.active + self.tabs.len() - 1) % self.tabs.len();
                    self.refresh_tab(self.active);
                }
            }
            Action::CycleIconTheme => {
                self.settings.icons = self.settings.icons.next();
                let msg = match crate::icons::save_theme(self.settings.icons) {
                    Ok(()) => format!("icon theme: {}", self.settings.icons.label()),
                    Err(err) => format!(
                        "icon theme: {} (couldn't remember it: {err})",
                        self.settings.icons.label()
                    ),
                };
                self.set_status(msg);
            }
        }
    }

    /// Single entry point for key presses. Overlays are modal, so they get
    /// first crack before the normal keymap runs.
    pub fn handle_key(&mut self, key: KeyEvent) {
        if self.overlay.is_some() {
            self.handle_overlay_key(key);
            return;
        }
        if let Some(action) = crate::keymap::map(key) {
            self.handle(action);
        }
    }

    pub fn handle_mouse(&mut self, mouse: MouseEvent) {
        if self
            .overlay
            .as_ref()
            .is_some_and(|o| !matches!(o, Overlay::Filter))
        {
            return;
        }
        match mouse.kind {
            MouseEventKind::ScrollDown => self.move_cursor(3),
            MouseEventKind::ScrollUp => self.move_cursor(-3),
            _ => {}
        }
    }

    fn move_cursor(&mut self, delta: i32) {
        let len = self.tab().entries.len();
        if len == 0 {
            return;
        }
        let cur = self.tab().cursor as i32;
        self.tab_mut().cursor = (cur + delta).clamp(0, len as i32 - 1) as usize;
    }

    fn enter(&mut self) {
        match self.tab().selected() {
            Some(e) if e.is_dir => {
                let target = e.path.clone();
                self.chdir(target);
            }
            Some(_) => self.open_menu(),
            None => {}
        }
    }

    // ---- overlays --------------------------------------------------------

    fn handle_overlay_key(&mut self, key: KeyEvent) {
        match self.overlay {
            Some(Overlay::Menu(_)) => self.handle_menu_key(key),
            Some(Overlay::Prompt(_)) => self.handle_prompt_key(key),
            Some(Overlay::Confirm(_)) => self.handle_confirm_key(key),
            Some(Overlay::Filter) => self.handle_filter_key(key),
            None => {}
        }
    }

    fn handle_menu_key(&mut self, key: KeyEvent) {
        enum Nav {
            None,
            Pop,
            Choose(MenuAction),
        }
        let mut nav = Nav::None;
        if let Some(Overlay::Menu(menu)) = self.overlay.as_mut() {
            match key.code {
                KeyCode::Esc | KeyCode::Left | KeyCode::Backspace | KeyCode::Char('h') => {
                    nav = Nav::Pop;
                }
                KeyCode::Char('j') | KeyCode::Down => {
                    if menu.cursor + 1 < menu.items.len() {
                        menu.cursor += 1;
                    }
                }
                KeyCode::Char('k') | KeyCode::Up => {
                    menu.cursor = menu.cursor.saturating_sub(1);
                }
                KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                    if let Some(item) = menu.items.get(menu.cursor) {
                        nav = Nav::Choose(item.action.clone());
                    }
                }
                _ => {}
            }
        }
        match nav {
            Nav::None => {}
            Nav::Pop => self.pop_menu(),
            Nav::Choose(action) => self.do_menu_action(action),
        }
    }

    fn pop_menu(&mut self) {
        let parent = match self.overlay.as_mut() {
            Some(Overlay::Menu(menu)) => menu.parent.take(),
            _ => None,
        };
        match parent {
            Some(parent) => self.overlay = Some(Overlay::Menu(*parent)),
            None => self.overlay = None,
        }
    }

    fn do_menu_action(&mut self, action: MenuAction) {
        match action {
            MenuAction::Open => {
                self.overlay = None;
                self.open_selected();
            }
            MenuAction::Edit => {
                self.overlay = None;
                self.edit_selected();
            }
            MenuAction::OpenWith => self.open_with_menu(),
            MenuAction::OpenWithApp(program) => {
                self.overlay = None;
                self.open_with_program(&program);
            }
            MenuAction::OpenWithCustom => {
                self.overlay = None;
                self.start_prompt(PromptKind::OpenWith);
            }
            MenuAction::Rename => {
                self.overlay = None;
                self.start_prompt(PromptKind::Rename);
            }
            MenuAction::Trash => {
                self.overlay = None;
                self.trash_targets();
            }
            MenuAction::DeleteForever => {
                self.overlay = None;
                self.confirm_delete_forever();
            }
            MenuAction::Unmark => {
                self.overlay = None;
                self.tab_mut().marked.clear();
            }
            MenuAction::Copy => {
                self.overlay = None;
                self.set_clipboard(false);
            }
            MenuAction::Cut => {
                self.overlay = None;
                self.set_clipboard(true);
            }
            MenuAction::More => self.open_more_menu(),
            MenuAction::Paste => {
                self.overlay = None;
                self.paste();
            }
            MenuAction::New => self.open_new_menu(),
            MenuAction::NewFile => {
                self.overlay = None;
                self.start_prompt(PromptKind::NewFile);
            }
            MenuAction::NewFolder => {
                self.overlay = None;
                self.start_prompt(PromptKind::NewFolder);
            }
        }
    }

    fn open_menu(&mut self) {
        let marked = self.tab().marked.len();
        if marked > 0 {
            self.open_marked_menu(marked);
            return;
        }
        let selected = self
            .tab()
            .selected()
            .filter(|e| e.name != "..")
            .map(|e| (e.name.clone(), e.is_dir));
        let Some((name, is_dir)) = selected else {
            self.open_dir_menu();
            return;
        };
        let mut items = vec![MenuItem::new("open", MenuAction::Open)];
        if !is_dir {
            items.push(MenuItem::new(edit_label(), MenuAction::Edit));
        }
        items.extend([
            MenuItem::new("open with...", MenuAction::OpenWith),
            MenuItem::new("rename", MenuAction::Rename),
            MenuItem::new("move to trash", MenuAction::Trash),
            MenuItem::new("copy", MenuAction::Copy),
            MenuItem::new("cut", MenuAction::Cut),
            MenuItem::new("new...", MenuAction::New),
            MenuItem::new("more...", MenuAction::More),
        ]);
        self.overlay = Some(Overlay::Menu(Menu {
            title: format!(" {name} "),
            items,
            cursor: 0,
            parent: None,
        }));
    }

    /// The menu when entries are marked: everything here acts on all of them.
    fn open_marked_menu(&mut self, count: usize) {
        let items = vec![
            MenuItem::new("copy", MenuAction::Copy),
            MenuItem::new("cut", MenuAction::Cut),
            MenuItem::new("move to trash", MenuAction::Trash),
            MenuItem::new("delete forever...", MenuAction::DeleteForever),
            MenuItem::new("unmark all", MenuAction::Unmark),
        ];
        self.overlay = Some(Overlay::Menu(Menu {
            title: format!(" {count} marked "),
            items,
            cursor: 0,
            parent: None,
        }));
    }

    fn open_with_menu(&mut self) {
        let mut items: Vec<MenuItem> = apps::detect()
            .into_iter()
            .map(|(program, label)| {
                MenuItem::new(
                    format!("{label} ({program})"),
                    MenuAction::OpenWithApp(program.to_string()),
                )
            })
            .collect();
        items.push(MenuItem::new(
            "custom command...",
            MenuAction::OpenWithCustom,
        ));
        self.push_submenu(" open with ".to_string(), items);
    }

    /// The menu for the folder itself, shown on ".." (which is all an empty
    /// folder has): no entry to act on, but you can still make things or paste.
    fn open_dir_menu(&mut self) {
        let name = self
            .tab()
            .cwd
            .file_name()
            .map(|n| format!("{}/", n.to_string_lossy()))
            .unwrap_or_else(|| "/".to_string());
        let items = vec![
            MenuItem::new("new file...", MenuAction::NewFile),
            MenuItem::new("new folder...", MenuAction::NewFolder),
            MenuItem::new(self.paste_label(), MenuAction::Paste),
        ];
        self.overlay = Some(Overlay::Menu(Menu {
            title: format!(" {name} "),
            items,
            cursor: 0,
            parent: None,
        }));
    }

    fn open_new_menu(&mut self) {
        let items = vec![
            MenuItem::new("file...", MenuAction::NewFile),
            MenuItem::new("folder...", MenuAction::NewFolder),
        ];
        self.push_submenu(" new ".to_string(), items);
    }

    fn open_more_menu(&mut self) {
        let items = vec![
            MenuItem::new(self.paste_label(), MenuAction::Paste),
            MenuItem::new("delete forever...", MenuAction::DeleteForever),
        ];
        self.push_submenu(" more ".to_string(), items);
    }

    fn paste_label(&self) -> String {
        match &self.clipboard {
            Some(clip) => {
                let verb = if clip.cut { "move" } else { "copy" };
                match clip.paths.len() {
                    1 => format!("paste ({verb} here)"),
                    n => format!("paste ({verb} {n} here)"),
                }
            }
            None => "paste".to_string(),
        }
    }

    fn push_submenu(&mut self, title: String, items: Vec<MenuItem>) {
        let parent = match self.overlay.take() {
            Some(Overlay::Menu(menu)) => Some(Box::new(menu)),
            other => {
                self.overlay = other;
                None
            }
        };
        self.overlay = Some(Overlay::Menu(Menu {
            title,
            items,
            cursor: 0,
            parent,
        }));
    }

    fn start_prompt(&mut self, kind: PromptKind) {
        // rename/open-with act on the selection; the "new" prompts only need the cwd.
        let selected = self.tab().selected().map(|e| e.name.clone());
        let (title, label, input) = match (kind, selected) {
            (PromptKind::Rename, Some(name)) => (
                " rename ".to_string(),
                format!("rename \"{name}\" to:"),
                name.chars().collect::<Vec<char>>(),
            ),
            (PromptKind::OpenWith, Some(name)) => (
                " open with ".to_string(),
                format!("command to open \"{name}\" with:"),
                Vec::new(),
            ),
            (PromptKind::Rename | PromptKind::OpenWith, None) => return,
            (PromptKind::NewFile, _) => (
                " new file ".to_string(),
                "file name:".to_string(),
                Vec::new(),
            ),
            (PromptKind::NewFolder, _) => (
                " new folder ".to_string(),
                "folder name:".to_string(),
                Vec::new(),
            ),
        };
        let cursor = input.len();
        self.overlay = Some(Overlay::Prompt(Prompt {
            kind,
            title,
            label,
            input,
            cursor,
        }));
    }

    fn handle_prompt_key(&mut self, key: KeyEvent) {
        enum Act {
            None,
            Cancel,
            Submit,
        }
        let mut act = Act::None;
        if let Some(Overlay::Prompt(prompt)) = self.overlay.as_mut() {
            match key.code {
                KeyCode::Esc => act = Act::Cancel,
                KeyCode::Enter => act = Act::Submit,
                KeyCode::Backspace => {
                    if prompt.cursor > 0 {
                        prompt.cursor -= 1;
                        prompt.input.remove(prompt.cursor);
                    }
                }
                KeyCode::Delete => {
                    if prompt.cursor < prompt.input.len() {
                        prompt.input.remove(prompt.cursor);
                    }
                }
                KeyCode::Left => prompt.cursor = prompt.cursor.saturating_sub(1),
                KeyCode::Right => prompt.cursor = (prompt.cursor + 1).min(prompt.input.len()),
                KeyCode::Home => prompt.cursor = 0,
                KeyCode::End => prompt.cursor = prompt.input.len(),
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    prompt.input.insert(prompt.cursor, c);
                    prompt.cursor += 1;
                }
                _ => {}
            }
        }
        match act {
            Act::None => {}
            Act::Cancel => self.overlay = None,
            Act::Submit => self.submit_prompt(),
        }
    }

    fn submit_prompt(&mut self) {
        let Some(Overlay::Prompt(prompt)) = self.overlay.take() else {
            return;
        };
        let text: String = prompt.input.iter().collect();
        let text = text.trim().to_string();
        if text.is_empty() {
            self.set_status("empty input. nothing to do.".to_string());
            return;
        }
        match prompt.kind {
            PromptKind::Rename => self.do_rename(text),
            PromptKind::OpenWith => self.open_with_command(&text),
            PromptKind::NewFile => self.do_new(text, false),
            PromptKind::NewFolder => self.do_new(text, true),
        }
    }

    fn confirm_delete_forever(&mut self) {
        let targets = self.tab().targets();
        let message = match targets.as_slice() {
            [] => return,
            [one] => {
                let what = if one.is_dir && !one.is_symlink {
                    "folder"
                } else {
                    "file"
                };
                format!("delete {what} \"{}\" forever? cannot be undone.", one.name)
            }
            many => format!("delete {} items forever? cannot be undone.", many.len()),
        };
        self.overlay = Some(Overlay::Confirm(Confirm {
            kind: ConfirmKind::Delete(targets.into_iter().map(|e| e.path).collect()),
            title: " delete forever ".to_string(),
            message,
        }));
    }

    fn handle_confirm_key(&mut self, key: KeyEvent) {
        // only an explicit 'y' does anything; everything else is "no".
        let yes = match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') => true,
            KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc | KeyCode::Enter => false,
            _ => return,
        };
        let Some(Overlay::Confirm(confirm)) = self.overlay.take() else {
            return;
        };
        if !yes {
            self.set_status("no harm done.".to_string());
            return;
        }
        match confirm.kind {
            ConfirmKind::Delete(paths) => {
                self.tab_mut().marked.clear();
                let items = paths
                    .into_iter()
                    .map(|src| Item { src, dst: None })
                    .collect();
                self.start_job(JobKind::Delete, items);
            }
            ConfirmKind::Quit => self.should_quit = true,
        }
    }

    // ---- filter and marks ------------------------------------------------

    fn handle_filter_key(&mut self, key: KeyEvent) {
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        match key.code {
            KeyCode::Esc => {
                self.tab_mut().filter.clear();
                self.tab_mut().apply_filter();
                self.overlay = None;
            }
            KeyCode::Enter => self.overlay = None,
            KeyCode::Down => self.move_cursor(1),
            KeyCode::Up => self.move_cursor(-1),
            KeyCode::Backspace => {
                self.tab_mut().filter.pop();
                self.tab_mut().filter_changed();
            }
            KeyCode::Char('u') if ctrl => {
                self.tab_mut().filter.clear();
                self.tab_mut().filter_changed();
            }
            KeyCode::Char(c) if !ctrl => {
                self.tab_mut().filter.push(c);
                self.tab_mut().filter_changed();
            }
            _ => {}
        }
    }

    /// Mark/unmark the entry under the cursor, then move down so holding
    /// space marks a run of files.
    fn toggle_mark(&mut self) {
        let Some(entry) = self.tab().selected().filter(|e| e.name != "..").cloned() else {
            return;
        };
        let tab = self.tab_mut();
        if !tab.marked.remove(&entry.path) {
            tab.marked.insert(entry.path);
        }
        self.move_cursor(1);
    }

    /// Esc outside of menus: drop the filter first, then the marks.
    fn escape(&mut self) {
        let tab = self.tab_mut();
        if !tab.filter.is_empty() {
            tab.filter.clear();
            tab.apply_filter();
        } else if !tab.marked.is_empty() {
            tab.marked.clear();
        }
    }

    fn quit(&mut self) {
        if let Some(job) = &self.job {
            self.overlay = Some(Overlay::Confirm(Confirm {
                kind: ConfirmKind::Quit,
                title: " quit ".to_string(),
                message: format!("still {}. quit anyway? it stops halfway.", job.kind.doing()),
            }));
        } else {
            self.should_quit = true;
        }
    }

    // ---- background jobs -------------------------------------------------

    /// True (and says so) when a job is already running.
    fn busy(&mut self) -> bool {
        let Some(job) = &self.job else {
            return false;
        };
        let msg = format!("still {}. wait for it to finish.", job.kind.doing());
        self.set_status(msg);
        true
    }

    fn start_job(&mut self, kind: JobKind, items: Vec<Item>) {
        if items.is_empty() || self.busy() {
            return;
        }
        self.job = Some(Job::start(kind, items));
    }

    /// Called every tick by the main loop: pick up job progress, and when the
    /// job's done, log how it went and refresh.
    pub fn tick(&mut self) {
        let Some(job) = &mut self.job else {
            return;
        };
        let Some(finished) = job.poll() else {
            return;
        };
        self.job = None;
        self.finish_job(finished);
    }

    fn finish_job(&mut self, finished: Finished) {
        let Finished { kind, done, errors } = finished;
        let what = match done.as_slice() {
            [one] => format!(
                "\"{}\"",
                one.file_name().unwrap_or_default().to_string_lossy()
            ),
            many => format!("{} items", many.len()),
        };
        if !done.is_empty() {
            let mut msg = format!("{} {what}.", kind.done());
            if kind == JobKind::Trash {
                msg.push_str(" (it's in your trash if you want it back.)");
            }
            self.set_status(msg);
        }
        let shown = 3;
        for err in errors.iter().take(shown) {
            self.set_status(format!("{} failed: {err}", kind.doing()));
        }
        if errors.len() > shown {
            self.set_status(format!("...and {} more failed.", errors.len() - shown));
        }
        if kind == JobKind::Move && errors.is_empty() {
            self.clipboard = None;
        }
        match (kind, done.first()) {
            (JobKind::Copy | JobKind::Move, Some(first)) => {
                let first = first.clone();
                self.refresh_keep(&first);
            }
            _ => self.refresh_all(),
        }
    }

    // ---- file operations -------------------------------------------------

    fn open_selected(&mut self) {
        let Some(entry) = self.tab().selected().cloned() else {
            return;
        };
        if entry.is_dir {
            self.chdir(entry.path);
        } else {
            let cmd = Cmd {
                program: apps::OPENER.to_string(),
                args: Vec::new(),
            };
            self.launch(cmd, false, entry.path);
        }
    }

    /// Open the selected file in `$VISUAL` / `$EDITOR` (or a common editor).
    fn edit_selected(&mut self) {
        let Some(entry) = self.tab().selected().cloned() else {
            return;
        };
        if entry.is_dir {
            self.set_status("that's a folder. edit opens files.".to_string());
            return;
        }
        match apps::editor() {
            Some(cmd) => {
                let terminal = apps::editor_needs_terminal(&cmd);
                self.launch(cmd, terminal, entry.path);
            }
            None => self.set_status("no editor found. set $EDITOR.".to_string()),
        }
    }

    fn open_with_program(&mut self, program: &str) {
        let Some(entry) = self.tab().selected().cloned() else {
            return;
        };
        let cmd = Cmd {
            program: program.to_string(),
            args: Vec::new(),
        };
        let terminal = cmd.needs_terminal();
        self.launch(cmd, terminal, entry.path);
    }

    fn open_with_command(&mut self, line: &str) {
        let Some(entry) = self.tab().selected().cloned() else {
            return;
        };
        let Some(cmd) = Cmd::parse(line) else {
            return;
        };
        let terminal = cmd.needs_terminal();
        self.launch(cmd, terminal, entry.path);
    }

    /// Terminal programs are handed to the main loop (see `Launch`). GUI ones
    /// start in the background, in their own process group so closing the
    /// terminal doesn't take them down, with a thread that waits on them so
    /// they don't hang around as zombies.
    fn launch(&mut self, cmd: Cmd, terminal: bool, path: PathBuf) {
        if terminal {
            self.pending = Some(Launch { cmd, path });
            return;
        }
        use std::os::unix::process::CommandExt;
        let result = Command::new(&cmd.program)
            .args(&cmd.args)
            .arg(&path)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
        match result {
            Ok(mut child) => {
                std::thread::spawn(move || {
                    let _ = child.wait();
                });
                let msg = format!("launched {} on {}.", cmd.program, path.display());
                self.set_status(msg);
            }
            Err(err) => {
                let msg = format!("couldn't launch {}: {err}", cmd.program);
                self.set_status(msg);
            }
        }
    }

    /// Called by the main loop after a terminal program exits.
    pub fn finished_launch(
        &mut self,
        launch: &Launch,
        result: std::io::Result<std::process::ExitStatus>,
    ) {
        let program = &launch.cmd.program;
        let msg = match result {
            Ok(status) if status.success() => format!("back from {program}."),
            Ok(status) => format!("{program} exited with {status}."),
            Err(err) => format!("couldn't launch {program}: {err}"),
        };
        self.set_status(msg);
        self.refresh_keep(&launch.path);
    }

    /// Put the cursor on `path` if it's in the current listing.
    fn select_path(&mut self, path: &Path) {
        let tab = self.tab_mut();
        if let Some(i) = tab.entries.iter().position(|e| e.path == path) {
            tab.cursor = i;
        }
    }

    fn do_rename(&mut self, new_name: String) {
        let Some(entry) = self.tab().selected().cloned() else {
            return;
        };
        if new_name.contains('/') {
            self.set_status("names can't contain '/'.".to_string());
            return;
        }
        let Some(parent) = entry.path.parent().map(Path::to_path_buf) else {
            return;
        };
        let dest = parent.join(&new_name);
        if dest == entry.path {
            self.set_status("same name. nothing changed.".to_string());
            return;
        }
        // on a case-insensitive filesystem (macos) "foo" -> "Foo" finds the
        // same file at dest. that's a case-only rename, not a collision.
        if fsops::taken(&dest) && !fsops::same_file(&entry.path, &dest) {
            self.set_status(format!("\"{new_name}\" already exists."));
            return;
        }
        match std::fs::rename(&entry.path, &dest) {
            Ok(_) => {
                self.set_status(format!("renamed to \"{new_name}\"."));
                self.refresh_keep(&dest);
            }
            Err(err) => self.set_status(format!("rename failed: {err}")),
        }
    }

    fn trash_targets(&mut self) {
        let targets = self.tab().targets();
        if targets.is_empty() || self.busy() {
            return;
        }
        self.tab_mut().marked.clear();
        let items = targets
            .into_iter()
            .map(|e| Item {
                src: e.path,
                dst: None,
            })
            .collect();
        self.start_job(JobKind::Trash, items);
    }

    fn set_clipboard(&mut self, cut: bool) {
        let targets = self.tab().targets();
        let what = match targets.as_slice() {
            [] => return,
            [one] => format!("\"{}\"", one.name),
            many => format!("{} items", many.len()),
        };
        let verb = if cut { "cut" } else { "copied" };
        self.clipboard = Some(Clipboard {
            paths: targets.into_iter().map(|e| e.path).collect(),
            cut,
        });
        self.tab_mut().marked.clear();
        self.set_status(format!("{verb} {what}. paste it from the more menu."));
    }

    fn paste(&mut self) {
        let Some(clip) = self.clipboard.clone() else {
            self.set_status("clipboard is empty. copy or cut something first.".to_string());
            return;
        };
        if self.busy() {
            return;
        }
        let dir = self.tab().cwd.clone();
        let mut items = Vec::new();
        for src in &clip.paths {
            let Some(name) = src.file_name().map(|n| n.to_string_lossy().to_string()) else {
                self.set_status(format!("can't paste {}.", src.display()));
                continue;
            };
            if fsops::is_inside(&dir, src) {
                // refuse the whole paste: half of it would be a surprise too.
                self.set_status(format!("can't paste \"{name}\" into itself."));
                return;
            }
            if clip.cut && src.parent() == Some(dir.as_path()) {
                self.set_status(format!("\"{name}\" is already here."));
                continue;
            }
            // pick names now, before anything's written, and make sure two
            // sources can't both get the same one.
            let mut dst = fsops::unique_path(&dir, &name);
            let mut n = 2;
            while items.iter().any(|i: &Item| i.dst.as_ref() == Some(&dst)) {
                dst = fsops::unique_path(&dir, &format!("{name} ({n})"));
                n += 1;
            }
            items.push(Item {
                src: src.clone(),
                dst: Some(dst),
            });
        }
        let kind = if clip.cut {
            JobKind::Move
        } else {
            JobKind::Copy
        };
        self.start_job(kind, items);
    }

    /// Create an empty file or folder named `name` in the current directory.
    fn do_new(&mut self, name: String, folder: bool) {
        if name.contains('/') {
            self.set_status("names can't contain '/'.".to_string());
            return;
        }
        let what = if folder { "folder" } else { "file" };
        let path = self.tab().cwd.join(&name);
        if fsops::taken(&path) {
            self.set_status(format!("\"{name}\" already exists."));
            return;
        }
        let result = if folder {
            std::fs::create_dir(&path)
        } else {
            // create_new: never clobber something that appeared since the check.
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .map(|_| ())
        };
        match result {
            Ok(_) => {
                let msg = if name.starts_with('.') && !self.settings.show_hidden {
                    format!("created {what} \"{name}\". it's hidden, press . to see it.")
                } else {
                    format!("created {what} \"{name}\".")
                };
                self.set_status(msg);
                self.refresh_keep(&path);
            }
            Err(err) => self.set_status(format!("couldn't create {what}: {err}")),
        }
    }

    /// Refresh every tab, then park the active tab's cursor on `path` when
    /// it's there (e.g. the file that was just created or pasted).
    fn refresh_keep(&mut self, path: &Path) {
        self.refresh_all();
        self.select_path(path);
    }

    /// Re-read every tab, not just the active one: a file op in one tab can
    /// change what another tab is showing.
    fn refresh_all(&mut self) {
        for i in 0..self.tabs.len() {
            self.refresh_tab(i);
        }
    }

    /// Re-read one tab. If its folder is gone (deleted, unmounted), the tab
    /// moves up to the closest folder that still exists.
    fn refresh_tab(&mut self, i: usize) {
        let hidden = self.settings.show_hidden;
        let Err(err) = self.tabs[i].reload(hidden) else {
            return;
        };
        let gone = !self.tabs[i].cwd.is_dir();
        let msg = format!("can't read {}: {err}", self.tabs[i].cwd.display());
        self.set_status(msg);
        if gone {
            let tab = &mut self.tabs[i];
            while !tab.cwd.is_dir() {
                if !tab.cwd.pop() {
                    break;
                }
            }
            // a different folder now: the old filter and marks don't apply.
            tab.cursor = 0;
            tab.filter.clear();
            tab.marked.clear();
            let _ = tab.reload(hidden);
        }
    }

    fn go_parent(&mut self) {
        let old = self.tab().cwd.clone();
        if let Some(parent) = old.parent().map(Path::to_path_buf) {
            // land on the folder we just came out of, like every other file
            // manager does.
            if self.chdir(parent) {
                self.select_path(&old);
            }
        } else {
            self.set_status("this is / . above here is just vibes.".to_string());
        }
    }

    fn goto_place(&mut self) {
        if let Some(place) = self.sidebar.get(self.sidebar_cursor) {
            let path = place.path.clone();
            self.chdir(path);
        }
    }

    /// Switch the active tab to `path`. The folder is read first, so one that
    /// can't be opened (no permission, gone) is reported and we stay put.
    /// Returns whether it worked.
    fn chdir(&mut self, path: PathBuf) -> bool {
        if !path.is_dir() {
            let msg = format!("{} is not a directory.", path.display());
            self.set_status(msg);
            return false;
        }
        match entry::read_dir(&path, self.settings.show_hidden) {
            Ok(entries) => {
                self.tab_mut().switch_to(path, entries);
                true
            }
            Err(err) => {
                let msg = format!("can't open {}: {err}", path.display());
                self.set_status(msg);
                false
            }
        }
    }
}

/// "edit (nvim)" when we know the editor, plain "edit" otherwise.
fn edit_label() -> String {
    match apps::editor() {
        Some(cmd) => format!("edit ({})", cmd.name()),
        None => "edit".to_string(),
    }
}

fn build_sidebar(home: &str) -> Vec<Place> {
    let home = PathBuf::from(home);
    let user_dirs = read_user_dirs(&home);
    let user_dir = |key: &str, default: &str| {
        user_dirs
            .iter()
            .find(|(k, _)| k == key)
            .map_or_else(|| home.join(default), |(_, p)| p.clone())
    };
    let videos = if cfg!(target_os = "macos") {
        "Movies"
    } else {
        "Videos"
    };
    let mut candidates = vec![
        ("home", home.clone()),
        ("root", PathBuf::from("/")),
        ("downloads", user_dir("DOWNLOAD", "Downloads")),
        ("documents", user_dir("DOCUMENTS", "Documents")),
        ("projects", home.join("Projects")),
        ("projects", home.join("projects")),
        ("desktop", user_dir("DESKTOP", "Desktop")),
        ("pictures", user_dir("PICTURES", "Pictures")),
        ("music", user_dir("MUSIC", "Music")),
        ("videos", user_dir("VIDEOS", videos)),
    ];
    if cfg!(target_os = "macos") {
        candidates.push(("volumes", PathBuf::from("/Volumes")));
    } else {
        // udisks mounts usb drives in one of these, depending on the distro.
        candidates.push(("media", PathBuf::from("/run/media").join(user_name())));
        candidates.push(("media", PathBuf::from("/media").join(user_name())));
    }

    let mut places: Vec<Place> = Vec::new();
    for (name, path) in candidates {
        // xdg says a user dir set to $HOME means "disabled".
        let disabled = path == home && name != "home";
        let seen = places.iter().any(|p| p.path == path || p.name == name);
        if !disabled && !seen && path.is_dir() {
            places.push(Place {
                name: name.to_string(),
                path,
            });
        }
    }
    places
}

/// The xdg user dirs (~/.config/user-dirs.dirs), as ("DOWNLOAD", path)
/// pairs. That's where a desktop keeps "Downloads" when it's been renamed
/// or translated. Missing file = no pairs, and the defaults get used.
fn read_user_dirs(home: &Path) -> Vec<(String, PathBuf)> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home.join(".config"));
    std::fs::read_to_string(config.join("user-dirs.dirs"))
        .map(|text| parse_user_dirs(&text, home))
        .unwrap_or_default()
}

/// Lines look like `XDG_DOWNLOAD_DIR="$HOME/Downloads"`.
fn parse_user_dirs(text: &str, home: &Path) -> Vec<(String, PathBuf)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|line| {
            let (key, value) = line.split_once('=')?;
            let key = key.trim().strip_prefix("XDG_")?.strip_suffix("_DIR")?;
            let value = value.trim().trim_matches('"');
            let path = match value.strip_prefix("$HOME") {
                Some(rest) => home.join(rest.trim_start_matches('/')),
                None => PathBuf::from(value),
            };
            path.is_absolute().then(|| (key.to_string(), path))
        })
        .collect()
}

fn user_name() -> String {
    env::var("USER").unwrap_or_else(|_| "user".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crossterm::event::{KeyCode, KeyModifiers};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn key(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    fn scratch(name: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("lazyfm-app-{name}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Wait for the background job (if any) to finish, like the main loop would.
    fn settle(app: &mut App) {
        for _ in 0..2000 {
            app.tick();
            if app.job.is_none() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        panic!("job never finished");
    }

    fn select(app: &mut App, name: &str) {
        let i = app
            .tab()
            .entries
            .iter()
            .position(|e| e.name == name)
            .unwrap_or_else(|| panic!("no entry {name}"));
        app.tab_mut().cursor = i;
    }

    fn menu(app: &App) -> &Menu {
        match &app.overlay {
            Some(Overlay::Menu(m)) => m,
            _ => panic!("expected a menu"),
        }
    }

    #[test]
    fn enter_on_a_file_opens_the_menu() {
        let dir = scratch("enter");
        std::fs::write(dir.join("note.txt"), b"hi").unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "note.txt");

        app.handle_key(key(KeyCode::Enter));
        assert_eq!(menu(&app).items.len(), 9);
        assert!(menu(&app).parent.is_none());

        // j past "open"/"edit"/"open with" onto "rename"; choosing it swaps the
        // menu for a prefilled prompt.
        for _ in 0..3 {
            app.handle_key(key(KeyCode::Char('j')));
        }
        app.handle_key(key(KeyCode::Enter));
        match &app.overlay {
            Some(Overlay::Prompt(p)) => assert_eq!(p.input.iter().collect::<String>(), "note.txt"),
            _ => panic!("expected a rename prompt"),
        }

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn enter_on_a_directory_still_navigates() {
        let dir = scratch("nav");
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "sub");

        app.handle_key(key(KeyCode::Enter));
        assert!(app.overlay.is_none());
        assert_eq!(app.tab().cwd, dir.join("sub"));

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn submenu_pops_back_to_its_parent_then_closes() {
        let dir = scratch("sub");
        std::fs::write(dir.join("f.txt"), b"x").unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "f.txt");

        app.handle_key(key(KeyCode::Char('m')));
        assert!(menu(&app).parent.is_none());
        app.handle_key(key(KeyCode::Char('j'))); // "edit"
        app.handle_key(key(KeyCode::Char('j'))); // "open with..."
        app.handle_key(key(KeyCode::Enter));
        assert!(menu(&app).parent.is_some());

        app.handle_key(key(KeyCode::Esc)); // back to the main menu
        assert!(menu(&app).parent.is_none());
        app.handle_key(key(KeyCode::Esc)); // and gone
        assert!(app.overlay.is_none());

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copy_then_paste_duplicates_a_file() {
        let dir = scratch("paste");
        std::fs::write(dir.join("a.txt"), b"data").unwrap();
        std::fs::create_dir_all(dir.join("dest")).unwrap();
        std::fs::write(dir.join("dest/keep.txt"), b"k").unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "a.txt");

        // m -> down to "copy" -> enter.
        app.handle_key(key(KeyCode::Char('m')));
        for _ in 0..5 {
            app.handle_key(key(KeyCode::Char('j')));
        }
        app.handle_key(key(KeyCode::Enter));
        assert!(app.clipboard.is_some());

        // into dest, then m -> down to "more..." -> paste.
        app.chdir(dir.join("dest"));
        select(&mut app, "keep.txt");
        app.handle_key(key(KeyCode::Char('m')));
        for _ in 0..8 {
            app.handle_key(key(KeyCode::Char('j')));
        }
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Enter));
        settle(&mut app);
        assert_eq!(std::fs::read(dir.join("dest/a.txt")).unwrap(), b"data");
        assert_eq!(app.tab().selected().unwrap().name, "a.txt");
        assert_eq!(std::fs::read(dir.join("a.txt")).unwrap(), b"data");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn type_text(app: &mut App, text: &str) {
        for c in text.chars() {
            app.handle_key(key(KeyCode::Char(c)));
        }
    }

    #[test]
    fn new_file_and_folder_from_the_file_menu() {
        let dir = scratch("new");
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "a.txt");

        // m -> down to "new..." -> "file..." -> type a name.
        app.handle_key(key(KeyCode::Char('m')));
        for _ in 0..7 {
            app.handle_key(key(KeyCode::Char('j')));
        }
        app.handle_key(key(KeyCode::Enter));
        assert_eq!(menu(&app).items.len(), 2);
        assert!(menu(&app).parent.is_some());
        app.handle_key(key(KeyCode::Enter));
        type_text(&mut app, "b.txt");
        app.handle_key(key(KeyCode::Enter));
        assert!(dir.join("b.txt").is_file());
        assert_eq!(app.tab().selected().unwrap().name, "b.txt");

        // same again, but "folder...".
        app.handle_key(key(KeyCode::Char('m')));
        for _ in 0..7 {
            app.handle_key(key(KeyCode::Char('j')));
        }
        app.handle_key(key(KeyCode::Enter));
        app.handle_key(key(KeyCode::Char('j')));
        app.handle_key(key(KeyCode::Enter));
        type_text(&mut app, "sub");
        app.handle_key(key(KeyCode::Enter));
        assert!(dir.join("sub").is_dir());

        // an existing name is refused, not overwritten.
        std::fs::write(dir.join("b.txt"), b"keep").unwrap();
        app.do_new("b.txt".to_string(), false);
        assert_eq!(std::fs::read(dir.join("b.txt")).unwrap(), b"keep");

        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn pasting_a_folder_into_itself_is_refused() {
        let dir = scratch("self");
        std::fs::create_dir_all(dir.join("d/sub")).unwrap();
        std::fs::write(dir.join("d/precious.txt"), b"keep").unwrap();
        for cut in [false, true] {
            let mut app = App::new().unwrap();
            app.chdir(dir.clone());
            select(&mut app, "d");
            app.set_clipboard(cut);
            for target in [dir.join("d"), dir.join("d/sub")] {
                app.chdir(target.clone());
                app.paste();
                assert!(!target.join("d").exists(), "cut={cut} into {target:?}");
            }
        }
        assert_eq!(std::fs::read(dir.join("d/precious.txt")).unwrap(), b"keep");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn cut_and_paste_in_the_same_folder_does_nothing() {
        let dir = scratch("samedir");
        std::fs::write(dir.join("a.txt"), b"x").unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "a.txt");
        app.set_clipboard(true);
        app.paste();
        assert!(dir.join("a.txt").exists());
        assert!(!dir.join("a (2).txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn filter_narrows_the_list_and_esc_brings_everything_back() {
        let dir = scratch("filter");
        for name in ["alpha.rs", "beta.rs", "Gamma.txt"] {
            std::fs::write(dir.join(name), b"").unwrap();
        }
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        app.handle_key(key(KeyCode::Char('/')));
        type_text(&mut app, "GA");
        let names: Vec<_> = app.tab().entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["..", "Gamma.txt"]);
        assert_eq!(app.tab().selected().unwrap().name, "Gamma.txt");

        // enter keeps the filter and goes back to normal keys.
        app.handle_key(key(KeyCode::Enter));
        assert!(app.overlay.is_none());
        assert_eq!(app.tab().entries.len(), 2);

        app.handle_key(key(KeyCode::Esc));
        assert_eq!(app.tab().entries.len(), 4);
        assert_eq!(app.tab().selected().unwrap().name, "Gamma.txt");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn marked_files_get_copied_together() {
        let dir = scratch("marks");
        std::fs::create_dir_all(dir.join("out")).unwrap();
        for name in ["a", "b", "c"] {
            std::fs::write(dir.join(name), name).unwrap();
        }
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "a");
        app.handle_key(key(KeyCode::Char(' ')));
        app.handle_key(key(KeyCode::Char(' '))); // cursor moved to b
        assert_eq!(app.tab().marked.len(), 2);

        // the menu now acts on the marks; first item is copy.
        app.handle_key(key(KeyCode::Char('m')));
        assert_eq!(menu(&app).title, " 2 marked ");
        app.handle_key(key(KeyCode::Enter));
        assert!(app.tab().marked.is_empty());

        app.chdir(dir.join("out"));
        app.paste();
        settle(&mut app);
        assert_eq!(std::fs::read(dir.join("out/a")).unwrap(), b"a");
        assert_eq!(std::fs::read(dir.join("out/b")).unwrap(), b"b");
        assert!(!dir.join("out/c").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn delete_forever_asks_first_and_only_y_deletes() {
        let dir = scratch("forever");
        std::fs::write(dir.join("x"), b"").unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        select(&mut app, "x");
        app.confirm_delete_forever();
        app.handle_key(key(KeyCode::Enter)); // enter means no
        settle(&mut app);
        assert!(dir.join("x").exists());
        app.confirm_delete_forever();
        app.handle_key(key(KeyCode::Char('y')));
        settle(&mut app);
        assert!(!dir.join("x").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn quitting_during_a_job_asks_first() {
        let dir = scratch("busyquit");
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        // a job that's "running" as far as the app can tell.
        app.job = Some(Job::start(JobKind::Delete, Vec::new()));
        app.handle_key(key(KeyCode::Char('q')));
        assert!(!app.should_quit);
        assert!(matches!(app.overlay, Some(Overlay::Confirm(_))));
        app.handle_key(key(KeyCode::Char('y')));
        assert!(app.should_quit);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn user_dirs_file_is_parsed() {
        let home = Path::new("/home/z");
        let text = "# comment\nXDG_DOWNLOAD_DIR=\"$HOME/Téléchargements\"\nXDG_MUSIC_DIR=\"/mnt/music\"\nXDG_DESKTOP_DIR=\"$HOME/\"\njunk\n";
        let dirs = parse_user_dirs(text, home);
        assert_eq!(
            dirs,
            vec![
                (
                    "DOWNLOAD".to_string(),
                    PathBuf::from("/home/z/Téléchargements")
                ),
                ("MUSIC".to_string(), PathBuf::from("/mnt/music")),
                ("DESKTOP".to_string(), PathBuf::from("/home/z/")),
            ]
        );
    }

    #[test]
    fn going_up_lands_on_the_folder_you_left() {
        let dir = scratch("up");
        for name in ["a", "b", "c"] {
            std::fs::create_dir_all(dir.join(name)).unwrap();
        }
        let mut app = App::new().unwrap();
        app.chdir(dir.join("c"));
        app.handle_key(key(KeyCode::Char('h')));
        assert_eq!(app.tab().cwd, dir);
        assert_eq!(app.tab().selected().unwrap().name, "c");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unreadable_folders_are_reported_and_you_stay_put() {
        // root can read anything, so this only means something as a user.
        if unsafe { libc::geteuid() } == 0 {
            return;
        }
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch("locked");
        let locked = dir.join("locked");
        std::fs::create_dir_all(&locked).unwrap();
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        assert!(!app.chdir(locked.clone()));
        assert_eq!(app.tab().cwd, dir);
        assert!(app.log.last().unwrap().contains("can't open"));
        std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn other_tabs_see_changes_and_climb_out_of_deleted_folders() {
        let dir = scratch("tabs");
        std::fs::create_dir_all(dir.join("doomed")).unwrap();
        let mut app = App::new().unwrap();
        app.chdir(dir.join("doomed"));
        app.handle_key(key(KeyCode::Char('n'))); // tab 2, also in doomed
        app.chdir(dir.clone());
        app.do_new("fresh.txt".to_string(), false);
        // tab 1 is in doomed; delete doomed from tab 2 and refresh.
        std::fs::remove_dir_all(dir.join("doomed")).unwrap();
        app.handle_key(key(KeyCode::Char('r')));
        assert_eq!(app.tabs[0].cwd, dir);
        assert!(app.tabs[0].entries.iter().any(|e| e.name == "fresh.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn menu_on_parent_entry_can_create_in_an_empty_folder() {
        let dir = scratch("empty");
        let mut app = App::new().unwrap();
        app.chdir(dir.clone());
        assert_eq!(app.tab().selected().unwrap().name, "..");

        app.handle_key(key(KeyCode::Char('m')));
        assert_eq!(menu(&app).items.len(), 3);
        app.handle_key(key(KeyCode::Enter)); // "new file..."
        type_text(&mut app, "first.txt");
        app.handle_key(key(KeyCode::Enter));
        assert!(dir.join("first.txt").is_file());

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
