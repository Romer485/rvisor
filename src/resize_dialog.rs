//! Native modal dialog with validated dimensions and optional aspect lock.
use crate::win::*;use std::ptr;
struct State{original:(u32,u32),result:Option<(u32,u32)>,sync:bool,test:bool}
fn word(b:&mut Vec<u8>,v:u16){b.extend_from_slice(&v.to_le_bytes())}fn dword(b:&mut Vec<u8>,v:u32){b.extend_from_slice(&v.to_le_bytes())}fn string(b:&mut Vec<u8>,v:&str){for x in wide(v){word(b,x)}}
fn item(b:&mut Vec<u8>,style:u32,x:u16,y:u16,w:u16,h:u16,id:u16,class:u16,label:&str){while b.len()%4!=0{b.push(0)}dword(b,style);dword(b,0);for v in [x,y,w,h,id,0xffff,class]{word(b,v)}string(b,label);word(b,0)}
pub unsafe fn show(owner:Hwnd,w:u32,h:u32)->Option<(u32,u32)>{
    show_impl(owner,w,h,false)
}
pub unsafe fn smoke()->Option<(u32,u32)>{show_impl(ptr::null_mut(),400,300,true)}
unsafe fn show_impl(owner:Hwnd,w:u32,h:u32,test:bool)->Option<(u32,u32)>{
    let mut b=Vec::new();dword(&mut b,0x90c808c0);dword(&mut b,0);for v in [7,0,0,225,117,0,0]{word(&mut b,v)}string(&mut b,"Cambiar tamaño");word(&mut b,9);string(&mut b,"Segoe UI");
    let static_style=0x50000000;let edit=0x50812080;let button=0x50010000;
    item(&mut b,static_style,12,10,198,12,100,0x82,"Dimensiones de salida (píxeles)");
    item(&mut b,edit,12,26,91,15,101,0x81,"");item(&mut b,static_style,108,26,12,15,200,0x82,"×");item(&mut b,edit,121,26,92,15,102,0x81,"");
    item(&mut b,button|3,12,51,200,15,103,0x80,"Mantener proporción original");
    item(&mut b,button|1,77,85,65,18,1,0x80,"Aplicar");item(&mut b,button,148,85,65,18,2,0x80,"Cancelar");
    let mut aligned=vec![0u32;b.len().div_ceil(4)];ptr::copy_nonoverlapping(b.as_ptr(),aligned.as_mut_ptr().cast(),b.len());
    let mut s=State{original:(w,h),result:None,sync:false,test};DialogBoxIndirectParamW(GetModuleHandleW(ptr::null()),aligned.as_ptr().cast(),owner,Some(proc),(&mut s as *mut State)as isize);s.result
}
unsafe extern "system" fn proc(hwnd:Hwnd,msg:u32,w:Wparam,l:Lparam)->isize{
    if msg==0x110{let state=&mut*(l as *mut State);SetWindowLongPtrW(hwnd,-21,l);state.sync=true;SetDlgItemInt(hwnd,101,state.original.0,0);SetDlgItemInt(hwnd,102,state.original.1,0);CheckDlgButton(hwnd,103,1);state.sync=false;if state.test{SetTimer(hwnd,1,150,ptr::null_mut());}return 1}
    if msg==WM_TIMER&&w==1{let p=GetWindowLongPtrW(hwnd,-21)as *mut State;if !p.is_null()&&(*p).test{KillTimer(hwnd,1);SetDlgItemInt(hwnd,101,200,0);PostMessageW(hwnd,WM_COMMAND,1,0);return 1}}
    if msg==WM_CLOSE{EndDialog(hwnd,0);return 1}
    if msg==WM_COMMAND{let p=GetWindowLongPtrW(hwnd,-21)as *mut State;if p.is_null(){return 0}let s=&mut*p;let id=(w&0xffff)as i32;let notification=(w>>16)&0xffff;
        if (id==101||id==102)&&notification==0x300&&!s.sync&&IsDlgButtonChecked(hwnd,103)==1{let mut ok=0;let n=GetDlgItemInt(hwnd,id,&mut ok,0);if ok!=0&&n>0&&n<=16384{s.sync=true;let(other,value)=if id==101{(102,(n as f64*s.original.1 as f64/s.original.0 as f64).round()as u32)}else{(101,(n as f64*s.original.0 as f64/s.original.1 as f64).round()as u32)};SetDlgItemInt(hwnd,other,value.max(1),0);s.sync=false;}return 1}
        if id==103&&IsDlgButtonChecked(hwnd,103)==1{let mut ok=0;let width=GetDlgItemInt(hwnd,101,&mut ok,0);if ok!=0&&width>0{s.sync=true;SetDlgItemInt(hwnd,102,(width as f64*s.original.1 as f64/s.original.0 as f64).round().max(1.0)as u32,0);s.sync=false;}return 1}
        if id==2{EndDialog(hwnd,0);return 1}
        if id==1{let(mut a,mut b)=(0,0);let width=GetDlgItemInt(hwnd,101,&mut a,0);let height=GetDlgItemInt(hwnd,102,&mut b,0);if a==0||b==0||width==0||height==0||width>16384||height>16384||u64::from(width)*u64::from(height)>crate::editor::EDIT_MAX{MessageBoxW(hwnd,wide("Introduce dimensiones válidas de hasta 65 megapíxeles y 16384 píxeles por lado.").as_ptr(),wide("Rvisor").as_ptr(),0x30);return 1}s.result=Some((width,height));EndDialog(hwnd,1);return 1}
    }0
}
