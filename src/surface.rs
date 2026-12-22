//! A reusable 32-bit top-down DIB. Present only after the entire frame is drawn.
use crate::{win::*,decode};
use std::{ptr,path::Path,ffi::c_void};
pub struct Surface{dc:Hdc,bitmap:Handle,old:Handle,bits:*mut c_void,w:i32,h:i32}
impl Surface{
    pub fn new()->Self{Self{dc:ptr::null_mut(),bitmap:ptr::null_mut(),old:ptr::null_mut(),bits:ptr::null_mut(),w:0,h:0}}
    pub unsafe fn ensure(&mut self,reference:Hdc,w:i32,h:i32)->Option<Hdc>{
        if w<=0||h<=0||w as u64*h as u64>40_000_000{return None}
        if self.w==w&&self.h==h&&!self.dc.is_null(){return Some(self.dc)}
        self.release();let dc=CreateCompatibleDC(reference);if dc.is_null(){return None}
        let info=BitmapInfo{size:40,width:w,height:-h,planes:1,bits:32,compression:0,image_size:0,xppm:0,yppm:0,used:0,important:0,color:0};
        let mut bits=ptr::null_mut();let bitmap=CreateDIBSection(reference,&info,0,&mut bits,ptr::null_mut(),0);
        if bitmap.is_null()||bits.is_null(){if !bitmap.is_null(){DeleteObject(bitmap);}DeleteDC(dc);return None}
        let old=SelectObject(dc,bitmap);if old.is_null()||old as isize == -1{DeleteObject(bitmap);DeleteDC(dc);return None}
        self.dc=dc;self.bitmap=bitmap;self.old=old;self.bits=bits;self.w=w;self.h=h;Some(dc)
    }
    /// Píxeles BGRA de la superficie ya creada.
    pub unsafe fn pixels_mut(&mut self)->&mut[u8]{GdiFlush();std::slice::from_raw_parts_mut(self.bits.cast::<u8>(),self.w as usize*self.h as usize*4)}
    pub unsafe fn present(&self,dc:Hdc,r:Rect){BitBlt(dc,r.left,r.top,r.width(),r.height(),self.dc,r.left,r.top,SRCCOPY);}
    pub unsafe fn save_png(&self,path:&Path)->Result<(),String>{
        if self.bits.is_null(){return Err("No hay superficie disponible".into())}GdiFlush();let len=self.w as usize*self.h as usize*4;
        let mut pixels=std::slice::from_raw_parts(self.bits.cast::<u8>(),len).to_vec();for p in pixels.chunks_exact_mut(4){p[3]=255}
        decode::encode(path,&decode::Image{original_width:self.w as u32,original_height:self.h as u32,width:self.w as u32,height:self.h as u32,pixels,capture_date:None},"png")
    }
    unsafe fn release(&mut self){if !self.dc.is_null(){SelectObject(self.dc,self.old);DeleteObject(self.bitmap);DeleteDC(self.dc);}self.dc=ptr::null_mut();self.bitmap=ptr::null_mut();self.old=ptr::null_mut();self.bits=ptr::null_mut();self.w=0;self.h=0;}
}
impl Drop for Surface{fn drop(&mut self){unsafe{self.release()}}}
