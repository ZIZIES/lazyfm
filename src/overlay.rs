//! Modal overlays: the entry action menu, text prompts, and yes/no confirms.
//!
//! Overlays live on `App.overlay` and, while present, swallow all key input.
//! `Filter` is the odd one out: it's the "typing a filter" mode, drawn in the
//! main panel instead of as a popup.
//! A menu may carry a `parent`, which turns Esc/Left into "go back one level"
//! instead of "close everything" (the open-with and more submenus rely on this).

use std::path::PathBuf;

pub enum Overlay {
    Menu(Menu),
    Prompt(Prompt),
    Confirm(Confirm),
    Filter,
}

#[derive(Clone, PartialEq, Eq)]
pub enum MenuAction {
    Open,
    Edit,
    OpenWith,
    OpenWithApp(String),
    OpenWithCustom,
    Rename,
    Trash,
    DeleteForever,
    Unmark,
    Copy,
    Cut,
    More,
    Paste,
    New,
    NewFile,
    NewFolder,
}

pub struct MenuItem {
    pub label: String,
    pub action: MenuAction,
}

impl MenuItem {
    pub fn new(label: impl Into<String>, action: MenuAction) -> MenuItem {
        MenuItem {
            label: label.into(),
            action,
        }
    }
}

pub struct Menu {
    pub title: String,
    pub items: Vec<MenuItem>,
    pub cursor: usize,
    /// set for submenus: the level Esc pops back to.
    pub parent: Option<Box<Menu>>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PromptKind {
    Rename,
    OpenWith,
    NewFile,
    NewFolder,
}

pub struct Prompt {
    pub kind: PromptKind,
    pub title: String,
    pub label: String,
    pub input: Vec<char>,
    pub cursor: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub enum ConfirmKind {
    /// delete these for good.
    Delete(Vec<PathBuf>),
    /// quit while a job is still running.
    Quit,
}

pub struct Confirm {
    pub kind: ConfirmKind,
    pub title: String,
    pub message: String,
}
