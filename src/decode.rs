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
            let bg=if checker{let tile=(self.width.max(self.height)/44).max(4)as usize;let(x,y)=(i%self.width.max(1)as usize,i/self.width.max(1)as usize);if (x/tile+y/tile)%2==0{184}else{216}}else{crate::theme::canvas()&0xff};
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
    pub fn resize_to(&mut self,nw:u32,nh:u32)->bool {
        if (nw,nh)==(self.width,self.height){return true}
        if let Some(out)=self.resized(nw,nh){*self=out;true}else{false}
    }
    pub fn resized(&self,nw:u32,nh:u32)->Option<Image>{
        if nw==0||nh==0||nw>16384||nh>16384||u64::from(nw)*u64::from(nh)>MAX_FULL{return None}
        if (nw,nh)==(self.width,self.height){return Some(self.clone())}
        let old_w=self.width as usize;let old_h=self.height as usize;
        let axis=|n:u32,old:usize|->Vec<(usize,usize,f32)>{(0..n).map(|i|{let f=((i as f64+0.5)*old as f64/n as f64-0.5).clamp(0.0,(old-1)as f64);let a=f.floor()as usize;(a,(a+1).min(old-1),(f-a as f64)as f32)}).collect()};
        let xs=axis(nw,old_w);let ys=axis(nh,old_h);let mut out=vec![0u8;nw as usize*nh as usize*4];
        for (y,(y0,y1,fy)) in ys.into_iter().enumerate(){for (x,&(x0,x1,fx))in xs.iter().enumerate(){let samples=[((y0*old_w+x0)*4,(1.0-fx)*(1.0-fy)),((y0*old_w+x1)*4,fx*(1.0-fy)),((y1*old_w+x0)*4,(1.0-fx)*fy),((y1*old_w+x1)*4,fx*fy)];let mut a=0.0;let mut rgb=[0.0f32;3];for (i,k)in samples{let weight=self.pixels[i+3]as f32*k;a+=weight;for c in 0..3{rgb[c]+=self.pixels[i+c]as f32*weight;}}let dst=(y*nw as usize+x)*4;out[dst+3]=a.round().clamp(0.0,255.0)as u8;if a>0.0{for c in 0..3{out[dst+c]=(rgb[c]/a).round().clamp(0.0,255.0)as u8;}}}}
        Some(Image{pixels:out,width:nw,height:nh,original_width:nw,original_height:nh,capture_date:self.capture_date.clone()})
    }
}

/// Hasta aquí la foto se abre directamente a tamaño real.
const FAST_FULL:u64=22_000_000;
/// Límite para tamaño real pedido (zoom o edición): cubre cámaras de 108 MP.
pub const MAX_FULL:u64=110_000_000;
/// Extensión con la que se guarda lo editado a partir de una foto de este tipo.
pub fn writable(ext:&str)->&'static str{match ext.to_ascii_lowercase().as_str(){"jpg"|"jpeg"|"jfif"|"heic"|"heif"|"avif"|"dng"|"arw"|"cr2"|"cr3"|"nef"|"raf"|"rw2"|"orf"|"raw"=>"jpg","bmp"=>"bmp","tif"|"tiff"=>"tif",_=>"png"}}
pub fn decode(path:&Path,full:bool)->Result<Image,String>{decode_limit(path,if full{MAX_FULL}else{FAST_FULL},4096,true)}
pub fn thumbnail(path:&Path)->Result<Image,String>{decode_limit(path,0,320,true)}

unsafe fn query(object:&Com,iid:&Guid)->Option<Com>{let f:unsafe extern "system" fn(Raw,*const Guid,*mut Raw)->Hr=std::mem::transmute(object.slot(0));let mut p=ptr::null_mut();if f(object.0,iid,&mut p)<0{None}else{Com::new(p).ok()}}
unsafe fn factory()->Result<Com,String>{let mut p=ptr::null_mut();check(CoCreateInstance(&CLSID_WIC,ptr::null_mut(),1,&IID_WIC,&mut p),"Abrir WIC")?;Com::new(p)}
unsafe fn open_decoder(factory:&Com,path:&Path)->Result<Com,String>{
    let name:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();let mut p=ptr::null_mut();
    let open:unsafe extern "system" fn(Raw,*const u16,*const Guid,u32,u32,*mut Raw)->Hr=std::mem::transmute(factory.slot(3));
    let hr=open(factory.0,name.as_ptr(),ptr::null(),0x8000_0000,0,&mut p);
    if hr<0{return Err(open_error(path,hr))}Com::new(p)
}
fn open_error(path:&Path,hr:Hr)->String{
    let ext=path.extension().and_then(|e|e.to_str()).unwrap_or("").to_ascii_lowercase();
    match (hr as u32,ext.as_str()){
        (0x88982F07|0x88982F50|0x88982F8B|0xC00D5212,"heic"|"heif"|"avif")=>"A Windows le falta el complemento gratuito «Extensiones de imagen HEIF» para abrir este formato.".into(),
        (0x88982F07|0x88982F50|0x88982F8B,_)=>"El archivo está dañado o no es una imagen compatible.".into(),
        (0x80070005,_)=>"Windows no permite leer este archivo.".into(),
        (0x80070020,_)=>"Otro programa está usando este archivo.".into(),
        _=>format!("No se pudo abrir la imagen (0x{:08X})",hr as u32),
    }
}
unsafe fn first_frame(decoder:&Com)->Result<Com,String>{let get:unsafe extern "system" fn(Raw,u32,*mut Raw)->Hr=std::mem::transmute(decoder.slot(13));let mut p=ptr::null_mut();check(get(decoder.0,0,&mut p),"Leer fotograma")?;Com::new(p)}
/// Cantidad de páginas o cuadros del archivo (1 si no se puede saber).
pub fn frame_count(path:&Path)->u32{
    let Ok(_apartment)=Apartment::enter()else{return 1};
    unsafe{let Ok(f)=factory()else{return 1};let Ok(d)=open_decoder(&f,path)else{return 1};let get:unsafe extern "system" fn(Raw,*mut u32)->Hr=std::mem::transmute(d.slot(12));let mut n=1;if get(d.0,&mut n)<0{1}else{n}}
}
unsafe fn new_context(factory:&Com)->Option<Com>{let f:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(factory.slot(15));let mut p=ptr::null_mut();if f(factory.0,&mut p)<0{None}else{Com::new(p).ok()}}
unsafe fn srgb_context(factory:&Com)->Option<Com>{let c=new_context(factory)?;let f:unsafe extern "system" fn(Raw,u32)->Hr=std::mem::transmute(c.slot(5));(f(c.0,1)>=0).then_some(c)}
/// Perfil sRGB de Windows, en forma de datos: es el que se incrusta al guardar.
unsafe fn srgb_file(factory:&Com)->Option<Com>{
    let path=std::path::PathBuf::from(std::env::var_os("SystemRoot")?).join("System32\\spool\\drivers\\color\\sRGB Color Space Profile.icm");
    let name:Vec<u16>=path.as_os_str().encode_wide().chain(Some(0)).collect();let c=new_context(factory)?;
    let f:unsafe extern "system" fn(Raw,*const u16)->Hr=std::mem::transmute(c.slot(3));(f(c.0,name.as_ptr())>=0).then_some(c)
}
unsafe fn is_profile(c:&Com)->bool{let f:unsafe extern "system" fn(Raw,*mut u32)->Hr=std::mem::transmute(c.slot(6));let mut kind=0;f(c.0,&mut kind)>=0&&kind==1}
fn names_srgb(p:&[u8])->bool{p.windows(4).any(|w|w==b"sRGB")||p.windows(7).any(|w|w==b"s\0R\0G\0B")}
unsafe fn frame_contexts(factory:&Com,frame:&Com)->Vec<Com>{
    let get:unsafe extern "system" fn(Raw,u32,*mut Raw,*mut u32)->Hr=std::mem::transmute(frame.slot(9));
    let mut n=0;if get(frame.0,0,ptr::null_mut(),&mut n)<0||n==0||n>8{return Vec::new()}
    let list:Vec<Com>=(0..n).filter_map(|_|new_context(factory)).collect();if list.len()!=n as usize{return Vec::new()}
    let mut raw:Vec<Raw>=list.iter().map(|c|c.0).collect();if get(frame.0,n,raw.as_mut_ptr(),&mut n)<0{return Vec::new()}list
}
/// Perfil de color de la foto, solo si es distinto de sRGB.
unsafe fn foreign_profile(factory:&Com,frame:&Com)->Option<Com>{
    let mut adobe=None;
    for c in frame_contexts(factory,frame){
        let kind_of:unsafe extern "system" fn(Raw,*mut u32)->Hr=std::mem::transmute(c.slot(6));let mut kind=0;if kind_of(c.0,&mut kind)<0{continue}
        if kind==1{
            let bytes:unsafe extern "system" fn(Raw,u32,*mut u8,*mut u32)->Hr=std::mem::transmute(c.slot(7));let mut n=0;
            if bytes(c.0,0,ptr::null_mut(),&mut n)<0||n==0||n>16<<20{continue}
            let mut data=vec![0u8;n as usize];if bytes(c.0,n,data.as_mut_ptr(),&mut n)<0{continue}
            return (!names_srgb(&data)).then_some(c)
        }else if kind==2{let exif:unsafe extern "system" fn(Raw,*mut u32)->Hr=std::mem::transmute(c.slot(8));let mut v=0;if exif(c.0,&mut v)>=0&&v==2{adobe=Some(c)}}
    }adobe
}
unsafe fn to_srgb(factory:&Com,source:Raw,profile:&Com)->Option<Com>{
    let srgb=srgb_context(factory)?;let create:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(factory.slot(16));
    let mut p=ptr::null_mut();if create(factory.0,&mut p)<0{return None}let t=Com::new(p).ok()?;
    let init:unsafe extern "system" fn(Raw,Raw,Raw,Raw,*const Guid)->Hr=std::mem::transmute(t.slot(8));
    (init(t.0,source,profile.0,srgb.0,&BGRA)>=0).then_some(t)
}
fn orient(image:&mut Image,o:u16){match o{
    2=>image.flip_horizontal(),
    3=>{image.flip_horizontal();image.flip_vertical()},
    4=>image.flip_vertical(),
    5=>{image.flip_vertical();image.rotate_clockwise()},
    6=>image.rotate_clockwise(),
    7=>{image.flip_horizontal();image.rotate_clockwise()},
    8=>{for _ in 0..3{image.rotate_clockwise()}},
    _=>{},
}}
/// `full_pixels`: hasta cuántos píxeles se conserva el tamaño real; por encima se reduce a `limit`.
/// `managed`: convierte los colores a sRGB. Sin ello se leen los valores tal como están en el archivo.
fn decode_limit(path:&Path,full_pixels:u64,limit:u32,managed:bool)->Result<Image,String>{
    let _apartment=Apartment::enter()?;
    unsafe{
        let factory=factory()?;let mut p;let mut webp=None;let mut decoder=None;
        let base=if crate::anim::is_webp(path){
            let w=crate::anim::webp(path)?;let im=&w.image;
            let create:unsafe extern "system" fn(Raw,u32,u32,*const Guid,u32,u32,*const u8,*mut Raw)->Hr=std::mem::transmute(factory.slot(20));
            p=ptr::null_mut();check(create(factory.0,im.width,im.height,&BGRA,im.width*4,im.pixels.len()as u32,im.pixels.as_ptr(),&mut p),"Leer WebP")?;
            let c=Com::new(p)?;webp=Some((w.orientation,w.icc));c
        }else{let d=open_decoder(&factory,path)?;let f=first_frame(&d)?;decoder=Some(d);f};
        let get_size:unsafe extern "system" fn(Raw,*mut u32,*mut u32)->Hr=std::mem::transmute(base.slot(3));
        let(mut ow,mut oh)=(0u32,0u32);check(get_size(base.0,&mut ow,&mut oh),"Leer dimensiones")?;
        if ow==0||oh==0{return Err("Dimensiones inválidas".into())}
        if u64::from(ow)*u64::from(oh)>160_000_000{return Err("La imagen supera el máximo de 160 megapíxeles.".into())}
        let max=ow.max(oh);let target=if u64::from(ow)*u64::from(oh)<=full_pixels{max}else{max.min(limit)};
        let w=((u64::from(ow)*u64::from(target)/u64::from(max)).max(1))as u32;let h=((u64::from(oh)*u64::from(target)/u64::from(max)).max(1))as u32;
        let mut scaled=None;
        if (w,h)!=(ow,oh){
            let create:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(factory.slot(11));
            p=ptr::null_mut();check(create(factory.0,&mut p),"Crear escala WIC")?;let scaler=Com::new(p)?;
            let init:unsafe extern "system" fn(Raw,Raw,u32,u32,u32)->Hr=std::mem::transmute(scaler.slot(8));
            if init(scaler.0,base.0,w,h,4)<0{check(init(scaler.0,base.0,w,h,3),"Reducir resolución de vista")?;} // HighQualityCubic o Fant
            scaled=Some(scaler);
        }
        let source=scaled.as_ref().map_or(base.0,|s|s.0);
        let profile=if !managed{None}else if let Some((_,icc))=&webp{
            icc.as_ref().filter(|b|!names_srgb(b)).and_then(|b|{let c=new_context(&factory)?;let f:unsafe extern "system" fn(Raw,*const u8,u32)->Hr=std::mem::transmute(c.slot(4));(f(c.0,b.as_ptr(),b.len()as u32)>=0).then_some(c)})
        }else{foreign_profile(&factory,&base)};
        let stride=w.checked_mul(4).ok_or("Fila demasiado grande")?;let count=stride.checked_mul(h).ok_or("Imagen demasiado grande")?;
        let mut pixels=Vec::new();pixels.try_reserve_exact(count as usize).map_err(|_|"No hay memoria suficiente")?;pixels.resize(count as usize,0u8);
        let mut copy_from=|c:&Com|{let copy:unsafe extern "system" fn(Raw,Raw,u32,u32,*mut u8)->Hr=std::mem::transmute(c.slot(7));copy(c.0,ptr::null_mut(),stride,count,pixels.as_mut_ptr())};
        let done=profile.as_ref().and_then(|c|to_srgb(&factory,source,c)).is_some_and(|t|copy_from(&t)>=0);
        if !done{
            let create:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(factory.slot(10));
            p=ptr::null_mut();check(create(factory.0,&mut p),"Crear conversor WIC")?;let converter=Com::new(p)?;
            let init:unsafe extern "system" fn(Raw,Raw,*const Guid,u32,Raw,f64,u32)->Hr=std::mem::transmute(converter.slot(8));
            check(init(converter.0,source,&BGRA,0,ptr::null_mut(),0.0,0),"Convertir colores")?;
            check(copy_from(&converter),"Decodificar imagen")?;
        }
        let capture_date=if decoder.is_some(){read_capture_date(&base)}else{None};
        let mut image=Image{original_width:ow,original_height:oh,width:w,height:h,pixels,capture_date};
        // EXIF orientation is applied in memory; the source file is not changed.
        orient(&mut image,webp.map_or_else(||read_orientation(&base),|(o,_)|o));
        Ok(image)
    }
}
/// Gira el archivo y lo guarda. JPEG y TIFF no se recomprimen; PNG y BMP se reescriben sin pérdida.
pub fn rotate_file(path:&Path,turns:u32)->Result<(),String>{
    if turns%4==0{return Ok(())}
    let ext=path.extension().and_then(|e|e.to_str()).unwrap_or("").to_ascii_lowercase();
    let unsupported=||"El giro se ve aquí, pero este archivo no se puede guardar girado.".to_string();
    if !matches!(ext.as_str(),"jpg"|"jpeg"|"jfif"|"tif"|"tiff"|"png"|"bmp"){return Err(unsupported())}
    let info=std::fs::metadata(path).map_err(|e|e.to_string())?;if info.permissions().readonly(){return Err("El archivo es de solo lectura: el giro no se guardó.".into())}
    let bytes=std::fs::read(path).map_err(|e|e.to_string())?;
    let parent=path.parent().ok_or("Ruta inválida")?;let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temp=parent.join(format!(".rvisor-{}-{stamp}.tmp",std::process::id()));
    let result=(||{
        if matches!(ext.as_str(),"png"|"bmp")&&!bytes.starts_with(&[0xff,0xd8]){
            if ext=="png"&&!crate::meta::png_is_simple(&bytes){return Err(unsupported())}
            let mut im=decode_limit(path,MAX_FULL,1,false)?;if !im.is_full(){return Err(unsupported())}
            // El BMP que se escribe no lleva transparencia: antes que perderla, no se toca.
            if ext=="bmp"&&im.pixels.chunks_exact(4).any(|p|p[3]!=255){return Err(unsupported())}
            for _ in 0..turns%4{im.rotate_clockwise()}
            encode_with(&temp,&im,&ext,Some(Source{path,original_color:true}))?;
        }else{std::fs::write(&temp,crate::meta::turn_file_bytes(&bytes,turns).ok_or_else(unsupported)?).map_err(|e|e.to_string())?;}
        // La fecha del archivo se conserva: girar no cambia cuándo se tomó la foto.
        let f=std::fs::OpenOptions::new().write(true).open(&temp).map_err(|e|e.to_string())?;
        if let Ok(t)=info.modified(){let _=f.set_modified(t);}f.sync_all().map_err(|e|e.to_string())?;drop(f);
        std::fs::rename(&temp,path).map_err(|e|format!("No se pudo guardar el giro: {e}"))
    })();
    if result.is_err(){let _=std::fs::remove_file(&temp);}result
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

/// Archivo del que se copian fecha, cámara y demás datos al guardar.
#[derive(Clone,Copy)] pub struct Source<'a>{pub path:&'a Path,pub original_color:bool}
const IID_BLOCK_READER:Guid=Guid{a:0xfeaa2a8d,b:0xb3f3,c:0x43e4,d:[0xb2,0x5c,0xd1,0xde,0x99,0x0a,0x1a,0xe1]};
const IID_BLOCK_WRITER:Guid=Guid{a:0x08fb9676,b:0xb444,c:0x41e8,d:[0x8d,0xbe,0x6a,0x53,0xa5,0x42,0xbf,0xf1]};
#[repr(C)]struct PropBag{kind:u32,vt:u16,cf:u16,hint:u32,name:*const u16,class:Guid}
struct MetaWriter(Com);
impl MetaWriter{
    unsafe fn new(frame:&Com)->Option<Self>{let f:unsafe extern "system" fn(Raw,*mut Raw)->Hr=std::mem::transmute(frame.slot(13));let mut p=ptr::null_mut();if f(frame.0,&mut p)<0{None}else{Com::new(p).ok().map(Self)}}
    unsafe fn has(&self,key:&str)->bool{let f:unsafe extern "system" fn(Raw,*const u16,*mut c_void)->Hr=std::mem::transmute(self.0.slot(5));let k=crate::win::wide(key);let mut v=[0u64;3];let ok=f(self.0.0,k.as_ptr(),v.as_mut_ptr().cast())>=0;PropVariantClear(v.as_mut_ptr().cast());ok}
    unsafe fn set(&self,key:&str,value:[u64;3])->bool{let f:unsafe extern "system" fn(Raw,*const u16,*const c_void)->Hr=std::mem::transmute(self.0.slot(7));f(self.0.0,crate::win::wide(key).as_ptr(),value.as_ptr().cast())>=0}
    unsafe fn remove(&self,key:&str){let f:unsafe extern "system" fn(Raw,*const u16)->Hr=std::mem::transmute(self.0.slot(8));f(self.0.0,crate::win::wide(key).as_ptr());}
}
/// Copia los datos de la foto original y corrige los que la edición cambia.
unsafe fn copy_metadata(factory:&Com,frame:&Com,source:&Path,image:&Image,container:&Guid)->Option<Vec<Com>>{
    let decoder=open_decoder(factory,source).ok()?;let mut kind=PNG;
    let format:unsafe extern "system" fn(Raw,*mut Guid)->Hr=std::mem::transmute(decoder.slot(5));
    if format(decoder.0,&mut kind)<0{return None}
    let original=first_frame(&decoder).ok()?;let contexts=frame_contexts(factory,&original);
    if kind!=*container{return Some(contexts)}
    if let (Some(reader),Some(writer))=(query(&original,&IID_BLOCK_READER),query(frame,&IID_BLOCK_WRITER)){
        let init:unsafe extern "system" fn(Raw,Raw)->Hr=std::mem::transmute(writer.slot(7));
        if init(writer.0,reader.0)>=0{if let Some(m)=MetaWriter::new(frame){
            let base=if kind==JPEG{"/app1/ifd"}else{"/ifd"};
            let tag=|n:u32|format!("{base}/{{ushort={n}}}");let exif=|n:u32|format!("{base}/exif/{{ushort={n}}}");
            // Los píxeles ya están derechos: la etiqueta de giro vuelve a normal.
            if m.has(&tag(274)){m.set(&tag(274),[18,1,0]);}
            for(n,v)in[(40962,image.width),(40963,image.height)]{if m.has(&exif(n)){m.set(&exif(n),[19,u64::from(v),0]);}}
            if m.has(&exif(40961)){m.set(&exif(40961),[18,1,0]);}
            m.remove("/app1/thumb");
        }}
    }Some(contexts)
}
// Export a new file through WIC, preserving alpha for PNG/TIFF. The caller
// chooses the destination; this function does not overwrite the source.
pub fn encode(path:&Path,image:&Image,extension:&str)->Result<(),String>{encode_with(path,image,extension,None)}
pub fn encode_with(path:&Path,image:&Image,extension:&str,source:Option<Source>)->Result<(),String>{
    if !image.is_full(){return Err("La vista reducida no se puede guardar como imagen original".into())}
    let ext=extension.to_ascii_lowercase();
    let (container,requested)=match ext.as_str(){
        "png"=>(PNG,BGRA),"jpg"|"jpeg"|"jfif"=>(JPEG,BGR24),"bmp"=>(BMP,BGR32),"tif"|"tiff"=>(TIFF,BGRA),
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
        if container==JPEG{if let Some(o)=&opts{
            let name=crate::win::wide("ImageQuality");let bag=PropBag{kind:0,vt:0,cf:0,hint:0,name:name.as_ptr(),class:Guid{a:0,b:0,c:0,d:[0;8]}};let value=[4u64,u64::from(0.95f32.to_bits()),0];
            let write:unsafe extern "system" fn(Raw,u32,*const PropBag,*const c_void)->Hr=std::mem::transmute(o.slot(4));check(write(o.0,1,&bag,value.as_ptr().cast()),"Definir calidad JPEG")?;
        }}
        let init_frame:unsafe extern "system" fn(Raw,Raw)->Hr=std::mem::transmute(frame.slot(3));
        check(init_frame(frame.0,opts.as_ref().map_or(ptr::null_mut(),|o|o.0)),"Inicializar fotograma")?;
        let set_size:unsafe extern "system" fn(Raw,u32,u32)->Hr=std::mem::transmute(frame.slot(4));
        check(set_size(frame.0,image.width,image.height),"Definir dimensiones")?;
        let set_format:unsafe extern "system" fn(Raw,*mut Guid)->Hr=std::mem::transmute(frame.slot(6));
        let mut actual=requested;check(set_format(frame.0,&mut actual),"Definir colores")?;
        if let Some(s)=source{
            let originals=copy_metadata(&factory,&frame,s.path,image,&container).unwrap_or_default();
            let contexts:Vec<Com>=if s.original_color{originals.into_iter().filter(|c|is_profile(c)).collect()}else{srgb_file(&factory).into_iter().collect()};
            if !contexts.is_empty(){let set:unsafe extern "system" fn(Raw,u32,*const Raw)->Hr=std::mem::transmute(frame.slot(7));let raw:Vec<Raw>=contexts.iter().map(|c|c.0).collect();set(frame.0,raw.len()as u32,raw.as_ptr());}
        }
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
        assert!(i.resize_to(1,1));assert_eq!(i.pixels[3],127);assert_eq!((i.width,i.height),(1,1));assert_eq!(i.pixels.len(),4);
    }
    /// JPEG con fecha de captura, orientación 6 y un perfil de color ajeno a sRGB.
    fn camera_photo(path:&Path){
        let im=Image{original_width:40,original_height:20,width:40,height:20,pixels:[40,90,200,255].repeat(800),capture_date:None};encode(path,&im,"jpg").unwrap();
        let src=std::fs::read(path).unwrap();let mut t=b"II*\0\x08\0\0\0".to_vec();
        let e=|t:&mut Vec<u8>,tag:u16,kind:u16,n:u32,v:u32|{t.extend(tag.to_le_bytes());t.extend(kind.to_le_bytes());t.extend(n.to_le_bytes());t.extend(v.to_le_bytes());};
        t.extend(3u16.to_le_bytes());e(&mut t,271,2,10,50);e(&mut t,274,3,1,6);e(&mut t,34665,4,1,60);t.extend([0;4]);t.extend(b"CamaraRV\0\0");
        t.extend(1u16.to_le_bytes());e(&mut t,36867,2,20,78);t.extend([0;4]);t.extend(b"2024:05:06 07:08:09\0");
        let mut out=src[..2].to_vec();out.extend([0xff,0xe1]);out.extend(((t.len()+8)as u16).to_be_bytes());out.extend(b"Exif\0\0");out.extend(&t);out.extend(&src[2..]);std::fs::write(path,out).unwrap();
    }
    #[test] fn transparent_bmp_is_never_rewritten(){
        let p=std::env::temp_dir().join(format!("rvisor-alfa-{}.bmp",std::process::id()));
        let mut b=b"BM".to_vec();for v in[154u32,0,138,124,2,2]{b.extend(v.to_le_bytes());}b.extend(1u16.to_le_bytes());b.extend(32u16.to_le_bytes());
        for v in[3u32,16,2835,2835,0,0,0xff0000,0xff00,0xff,0xff000000,0x73524742]{b.extend(v.to_le_bytes());}b.resize(138,0);b.extend([10,20,30,128].repeat(4));
        std::fs::write(&p,&b).unwrap();let im=decode(&p,true).unwrap();
        if im.pixels.chunks_exact(4).any(|p|p[3]!=255){assert!(rotate_file(&p,1).is_err());assert_eq!(std::fs::read(&p).unwrap(),b);}else{panic!("la muestra no tiene transparencia")}
        std::fs::remove_file(p).unwrap();
    }
    #[test] fn edited_photo_keeps_camera_data_and_is_not_turned_twice(){
        let dir=std::env::temp_dir().join(format!("rvisor-meta-{}",std::process::id()));std::fs::create_dir_all(&dir).unwrap();let p=dir.join("foto.jpg");camera_photo(&p);
        let im=decode(&p,true).unwrap();assert_eq!((im.width,im.height),(20,40));assert!(im.capture_date.as_deref().unwrap().contains("2024"));let date=im.capture_date.clone();
        crate::file_actions::replace_original(&p,&im).unwrap();
        let saved=decode(&p,true).unwrap();assert_eq!((saved.width,saved.height),(20,40));assert_eq!(saved.capture_date,date);
        let bytes=std::fs::read(&p).unwrap();assert!(bytes.windows(8).any(|w|w==b"CamaraRV"));
        rotate_file(&p,1).unwrap();let turned=decode(&p,true).unwrap();assert_eq!((turned.width,turned.height),(40,20));assert_eq!(turned.capture_date,date);
        let copy=dir.join("copia.png");crate::file_actions::export(&p,&copy,Some(&turned)).unwrap();assert_eq!(decode(&copy,true).unwrap().pixels,turned.pixels);
        std::fs::remove_dir_all(dir).unwrap();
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
