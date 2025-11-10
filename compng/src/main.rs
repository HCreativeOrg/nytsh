use nytsh::{
    compositor::{ButtonBasic, Compositor, CompositorRenderHandlers, Widget, Titlebar, CloseButton},
    display::{Display, FontWeight},
    util::window_handler::{WindowEvent, WindowHandler},
    window::CompositedWindow,
};
use std::sync::{Arc, Mutex};
use winapi::{shared::windef::HWND, um::winuser::{VK_ESCAPE, VK_SPACE}};

// Draggable titlebar widget
struct Titlebar {
    bounds: (u32, u32, u32, u32),
    label: String,
    window_hwnd: HWND,
    drag_start: Option<(i32, i32)>,
    window_start: Option<(i32, i32)>,
}

impl Titlebar {
    fn new(x: u32, y: u32, width: u32, height: u32, label: String, hwnd: HWND) -> Self {
        Titlebar {
            bounds: (x, y, width, height),
            label,
            window_hwnd: hwnd,
            drag_start: None,
            window_start: None,
        }
    }
}

impl Widget for Titlebar {
    fn render(&self, display: &Display) {
        display.draw_rounded_rect_filled(self.bounds.0, self.bounds.1, self.bounds.2, self.bounds.3, 8, (45, 45, 48));
        display.draw_text(&self.label, self.bounds.0 + 10, self.bounds.1 + 8, (220, 220, 220), 14, "Segoe UI", FontWeight::Normal);
    }

    fn handle_event(&mut self, msg: u32, _wparam: usize, lparam: isize) -> bool {
        match msg {
            winapi::um::winuser::WM_LBUTTONDOWN => {
                let x = (lparam & 0xFFFF) as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i32;
                self.drag_start = Some((x, y));
                
                unsafe {
                    let mut rect: winapi::shared::windef::RECT = std::mem::zeroed();
                    winapi::um::winuser::GetWindowRect(self.window_hwnd, &mut rect);
                    self.window_start = Some((rect.left, rect.top));
                }
                true
            }
            winapi::um::winuser::WM_MOUSEMOVE => {
                if let (Some((start_x, start_y)), Some((win_x, win_y))) = (self.drag_start, self.window_start) {
                    let x = (lparam & 0xFFFF) as i32;
                    let y = ((lparam >> 16) & 0xFFFF) as i32;
                    let dx = x - start_x;
                    let dy = y - start_y;
                    
                    unsafe {
                        winapi::um::winuser::SetWindowPos(
                            self.window_hwnd,
                            std::ptr::null_mut(),
                            win_x + dx,
                            win_y + dy,
                            0,
                            0,
                            winapi::um::winuser::SWP_NOSIZE | winapi::um::winuser::SWP_NOZORDER,
                        );
                    }
                    true
                } else {
                    false
                }
            }
            winapi::um::winuser::WM_LBUTTONUP => {
                self.drag_start = None;
                self.window_start = None;
                true
            }
            _ => false,
        }
    }

    fn bounds(&self) -> (u32, u32, u32, u32) {
        self.bounds
    }

    fn set_position(&mut self, x: u32, y: u32) {
        self.bounds.0 = x;
        self.bounds.1 = y;
    }
}

// Close button widget
struct CloseButton {
    bounds: (u32, u32, u32, u32),
    window_hwnd: winapi::shared::windef::HWND,
    hovered: bool,
}

impl CloseButton {
    fn new(x: u32, y: u32, hwnd: winapi::shared::windef::HWND) -> Self {
        CloseButton {
            bounds: (x, y, 30, 30),
            window_hwnd: hwnd,
            hovered: false,
        }
    }
}

impl Widget for CloseButton {
    fn render(&self, display: &Display) {
        let color = if self.hovered { (232, 17, 35) } else { (60, 60, 60) };
        display.draw_rounded_rect_filled(self.bounds.0, self.bounds.1, self.bounds.2, self.bounds.3, 5, color);
        
        // Draw X
        let cx = self.bounds.0 + self.bounds.2 / 2;
        let cy = self.bounds.1 + self.bounds.3 / 2;
        let offset = 6;
        display.draw_line(cx - offset, cy - offset, cx + offset, cy + offset, (255, 255, 255));
        display.draw_line(cx + offset, cy - offset, cx - offset, cy + offset, (255, 255, 255));
    }

    fn handle_event(&mut self, msg: u32, _wparam: usize, lparam: isize) -> bool {
        match msg {
            winapi::um::winuser::WM_LBUTTONDOWN => {
                unsafe {
                    winapi::um::winuser::PostMessageW(self.window_hwnd, winapi::um::winuser::WM_CLOSE, 0, 0);
                }
                true
            }
            winapi::um::winuser::WM_MOUSEMOVE => {
                let x = (lparam & 0xFFFF) as i32;
                let y = ((lparam >> 16) & 0xFFFF) as i32;
                let (bx, by, bw, bh) = self.bounds;
                self.hovered = x >= bx as i32 && x < (bx + bw) as i32 && y >= by as i32 && y < (by + bh) as i32;
                false
            }
            _ => false,
        }
    }

    fn bounds(&self) -> (u32, u32, u32, u32) {
        self.bounds
    }

    fn set_position(&mut self, x: u32, y: u32) {
        self.bounds.0 = x;
        self.bounds.1 = y;
    }
}

fn main() {
    let display = Display::new_spanned();
    let dims = display.dims;
    let mut compositor = Compositor::new(display.clone());

    let window_metadata: Arc<Mutex<Vec<(winapi::shared::windef::HWND, String)>>> = Arc::new(Mutex::new(vec![]));
    
    let metadata_clone = window_metadata.clone();
    WindowHandler::hook_new_window({
        let mut compositor = compositor.clone();
        move |event, dims, hwnd, hook| {
            match event {
                WindowEvent::Opened => {
                    let window = CompositedWindow::new(dims, hwnd, hook);
                    
                    let mut title = String::new();
                    unsafe {
                        let mut buffer = [0u16; 256];
                        let len = winapi::um::winuser::GetWindowTextW(hwnd, buffer.as_mut_ptr(), 256);
                        if len > 0 {
                            title = String::from_utf16_lossy(&buffer[..len as usize]);
                        }
                    }
                    
                    metadata_clone.lock().unwrap().push((hwnd, title));
                    compositor.add_window(window);
                }
                WindowEvent::Closed => {
                    metadata_clone.lock().unwrap().retain(|(h, _)| *h != hwnd);
                    compositor.remove_window(hwnd);
                }
                _ => {}
            }
        }
    });

    let toolbar_height = 40;
    
    let close_btn = ButtonBasic::new(dims.0 - 100, 5, 90, 30, "Exit", Box::new(|| {
        std::process::exit(0);
    }));
    compositor.add_widget(Box::new(close_btn));

    compositor.add_keybind(VK_SPACE as u32, Box::new(|| {
        unsafe {
            let cmd = widestring::U16CString::from_str("notepad.exe").unwrap();
            winapi::um::shellapi::ShellExecuteW(
                std::ptr::null_mut(),
                widestring::U16CString::from_str("open").unwrap().as_ptr(),
                cmd.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                winapi::um::winuser::SW_SHOW,
            );
        }
    }));

    compositor.add_keybind(VK_ESCAPE as u32, Box::new(|| {
        std::process::exit(0);
    }));

    compositor.start();
    display.on_top();

    compositor.render_loop(
        move |window, display| {
            let titlebar_height = 35;
            
            display.draw_shadow(
                window.x as u32,
                window.y as u32,
                window.width,
                window.height + titlebar_height,
                5,
                5,
                (20, 20, 20),
            );
            
            display.set_clip_rounded_rect(
                window.x as u32,
                window.y as u32,
                window.width,
                window.height + titlebar_height,
                8,
            );
            
            display.draw_rounded_rect_filled(
                window.x as u32,
                window.y as u32,
                window.width,
                titlebar_height,
                8,
                (45, 45, 48),
            );
            
            display.draw_rect_filled(
                window.x as u32,
                (window.y + titlebar_height as i32) as u32,
                window.width,
                window.height,
                (30, 30, 30),
            );
            
            let title = window_metadata.lock().unwrap()
                .iter()
                .find(|(h, _)| *h == window.hwnd)
                .map(|(_, t)| t.clone())
                .unwrap_or_else(|| "Window".to_string());
            
            display.draw_text(&title, window.x as u32 + 10, window.y as u32 + 8, (220, 220, 220), 14, "Segoe UI", FontWeight::Bold);
            
            let close_x = window.x as u32 + window.width - 35;
            let close_y = window.y as u32 + 3;
            display.draw_rounded_rect_filled(close_x, close_y, 30, 30, 5, (60, 60, 60));
            
            let cx = close_x + 15;
            let cy = close_y + 15;
            display.draw_line(cx - 6, cy - 6, cx + 6, cy + 6, (255, 255, 255));
            display.draw_line(cx + 6, cy - 6, cx - 6, cy + 6, (255, 255, 255));
            
            display.reset_clip();
        },
        CompositorRenderHandlers {
            pre: Some(Box::new(move |_compositor, display| {
                display.clear((0, 0, 0));
                
                display.draw_rect_filled(0, 0, dims.0, toolbar_height, (28, 28, 28));
                
                display.draw_text("Compositor", 10, 10, (200, 200, 200), 16, "Segoe UI", FontWeight::Bold);
                
                display.draw_line(0, toolbar_height, dims.0, toolbar_height, (60, 60, 60));
            })),
            post: None,
        },
    );
}
