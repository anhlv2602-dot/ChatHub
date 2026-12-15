use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tao::dpi::{LogicalPosition, LogicalSize};
use tao::monitor::MonitorHandle;
use tao::window::Window;

use crate::service::ServiceId;

pub const DEFAULT_WIDTH: u32 = 1180;
pub const DEFAULT_HEIGHT: u32 = 760;
pub const MIN_WIDTH: u32 = 520;
pub const MIN_HEIGHT: u32 = 520;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowBounds {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
}

impl Default for WindowBounds {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
        }
    }
}

fn default_notifications_enabled() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowState {
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: u32,
    pub height: u32,
    pub maximized: bool,
    #[serde(default)]
    pub active_service: ServiceId,
    #[serde(default)]
    pub unified_mode: bool,
    #[serde(default = "default_notifications_enabled")]
    pub notifications_enabled: bool,
}

impl Default for WindowState {
    fn default() -> Self {
        Self {
            x: None,
            y: None,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            maximized: false,
            active_service: ServiceId::Messenger,
            unified_mode: false,
            notifications_enabled: true,
        }
    }
}

impl WindowState {
    pub fn normal_bounds(&self) -> WindowBounds {
        WindowBounds {
            x: self.x,
            y: self.y,
            width: self.width.max(MIN_WIDTH),
            height: self.height.max(MIN_HEIGHT),
        }
    }
}

fn state_file_path() -> Option<PathBuf> {
    let home = std::env::var_os("HOME")?;
    Some(
        PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("chathub-mac-rs")
            .join("window-state.json"),
    )
}

fn legacy_state_file_path() -> Option<PathBuf> {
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

pub fn load_window_state_from_path(path: &Path) -> Option<WindowState> {
    let raw = fs::read_to_string(path).ok()?;
    let mut parsed = serde_json::from_str::<WindowState>(&raw).ok()?;
    parsed.width = parsed.width.max(MIN_WIDTH);
    parsed.height = parsed.height.max(MIN_HEIGHT);
    Some(parsed)
}

pub fn load_window_state(monitors: &[MonitorHandle]) -> WindowState {
    let parsed = state_file_path()
        .and_then(|p| load_window_state_from_path(&p))
        .or_else(|| legacy_state_file_path().and_then(|p| load_window_state_from_path(&p)));

    let Some(mut state) = parsed else {
        return WindowState::default();
    };

    if !is_position_visible(&state, monitors) {
        state.x = None;
        state.y = None;
    }

    state
}

pub fn capture_normal_bounds(window: &Window, current: &mut WindowBounds) {
    if !window.is_visible()
        || window.is_minimized()
        || window.is_maximized()
        || window.fullscreen().is_some()
    {
        return;
    }

    let scale = window.scale_factor();
    let size: LogicalSize<u32> = window.inner_size().to_logical(scale);
    if size.width < MIN_WIDTH || size.height < MIN_HEIGHT {
        return;
    }

    current.width = size.width.max(MIN_WIDTH);
    current.height = size.height.max(MIN_HEIGHT);
    if let Ok(pos) = window.outer_position() {
        let logical: LogicalPosition<i32> = pos.to_logical(scale);
        current.x = Some(logical.x);
        current.y = Some(logical.y);
    }
}

pub fn save_window_state_to_path(path: &Path, state: &WindowState) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let json = serde_json::to_string_pretty(state)
        .map_err(|err| std::io::Error::new(std::io::ErrorKind::InvalidData, err))?;
    let tmp_path = path.with_extension("json.tmp");
    fs::write(&tmp_path, json)?;
    fs::rename(&tmp_path, path)?;
    Ok(())
}

pub fn save_window_state(
    window: &Window,
    normal_bounds: &mut WindowBounds,
    active_service: ServiceId,
    unified_mode: bool,
    notifications_enabled: bool,
) {
    let Some(path) = state_file_path() else {
        return;
    };

    capture_normal_bounds(window, normal_bounds);

    let state = WindowState {
        x: normal_bounds.x,
        y: normal_bounds.y,
        width: normal_bounds.width.max(MIN_WIDTH),
        height: normal_bounds.height.max(MIN_HEIGHT),
        maximized: window.is_maximized(),
        active_service,
        unified_mode,
        notifications_enabled,
    };

    let _ = save_window_state_to_path(&path, &state);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_save_and_reload_clamps_minimums() {
        let tmp_dir =
            std::env::temp_dir().join(format!("chathub-winstate-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        let path = tmp_dir.join("window-state.json");

        let state = WindowState {
            x: Some(120),
            y: Some(80),
            width: 200,
            height: 150,
            maximized: true,
            active_service: ServiceId::Zalo,
            unified_mode: true,
            notifications_enabled: false,
        };
        save_window_state_to_path(&path, &state).unwrap();
        assert!(path.exists());
        assert!(!path.with_extension("json.tmp").exists());

        let loaded = load_window_state_from_path(&path).unwrap();
        assert_eq!(loaded.x, Some(120));
        assert_eq!(loaded.y, Some(80));
        assert_eq!(loaded.width, MIN_WIDTH);
        assert_eq!(loaded.height, MIN_HEIGHT);
        assert!(loaded.maximized);
        assert_eq!(loaded.active_service, ServiceId::Zalo);
        assert!(loaded.unified_mode);
        assert!(!loaded.notifications_enabled);

        let _ = fs::remove_dir_all(&tmp_dir);
    }

    #[test]
    fn corrupt_json_returns_none_and_defaults_safely() {
        let tmp_dir =
            std::env::temp_dir().join(format!("chathub-winstate-bad-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp_dir);
        fs::create_dir_all(&tmp_dir).unwrap();
        let path = tmp_dir.join("window-state.json");
        fs::write(&path, "{not valid json").unwrap();

        assert_eq!(load_window_state_from_path(&path), None);

        // Legacy JSON without `active_service` / `notifications_enabled` fields must default safely
        fs::write(
            &path,
            r#"{"x":10,"y":20,"width":1000,"height":700,"maximized":false}"#,
        )
        .unwrap();
        let legacy = load_window_state_from_path(&path).unwrap();
        assert_eq!(legacy.active_service, ServiceId::Messenger);
        assert!(!legacy.unified_mode);
        assert!(legacy.notifications_enabled);

        let _ = fs::remove_dir_all(&tmp_dir);
    }
}
