use std::ffi::c_void;
pub type Handle = *mut c_void;
pub type Hwnd = Handle;
pub type Hdc = Handle;
pub type Wparam = usize;
pub type Lparam = isize;
pub type Lresult = isize;

#[repr(C)]
#[derive(Clone,Copy,Default)]
pub struct Rect { pub left:i32,pub top:i32,pub right:i32,pub bottom:i32 }
impl Rect {
    pub fn new(left:i32,top:i32,right:i32,bottom:i32)->Self { Self{left,top,right,bottom} }
    pub fn width(self)->i32 {self.right-self.left}
    pub fn height(self)->i32 {self.bottom-self.top}
    pub fn contains(self,x:i32,y:i32)->bool {x>=self.left&&x<self.right&&y>=self.top&&y<self.bottom}
}
#[repr(C)]
#[derive(Clone,Copy,Default)]
pub struct Point {pub x:i32,pub y:i32}
#[repr(C)]
pub struct WndClass {
    pub style:u32,pub wnd_proc:Option<unsafe extern "system" fn(Hwnd,u32,Wparam,Lparam)->Lresult>,
    pub cls_extra:i32,pub wnd_extra:i32,pub instance:Handle,pub icon:Handle,pub cursor:Handle,
    pub brush:Handle,pub menu:*const u16,pub name:*const u16,
}
#[repr(C)]
pub struct Msg {pub hwnd:Hwnd,pub message:u32,pub wparam:Wparam,pub lparam:Lparam,pub time:u32,pub pt:Point,pub private:u32}
#[repr(C)]
pub struct Paint {pub dc:Hdc,pub erase:i32,pub rect:Rect,pub restore:i32,pub update:i32,pub reserved:[u8;32]}
#[repr(C)]
pub struct MinMaxInfo{pub reserved:Point,pub max_size:Point,pub max_position:Point,pub min_track_size:Point,pub max_track_size:Point}
#[repr(C)]
pub struct MonitorInfo{pub size:u32,pub monitor:Rect,pub work:Rect,pub flags:u32}
#[repr(C)]
pub struct BrowseInfo{pub owner:Hwnd,pub root:Handle,pub display_name:*mut u16,pub title:*const u16,pub flags:u32,pub callback:Handle,pub param:isize,pub image:i32}
#[repr(C)]pub struct OpenAsInfo{pub file:*const u16,pub class:*const u16,pub flags:u32}
#[repr(C)]
pub struct BitmapInfo {pub size:u32,pub width:i32,pub height:i32,pub planes:u16,pub bits:u16,pub compression:u32,pub image_size:u32,pub xppm:i32,pub yppm:i32,pub used:u32,pub important:u32,pub color:u32}
#[repr(C)]
pub struct OpenFileName {
    pub size:u32,pub owner:Hwnd,pub instance:Handle,pub filter:*const u16,pub custom_filter:*mut u16,
    pub max_custom_filter:u32,pub filter_index:u32,pub file:*mut u16,pub max_file:u32,
    pub file_title:*mut u16,pub max_file_title:u32,pub initial_dir:*const u16,pub title:*const u16,
    pub flags:u32,pub file_offset:u16,pub file_extension:u16,pub def_ext:*const u16,pub custom_data:isize,
    pub hook:*mut c_void,pub template:*const u16,pub reserved:*mut c_void,pub reserved_dw:u32,pub flags_ex:u32
}

#[link(name="kernel32")]
extern "system" {pub fn GetModuleHandleW(name:*const u16)->Handle;pub fn GlobalAlloc(flags:u32,bytes:usize)->Handle;pub fn GlobalLock(mem:Handle)->Handle;pub fn GlobalUnlock(mem:Handle)->i32;pub fn GlobalFree(mem:Handle)->Handle;pub fn GetCurrentProcess()->Handle;pub fn SetFileAttributesW(path:*const u16,attributes:u32)->i32;pub fn FileTimeToLocalFileTime(utc:*const u64,local:*mut u64)->i32;pub fn FileTimeToSystemTime(time:*const u64,system:*mut u16)->i32;pub fn K32GetProcessMemoryInfo(process:Handle,counters:*mut ProcessMemory,size:u32)->i32;}
#[repr(C)] pub struct ProcessMemory {pub cb:u32,pub fault_count:u32,pub peak_ws:usize,pub ws:usize,pub peak_paged:usize,pub paged:usize,pub peak_nonpaged:usize,pub nonpaged:usize,pub pagefile:usize,pub peak_pagefile:usize,pub private:usize}
#[link(name="advapi32")]extern "system"{pub fn RegGetValueW(key:Handle,sub:*const u16,name:*const u16,flags:u32,kind:*mut u32,data:*mut c_void,size:*mut u32)->i32;}
#[link(name="shlwapi")]extern "system"{pub fn StrCmpLogicalW(a:*const u16,b:*const u16)->i32;}
#[repr(C)]pub struct MenuInfo{pub size:u32,pub mask:u32,pub style:u32,pub max:u32,pub back:Handle,pub help:u32,pub data:usize}
#[link(name="user32")]
extern "system" {
    pub fn SetProcessDpiAwarenessContext(context:Handle)->i32;
    pub fn GetDpiForWindow(hwnd:Hwnd)->u32;
    pub fn GetCursorPos(point:*mut Point)->i32;
    pub fn SetMenuInfo(menu:Handle,info:*const MenuInfo)->i32;
    pub fn RegisterClassW(wc:*const WndClass)->u16;
    pub fn CreateWindowExW(ex:u32,class:*const u16,title:*const u16,style:u32,x:i32,y:i32,w:i32,h:i32,parent:Hwnd,menu:Handle,instance:Handle,param:Handle)->Hwnd;
    pub fn DefWindowProcW(hwnd:Hwnd,msg:u32,wparam:Wparam,lparam:Lparam)->Lresult;
    pub fn ShowWindow(hwnd:Hwnd,cmd:i32)->i32;
    pub fn IsZoomed(hwnd:Hwnd)->i32;
    pub fn IsWindowEnabled(hwnd:Hwnd)->i32;
    pub fn UpdateWindow(hwnd:Hwnd)->i32;
    pub fn GetMessageW(msg:*mut Msg,hwnd:Hwnd,min:u32,max:u32)->i32;
    pub fn TranslateMessage(msg:*const Msg)->i32;
    pub fn DispatchMessageW(msg:*const Msg)->Lresult;
    pub fn PostQuitMessage(code:i32);
    pub fn PostMessageW(hwnd:Hwnd,msg:u32,w:Wparam,l:Lparam)->i32;
    pub fn GetClientRect(hwnd:Hwnd,rect:*mut Rect)->i32;
    pub fn InvalidateRect(hwnd:Hwnd,rect:*const Rect,erase:i32)->i32;
    pub fn BeginPaint(hwnd:Hwnd,paint:*mut Paint)->Hdc;
    pub fn EndPaint(hwnd:Hwnd,paint:*const Paint)->i32;
    pub fn FillRect(dc:Hdc,rect:*const Rect,brush:Handle)->i32;
    pub fn DrawTextW(dc:Hdc,s:*const u16,len:i32,rect:*mut Rect,format:u32)->i32;
    pub fn LoadCursorW(instance:Handle,name:*const u16)->Handle;
    pub fn LoadIconW(instance:Handle,name:*const u16)->Handle;
    pub fn DrawIconEx(dc:Hdc,x:i32,y:i32,icon:Handle,cx:i32,cy:i32,step:u32,brush:Handle,flags:u32)->i32;
    pub fn SetWindowTextW(hwnd:Hwnd,s:*const u16)->i32;
    pub fn GetKeyState(key:i32)->i16;
    pub fn SetCapture(hwnd:Hwnd)->Hwnd;
    pub fn ReleaseCapture()->i32;
    pub fn SetProcessDPIAware()->i32;
    pub fn MoveWindow(hwnd:Hwnd,x:i32,y:i32,w:i32,h:i32,repaint:i32)->i32;
    pub fn SetFocus(hwnd:Hwnd)->Hwnd;
    pub fn GetParent(hwnd:Hwnd)->Hwnd;
    pub fn MessageBoxW(hwnd:Hwnd,text:*const u16,caption:*const u16,kind:u32)->i32;
    pub fn DestroyWindow(hwnd:Hwnd)->i32;
    pub fn GetWindowTextLengthW(hwnd:Hwnd)->i32;
    pub fn GetWindowTextW(hwnd:Hwnd,text:*mut u16,max:i32)->i32;
    pub fn SendMessageW(hwnd:Hwnd,msg:u32,w:Wparam,l:Lparam)->Lresult;
    pub fn SetTimer(hwnd:Hwnd,id:usize,ms:u32,callback:Handle)->usize;
    pub fn KillTimer(hwnd:Hwnd,id:usize)->i32;
    pub fn GetWindowRect(hwnd:Hwnd,rect:*mut Rect)->i32;
    pub fn GetWindowLongPtrW(hwnd:Hwnd,index:i32)->isize;
    pub fn SetWindowLongPtrW(hwnd:Hwnd,index:i32,value:isize)->isize;
    pub fn MonitorFromWindow(hwnd:Hwnd,flags:u32)->Handle;
    pub fn GetMonitorInfoW(monitor:Handle,info:*mut MonitorInfo)->i32;
    pub fn SetWindowPos(hwnd:Hwnd,after:Hwnd,x:i32,y:i32,w:i32,h:i32,flags:u32)->i32;
    pub fn ScreenToClient(hwnd:Hwnd,point:*mut Point)->i32;
    pub fn ClientToScreen(hwnd:Hwnd,point:*mut Point)->i32;
    pub fn CreatePopupMenu()->Handle;
    pub fn AppendMenuW(menu:Handle,flags:u32,id:usize,text:*const u16)->i32;
    pub fn TrackPopupMenu(menu:Handle,flags:u32,x:i32,y:i32,reserved:i32,hwnd:Hwnd,rect:*const Rect)->i32;
    pub fn DestroyMenu(menu:Handle)->i32;
    pub fn GetDC(hwnd:Hwnd)->Hdc;
    pub fn ReleaseDC(hwnd:Hwnd,dc:Hdc)->i32;
    pub fn DialogBoxIndirectParamW(instance:Handle,template:*const u8,owner:Hwnd,proc:Option<unsafe extern "system" fn(Hwnd,u32,Wparam,Lparam)->isize>,param:Lparam)->isize;
    pub fn EndDialog(hwnd:Hwnd,result:isize)->i32;
    pub fn GetDlgItemInt(hwnd:Hwnd,id:i32,ok:*mut i32,signed:i32)->u32;
    pub fn SetDlgItemInt(hwnd:Hwnd,id:i32,value:u32,signed:i32)->i32;
    pub fn CheckDlgButton(hwnd:Hwnd,id:i32,check:u32)->i32;
    pub fn IsDlgButtonChecked(hwnd:Hwnd,id:i32)->u32;
    pub fn OpenClipboard(hwnd:Hwnd)->i32;
    pub fn EmptyClipboard()->i32;
    pub fn SetClipboardData(format:u32,mem:Handle)->Handle;
    pub fn CloseClipboard()->i32;
}
#[link(name="gdi32")]
extern "system" {
    pub fn CreateSolidBrush(color:u32)->Handle;
    pub fn DeleteObject(object:Handle)->i32;
    pub fn CreateCompatibleDC(dc:Hdc)->Hdc;
    pub fn SelectObject(dc:Hdc,object:Handle)->Handle;
    pub fn DeleteDC(dc:Hdc)->i32;
    pub fn BitBlt(dst:Hdc,x:i32,y:i32,w:i32,h:i32,src:Hdc,sx:i32,sy:i32,rop:u32)->i32;
    pub fn SetBkMode(dc:Hdc,mode:i32)->i32;
    pub fn SetBkColor(dc:Hdc,color:u32)->u32;
    pub fn SetTextColor(dc:Hdc,color:u32)->u32;
    pub fn CreateFontW(h:i32,w:i32,esc:i32,orient:i32,weight:i32,italic:u32,underline:u32,strike:u32,charset:u32,out_prec:u32,clip_prec:u32,quality:u32,pitch:u32,face:*const u16)->Handle;
    pub fn StretchDIBits(dc:Hdc,dx:i32,dy:i32,dw:i32,dh:i32,sx:i32,sy:i32,sw:i32,sh:i32,bits:*const c_void,info:*const BitmapInfo,usage:u32,rop:u32)->i32;
    pub fn SetStretchBltMode(dc:Hdc,mode:i32)->i32;
    pub fn SetBrushOrgEx(dc:Hdc,x:i32,y:i32,old:*mut Point)->i32;
    pub fn SaveDC(dc:Hdc)->i32;
    pub fn RestoreDC(dc:Hdc,saved:i32)->i32;
    pub fn IntersectClipRect(dc:Hdc,l:i32,t:i32,r:i32,b:i32)->i32;
    pub fn CreateDIBSection(dc:Hdc,info:*const BitmapInfo,usage:u32,bits:*mut *mut c_void,section:Handle,offset:u32)->Handle;
    pub fn GdiFlush()->i32;
    pub fn SetViewportOrgEx(dc:Hdc,x:i32,y:i32,old:*mut Point)->i32;
    pub fn GetClipBox(dc:Hdc,r:*mut Rect)->i32;
}
#[repr(C)] pub struct BlendFunction{pub op:u8,pub flags:u8,pub alpha:u8,pub format:u8}
#[link(name="msimg32")]extern "system"{pub fn AlphaBlend(dst:Hdc,x:i32,y:i32,w:i32,h:i32,src:Hdc,sx:i32,sy:i32,sw:i32,sh:i32,b:BlendFunction)->i32;}
#[link(name="dwmapi")]extern "system"{pub fn DwmSetWindowAttribute(hwnd:Hwnd,attr:u32,value:*const c_void,size:u32)->i32;}
#[link(name="shell32")]
extern "system" {
    pub fn DragAcceptFiles(hwnd:Hwnd,accept:i32);
    pub fn DragQueryFileW(drop:Handle,index:u32,buf:*mut u16,count:u32)->u32;
    pub fn DragFinish(drop:Handle);
    pub fn SHBrowseForFolderW(info:*mut BrowseInfo)->Handle;
    pub fn SHGetPathFromIDListW(pidl:Handle,path:*mut u16)->i32;
    pub fn ShellExecuteW(hwnd:Hwnd,operation:*const u16,file:*const u16,params:*const u16,dir:*const u16,show:i32)->Handle;
    pub fn SHOpenWithDialog(hwnd:Hwnd,info:*const OpenAsInfo)->i32;
}
#[link(name="ole32")]
extern "system" {pub fn CoInitializeEx(reserved:Handle,model:u32)->i32;pub fn CoUninitialize();pub fn CoTaskMemFree(p:Handle);}
#[link(name="comdlg32")]
extern "system" {pub fn GetOpenFileNameW(info:*mut OpenFileName)->i32;pub fn GetSaveFileNameW(info:*mut OpenFileName)->i32;}

pub const WM_DESTROY:u32=2;
pub const WM_SIZE:u32=5;
pub const WM_PAINT:u32=15;
pub const WM_CLOSE:u32=16;
pub const WM_GETMINMAXINFO:u32=0x24;
pub const WM_ERASEBKGND:u32=20;
pub const WM_KEYDOWN:u32=0x100;
pub const WM_COMMAND:u32=0x111;
pub const WM_TIMER:u32=0x113;
pub const WM_MOUSEMOVE:u32=0x200;
pub const WM_LBUTTONDOWN:u32=0x201;
pub const WM_LBUTTONDBLCLK:u32=0x203;
pub const WM_LBUTTONUP:u32=0x202;
pub const WM_MOUSEWHEEL:u32=0x20A;
pub const WM_CAPTURECHANGED:u32=0x215;
pub const WM_DROPFILES:u32=0x233;
pub const WM_LOADED:u32=0x8001;
pub const WM_THUMBNAIL:u32=0x8002;
pub const WM_UPDATE:u32=0x8003;
pub const SRCCOPY:u32=0x00CC0020;
pub fn wide(s:&str)->Vec<u16>{s.encode_utf16().chain(Some(0)).collect()}
pub const fn rgb(r:u8,g:u8,b:u8)->u32 {r as u32|((g as u32)<<8)|((b as u32)<<16)}
pub fn mouse(l:Lparam)->(i32,i32){((l as u16 as i16)as i32,((l>>16)as u16 as i16)as i32)}
