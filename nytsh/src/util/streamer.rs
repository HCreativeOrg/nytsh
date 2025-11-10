use winapi::shared::windef::HWND;
use winapi::um::wingdi::GetDIBits;
use winapi::um::winuser::{GetWindowRect, PrintWindow};
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Foundation::*;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::{D3D_DRIVER_TYPE_HARDWARE, D3D_FEATURE_LEVEL};
use windows::Win32::Graphics::Direct3D11::*;
use windows::UI::WindowId;
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::System::WinRT::Direct3D11::CreateDirect3D11DeviceFromDXGIDevice;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::core::{Interface, IInspectable};
use std::sync::{Arc, mpsc};
use std::thread;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

pub trait StreamHandle {
    fn stop(self);
}

impl StreamHandle for CaptureHandle {
    fn stop(self) {
        CaptureHandle::stop(self);
    }
}
pub struct CaptureHandle {
    _item: GraphicsCaptureItem,
    _device: Arc<ID3D11Device>,
    _frame_pool: Option<Direct3D11CaptureFramePool>,
    _session: Option<GraphicsCaptureSession>,
    _frame_arrived_token: i64,
    _on_frame: Arc<std::sync::Mutex<Box<dyn FnMut(&[u8]) + Send + 'static>>>,
}

impl CaptureHandle {
    pub fn stop(mut self) {
        if let Some(frame_pool) = self._frame_pool.take() {
            let _ = frame_pool.RemoveFrameArrived(self._frame_arrived_token);
            let _ = frame_pool.Close();
        }
        if let Some(session) = self._session.take() {
            let _ = session.Close();
        }
    }
}

pub struct WGCCapture;

impl WGCCapture {
    pub fn stream(&self, hwnd: HWND, on_frame: Arc<std::sync::Mutex<Box<dyn FnMut(&[u8]) + Send + 'static>>>) -> Result<CaptureHandle, Box<dyn std::error::Error>> {
        let window_id = WindowId { Value: hwnd as u64 };
        let item = GraphicsCaptureItem::TryCreateFromWindowId(window_id)?;

        let device = Arc::new(create_d3d_device()?);
        let direct3d_device = create_direct3d_device(&*device)?;
        let size = item.Size()?;
        let size_int = SizeInt32 {
            Width: size.Width as i32,
            Height: size.Height as i32,
        };

        let frame_pool = Direct3D11CaptureFramePool::CreateFreeThreaded(
            &direct3d_device,
            DirectXPixelFormat::B8G8R8A8UIntNormalized,
            2,
            size_int,
        )?;

        let session = frame_pool.CreateCaptureSession(&item)?;
        session.SetIsBorderRequired(false)?;
        session.SetIsCursorCaptureEnabled(false)?;
        
        let on_frame_clone = Arc::clone(&on_frame);
        let device_clone = Arc::clone(&device);

        let frame_arrived_token = frame_pool.FrameArrived(&TypedEventHandler::new({
            move |sender: windows::core::Ref<Direct3D11CaptureFramePool>, _| {
                if let Ok(frame) = sender.unwrap().TryGetNextFrame() {
                    if let Ok(surface) = frame.Surface() {
                        if let Ok(texture) = surface.cast::<ID3D11Texture2D>() {
                            if let Ok(pixels) = get_pixels_from_surface(&texture, &device_clone, size_int) {
                                let mut on_frame_lock = on_frame_clone.lock().unwrap();
                                (on_frame_lock)(&pixels);
                            }
                        }
                    }
                }
                Ok(())
            }
        }))?;

        session.StartCapture()?;

        Ok(CaptureHandle {
            _item: item,
            _device: device,
            _frame_pool: Some(frame_pool),
            _session: Some(session),
            _frame_arrived_token: frame_arrived_token,
            _on_frame: on_frame,
        })
    }
}

fn create_d3d_device() -> windows::core::Result<ID3D11Device> {
    unsafe {
        let mut device: Option<ID3D11Device> = None;
        let mut feature_level = D3D_FEATURE_LEVEL(0);
        let mut immediate_context: Option<ID3D11DeviceContext> = None;

        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            None,
            D3D11_SDK_VERSION,
            Some(&mut device),
            Some(&mut feature_level),
            Some(&mut immediate_context),
        )
        .map_err(|e| e.code())?;
        Ok(device.unwrap())
    }
}

fn create_direct3d_device(device: &ID3D11Device) -> windows::core::Result<IDirect3DDevice> {
    unsafe {
        let dxgi_device: IDXGIDevice = device.cast()?;
        let inspectable = CreateDirect3D11DeviceFromDXGIDevice(&dxgi_device)?;
        inspectable.cast()
    }
}

fn get_pixels_from_surface(
    surface: &ID3D11Texture2D,
    device: &ID3D11Device,
    size: SizeInt32,
) -> windows::core::Result<Vec<u8>> {
    unsafe {
        let context = device.GetImmediateContext()?;

        let desc = D3D11_TEXTURE2D_DESC {
            Width: size.Width as u32,
            Height: size.Height as u32,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Usage: D3D11_USAGE_STAGING,
            BindFlags: 0,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            MiscFlags: 0,
        };

        let mut staging: Option<ID3D11Texture2D> = None;
        device.CreateTexture2D(&desc, None, Some(&mut staging))?;
        let staging = staging.unwrap();
        context.CopyResource(&staging.cast::<ID3D11Resource>()?, &surface.cast::<ID3D11Resource>()?);

        let mut mapped = std::mem::zeroed();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))?;

        let data = std::slice::from_raw_parts(
            mapped.pData as *const u8,
            (size.Width * size.Height * 4) as usize,
        );
        let pixels = data.to_vec();

        context.Unmap(&staging, 0);

        Ok(pixels)
    }
}

pub struct PrintWindowHandle {
    stop: Arc<AtomicBool>,
    thread_handle: Option<thread::JoinHandle<()>>,
}

impl StreamHandle for PrintWindowHandle {
    fn stop(self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.thread_handle {
            let _ = handle.join();
        }
    }
}

pub struct PrintWindowCapture;

impl PrintWindowCapture {
    pub fn stream(&self, hwnd: HWND, on_frame: Arc<std::sync::Mutex<Box<dyn FnMut(&[u8]) + Send + 'static>>>) -> Result<PrintWindowHandle, Box<dyn std::error::Error>> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = Arc::clone(&stop);
        let on_frame_clone = Arc::clone(&on_frame);
        let hwnd_usize = hwnd as usize;

        let thread_handle = thread::spawn(move || {
            while !stop_clone.load(Ordering::Relaxed) {
                let hwnd = hwnd_usize as HWND;
                unsafe {
                    let hdc = winapi::um::winuser::GetDC(hwnd);
                    if hdc.is_null() {
                        thread::sleep(Duration::from_millis(16));
                        continue;
                    }
                    let hdc_blt = winapi::um::wingdi::CreateCompatibleDC(hdc);
                    if hdc_blt.is_null() {
                        winapi::um::winuser::ReleaseDC(hwnd, hdc);
                        thread::sleep(Duration::from_millis(16));
                        continue;
                    }
                    let mut rect: winapi::shared::windef::RECT = std::mem::zeroed();
                    if GetWindowRect(hwnd, &mut rect) == 0 {
                        winapi::um::wingdi::DeleteDC(hdc_blt);
                        winapi::um::winuser::ReleaseDC(hwnd, hdc);
                        thread::sleep(Duration::from_millis(16));
                        continue;
                    }
                    let width = rect.right - rect.left;
                    let height = rect.bottom - rect.top;
                    if width <= 0 || height <= 0 {
                        winapi::um::wingdi::DeleteDC(hdc_blt);
                        winapi::um::winuser::ReleaseDC(hwnd, hdc);
                        thread::sleep(Duration::from_millis(16));
                        continue;
                    }
                    let hbitmap = winapi::um::wingdi::CreateCompatibleBitmap(hdc, width, height);
                    if hbitmap.is_null() {
                        winapi::um::wingdi::DeleteDC(hdc_blt);
                        winapi::um::winuser::ReleaseDC(hwnd, hdc);
                        thread::sleep(Duration::from_millis(16));
                        continue;
                    }
                    let old_bitmap = winapi::um::wingdi::SelectObject(hdc_blt, hbitmap as *mut _);
                    if PrintWindow(hwnd, hdc_blt, 0) == 0 {
                        winapi::um::wingdi::SelectObject(hdc_blt, old_bitmap);
                        winapi::um::wingdi::DeleteObject(hbitmap as *mut _);
                        winapi::um::wingdi::DeleteDC(hdc_blt);
                        winapi::um::winuser::ReleaseDC(hwnd, hdc);
                        thread::sleep(Duration::from_millis(16));
                        continue;
                    }

                    let buffer_size = (width * height * 4) as usize;
                    let mut buffer: Vec<u8> = vec![0; buffer_size];
                    let mut bitmap_info = winapi::um::wingdi::BITMAPINFO {
                        bmiHeader: winapi::um::wingdi::BITMAPINFOHEADER {
                            biSize: std::mem::size_of::<winapi::um::wingdi::BITMAPINFOHEADER>() as u32,
                            biWidth: width,
                            biHeight: -height,
                            biPlanes: 1,
                            biBitCount: 32,
                            biCompression: winapi::um::wingdi::BI_RGB,
                            biSizeImage: 0,
                            biXPelsPerMeter: 0,
                            biYPelsPerMeter: 0,
                            biClrUsed: 0,
                            biClrImportant: 0,
                        },
                        bmiColors: [winapi::um::wingdi::RGBQUAD { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbReserved: 0 }; 1],
                    };

                    let result = GetDIBits(
                        hdc_blt,
                        hbitmap,
                        0,
                        height as u32,
                        buffer.as_mut_ptr() as *mut _,
                        &mut bitmap_info,
                        winapi::um::wingdi::DIB_RGB_COLORS,
                    );

                    winapi::um::wingdi::SelectObject(hdc_blt, old_bitmap);
                    winapi::um::wingdi::DeleteObject(hbitmap as *mut _);
                    winapi::um::wingdi::DeleteDC(hdc_blt);
                    winapi::um::winuser::ReleaseDC(hwnd, hdc);

                    if result != 0 {
                        let mut on_frame_lock = on_frame_clone.lock().unwrap();
                        (on_frame_lock)(&buffer);
                    }
                }
                thread::sleep(Duration::from_millis(16));
            }
        });

        Ok(PrintWindowHandle {
            stop,
            thread_handle: Some(thread_handle),
        })
    }
}

pub fn try_stream_window(
    hwnd: HWND,
    on_frame: impl FnMut(&[u8]) + Send + 'static,
) -> Result<Box<dyn StreamHandle>, Box<dyn std::error::Error>> {
    let on_frame_arc = Arc::new(std::sync::Mutex::new(Box::new(on_frame) as Box<dyn FnMut(&[u8]) + Send + 'static>));

    if let Ok(capture_handle) = WGCCapture.stream(hwnd, Arc::clone(&on_frame_arc)) {
        Ok(Box::new(capture_handle))
    } else {
        PrintWindowCapture.stream(hwnd, Arc::clone(&on_frame_arc)).map(|h| Box::new(h) as Box<dyn StreamHandle>)
    }
}