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

#[derive(Clone, Copy)]
struct NormalizedPoint {
    x: f32,
    y: f32,
}

impl NormalizedPoint {
    fn from_input(input: &RemoteInputMessage) -> Self {
        Self {
            x: input.normalized_x,
            y: input.normalized_y,
        }
    }

    fn is_non_negative(self) -> bool {
        self.x >= 0.0 && self.y >= 0.0
    }
}

#[derive(Clone, Copy)]
struct ScreenPoint {
    x: i32,
    y: i32,
}

#[derive(Clone, Copy)]
struct PixelDelta {
    dx: i32,
    dy: i32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PressState {
    Pressed,
    Released,
}

impl PressState {
    fn is_down(self) -> bool {
        self == Self::Pressed
    }
}

#[derive(Clone, Copy)]
struct MouseButtonAction {
    button: RemoteMouseButton,
    state: PressState,
    position: NormalizedPoint,
}

#[derive(Clone, Copy)]
struct MouseWheelAction {
    wheel_delta: i16,
    position: NormalizedPoint,
}

#[derive(Clone, Copy)]
struct KeyAction {
    key_code: i32,
    state: PressState,
}

#[derive(Clone, Copy)]
struct RawMouseInput {
    flags: MOUSE_EVENT_FLAGS,
    mouse_data: u32,
}

#[derive(Clone, Copy)]
struct RawKeyInput {
    virtual_key: VIRTUAL_KEY,
    state: PressState,
}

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

    fn send_mouse_move(&self, position: NormalizedPoint) {
        if self.try_send_mouse_move_to_window(position) {
            return;
        }
        if self.try_send_mouse_move_to_bounds(position) {
            return;
        }
        let (screen_width, screen_height) = screen_size();
        set_cursor_position(ScreenPoint {
            x: normalized_to_pixel(position.x, screen_width),
            y: normalized_to_pixel(position.y, screen_height),
        });
    }

    fn try_send_mouse_move_to_window(&self, position: NormalizedPoint) -> bool {
        if !self.is_target_window_valid() {
            return false;
        }
        let Some(source) = &self.target_source else {
            return false;
        };
        let window = hwnd_from_source(source);
        let (Some(client_rect), Some(origin)) = (client_rect(window), client_to_screen(window))
        else {
            return false;
        };

        let width = client_rect.right - client_rect.left;
        let height = client_rect.bottom - client_rect.top;
        set_cursor_position(ScreenPoint {
            x: origin.x + normalized_to_pixel(position.x, width),
            y: origin.y + normalized_to_pixel(position.y, height),
        });
        true
    }

    fn try_send_mouse_move_to_bounds(&self, position: NormalizedPoint) -> bool {
        if !self.is_target_bounds_valid() {
            return false;
        }
        let Some(source) = &self.target_source else {
            return false;
        };
        set_cursor_position(ScreenPoint {
            x: source.x + normalized_to_pixel(position.x, source.width),
            y: source.y + normalized_to_pixel(position.y, source.height),
        });
        true
    }

    fn send_mouse_button(&mut self, action: MouseButtonAction) {
        if action.position.is_non_negative() {
            self.send_mouse_move(action.position);
        }

        let is_down = action.state.is_down();
        if is_down {
            self.focus_target_window();
        }

        let flag = if is_down {
            mouse_button_down_flag(action.button)
        } else {
            mouse_button_up_flag(action.button)
        };
        let Some(flag) = flag else {
            return;
        };

        let raw = RawMouseInput {
            flags: MOUSE_EVENT_FLAGS(flag),
            mouse_data: 0,
        };
        if send_mouse_input(raw) > 0 {
            self.tracker.record_mouse_button(action.button, is_down);
        }
    }

    fn focus_target_window(&self) {
        if !self.is_target_window_valid() {
            return;
        }
        if let Some(source) = &self.target_source {
            set_foreground_window(hwnd_from_source(source));
        }
    }

    fn send_mouse_wheel(&self, action: MouseWheelAction) {
        if action.position.is_non_negative() {
            self.send_mouse_move(action.position);
        }
        // The reference casts the signed delta to u32 bit-wise.
        let wheel_data = u32::from_ne_bytes(i32::from(action.wheel_delta).to_ne_bytes());
        send_mouse_input(RawMouseInput {
            flags: MOUSEEVENTF_WHEEL,
            mouse_data: wheel_data,
        });
    }

    fn send_keyboard(&mut self, action: KeyAction) {
        if !is_valid_key_code(action.key_code) {
            return;
        }
        let Ok(virtual_key) = u16::try_from(action.key_code) else {
            return;
        };
        let raw = RawKeyInput {
            virtual_key: VIRTUAL_KEY(virtual_key),
            state: action.state,
        };
        if send_key_input(raw) > 0 {
            self.tracker
                .record_key(action.key_code, action.state.is_down());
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
        let position = NormalizedPoint::from_input(input);
        match input.event_type {
            InputEventType::MouseMove => self.send_mouse_move(position),
            InputEventType::MouseMoveRelative => send_mouse_move_relative(PixelDelta {
                dx: rounded_relative(input.normalized_x),
                dy: rounded_relative(input.normalized_y),
            }),
            InputEventType::MouseDown => self.send_mouse_button(MouseButtonAction {
                button: input.button,
                state: PressState::Pressed,
                position,
            }),
            InputEventType::MouseUp => self.send_mouse_button(MouseButtonAction {
                button: input.button,
                state: PressState::Released,
                position,
            }),
            InputEventType::MouseWheel => self.send_mouse_wheel(MouseWheelAction {
                wheel_delta: input.wheel_delta,
                position,
            }),
            InputEventType::KeyDown => self.send_keyboard(KeyAction {
                key_code: input.key_code,
                state: PressState::Pressed,
            }),
            InputEventType::KeyUp => self.send_keyboard(KeyAction {
                key_code: input.key_code,
                state: PressState::Released,
            }),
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
            send_key_input(RawKeyInput {
                virtual_key: VIRTUAL_KEY(virtual_key),
                state: PressState::Released,
            });
        }
        for flag in buttons.into_iter().filter_map(mouse_button_up_flag) {
            send_mouse_input(RawMouseInput {
                flags: MOUSE_EVENT_FLAGS(flag),
                mouse_data: 0,
            });
        }
        self.tracker.reset();
    }
}

fn send_mouse_move_relative(delta: PixelDelta) {
    if delta.dx == 0 && delta.dy == 0 {
        return;
    }
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            mi: MOUSEINPUT {
                dx: delta.dx,
                dy: delta.dy,
                mouseData: 0,
                dwFlags: MOUSEEVENTF_MOVE,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input]);
}

fn send_mouse_input(event: RawMouseInput) -> u32 {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            mi: MOUSEINPUT {
                dx: 0,
                dy: 0,
                mouseData: event.mouse_data,
                dwFlags: event.flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    send_inputs(&[input])
}

fn send_key_input(event: RawKeyInput) -> u32 {
    let input = INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: windows::Win32::UI::Input::KeyboardAndMouse::INPUT_0 {
            ki: KEYBDINPUT {
                wVk: event.virtual_key,
                wScan: 0,
                dwFlags: if event.state.is_down() {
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

fn set_cursor_position(point: ScreenPoint) {
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        let _ = SetCursorPos(point.x, point.y);
    }
}

fn screen_size() -> (i32, i32) {
    #[allow(unsafe_code)] // Win32 FFI
    unsafe {
        (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
    }
}

fn hwnd_from_source(source: &CaptureSource) -> HWND {
    let raw = isize::try_from(source.handle).unwrap_or(0);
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
