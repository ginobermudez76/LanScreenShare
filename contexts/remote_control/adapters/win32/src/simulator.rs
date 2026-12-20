//! Win32 `SendInput` backend.
//!
//! Compiled only on Windows. Every Win32 call is wrapped in a small helper;
//! `unsafe` is allowed per function with the FFI justification.

use crate::InputSimulatorService;
use remote_control_domain::injected_input::InjectedInputTracker;
use remote_control_domain::input::{InputEventType, RemoteInputMessage, RemoteMouseButton};
use screen_sharing_domain::capture::{CaptureSource, CaptureSourceType};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    INPUT, INPUT_KEYBOARD, INPUT_MOUSE, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP,
    MOUSE_EVENT_FLAGS, MOUSEEVENTF_MOVE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput, VIRTUAL_KEY,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN, SetCursorPos, SetForegroundWindow,
};

use crate::coordinates::{
    is_valid_key_code, mouse_button_down_flag, mouse_button_up_flag, normalized_to_pixel,
    rounded_relative,
};

/// `SendInput`-based input simulator.
pub struct Win32InputSimulator {
    target_source: Option<CaptureSource>,
    tracker: InjectedInputTracker,
}

impl Win32InputSimulator {
    /// Creates the simulator.
    #[must_use]
    pub fn new() -> Self {
        Self {
            target_source: None,
            tracker: InjectedInputTracker::new(),
        }
    }

    fn is_target_window_valid(&self) -> bool {
        self.target_source.as_ref().is_some_and(|source| {
            source.source_type == CaptureSourceType::Window && source.handle != 0
        })
    }

    fn is_target_bounds_valid(&self) -> bool {
        self.target_source
            .as_ref()
            .is_some_and(|source| source.width > 0 && source.height > 0)
    }

    fn send_mouse_move(&self, normalized_x: f32, normalized_y: f32) {
        if self.try_send_mouse_move_to_window(normalized_x, normalized_y) {
            return;
        }
        if self.try_send_mouse_move_to_bounds(normalized_x, normalized_y) {
            return;
        }
        let (screen_width, screen_height) = screen_size();
        set_cursor_position(
            normalized_to_pixel(normalized_x, screen_width),
            normalized_to_pixel(normalized_y, screen_height),
        );
    }

    fn try_send_mouse_move_to_window(&self, normalized_x: f32, normalized_y: f32) -> bool {
        if !self.is_target_window_valid() {
            return false;
        }
        let Some(source) = &self.target_source else {
            return false;
        };
        let window = hwnd(source.handle);
        let (Some(client_rect), Some(origin)) = (client_rect(window), client_to_screen(window))
        else {
            return false;
        };

        let width = client_rect.right - client_rect.left;
        let height = client_rect.bottom - client_rect.top;
        set_cursor_position(
            origin.x + normalized_to_pixel(normalized_x, width),
            origin.y + normalized_to_pixel(normalized_y, height),
        );
        true
    }

    fn try_send_mouse_move_to_bounds(&self, normalized_x: f32, normalized_y: f32) -> bool {
        if !self.is_target_bounds_valid() {
            return false;
        }
        let Some(source) = &self.target_source else {
            return false;
        };
        set_cursor_position(
            source.x + normalized_to_pixel(normalized_x, source.width),
            source.y + normalized_to_pixel(normalized_y, source.height),
        );
        true
    }

    fn send_mouse_button(
        &mut self,
        button: RemoteMouseButton,
        is_down: bool,
        (normalized_x, normalized_y): (f32, f32),
    ) {
        if normalized_x >= 0.0 && normalized_y >= 0.0 {
            self.send_mouse_move(normalized_x, normalized_y);
        }

        if is_down {
            self.focus_target_window();
        }

        let flag = if is_down {
            mouse_button_down_flag(button)
        } else {
            mouse_button_up_flag(button)
        };
        let Some(flag) = flag else {
            return;
        };

        if send_mouse_input(flag, 0) > 0 {
            self.tracker.record_mouse_button(button, is_down);
        }
    }

    fn focus_target_window(&self) {
        if !self.is_target_window_valid() {
            return;
        }
        if let Some(source) = &self.target_source {
            set_foreground_window(hwnd(source.handle));
        }
    }

    fn send_mouse_wheel(&self, wheel_delta: i16, normalized_x: f32, normalized_y: f32) {
        if normalized_x >= 0.0 && normalized_y >= 0.0 {
            self.send_mouse_move(normalized_x, normalized_y);
        }
        // The reference casts the signed delta to u32 bit-wise.
        let wheel_data = u32::from_ne_bytes(i32::from(wheel_delta).to_ne_bytes());
        send_mouse_input(MOUSEEVENTF_WHEEL.0, wheel_data);
    }

    fn send_keyboard(&mut self, key_code: i32, is_down: bool) {
        if !is_valid_key_code(key_code) {
            return;
        }
        let Ok(virtual_key) = u16::try_from(key_code) else {
            return;
        };
        if send_key_input(virtual_key, is_down) > 0 {
            self.tracker.record_key(key_code, is_down);
        }
    }
}

impl Default for Win32InputSimulator {
    fn default() -> Self {
        Self::new()
    }
}

impl InputSimulatorService for Win32InputSimulator {
    fn simulate_input(&mut self, input: &RemoteInputMessage) {
        match input.event_type {
            InputEventType::MouseMove => {
                self.send_mouse_move(input.normalized_x, input.normalized_y);
            }
            InputEventType::MouseMoveRelative => send_mouse_move_relative(
                rounded_relative(input.normalized_x),
                rounded_relative(input.normalized_y),
            ),
            InputEventType::MouseDown => {
                self.send_mouse_button(input.button, true, (input.normalized_x, input.normalized_y));
            }
            InputEventType::MouseUp => {
                self.send_mouse_button(input.button, false, (input.normalized_x, input.normalized_y));
            }
            InputEventType::MouseWheel => {
                self.send_mouse_wheel(input.wheel_delta, input.normalized_x, input.normalized_y);
            }
            InputEventType::KeyDown => self.send_keyboard(input.key_code, true),
            InputEventType::KeyUp => self.send_keyboard(input.key_code, false),
            _ => {}
        }
    }

    fn set_target_source(&mut self, source: &CaptureSource) {
        self.target_source = Some(source.clone());
    }

    fn release_injected_inputs(&mut self) {
        let keys = self.tracker.pressed_keys_snapshot();
        let buttons = self.tracker.pressed_mouse_buttons_snapshot();
        if keys.is_empty() && buttons.is_empty() {
            return;
        }

        for virtual_key in keys.into_iter().filter_map(|k| u16::try_from(k).ok()) {
            send_key_input(virtual_key, false);
        }
        for flag in buttons.into_iter().filter_map(mouse_button_up_flag) {
            send_mouse_input(flag, 0);
        }
        self.tracker.reset();
    }
}

fn send_mouse_move_relative(dx: i32, dy: i32) {
    if dx == 0 && dy == 0 {
        return;
    }
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            mi: MOUSEINPUT {
                dx,
                dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input]);
}

fn send_mouse_input(flags: u32, mouse_data: u32) -> u32 {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: mouse_data,
                dwFlags: MOUSE_EVENT_FLAGS(flags),
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input])
}

fn send_key_input(virtual_key: u16, is_down: bool) -> u32 {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(virtual_key),
                wScan: 0,
                dwFlags: if is_down {
                    KEYBD_EVENT_FLAGS(0)
                } else {
                    KEYEVENTF_KEYUP
                },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input])
}

fn send_inputs(inputs: &[INPUT]) -> u32 {
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        SendInput(inputs, std::mem::size_of::<INPUT>() as i32)
    }
}

fn set_cursor_position(x: i32, y: i32) {
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        let _ = SetCursorPos(x, y);
    }
}

fn screen_size() -> (i32, i32) {
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    }
}

fn hwnd(handle: usize) -> HWND {
    let raw = isize::try_from(handle).unwrap_or(0);
    HWND(raw as *mut std::ffi::c_void)
}

fn client_rect(window: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        GetClientRect(window, &raw mut rect).ok()?;
    }
    Some(rect)
}

fn client_to_screen(window: HWND) -> Option<POINT> {
    let mut point = POINT::default();
    #[allow(unsafe_code)] // Win32 FFI
    let ok = unsafe { ClientToScreen(window, &raw mut point) }.as_bool();
    if ok { Some(point) } else { None }
}

fn set_foreground_window(window: HWND) {
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        let _ = SetForegroundWindow(window);
    }
}
