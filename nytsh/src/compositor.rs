use std::collections::HashMap;

use winapi::{shared::windef::HWND, um::winuser::{CW_USEDEFAULT, CreateWindowExW, EnumDisplayMonitors, WS_OVERLAPPEDWINDOW, WS_OVERLAPPED, WS_POPUP, WS_VISIBLE, WNDPROC}};

use crate::{display::{Display, FontWeight}, util::window_handler::{WindowHandler, WindowEvent, Dims}, window::CompositedWindow};

pub trait Widget {
    fn render(&self, display: &Display);
    fn handle_event(&mut self, msg: u32, wparam: usize, lparam: isize) -> bool;
    fn bounds(&self) -> (u32, u32, u32, u32);
    fn set_position(&mut self, x: u32, y: u32);
    fn set_size(&mut self, width: u32, height: u32);
}

pub struct ButtonBasic {
    pub bounds: (u32, u32, u32, u32), // x, y, w, h
    pub label: String,
    pub bg_color: (u8, u8, u8),
    pub text_color: (u8, u8, u8),
    pub callback: Box<dyn Fn()>,
}

impl ButtonBasic {
    pub fn new(x: u32, y: u32, width: u32, height: u32, label: &str, callback: Box<dyn Fn()>) -> Self {
        ButtonBasic {
            bounds: (x, y, width, height),
            label: label.to_string(),
            bg_color: (60, 60, 60),
            text_color: (255, 255, 255),
            callback,
        }
    }
}

impl Widget for ButtonBasic {
    fn render(&self, display: &Display) {
        display.draw_rounded_rect_filled(self.bounds.0, self.bounds.1, self.bounds.2, self.bounds.3, 5, self.bg_color);
        let (text_width, text_height) = display.measure_text(&self.label, 14);
        let text_x = self.bounds.0 + (self.bounds.2 - text_width) / 2;
        let text_y = self.bounds.1 + (self.bounds.3 - text_height) / 2;
        display.draw_text(&self.label, text_x, text_y, self.text_color, 14, "Segoe UI", FontWeight::Normal);
    }

    fn handle_event(&mut self, msg: u32, _wparam: usize, _lparam: isize) -> bool {
        if msg == winapi::um::winuser::WM_LBUTTONDOWN {
            (self.callback)();
            true
        } else {
            false
        }
    }

    fn bounds(&self) -> (u32, u32, u32, u32) {
        self.bounds
    }

    fn set_position(&mut self, x: u32, y: u32) {
        self.bounds.0 = x;
        self.bounds.1 = y;
    }

    fn set_size(&mut self, width: u32, height: u32) {
        self.bounds.2 = width;
        self.bounds.3 = height;
    }
}

#[derive(Clone)]
struct PerWindowWidgets {
    titlebar: usize,
    close_button: usize,
}

#[derive(Clone)]
struct WindowEventData {
    event: WindowEvent,
    dims: Dims,
    hwnd: HWND,
    title: String,
}

type MyWndProc = unsafe extern "system" fn(winapi::shared::windef::HWND, u32, usize, isize) -> isize;

pub struct Compositor {
    pub display: Display,
    pub windows: Vec<CompositedWindow>,
    
    zindexes: HashMap<HWND, i32>,
    original_wndproc: Option<*const ()>,
    widgets: Vec<Box<dyn Widget>>,
    focused_widget: Option<usize>,
    keybinds: HashMap<u32, Box<dyn Fn()>>,
    sender: std::sync::mpsc::Sender<WindowEventData>,
    receiver: std::sync::mpsc::Receiver<WindowEventData>,
    per_window_widgets: HashMap<HWND, PerWindowWidgets>,
}

pub struct CompositorRenderHandlers {
    pub pre: Option<Box<dyn Fn(&Compositor, &Display)>>,
    pub post: Option<Box<dyn Fn(&Compositor, &Display)>>,
}

impl Compositor {
    pub fn new(display: Display) -> Self {
        let (sender, receiver) = std::sync::mpsc::channel();
        Compositor {
            display,
            windows: vec![],
            zindexes: HashMap::new(),
            original_wndproc: None,
            widgets: vec![],
            focused_widget: None,
            keybinds: HashMap::new(),
            sender,
            receiver,
            per_window_widgets: HashMap::new(),
        }
    }

    pub fn add_window(&mut self, window: CompositedWindow) {
        self.windows.push(window);
    }

    pub fn remove_window(&mut self, hwnd: HWND) {
        self.windows.retain(|w| w.hwnd != hwnd);
    }

    pub fn add_widget(&mut self, widget: Box<dyn Widget>) {
        self.widgets.push(widget);
    }

    pub fn add_keybind(&mut self, key: u32, callback: Box<dyn Fn()>) {
        self.keybinds.insert(key, callback);
    }

    pub fn start(&mut self) {
        self.display.open();
        self.display.on_top();
        unsafe {
            let original_ptr = winapi::um::winuser::GetWindowLongPtrW(self.display.window_handle.0, winapi::um::winuser::GWLP_WNDPROC);
            self.original_wndproc = Some(original_ptr as *const ());
            winapi::um::winuser::SetWindowLongPtrW(self.display.window_handle.0, winapi::um::winuser::GWLP_WNDPROC, custom_wndproc as isize);
            winapi::um::winuser::SetWindowLongPtrW(self.display.window_handle.0, winapi::um::winuser::GWLP_USERDATA, self as *mut _ as isize);
        }
        self.display.draw_rect(0, 0, 100, 100, (255, 0, 0));
        self.windows = WindowHandler::get_windows();
    }

    pub fn handle_message(&mut self, msg: u32, wparam: usize, lparam: isize) -> isize {
        match msg {
            winapi::um::winuser::WM_KEYDOWN => {
                if let Some(cb) = self.keybinds.get(&(wparam as u32)) {
                    cb();
                }
                0
            }
            winapi::um::winuser::WM_LBUTTONDOWN | winapi::um::winuser::WM_RBUTTONDOWN | winapi::um::winuser::WM_MBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i32;
                for (i, widget) in self.widgets.iter_mut().enumerate() {
                    let (wx, wy, ww, wh) = widget.bounds();
                    if x >= wx as i32 && x < (wx + ww) as i32 && y >= wy as i32 && y < (wy + wh) as i32 {
                        if widget.handle_event(msg, wparam, lparam) {
                            self.focused_widget = Some(i);
                            return 0;
                        }
                    }
                }
                self.focused_widget = None;
                0
            }
            winapi::um::winuser::WM_MOUSEMOVE => {
                if let Some(i) = self.focused_widget {
                    if self.widgets[i].handle_event(msg, wparam, lparam) {
                        return 0;
                    }
                }
                0
            }
            winapi::um::winuser::WM_LBUTTONUP => {
                if let Some(i) = self.focused_widget {
                    self.widgets[i].handle_event(msg, wparam, lparam);
                }
                0
            }
            winapi::um::winuser::WM_CHAR => {
                if let Some(i) = self.focused_widget {
                    if self.widgets[i].handle_event(msg, wparam, lparam) {
                        return 0;
                    }
                }
                0
            }
            winapi::um::winuser::WM_MOUSEWHEEL => {
                // Handle scroll if needed
                0
            }
            _ => 0
        }
    }

    pub fn focus_window(&mut self, hwnd: HWND) {
        let max_zindex = self.zindexes.values().max().unwrap_or(&0) + 1;
        if let Some(zindex) = self.zindexes.get_mut(&hwnd) {
            *zindex = max_zindex;
        } else {
            self.zindexes.insert(hwnd, max_zindex);
        }
    }

    pub fn get_zindex(&self, hwnd: HWND) -> i32 {
        *self.zindexes.get(&hwnd).unwrap_or(&0)
    }

    pub fn render_loop(&mut self, render_window: impl Fn(&CompositedWindow, &Display), handlers: CompositorRenderHandlers) {
        loop {
            if let Some(pre) = &handlers.pre {
                pre(self, &self.display);
            }
            for window in &self.windows {
                render_window(window, &self.display);
            }
            for widget in &self.widgets {
                widget.render(&self.display);
            }
            if let Some(post) = &handlers.post {
                post(self, &self.display);
            }
            std::thread::sleep(std::time::Duration::from_millis(16));
        }
    }
}

impl Clone for Compositor {
    fn clone(&self) -> Self {
        let (sender, receiver) = std::sync::mpsc::channel();
        Compositor {
            display: self.display.clone(),
            windows: self.windows.clone(),
            zindexes: self.zindexes.clone(),
            original_wndproc: self.original_wndproc,
            widgets: vec![],
            focused_widget: self.focused_widget,
            keybinds: HashMap::new(),
            sender,
            receiver,
            per_window_widgets: HashMap::new(),
        }
    }
}

unsafe extern "system" fn custom_wndproc(hwnd: winapi::shared::windef::HWND, msg: u32, wparam: usize, lparam: isize) -> isize {
    let compositor = unsafe { &mut *(winapi::um::winuser::GetWindowLongPtrW(hwnd, winapi::um::winuser::GWLP_USERDATA) as *mut Compositor) };
    let result = compositor.handle_message(msg, wparam, lparam);
    if result != 0 {
        return result;
    }
    let original_ptr = compositor.original_wndproc.unwrap();
    unsafe { std::mem::transmute::<*const (), MyWndProc>(original_ptr)(hwnd, msg, wparam, lparam) }
}