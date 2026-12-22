//! Native Windows menu tracking, with Rvisor's own graphite appearance.
//! The item data stays alive until TrackPopupMenu returns.
use crate::{win::*,draw::*,theme::*,Action};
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
    let brush=CreateSolidBrush(surface());SetMenuInfo(menu,&MenuInfo{size:std::mem::size_of::<MenuInfo>()as u32,mask:2,style:0,max:0,back:brush,help:0,data:0});
    // TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON
    let selected=TrackPopupMenu(menu,0x100|0x80|2,point.x,point.y,0,owner,ptr::null())as usize;
    DestroyMenu(menu);DeleteObject(brush);
    selected.checked_sub(1).and_then(|i|items.get(i)).filter(|e|e.enabled).and_then(|e|e.action)
}
pub unsafe fn measure(l:Lparam)->bool{
    if l==0{return false}let m=&mut*(l as*mut Measure);if m.kind!=1||m.data==0{return false}
    let e=&*(m.data as*const Entry);m.width=dp(if e.key.is_empty()&&e.label.len()<26{230}else{310})as u32;m.height=dp(row(e))as u32;true
}
pub unsafe fn draw(l:Lparam)->bool{
    if l==0{return false}let d=&*(l as*const Draw);if d.kind!=1||d.data==0||d.dc.is_null(){return false}
    let e=&*(d.data as*const Entry);let dc=d.dc;fill_px(dc,d.rect,surface());let r=to_ui(d.rect);
    let Some(action)=e.action else{line(dc,r.left+12,r.top+4,r.right-12,r.top+4,border());return true};
    if d.state&1!=0&&e.enabled{rounded(dc,Rect::new(r.left+4,r.top+1,r.right-4,r.bottom-1),hover(),5);}
    let fg=if !e.enabled{disabled()}else if e.checked{accent()}else{fore()};
    let icon=if e.checked{"\u{E73E}"}else if matches!(action,Action::Sort(_)|Action::Theme(_)|Action::Ratio(_)){""}else{glyph(action,false)};
    label_font(dc,icon,Rect::new(r.left+12,r.top,r.left+38,r.bottom),fg,15,400,1,ICONS);
    let end=if e.key.is_empty(){r.right-14}else{r.right-102};
    label(dc,e.label,Rect::new(r.left+43,r.top,end,r.bottom),fg,14,400,0);
    if !e.key.is_empty(){label(dc,e.key,Rect::new(end,r.top,r.right-14,r.bottom),if e.enabled{muted()}else{disabled()},12,400,2);}
    true
}
fn row(e:&Entry)->i32{if e.action.is_some(){32}else{9}}
/// Dibuja las filas del menú en una captura de revisión (unidades de diseño).
pub unsafe fn paint_for_qa(dc:Hdc,items:&[Entry],x:i32,y0:i32){
    boxed(dc,Rect::new(x,y0,x+318,y0+items.iter().map(row).sum::<i32>()+8),surface(),border(),4);let mut y=y0+4;
    for(i,e)in items.iter().enumerate(){let data=Draw{kind:1,control:0,id:(i+1)as u32,action:1,state:u32::from(i==7),window:ptr::null_mut(),dc,rect:to_px(Rect::new(x+4,y,x+314,y+row(e))),data:(e as*const Entry)as usize};draw((&data as*const Draw)as isize);y+=row(e);}
}
