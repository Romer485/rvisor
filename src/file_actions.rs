//! Explicit, user-initiated file services. Never overwrite the source through
//! Save As, never delete permanently, and never upload images automatically.
use crate::{decode::{self,Image},win::*};
use std::{path::Path,os::windows::ffi::OsStrExt};

extern "C"{
    fn rv_recycle(hwnd:Hwnd,path:*const u16)->i32;
    fn rv_share(hwnd:Hwnd,path:*const u16)->i32;
    pub fn rv_share_release();
    fn rv_print(hwnd:Hwnd,title:*const u16,pixels:*const u8,w:i32,h:i32)->i32;
}
#[link(name="user32")] extern "system"{fn SystemParametersInfoW(action:u32,param:u32,value:Handle,flags:u32)->i32;}
fn path_wide(path:&Path)->Vec<u16>{path.as_os_str().encode_wide().chain(Some(0)).collect()}
pub fn same_file(a:&Path,b:&Path)->bool{
    a==b||a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(x,y)|x==y)
}
pub fn same_encoding(a:&Path,b:&Path)->bool{
    fn ext(p:&Path)->String{match p.extension().and_then(|x|x.to_str()).unwrap_or("").to_ascii_lowercase().as_str(){"jpeg"|"jfif"=>"jpg".into(),"tif"=>"tiff".into(),other=>other.into()}}
    let a=ext(a);!a.is_empty()&&a==ext(b)
}
pub fn export(source:&Path,target:&Path,image:Option<&Image>)->Result<(),String>{
    if same_file(source,target){return Err("Elige un nombre diferente para proteger el original.".into())}
    let Some(parent)=target.parent()else{return Err("Ruta de salida inválida.".into())};
    let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temp=parent.join(format!(".rvisor-{}-{stamp}.tmp",std::process::id()));
    let result=(||{
        std::fs::OpenOptions::new().create_new(true).write(true).open(&temp).map_err(|e|e.to_string())?;
        if let Some(im)=image{
            let ext=target.extension().and_then(|e|e.to_str()).ok_or("Elige el formato de salida.")?;
            decode::encode_with(&temp,im,ext,Some(decode::Source{path:source,original_color:false}))?;
        }else{std::fs::copy(source,&temp).map_err(|e|e.to_string())?;}
        std::fs::OpenOptions::new().write(true).open(&temp).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
        std::fs::rename(&temp,target).map_err(|e|e.to_string())?;Ok(())
    })();
    if result.is_err(){let _=std::fs::remove_file(&temp);}result
}
/// Reemplaza la foto por la editada. Antes deja un respaldo oculto, byte a byte.
pub fn replace_original(path:&Path,image:&Image)->Result<(),String>{
    let ext=path.extension().and_then(|p|p.to_str()).unwrap_or("").to_ascii_lowercase();
    if !matches!(ext.as_str(),"jpg"|"jpeg"|"jfif"|"png"|"bmp"|"tif"|"tiff"){return Err("Este formato no se puede reemplazar. Usa «Guardar una copia».".into())}
    if decode::frame_count(path)>1{return Err("Este archivo tiene varias páginas o cuadros y se perderían. Usa «Guardar una copia».".into())}
    let parent=path.parent().ok_or("Ruta inválida.")?;let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
    let temp=parent.join(format!(".rvisor-{}-{stamp}.tmp",std::process::id()));let backup=parent.join(format!(".rvisor-respaldo-{stamp}-{}",path.file_name().unwrap_or_default().to_string_lossy()));
    let result=(||{
        std::fs::OpenOptions::new().create_new(true).write(true).open(&temp).map_err(|e|e.to_string())?;
        decode::encode_with(&temp,image,&ext,Some(decode::Source{path,original_color:false}))?;
        std::fs::OpenOptions::new().write(true).open(&temp).and_then(|f|f.sync_all()).map_err(|e|e.to_string())?;
        let mut original=std::fs::File::open(path).map_err(|e|e.to_string())?;let mut copy=std::fs::OpenOptions::new().create_new(true).write(true).open(&backup).map_err(|e|e.to_string())?;
        std::io::copy(&mut original,&mut copy).and_then(|_|copy.sync_all()).map_err(|e|e.to_string())?;drop(copy);drop(original);
        unsafe{SetFileAttributesW(path_wide(&backup).as_ptr(),2);} // oculto
        std::fs::rename(&temp,path).map_err(|e|e.to_string())
    })();
    if result.is_err(){let _=std::fs::remove_file(&temp);let _=std::fs::remove_file(&backup);}result
}
pub fn full_image(path:&Path,turns:u32)->Result<Image,String>{
    let mut im=decode::decode(path,true)?;
    if !im.is_full(){return Err("La foto es demasiado grande para esta operación.".into())}
    for _ in 0..turns%4{im.rotate_clockwise()}Ok(im)
}
pub unsafe fn recycle(hwnd:Hwnd,path:&Path)->Result<(),String>{
    if !path.is_file(){return Err("No se encontró un archivo válido.".into())}
    let hr=rv_recycle(hwnd,path_wide(path).as_ptr());
    if hr<0||path.exists(){Err(format!("No se pudo enviar a la papelera (0x{:08X}). No se intentó una eliminación permanente.",hr as u32))}else{Ok(())}
}
pub unsafe fn share(hwnd:Hwnd,path:&Path)->Result<(),String>{
    if !path.is_file(){return Err("No se encontró la fotografía.".into())}
    let hr=rv_share(hwnd,path_wide(path).as_ptr());
    if hr<0{Err(format!("Compartir de Windows no está disponible (0x{:08X}). Usa Copiar archivo o Mostrar en carpeta.",hr as u32))}else{Ok(())}
}
pub unsafe fn wallpaper(path:&Path)->Result<(),String>{
    if !path.is_file(){return Err("No se encontró la fotografía.".into())}
    let mut chars=path_wide(path);
    if SystemParametersInfoW(0x14,0,chars.as_mut_ptr().cast(),3)!=0{Ok(())}else{Err("Windows no pudo establecer este archivo como fondo. Prueba PNG o JPG.".into())}
}
pub fn file_drop_bytes(path:&Path)->Vec<u8>{
    // DROPFILES: offset, POINT, fNC, fWide. Followed by a double-NUL list.
    let mut b=Vec::with_capacity(24+path.as_os_str().len()*2);
    b.extend_from_slice(&20u32.to_le_bytes());b.extend_from_slice(&[0;12]);b.extend_from_slice(&1u32.to_le_bytes());
    for v in path_wide(path).into_iter().chain(Some(0)){b.extend_from_slice(&v.to_le_bytes());}b
}
pub unsafe fn print(hwnd:Hwnd,title:&str,image:&Image)->Result<bool,String>{
    let mut white=None;
    if image.pixels.chunks_exact(4).any(|p|p[3]!=255){
        let mut pixels=image.pixels.clone();
        for p in pixels.chunks_exact_mut(4){let a=u32::from(p[3]);for c in &mut p[..3]{*c=((u32::from(*c)*a+255*(255-a)+127)/255)as u8;}p[3]=255}
        white=Some(pixels);
    }
    let data=white.as_deref().unwrap_or(&image.pixels);
    match rv_print(hwnd,wide(title).as_ptr(),data.as_ptr(),image.width as i32,image.height as i32){1=>Ok(true),0=>Ok(false),_=>Err("No se pudo completar la impresión.".into())}
}
#[cfg(test)]mod tests{
    use super::*;use std::path::PathBuf;
    #[test]fn file_drop_is_unicode_double_terminated(){let b=file_drop_bytes(Path::new("C:\\Fotos\\á.png"));assert_eq!(u32::from_le_bytes(b[..4].try_into().unwrap()),20);assert_eq!(u32::from_le_bytes(b[16..20].try_into().unwrap()),1);assert_eq!(&b[b.len()-4..],&[0,0,0,0]);}
    #[test]fn exact_copy_protects_source(){let d=std::env::temp_dir().join(format!("rv-copy-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&d).unwrap();let a=d.join("a.jpg");let b=d.join("b.jpg");std::fs::write(&a,b"test-original-bytes").unwrap();assert!(export(&a,&a,None).is_err());export(&a,&b,None).unwrap();assert_eq!(std::fs::read(&a).unwrap(),std::fs::read(&b).unwrap());assert!(same_encoding(&a,&PathBuf::from("x.jpeg")));std::fs::remove_file(a).unwrap();std::fs::remove_file(b).unwrap();std::fs::remove_dir(d).unwrap();}
}
