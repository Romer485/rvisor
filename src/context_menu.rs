//! Native Windows menu tracking, with Rvisor's own graphite appearance.
//! The item data stays alive until TrackPopupMenu returns.
use crate::{win::*,Action,fill,rounded,label,label_font,BACK,BORDER,CONTROL,MUTED,FORE,ACCENT};
use std::ptr;
pub struct Entry{pub action:Option<Action>,pub label:&'static str,pub key:&'static str,pub enabled:bool,pub checked:bool}
impl Entry{
    pub fn item(action:Action,label:&'static str,key:&'static str,enabled:bool)->Self{Self{action:Some(action),label,key,enabled,checked:false}}
    pub fn toggle(action:Action,label:&'static str,key:&'static str,enabled:bool,checked:bool)->Self{Self{action:Some(action),label,key,enabled,checked}}
    pub fn separator()->Self{Self{action:None,label:"",key:"",enabled:false,checked:false}}
}
#[repr(C)]struct Measure{kind:u32,control:u32,id:u32,width:u32,height:u32,data:usize}
#[repr(C)]struct Draw{kind:u32,control:u32,id:u32,action:u32,state:u32,window:Hwnd,dc:Hdc,rect:Rect,data:usize}
pub unsafe fn show(owner:Hwnd,items:Vec<Entry>,point:Point)->Option<Action>{
    let menu=CreatePopupMenu();if menu.is_null(){return None}
    for(i,e)in items.iter().enumerate(){
        let flags=0x100|if e.enabled{0}else{1}; // MF_OWNERDRAW | MF_GRAYED
        AppendMenuW(menu,flags,i+1,(e as*const Entry).cast::<u16>());
    }
    // TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON
    let selected=TrackPopupMenu(menu,0x100|0x80|2,point.x,point.y,0,owner,ptr::null())as usize;
    DestroyMenu(menu);
    selected.checked_sub(1).and_then(|i|items.get(i)).filter(|e|e.enabled).and_then(|e|e.action)
}
pub unsafe fn measure(l:Lparam)->bool{
    if l==0{return false}let m=&mut*(l as*mut Measure);if m.kind!=1||m.data==0{return false}
    let e=&*(m.data as*const Entry);m.width=320;m.height=if e.action.is_some(){34}else{9};true
}
pub unsafe fn draw(l:Lparam)->bool{
    if l==0{return false}let d=&*(l as*const Draw);if d.kind!=1||d.data==0||d.dc.is_null(){return false}
    let e=&*(d.data as*const Entry);let r=d.rect;let dc=d.dc;
    fill(dc,r,BACK);
    if e.action.is_none(){fill(dc,Rect::new(r.left+13,r.top+4,r.right-13,r.top+5),BORDER);return true}
    let active=d.state&1!=0&&e.enabled;
    if active{rounded(dc,Rect::new(r.left+4,r.top+1,r.right-4,r.bottom-1),CONTROL,CONTROL,8);}
    let fg=if !e.enabled{MUTED}else if e.checked{ACCENT}else{FORE};
    let glyph=match e.action.unwrap(){
        Action::CopyImage|Action::CopyFile=>"\u{E8C8}",Action::Share=>"\u{E72D}",Action::DeleteFile=>"\u{E74D}",Action::Print=>"\u{E749}",Action::Save|Action::SaveAs|Action::SaveOriginal=>"\u{E74E}",Action::OpenWith|Action::Open=>"\u{E8E5}",Action::CopyPath|Action::Reveal=>"\u{E8A7}",Action::ResizeCustom=>"\u{E799}",Action::Wallpaper=>"\u{E91B}",Action::Filmstrip=>"\u{E8A9}",Action::Slide=>"\u{E768}",Action::Info=>"\u{E946}",Action::Full=>"\u{E740}",Action::Engine=>"\u{E950}",Action::Update=>"\u{E895}",Action::Undo=>"\u{E7A7}",Action::Redo=>"\u{E7A6}",_=>"\u{E70F}"};
    label_font(dc,glyph,Rect::new(r.left+12,r.top,r.left+38,r.bottom),fg,16,400,1,"Segoe MDL2 Assets");
    let end=if e.key.is_empty(){r.right-14}else{r.right-102};
    label(dc,e.label,Rect::new(r.left+43,r.top,end,r.bottom),fg,14,400,0);
    if !e.key.is_empty(){label(dc,e.key,Rect::new(end,r.top,r.right-14,r.bottom),MUTED,12,400,2);}
    true
}
/// Render the exact owner-draw menu rows onto the QA surface. This deliberately
/// does not pretend to be the OS's actual popup-border or menu-loop screenshot.
pub unsafe fn paint_for_qa(dc:Hdc,items:&[Entry],x:i32,y0:i32){
    let height=items.iter().map(|e|if e.action.is_some(){34}else{9}).sum::<i32>()+8;
    rounded(dc,Rect::new(x,y0,x+334,y0+height),BACK,BORDER,10);
    let mut y=y0+4;
    for (i,e) in items.iter().enumerate(){let h=if e.action.is_some(){34}else{9};
        let data=Draw{kind:1,control:0,id:(i+1)as u32,action:1,state:if i==7{1}else{0},window:ptr::null_mut(),dc,rect:Rect::new(x+5,y,x+329,y+h),data:(e as*const Entry)as usize};
        draw((&data as*const Draw)as isize);y+=h;
    }
}
