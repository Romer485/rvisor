//! Local, model-free color and geometric editing. The preview is bounded;
//! full-resolution pixels are changed only when an edit is committed.
use crate::decode::Image;

#[derive(Debug,Clone,Copy,Default,PartialEq,Eq)]
pub struct Adjustments(pub [i32;5]);
pub const LABELS:[&str;5]=["Brillo","Contraste","Saturación","Temperatura","Exposición"];
impl Adjustments {
    pub fn is_neutral(self)->bool{self==Self::default()}
    pub fn preset(index:usize)->Self{Self(match index{
        1=>[6,12,22,6,0],       // vivid
        2=>[3,5,5,40,0],       // warm
        3=>[1,7,2,-38,0],      // cool
        4=>[0,12,-100,0,0],    // monochrome
        5=>[9,-16,-24,18,0],   // faded
        _=>[0;5],
    })}
    pub fn apply(self,pixels:&mut[u8]){
        if self.is_neutral(){return}
        let [b,c,s,t,e]=self.0.map(|v|v.clamp(-100,100)as f32);
        let brightness=b*0.85;let contrast=(1.0+c*0.009).max(0.1);
        let saturation=(1.0+s*0.01).max(0.0);
        let exposure=2.0f32.powf(e/100.0);let warmth=t*0.35;
        let worker=|part:&mut[u8]|{for p in part.chunks_exact_mut(4){
            let gray=0.114*p[0]as f32+0.587*p[1]as f32+0.299*p[2]as f32;
            for (i,ch) in p[..3].iter_mut().enumerate(){
                let temp=match i{0=>-warmth,2=>warmth,_=>0.0};
                let v=gray+(*ch as f32-gray)*saturation;
                *ch=(((v*exposure-127.5)*contrast+127.5+brightness)+temp).round().clamp(0.0,255.0)as u8;
            }
        }};
        // Threads are created only for expensive operations and joined before
        // publishing the image. Small previews avoid thread overhead.
        let n=std::thread::available_parallelism().map_or(1,|n|n.get()).min(4);
        if pixels.len()>=6_000_000&&n>1{
            let chunk=pixels.len().div_ceil(n).div_ceil(4)*4;
            std::thread::scope(|scope|{for part in pixels.chunks_mut(chunk){let w=&worker;scope.spawn(move||w(part));}});
        }else{worker(pixels)}
    }
}
pub fn preview_base(image:&Image)->Image{
    let max=image.width.max(image.height);
    if max>1280{
        let w=(u64::from(image.width)*1280/u64::from(max)).max(1)as u32;
        let h=(u64::from(image.height)*1280/u64::from(max)).max(1)as u32;
        if let Some(mut out)=image.resized(w,h){out.original_width=image.original_width;out.original_height=image.original_height;return out}
    }image.clone()
}
/// Straighten by inverse mapping into the original-size canvas. Outside pixels
/// become transparent rather than invented. Bilinear interpolation uses alpha.
pub fn straighten(image:&mut Image,degrees:f32)->bool{
    if !degrees.is_finite()||degrees.abs()>45.0{return false}
    if degrees.abs()<0.01{return true}
    let (w,h)=(image.width as usize,image.height as usize);
    if w==0||h==0{return false}
    let (s,c)=degrees.to_radians().sin_cos();let(cx,cy)=((w-1)as f32/2.0,(h-1)as f32/2.0);
    let mut out=vec![0u8;image.pixels.len()];let src=&image.pixels;
    let worker=|first:usize,part:&mut[u8]|{for(y,row)in part.chunks_exact_mut(w*4).enumerate(){
        let dy=(first+y)as f32-cy;
        for (x,p) in row.chunks_exact_mut(4).enumerate(){let dx=x as f32-cx;
            let sx=c*dx+s*dy+cx;let sy=-s*dx+c*dy+cy;
            if sx<0.0||sy<0.0||sx>(w-1)as f32||sy>(h-1)as f32{continue}
            let x0=sx.floor()as usize;let y0=sy.floor()as usize;let x1=(x0+1).min(w-1);let y1=(y0+1).min(h-1);let fx=sx-x0 as f32;let fy=sy-y0 as f32;
            let samples=[(x0,y0,(1.0-fx)*(1.0-fy)),(x1,y0,fx*(1.0-fy)),(x0,y1,(1.0-fx)*fy),(x1,y1,fx*fy)];
            let mut a=0.0;let mut rgb=[0.0;3];
            for (ix,iy,k) in samples{let i=(iy*w+ix)*4;let alpha=src[i+3]as f32*k;a+=alpha;for j in 0..3{rgb[j]+=alpha*src[i+j]as f32;}}
            p[3]=a.round().clamp(0.0,255.0)as u8;if a>0.0{for j in 0..3{p[j]=(rgb[j]/a).round().clamp(0.0,255.0)as u8;}}
        }
    }};
    let n=std::thread::available_parallelism().map_or(1,|n|n.get()).min(4);
    if out.len()>6_000_000&&n>1{let rows=h.div_ceil(n);let stride=w*4;std::thread::scope(|scope|{for(i,part) in out.chunks_mut(rows*stride).enumerate(){let f=&worker;scope.spawn(move||f(i*rows,part));}});}else{worker(0,&mut out)}
    image.pixels=out;true
}

#[cfg(test)]
mod tests{
    use super::*;
    #[test]fn color_preserves_alpha_and_neutral_bytes(){let mut p=vec![10,100,200,12,40,30,10,255];let original=p.clone();Adjustments::default().apply(&mut p);assert_eq!(p,original);Adjustments::preset(4).apply(&mut p);assert_eq!(p[0],p[1]);assert_eq!(p[1],p[2]);assert_eq!(p[3],12);assert_eq!(p[7],255);}
    #[test]fn straighten_preserves_size_and_transparency(){let mut i=Image{original_width:7,original_height:7,width:7,height:7,pixels:vec![255;7*7*4],capture_date:None};assert!(straighten(&mut i,30.0));assert_eq!((i.width,i.height),(7,7));assert_eq!(i.pixels[3],0);assert_eq!(i.pixels[(3*7+3)*4+3],255);}
}
