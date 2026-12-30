use ratatui::{
    Frame,
    style::{Color, Style},
    widgets::{Block, List, ListState},
};
use std::{
    collections::{BTreeMap, HashMap},
    os::windows::ffi::OsStrExt,
    path::{Path, PathBuf},
};
use sysinfo::System;
use windows::{
    Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW},
    core::PCWSTR,
};

fn field(data: &[u8], key: &str) -> Vec<u16> {
    let translation = key == r"\VarFileInfo\Translation";
    let key: Vec<_> = key.encode_utf16().chain([0]).collect();
    let mut ptr = std::ptr::null_mut();
    let mut len = 0;
    // Translation lengths are bytes. String lengths are UTF-16 code units.
    unsafe {
        if !VerQueryValueW(
            data.as_ptr().cast(),
            PCWSTR(key.as_ptr()),
            &mut ptr,
            &mut len,
        )
        .as_bool()
            || ptr.is_null()
        {
            return Vec::new();
        }
        if translation {
            len /= 2;
        }
        (0..len as usize)
            .map(|i| ptr.cast::<u16>().add(i).read_unaligned())
            .collect()
    }
}

fn names(path: &Path) -> Vec<String> {
    let path: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let path = PCWSTR(path.as_ptr());
    // Both Win32 calls use the same terminated path and the reported byte count.
    let size = unsafe { GetFileVersionInfoSizeW(path, None) };
    if size == 0 {
        return vec![];
    }
    let mut data = vec![0u8; size as usize];
    if unsafe { GetFileVersionInfoW(path, 0, size, data.as_mut_ptr().cast()) }.is_err() {
        return vec![];
    }
    let mut result = Vec::new();
    for pair in field(&data, r"\VarFileInfo\Translation").as_chunks::<2>().0 {
        for key in ["FileDescription", "ProductName"] {
            let value = field(
                &data,
                &format!(r"\StringFileInfo\{:04x}{:04x}\{key}", pair[0], pair[1]),
            );
            let name = String::from_utf16_lossy(&value)
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if !name.is_empty() && !result.contains(&name) {
                result.push(name);
            }
        }
    }
    result
}

pub struct Search {
    query: String,
    cache: HashMap<PathBuf, Vec<String>>,
    choices: Vec<(String, String)>,
    pub index: usize,
}

impl Search {
    pub fn new(query: String) -> Self {
        Self {
            query: query.trim_matches(['“', '”', '"']).trim().to_lowercase(),
            cache: HashMap::new(),
            choices: Vec::new(),
            index: 0,
        }
    }

    pub fn resolve(&mut self, system: &System) -> Option<String> {
        let mut apps = BTreeMap::new();
        for p in system
            .processes()
            .values()
            .filter(|p| p.pid().as_u32() != 0)
        {
            let exe = p.name().to_string_lossy().to_lowercase();
            if exe == self.query || exe.strip_suffix(".exe") == Some(&self.query) {
                return Some(exe);
            }
            let path = apps.entry(exe).or_insert(None);
            if path.is_none() {
                *path = p.exe();
            }
        }
        if self.query.ends_with(".exe") {
            return None;
        }
        let previous = self.selected();
        let mut exact = Vec::new();
        let mut partial = Vec::new();
        for (exe, path) in apps {
            let aliases = path
                .map(|p| {
                    self.cache
                        .entry(p.to_owned())
                        .or_insert_with(|| names(p))
                        .as_slice()
                })
                .unwrap_or_default();
            let display = aliases.first().cloned().unwrap_or_default();
            if aliases.iter().any(|n| n.to_lowercase() == self.query) {
                exact.push((exe, display));
            } else if exe.trim_end_matches(".exe").contains(&self.query)
                || aliases
                    .iter()
                    .any(|n| n.to_lowercase().contains(&self.query))
            {
                partial.push((exe, display));
            }
        }
        self.choices = if exact.is_empty() { partial } else { exact };
        self.index = self
            .choices
            .iter()
            .position(|(exe, _)| Some(exe) == previous.as_ref())
            .unwrap_or(0);
        if self.choices.len() == 1 {
            self.selected()
        } else {
            None
        }
    }
    pub fn selected(&self) -> Option<String> {
        self.choices.get(self.index).map(|(exe, _)| exe.clone())
    }
    pub fn down(&mut self) {
        self.index = (self.index + 1).min(self.choices.len().saturating_sub(1));
    }
    pub fn draw(&self, frame: &mut Frame) {
        let title = if self.choices.is_empty() {
            format!(" Waiting for \"{}\" to start ", self.query)
        } else {
            format!(" Choose an app matching \"{}\" ", self.query)
        };
        let list = List::new(
            self.choices
                .iter()
                .map(|(exe, name)| format!("{exe}   {name}")),
        )
        .block(
            Block::bordered()
                .title(title)
                .title_bottom(" ↑↓ select   Enter open   Esc all processes   Q quit "),
        )
        .highlight_symbol("> ")
        .highlight_style(Style::default().bg(Color::Cyan).fg(Color::Black));
        frame.render_stateful_widget(
            list,
            frame.area(),
            &mut ListState::default().with_selected(Some(self.index)),
        );
    }
}
