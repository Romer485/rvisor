//! Colores claro/oscuro, escala de pantalla y preferencias guardadas.
use crate::win::*;
use std::{path::PathBuf,ptr,sync::atomic::{AtomicBool,AtomicI32,Ordering::Relaxed}};

static DARK:AtomicBool=AtomicBool::new(true);
static BLACK:AtomicBool=AtomicBool::new(false);
static DPI:AtomicI32=AtomicI32::new(96);

fn pick(dark:u32,light:u32)->u32{if DARK.load(Relaxed){dark}else{light}}
pub fn is_dark()->bool{DARK.load(Relaxed)}
pub fn back()->u32{pick(rgb(28,28,28),rgb(243,243,243))}
pub fn surface()->u32{pick(rgb(34,34,37),rgb(251,251,251))}
pub fn control()->u32{pick(rgb(48,48,52),rgb(233,233,235))}
pub fn hover()->u32{pick(rgb(58,58,63),rgb(222,222,225))}
pub fn border()->u32{pick(rgb(62,62,66),rgb(214,214,218))}
pub fn fore()->u32{pick(rgb(239,242,246),rgb(27,27,30))}
pub fn muted()->u32{pick(rgb(166,174,186),rgb(92,96,104))}
pub fn disabled()->u32{pick(rgb(100,102,108),rgb(168,170,176))}
pub fn accent()->u32{pick(rgb(255,161,79),rgb(178,82,8))}
pub fn accent_hover()->u32{pick(rgb(255,189,125),rgb(152,68,4))}
pub fn accent_soft()->u32{pick(rgb(76,49,32),rgb(255,229,206))}
pub fn on_accent()->u32{pick(rgb(28,28,28),rgb(255,255,255))}
/// Fondo detrás de la foto: negro en pantalla completa.
pub fn canvas()->u32{if BLACK.load(Relaxed){0}else{back()}}
pub fn set_black(on:bool){BLACK.store(on,Relaxed)}

/// Unidades de diseño (a 100 %) a píxeles reales y al revés.
fn scaled(v:i32,dpi:i32)->i32{(i64::from(v)*i64::from(dpi)+48).div_euclid(96)as i32}
pub fn dp(v:i32)->i32{scaled(v,DPI.load(Relaxed))}
pub fn ui(v:i32)->i32{(i64::from(v)*96).div_euclid(i64::from(DPI.load(Relaxed)))as i32}
fn ui_up(v:i32)->i32{-ui(-v)}
pub fn to_px(r:Rect)->Rect{Rect::new(dp(r.left),dp(r.top),dp(r.right),dp(r.bottom))}
pub fn to_ui(r:Rect)->Rect{Rect::new(ui(r.left),ui(r.top),ui_up(r.right),ui_up(r.bottom))}
pub fn set_dpi(dpi:u32){DPI.store((dpi as i32).clamp(96,480),Relaxed)}

#[derive(Clone,Copy,PartialEq,Eq,Debug,Default)] pub enum Mode{#[default]Auto,Light,Dark}
#[derive(Clone,Copy,PartialEq,Eq,Debug,Default)] pub enum Order{#[default]NameUp,NameDown,Newest,Oldest}
#[derive(Clone,Copy,PartialEq,Eq,Debug,Default)] pub struct Settings{pub mode:Mode,pub order:Order}
impl Settings{
    fn file()->Option<PathBuf>{Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Rvisor").join("ajustes.txt"))}
    fn parse(text:&str)->Self{
        let mut s=Self::default();
        for line in text.lines(){match line.trim(){
            "tema=claro"=>s.mode=Mode::Light,"tema=oscuro"=>s.mode=Mode::Dark,
            "orden=nombre-desc"=>s.order=Order::NameDown,"orden=recientes"=>s.order=Order::Newest,"orden=antiguas"=>s.order=Order::Oldest,_=>{}
        }}s
    }
    fn text(self)->String{format!("tema={}\norden={}\n",match self.mode{Mode::Auto=>"auto",Mode::Light=>"claro",Mode::Dark=>"oscuro"},match self.order{Order::NameUp=>"nombre",Order::NameDown=>"nombre-desc",Order::Newest=>"recientes",Order::Oldest=>"antiguas"})}
    pub fn load()->Self{Self::file().and_then(|f|std::fs::read_to_string(f).ok()).map_or_else(Self::default,|t|Self::parse(&t))}
    pub fn save(self){if let Some(f)=Self::file(){if let Some(d)=f.parent(){let _=std::fs::create_dir_all(d);}let _=std::fs::write(f,self.text());}}
    /// Aplica el tema; devuelve true si los colores cambiaron.
    pub fn apply(self)->bool{let dark=match self.mode{Mode::Light=>false,Mode::Dark=>true,Mode::Auto=>system_dark()};DARK.swap(dark,Relaxed)!=dark}
}
fn system_dark()->bool{
    let key=wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");let name=wide("AppsUseLightTheme");
    let mut v=0u32;let mut n=4u32;
    let e=unsafe{RegGetValueW(0x8000_0001u32 as i32 as isize as Handle,key.as_ptr(),name.as_ptr(),0x10,ptr::null_mut(),(&mut v as *mut u32).cast(),&mut n)};
    e==0&&v==0
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn scaling_is_exact_at_common_sizes(){assert_eq!(scaled(50,96),50);assert_eq!(scaled(50,120),63);assert_eq!(scaled(46,144),69);assert_eq!(scaled(-50,192),-100);}
    #[test]fn settings_roundtrip_and_ignore_garbage(){
        for mode in[Mode::Auto,Mode::Light,Mode::Dark]{for order in[Order::NameUp,Order::NameDown,Order::Newest,Order::Oldest]{let s=Settings{mode,order};assert_eq!(Settings::parse(&s.text()),s);}}
        assert_eq!(Settings::parse("tema=rosa\nxx"),Settings::default());
    }
}
