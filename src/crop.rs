//! Crop in source-image pixels. Bounds are half-open, never screen coordinates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Crop { pub x:u32, pub y:u32, pub w:u32, pub h:u32 }
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ratio { Free, Square, FourThree, ThreeTwo, Wide, Portrait }
impl Ratio { fn units(self)->Option<(u32,u32)> { match self { Self::Free=>None,Self::Square=>Some((1,1)),Self::FourThree=>Some((4,3)),Self::ThreeTwo=>Some((3,2)),Self::Wide=>Some((16,9)),Self::Portrait=>Some((9,16)) } } }
#[derive(Clone, Copy, Debug)] pub enum Corner { TL, TR, BL, BR }
#[derive(Clone, Copy, Debug)] pub enum Edge{Left,Right,Top,Bottom}
#[derive(Clone, Copy, Debug)] pub enum Gesture { Move { start:(i32,i32), crop:Crop }, Resize { anchor:(i32,i32) }, Edge{edge:Edge,crop:Crop} }
impl Crop {
    pub fn full(w:u32,h:u32)->Self {Self{x:0,y:0,w,h}}
    pub fn fit_ratio(self,ratio:Ratio)->Self {
        let Some((n,d))=ratio.units() else{return self}; let u=(self.w/n).min(self.h/d);
        if u==0{return self}let (w,h)=(u*n,u*d);Self{x:self.x+(self.w-w)/2,y:self.y+(self.h-h)/2,w,h}
    }
    pub fn reaspect(self,ratio:Ratio,iw:u32,ih:u32)->Self{let Some((n,d))=ratio.units()else{return self};let max=(iw/n).min(ih/d);if max==0{return self}let units=((self.w as f64*self.h as f64/(n as f64*d as f64)).sqrt().round()as u32).clamp(1,max);let(w,h)=(units*n,units*d);let cx=self.x as f64+self.w as f64/2.0;let cy=self.y as f64+self.h as f64/2.0;Self{x:(cx-w as f64/2.0).round().clamp(0.0,(iw-w)as f64)as u32,y:(cy-h as f64/2.0).round().clamp(0.0,(ih-h)as f64)as u32,w,h}}
    pub fn anchor(self,c:Corner)->(i32,i32) {let(x,y,r,b)=(self.x as i32,self.y as i32,(self.x+self.w)as i32,(self.y+self.h)as i32);match c{Corner::TL=>(r,b),Corner::TR=>(x,b),Corner::BL=>(r,y),Corner::BR=>(x,y)}}
    pub fn shift(self,delta:(i32,i32),w:u32,h:u32)->Self {
        Self{x:(self.x as i32+delta.0).clamp(0,w.saturating_sub(self.w)as i32)as u32,y:(self.y as i32+delta.1).clamp(0,h.saturating_sub(self.h)as i32)as u32,..self}
    }
}
pub fn drag_edge(c:Crop,edge:Edge,point:(i32,i32),iw:u32,ih:u32,ratio:Ratio)->Crop{
    let(x,y,r,b)=(c.x,c.y,c.x+c.w,c.y+c.h);
    let horizontal=matches!(edge,Edge::Left|Edge::Right);
    let (mut w,mut h)=(c.w,c.h);
    match edge{Edge::Left=>w=r-point.0.clamp(0,r.saturating_sub(1)as i32)as u32,Edge::Right=>w=point.0.clamp((x+1)as i32,iw as i32)as u32-x,Edge::Top=>h=b-point.1.clamp(0,b.saturating_sub(1)as i32)as u32,Edge::Bottom=>h=point.1.clamp((y+1)as i32,ih as i32)as u32-y}
    if let Some((n,d))=ratio.units(){
        let maxw=match edge{Edge::Left=>r,Edge::Right=>iw-x,_=>iw};
        let maxh=match edge{Edge::Top=>b,Edge::Bottom=>ih-y,_=>ih};
        let max=(maxw/n).min(maxh/d);if max==0{return c}
        let u=if horizontal{(w as f64/n as f64).round()as u32}else{(h as f64/d as f64).round()as u32};
        let u=u.clamp(1,max);w=u*n;h=u*d;
    }
    let nx=match edge{Edge::Left=>r-w,Edge::Right=>x,_=>((x as i64+r as i64-w as i64)/2).clamp(0,(iw-w)as i64)as u32};
    let ny=match edge{Edge::Top=>b-h,Edge::Bottom=>y,_=>((y as i64+b as i64-h as i64)/2).clamp(0,(ih-h)as i64)as u32};
    Crop{x:nx,y:ny,w,h}
}
pub fn drag(anchor:(i32,i32),point:(i32,i32),iw:u32,ih:u32,ratio:Ratio)->Option<Crop>{
    let (ax,ay)=(anchor.0.clamp(0,iw as i32),anchor.1.clamp(0,ih as i32));
    let (px,py)=(point.0.clamp(0,iw as i32),point.1.clamp(0,ih as i32));
    let (sx,sy)=(if px>=ax{1}else{-1},if py>=ay{1}else{-1});
    let (mut w,mut h)=((px-ax).unsigned_abs(),(py-ay).unsigned_abs());
    if let Some((n,d))=ratio.units(){
        let max_w=if sx>0{iw-ax as u32}else{ax as u32};let max_h=if sy>0{ih-ay as u32}else{ay as u32};
        let max_u=(max_w/n).min(max_h/d);if max_u==0{return None}
        let u=((w as f64*n as f64+h as f64*d as f64)/(n*n+d*d)as f64).round()as u32;
        let u=u.clamp(1,max_u);w=u*n;h=u*d;
    }
    if w==0||h==0{return None}let x=(ax+(sx*w as i32).min(0))as u32;let y=(ay+(sy*h as i32).min(0))as u32;
    Some(Crop{x,y,w,h})
}
pub fn map_boundary(x:i32,y:i32,rect:crate::win::Rect,w:u32,h:u32)->Option<(i32,i32)>{
    if rect.width()<=0||rect.height()<=0{return None}
    Some((((x-rect.left)as f64*w as f64/rect.width()as f64).round().clamp(0.0,w as f64)as i32,((y-rect.top)as f64*h as f64/rect.height()as f64).round().clamp(0.0,h as f64)as i32))
}
pub fn to_screen(c:Crop,d:crate::win::Rect,w:u32,h:u32)->crate::win::Rect{
    let x=|v:u32| d.left+(v as f64*d.width()as f64/w.max(1)as f64).round()as i32;
    let y=|v:u32| d.top+(v as f64*d.height()as f64/h.max(1)as f64).round()as i32;
    crate::win::Rect::new(x(c.x),y(c.y),x(c.x+c.w),y(c.y+c.h))
}
#[cfg(test)] mod tests { use super::*; use crate::win::Rect;
    #[test]fn half_open_edges(){assert_eq!(drag((0,0),(4000,3000),4000,3000,Ratio::Free),Some(Crop::full(4000,3000)));assert_eq!(drag((4000,3000),(-5,-1),4000,3000,Ratio::Free),Some(Crop::full(4000,3000)));}
    #[test]fn lock_ratio_and_bounds(){for r in [Ratio::Square,Ratio::FourThree,Ratio::ThreeTwo,Ratio::Wide]{let c=drag((3800,2800),(15000,15000),4000,3000,r).unwrap();let(n,d)=r.units().unwrap();assert_eq!(c.w*d,c.h*n);assert!(c.x+c.w<=4000&&c.y+c.h<=3000);}}
    #[test]fn map_stable_with_zoom(){let c=Crop{x:200,y:300,w:1600,h:1200};for d in [Rect::new(20,40,820,640),Rect::new(-800,-900,3200,2100)]{let s=to_screen(c,d,4000,3000);assert_eq!(map_boundary(s.left,s.top,d,4000,3000),Some((200,300)));assert_eq!(map_boundary(s.right,s.bottom,d,4000,3000),Some((1800,1500)));}}
    #[test]fn move_clamps(){let c=Crop{x:20,y:30,w:200,h:100};assert_eq!(c.shift((-999,999),400,300),Crop{x:0,y:200,w:200,h:100});}
    #[test]fn ratio_change_keeps_center(){let c=Crop{x:1000,y:750,w:2000,h:1500};let r=c.reaspect(Ratio::Wide,4000,3000);assert_eq!(r.w*9,r.h*16);assert!((2*r.x+r.w).abs_diff(2*c.x+c.w)<=1);assert!((2*r.y+r.h).abs_diff(2*c.y+c.h)<=1);}
    #[test]fn edge_handles_preserve_bounds(){let c=Crop{x:100,y:100,w:200,h:150};let r=drag_edge(c,Edge::Left,(150,0),400,300,Ratio::Free);assert_eq!(r,Crop{x:150,y:100,w:150,h:150});for edge in [Edge::Left,Edge::Right,Edge::Top,Edge::Bottom]{let r=drag_edge(c,edge,(999,999),400,300,Ratio::Portrait);assert_eq!(r.w*16,r.h*9);assert!(r.x+r.w<=400&&r.y+r.h<=300)}}
}
