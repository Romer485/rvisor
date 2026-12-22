//! Imágenes animadas (GIF y WebP) y WebP fijo, con decodificadores en Rust puro.
use crate::decode::Image;
use std::{fs::File,io::{BufReader,Read},path::Path};

/// Memoria máxima para todos los cuadros; por encima se muestra solo el primero.
const MAX_BYTES:usize=320*1024*1024;
pub struct Animation{pub frames:Vec<(Vec<u8>,u32)>}

fn swap(p:&mut[u8]){for c in p.chunks_exact_mut(4){c.swap(0,2)}}
fn delay(ms:u32)->u32{if ms<20{100}else{ms}}
pub fn is_webp(path:&Path)->bool{let mut h=[0u8;12];File::open(path).and_then(|mut f|f.read_exact(&mut h)).is_ok()&&&h[..4]==b"RIFF"&&&h[8..]==b"WEBP"}
fn is_gif(path:&Path)->bool{let mut h=[0u8;4];File::open(path).and_then(|mut f|f.read_exact(&mut h)).is_ok()&&&h==b"GIF8"}

pub struct WebP{pub image:Image,pub icc:Option<Vec<u8>>,pub orientation:u16}
type Decoder=image_webp::WebPDecoder<BufReader<File>>;
fn open_webp(path:&Path)->Result<Decoder,String>{
    let f=File::open(path).map_err(|e|e.to_string())?;
    let mut d=Decoder::new(BufReader::new(f)).map_err(|e|format!("WebP no válido: {e}"))?;d.set_memory_limit(700*1024*1024);Ok(d)
}
/// Pasa los píxeles del decodificador (RGB o RGBA) a BGRA.
fn bgra(buf:&[u8],alpha:bool)->Vec<u8>{
    if alpha{let mut v=buf.to_vec();swap(&mut v);v}else{let mut v=Vec::with_capacity(buf.len()/3*4);for p in buf.chunks_exact(3){v.extend_from_slice(&[p[2],p[1],p[0],255])}v}
}
pub fn webp(path:&Path)->Result<WebP,String>{
    let mut d=open_webp(path)?;let(w,h)=d.dimensions();
    if u64::from(w)*u64::from(h)>160_000_000{return Err("Imagen demasiado grande para esta versión".into())}
    let mut buf=vec![0;d.output_buffer_size().ok_or("Imagen demasiado grande")?];
    d.read_image(&mut buf).map_err(|e|format!("WebP no válido: {e}"))?;
    let orientation=d.exif_metadata().ok().flatten().and_then(|e|crate::meta::tiff_orientation(e.strip_prefix(b"Exif\0\0").unwrap_or(&e))).unwrap_or(1);
    let icc=d.icc_profile().ok().flatten();
    Ok(WebP{image:Image{original_width:w,original_height:h,width:w,height:h,pixels:bgra(&buf,d.has_alpha()),capture_date:None},icc,orientation})
}
/// Cuadros de una animación, o None si la imagen es fija o no cabe en memoria.
pub fn load(path:&Path)->Option<Animation>{if is_gif(path){gif_frames(path)}else if is_webp(path){webp_frames(path)}else{None}}
fn webp_frames(path:&Path)->Option<Animation>{
    let mut d=open_webp(path).ok()?;if !d.is_animated()||d.num_frames()<2{return None}
    let(w,h)=d.dimensions();if (w as usize*h as usize*4).checked_mul(d.num_frames()as usize)?>MAX_BYTES{return None}
    let mut buf=vec![0;d.output_buffer_size()?];let mut frames=Vec::new();
    for _ in 0..d.num_frames(){let Ok(ms)=d.read_frame(&mut buf)else{break};frames.push((bgra(&buf,d.has_alpha()),delay(ms)));}
    (frames.len()>1).then_some(Animation{frames})
}
fn gif_frames(path:&Path)->Option<Animation>{
    let mut o=gif::DecodeOptions::new();o.set_color_output(gif::ColorOutput::RGBA);
    let mut d=o.read_info(BufReader::new(File::open(path).ok()?)).ok()?;
    let(w,h)=(d.width()as usize,d.height()as usize);let mut canvas=vec![0u8;w*h*4];let mut frames:Vec<(Vec<u8>,u32)>=Vec::new();
    while let Ok(Some(f))=d.read_next_frame(){
        if (frames.len()+1)*canvas.len()>MAX_BYTES{return None}
        let before=(f.dispose==gif::DisposalMethod::Previous).then(||canvas.clone());
        let(fx,fy,fw,fh)=(f.left as usize,f.top as usize,f.width as usize,f.height as usize);
        for y in 0..fh.min(h.saturating_sub(fy)){for x in 0..fw.min(w.saturating_sub(fx)){
            let s=(y*fw+x)*4;let t=((y+fy)*w+x+fx)*4;
            if let Some(p)=f.buffer.get(s..s+4){if p[3]!=0{canvas[t..t+4].copy_from_slice(&[p[2],p[1],p[0],255]);}}
        }}
        frames.push((canvas.clone(),delay(u32::from(f.delay)*10)));
        match f.dispose{
            gif::DisposalMethod::Background=>for y in fy..(fy+fh).min(h){let a=(y*w+fx.min(w))*4;let b=(y*w+(fx+fw).min(w))*4;canvas[a..b].fill(0);},
            gif::DisposalMethod::Previous=>if let Some(b)=before{canvas=b},_=>{}
        }
    }
    (frames.len()>1).then_some(Animation{frames})
}
