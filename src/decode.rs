use std::{borrow::Cow, ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr};

type Raw = *mut c_void;
type Hr = i32;

#[repr(C)]
#[derive(Clone,Copy,PartialEq,Eq)]
struct Guid { a: u32, b: u16, c: u16, d: [u8; 8] }
const CLSID_WIC: Guid = Guid { a: 0xcacaf262, b: 0x9370, c: 0x4615, d: [0xa1,0x3b,0x9f,0x55,0x39,0xda,0x4c,0x0a] };
const IID_WIC: Guid = Guid { a: 0xec5ec8a9, b: 0xc395, c: 0x4314, d: [0x9c,0x77,0x54,0xd7,0xa9,0x35,0xff,0x70] };
const BGRA: Guid = Guid { a: 0x6fddc324, b: 0x4e03, c: 0x4bfe, d: [0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,0x0f] };
const BGR32: Guid = Guid { a: 0x6fddc324, b: 0x4e03, c: 0x4bfe, d: [0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,0x0e] };
const BGR24: Guid = Guid { a: 0x6fddc324, b: 0x4e03, c: 0x4bfe, d: [0xb1,0x85,0x3d,0x77,0x76,0x8d,0xc9,0x0c] };
const PNG:Guid=Guid{a:0x1b7cfaf4,b:0x713f,c:0x473c,d:[0xbb,0xcd,0x61,0x37,0x42,0x5f,0xae,0xaf]};
const JPEG:Guid=Guid{a:0x19e4a5aa,b:0x5662,c:0x4fc5,d:[0xa0,0xc0,0x17,0x58,0x02,0x8e,0x10,0x57]};
const BMP:Guid=Guid{a:0x0af1d87e,b:0xfcfe,c:0x4188,d:[0xbd,0xeb,0xa7,0x90,0x64,0x71,0xcb,0xe3]};
const TIFF:Guid=Guid{a:0x163bcc30,b:0xe2e9,c:0x4f0b,d:[0x96,0x1d,0xa3,0xe9,0xfd,0xb7,0x88,0xa3]};

#[link(name = "ole32")]
extern "system" {
    fn CoInitializeEx(reserved: Raw, model: u32) -> Hr;
    fn CoUninitialize();
    fn CoCreateInstance(clsid: *const Guid, outer: Raw, context: u32, iid: *const Guid, result: *mut Raw) -> Hr;
    fn PropVariantClear(value: *mut c_void) -> Hr;
}

struct Apartment(bool);
impl Apartment {
    fn enter() -> Result<Self, String> {
        let hr=unsafe { CoInitializeEx(ptr::null_mut(), 0) };
        if hr as u32==0x80010106 {return Ok(Self(false))}
        check(hr, "Inicializar COM")?;
        Ok(Self(true))
    }
}
impl Drop for Apartment { fn drop(&mut self) { if self.0 {unsafe { CoUninitialize() }} } }

struct Com(Raw);
impl Com {
    fn new(p: Raw) -> Result<Self, String> {
        if p.is_null() { Err("Windows devolvió una interfaz vacía".into()) } else { Ok(Self(p)) }
    }
    unsafe fn slot(&self, i: usize) -> Raw { *(*(self.0 as *const *const Raw)).add(i) }
}
impl Drop for Com {
    fn drop(&mut self) { unsafe {
        let release: unsafe extern "system" fn(Raw) -> u32 = std::mem::transmute(self.slot(2));
        release(self.0);
    }}
}
fn check(hr: Hr, context: &str) -> Result<(), String> {
    if hr < 0 { Err(format!("{context} (0x{:08X})", hr as u32)) } else { Ok(()) }
}

#[derive(Debug,Clone)]
pub struct Image {
    pub original_width: u32, pub original_height: u32,
    pub width: u32, pub height: u32,
    pub pixels: Vec<u8>, // top-down, straight BGRA
    pub capture_date: Option<String>,
}

impl Image {
    pub fn is_full(&self)->bool {(self.width,self.height)==(self.original_width,self.original_height)}
    pub fn display_pixels(&self)->Cow<'_,[u8]> {
        self.display_pixels_editor(false)
    }
    pub fn display_pixels_editor(&self,checker:bool)->Cow<'_,[u8]> {
        if !self.pixels.chunks_exact(4).any(|p|p[3]!=255){return Cow::Borrowed(&self.pixels)}
        let mut out=self.pixels.clone();
        for (i,p) in out.chunks_exact_mut(4).enumerate() {
            let a=u32::from(p[3]);
            let bg=if checker{let tile=(self.width.max(self.height)/44).max(4)as usize;let(x,y)=(i%self.width.max(1)as usize,i/self.width.max(1)as usize);if (x/tile+y/tile)%2==0{184}else{216}}else{28};
            for c in &mut p[..3] {*c=((u32::from(*c)*a+bg*(255-a)+127)/255)as u8;}
            p[3]=255;
        }
        Cow::Owned(out)
    }
    pub fn rotate_clockwise(&mut self) {
        let (w, h) = (self.width as usize, self.height as usize);
        let mut rotated = vec![0u8; self.pixels.len()];
        for y in 0..h { for x in 0..w {
            let from = (y*w + x)*4;
            let to = (x*h + (h-1-y))*4;
            rotated[to..to+4].copy_from_slice(&self.pixels[from..from+4]);
        }}
        self.pixels = rotated;
        std::mem::swap(&mut self.width, &mut self.height);
        std::mem::swap(&mut self.original_width, &mut self.original_height);
    }
    pub fn flip_horizontal(&mut self) {
        let w=self.width as usize;
        for row in self.pixels.chunks_exact_mut(w*4) {
            for x in 0..w/2 { for c in 0..4 {row.swap(x*4+c,(w-1-x)*4+c)} }
        }
    }
    pub fn flip_vertical(&mut self) {
        let stride=self.width as usize*4;let h=self.height as usize;
        for y in 0..h/2 {for x in 0..stride {self.pixels.swap(y*stride+x,(h-1-y)*stride+x)}}
    }
    pub fn crop(&mut self,x:u32,y:u32,w:u32,h:u32)->bool {
        if w==0||h==0||x.checked_add(w).is_none_or(|v|v>self.width)||y.checked_add(h).is_none_or(|v|v>self.height){return false}
        let mut out=Vec::with_capacity(w as usize*h as usize*4);let stride=self.width as usize*4;
        for row in y..y+h {let from=row as usize*stride+x as usize*4;out.extend_from_slice(&self.pixels[from..from+w as usize*4])}
        self.pixels=out;self.width=w;self.height=h;self.original_width=w;self.original_height=h;true
    }
    pub fn half_size(&mut self) {
        let _=self.resize_to((self.width/2).max(1),(self.height/2).max(1));
    }
    pub fn resize_to(&mut self,nw:u32,nh:u32)->bool {
        if (nw,nh)==(self.width,self.height){return true}
        if let Some(out)=self.resized(nw,nh){*self=out;true}else{false}
    }
    pub fn resized(&self,nw:u32,nh:u32)->Option<Image>{
        if nw==0||nh==0||nw>16384||nh>16384||u64::from(nw)*u64::from(nh)>22_000_000{return None}
        if (nw,nh)==(self.width,self.height){return Some(self.clone())}
        let old_w=self.width as usize;let old_h=self.height as usize;
        let axis=|n:u32,old:usize|->Vec<(usize,usize,f32)>{(0..n).map(|i|{let f=((i as f64+0.5)*old as f64/n as f64-0.5).clamp(0.0,(old-1)as f64);let a=f.floor()as usize;(a,(a+1).min(old-1),(f-a as f64)as f32)}).collect()};
        let xs=axis(nw,old_w);let ys=axis(nh,old_h);let mut out=vec![0u8;nw as usize*nh as usize*4];
        for (y,(y0,y1,fy)) in ys.into_iter().enumerate(){for (x,&(x0,x1,fx))in xs.iter().enumerate(){let samples=[((y0*old_w+x0)*4,(1.0-fx)*(1.0-fy)),((y0*old_w+x1)*4,fx*(1.0-fy)),((y1*old_w+x0)*4,(1.0-fx)*fy),((y1*old_w+x1)*4,fx*fy)];let mut a=0.0;let mut rgb=[0.0f32;3];for (i,k)in samples{let weight=self.pixels[i+3]as f32*k;a+=weight;for c in 0..3{rgb[c]+=self.pixels[i+c]as f32*weight;}}let dst=(y*nw as usize+x)*4;out[dst+3]=a.round().clamp(0.0,255.0)as u8;if a>0.0{for c in 0..3{out[dst+c]=(rgb[c]/a).round().clamp(0.0,255.0)as u8;}}}}
        Some(Image{pixels:out,width:nw,height:nh,original_width:nw,original_height:nh,capture_date:self.capture_date.clone()})
    }
    pub fn adjust(&mut self,brightness:f32,contrast:f32,saturation:f32){
        for p in self.pixels.chunks_exact_mut(4){
            let gray=0.114*p[0]as f32+0.587*p[1]as f32+0.299*p[2]as f32;
            for c in &mut p[..3]{
                let v=gray+(*c as f32-gray)*saturation;
                *c=((v-127.5)*contrast+127.5+brightness).clamp(0.0,255.0).round()as u8
            }
        }
    }
}

// The preview pixel buffer is capped at 2560×2560. Full resolution is optional
// and has its own cap so that a tiny compressed file cannot allocate gigabytes.
pub fn decode(path: &Path, _full: bool) -> Result<Image, String> {
    decode_limit(path,true,4096)
}
pub fn thumbnail(path:&Path)->Result<Image,String>{decode_limit(path,false,200)}
fn decode_limit(path: &Path, full: bool, limit:u32) -> Result<Image, String> {
    let _apartment = Apartment::enter()?;
    let name: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe {
        let mut p = ptr::null_mut();
        check(CoCreateInstance(&CLSID_WIC, ptr::null_mut(), 1, &IID_WIC, &mut p), "Abrir WIC")?;
        let factory = Com::new(p)?;
        let open: unsafe extern "system" fn(Raw,*const u16,*const Guid,u32,u32,*mut Raw)->Hr = std::mem::transmute(factory.slot(3));
        p = ptr::null_mut();
        check(open(factory.0,name.as_ptr(),ptr::null(),0x8000_0000,0,&mut p),"No se pudo abrir la imagen")?;
        let decoder = Com::new(p)?;
        let get_frame: unsafe extern "system" fn(Raw,u32,*mut Raw)->Hr = std::mem::transmute(decoder.slot(13));
        p = ptr::null_mut();
        check(get_frame(decoder.0,0,&mut p),"Leer fotograma")?;
        let frame = Com::new(p)?;
        let get_size: unsafe extern "system" fn(Raw,*mut u32,*mut u32)->Hr = std::mem::transmute(frame.slot(3));
        let (mut ow,mut oh)=(0u32,0u32);
        check(get_size(frame.0,&mut ow,&mut oh),"Leer dimensiones")?;
        if ow==0 || oh==0 { return Err("Dimensiones inválidas".into()); }
        if u64::from(ow)*u64::from(oh) > 160_000_000 { return Err("Imagen demasiado grande para esta versión".into()); }
        let max = ow.max(oh);
        let target = if full && u64::from(ow)*u64::from(oh) <= 22_000_000 { max } else { max.min(limit) };
        let w = ((u64::from(ow)*u64::from(target)/u64::from(max)).max(1)) as u32;
        let h = ((u64::from(oh)*u64::from(target)/u64::from(max)).max(1)) as u32;
        let mut scaled = None;
        if (w,h)!=(ow,oh) {
            let create: unsafe extern "system" fn(Raw,*mut Raw)->Hr = std::mem::transmute(factory.slot(11));
            p = ptr::null_mut();
            check(create(factory.0,&mut p),"Crear escala WIC")?;
            let scaler = Com::new(p)?;
            let init: unsafe extern "system" fn(Raw,Raw,u32,u32,u32)->Hr = std::mem::transmute(scaler.slot(8));
            let hr=init(scaler.0,frame.0,w,h,4); // HighQualityCubic (Windows 10+)
            if hr<0 {check(init(scaler.0,frame.0,w,h,3),"Reducir resolución de vista")?;}
            scaled=Some(scaler);
        }
        let source = scaled.as_ref().map_or(frame.0, |s|s.0);
        let create: unsafe extern "system" fn(Raw,*mut Raw)->Hr = std::mem::transmute(factory.slot(10));
        p=ptr::null_mut();
        check(create(factory.0,&mut p),"Crear conversor WIC")?;
        let converter=Com::new(p)?;
        let init: unsafe extern "system" fn(Raw,Raw,*const Guid,u32,Raw,f64,u32)->Hr=std::mem::transmute(converter.slot(8));
        check(init(converter.0,source,&BGRA,0,ptr::null_mut(),0.0,0),"Convertir colores")?;
        let stride = w.checked_mul(4).ok_or("Fila demasiado grande")?;
        let count = stride.checked_mul(h).ok_or("Imagen demasiado grande")?;
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(count as usize).map_err(|_|"No hay memoria suficiente")?;
        pixels.resize(count as usize,0);
        let copy: unsafe extern "system" fn(Raw,Raw,u32,u32,*mut u8)->Hr=std::mem::transmute(converter.slot(7));
        check(copy(converter.0,ptr::null_mut(),stride,count,pixels.as_mut_ptr()),"Decodificar imagen")?;
        let mut image=Image{ original_width:ow,original_height:oh,width:w,height:h,pixels,capture_date:read_capture_date(&frame) };
        // EXIF orientation is applied in memory; the source file is not changed.
        match read_orientation(&frame) {
            2=>image.flip_horizontal(),
            3=>{image.flip_horizontal();image.flip_vertical()},
            4=>image.flip_vertical(),
            5=>{image.flip_vertical();image.rotate_clockwise()},
            6=>image.rotate_clockwise(),
            7=>{image.flip_horizontal();image.rotate_clockwise()},
            8=>{for _ in 0..3{image.rotate_clockwise()}},
            _=>{},
        }
        Ok(image)
    }
}

unsafe fn read_orientation(frame:&Com)->u16{
    let mut p=ptr::null_mut();
    let get:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(frame.slot(8));
    if get(frame.0,&mut p)<0||p.is_null(){return 1}
    let Ok(reader)=Com::new(p)else{return 1};
    let read:unsafe extern "system" fn(Raw,*const u16,*mut c_void)->Hr=std::mem::transmute(reader.slot(5));
    for key in ["/app1/ifd/{ushort=274}","/ifd/{ushort=274}"]{
        let query:Vec<u16>=key.encode_utf16().chain(Some(0)).collect();
        // PROPVARIANT is 24 bytes and 8-byte aligned on x64.
        let mut value=[0u64;3];
        let hr=read(reader.0,query.as_ptr(),value.as_mut_ptr().cast());
        let vt=value[0]as u16;let result=if hr>=0&&vt==18 {value[1]as u16}else{1};
        PropVariantClear(value.as_mut_ptr().cast());
        if (2..=8).contains(&result){return result}
    }
    1
}

unsafe fn read_capture_date(frame:&Com)->Option<String>{
    let mut p=ptr::null_mut();
    let get:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(frame.slot(8));
    if get(frame.0,&mut p)<0||p.is_null(){return None}
    let reader=Com::new(p).ok()?;
    let read:unsafe extern "system" fn(Raw,*const u16,*mut c_void)->Hr=std::mem::transmute(reader.slot(5));
    for key in ["/app1/ifd/exif/{ushort=36867}","/ifd/exif/{ushort=36867}"]{
        let q:Vec<u16>=key.encode_utf16().chain(Some(0)).collect();let mut value=[0u64;3];
        let hr=read(reader.0,q.as_ptr(),value.as_mut_ptr().cast());let vt=value[0]as u16;
        let text=if hr>=0&&value[1]!=0&&vt==30{
            let s=value[1]as *const u8;let mut data=Vec::new();for i in 0..64{let c=*s.add(i);if c==0{break}data.push(c)}
            String::from_utf8(data).ok()
        }else if hr>=0&&value[1]!=0&&vt==31{
            let s=value[1]as *const u16;let mut data=Vec::new();for i in 0..64{let c=*s.add(i);if c==0{break}data.push(c)}
            String::from_utf16(&data).ok()
        }else{None};
        PropVariantClear(value.as_mut_ptr().cast());
        if text.as_ref().is_some_and(|s|!s.is_empty()){return text}
    }
    None
}

// Export a new file through WIC, preserving alpha for PNG/TIFF. The caller
// chooses the destination; this function does not overwrite the source.
pub fn encode(path:&Path,image:&Image,extension:&str)->Result<(),String>{
    if !image.is_full(){return Err("La vista reducida no se puede guardar como imagen original".into())}
    let ext=extension.to_ascii_lowercase();
    let (container,requested)=match ext.as_str(){
        "png"=>(PNG,BGRA),"jpg"|"jpeg"=>(JPEG,BGR24),"bmp"=>(BMP,BGR32),"tif"|"tiff"=>(TIFF,BGRA),
        _=>return Err("Formato de salida no compatible. Usa PNG, JPG, BMP o TIFF.".into()),
    };
    let _apartment=Apartment::enter()?;
    let name:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();
    unsafe{
        let mut p=ptr::null_mut();
        check(CoCreateInstance(&CLSID_WIC,ptr::null_mut(),1,&IID_WIC,&mut p),"Abrir WIC para guardar")?;
        let factory=Com::new(p)?;
        let create_stream:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(factory.slot(14));
        p=ptr::null_mut();check(create_stream(factory.0,&mut p),"Crear flujo WIC")?;let stream=Com::new(p)?;
        let init_file:unsafe extern "system" fn(Raw,*const u16,u32)->Hr=std::mem::transmute(stream.slot(15));
        check(init_file(stream.0,name.as_ptr(),0x4000_0000),"Abrir destino")?;
        let create_encoder:unsafe extern "system" fn(Raw,*const Guid,*const Guid,*mut Raw)->Hr=std::mem::transmute(factory.slot(8));
        p=ptr::null_mut();check(create_encoder(factory.0,&container,ptr::null(),&mut p),"Crear codificador")?;let encoder=Com::new(p)?;
        let init_encoder:unsafe extern "system" fn(Raw,Raw,u32)->Hr=std::mem::transmute(encoder.slot(3));
        check(init_encoder(encoder.0,stream.0,2),"Inicializar codificador")?;
        let new_frame:unsafe extern "system" fn(Raw,*mut Raw,*mut Raw)->Hr=std::mem::transmute(encoder.slot(10));
        p=ptr::null_mut();let mut options=ptr::null_mut();check(new_frame(encoder.0,&mut p,&mut options),"Crear fotograma")?;
        let frame=Com::new(p)?;let opts=if options.is_null(){None}else{Some(Com::new(options)?)};
        let init_frame:unsafe extern "system" fn(Raw,Raw)->Hr=std::mem::transmute(frame.slot(3));
        check(init_frame(frame.0,opts.as_ref().map_or(ptr::null_mut(),|o|o.0)),"Inicializar fotograma")?;
        let set_size:unsafe extern "system" fn(Raw,u32,u32)->Hr=std::mem::transmute(frame.slot(4));
        check(set_size(frame.0,image.width,image.height),"Definir dimensiones")?;
        let set_format:unsafe extern "system" fn(Raw,*mut Guid)->Hr=std::mem::transmute(frame.slot(6));
        let mut actual=requested;check(set_format(frame.0,&mut actual),"Definir colores")?;
        let mut converted=Vec::new();
        let (data,bpp)=if actual==BGRA {(&image.pixels[..],4)}
        else if actual==BGR24||actual==BGR32 {
            let bpp=if actual==BGR24{3}else{4};
            converted.reserve(image.width as usize*image.height as usize*bpp);
            for p in image.pixels.chunks_exact(4){
                let a=p[3]as u32;for c in &p[..3]{converted.push(((*c as u32*a+255*(255-a)+127)/255)as u8)}
                if bpp==4{converted.push(255)}
            }
            (&converted[..],bpp)
        }else{return Err("El codificador pidió un tipo de píxel no compatible".into())};
        let write_pixels:unsafe extern "system" fn(Raw,u32,u32,u32,*const u8)->Hr=std::mem::transmute(frame.slot(10));
        check(write_pixels(frame.0,image.height,image.width*bpp as u32,data.len()as u32,data.as_ptr()),"Escribir píxeles")?;
        let commit_frame:unsafe extern "system" fn(Raw)->Hr=std::mem::transmute(frame.slot(12));
        check(commit_frame(frame.0),"Confirmar fotograma")?;
        let commit_encoder:unsafe extern "system" fn(Raw)->Hr=std::mem::transmute(encoder.slot(11));
        check(commit_encoder(encoder.0),"Finalizar archivo")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test] fn rotate_preserves_pixels() {
        let mut i=Image{original_width:2,original_height:3,width:2,height:3,pixels:(0..24).collect(),capture_date:None};
        let before=i.pixels.clone();
        for _ in 0..4 {i.rotate_clockwise()}
        assert_eq!((i.width,i.height),(2,3));assert_eq!(i.pixels,before);
    }
    #[test] fn decode_generated_bmp() {
        let p=std::env::temp_dir().join(format!("visor-test-{}.bmp",std::process::id()));
        let mut f=vec![0u8;70];
        f[0..2].copy_from_slice(b"BM");f[2..6].copy_from_slice(&70u32.to_le_bytes());
        f[10..14].copy_from_slice(&54u32.to_le_bytes());f[14..18].copy_from_slice(&40u32.to_le_bytes());
        f[18..22].copy_from_slice(&2i32.to_le_bytes());f[22..26].copy_from_slice(&2i32.to_le_bytes());
        f[26..28].copy_from_slice(&1u16.to_le_bytes());f[28..30].copy_from_slice(&24u16.to_le_bytes());
        std::fs::write(&p,f).unwrap();
        let result=decode(&p,false); let _=std::fs::remove_file(p);
        let i=result.unwrap();assert_eq!((i.width,i.height),(2,2));assert_eq!(i.pixels.len(),16);
    }
    #[test] fn editing_preserves_dimensions_and_alpha() {
        let mut i=Image{original_width:4,original_height:4,width:4,height:4,pixels:vec![127;64],capture_date:None};
        assert!(i.crop(1,1,2,2));assert_eq!((i.width,i.height),(2,2));
        i.adjust(14.0,1.0,0.0);assert_eq!(i.pixels[3],127);
        i.half_size();assert_eq!((i.width,i.height),(1,1));assert_eq!(i.pixels.len(),4);
    }
    #[test] fn export_roundtrips() {
        let image=Image{original_width:2,original_height:2,width:2,height:2,pixels:vec![20,30,40,128,50,60,70,255,80,90,100,255,110,120,130,0],capture_date:None};
        for ext in ["png","jpg","bmp","tiff"] {
            let p=std::env::temp_dir().join(format!("rvisor-export-{}.{ext}",std::process::id()));
            std::fs::write(&p,[]).unwrap();
            let encoded=encode(&p,&image,ext);assert!(encoded.is_ok(),"{ext}: {encoded:?}");
            let decoded=decode(&p,true);let _=std::fs::remove_file(&p);
            let decoded=decoded.unwrap();assert_eq!((decoded.width,decoded.height),(2,2),"{ext}");
            if ext=="png"{assert_eq!(decoded.pixels,image.pixels)}
        }
    }
}
