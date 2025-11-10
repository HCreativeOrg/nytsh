use winapi::{
    shared::windef::{HWND, POINT, RECT},
    um::winuser::{CW_USEDEFAULT, CreateWindowExW, EnumDisplayMonitors, WS_POPUP, WS_VISIBLE, GetDC, FillRect, SetLayeredWindowAttributes, LWA_COLORKEY, WS_EX_LAYERED, WS_EX_TOPMOST, WS_EX_TOOLWINDOW},
    um::wingdi::{*, CreateRectRgn, CreateRoundRectRgn, SelectClipRgn, DeleteObject as DeleteGDIObject},
};

use crate::util::types::Vec2D;

#[derive(Clone)]
pub enum DisplayType {
    Single,
    Spanned,
}

pub struct Display {
    pub window_handle: SafeHWND,
    pub display_type: DisplayType,
    pub dims: Vec2D,
    pub monitor_dims: Vec<(String, Vec2D)>,
    cached_dc: Option<winapi::shared::windef::HDC>,
    sender: std::sync::mpsc::Sender<Box<dyn FnOnce(&Display) + Send>>,
    mem_dc: Option<winapi::shared::windef::HDC>,
    bitmap: Option<winapi::shared::windef::HBITMAP>,
}

#[derive(Clone, Copy)]
pub struct SafeHWND(pub HWND);

unsafe impl Send for SafeHWND {}

impl Clone for Display {
    fn clone(&self) -> Self {
        Display {
            window_handle: self.window_handle,
            display_type: self.display_type.clone(),
            dims: self.dims,
            cached_dc: None,
            sender: self.sender.clone(),
            monitor_dims: self.monitor_dims.clone(),
            mem_dc: None,
            bitmap: None,
        }
    }
}

pub enum FontWeight {
    Normal,
    Bold,
}

impl Display {
    pub fn new_single(width: u32, height: u32) -> Self {
        Display {
            window_handle: SafeHWND(std::ptr::null_mut()),
            display_type: DisplayType::Single,
            dims: (width, height),
            monitor_dims: vec![],
            cached_dc: None,
            sender: std::sync::mpsc::channel::<Box<dyn FnOnce(&Display) + Send>>().0,
            mem_dc: None,
            bitmap: None,
        }
    }

    pub fn new_spanned() -> Self {
        let total_width = 0;
        let total_height = 0;
        let monitor_dims: Vec<(String, Vec2D)> = vec![];
        unsafe extern "system" fn monitor_enum_proc(
            _hmonitor: winapi::shared::windef::HMONITOR,
            _hdc: winapi::shared::windef::HDC,
            _lprect: *mut winapi::shared::windef::RECT,
            lparam: isize,
        ) -> i32 {
            let (size, monitor_dims) = unsafe {
                let data = &mut *(lparam as *mut (u32, u32, &mut Vec<(String, Vec2D)>));
                (&mut data.0, &mut data.2)
            };
            let (width, height) = unsafe {
                let mut mi: winapi::um::winuser::MONITORINFOEXW =
                    std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<winapi::um::winuser::MONITORINFOEXW>()
                    as u32;
                winapi::um::winuser::GetMonitorInfoW(_hmonitor, &mut mi as *mut _ as *mut _);
                let rect = mi.rcMonitor;
                (
                    (rect.right - rect.left) as u32,
                    (rect.bottom - rect.top) as u32,
                )
            };
            let monitor_name = unsafe {
                let mut mi: winapi::um::winuser::MONITORINFOEXW =
                    std::mem::zeroed();
                mi.cbSize = std::mem::size_of::<winapi::um::winuser::MONITORINFOEXW>()
                    as u32;
                winapi::um::winuser::GetMonitorInfoW(_hmonitor, &mut mi as *mut _ as *mut _);
                let name_wide = &mi.szDevice;
                let len = name_wide.iter().position(|&c| c == 0).unwrap_or(name_wide.len());
                String::from_utf16_lossy(&name_wide[..len])
            };
            monitor_dims.push((monitor_name, (width, height)));
            *size += width;
            if height > unsafe { (*(lparam as *mut (u32, u32, &mut Vec<(String, Vec2D)>))).1 } {
                unsafe { (*(lparam as *mut (u32, u32, &mut Vec<(String, Vec2D)>))).1 = height; }
            }
            1
        }
        unsafe {
            EnumDisplayMonitors(
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                Some(monitor_enum_proc),
                &mut (total_width, total_height) as *mut _ as isize,
            );
        }

        Display {
            window_handle: SafeHWND(std::ptr::null_mut()),
            display_type: DisplayType::Spanned,
            dims: (total_width, total_height),
            monitor_dims: monitor_dims,
            cached_dc: None,
            sender: std::sync::mpsc::channel::<Box<dyn FnOnce(&Display) + Send>>().0,
            mem_dc: None,
            bitmap: None,
        }
    }

    pub fn open(&mut self) {
        unsafe {
            self.window_handle = SafeHWND(CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                widestring::U16CString::from_str("NYTSHDisplay").unwrap().as_ptr(),
                widestring::U16CString::from_str("Display Server").unwrap().as_ptr(),
                WS_POPUP | WS_VISIBLE,
                CW_USEDEFAULT,
                CW_USEDEFAULT,
                self.dims.0 as i32,
                self.dims.1 as i32,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            ));
            winapi::um::winuser::ShowWindow(self.window_handle.0, winapi::um::winuser::SW_SHOW);
            SetLayeredWindowAttributes(self.window_handle.0, RGB(0, 0, 0), 255, LWA_COLORKEY);
            winapi::um::winuser::SetForegroundWindow(self.window_handle.0);
            let dc = GetDC(self.window_handle.0);
            self.cached_dc = Some(dc);
            self.mem_dc = Some(CreateCompatibleDC(dc));
            self.bitmap = Some(CreateCompatibleBitmap(dc, self.dims.0 as i32, self.dims.1 as i32));
            SelectObject(self.mem_dc.unwrap(), self.bitmap.unwrap() as *mut winapi::ctypes::c_void);
        }
    }

    pub fn get_sender(&self) -> Option<std::sync::mpsc::Sender<Box<dyn FnOnce(&Display) + Send>>> {
        Some(self.sender.clone())
    }

    pub fn on_top(&self) {
        unsafe {
            winapi::um::winuser::SetWindowPos(
                self.window_handle.0,
                winapi::um::winuser::HWND_TOPMOST,
                0,
                0,
                0,
                0,
                winapi::um::winuser::SWP_NOMOVE | winapi::um::winuser::SWP_NOSIZE,
            );
        }
    }

    pub fn get_region(&self, x: u32, y: u32, width: u32, height: u32) -> Vec<u8> {
        if width == 0 || height == 0 {
            return vec![];
        }
        unsafe {
            let dc = self.cached_dc.unwrap();
            let mem_dc = CreateCompatibleDC(dc);
            let bitmap = CreateCompatibleBitmap(dc, width as i32, height as i32);
            let old_bitmap = SelectObject(mem_dc, bitmap as *mut winapi::ctypes::c_void);
            BitBlt(mem_dc, 0, 0, width as i32, height as i32, dc, x as i32, y as i32, SRCCOPY);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width as i32;
            bmi.bmiHeader.biHeight = -(height as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            let mut buffer = vec![0u8; (width * height * 4) as usize];
            GetDIBits(mem_dc, bitmap, 0, height, buffer.as_mut_ptr() as *mut _, &mut bmi, DIB_RGB_COLORS);
            SelectObject(mem_dc, old_bitmap);
            DeleteObject(bitmap as *mut winapi::ctypes::c_void);
            DeleteDC(mem_dc);
            buffer
        }
    }

    pub fn draw_image_stretch(&self, image_data: &[u8]) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = self.dims.0 as i32;
            bmi.bmiHeader.biHeight = -(self.dims.1 as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            StretchDIBits(dc, 0, 0, self.dims.0 as i32, self.dims.1 as i32, 0, 0, self.dims.0 as i32, self.dims.1 as i32, image_data.as_ptr() as *const _, &bmi, DIB_RGB_COLORS, SRCCOPY);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_image_at(&self, image_data: &[u8], x: u32, y: u32, width: u32, height: u32) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = width as i32;
            bmi.bmiHeader.biHeight = -(height as i32);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            StretchDIBits(dc, x as i32, y as i32, width as i32, height as i32, 0, 0, width as i32, height as i32, image_data.as_ptr() as *const _, &bmi, DIB_RGB_COLORS, SRCCOPY);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_rect(&self, x: u32, y: u32, width: u32, height: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let pen = CreatePen(PS_SOLID.try_into().unwrap(), 1, RGB(color.0, color.1, color.2));
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            let brush = GetStockObject(NULL_BRUSH.try_into().unwrap());
            let old_brush = SelectObject(dc, brush);
            Rectangle(dc, x as i32, y as i32, (x + width) as i32, (y + height) as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(pen as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_rect_filled(&self, x: u32, y: u32, width: u32, height: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let brush = CreateSolidBrush(RGB(color.0, color.1, color.2));
            let rect = RECT { left: x as i32, top: y as i32, right: (x + width) as i32, bottom: (y + height) as i32 };
            FillRect(dc, &rect, brush);
            DeleteObject(brush as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_circle(&self, x: u32, y: u32, radius: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let pen = CreatePen(PS_SOLID.try_into().unwrap(), 1, RGB(color.0, color.1, color.2));
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            let brush = GetStockObject(NULL_BRUSH.try_into().unwrap());
            let old_brush = SelectObject(dc, brush);
            Ellipse(dc, (x - radius) as i32, (y - radius) as i32, (x + radius) as i32, (y + radius) as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(pen as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_circle_filled(&self, x: u32, y: u32, radius: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let brush = CreateSolidBrush(RGB(color.0, color.1, color.2));
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            let pen = GetStockObject(NULL_PEN.try_into().unwrap());
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            Ellipse(dc, (x - radius) as i32, (y - radius) as i32, (x + radius) as i32, (y + radius) as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(brush as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_ellipse_filled(&self, x: u32, y: u32, width: u32, height: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let brush = CreateSolidBrush(RGB(color.0, color.1, color.2));
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            let pen = GetStockObject(NULL_PEN.try_into().unwrap());
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            Ellipse(dc, x as i32, y as i32, (x + width) as i32, (y + height) as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(brush as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_polygon(&self, points: &[(u32, u32)], color: (u8, u8, u8)) {
        if points.len() < 2 { return; }
        unsafe {
            let dc = self.mem_dc.unwrap();
            let pen = CreatePen(PS_SOLID.try_into().unwrap(), 1, RGB(color.0, color.1, color.2));
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            let brush = GetStockObject(NULL_BRUSH.try_into().unwrap());
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            let pts: Vec<POINT> = points.iter().map(|&(px, py)| POINT { x: px as i32, y: py as i32 }).collect();
            Polygon(dc, pts.as_ptr(), pts.len() as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(pen as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_polygon_filled(&self, points: &[(u32, u32)], color: (u8, u8, u8)) {
        if points.len() < 2 { return; }
        unsafe {
            let dc = self.mem_dc.unwrap();
            let brush = CreateSolidBrush(RGB(color.0, color.1, color.2));
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            let pen = GetStockObject(NULL_PEN.try_into().unwrap());
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            let pts: Vec<POINT> = points.iter().map(|&(px, py)| POINT { x: px as i32, y: py as i32 }).collect();
            Polygon(dc, pts.as_ptr(), pts.len() as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(brush as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_line(&self, x1: u32, y1: u32, x2: u32, y2: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let pen = CreatePen(PS_SOLID.try_into().unwrap(), 1, RGB(color.0, color.1, color.2));
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            MoveToEx(dc, x1 as i32, y1 as i32, std::ptr::null_mut());
            LineTo(dc, x2 as i32, y2 as i32);
            SelectObject(dc, old_pen);
            DeleteObject(pen as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_arc(&self, x: u32, y: u32, radius: u32, start_angle: f32, end_angle: f32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let pen = CreatePen(PS_SOLID.try_into().unwrap(), 1, RGB(color.0, color.1, color.2));
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            let brush = GetStockObject(NULL_BRUSH.try_into().unwrap());
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            let left = (x - radius) as i32;
            let top = (y - radius) as i32;
            let right = (x + radius) as i32;
            let bottom = (y + radius) as i32;
            let start_x = (x as f32 + radius as f32 * start_angle.to_radians().cos()) as i32;
            let start_y = (y as f32 + radius as f32 * start_angle.to_radians().sin()) as i32;
            let end_x = (x as f32 + radius as f32 * end_angle.to_radians().cos()) as i32;
            let end_y = (y as f32 + radius as f32 * end_angle.to_radians().sin()) as i32;
            Arc(dc, left, top, right, bottom, start_x, start_y, end_x, end_y);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(pen as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_arc_filled(&self, x: u32, y: u32, radius: u32, start_angle: f32, end_angle: f32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let brush = CreateSolidBrush(RGB(color.0, color.1, color.2));
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            let pen = GetStockObject(NULL_PEN.try_into().unwrap());
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            let left = (x - radius) as i32;
            let top = (y - radius) as i32;
            let right = (x + radius) as i32;
            let bottom = (y + radius) as i32;
            let start_x = (x as f32 + radius as f32 * start_angle.to_radians().cos()) as i32;
            let start_y = (y as f32 + radius as f32 * start_angle.to_radians().sin()) as i32;
            let end_x = (x as f32 + radius as f32 * end_angle.to_radians().cos()) as i32;
            let end_y = (y as f32 + radius as f32 * end_angle.to_radians().sin()) as i32;
            Pie(dc, left, top, right, bottom, start_x, start_y, end_x, end_y);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(brush as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_rounded_rect_filled(&self, x: u32, y: u32, width: u32, height: u32, radius: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let brush = CreateSolidBrush(RGB(color.0, color.1, color.2));
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            let pen = GetStockObject(NULL_PEN.try_into().unwrap());
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            RoundRect(dc, x as i32, y as i32, (x + width) as i32, (y + height) as i32, radius as i32, radius as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(brush as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_rounded_rect(&self, x: u32, y: u32, width: u32, height: u32, radius: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let pen = CreatePen(PS_SOLID.try_into().unwrap(), 1, RGB(color.0, color.1, color.2));
            let old_pen = SelectObject(dc, pen as *mut winapi::ctypes::c_void);
            let brush = GetStockObject(NULL_BRUSH.try_into().unwrap());
            let old_brush = SelectObject(dc, brush as *mut winapi::ctypes::c_void);
            RoundRect(dc, x as i32, y as i32, (x + width) as i32, (y + height) as i32, radius as i32, radius as i32);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            DeleteObject(pen as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_pixel(&self, x: u32, y: u32, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            SetPixel(dc, x as i32, y as i32, RGB(color.0, color.1, color.2));
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn draw_text(&self, text: &str, x: u32, y: u32, color: (u8, u8, u8), size: u32, name: &str, weight: FontWeight) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            SetBkMode(dc, TRANSPARENT.try_into().unwrap());
            SetTextColor(dc, RGB(color.0, color.1, color.2));
            
            let font = CreateFontW(
                size as i32,
                0,
                0,
                0,
                match weight {
                    FontWeight::Normal => 400,
                    FontWeight::Bold => 700,
                },
                0,
                0,
                0,
                1, // DEFAULT_CHARSET
                0,
                0,
                0,
                0,
                widestring::U16CString::from_str(name).unwrap().as_ptr(),
            );
            let old_font = SelectObject(dc, font as *mut winapi::ctypes::c_void);
            
            let text_wide = widestring::U16CString::from_str(text).unwrap();
            TextOutW(dc, x as i32, y as i32, text_wide.as_ptr(), text_wide.len() as i32);
            
            SelectObject(dc, old_font);
            DeleteObject(font as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }

    pub fn measure_text(&self, text: &str, size: u32) -> (u32, u32) {
        unsafe {
            let dc = self.mem_dc.unwrap_or(self.cached_dc.unwrap());
            
            let font = CreateFontW(
                size as i32,
                0,
                0,
                0,
                400,
                0,
                0,
                0,
                1,
                0,
                0,
                0,
                0,
                widestring::U16CString::from_str("Segoe UI").unwrap().as_ptr(),
            );
            let old_font = SelectObject(dc, font as *mut winapi::ctypes::c_void);
            
            let text_wide = widestring::U16CString::from_str(text).unwrap();
            let mut size_struct: winapi::shared::windef::SIZE = std::mem::zeroed();
            GetTextExtentPoint32W(dc, text_wide.as_ptr(), text_wide.len() as i32, &mut size_struct);
            
            SelectObject(dc, old_font);
            DeleteObject(font as *mut winapi::ctypes::c_void);
            
            (size_struct.cx as u32, size_struct.cy as u32)
        }
    }

    pub fn draw_blur(&self, x: u32, y: u32, width: u32, height: u32, radius: u32) {
        if radius == 0 || width == 0 || height == 0 { return; }
        let pixels = self.get_region(x, y, width, height);
        if pixels.is_empty() { return; }
        let mut blurred = vec![0u8; pixels.len()];
        let w = width as usize;
        let h = height as usize;
        let r = radius as i32;
        for i in 0..h {
            for j in 0..w {
                let mut r_sum = 0u32;
                let mut g_sum = 0u32;
                let mut b_sum = 0u32;
                let mut count = 0u32;
                for di in -r..=r {
                    for dj in -r..=r {
                        let ni = i as i32 + di;
                        let nj = j as i32 + dj;
                        if ni >= 0 && ni < h as i32 && nj >= 0 && nj < w as i32 {
                            let idx = (ni as usize * w + nj as usize) * 4;
                            b_sum += pixels[idx] as u32;
                            g_sum += pixels[idx+1] as u32;
                            r_sum += pixels[idx+2] as u32;
                            count += 1;
                        }
                    }
                }
                let idx = (i * w + j) * 4;
                blurred[idx] = (b_sum / count) as u8;
                blurred[idx+1] = (g_sum / count) as u8;
                blurred[idx+2] = (r_sum / count) as u8;
                blurred[idx+3] = pixels[idx+3];
            }
        }
        self.draw_image_at(&blurred, x, y, width, height);
    }

    pub fn blur_image(image_data: &mut [u8], width: u32, height: u32, radius: u32) {
        if radius == 0 || width == 0 || height == 0 { return; }
        let original = image_data.to_vec();
        let w = width as usize;
        let h = height as usize;
        let r = radius as i32;
        for i in 0..h {
            for j in 0..w {
                let mut r_sum = 0u32;
                let mut g_sum = 0u32;
                let mut b_sum = 0u32;
                let mut a_sum = 0u32;
                let mut count = 0u32;
                for di in -r..=r {
                    for dj in -r..=r {
                        let ni = i as i32 + di;
                        let nj = j as i32 + dj;
                        if ni >= 0 && ni < h as i32 && nj >= 0 && nj < w as i32 {
                            let idx = (ni as usize * w + nj as usize) * 4;
                            b_sum += original[idx] as u32;
                            g_sum += original[idx+1] as u32;
                            r_sum += original[idx+2] as u32;
                            a_sum += original[idx+3] as u32;
                            count += 1;
                        }
                    }
                }
                let idx = (i * w + j) * 4;
                image_data[idx] = (b_sum / count) as u8;
                image_data[idx+1] = (g_sum / count) as u8;
                image_data[idx+2] = (r_sum / count) as u8;
                image_data[idx+3] = (a_sum / count) as u8;
            }
        }
    }

    pub fn draw_shadow(&self, x: u32, y: u32, width: u32, height: u32, offset_x: i32, offset_y: i32, color: (u8, u8, u8)) {
        // Draw the shadow shape offset
        let shadow_x = (x as i32 + offset_x) as u32;
        let shadow_y = (y as i32 + offset_y) as u32;
        self.draw_rect_filled(shadow_x, shadow_y, width, height, color);
        // Blur the shadow region
        let mut shadow_pixels = self.get_region(shadow_x, shadow_y, width, height);
        Self::blur_image(&mut shadow_pixels, width, height, 3); // blur radius 3
        self.draw_image_at(&shadow_pixels, shadow_x, shadow_y, width, height);
    }

    pub fn draw_rounded_rect_blur(&self, x: u32, y: u32, width: u32, height: u32, radius: u32, blur_radius: u32, color: (u8, u8, u8)) {
        self.draw_rounded_rect_filled(x, y, width, height, radius, color);
        let mut pixels = self.get_region(x, y, width, height);
        Self::blur_image(&mut pixels, width, height, blur_radius);
        self.draw_image_at(&pixels, x, y, width, height);
    }

    pub fn set_clip_rect(&self, x: u32, y: u32, width: u32, height: u32) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let rgn = CreateRectRgn(x as i32, y as i32, (x + width) as i32, (y + height) as i32);
            SelectClipRgn(dc, rgn);
            DeleteGDIObject(rgn as *mut winapi::ctypes::c_void);
        }
    }

    pub fn set_clip_rounded_rect(&self, x: u32, y: u32, width: u32, height: u32, radius: u32) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let rgn = CreateRoundRectRgn(x as i32, y as i32, (x + width) as i32, (y + height) as i32, radius as i32, radius as i32);
            SelectClipRgn(dc, rgn);
            DeleteGDIObject(rgn as *mut winapi::ctypes::c_void);
        }
    }

    pub fn reset_clip(&self) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            SelectClipRgn(dc, std::ptr::null_mut());
        }
    }

    pub fn clear(&self, color: (u8, u8, u8)) {
        unsafe {
            let dc = self.mem_dc.unwrap();
            let brush = CreateSolidBrush(RGB(color.0, color.1, color.2));
            let rect = RECT { left: 0, top: 0, right: self.dims.0 as i32, bottom: self.dims.1 as i32 };
            FillRect(dc, &rect, brush);
            DeleteObject(brush as *mut winapi::ctypes::c_void);
            BitBlt(self.cached_dc.unwrap(), 0, 0, self.dims.0 as i32, self.dims.1 as i32, dc, 0, 0, SRCCOPY);
        }
    }
}