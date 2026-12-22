//! Dibujo básico. Las funciones sin sufijo reciben unidades de diseño y las
//! escalan a la pantalla; las terminadas en `_px` reciben píxeles reales.
use crate::{decode::Image,surface::Surface,theme::*,win::*,Action,Button};
use std::{cell::RefCell,collections::HashMap,ptr};
pub const ICONS:&str="Segoe MDL2 Assets";

pub unsafe fn fill_px(dc:Hdc,r:Rect,color:u32){if r.width()<=0||r.height()<=0{return}let brush=CreateSolidBrush(color);if !brush.is_null(){FillRect(dc,&r,brush);DeleteObject(brush);}}
pub unsafe fn fill(dc:Hdc,r:Rect,color:u32){fill_px(dc,to_px(r),color)}
/// Línea fina horizontal o vertical: siempre al menos un píxel.
pub unsafe fn line(dc:Hdc,x0:i32,y0:i32,x1:i32,y1:i32,color:u32){let (x,y)=(dp(x0),dp(y0));fill_px(dc,Rect::new(x,y,dp(x1).max(x+1),dp(y1).max(y+1)),color)}
pub unsafe fn outline_px(dc:Hdc,r:Rect,c:u32,t:i32){let t=t.max(1);fill_px(dc,Rect::new(r.left,r.top,r.right,r.top+t),c);fill_px(dc,Rect::new(r.left,r.bottom-t,r.right,r.bottom),c);fill_px(dc,Rect::new(r.left,r.top,r.left+t,r.bottom),c);fill_px(dc,Rect::new(r.right-t,r.top,r.right,r.bottom),c);}
/// Oscurece una zona (0 = nada, 255 = negro).
pub unsafe fn shade_px(dc:Hdc,r:Rect,alpha:u8){
    if r.width()<=0||r.height()<=0{return}
    thread_local!{static BLACK:RefCell<Surface>=RefCell::new(Surface::new());}
    BLACK.with(|b|{if let Some(src)=b.borrow_mut().ensure(dc,1,1){fill_px(src,Rect::new(0,0,1,1),0);AlphaBlend(dc,r.left,r.top,r.width(),r.height(),src,0,0,1,1,BlendFunction{op:0,flags:0,alpha,format:0});}});
}
/// Disco suavizado de radio `rad`, guardado para no recalcularlo en cada cuadro.
unsafe fn disc(dc:Hdc,rad:i32,color:u32,f:impl FnOnce(Hdc)){
    thread_local!{static DISCS:RefCell<HashMap<(i32,u32),Surface>>=RefCell::new(HashMap::new());}
    DISCS.with(|d|{let mut d=d.borrow_mut();
        if d.len()>96{d.clear()}
        if let std::collections::hash_map::Entry::Vacant(e)=d.entry((rad,color)){
            let mut s=Surface::new();if s.ensure(dc,rad*2,rad*2).is_none(){return}
            let (r,g,b)=(color&255,color>>8&255,color>>16&255);
            for (i,p) in s.pixels_mut().chunks_exact_mut(4).enumerate(){
                let x=(i as i32%(rad*2)-rad)as f32+0.5;let y=(i as i32/(rad*2)-rad)as f32+0.5;
                let a=((rad as f32-x.hypot(y)+0.5).clamp(0.0,1.0)*255.0).round()as u32;
                for (c,v) in p.iter_mut().zip([b,g,r,255]){*c=((v*a+127)/255)as u8;}
            }e.insert(s);
        }
        if let Some(src)=d.get_mut(&(rad,color)).and_then(|s|s.ensure(dc,rad*2,rad*2)){f(src)}
    });
}
unsafe fn round_px(dc:Hdc,r:Rect,color:u32,rad:i32){
    let rad=rad.min(r.width()/2).min(r.height()/2);if rad<1{fill_px(dc,r,color);return}
    fill_px(dc,Rect::new(r.left+rad,r.top,r.right-rad,r.bottom),color);
    fill_px(dc,Rect::new(r.left,r.top+rad,r.left+rad,r.bottom-rad),color);fill_px(dc,Rect::new(r.right-rad,r.top+rad,r.right,r.bottom-rad),color);
    disc(dc,rad,color,|src|for(x,y,sx,sy)in[(r.left,r.top,0,0),(r.right-rad,r.top,rad,0),(r.left,r.bottom-rad,0,rad),(r.right-rad,r.bottom-rad,rad,rad)]{
        AlphaBlend(dc,x,y,rad,rad,src,sx,sy,rad,rad,BlendFunction{op:0,flags:0,alpha:255,format:1});
    });
}
pub unsafe fn rounded_px(dc:Hdc,r:Rect,color:u32,border:u32,rad:i32){
    if r.width()<=0||r.height()<=0{return}
    round_px(dc,r,border,rad);if border!=color{let t=dp(1).max(1);round_px(dc,Rect::new(r.left+t,r.top+t,r.right-t,r.bottom-t),color,(rad-t).max(0));}
}
pub unsafe fn rounded(dc:Hdc,r:Rect,color:u32,rad:i32){round_px(dc,to_px(r),color,dp(rad))}
pub unsafe fn boxed(dc:Hdc,r:Rect,color:u32,border:u32,rad:i32){rounded_px(dc,to_px(r),color,border,dp(rad))}
pub unsafe fn knob(dc:Hdc,x:i32,y:i32,rad:i32,color:u32){let(x,y,rad)=(dp(x),dp(y),dp(rad).max(2));round_px(dc,Rect::new(x-rad,y-rad,x+rad,y+rad),color,rad)}
/// Control deslizante; `from` marca dónde empieza la parte coloreada (0.0 a 1.0).
pub unsafe fn slider(dc:Hdc,t:Rect,from:f64,value:f64,enabled:bool){
    let y=t.top+t.height()/2;let at=|f:f64|t.left+(t.width()as f64*f.clamp(0.0,1.0)).round()as i32;let(a,b)=(at(from),at(value));
    rounded(dc,Rect::new(t.left,y-2,t.right,y+2),border(),2);
    if !enabled{return}if a!=b{rounded(dc,Rect::new(a.min(b),y-2,a.max(b),y+2),accent(),2);}
    knob(dc,b,y,8,control());knob(dc,b,y,6,accent());
}
pub unsafe fn label(dc:Hdc,s:&str,r:Rect,color:u32,size:i32,weight:i32,align:u32){label_font(dc,s,r,color,size,weight,align,"Segoe UI")}
#[allow(clippy::too_many_arguments)]
pub unsafe fn label_font(dc:Hdc,s:&str,r:Rect,color:u32,size:i32,weight:i32,align:u32,font_name:&str){
    let mut r=to_px(r);if r.width()<=0||r.height()<=0{return}let font=make_font(font_name,size,weight);
    let old=if font.is_null(){ptr::null_mut()}else{SelectObject(dc,font)};
    SetBkMode(dc,1);SetTextColor(dc,color);let text=wide(s);DrawTextW(dc,text.as_ptr(),(text.len()-1)as i32,&mut r,align|4|0x20|0x800|0x8000);
    if !font.is_null(){if !old.is_null(){SelectObject(dc,old);}DeleteObject(font);}
}
pub unsafe fn make_font(name:&str,size:i32,weight:i32)->Handle{CreateFontW(-dp(size),0,0,0,weight,0,0,0,1,0,0,5,0,wide(name).as_ptr())}
pub unsafe fn brand(dc:Hdc,x:i32,y:i32,size:i32){
    let h=LoadIconW(GetModuleHandleW(ptr::null()),1usize as *const u16);
    if h.is_null()||DrawIconEx(dc,dp(x),dp(y),h,dp(size),dp(size),0,ptr::null_mut(),3)==0{
        boxed(dc,Rect::new(x,y,x+size,y+size),control(),border(),5);label(dc,"R",Rect::new(x,y,x+size,y+size),accent(),16,800,1)
    }
}
pub fn glyph(a:Action,on:bool)->&'static str{match a{
    Action::Open=>"\u{E8E5}",Action::Folder=>"\u{EC50}",Action::Gallery=>"\u{E80A}",Action::Filmstrip=>"\u{E8B2}",Action::Rotate=>"\u{E7AD}",Action::RotateLeft=>"\u{E7A7}",
    Action::CopyImage|Action::CopyFile=>"\u{E8C8}",Action::Info=>"\u{E946}",Action::More=>"\u{E712}",Action::Prev=>"\u{E76B}",Action::Next=>"\u{E76C}",Action::Slide=>if on{"\u{E769}"}else{"\u{E768}"},
    Action::Fit=>"\u{E9A6}",Action::Minus=>"\u{E71F}",Action::Plus=>"\u{E8A3}",Action::Full=>"\u{E740}",Action::Minimize=>"\u{E921}",Action::Maximize=>if on{"\u{E923}"}else{"\u{E922}"},Action::Close=>"\u{E8BB}",
    Action::Edit=>"\u{E70F}",Action::Leave=>"\u{E72B}",Action::Viewer=>"\u{E91B}",Action::Undo=>"\u{E7A7}",Action::Redo=>"\u{E7A6}",Action::Reset=>"\u{E777}",Action::DeleteFile=>"\u{E74D}",Action::Share=>"\u{E72D}",Action::Print=>"\u{E749}",
    Action::SaveMenu|Action::Save|Action::SaveAs|Action::SaveOriginal=>"\u{E74E}",Action::OpenWith=>"\u{E7AC}",Action::CopyPath=>"\u{E71B}",Action::Reveal=>"\u{EC50}",Action::ResizeCustom=>"\u{E799}",Action::Wallpaper=>"\u{E91B}",
    Action::Engine=>"\u{E950}",Action::Update=>"\u{E895}",Action::SortMenu|Action::Sort(_)=>"\u{E8CB}",Action::ThemeMenu|Action::Theme(_)=>"\u{E793}",Action::Crop=>"\u{E7A8}",Action::AdjustTab=>"\u{E706}",Action::Filters=>"\u{E771}",Action::Pen=>"\u{ED63}",
    Action::RatioMenu|Action::Ratio(_)=>"\u{E799}",Action::Compare=>"\u{E890}",_=>""}}
/// Botón de barra: icono solo, o icono con texto en los que lo necesitan.
pub unsafe fn button(dc:Hdc,b:&Button,over:Option<Action>){
    let over=b.enabled&&over==Some(b.action);let r=b.rect;let icon=glyph(b.action,b.on);
    match b.action{
        Action::Minimize|Action::Maximize|Action::Close=>{
            let red=over&&b.action==Action::Close;if over{fill(dc,r,if red{rgb(196,43,28)}else{hover()});}
            label_font(dc,icon,r,if red{rgb(255,255,255)}else{fore()},10,400,1,ICONS)
        }
        Action::PenColor(n)=>{let(cx,cy)=(r.left+r.width()/2,r.top+r.height()/2);if b.on{knob(dc,cx,cy,17,accent());knob(dc,cx,cy,15,surface());}knob(dc,cx,cy,12,border());let c=PEN_COLORS[n as usize];knob(dc,cx,cy,11,rgb(c[2],c[1],c[0]));}
        Action::PenSize(n)=>{if b.on||over{rounded(dc,r,if b.on{accent_soft()}else{hover()},5);}knob(dc,r.left+r.width()/2,r.top+r.height()/2,3+n as i32*3,if b.on{accent()}else{fore()});}
        Action::SaveMenu=>{
            rounded(dc,r,if !b.enabled{control()}else if over{accent_hover()}else{accent()},5);let fg=if b.enabled{on_accent()}else{disabled()};
            label(dc,"Guardar",Rect::new(r.left+14,r.top,r.right-28,r.bottom),fg,14,600,0);label_font(dc,"\u{E70D}",Rect::new(r.right-29,r.top+1,r.right-9,r.bottom),fg,10,400,1,ICONS)
        }
        Action::Crop|Action::AdjustTab|Action::Filters|Action::Pen=>{
            if over&&!b.on{rounded(dc,r,hover(),5);}let fg=if !b.enabled{disabled()}else if b.on{accent()}else{fore()};
            label_font(dc,icon,Rect::new(r.left+6,r.top,r.left+28,r.bottom),fg,15,400,1,ICONS);label(dc,b.label,Rect::new(r.left+31,r.top,r.right-2,r.bottom),fg,14,if b.on{600}else{400},0);
            if b.on{rounded(dc,Rect::new(r.left+10,r.bottom+3,r.right-10,r.bottom+6),accent(),1);}
        }
        Action::Edit|Action::RatioMenu|Action::ResizeCustom|Action::Compare|Action::CancelAdjust|Action::CopyImage|Action::CopyPath|Action::Reveal=>{
            let bg=if over{hover()}else if b.on{accent_soft()}else{control()};rounded(dc,r,bg,5);
            let fg=if !b.enabled{disabled()}else if b.on||b.action==Action::Edit{accent()}else{fore()};
            let left=if icon.is_empty(){r.left+14}else{label_font(dc,icon,Rect::new(r.left+8,r.top,r.left+30,r.bottom),fg,15,400,1,ICONS);r.left+35};
            label(dc,b.label,Rect::new(left,r.top,r.right-4,r.bottom),fg,14,400,0)
        }
        Action::Actual=>{if over{rounded(dc,r,hover(),5);}label(dc,&b.text,r,if b.enabled{fore()}else{disabled()},13,400,1)}
        _=>{
            if over||b.on&&b.enabled{rounded(dc,r,if over{hover()}else{accent_soft()},5);}
            let fg=if !b.enabled{disabled()}else if b.on{accent()}else{fore()};
            if matches!(b.action,Action::Flip|Action::FlipV){flip_icon(dc,r,b.action==Action::Flip,fg)}else{label_font(dc,icon,r,fg,16,400,1,ICONS)}
        }
    }
}
/// Dos triángulos enfrentados con el eje en medio.
unsafe fn flip_icon(dc:Hdc,r:Rect,horizontal:bool,color:u32){
    let(cx,cy)=(dp(r.left+r.width()/2),dp(r.top+r.height()/2));let n=dp(8);
    for i in 0..n{let d=dp(2)+i;let half=i*7/8;
        for s in[-1,1]{let hollow=s==1&&i<n-1;let dot=|a:i32,b:i32|{let q=if horizontal{Rect::new(cx+s*d,cy+a,cx+s*d+1,cy+b)}else{Rect::new(cx+a,cy+s*d,cx+b,cy+s*d+1)};fill_px(dc,q,color)};if hollow{dot(-half-1,-half+1);dot(half-1,half+1)}else{dot(-half,half+1)}}}
    fill_px(dc,if horizontal{Rect::new(cx,cy-n,cx+1,cy+n)}else{Rect::new(cx-n,cy,cx+n,cy+1)},color);
}
pub const PEN_COLORS:[[u8;4];6]=[[70,75,245,255],[60,190,250,255],[110,200,90,255],[235,140,50,255],[255,255,255,255],[25,25,25,255]];
pub unsafe fn draw_crop(dc:Hdc,c:Rect,d:Rect){
    let mut clip=Rect::default();GetClipBox(dc,&mut clip);
    for r in[Rect::new(d.left,d.top,d.right,c.top),Rect::new(d.left,c.bottom,d.right,d.bottom),Rect::new(d.left,c.top,c.left,c.bottom),Rect::new(c.right,c.top,d.right,c.bottom)]{shade_px(dc,Rect::new(r.left.max(clip.left),r.top.max(clip.top),r.right.min(clip.right),r.bottom.min(clip.bottom)),150);}
    let white=rgb(255,255,255);outline_px(dc,c,white,dp(1));
    for i in[1,2]{let x=c.left+c.width()*i/3;let y=c.top+c.height()*i/3;fill_px(dc,Rect::new(x,c.top,x+1,c.bottom),rgb(190,194,198));fill_px(dc,Rect::new(c.left,y,c.right,y+1),rgb(190,194,198));}
    // Esquinas en ángulo y topes en los bordes, por fuera del marco.
    let (len,t)=(dp(22),dp(4));
    for(x,y,sx,sy)in[(c.left,c.top,1,1),(c.right,c.top,-1,1),(c.left,c.bottom,1,-1),(c.right,c.bottom,-1,-1)]{
        let span=|a:i32,s:i32,l:i32|{let start=a-s*t;let end=start+s*l;(start.min(end),start.max(end))};
        let(xa,xb)=span(x,sx,len);let(ya,yb)=span(y,sy,t);fill_px(dc,Rect::new(xa,ya,xb,yb),white);
        let(xa,xb)=span(x,sx,t);let(ya,yb)=span(y,sy,len);fill_px(dc,Rect::new(xa,ya,xb,yb),white);
    }
    let(mx,my,half)=((c.left+c.right)/2,(c.top+c.bottom)/2,dp(12));
    if c.width()>len*3{fill_px(dc,Rect::new(mx-half,c.top-t,mx+half,c.top),white);fill_px(dc,Rect::new(mx-half,c.bottom,mx+half,c.bottom+t),white);}
    if c.height()>len*3{fill_px(dc,Rect::new(c.left-t,my-half,c.left,my+half),white);fill_px(dc,Rect::new(c.right,my-half,c.right+t,my+half),white);}
}
/// Miniatura que llena el cuadro recortando lo que sobra.
pub unsafe fn draw_cover(dc:Hdc,im:&Image,d:Rect){
    if d.width()<=0||d.height()<=0||im.width==0||im.height==0{return}
    let (iw,ih)=(im.width as i64,im.height as i64);let(dw,dh)=(i64::from(d.width()),i64::from(d.height()));
    let(w,h)=if iw*dh>ih*dw{((ih*dw/dh).max(1),ih)}else{(iw,(iw*dh/dw).max(1))};
    stretch(dc,im,&im.display_pixels(),d,Rect::new(((iw-w)/2)as i32,((ih-h)/2)as i32,((iw+w)/2)as i32,((ih+h)/2)as i32),false)
}
pub unsafe fn draw_pixels(dc:Hdc,im:&Image,pixels:&[u8],d:Rect,fast:bool){stretch(dc,im,pixels,d,Rect::new(0,0,im.width as i32,im.height as i32),fast)}
unsafe fn stretch(dc:Hdc,im:&Image,pixels:&[u8],d:Rect,s:Rect,fast:bool){
    if d.width()<=0||d.height()<=0||pixels.len()<im.width as usize*im.height as usize*4{return}
    // Se entregan solo las filas usadas: así el origen vertical nunca es ambiguo.
    let stride=im.width as usize*4;let rows=&pixels[s.top as usize*stride..s.bottom as usize*stride];
    let info=BitmapInfo{size:40,width:im.width as i32,height:-s.height(),planes:1,bits:32,compression:0,image_size:rows.len()as u32,xppm:0,yppm:0,used:0,important:0,color:0};
    SetStretchBltMode(dc,if fast{3}else{4});SetBrushOrgEx(dc,0,0,ptr::null_mut());
    StretchDIBits(dc,d.left,d.top,d.width(),d.height(),s.left,0,s.width(),s.height(),rows.as_ptr().cast(),&info,0,SRCCOPY);
}
