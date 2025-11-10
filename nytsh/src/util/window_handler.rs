use winapi::{
    shared::windef::{HWINEVENTHOOK, HWND},
    um::winuser::{GetWindowLongPtrW, SetWinEventHook},
};

use crate::window::CompositedWindow;

#[derive(Clone, Copy)]
pub struct Dims {
    pub top: i32,
    pub left: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Clone)]
pub enum WindowEvent {
    Opened,
    Closed,
    Resized,
    Moved,
    Minimized,
    Restored,
}

pub struct WindowHandler;

impl WindowHandler {
    pub fn get_windows() -> Vec<CompositedWindow> {
        let mut windows: Vec<CompositedWindow> = vec![];
        unsafe extern "system" fn enum_windows_proc(hwnd: HWND, lparam: isize) -> i32 {
            let windows = unsafe { &mut *(lparam as *mut Vec<CompositedWindow>) };
            let mut rect: winapi::shared::windef::RECT = unsafe { std::mem::zeroed() };
            unsafe {
                winapi::um::winuser::GetWindowRect(hwnd, &mut rect);
            }
            let width = (rect.right - rect.left) as u32;
            let height = (rect.bottom - rect.top) as u32;
            windows.push(CompositedWindow {
                hwnd,
                x: rect.left,
                y: rect.top,
                width,
                height,
                mem_dc: None,
            });
            1
        }

        unsafe {
            winapi::um::winuser::EnumWindows(
                Some(enum_windows_proc),
                &mut windows as *mut _ as isize,
            );
        }

        windows
    }

    pub fn hook_new_window<F>(mut closure: F)
    where
        F: 'static + FnMut(WindowEvent, Dims, HWND, HWINEVENTHOOK),
    {
        let _hook = unsafe {
            SetWinEventHook(
                winapi::um::winuser::EVENT_MIN,
                winapi::um::winuser::EVENT_MAX,
                std::ptr::null_mut(),
                Some(event_hook_proc),
                0,
                0,
                winapi::um::winuser::WINEVENT_OUTOFCONTEXT,
            )
        };
        unsafe extern "system" fn event_hook_proc(
            _hook: HWINEVENTHOOK,
            event: u32,
            hwnd: HWND,
            _id_object: i32,
            _id_child: i32,
            _event_thread: u32,
            _event_time: u32,
        ) {
            type ClosureType = Box<dyn FnMut(WindowEvent, Dims, HWND, HWINEVENTHOOK)>;
            let closure_ptr = unsafe {
                GetWindowLongPtrW(hwnd, 0) as *mut ClosureType
            };
            if !closure_ptr.is_null() {
                let closure = unsafe { &mut *closure_ptr };

                match event {
                    winapi::um::winuser::EVENT_OBJECT_CREATE => {
                        let mut rect: winapi::shared::windef::RECT = unsafe { std::mem::zeroed() };
                        unsafe {
                            winapi::um::winuser::GetWindowRect(hwnd, &mut rect);
                        }
                        let width = (rect.right - rect.left) as u32;
                        let height = (rect.bottom - rect.top) as u32;
                        closure(
                            WindowEvent::Opened,
                            Dims {
                                top: rect.top,
                                left: rect.left,
                                width,
                                height,
                            },
                            hwnd,
                            _hook,
                        );
                    }
                    winapi::um::winuser::EVENT_OBJECT_DESTROY => {
                        let closure_ptr = unsafe {
                            winapi::um::winuser::GetWindowLongPtrW(hwnd, 0)
                                as *mut ClosureType
                        };
                        if !closure_ptr.is_null() {
                            let closure = unsafe { &mut **closure_ptr };
                            closure(
                                WindowEvent::Closed,
                                Dims {
                                    top: 0,
                                    left: 0,
                                    width: 0,
                                    height: 0,
                                },
                                hwnd,
                                _hook,
                            );
                        }
                    }
                    winapi::um::winuser::EVENT_OBJECT_LOCATIONCHANGE => {
                        let mut rect: winapi::shared::windef::RECT = unsafe { std::mem::zeroed() };
                        unsafe {
                            winapi::um::winuser::GetWindowRect(hwnd, &mut rect);
                        }
                        let width = (rect.right - rect.left) as u32;
                        let height = (rect.bottom - rect.top) as u32;
                        let closure_ptr = unsafe {
                            winapi::um::winuser::GetWindowLongPtrW(hwnd, 0)
                                as *mut ClosureType
                        };
                        if !closure_ptr.is_null() {
                            let closure = unsafe { &mut **closure_ptr };
                            closure(
                                WindowEvent::Moved,
                                Dims {
                                    top: rect.top,
                                    left: rect.left,
                                    width,
                                    height,
                                },
                                hwnd,
                                _hook,
                            );
                        }
                    }
                    winapi::um::winuser::EVENT_SYSTEM_FOREGROUND => {
                        let closure_ptr = unsafe {
                            winapi::um::winuser::GetWindowLongPtrW(hwnd, 0)
                                as *mut ClosureType
                        };
                        if !closure_ptr.is_null() {
                            let closure = unsafe { &mut **closure_ptr };
                            closure(
                                WindowEvent::Moved,
                                Dims {
                                    top: 0,
                                    left: 0,
                                    width: 0,
                                    height: 0,
                                },
                                hwnd,
                                _hook,
                            );
                        }
                    }
                    winapi::um::winuser::EVENT_SYSTEM_MINIMIZESTART => {
                        let closure_ptr = unsafe {
                            winapi::um::winuser::GetWindowLongPtrW(hwnd, 0)
                                as *mut ClosureType
                        };
                        if !closure_ptr.is_null() {
                            let closure = unsafe { &mut **closure_ptr };
                            closure(
                                WindowEvent::Minimized,
                                Dims {
                                    top: 0,
                                    left: 0,
                                    width: 0,
                                    height: 0,
                                },
                                hwnd,
                                _hook,
                            );
                        }
                    }
                    winapi::um::winuser::EVENT_SYSTEM_MINIMIZEEND => {
                        let closure_ptr = unsafe {
                            winapi::um::winuser::GetWindowLongPtrW(hwnd, 0)
                                as *mut ClosureType
                        };
                        if !closure_ptr.is_null() {
                            let closure = unsafe { &mut **closure_ptr };
                            closure(
                                WindowEvent::Restored,
                                Dims {
                                    top: 0,
                                    left: 0,
                                    width: 0,
                                    height: 0,
                                },
                                hwnd,
                                _hook,
                            );
                        }
                    }
                    _ => {
                        // Unhandled event
                    }
                }
            }
        };
    }
}
