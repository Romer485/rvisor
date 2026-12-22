// Direct2D renderer for the image viewport. Uses public Win32 COM interfaces.
use crate::{decode::Image,win::Hwnd};
use std::{ffi::c_void, ptr};
type Raw=*mut c_void;
#[repr(C)] struct Guid{a:u32,b:u16,c:u16,d:[u8;8]}
const IID_FACTORY:Guid=Guid{a:0x06152247,b:0x6f50,c:0x465a,d:[0x92,0x45,0x11,0x8b,0xfd,0x3b,0x60,0x07]};
#[repr(C)] #[derive(Clone,Copy,PartialEq,Eq)] struct Size{w:u32,h:u32}
#[repr(C)] #[derive(Clone,Copy)] pub struct RectF{pub left:f32,pub top:f32,pub right:f32,pub bottom:f32}
#[repr(C)] struct Color{r:f32,g:f32,b:f32,a:f32}
#[repr(C)] struct PixelFormat{format:u32,alpha:u32}
#[repr(C)] struct TargetProps{kind:u32,format:PixelFormat,dpi_x:f32,dpi_y:f32,usage:u32,min_level:u32}
#[repr(C)] struct HwndProps{hwnd:Hwnd,size:Size,present_options:u32}
#[repr(C)] struct BitmapProps{format:PixelFormat,dpi_x:f32,dpi_y:f32}
#[link(name="d2d1")]
extern "system"{fn D2D1CreateFactory(kind:u32,iid:*const Guid,options:Raw,result:*mut Raw)->i32;}
struct Com(Raw);
impl Com{unsafe fn slot(&self,i:usize)->Raw{*(*(self.0 as *const *const Raw)).add(i)}}
impl Drop for Com{fn drop(&mut self){unsafe{let f:unsafe extern "system" fn(Raw)->u32=std::mem::transmute(self.slot(2));f(self.0);}}}

pub struct Renderer{factory:Option<Com>,target:Option<Com>,texture:Option<Com>,revision:u64,size:Size,hwnd:Hwnd,pub hardware:bool,pub available:bool}
impl Renderer{
    pub fn new(hwnd:Hwnd)->Self{Self{factory:None,target:None,texture:None,revision:u64::MAX,size:Size{w:0,h:0},hwnd,hardware:false,available:true}}
    pub fn release_texture(&mut self){self.texture=None;self.revision=u64::MAX;}
    fn reset(&mut self){self.release_texture();self.target=None;self.size=Size{w:0,h:0}}
    unsafe fn setup(&mut self,size:Size)->bool{
        if self.factory.is_none(){
            let mut p=ptr::null_mut();
            if D2D1CreateFactory(0,&IID_FACTORY,ptr::null_mut(),&mut p)<0||p.is_null(){self.available=false;return false}
            self.factory=Some(Com(p))
        }
        if self.target.is_none(){
            let f=self.factory.as_ref().unwrap();
            let create:unsafe extern "system" fn(Raw,*const TargetProps,*const HwndProps,*mut Raw)->i32=std::mem::transmute(f.slot(14));
            for kind in [2u32,0]{
                let props=TargetProps{kind,format:PixelFormat{format:87,alpha:3},dpi_x:96.0,dpi_y:96.0,usage:0,min_level:0};
                let window=HwndProps{hwnd:self.hwnd,size,present_options:0};
                let mut p=ptr::null_mut();
                if create(f.0,&props,&window,&mut p)>=0&&!p.is_null(){self.target=Some(Com(p));self.size=size;self.hardware=kind==2;break}
            }
            if self.target.is_none(){self.available=false;return false}
        }
        if self.size!=size{
            let t=self.target.as_ref().unwrap();let resize:unsafe extern "system" fn(Raw,*const Size)->i32=std::mem::transmute(t.slot(58));
            if resize(t.0,&size)<0{self.reset();return false}
            self.size=size;
        }
        true
    }
    pub unsafe fn draw(&mut self,image:&Image,revision:u64,width:u32,height:u32,dest:RectF,back:u32)->bool{
        if !self.available||width==0||height==0{return false}
        let size=Size{w:width,h:height};if !self.setup(size){return false}
        let t=self.target.as_ref().unwrap();
        if self.texture.is_none()||self.revision!=revision{
            self.texture=None;
            let create:unsafe extern "system" fn(Raw,Size,*const c_void,u32,*const BitmapProps,*mut Raw)->i32=std::mem::transmute(t.slot(4));
            let properties=BitmapProps{format:PixelFormat{format:87,alpha:3},dpi_x:96.0,dpi_y:96.0};
            let pixels=image.display_pixels();let mut p=ptr::null_mut();
            if create(t.0,Size{w:image.width,h:image.height},pixels.as_ptr().cast(),image.width*4,&properties,&mut p)<0||p.is_null(){return false}
            self.texture=Some(Com(p));self.revision=revision;
        }
        let begin:unsafe extern "system" fn(Raw)=std::mem::transmute(t.slot(48));
        let clear:unsafe extern "system" fn(Raw,*const Color)=std::mem::transmute(t.slot(47));
        let draw:unsafe extern "system" fn(Raw,Raw,*const RectF,f32,u32,*const RectF)=std::mem::transmute(t.slot(26));
        let end:unsafe extern "system" fn(Raw,*mut u64,*mut u64)->i32=std::mem::transmute(t.slot(49));
        begin(t.0);clear(t.0,&Color{r:(back&255)as f32/255.0,g:(back>>8&255)as f32/255.0,b:(back>>16&255)as f32/255.0,a:1.0});
        draw(t.0,self.texture.as_ref().unwrap().0,&dest,1.0,1,ptr::null());
        if end(t.0,ptr::null_mut(),ptr::null_mut())<0{self.reset();return false}
        true
    }
}
