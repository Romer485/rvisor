// Adaptive, viewport-bounded Lanczos3 resampling. No external runtime or crates.
// Input is the opaque, composited BGRA display buffer; original pixels never change.
// A single output frame is cached by the UI (not per zoom factor).
use crate::{decode::Image,win::Rect};
use std::collections::VecDeque;

const MAX_VIEW_PIXELS: u64 = 9_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key { rev:u64, dest:[i32;4], visible:[i32;4] }
impl Key {
    pub fn new(rev:u64, dest:Rect, clip:Rect, iw:u32, ih:u32)->Option<Self>{
        // Integer 1:1 is always an exact native blit; no filtering.
        if dest.width()==iw as i32 && dest.height()==ih as i32{return None}
        let vis=Rect::new(dest.left.max(clip.left),dest.top.max(clip.top),dest.right.min(clip.right),dest.bottom.min(clip.bottom));
        if dest.width()<=0||dest.height()<=0||vis.width()<=0||vis.height()<=0||vis.width() as u64*vis.height() as u64>MAX_VIEW_PIXELS{return None}
        Some(Self{rev,dest:[dest.left,dest.top,dest.right,dest.bottom],visible:[vis.left,vis.top,vis.right,vis.bottom]})
    }
    pub fn rect(self)->Rect{Rect::new(self.visible[0],self.visible[1],self.visible[2],self.visible[3])}
}
pub struct Frame{pub key:Key,pub image:Image,pub serial:u64}
#[derive(Clone)] struct Weights{first:usize,values:Vec<f32>}

fn sinc(x:f64)->f64{if x.abs()<1e-8{1.0}else{let z=std::f64::consts::PI*x;z.sin()/z}}
fn weights(src:usize,dst:usize,offset:usize,count:usize)->Vec<Weights>{
    let step=src as f64/dst as f64;
    let span=step.max(1.0);
    (offset..offset+count).map(|u|{
        let center=(u as f64+0.5)*step-0.5;
        if src==dst {return Weights{first:u.min(src-1),values:vec![1.]}}
        // Clamp sample coordinates at the physical image edge, not the viewport.
        let from=(center-3.*span).ceil() as isize;
        let to=(center+3.*span).floor() as isize;
        let first=from.clamp(0,(src-1) as isize) as usize;
        let last=to.clamp(0,(src-1) as isize) as usize;
        let mut out=vec![0f32;last-first+1];let mut sum=0f64;
        for i in from..=to{
            let x=(center-i as f64)/span;
            if x.abs()>=3. {continue}
            let w=sinc(x)*sinc(x/3.);let idx=i.clamp(0,(src-1) as isize) as usize-first;
            out[idx]+=w as f32;sum+=w;
        }
        if sum.abs()>1e-9{for w in &mut out{*w/=sum as f32;}}
        else{out.fill(0.);out[(center.round().clamp(first as f64,last as f64) as usize)-first]=1.;}
        Weights{first,values:out}
    }).collect()
}

fn horizontal(row:&[u8], xs:&[Weights], out:&mut Vec<[f32;3]>){
    out.clear();out.reserve(xs.len().saturating_sub(out.capacity()));
    for s in xs {
        let mut b=0.;let mut g=0.;let mut r=0.;
        for (i,&k) in s.values.iter().enumerate(){
            let p=(s.first+i)*4;
            b+=row[p] as f32*k;g+=row[p+1] as f32*k;r+=row[p+2] as f32*k;
        }
        out.push([b,g,r]);
    }
}
fn render_band(src:&[u8],iw:usize,xs:&[Weights],ys:&[Weights],out:&mut[u8]){
    let w=xs.len();let stride=iw*4;
    let mut rows:VecDeque<(usize,Vec<[f32;3]>)>=VecDeque::new();
    let mut recycle:Vec<Vec<[f32;3]>>=Vec::new();
    let mut accum=vec![[0f32;3];w];
    for (dy,s) in ys.iter().enumerate(){
        while rows.front().is_some_and(|(id,_)|*id<s.first){
            recycle.push(rows.pop_front().unwrap().1);
        }
        for id in s.first..s.first+s.values.len(){
            if rows.back().is_some_and(|(last,_)|*last>=id){continue}
            let mut row=recycle.pop().unwrap_or_else(||Vec::with_capacity(w));
            horizontal(&src[id*stride..(id+1)*stride],xs,&mut row);rows.push_back((id,row));
        }
        accum.fill([0.;3]);
        for &(id,ref row) in &rows{
            if id<s.first || id>=s.first+s.values.len(){continue}
            let k=s.values[id-s.first];
            for (p,v) in accum.iter_mut().zip(row){p[0]+=v[0]*k;p[1]+=v[1]*k;p[2]+=v[2]*k;}
        }
        for (p,v) in out[dy*w*4..(dy+1)*w*4].chunks_exact_mut(4).zip(&accum){
            p[0]=v[0].round().clamp(0.,255.) as u8;
            p[1]=v[1].round().clamp(0.,255.) as u8;
            p[2]=v[2].round().clamp(0.,255.) as u8;
            p[3]=255;
        }
    }
}

pub fn render(key:Key, image:&Image, pixels:&[u8], serial:u64)->Option<Frame>{
    let r=key.rect();let w=r.width() as usize;let h=r.height() as usize;
    let dw=(key.dest[2]-key.dest[0]) as usize;let dh=(key.dest[3]-key.dest[1]) as usize;
    let iw=image.width as usize;let ih=image.height as usize;
    if iw==0||ih==0||pixels.len()!=iw.checked_mul(ih)?.checked_mul(4)?{return None}
    let xs=weights(iw,dw,(r.left-key.dest[0]) as usize,w);
    let ys=weights(ih,dh,(r.top-key.dest[1]) as usize,h);
    let mut out=Vec::new();let bytes=w.checked_mul(h)?.checked_mul(4)?;
    out.try_reserve_exact(bytes).ok()?;out.resize(bytes,0);
    // Parallel bands bounded at four; one small ring of rows per band.
    let workers=if iw.saturating_mul(ih)>500_000&&w*h>100_000 {
        std::thread::available_parallelism().map_or(1,|v|v.get()).min(4).min(h)
    }else{1};
    if workers>1{
        let band=h.div_ceil(workers);
        std::thread::scope(|scope|{
            for (i,chunk) in out.chunks_mut(band*w*4).enumerate(){
                let start=i*band;let end=(start+band).min(h);let x=&xs;let y=&ys[start..end];
                scope.spawn(move||render_band(pixels,iw,x,y,chunk));
            }
        });
    }else{render_band(pixels,iw,&xs,&ys,&mut out);}
    Some(Frame{key,serial,image:Image{width:w as u32,height:h as u32,original_width:w as u32,original_height:h as u32,pixels:out,capture_date:None}})
}

#[cfg(test)]
mod tests{
    use super::*;
    fn img(w:u32,h:u32,p:impl Fn(u32,u32)->[u8;4])->Image{
        let mut pixels=Vec::new();for y in 0..h{for x in 0..w{pixels.extend_from_slice(&p(x,y));}}
        Image{width:w,height:h,original_width:w,original_height:h,pixels,capture_date:None}
    }
    #[test] fn native_scale_does_not_filter(){
        assert!(Key::new(0,Rect::new(0,0,300,200),Rect::new(0,0,100,100),300,200).is_none());
    }
    #[test] fn constant_colors_stay_exact_at_arbitrary_scale(){
        let im=img(17,19,|_,_|[23,91,204,255]);let d=Rect::new(-4,-7,30,10);
        let k=Key::new(1,d,Rect::new(0,0,30,10),17,19).unwrap();
        let f=render(k,&im,&im.pixels,0).unwrap();
        assert!(f.image.pixels.chunks_exact(4).all(|p|p==[23,91,204,255]));
    }
    #[test] fn clipped_zoom_matches_same_pixels_as_full_render(){
        let im=img(23,15,|x,y|[(x*11)as u8,(y*17)as u8,((x+y)*5)as u8,255]);
        let d=Rect::new(-8,-6,58,43);
        let full=render(Key::new(0,d,d,23,15).unwrap(),&im,&im.pixels,0).unwrap();
        let part=render(Key::new(0,d,Rect::new(0,0,20,14),23,15).unwrap(),&im,&im.pixels,1).unwrap();
        for y in 0..14usize{let start=((y+6)*66+8)*4;assert_eq!(&full.image.pixels[start..start+80],&part.image.pixels[y*80..(y+1)*80]);}
    }
    #[test] fn fine_checker_downsampling_averages_instead_of_aliasing(){
        let im=img(128,128,|x,y|{let v=if (x+y)%2==0{0}else{255};[v,v,v,255]});
        let d=Rect::new(0,0,17,17);let f=render(Key::new(0,d,d,128,128).unwrap(),&im,&im.pixels,0).unwrap();
        for y in 2..15usize{for x in 2..15usize{let v=f.image.pixels[(y*17+x)*4];assert!((125..=130).contains(&v),"{v}");}}
    }
    #[test] fn giant_zoom_only_allocates_visible_buffer(){
        let im=img(30,20,|_,_|[10,20,30,255]);let d=Rect::new(-1000,-1000,2000,1000);
        let f=render(Key::new(0,d,Rect::new(0,0,80,60),30,20).unwrap(),&im,&im.pixels,0).unwrap();
        assert_eq!(f.image.pixels.len(),80*60*4);
    }
}