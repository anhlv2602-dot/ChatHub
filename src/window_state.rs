use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::monitor::MonitorHandle;
use tao::window::Window;

pub const DEFAULT_WIDTH: u32 = 1120;
pub const DEFAULT_HEIGHT: u32 = 760;
pub const MIN_WIDTH: u32 = 420;
pub const MIN_HEIGHT: u32 = 520;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WindowState {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            maximized: false,
        }
    }
}

fn state_file_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("messenger-mac-rs")
            .join("window-state.json"),
    )
}

fn is_position_visible(state: &WindowState, monitors: &[MonitorHandle]) -> bool {
    let (Some(x), Some(y)) = (state.x, state.y) else {
        return false;
    };
    if monitors.is_empty() {
        return true;
    }

    let w = state.width as i32;
    let h = state.height as i32;

    monitors.iter().any(|monitor| {
        let scale = monitor.scale_factor();
        let pos: LogicalPosition<i32> = monitor.position().to_logical(scale);
        let size: LogicalSize<i32> = monitor.size().to_logical(scale);

        x + w > pos.x + 80
            && x < pos.x + size.width - 80
            && y + h > pos.y + 60
            && y < pos.y + size.height - 60
    })
}

pub fn load_window_state(monitors: &[MonitorHandle]) -> WindowState {
    let Some(path) = state_file_path() else {
        return WindowState::default();
    };
    let Ok(raw) = fs::read_to_string(path) else {
        return WindowState::default();
    };
    let Ok(mut parsed) = serde_json::from_str::<WindowState>(&raw) else {
        return WindowState::default();
    };

    parsed.width = parsed.width.max(MIN_WIDTH);
    parsed.height = parsed.height.max(MIN_HEIGHT);

    if !is_position_visible(&parsed, monitors) {
        parsed.x = None;
        parsed.y = None;
    }

    parsed
}

pub fn save_window_state(window: &Window) {
    let Some(path) = state_file_path() else {
        return;
    };

    let scale = window.scale_factor();
    let size: LogicalSize<u32> = window.inner_size().to_logical(scale);
    let pos: LogicalPosition<i32> = window
        .outer_position()
        .map(|p| p.to_logical(scale))
        .unwrap_or(LogicalPosition::new(0, 0));

    let state = WindowState {
        x: Some(pos.x),
        y: Some(pos.y),
        width: size.width.max(MIN_WIDTH),
        height: size.height.max(MIN_HEIGHT),
        maximized: window.is_maximized(),
    };

    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(&state) {
        let _ = fs::write(path, json);
    }
}
