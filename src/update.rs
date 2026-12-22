//! Aviso de versiones nuevas. Solo lee archivos públicos de GitHub por HTTPS;
//! no envía datos del usuario ni de sus fotos.
use crate::win::*;
use std::{ffi::c_void,fs,os::windows::fs::OpenOptionsExt,path::{Path,PathBuf},ptr,sync::Mutex,time::{Duration,SystemTime,UNIX_EPOCH}};

pub const CURRENT:&str=env!("CARGO_PKG_VERSION");
const HOST:&str="github.com";
const REPO:&str="/Romer485/rvisor-descargas/releases";
const DAY:u64=24*60*60;
const MAX_MANIFEST:usize=4096;
const MAX_SETUP:usize=100*1024*1024;

#[derive(Clone,Debug,PartialEq,Eq)]
pub struct Release{pub version:String,sha256:String}
pub enum Event{Available(Release),UpToDate,Ready(PathBuf),Failed(String)}
static EVENT:Mutex<Option<Event>>=Mutex::new(None);

pub fn take()->Option<Event>{EVENT.lock().ok().and_then(|mut e|e.take())}
pub fn put(event:Event){if let Ok(mut e)=EVENT.lock(){*e=Some(event)}}
fn send(hwnd:usize,event:Event){put(event);unsafe{PostMessageW(hwnd as Hwnd,WM_UPDATE,0,0);}}

fn version(s:&str)->Option<[u32;3]>{
    let mut parts=s.split('.');let mut out=[0;3];
    for slot in &mut out{let p=parts.next()?;if p.is_empty()||p.len()>5||!p.bytes().all(|b|b.is_ascii_digit()){return None}*slot=p.parse().ok()?;}
    if parts.next().is_some(){None}else{Some(out)}
}
fn newer(candidate:&str,current:&str)->bool{matches!((version(candidate),version(current)),(Some(a),Some(b)) if a>b)}
fn parse(text:&str)->Option<Release>{
    let field=|key:&str|text.lines().find_map(|l|l.trim().strip_prefix(key)?.strip_prefix('=')).map(str::trim);
    let v=field("version")?;let hash=field("sha256")?.to_ascii_lowercase();
    if version(v).is_none()||hash.len()!=64||!hash.bytes().all(|b|b.is_ascii_hexdigit()){return None}
    Some(Release{version:v.into(),sha256:hash})
}
fn data_dir()->Option<PathBuf>{std::env::var_os("LOCALAPPDATA").map(|p|PathBuf::from(p).join("Rvisor"))}
fn due(last:Option<u64>,now:u64)->bool{last.is_none_or(|t|t>now||now-t>=DAY)}

/// Revisión automática: en segundo plano, como mucho una vez al día y sin molestar si falla.
pub fn check_daily(hwnd:Hwnd){
    let target=hwnd as usize;
    std::thread::spawn(move||{
        std::thread::sleep(Duration::from_secs(2));
        let Some(dir)=data_dir()else{return};let stamp=dir.join("ultima_revision.txt");
        let now=SystemTime::now().duration_since(UNIX_EPOCH).map(|d|d.as_secs()).unwrap_or(0);
        if !due(fs::read_to_string(&stamp).ok().and_then(|s|s.trim().parse().ok()),now){return}
        let Ok(found)=latest()else{return};
        let _=fs::create_dir_all(&dir);let _=fs::write(&stamp,now.to_string());
        if let Some(r)=found{send(target,Event::Available(r))}
    });
}
/// Revisión pedida desde el menú: siempre responde.
pub fn check_now(hwnd:Hwnd){
    let target=hwnd as usize;
    std::thread::spawn(move||send(target,match latest(){Ok(Some(r))=>Event::Available(r),Ok(None)=>Event::UpToDate,Err(e)=>Event::Failed(e)}));
}
pub fn download(hwnd:Hwnd,release:Release){
    let target=hwnd as usize;
    std::thread::spawn(move||send(target,match fetch_setup(&release){Ok(p)=>Event::Ready(p),Err(e)=>Event::Failed(e)}));
}
pub fn latest()->Result<Option<Release>,String>{
    let bytes=get(&format!("{REPO}/latest/download/version.txt"),MAX_MANIFEST)?;
    let release=std::str::from_utf8(&bytes).ok().and_then(parse).ok_or("La información de la versión no es válida.")?;
    Ok(newer(&release.version,CURRENT).then_some(release))
}
pub fn fetch_setup(r:&Release)->Result<PathBuf,String>{
    let name=format!("Rvisor_{}_Setup.exe",r.version);
    let bytes=get(&format!("{REPO}/download/v{}/{name}",r.version),MAX_SETUP)?;
    if sha256(&bytes)?!=r.sha256{return Err("El archivo descargado no coincide con el publicado. No se instaló.".into())}
    let dir=data_dir().ok_or("No se encontró la carpeta de datos.")?.join("actualizacion");
    fs::create_dir_all(&dir).map_err(|e|e.to_string())?;
    let path=dir.join(name);fs::write(&path,&bytes).map_err(|e|e.to_string())?;
    fs::write(dir.join("sha256.txt"),&r.sha256).map_err(|e|e.to_string())?;
    Ok(path)
}
/// Abre el instalador con permiso de administrador. Mientras se comprueba y se
/// inicia, el archivo queda bloqueado para que nadie pueda cambiarlo.
pub unsafe fn install(hwnd:Hwnd,setup:&Path)->Result<(),String>{
    use std::io::Read;
    let expected=fs::read_to_string(setup.with_file_name("sha256.txt")).map_err(|e|e.to_string())?;
    let mut file=fs::OpenOptions::new().read(true).share_mode(1).open(setup).map_err(|e|e.to_string())?;
    let mut bytes=Vec::new();file.read_to_end(&mut bytes).map_err(|e|e.to_string())?;
    if sha256(&bytes)?!=expected.trim(){return Err("El instalador cambió después de descargarse. No se instaló.".into())}
    let path=wide(&setup.to_string_lossy());
    let code=ShellExecuteW(hwnd,wide("runas").as_ptr(),path.as_ptr(),wide("/SILENT /NORESTART").as_ptr(),ptr::null(),1)as usize;
    drop(file);
    if code>32{Ok(())}else{Err("No se dio el permiso de administrador. La actualización queda para después.".into())}
}

#[link(name="bcrypt")]
extern "system"{fn BCryptHash(alg:Handle,secret:*const u8,secret_len:u32,input:*const u8,input_len:u32,out:*mut u8,out_len:u32)->i32;}
fn sha256(bytes:&[u8])->Result<String,String>{
    let mut out=[0u8;32];
    // 0x41 = BCRYPT_SHA256_ALG_HANDLE (Windows 10 o posterior).
    let status=unsafe{BCryptHash(0x41usize as Handle,ptr::null(),0,bytes.as_ptr(),bytes.len()as u32,out.as_mut_ptr(),32)};
    if status!=0{return Err("No se pudo comprobar el archivo descargado.".into())}
    Ok(out.iter().map(|b|format!("{b:02x}")).collect())
}

#[link(name="winhttp")]
extern "system"{
    fn WinHttpOpen(agent:*const u16,access:u32,proxy:*const u16,bypass:*const u16,flags:u32)->Handle;
    fn WinHttpSetTimeouts(h:Handle,resolve:i32,connect:i32,send:i32,receive:i32)->i32;
    fn WinHttpConnect(session:Handle,server:*const u16,port:u16,reserved:u32)->Handle;
    fn WinHttpOpenRequest(connect:Handle,verb:*const u16,path:*const u16,version:*const u16,referrer:*const u16,accept:*const *const u16,flags:u32)->Handle;
    fn WinHttpSendRequest(request:Handle,headers:*const u16,headers_len:u32,body:*const c_void,body_len:u32,total:u32,context:usize)->i32;
    fn WinHttpReceiveResponse(request:Handle,reserved:*mut c_void)->i32;
    fn WinHttpQueryHeaders(request:Handle,level:u32,name:*const u16,buffer:*mut c_void,len:*mut u32,index:*mut u32)->i32;
    fn WinHttpReadData(request:Handle,buffer:*mut c_void,len:u32,read:*mut u32)->i32;
    fn WinHttpCloseHandle(h:Handle)->i32;
}
struct Http(Handle);
impl Http{fn new(h:Handle)->Result<Self,String>{if h.is_null(){Err(OFFLINE.into())}else{Ok(Self(h))}}}
impl Drop for Http{fn drop(&mut self){unsafe{WinHttpCloseHandle(self.0);}}}
const OFFLINE:&str="No se pudo conectar. Revisa tu conexión a internet.";
fn get(path:&str,limit:usize)->Result<Vec<u8>,String>{
    unsafe{
        // 4 = proxy automático de Windows. WinHTTP valida el certificado y no baja de HTTPS a HTTP.
        let session=Http::new(WinHttpOpen(wide("Rvisor").as_ptr(),4,ptr::null(),ptr::null(),0))?;
        WinHttpSetTimeouts(session.0,5000,5000,10000,20000);
        let connect=Http::new(WinHttpConnect(session.0,wide(HOST).as_ptr(),443,0))?;
        let request=Http::new(WinHttpOpenRequest(connect.0,wide("GET").as_ptr(),wide(path).as_ptr(),ptr::null(),ptr::null(),ptr::null(),0x0080_0000|0x100))?; // SECURE | REFRESH
        if WinHttpSendRequest(request.0,ptr::null(),0,ptr::null(),0,0,0)==0||WinHttpReceiveResponse(request.0,ptr::null_mut())==0{return Err(OFFLINE.into())}
        let(mut code,mut size)=(0u32,4u32);
        if WinHttpQueryHeaders(request.0,19|0x2000_0000,ptr::null(),(&mut code as*mut u32).cast(),&mut size,ptr::null_mut())==0||code!=200{return Err(format!("El servidor de actualizaciones respondió con el código {code}."))}
        let mut out=Vec::new();let mut chunk=vec![0u8;64*1024];
        loop{
            let mut n=0u32;
            if WinHttpReadData(request.0,chunk.as_mut_ptr().cast(),chunk.len()as u32,&mut n)==0{return Err("La descarga se interrumpió.".into())}
            if n==0{return Ok(out)}
            if out.len()+n as usize>limit{return Err("El archivo es más grande de lo esperado.".into())}
            out.extend_from_slice(&chunk[..n as usize]);
        }
    }
}

#[cfg(test)]mod tests{
    use super::*;
    #[test]fn compares_versions_as_numbers(){
        assert!(newer("0.5.10","0.5.9"));assert!(newer("1.0.0","0.99.99"));
        for(a,b)in[("0.5.2","0.5.2"),("0.5.1","0.5.2"),("0.6","0.5.2"),("0.6.0-beta","0.5.2"),("../../x","0.5.2")]{assert!(!newer(a,b),"{a}");}
        assert!(version(CURRENT).is_some());
    }
    #[test]fn rejects_bad_manifests(){
        let hash="AB".repeat(32);
        let ok=parse(&format!("version=0.6.0\r\nsha256={hash}\r\n")).unwrap();assert_eq!(ok.version,"0.6.0");assert_eq!(ok.sha256,hash.to_lowercase());
        for bad in["".to_string(),"version=0.6.0".into(),format!("version=../x\nsha256={hash}"),"version=0.6.0\nsha256=abc".into(),"<html>404</html>".into()]{assert!(parse(&bad).is_none(),"{bad}");}
    }
    #[test]fn checks_once_a_day(){assert!(due(None,10));assert!(!due(Some(1000),1000+DAY-1));assert!(due(Some(1000),1000+DAY));assert!(due(Some(5000),1000));}
    #[test]fn sha256_matches_known_value(){assert_eq!(sha256(b"abc").unwrap(),"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");}
}
