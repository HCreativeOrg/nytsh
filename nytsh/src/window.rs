use winapi::{shared::windef::{HWINEVENTHOOK__, HWND, HWND__}, um::{wingdi::BITMAPINFO, winuser::{SetWinEventHook, SetWindowPos}}};

use crate::util::{streamer::{CaptureHandle, StreamHandle, try_stream_window}, window_handler::Dims};

fn rgba8_to_bgra8(data: &mut [u8]) -> Vec<u8> {
    let mut buff = Vec::with_capacity(data.len());
    for chunk in data.chunks_exact_mut(4) {
        let r = chunk[0];
        let g = chunk[1];
        let b = chunk[2];
        let a = chunk[3];
        chunk[0] = b;
        chunk[1] = g;
        chunk[2] = r;
        chunk[3] = a;
        buff.extend_from_slice(&chunk[0..4]);
    }
    buff
}

fn rgba16f_to_bgra8(data: &mut [u8]) -> Vec<u8> {
    let mut buff = Vec::with_capacity(data.len() / 2);
    for chunk in data.chunks_exact_mut(8) {
        let r = half::f16::from_bits(u16::from_be_bytes([chunk[0], chunk[1]])).to_f32();
        let g = half::f16::from_bits(u16::from_be_bytes([chunk[2], chunk[3]])).to_f32();
        let b = half::f16::from_bits(u16::from_be_bytes([chunk[4], chunk[5]])).to_f32();
        let a = half::f16::from_bits(u16::from_be_bytes([chunk[6], chunk[7]])).to_f32();
        let bgra = [
            (b.clamp(0.0, 1.0) * 255.0) as u8,
            (g.clamp(0.0, 1.0) * 255.0) as u8,
            (r.clamp(0.0, 1.0) * 255.0) as u8,
            (a.clamp(0.0, 1.0) * 255.0) as u8,
        ];
        buff.extend_from_slice(&bgra);
    }
    buff
}

#[derive(Clone, Copy)]
pub struct CompositedWindow {
    pub hwnd: HWND,
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
    pub mem_dc: Option<winapi::shared::windef::HDC>,
}

impl CompositedWindow {
    pub fn new(dims: Dims, hwnd: HWND, hook: *mut HWINEVENTHOOK__) -> Self {
        unsafe extern "system" fn on_close_proc(
            _hook: *mut HWINEVENTHOOK__,
            _event: u32,
            _hwnd: *mut HWND__,
            _id_object: i32,
            _id_child: i32,
            _event_thread: u32,
            _event_time: u32,
        ) {
            unsafe {
                winapi::um::winuser::SetWindowLongPtrW(_hwnd as HWND, 0, 0);
                winapi::um::winuser::UnhookWinEvent(_hook as _);
            }
        }

        unsafe {
            winapi::um::winuser::SetWindowLongPtrW(
                hwnd,
                0,
                hook as isize,
            );
            winapi::um::winuser::SetWindowLongPtrW(
                hwnd,
                winapi::um::winuser::GWLP_WNDPROC,
                on_close_proc as isize,
            );
        }

        CompositedWindow {
            hwnd: hwnd,
            x: dims.left,
            y: dims.top,
            width: dims.width,
            height: dims.height,
            mem_dc: None,
        }
    }

    pub fn offscreen_window(&self) -> Result<HWND, Box<dyn std::error::Error>> {
        unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                -32000,
                -32000,
                self.width as i32,
                self.height as i32,
                winapi::um::winuser::SWP_NOZORDER | winapi::um::winuser::SWP_NOACTIVATE,
            );
        }
        
        Ok(self.hwnd)
    }

    pub fn restore_window(&self) -> Result<HWND, Box<dyn std::error::Error>> {
        unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                self.x,
                self.y,
                self.width as i32,
                self.height as i32,
                winapi::um::winuser::SWP_NOZORDER | winapi::um::winuser::SWP_NOACTIVATE,
            );
        }
        
        Ok(self.hwnd)
    }

    pub fn client_area(&self) -> Result<Dims, Box<dyn std::error::Error>> {
        let mut rect: winapi::shared::windef::RECT = unsafe { std::mem::zeroed() };
        unsafe {
            winapi::um::winuser::GetClientRect(self.hwnd, &mut rect);
        }
        Ok(Dims {
            left: rect.left,
            top: rect.top,
            width: (rect.right - rect.left) as u32,
            height: (rect.bottom - rect.top) as u32,
        })
    }

    pub fn server_reposition(&self, x: i32, y: i32) -> Result<(), Box<dyn std::error::Error>> {
        unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                x,
                y,
                self.width as i32,
                self.height as i32,
                winapi::um::winuser::SWP_NOZORDER | winapi::um::winuser::SWP_NOACTIVATE,
            );
        }
        Ok(())
    }

    pub fn server_resize(&self, width: u32, height: u32) -> Result<(), Box<dyn std::error::Error>> {
        unsafe {
            SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                self.x,
                self.y,
                width as i32,
                height as i32,
                winapi::um::winuser::SWP_NOZORDER | winapi::um::winuser::SWP_NOACTIVATE,
            );
        }
        Ok(())
    }

    pub fn client_reposition(&mut self, x: i32, y: i32) {
        self.x = x;
        self.y = y;
    }

    pub fn client_resize(&mut self, width: u32, height: u32) {
        self.width = width;
        self.height = height;
    }

    pub fn stream(&self, on_frame: impl FnMut(&[u8]) + Send + 'static) -> Result<Box<dyn StreamHandle>, Box<dyn std::error::Error>> {
        self.offscreen_window()?;
        try_stream_window(self.hwnd, on_frame)
    }

    pub fn on_close(&self, callback: impl FnOnce() + Send + 'static) {
        let hwnd = self.hwnd;
        unsafe extern "system" fn event_hook_proc(
            _hook: winapi::shared::windef::HWINEVENTHOOK,
            _event: u32,
            hwnd: HWND,
            _id_object: i32,
            _id_child: i32,
            _event_thread: u32,
            _event_time: u32,
        ) {
            let callback_ptr = unsafe {
                winapi::um::winuser::GetWindowLongPtrW(hwnd, winapi::um::winuser::GWLP_USERDATA)
            } as *mut Box<dyn FnOnce() + Send>;
            if !callback_ptr.is_null() {
                let callback = unsafe { Box::from_raw(callback_ptr) };
                callback();
                unsafe {
                    winapi::um::winuser::SetWindowLongPtrW(hwnd, winapi::um::winuser::GWLP_USERDATA, 0);
                }
            }
        }

        unsafe {
            let callback_box: Box<dyn FnOnce() + Send> = Box::new(callback);
            let callback_ptr = Box::into_raw(Box::new(callback_box));
            SetWinEventHook(
                winapi::um::winuser::EVENT_OBJECT_DESTROY,
                winapi::um::winuser::EVENT_OBJECT_DESTROY,
                std::ptr::null_mut(),
                Some(event_hook_proc),
                0,
                0,
                winapi::um::winuser::WINEVENT_OUTOFCONTEXT,
            );
        }
    }

    pub fn from_hwnd(hwnd: HWND) -> Self {
        let mut rect: winapi::shared::windef::RECT = unsafe { std::mem::zeroed() };
        unsafe {
            winapi::um::winuser::GetWindowRect(hwnd, &mut rect);
        }
        let width = (rect.right - rect.left) as u32;
        let height = (rect.bottom - rect.top) as u32;
        CompositedWindow {
            hwnd,
            x: rect.left,
            y: rect.top,
            width,
            height,
            mem_dc: None,
        }
    }

    pub fn window_capture(&self) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
        unsafe {
            let hdc_dest = winapi::um::wingdi::CreateCompatibleDC(std::ptr::null_mut());
            let hbitmap = winapi::um::wingdi::CreateCompatibleBitmap(hdc_dest, self.width as i32, self.height as i32);
            
            let hdc_src = self.mem_dc.unwrap();
            winapi::um::wingdi::SelectObject(hdc_dest, hbitmap as _);
            winapi::um::wingdi::BitBlt(
                hdc_dest,
                0,
                0,
                self.width as i32,
                self.height as i32,
                hdc_src,
                0,
                0,
                winapi::um::wingdi::SRCCOPY,
            );

            let mut bmp_info = BITMAPINFO {
                bmiHeader: winapi::um::wingdi::BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<winapi::um::wingdi::BITMAPINFOHEADER>() as u32,
                    biWidth: self.width as i32,
                    biHeight: -(self.height as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: winapi::um::wingdi::BI_RGB,
                    biSizeImage: 0,
                    biXPelsPerMeter: 0,
                    biYPelsPerMeter: 0,
                    biClrUsed: 0,
                    biClrImportant: 0,
                },
                bmiColors: [winapi::um::wingdi::RGBQUAD {
                    rgbBlue: 0,
                    rgbGreen: 0,
                    rgbRed: 0,
                    rgbReserved: 0,
                }; 1],
            };

            let row_bytes = ((self.width * 32 + 31) / 32) * 4;
            let mut buffer: Vec<u8> = vec![0; (row_bytes * self.height) as usize];

            winapi::um::wingdi::GetDIBits(
                hdc_dest,
                hbitmap,
                0,
                self.height as u32,
                buffer.as_mut_ptr() as *mut _,
                &mut bmp_info,
                winapi::um::wingdi::DIB_RGB_COLORS,
            );

            winapi::um::wingdi::DeleteObject(hbitmap as _);
            winapi::um::wingdi::DeleteDC(hdc_dest);

            Ok(buffer)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba8_to_bgra8() {
        let mut data = vec![
            255, 0, 0, 255,   // Red
            0, 255, 0, 255,   // Green
            0, 0, 255, 255,   // Blue
            255, 255, 0, 255, // Yellow
        ];
        let converted = rgba8_to_bgra8(&mut data);
        assert_eq!(converted, vec![
            0, 0, 255, 255,
            0, 255, 0, 255,
            255, 0, 0, 255,
            0, 255, 255, 255,
        ]);
    }

    #[test]
    fn test_rgba16f_to_bgra8() {
        let mut data = vec![
            0x3C, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3C, 0x00, // Red (1.0)
            0x00, 0x00, 0x3C, 0x00, 0x00, 0x00, 0x3C, 0x00, // Green (1.0)
            0x00, 0x00, 0x00, 0x00, 0x3C, 0x00, 0x3C, 0x00, // Blue (1.0)
            0x3C, 0x00, 0x3C, 0x00, 0x00, 0x00, 0x3C, 0x00, // Yellow (1.0)
        ];
        let converted = rgba16f_to_bgra8(&mut data);
        assert_eq!(converted, vec![
            0, 0, 255, 255,     // BGRA for red: B=0, G=0, R=255, A=255
            0, 255, 0, 255,     // Green: B=0, G=255, R=0, A=255
            255, 0, 0, 255,     // Blue: B=255, G=0, R=0, A=255
            0, 255, 255, 255,   // Yellow: B=0, G=255, R=255, A=255
        ]);
    }
}