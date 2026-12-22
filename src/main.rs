#![cfg_attr(not(test), windows_subsystem = "windows")]
mod adjustments;
mod anim;
mod context_menu;
mod crop;
mod d2d;
mod decode;
mod draw;
mod editor;
mod file_actions;
mod gallery;
mod loader;
mod meta;
mod quality;
mod resize_dialog;
mod surface;
mod theme;
mod update;
mod win;
use adjustments::Adjustments;
use crop::{Crop,Ratio,Corner,Edge,Gesture};
use decode::Image;
use draw::*;
use editor::{ratio_name,Step,Tone,Tool};
use loader::{Job,Loader,Output,Thumbs};
use surface::Surface;
use theme::*;
use win::*;
use std::{cell::RefCell, collections::VecDeque, ffi::OsString, os::windows::{ffi::{OsStringExt,OsStrExt},fs::MetadataExt}, path::{Path,PathBuf}, ptr, time::Instant};

// Medidas de diseño a 100 %; `theme::dp` las convierte a píxeles de la pantalla.
const VIEW_TOP:i32=50;
const VIEW_BOTTOM:i32=46;
const CROP_BAR:i32=56;
const FILM_HEIGHT:i32=84;
const SIDE:i32=296;
const MIN_W:i32=820;
const MIN_H:i32=560;
const TIMER_SLIDE:usize=1;const TIMER_SETTLE:usize=2;const TIMER_FRAME:usize=3;const TIMER_TURN:usize=4;const TIMER_UPDATE:usize=7;

#[derive(Clone,Copy,PartialEq,Eq,Debug)]
enum Action{Open,Folder,Gallery,Viewer,Edit,Leave,Save,SaveMenu,SaveAs,SaveOriginal,Info,Prev,Next,Fit,Actual,Minus,Plus,Rotate,RotateLeft,Flip,FlipV,Full,Slide,Engine,More,OpenWith,
    SortMenu,Sort(Order),ThemeMenu,Theme(Mode),Crop,AdjustTab,Filters,Pen,Apply,RatioMenu,Ratio(Ratio),Filter(u8),PenColor(u8),PenSize(u8),CancelAdjust,Compare,ResizeCustom,Undo,Redo,Reset,
    CopyImage,CopyFile,CopyPath,Reveal,Print,Share,DeleteFile,Wallpaper,Filmstrip,Minimize,Maximize,Close,Update}
struct Button{rect:Rect,label:&'static str,text:String,action:Action,on:bool,enabled:bool}
impl Button{
    #[allow(clippy::too_many_arguments)]
    fn new(x:i32,y:i32,w:i32,h:i32,label:&'static str,action:Action,on:bool,enabled:bool)->Self{Self{rect:Rect::new(x,y,x+w,y+h),label,text:String::new(),action,on,enabled}}
}
type Stamp=(u64,u64);
struct App{
    hwnd:Hwnd,canvas:Hwnd,search_box:Hwnd,settings:Settings,
    files:Vec<PathBuf>,times:Vec<u64>,index:usize,folder:Option<PathBuf>,image:Option<Image>,file_len:Option<u64>,
    loader:Loader,id:u64,epoch:u64,loading:bool,upgrading:bool,ms:u128,
    /// Archivo cuyo contenido es exactamente `image`; None si se giró o editó.
    shown:Option<(PathBuf,Stamp)>,cache:VecDeque<(PathBuf,Stamp,Image)>,
    anim:Option<anim::Animation>,anim_at:usize,
    thumbs:Thumbs,gallery:bool,visible:Vec<usize>,scroll:i32,scroll_grip:Option<i32>,hover_tile:Option<usize>,query:String,filmstrip:bool,
    renderer:Option<d2d::Renderer>,gpu:bool,engine:&'static str,revision:u64,
    fit:bool,zoom:f64,pan:(i32,i32),drag:Option<(i32,i32)>,turns:u32,turn_dirty:bool,turn_error:Option<String>,
    editing:bool,edit_pending:bool,dirty:bool,undo:VecDeque<Step>,redo:VecDeque<Step>,tone:Tone,adjust_base:Option<Image>,adjust_preview:Option<Image>,adjust_drag:Option<usize>,angle_drag:bool,compare:bool,filters:bool,filter_thumbs:Vec<Image>,
    crop:bool,selection:Option<Crop>,ratio:Ratio,crop_gesture:Option<Gesture>,pen:bool,pen_last:Option<(u32,u32)>,pen_color:usize,pen_size:usize,
    quality_frame:Option<quality::Frame>,quality_serial:u64,quality_ms:u128,canvas_buffer:Surface,ui_buffer:Surface,display_revision:u64,display_copy:Option<Vec<u8>>,hover:Option<Action>,preview_rect:Option<Rect>,fast_interaction:bool,zoom_slider_drag:bool,
    status:String,info:bool,slideshow:bool,slide_full:bool,fullscreen:bool,old_rect:Rect,old_style:isize,
    smoke:Option<PathBuf>,smoke_zoom:bool,
}
thread_local!{static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn with_app<R>(f:impl FnOnce(&mut App)->R)->Option<R>{
    APP.with(|c|c.try_borrow_mut().ok().and_then(|mut a|a.as_mut().map(f)))
}
fn supported(p:&Path)->bool{
    if p.file_name().is_some_and(|n|n.to_string_lossy().starts_with(".rvisor-")){return false} // respaldos propios
    p.extension().and_then(|x|x.to_str()).is_some_and(|e|matches!(e.to_ascii_lowercase().as_str(),"jpg"|"jpeg"|"jfif"|"png"|"bmp"|"gif"|"tif"|"tiff"|"ico"|"webp"|"heic"|"heif"|"avif"|"jxr"|"wdp"|"dng"|"arw"|"cr2"|"cr3"|"nef"|"raf"|"rw2"|"orf"|"raw"))
}
fn path_name(p:&Path)->String{p.file_name().unwrap_or_default().to_string_lossy().into_owned()}
fn stamp(p:&Path)->Option<Stamp>{std::fs::metadata(p).ok().map(|m|(m.len(),m.last_write_time()))}
/// Orden natural de Windows: «foto 2» va antes que «foto 10».
fn natural(a:&Path,b:&Path)->std::cmp::Ordering{
    let w=|p:&Path|->Vec<u16>{p.file_name().unwrap_or_default().encode_wide().chain(Some(0)).collect()};
    unsafe{StrCmpLogicalW(w(a).as_ptr(),w(b).as_ptr())}.cmp(&0).then_with(||a.cmp(b))
}
fn local_month(t:u64)->(u16,u16){
    if t==0{return(0,0)}let mut local=0u64;let mut s=[0u16;8];
    if unsafe{FileTimeToLocalFileTime(&t,&mut local)==0||FileTimeToSystemTime(&local,s.as_mut_ptr())==0}{(0,0)}else{(s[0],s[1])}
}

impl App{
    fn new(hwnd:Hwnd,canvas:Hwnd,search_box:Hwnd,smoke:Option<PathBuf>)->Self{
        Self{hwnd,canvas,search_box,settings:Settings::default(),files:Vec::new(),times:Vec::new(),index:0,folder:None,image:None,file_len:None,
            loader:Loader::new(hwnd),id:0,epoch:0,loading:false,upgrading:false,ms:0,shown:None,cache:VecDeque::new(),anim:None,anim_at:0,
            thumbs:Thumbs::new(hwnd),gallery:false,visible:Vec::new(),scroll:0,scroll_grip:None,hover_tile:None,query:String::new(),filmstrip:false,
            renderer:Some(d2d::Renderer::new(canvas)),gpu:true,engine:"GDI",revision:0,fit:true,zoom:1.0,pan:(0,0),drag:None,turns:0,turn_dirty:false,turn_error:None,
            editing:false,edit_pending:false,dirty:false,undo:VecDeque::new(),redo:VecDeque::new(),tone:Tone::default(),adjust_base:None,adjust_preview:None,adjust_drag:None,angle_drag:false,compare:false,filters:false,filter_thumbs:Vec::new(),
            crop:false,selection:None,ratio:Ratio::Free,crop_gesture:None,pen:false,pen_last:None,pen_color:0,pen_size:1,
            quality_frame:None,quality_serial:0,quality_ms:0,canvas_buffer:Surface::new(),ui_buffer:Surface::new(),display_revision:u64::MAX,display_copy:None,hover:None,preview_rect:None,fast_interaction:false,zoom_slider_drag:false,
            status:String::new(),info:false,slideshow:false,slide_full:false,fullscreen:false,old_rect:Rect::default(),old_style:0,smoke,smoke_zoom:false}
    }
    fn viewer_mode(&self)->bool{!self.gallery&&!self.editing&&!self.fullscreen}
    fn chrome_heights(&self)->(i32,i32){if self.fullscreen{(0,0)}else{(VIEW_TOP,VIEW_BOTTOM+if self.editing&&self.crop{CROP_BAR}else if self.viewer_mode()&&self.filmstrip{FILM_HEIGHT}else{0})}}
    unsafe fn frame_inset(&self)->i32{if self.fullscreen||self.hwnd.is_null()||IsZoomed(self.hwnd)!=0{0}else{dp(6)}}
    unsafe fn layout_children(&self){
        if self.hwnd.is_null()||self.canvas.is_null(){return}
        let mut parent=Rect::default();GetClientRect(self.hwnd,&mut parent);let(top,bottom)=self.chrome_heights();let(top,bottom)=(dp(top),dp(bottom));let inset=self.frame_inset();
        let w=(parent.width()-inset*2).max(1);let h=(parent.height()-top-bottom).max(1);
        let mut child=Rect::default();GetClientRect(self.canvas,&mut child);let mut actual=Rect::default();GetWindowRect(self.canvas,&mut actual);let mut po=Point{x:actual.left,y:actual.top};ScreenToClient(self.hwnd,&mut po);
        if child.width()!=w||child.height()!=h||po.x!=inset||po.y!=top{MoveWindow(self.canvas,inset,top,w,h,1);}
    }
    fn layout_now(&self){unsafe{self.layout_children()}}
    fn redraw(&self){unsafe{if !self.hwnd.is_null(){self.layout_children();InvalidateRect(self.hwnd,ptr::null(),0);}}self.redraw_canvas()}
    fn redraw_canvas(&self){unsafe{if !self.canvas.is_null(){InvalidateRect(self.canvas,ptr::null(),0);}}}
    fn timer(&self,id:usize,ms:u32){if !self.hwnd.is_null(){unsafe{if ms==0{KillTimer(self.hwnd,id);}else{SetTimer(self.hwnd,id,ms,ptr::null_mut());}}}}
    fn interaction(&mut self){if !self.hwnd.is_null(){self.fast_interaction=true;self.timer(TIMER_SETTLE,130)}}
    fn touch(&mut self){self.revision=self.revision.wrapping_add(1);self.redraw()}
    fn current(&self)->Option<&Path>{self.files.get(self.index).map(PathBuf::as_path)}
    /// Zona de la foto en píxeles reales.
    fn canvas_rect(&self)->Rect{if let Some(r)=self.preview_rect{return r}let mut r=Rect::default();unsafe{GetClientRect(self.canvas,&mut r);}r}
    fn canvas_ui(&self)->Rect{to_ui(self.canvas_rect())}
    fn view_area(&self,r:Rect)->Rect{if !self.fullscreen&&((self.editing&&!self.crop)||self.info){Rect::new(0,0,(r.right-dp(SIDE)).max(1),r.bottom)}else{r}}
    fn clear_edit(&mut self){
        self.editing=false;self.edit_pending=false;self.dirty=false;self.undo.clear();self.redo.clear();self.crop=false;self.selection=None;self.crop_gesture=None;self.ratio=Ratio::Free;self.pen=false;self.pen_last=None;self.turns=0;self.turn_dirty=false;self.filters=false;
        self.tone=Tone::default();self.adjust_base=None;self.adjust_preview=None;self.adjust_drag=None;self.angle_drag=false;self.compare=false;self.filter_thumbs.clear();
    }
    fn stop_slide(&mut self){self.slideshow=false;self.timer(TIMER_SLIDE,0)}
    fn stop_animation(&mut self){self.anim=None;self.timer(TIMER_FRAME,0)}

    // --- Carga ---
    /// La foto anterior sigue en pantalla hasta que la nueva está lista.
    fn request(&mut self,full:bool){
        let Some(path)=self.current().map(Path::to_path_buf)else{return};
        self.id=self.id.wrapping_add(1);self.loading=true;self.upgrading=false;self.status.clear();self.ms=0;
        if !self.loader.request(self.id,path,Job::Image{full}){self.loading=false;self.status="No se pudo iniciar la lectura.".into()}
        self.redraw();
    }
    /// Pide el tamaño real cuando el zoom ya muestra más detalle que la vista reducida.
    fn want_full(&mut self){
        if self.editing||self.loading||self.upgrading{return}
        let need=self.scale(self.canvas_rect());let Some(im)=self.image.as_ref()else{return};
        if im.is_full()||u64::from(im.original_width)*u64::from(im.original_height)>decode::MAX_FULL||need*im.original_width as f64<=im.width as f64*1.02{return}
        let Some(path)=self.current().map(Path::to_path_buf)else{return};
        self.id=self.id.wrapping_add(1);self.upgrading=self.loader.request(self.id,path,Job::Image{full:true});
    }
    fn store(&mut self,path:PathBuf,mark:Stamp,im:Image){
        const TOTAL:usize=300*1024*1024;
        if im.pixels.len()>TOTAL/2{return}
        self.cache.retain(|c|c.0!=path);self.cache.push_back((path,mark,im));
        while self.cache.len()>4||self.cache.iter().map(|c|c.2.pixels.len()).sum::<usize>()>TOTAL{self.cache.pop_front();}
    }
    /// Guarda la foto que se deja de ver, para volver a ella al instante.
    fn stash(&mut self){if let Some((path,mark))=self.shown.take(){if let Some(im)=self.image.take(){self.store(path,mark,im)}}}
    fn cached(&mut self,path:&Path)->Option<Image>{
        let i=self.cache.iter().position(|c|c.0==path)?;let(_,mark,im)=self.cache.remove(i)?;(stamp(path)==Some(mark)).then_some(im)
    }
    fn accept(&mut self,mut im:Image){
        for _ in 0..self.turns%4{im.rotate_clockwise()}
        self.stash();self.loading=false;self.upgrading=false;self.shown=if self.turns==0{self.current().and_then(|p|Some((p.to_path_buf(),stamp(p)?)))}else{None};
        self.image=Some(im);self.quality_frame=None;self.display_copy=None;
        if std::mem::take(&mut self.edit_pending){if self.image.as_ref().is_some_and(Image::is_full){self.start_editing()}else{self.status="Esta foto es demasiado grande para editarla.".into()}}
        else{
            let moving=self.current().and_then(Path::extension).is_some_and(|e|e.eq_ignore_ascii_case("gif")||e.eq_ignore_ascii_case("webp"));
            if let Some(p)=self.current().filter(|_|moving).map(Path::to_path_buf){self.loader.request(self.id,p,Job::Frames);}
            self.prepare_neighbours();
        }
        let title=self.current().map_or_else(||"Rvisor".into(),|f|format!("{} | Rvisor",path_name(f)));
        unsafe{if !self.hwnd.is_null(){SetWindowTextW(self.hwnd,wide(&title).as_ptr());}}
        self.touch();
    }
    fn prepare_neighbours(&mut self){
        let n=self.files.len();if n<2||self.gallery||self.editing||self.smoke.is_some(){return}
        let mut list:Vec<PathBuf>=[(self.index+1)%n,(self.index+n-1)%n].into_iter().filter(|i|*i!=self.index).map(|i|self.files[i].clone()).filter(|p|!self.cache.iter().any(|c|&c.0==p)).collect();
        list.dedup();self.loader.prepare(self.epoch,list);
    }
    fn receive(&mut self){
        while let Ok(r)=self.loader.rx.try_recv(){
            let current=self.current().is_some_and(|p|p==r.path);
            match r.output{
                Output::Ahead(_) if r.id!=self.epoch=>{}
                Output::Ahead(im)=>{
                    if current{if self.loading&&!self.edit_pending&&!self.gallery{self.id=self.id.wrapping_add(1);self.accept(im)}}
                    else if let Some(mark)=stamp(&r.path){self.store(r.path,mark,im)}
                }
                _ if r.id!=self.id||self.gallery=>{}
                Output::Frames(a)=>{if !self.editing{if let Some(a)=a{self.shown=None;self.timer(TIMER_FRAME,a.frames[0].1);self.anim_at=0;self.anim=Some(a);}}}
                Output::Image(Ok(mut im)) if self.upgrading=>{
                    // Misma foto con más detalle: se conservan zoom y posición.
                    for _ in 0..self.turns%4{im.rotate_clockwise()}self.upgrading=false;self.image=Some(im);self.touch()
                }
                Output::Image(Err(_)) if self.upgrading=>self.upgrading=false,
                Output::Image(Ok(im))=>{self.ms=r.ms;self.accept(im)}
                Output::Image(Err(e))=>{self.stash();self.loading=false;self.edit_pending=false;self.image=None;self.display_copy=None;self.quality_frame=None;self.status=e;self.touch()}
            }
        }
        // Exercise the actual HWND render path even in a hidden smoke-test
        // process, where Windows doesn't guarantee natural WM_PAINT messages.
        if self.image.is_some()&&!self.loading&&self.smoke.is_some()&&!self.canvas.is_null(){unsafe{let dc=GetDC(self.canvas);let r=self.canvas_rect();if !dc.is_null()&&r.width()>0&&r.height()>0{self.paint_canvas(dc,r);}if !dc.is_null(){ReleaseDC(self.canvas,dc);}}}
    }
    fn next_frame(&mut self){
        let(Some(a),Some(old))=(self.anim.as_ref(),self.image.as_ref())else{self.stop_animation();return};
        let(w,h)=if self.turns%2==1{(old.height,old.width)}else{(old.width,old.height)};
        self.anim_at=(self.anim_at+1)%a.frames.len();let(pixels,ms)=&a.frames[self.anim_at];let ms=*ms;
        if pixels.len()!=w as usize*h as usize*4{self.stop_animation();return}
        let mut im=Image{original_width:w,original_height:h,width:w,height:h,pixels:pixels.clone(),capture_date:old.capture_date.clone()};
        for _ in 0..self.turns%4{im.rotate_clockwise()}
        self.image=Some(im);self.revision=self.revision.wrapping_add(1);self.timer(TIMER_FRAME,ms);self.redraw_canvas();
    }
    fn scan(&mut self,dir:&Path){
        let list:Vec<(PathBuf,u64)>=std::fs::read_dir(dir).ok().map(|entries|entries.filter_map(Result::ok)
            .filter(|e|e.file_type().is_ok_and(|t|t.is_file())&&supported(&e.path())).map(|e|(e.path(),e.metadata().map_or(0,|m|m.last_write_time()))).collect()).unwrap_or_default();
        (self.files,self.times)=list.into_iter().unzip();self.index=0;self.sort_files();self.folder=Some(dir.to_path_buf());
    }
    /// Reordena y mantiene seleccionada la misma foto.
    fn sort_files(&mut self){
        let selected=self.current().map(Path::to_path_buf);self.times.resize(self.files.len(),0);
        let mut list:Vec<(PathBuf,u64)>=std::mem::take(&mut self.files).into_iter().zip(std::mem::take(&mut self.times)).collect();
        let order=self.settings.order;
        list.sort_by(|a,b|match order{Order::NameUp=>natural(&a.0,&b.0),Order::NameDown=>natural(&b.0,&a.0),Order::Newest=>b.1.cmp(&a.1).then_with(||natural(&a.0,&b.0)),Order::Oldest=>a.1.cmp(&b.1).then_with(||natural(&a.0,&b.0))});
        (self.files,self.times)=list.into_iter().unzip();
        if let Some(i)=selected.and_then(|s|self.files.iter().position(|p|*p==s)){self.index=i}
    }
    fn open(&mut self,path:PathBuf){
        let path=if path.is_absolute(){path}else{std::env::current_dir().unwrap_or_default().join(path)};
        if !path.is_file(){self.status="El archivo no existe.".into();self.redraw();return}
        self.flush_turn();
        if let Some(parent)=path.parent(){self.scan(parent)}
        if !self.files.contains(&path){self.files.push(path.clone());self.times.push(stamp(&path).map_or(0,|s|s.1));self.sort_files()}
        self.show_index(self.files.iter().position(|p|p==&path).unwrap_or(0));
    }
    fn open_index(&mut self,index:usize){if index<self.files.len(){self.flush_turn();self.show_index(index)}}
    fn show_index(&mut self,index:usize){
        self.index=index;self.gallery=false;self.clear_edit();self.stop_animation();self.fit=true;self.pan=(0,0);self.hover_tile=None;
        let path=self.files[index].clone();self.file_len=stamp(&path).map(|s|s.0);
        unsafe{if !self.hwnd.is_null(){resize_search(self);SetFocus(self.hwnd);}}
        if let Some(im)=self.cached(&path){self.id=self.id.wrapping_add(1);self.status.clear();self.ms=0;self.accept(im)}else{self.request(false)}
        // Si el giro de la foto anterior falló, se avisa aunque ya no esté en pantalla.
        if let Some(e)=self.turn_error.take(){self.status=e}
        self.refresh_filmstrip();
    }
    fn open_folder(&mut self,dir:PathBuf){
        self.flush_turn();self.clear_edit();self.scan(&dir);self.query.clear();self.thumbs.clear();self.scroll=0;
        unsafe{if !self.search_box.is_null(){SetWindowTextW(self.search_box,wide("").as_ptr());}}
        self.show_gallery()
    }
    fn navigate(&mut self,forward:bool){
        let n=self.files.len();if self.gallery||n<2{return}
        self.open_index(if forward{(self.index+1)%n}else{(self.index+n-1)%n});
    }
    // --- Giro que se guarda en el archivo ---
    fn turn_view(&mut self,quarters:u32){
        if self.loading||self.image.is_none(){return}
        if let Some(im)=self.image.as_mut(){for _ in 0..quarters{im.rotate_clockwise()}}
        self.turns=(self.turns+quarters)%4;self.turn_dirty=true;self.shown=None;self.fit=true;self.pan=(0,0);self.timer(TIMER_TURN,900);self.touch()
    }
    /// El archivo cambió: nada de lo leído antes sirve.
    fn rewritten(&mut self,path:&Path){self.epoch=self.epoch.wrapping_add(1);self.thumbs.forget(path);self.cache.retain(|c|c.0!=path);}
    fn flush_turn(&mut self){
        if !std::mem::take(&mut self.turn_dirty){return}self.timer(TIMER_TURN,0);
        let Some(path)=self.current().map(Path::to_path_buf)else{return};
        let result=decode::rotate_file(&path,self.turns);
        match result{
            Ok(())=>{
                self.turns=0;self.rewritten(&path);let mark=stamp(&path);self.file_len=mark.map(|m|m.0);
                if self.anim.is_none(){self.shown=mark.map(|m|(path,m));}
                if self.upgrading{self.id=self.id.wrapping_add(1);self.upgrading=false;self.want_full()}
                self.refresh_filmstrip();
            }
            Err(e)=>{self.turn_error=Some(format!("El giro de «{}» no se guardó.",path_name(&path)));self.status=e}
        }self.redraw();
    }

    // --- Vista ---
    fn film_range(&self)->std::ops::Range<usize>{let n=self.files.len();let count=n.min(11);let start=self.index.saturating_sub(count/2).min(n.saturating_sub(count));start..start+count}
    fn refresh_filmstrip(&mut self){if self.filmstrip&&!self.gallery&&!self.editing{let list:Vec<PathBuf>=self.files[self.film_range()].to_vec();self.thumbs.want(&list);self.redraw();}}
    fn film_tiles(&self,r:Rect)->Vec<(usize,Rect)>{
        if !self.filmstrip||!self.viewer_mode(){return Vec::new()}
        let range=self.film_range();let n=range.len()as i32;let(size,gap)=(64,4);let left=(r.right-(n*size+(n-1).max(0)*gap))/2;let y=r.bottom-VIEW_BOTTOM-FILM_HEIGHT+10;
        range.enumerate().map(|(k,i)|{let x=left+k as i32*(size+gap);(i,Rect::new(x,y,x+size,y+size))}).collect()
    }
    fn receive_thumbs(&mut self){self.thumbs.receive();if self.gallery{self.redraw_canvas()}else if self.filmstrip{self.redraw()}}
    fn scale(&self,r:Rect)->f64{
        if !self.fit{return self.zoom}
        let r=self.view_area(r);let margin=2*if self.fullscreen{0}else if self.crop{dp(36)}else{dp(8)};
        self.image.as_ref().map_or(1.0,|im|{
            let width=(r.width()-margin).max(1)as f64;let height=(r.height()-margin).max(1)as f64;
            (width/im.original_width.max(1)as f64).min(height/im.original_height.max(1)as f64).min(1.0)
        })
    }
    fn dest(&self,r:Rect)->Rect{
        let Some(im)=self.image.as_ref()else{return Rect::default()};
        let f=self.scale(r);let w=(im.original_width as f64*f).round().max(1.0)as i32;let h=(im.original_height as f64*f).round().max(1.0)as i32;
        let r=self.view_area(r);let x=r.left+(r.width()-w)/2+self.pan.0;let y=r.top+(r.height()-h)/2+self.pan.1;
        Rect::new(x,y,x.saturating_add(w),y.saturating_add(h))
    }
    fn clamp_pan(&mut self){let r=self.view_area(self.canvas_rect());let d=self.dest(self.canvas_rect());let mx=((d.width()-r.width()+48)/2).max(0);let my=((d.height()-r.height()+48)/2).max(0);self.pan.0=self.pan.0.clamp(-mx,mx);self.pan.1=self.pan.1.clamp(-my,my);}
    fn zoom_at(&mut self,f:f64,point:Option<(i32,i32)>){
        if self.image.is_none()||self.loading{return}
        let r=self.canvas_rect();let a=self.view_area(r);let d=self.dest(r);let(x,y)=point.filter(|(x,y)|a.contains(*x,*y)).unwrap_or((a.left+a.width()/2,a.top+a.height()/2));
        let ux=(x-d.left)as f64/d.width().max(1)as f64;let uy=(y-d.top)as f64/d.height().max(1)as f64;let scale=self.scale(r);
        self.fit=false;self.zoom=(scale*f).clamp(0.03,8.0);self.pan=(0,0);let nd=self.dest(r);self.pan=((x-nd.left)-(ux*nd.width()as f64).round()as i32,(y-nd.top)-(uy*nd.height()as f64).round()as i32);
        self.clamp_pan();self.interaction();self.want_full();self.redraw()
    }
    fn zoom_by(&mut self,f:f64){self.zoom_at(f,None)}
    fn zoom_fit(&mut self){self.fit=true;self.pan=(0,0);self.redraw()}
    fn actual(&mut self){self.fit=false;self.zoom=1.0;self.pan=(0,0);self.want_full();self.redraw();}
    /// Doble clic: de ajustada a tamaño real en ese punto, y de vuelta.
    fn toggle_zoom(&mut self,x:i32,y:i32){
        if self.fit{let s=self.scale(self.canvas_rect());self.zoom_at(if s<0.95{1.0/s}else{2.0/s},Some((x,y)));self.fast_interaction=false}else{self.zoom_fit()}
    }
    fn map_pixel(&self,x:i32,y:i32)->Option<(u32,u32)>{
        let im=self.image.as_ref()?;let d=self.dest(self.canvas_rect());if d.width()<=0||d.height()<=0{return None}
        if !d.contains(x,y)||!self.view_area(self.canvas_rect()).contains(x,y){return None}
        let px=((x-d.left)as f64/d.width()as f64*im.width as f64).floor();
        let py=((y-d.top)as f64/d.height()as f64*im.height as f64).floor();
        Some((px.clamp(0.0,(im.width-1)as f64)as u32,py.clamp(0.0,(im.height-1)as f64)as u32))
    }

    // --- Guardado ---
    fn save_copy(&mut self,path:PathBuf)->bool{
        let(Some(im),Some(source))=(self.image.as_ref(),self.current())else{return false};
        if !self.editing||!im.is_full(){self.status="Entra en edición para guardar una copia a tamaño original.".into();self.redraw();return false}
        let result=file_actions::export(source,&path,Some(im));let ok=result.is_ok();
        match result{Ok(())=>{self.dirty=false;self.rewritten(&path);self.status=format!("Copia guardada: {}",path_name(&path))},Err(e)=>self.status=format!("No se pudo guardar: {e}")}
        self.redraw();ok
    }
    fn save_original(&mut self)->bool{
        let Some(path)=self.current().map(Path::to_path_buf)else{return false};let Some(im)=self.image.as_ref()else{return false};
        if !self.editing||!self.dirty||!im.is_full(){return false}
        let result=file_actions::replace_original(&path,im);let ok=result.is_ok();
        match result{
            Ok(())=>{self.dirty=false;self.turns=0;self.undo.clear();self.redo.clear();self.rewritten(&path);self.file_len=stamp(&path).map(|s|s.0);self.status="Foto guardada. La original quedó como respaldo oculto en la misma carpeta.".into()},
            Err(e)=>self.status=format!("No se pudo guardar: {e}")
        }self.redraw();ok
    }
    fn simple_action(&mut self,a:Action){match a{
        Action::Prev=>self.navigate(false),Action::Next=>self.navigate(true),Action::Fit=>self.zoom_fit(),Action::Actual=>self.actual(),Action::Minus=>self.zoom_by(0.8),Action::Plus=>self.zoom_by(1.25),
        Action::Rotate if !self.editing=>self.turn_view(1),Action::RotateLeft if !self.editing=>self.turn_view(3),
        Action::Rotate|Action::RotateLeft|Action::Flip|Action::FlipV=>self.turn_edit(a),
        Action::Edit=>self.enter_editor(),Action::Leave=>if self.editing{self.exit_editor()},
        Action::Info=>{if !self.editing&&!self.gallery{self.info=!self.info;self.pan=(0,0);self.redraw()}},
        Action::Engine=>{self.gpu=!self.gpu;if !self.gpu{self.renderer=Some(d2d::Renderer::new(self.canvas));self.engine="GDI"}self.redraw()},
        Action::Sort(o)=>self.set_order(o),Action::Theme(m)=>{self.settings.mode=m;self.settings.save();self.apply_theme()},
        Action::Gallery=>{if !self.gallery{self.show_gallery()}},Action::Viewer=>{if self.gallery{self.open_index(self.index)}},
        Action::Crop=>self.editor_tab(Tool::Crop),Action::AdjustTab=>self.editor_tab(Tool::Adjust),Action::Filters=>self.editor_tab(Tool::Filters),Action::Pen=>self.editor_tab(Tool::Pen),
        Action::Apply=>{if self.gallery{self.open_index(self.index)}else if self.crop{self.commit_pending()}},Action::Undo=>self.undo_edit(),Action::Redo=>self.redo_edit(),Action::Reset=>{if self.editing{self.reset_edit()}},
        Action::Ratio(r)=>self.set_ratio(r),Action::Filter(n)=>self.set_filter(n as usize),Action::PenColor(n)=>{self.pen_color=n as usize;self.redraw()},Action::PenSize(n)=>{self.pen_size=n as usize;self.redraw()},
        Action::CancelAdjust=>{self.remember_tone();self.tone.tuning=Adjustments::default();self.update_preview()},Action::Compare=>{self.compare=!self.compare;self.touch()},
        Action::Filmstrip=>{if !self.gallery&&!self.editing{self.filmstrip=!self.filmstrip;self.refresh_filmstrip();self.redraw()}},
        _=>{}
    }}
    fn apply_theme(&mut self){self.settings.apply();unsafe{dark_frame(self.hwnd);if !self.search_box.is_null(){InvalidateRect(self.search_box,ptr::null(),1);}}self.touch()}

    // --- Barras (unidades de diseño) ---
    fn viewer_buttons(&self,r:Rect)->Vec<Button>{
        let has=self.image.is_some()&&!self.loading;let file=!self.files.is_empty();let many=self.files.len()>1;let x=r.right-402;let y=7;
        let mut v=vec![
            Button::new(104,y,36,36,"Abrir foto",Action::Open,false,true),Button::new(143,y,36,36,"Abrir carpeta",Action::Folder,false,true),
            Button::new(182,y,36,36,"Galería",Action::Gallery,false,file),Button::new(221,y,36,36,"Tira de fotos",Action::Filmstrip,self.filmstrip,many),
            Button::new(x,y,36,36,"Girar",Action::Rotate,false,has),Button::new(x+40,y,36,36,"Eliminar",Action::DeleteFile,false,file&&!self.loading),Button::new(x+80,y,36,36,"Información",Action::Info,self.info,has),
            Button::new(x+124,y+1,82,34,"Editar",Action::Edit,false,has),Button::new(x+210,y,36,36,"Más opciones",Action::More,false,true),
        ];
        let by=r.bottom-VIEW_BOTTOM+5;let center=self.viewer_nav_center(r);
        for(x,w,name,action,on)in[(center-96,34,"Anterior",Action::Prev,false),(center+22,34,"Siguiente",Action::Next,false),(center+60,34,"Presentación",Action::Slide,self.slideshow)]{v.push(Button::new(x,by,w,36,name,action,on,many));}
        v.extend(self.zoom_buttons(r));v.extend(self.caption_buttons(r));v
    }
    fn zoom_buttons(&self,r:Rect)->Vec<Button>{
        let has=self.image.is_some()&&!self.loading;let by=r.bottom-VIEW_BOTTOM+5;
        let mut percent=Button::new(r.right-304,by,58,36,"Tamaño real",Action::Actual,false,has);percent.text=if has{format!("{} %",((self.scale(self.canvas_rect())*100.0).round()as i32).max(1))}else{"–".into()};
        let mut v=vec![Button::new(r.right-344,by,36,36,"Ajustar a la ventana",Action::Fit,self.fit&&has,has),percent,Button::new(r.right-240,by,34,36,"Alejar",Action::Minus,false,has),Button::new(r.right-88,by,34,36,"Acercar",Action::Plus,false,has)];
        if !self.editing{v.push(Button::new(r.right-50,by,36,36,"Pantalla completa",Action::Full,false,has));}v
    }
    fn caption_buttons(&self,r:Rect)->Vec<Button>{
        let maximized=unsafe{!self.hwnd.is_null()&&IsZoomed(self.hwnd)!=0};
        [(Action::Minimize,"Minimizar",false),(Action::Maximize,if maximized{"Restaurar"}else{"Maximizar"},maximized),(Action::Close,"Cerrar",false)].into_iter().enumerate().map(|(i,(action,label,on))|Button::new(r.right-138+i as i32*46,0,46,36,label,action,on,true)).collect()
    }
    fn gallery_buttons(&self,r:Rect)->Vec<Button>{
        let mut v=vec![Button::new(104,7,36,36,"Abrir foto",Action::Open,false,true),Button::new(143,7,36,36,"Abrir carpeta",Action::Folder,false,true),Button::new(182,7,36,36,"Volver a la foto",Action::Viewer,false,!self.files.is_empty()),
            Button::new(r.right-230,7,36,36,"Ordenar",Action::SortMenu,false,true),Button::new(r.right-190,7,36,36,"Más opciones",Action::More,false,true)];
        v.extend(self.caption_buttons(r));v
    }
    fn buttons(&self,r:Rect)->Vec<Button>{if self.fullscreen{Vec::new()}else if self.gallery{self.gallery_buttons(r)}else if self.editing{self.editor_buttons(r)}else{self.viewer_buttons(r)}}
    fn search_rect(&self,r:Rect)->Rect{Rect::new((r.right-480).max(240),9,r.right-240,41)}
    fn viewer_nav_center(&self,r:Rect)->i32{(r.right/2).min(r.right-448)}
    fn zoom_slider(&self,r:Rect)->Rect{Rect::new(r.right-198,r.bottom-VIEW_BOTTOM+8,r.right-94,r.bottom-8)}
    fn slider_set(&mut self,r:Rect,x:i32){if self.image.is_none()||self.loading{return}let track=self.zoom_slider(r);let f=((x-track.left)as f64/track.width().max(1)as f64).clamp(0.0,1.0);let current=self.scale(self.canvas_rect());if current>0.0{self.zoom_at(zoom_from_fraction(f)/current,None);}}
    unsafe fn paint_zoom(&self,dc:Hdc,r:Rect){slider(dc,self.zoom_slider(r),0.0,zoom_fraction(self.scale(self.canvas_rect())),self.image.is_some()&&!self.loading)}
    unsafe fn paint_viewer(&self,dc:Hdc,r:Rect){
        let bottom=Rect::new(0,r.bottom-VIEW_BOTTOM,r.right,r.bottom);fill(dc,Rect::new(0,0,r.right,VIEW_TOP),surface());fill(dc,bottom,surface());
        self.paint_brand(dc);
        let name=self.current().map(path_name).unwrap_or_default();label(dc,&name,Rect::new(268,0,(r.right-414).max(270),VIEW_TOP),fore(),14,400,1);
        for b in self.viewer_buttons(r){button(dc,&b,self.hover);}
        let center=self.viewer_nav_center(r);if !self.files.is_empty(){label(dc,&format!("{} de {}",self.index+1,self.files.len()),Rect::new(center-60,bottom.top,center+20,bottom.bottom),muted(),13,400,1);}
        let meta=self.image.as_ref().filter(|_|!self.loading).map(|im|{
            let size=self.file_len.map(|n|if n>=1_000_000{format!("{:.1} MB",n as f64/1_000_000.0)}else{format!("{:.0} KB",n as f64/1000.0)}).unwrap_or("–".into());format!("{} × {}   ·   {size}",im.original_width,im.original_height)});
        let hint=self.hover.map(action_hint).filter(|s|!s.is_empty()).or((!self.status.is_empty()).then_some(self.status.as_str())).map(str::to_string).or(meta).unwrap_or_else(||if self.loading{"Cargando…".into()}else{String::new()});
        label(dc,&hint,Rect::new(18,bottom.top,(center-102).max(80),bottom.bottom),muted(),13,400,0);
        self.paint_zoom(dc,r);line(dc,r.right-352,bottom.top+12,r.right-352,bottom.bottom-12,border());
        if self.filmstrip{
            fill(dc,Rect::new(0,bottom.top-FILM_HEIGHT,r.right,bottom.top),surface());
            for(i,tile)in self.film_tiles(r){
                if let Some(Ok(im))=self.thumbs.get(&self.files[i]){draw_cover(dc,im,to_px(tile));}else{fill(dc,tile,control());}
                if i==self.index{outline_px(dc,to_px(tile),accent(),dp(3));}
            }
        }
    }
    unsafe fn paint_brand(&self,dc:Hdc){brand(dc,14,13,24);label(dc,"Rvisor",Rect::new(45,0,102,VIEW_TOP),fore(),15,600,0);}
    unsafe fn paint_gallery_chrome(&self,dc:Hdc,r:Rect){
        fill(dc,Rect::new(0,0,r.right,VIEW_TOP),surface());self.paint_brand(dc);for b in self.gallery_buttons(r){button(dc,&b,self.hover);}
        let s=self.search_rect(r);boxed(dc,s,control(),border(),5);label_font(dc,"\u{E721}",Rect::new(s.left+4,s.top,s.left+32,s.bottom),muted(),13,400,1,ICONS);
        let bottom=Rect::new(0,r.bottom-VIEW_BOTTOM,r.right,r.bottom);fill(dc,bottom,surface());
        let left=self.hover.map(action_hint).filter(|s|!s.is_empty()).map(str::to_string).or((!self.status.is_empty()).then(||self.status.clone())).or(self.folder.as_ref().map(|p|p.display().to_string())).unwrap_or_default();
        label(dc,&left,Rect::new(18,bottom.top,r.right*2/3,bottom.bottom),muted(),13,400,0);
        if let Some(p)=self.current().filter(|_|!self.visible.is_empty()){label(dc,&path_name(p),Rect::new(r.right*2/3,bottom.top,r.right-18,bottom.bottom),muted(),13,400,2);}
    }
    unsafe fn paint_ui(&self,dc:Hdc,r:Rect){if self.fullscreen{return}if self.gallery{self.paint_gallery_chrome(dc,r)}else if self.editing{self.paint_editor_chrome(dc,r)}else{self.paint_viewer(dc,r)}}
    /// `px` es la ventana en píxeles reales.
    unsafe fn paint_chrome(&mut self,dc:Hdc,px:Rect){
        if self.fullscreen{return}
        let(top,bottom)=self.chrome_heights();let(top,bottom)=(dp(top),dp(bottom));let inset=self.frame_inset();
        if inset>0{fill_px(dc,Rect::new(0,top,inset,px.bottom-bottom),canvas());fill_px(dc,Rect::new(px.right-inset,top,px.right,px.bottom-bottom),canvas());}
        if let Some(buf)=self.ui_buffer.ensure(dc,px.width(),px.height()){
            fill_px(buf,px,surface());self.paint_ui(buf,to_ui(px));
            self.ui_buffer.present(dc,Rect::new(0,0,px.right,top.min(px.bottom)));self.ui_buffer.present(dc,Rect::new(0,(px.bottom-bottom).max(top),px.right,px.bottom));
        }else{self.paint_ui(dc,to_ui(px))}
    }
    fn prepare_quality(&mut self,r:Rect)->Option<quality::Key>{
        if self.gallery{return None}
        let area=self.view_area(r);let dest=self.dest(r);
        let im=if self.compare{self.image.as_ref()}else{self.adjust_preview.as_ref().or(self.image.as_ref())}?;
        // The composited display copy is only built on image revision changes.
        if self.display_revision!=self.revision{
            self.display_revision=self.revision;
            self.display_copy=match im.display_pixels_editor(self.editing){std::borrow::Cow::Borrowed(_)=>None,std::borrow::Cow::Owned(p)=>Some(p)};
            self.quality_frame=None;self.quality_ms=0;
        }
        let key=quality::Key::new(self.revision,dest,area,im.width,im.height);
        let Some(key)=key else{self.quality_frame=None;return None};
        if self.quality_frame.as_ref().is_some_and(|f|f.key==key){return Some(key)}
        if self.fast_interaction||self.drag.is_some()||self.crop_gesture.is_some()||self.adjust_drag.is_some()||self.angle_drag{return None}
        let pixels=self.display_copy.as_deref().unwrap_or(&im.pixels);
        self.quality_serial=self.quality_serial.wrapping_add(1);
        // Free the previous frame before allocating a new viewport.
        self.quality_frame=None;
        let start=Instant::now();
        self.quality_frame=quality::render(key,im,pixels,self.quality_serial);
        self.quality_ms=start.elapsed().as_millis();
        self.quality_frame.as_ref().map(|f|f.key)
    }
    unsafe fn paint_canvas(&mut self,dc:Hdc,r:Rect){
        let previous=self.engine;
        let mut rendered=false;let dest=self.dest(r);
        if !self.gallery&&self.gpu&&!self.editing&&!self.info{
            let key=self.prepare_quality(r);
            let native=self.image.as_ref();
            let selected=key.and_then(|key|self.quality_frame.as_ref().filter(|f|f.key==key));
            let source=selected.map(|f|(&f.image,f.serial.wrapping_mul(2)|1,f.key.rect())).or_else(||native.map(|im|(im,self.revision.wrapping_mul(2),dest)));
            if let(Some((im,texture_id,target)),Some(renderer))=(source,self.renderer.as_mut()){
                rendered=renderer.draw(im,texture_id,r.width().max(0)as u32,r.height().max(0)as u32,d2d::RectF{left:target.left as f32,top:target.top as f32,right:target.right as f32,bottom:target.bottom as f32},canvas());
                if rendered{self.engine=if renderer.hardware{"Direct2D GPU"}else{"Direct2D"}}
            }
        }
        if !rendered{
            self.engine="GDI";
            if let Some(buf)=self.canvas_buffer.ensure(dc,r.width(),r.height()){
                self.paint_gdi(buf,r);self.canvas_buffer.present(dc,r);
            }else{self.paint_gdi(dc,r)}
        }
        if self.engine!=previous{InvalidateRect(self.hwnd,ptr::null(),0);}
        if self.image.is_some(){if let Some(report)=self.smoke.take(){
            let mut zoom_report=String::new();if self.smoke_zoom{let start=Instant::now();let mut frames=0;for k in 0..32{let factor=if k%16<8{1.15}else{1.0/1.15};self.zoom_at(factor,None);if let Some(buf)=self.canvas_buffer.ensure(dc,r.width(),r.height()){self.paint_gdi(buf,r);self.canvas_buffer.present(dc,r);frames+=1;}}GdiFlush();zoom_report=format!("zoom_frames={}\nzoom_total_ms={}\n",frames,start.elapsed().as_millis());}
            let mut counters:ProcessMemory=std::mem::zeroed();counters.cb=std::mem::size_of::<ProcessMemory>()as u32;let memory=if K32GetProcessMemoryInfo(GetCurrentProcess(),&mut counters,counters.cb)!=0{format!("working_set_MiB={:.2}\nprivate_MiB={:.2}\n",counters.ws as f64/1048576.0,counters.private as f64/1048576.0)}else{String::new()};
            let im=self.image.as_ref().unwrap();let s=format!("OK\nrenderer={}\noriginal={}x{}\ndecoded={}x{}\nms={}\nquality_render_ms={}\n{}{}",self.engine,im.original_width,im.original_height,im.width,im.height,self.ms,self.quality_ms,zoom_report,memory);
            let _=std::fs::write(report,s);PostMessageW(self.hwnd,WM_CLOSE,0,0);
        }}
    }
    unsafe fn paint_gdi(&mut self,dc:Hdc,r:Rect){
        fill_px(dc,r,canvas());if self.gallery{self.paint_gallery(dc);return}
        let area=self.view_area(r);let dest=self.dest(r);let key=self.prepare_quality(r);let view=to_ui(area);
        if let Some(im)=if self.compare{self.image.as_ref()}else{self.adjust_preview.as_ref().or(self.image.as_ref())}{
            let saved=SaveDC(dc);IntersectClipRect(dc,area.left,area.top,area.right,area.bottom);
            if let Some(frame)=key.and_then(|key|self.quality_frame.as_ref().filter(|f|f.key==key)){
                draw_pixels(dc,&frame.image,&frame.image.pixels,frame.key.rect(),false);
            }else{
                let pixels=self.display_copy.as_deref().unwrap_or(&im.pixels);
                draw_pixels(dc,im,pixels,dest,self.fast_interaction||self.drag.is_some()||self.crop_gesture.is_some()||self.adjust_drag.is_some()||self.angle_drag);
            }
            // El recorte se mide sobre la foto, no sobre la vista previa reducida.
            if let(true,Some(c),Some(full))=(self.crop,self.selection,self.image.as_ref()){draw_crop(dc,crop::to_screen(c,dest,full.width,full.height),dest);}
            if saved!=0{RestoreDC(dc,saved);}
        }else{
            let(cx,cy)=(view.width()/2,view.height()/2);let title=if self.loading{"Abriendo…"}else if self.status.is_empty(){"Abre una foto"}else{"No se pudo abrir la foto"};
            label_font(dc,"\u{E91B}",Rect::new(cx-40,cy-104,cx+40,cy-40),muted(),44,400,1,ICONS);
            label(dc,title,Rect::new(18,cy-34,view.right-18,cy+6),fore(),24,600,1);
            let tip=if self.loading{""}else if self.status.is_empty(){"Arrastra una foto aquí o pulsa Ctrl + O."}else{&self.status};
            label(dc,tip,Rect::new(18,cy+9,view.right-18,cy+40),muted(),15,400,1);
        }
        if self.editing&&!self.crop&&!self.fullscreen{self.paint_editor(dc,to_ui(r));}
        else if self.info&&!self.fullscreen{self.paint_info(dc,to_ui(r));}
    }
    fn side_buttons(&self,r:Rect)->Vec<Button>{
        if self.fullscreen||self.gallery{Vec::new()}else if self.editing{self.editor_side(r)}
        else if self.info{let x=r.right-SIDE+18;[(338,"Copiar foto",Action::CopyImage),(378,"Copiar ruta",Action::CopyPath),(418,"Mostrar en carpeta",Action::Reveal)].into_iter().map(|(y,name,a)|Button::new(x,y,SIDE-36,34,name,a,false,self.image.is_some()&&!self.loading)).collect()}
        else{Vec::new()}
    }
    unsafe fn paint_info(&self,dc:Hdc,r:Rect){
        let x=r.right-SIDE;fill(dc,Rect::new(x,0,r.right,r.bottom),surface());line(dc,x,0,x,r.bottom,border());
        let left=x+18;let right=r.right-18;label(dc,"Información",Rect::new(left,10,right,44),fore(),20,600,0);
        if let Some(im)=self.image.as_ref(){
            let modified=self.times.get(self.index).copied().filter(|t|*t!=0).map(local_date);
            let rows=[("Archivo",self.current().map(path_name).unwrap_or_default()),("Dimensiones",format!("{} × {} px",im.original_width,im.original_height)),("Tamaño",self.file_len.map_or("–".into(),|n|format!("{:.2} MB",n as f64/1_000_000.0))),
                ("Formato",self.current().and_then(Path::extension).unwrap_or_default().to_string_lossy().to_uppercase()),("Fecha de captura",im.capture_date.clone().unwrap_or("No disponible".into())),("Modificado",modified.unwrap_or("–".into()))];
            for(i,(k,v))in rows.iter().enumerate(){let y=50+i as i32*47;label(dc,k,Rect::new(left,y,right,y+18),muted(),12,400,0);label(dc,v,Rect::new(left,y+18,right,y+40),fore(),14,400,0);}
        }
        for b in self.side_buttons(r){button(dc,&b,self.hover);}
    }
}
fn local_date(t:u64)->String{
    let mut local=0u64;let mut s=[0u16;8];if unsafe{FileTimeToLocalFileTime(&t,&mut local)==0||FileTimeToSystemTime(&local,s.as_mut_ptr())==0}{return "–".into()}
    format!("{:02}/{:02}/{} {:02}:{:02}",s[3],s[1],s[0],s[4],s[5])
}
fn zoom_fraction(scale:f64)->f64{((scale.clamp(0.03,8.0)/0.03).ln()/(8.0f64/0.03).ln()).clamp(0.0,1.0)}
fn zoom_from_fraction(f:f64)->f64{0.03*(8.0f64/0.03).powf(f.clamp(0.0,1.0))}
fn action_hint(a:Action)->&'static str{match a{
    Action::Open=>"Abrir foto (Ctrl + O)",Action::Folder=>"Abrir carpeta",Action::Gallery=>"Ver todas las fotos de la carpeta",Action::Viewer=>"Volver a la foto (Entrar)",Action::Rotate=>"Girar a la derecha (R)",Action::RotateLeft=>"Girar a la izquierda",Action::Flip=>"Voltear en horizontal",Action::FlipV=>"Voltear en vertical",
    Action::Info=>"Información (I)",Action::Edit=>"Editar foto (Ctrl + E)",Action::More=>"Más opciones",Action::Filmstrip=>"Tira de fotos (F)",Action::Prev=>"Foto anterior (←)",Action::Next=>"Foto siguiente (→)",Action::Slide=>"Presentación (F5)",Action::Fit=>"Ajustar a la ventana (Ctrl + 0)",Action::Actual=>"Ver al tamaño real (Ctrl + 1)",
    Action::Minus=>"Alejar (−)",Action::Plus=>"Acercar (+)",Action::Full=>"Pantalla completa (F11)",Action::DeleteFile=>"Enviar a la papelera (Supr)",Action::SortMenu=>"Ordenar las fotos",Action::Leave=>"Volver a la foto (Esc)",Action::Undo=>"Deshacer (Ctrl + Z)",Action::Redo=>"Rehacer (Ctrl + Y)",Action::Reset=>"Quitar todos los cambios",Action::SaveMenu=>"Guardar una copia o reemplazar la original",_=>""}}
unsafe fn file_dialog(hwnd:Hwnd,save:bool,initial:&str)->Option<PathBuf>{
    let mut file=vec![0u16;32768];
    if save{let name=wide(initial);let n=name.len().min(file.len()-1);file[..n].copy_from_slice(&name[..n]);}
    let filter:Vec<u16>=if save{"PNG\0*.png\0JPEG\0*.jpg;*.jpeg\0BMP\0*.bmp\0TIFF\0*.tif;*.tiff\0\0"}else{
        "Fotos\0*.jpg;*.jpeg;*.jfif;*.png;*.bmp;*.gif;*.tiff;*.tif;*.ico;*.webp;*.heic;*.heif;*.avif;*.dng;*.nef;*.cr2;*.cr3;*.arw;*.raf;*.rw2;*.orf;*.raw;*.jxr;*.wdp\0Todos los archivos\0*.*\0\0"
    }.encode_utf16().collect();
    let title=wide(if save{"Guardar copia"}else{"Abrir imagen"});let mut info:OpenFileName=std::mem::zeroed();
    info.size=std::mem::size_of::<OpenFileName>()as u32;info.owner=hwnd;info.filter=filter.as_ptr();info.filter_index=1;info.file=file.as_mut_ptr();info.max_file=file.len()as u32;
    if save{info.filter_index=match Path::new(initial).extension().and_then(|e|e.to_str()).map_or("png",decode::writable){"jpg"=>2,"bmp"=>3,"tif"=>4,_=>1};}info.title=title.as_ptr();
    info.flags=0x00080000|0x0800|0x00000008|if save{0x2}else{0x1000};
    let ok=if save{GetSaveFileNameW(&mut info)}else{GetOpenFileNameW(&mut info)};
    if ok==0{return None}
    let end=file.iter().position(|x|*x==0).unwrap_or(file.len());let mut p=PathBuf::from(OsString::from_wide(&file[..end]));
    if save&&p.extension().is_none(){p.set_extension(match info.filter_index{2=>"jpg",3=>"bmp",4=>"tiff",_=>"png"});
        // Windows preguntó por el nombre sin extensión; el definitivo puede existir.
        if p.exists()&&MessageBoxW(hwnd,wide(&format!("«{}» ya existe. ¿Quieres reemplazarla?",path_name(&p))).as_ptr(),wide("Rvisor | Guardar").as_ptr(),0x30|4|0x100)!=6{return None}
    }
    Some(p)
}
unsafe fn folder_dialog(hwnd:Hwnd)->Option<PathBuf>{
    let mut display=[0u16;260];let mut path=[0u16;260];let title=wide("Selecciona una carpeta de imágenes");
    let mut bi=BrowseInfo{owner:hwnd,root:ptr::null_mut(),display_name:display.as_mut_ptr(),title:title.as_ptr(),flags:0x51,callback:ptr::null_mut(),param:0,image:0};
    let pidl=SHBrowseForFolderW(&mut bi);if pidl.is_null(){return None}
    let ok=SHGetPathFromIDListW(pidl,path.as_mut_ptr());CoTaskMemFree(pidl);if ok==0{return None}
    let end=path.iter().position(|x|*x==0).unwrap_or(path.len());Some(PathBuf::from(OsString::from_wide(&path[..end])))
}
// IDYES saves a copy; IDNO continues without saving; cancellation never leaves.
fn leave_after_answer(answer:i32,save:impl FnOnce()->bool)->bool{
    match answer{6=>save(),7=>true,_=>false}
}
unsafe fn save_copy_dialog(hwnd:Hwnd)->Option<PathBuf>{
    let name=with_app(|s|s.current().map(|p|format!("{} (editada).{}",p.file_stem().unwrap_or_default().to_string_lossy(),decode::writable(p.extension().and_then(|e|e.to_str()).unwrap_or(""))))).flatten().unwrap_or_else(||"Foto (editada).png".into());
    let p=file_dialog(hwnd,true,&name)?;
    if with_app(|s|{s.commit_pending();s.save_copy(p.clone())}).unwrap_or(false){return Some(p)}
    let detail=with_app(|s|s.status.clone()).unwrap_or_else(||"No se pudo guardar la foto.".into());MessageBoxW(hwnd,wide(&detail).as_ptr(),wide("Rvisor | Error al guardar").as_ptr(),0x10);None
}
unsafe fn can_leave(hwnd:Hwnd)->bool{
    if !with_app(|a|a.has_changes()).unwrap_or(false){return true}
    let message="¿Quieres guardar los cambios?\n\nSí: guardar una copia.\nNo: salir sin guardar.\nCancelar: seguir editando.";
    let answer=MessageBoxW(hwnd,wide(message).as_ptr(),wide("Rvisor | Guardar cambios").as_ptr(),0x30|3|0x200);
    leave_after_answer(answer,||save_copy_dialog(hwnd).is_some())
}
unsafe fn clipboard_offer(hwnd:Hwnd,items:&[(u32,&[u8])])->bool{
    if OpenClipboard(hwnd)==0{return false}
    if EmptyClipboard()==0{CloseClipboard();return false}
    let mut ok=false;
    for (format,bytes) in items{
        let mem=GlobalAlloc(2,bytes.len());if mem.is_null(){continue}
        let dst=GlobalLock(mem);if dst.is_null(){GlobalFree(mem);continue}
        ptr::copy_nonoverlapping(bytes.as_ptr(),dst.cast::<u8>(),bytes.len());GlobalUnlock(mem);
        if SetClipboardData(*format,mem).is_null(){GlobalFree(mem);}else{ok=true;}
    }CloseClipboard();ok
}
unsafe fn clipboard_bytes(hwnd:Hwnd,format:u32,bytes:&[u8])->bool{clipboard_offer(hwnd,&[(format,bytes)])}
fn clipboard_header(im:&Image)->[u8;124]{
    let mut header=[0u8;124];let fields=[(0,124u32),(4,im.width),(8,(-(im.height as i32))as u32),(16,3),(20,im.pixels.len()as u32),(40,0x00ff0000),(44,0x0000ff00),(48,0x000000ff),(52,0xff000000),(56,0x73524742),(108,4)];
    for (i,v) in fields{header[i..i+4].copy_from_slice(&v.to_le_bytes());}header[12..14].copy_from_slice(&1u16.to_le_bytes());header[14..16].copy_from_slice(&32u16.to_le_bytes());header
}
unsafe fn clipboard_bitmap(hwnd:Hwnd,im:&Image)->bool{
    // CF_DIBV5 keeps alpha; Windows synthesizes CF_DIB/CF_BITMAP on demand.
    // Copy directly into one HGLOBAL instead of constructing redundant buffers.
    let header=clipboard_header(im);
    if OpenClipboard(hwnd)==0{return false}
    let mem=GlobalAlloc(2,header.len()+im.pixels.len());
    if mem.is_null(){CloseClipboard();return false}
    let dst=GlobalLock(mem).cast::<u8>();
    if dst.is_null(){GlobalFree(mem);CloseClipboard();return false}
    ptr::copy_nonoverlapping(header.as_ptr(),dst,header.len());ptr::copy_nonoverlapping(im.pixels.as_ptr(),dst.add(header.len()),im.pixels.len());GlobalUnlock(mem);
    let ok=EmptyClipboard()!=0&&!SetClipboardData(17,mem).is_null();if !ok{GlobalFree(mem);}CloseClipboard();ok
}
/// Lo mismo que se ve, a tamaño real.
unsafe fn copy_image(hwnd:Hwnd,a:&mut App){
    if a.loading{return}let Some(current)=a.image.as_ref()else{return};
    let full=if a.editing{a.flattened()}else if !current.is_full(){a.current().and_then(|p|file_actions::full_image(p,a.turns).ok())}else{None};
    let im=full.as_ref().unwrap_or(current);
    a.status=if clipboard_bitmap(hwnd,im){if im.is_full(){"Foto copiada"}else{"Foto copiada en tamaño reducido"}}else{"No se pudo abrir el portapapeles"}.into();a.redraw();
}
fn contextual_entries(a:&App)->Vec<context_menu::Entry>{
    use context_menu::Entry as M;
    let has=a.image.is_some()&&!a.loading&&a.current().is_some();let file=a.current().is_some();
    if a.editing{return vec![
        M::item(Action::Save,"Guardar una copia…","Ctrl+S",has),M::item(Action::SaveOriginal,"Reemplazar la original…","",has&&a.has_changes()),
        M::separator(),M::item(Action::Undo,"Deshacer","Ctrl+Z",!a.undo.is_empty()),M::item(Action::Redo,"Rehacer","Ctrl+Y",!a.redo.is_empty()),M::item(Action::Reset,"Quitar todos los cambios","",a.has_changes()),
        M::separator(),M::item(Action::ResizeCustom,"Cambiar tamaño…","",has),M::item(Action::CopyImage,"Copiar foto","Ctrl+C",has),M::item(Action::Leave,"Volver a la foto","Esc",true)]}
    if a.gallery{let some=file&&!a.visible.is_empty();return vec![
        M::item(Action::Viewer,"Abrir la foto","Entrar",some),M::item(Action::CopyFile,"Copiar archivo","",some),M::item(Action::CopyPath,"Copiar ruta","Ctrl+Mayús+C",some),M::item(Action::Reveal,"Mostrar en carpeta","",some),M::item(Action::DeleteFile,"Enviar a la papelera…","Supr",some),
        M::separator(),M::item(Action::SortMenu,"Ordenar…","",true),M::item(Action::ThemeMenu,"Tema…","",true),M::item(Action::Update,"Buscar actualizaciones…","",true)]}
    vec![
        M::item(Action::CopyImage,"Copiar foto","Ctrl+C",has),M::item(Action::CopyFile,"Copiar archivo","",has),M::item(Action::Share,"Compartir…","",has),M::item(Action::Print,"Imprimir…","Ctrl+P",has),M::item(Action::DeleteFile,"Enviar a la papelera…","Supr",file&&!a.loading),
        M::separator(),M::item(Action::SaveAs,"Guardar como…","Ctrl+S",has),M::item(Action::OpenWith,"Abrir con…","",file),M::item(Action::CopyPath,"Copiar ruta","Ctrl+Mayús+C",file),M::item(Action::Reveal,"Mostrar en carpeta","",file),
        M::separator(),M::item(Action::ResizeCustom,"Cambiar tamaño…","",has),M::item(Action::Wallpaper,"Usar como fondo de pantalla…","",has),
        M::separator(),M::toggle(Action::Filmstrip,"Tira de fotos","F",a.files.len()>1,a.filmstrip),M::toggle(Action::Slide,"Presentación","F5",has&&a.files.len()>1,a.slideshow),M::item(Action::Full,"Pantalla completa","F11",has),
        M::separator(),M::item(Action::SortMenu,"Ordenar…","",true),M::item(Action::ThemeMenu,"Tema…","",true),M::toggle(Action::Engine,"Aceleración por GPU","",true,a.gpu),M::item(Action::Update,"Buscar actualizaciones…","",true)
    ]
}
fn menu_entries(a:&App,menu:Action)->Vec<context_menu::Entry>{
    use context_menu::Entry as M;
    match menu{
        Action::SortMenu=>[(Order::NameUp,"Nombre (A a Z)"),(Order::NameDown,"Nombre (Z a A)"),(Order::Newest,"Más recientes primero"),(Order::Oldest,"Más antiguas primero")].into_iter().map(|(o,n)|M::toggle(Action::Sort(o),n,"",true,a.settings.order==o)).collect(),
        Action::ThemeMenu=>[(Mode::Auto,"Igual que Windows"),(Mode::Light,"Claro"),(Mode::Dark,"Oscuro")].into_iter().map(|(m,n)|M::toggle(Action::Theme(m),n,"",true,a.settings.mode==m)).collect(),
        Action::RatioMenu=>[Ratio::Free,Ratio::Square,Ratio::FourThree,Ratio::ThreeTwo,Ratio::Wide,Ratio::Portrait].into_iter().map(|r|M::toggle(Action::Ratio(r),ratio_name(r),"",true,a.ratio==r)).collect(),
        Action::SaveMenu=>vec![M::item(Action::Save,"Guardar una copia…","Ctrl+S",true),M::item(Action::SaveOriginal,"Reemplazar la original…","",a.has_changes())],
        _=>contextual_entries(a),
    }
}
unsafe fn show_context(hwnd:Hwnd,mut point:Point){
    if point.x==-1&&point.y==-1{let mut r=Rect::default();GetClientRect(hwnd,&mut r);point=Point{x:r.right/2,y:r.bottom/3};ClientToScreen(hwnd,&mut point);}
    if let Some(items)=with_app(|a|contextual_entries(a)){if let Some(action)=context_menu::show(hwnd,items,point){execute(hwnd,action);}}
}
/// Menú pegado al botón que lo abre; si no hay botón visible, junto al ratón.
unsafe fn button_menu(hwnd:Hwnd,menu:Action){
    let mut c=Rect::default();GetClientRect(hwnd,&mut c);let r=to_ui(c);
    let Some((items,place))=with_app(|a|(menu_entries(a,menu),a.buttons(r).into_iter().find(|b|b.action==menu).map(|b|b.rect)))else{return};
    let mut point=Point::default();
    if let Some(b)=place{point=Point{x:dp(b.left),y:dp(b.bottom+4)};ClientToScreen(hwnd,&mut point);}else{GetCursorPos(&mut point);}
    if let Some(action)=context_menu::show(hwnd,items,point){execute(hwnd,action);}
}
unsafe fn file_failure(hwnd:Hwnd,text:&str){MessageBoxW(hwnd,wide(text).as_ptr(),wide("Rvisor").as_ptr(),0x30);with_app(|a|{a.status=text.into();a.redraw();});}
unsafe fn viewer_export(hwnd:Hwnd,resize:Option<(u32,u32)>){
    let Some((source,turns))=with_app(|a|a.current().map(|p|(p.to_path_buf(),a.turns))).flatten()else{return};
    let ext=source.extension().and_then(|s|s.to_str()).unwrap_or("png");let stem=source.file_stem().unwrap_or_default().to_string_lossy();
    let initial=if resize.is_some(){format!("{stem} (nuevo tamaño).{}",decode::writable(ext))}else{format!("{stem} (copia).{ext}")};
    let Some(target)=file_dialog(hwnd,true,&initial)else{return};
    let result=if resize.is_none()&&turns==0&&file_actions::same_encoding(&source,&target){file_actions::export(&source,&target,None)}
        else{file_actions::full_image(&source,turns).and_then(|mut im|{
            if let Some((w,h))=resize{if !im.resize_to(w,h){return Err("Ese tamaño es demasiado grande.".into())}}
            file_actions::export(&source,&target,Some(&im))
        })};
    match result{Ok(())=>{with_app(|a|{a.rewritten(&target);a.status=format!("Guardado: {}",path_name(&target));a.redraw();});},Err(e)=>file_failure(hwnd,&e)}
}
unsafe fn print_current(hwnd:Hwnd){
    let Some((source,turns,edited))=with_app(|a|a.current().map(|p|(p.to_path_buf(),a.turns,a.editing))).flatten()else{return};
    let image=if edited{with_app(|a|a.flattened()).flatten().ok_or_else(||"No hay una foto abierta.".into())}else{file_actions::full_image(&source,turns)};
    match image.and_then(|im|file_actions::print(hwnd,&path_name(&source),&im)){
        Ok(true)=>{with_app(|a|{a.status="Foto enviada a la impresora".into();a.redraw();});},Ok(false)=>{},Err(e)=>file_failure(hwnd,&e)
    }
}
unsafe fn recycle_current(hwnd:Hwnd){
    let Some((path,gallery))=with_app(|a|if a.editing||a.gallery&&a.visible.is_empty(){None}else{a.current().map(|p|(p.to_path_buf(),a.gallery))}).flatten()else{return};
    let msg=format!("¿Enviar «{}» a la papelera de reciclaje?",path_name(&path));
    if MessageBoxW(hwnd,wide(&msg).as_ptr(),wide("Rvisor | Papelera").as_ptr(),0x30|4|0x100)!=6{return}
    match file_actions::recycle(hwnd,&path){
        Ok(())=>{with_app(|a|{
            let index=a.index;a.stop_slide();a.stop_animation();a.id=a.id.wrapping_add(1);a.shown=None;a.image=None;a.clear_edit();a.thumbs.forget(&path);a.cache.retain(|c|c.0!=path);
            if let Some(parent)=path.parent(){a.scan(parent);}a.index=index.min(a.files.len().saturating_sub(1));
            if gallery{a.show_gallery()}else if a.files.is_empty(){a.loading=false;a.file_len=None;a.status.clear();a.touch();}else{a.show_index(a.index);}
        });},
        Err(e)=>file_failure(hwnd,&e)
    }
}
unsafe fn execute(hwnd:Hwnd,a:Action){
    if matches!(a,Action::Prev|Action::Next)&&!with_app(|s|!s.gallery&&s.files.len()>1).unwrap_or(false){return}
    // El giro pendiente se escribe antes de cualquier acción que lea el archivo.
    if !matches!(a,Action::Rotate|Action::RotateLeft|Action::Fit|Action::Actual|Action::Minus|Action::Plus|Action::Info|Action::Full|Action::Filmstrip|Action::Minimize|Action::Maximize|Action::More){with_app(|s|s.flush_turn());}
    if matches!(a,Action::Gallery|Action::Prev|Action::Next|Action::Leave)&&!can_leave(hwnd){return}
    match a{
        Action::Open=>{if let Some(p)=file_dialog(hwnd,false,""){if can_leave(hwnd){with_app(|s|s.open(p));}}},
        Action::Folder=>{if let Some(p)=folder_dialog(hwnd){if can_leave(hwnd){with_app(|s|s.open_folder(p));}}},
        Action::Save=>{
            if with_app(|s|s.editing).unwrap_or(false){if let Some(p)=save_copy_dialog(hwnd){with_app(|s|if s.folder.as_deref()==p.parent(){s.open(p)});}}
            else if with_app(|s|!s.gallery&&s.image.is_some()).unwrap_or(false){viewer_export(hwnd,None);}
        },
        Action::SaveAs=>viewer_export(hwnd,None),
        Action::SaveOriginal=>{if with_app(|s|s.has_changes()).unwrap_or(false)&&MessageBoxW(hwnd,wide("¿Reemplazar la foto original con la editada?\n\nSe conservan la fecha y los datos de la cámara, y queda un respaldo oculto de la original en la misma carpeta.").as_ptr(),wide("Rvisor | Reemplazar la original").as_ptr(),0x30|4|0x100)==6{
            match with_app(|s|{s.commit_pending();let ok=s.save_original();if ok{let text=std::mem::take(&mut s.status);s.exit_editor();s.status=text;None}else{Some(s.status.clone())}}).flatten(){Some(e)=>file_failure(hwnd,&e),None=>{}}
        }},
        Action::Reset=>{if with_app(|s|s.has_changes()).unwrap_or(false)&&MessageBoxW(hwnd,wide("¿Quitar todos los cambios de esta foto?").as_ptr(),wide("Rvisor").as_ptr(),0x30|4|0x100)==6{with_app(|s|s.reset_edit());}},
        Action::ResizeCustom=>{let editing=with_app(|s|{if s.editing{s.commit_pending();}s.editing}).unwrap_or(false);if let Some((w,h))=with_app(|s|s.image.as_ref().map(|i|(i.original_width,i.original_height))).flatten(){if let Some((nw,nh))=resize_dialog::show(hwnd,w,h){if editing{with_app(|s|s.resize_image(nw,nh));}else{viewer_export(hwnd,Some((nw,nh)));}}}},
        Action::CopyImage=>{with_app(|s|copy_image(hwnd,s));},
        Action::CopyFile=>{with_app(|s|{if let Some(p)=s.current(){let ok=clipboard_bytes(hwnd,15,&file_actions::file_drop_bytes(p));s.status=if ok{"Archivo copiado"}else{"No se pudo abrir el portapapeles"}.into();s.redraw();}});},
        Action::Share=>{if let Some(p)=with_app(|s|s.current().map(Path::to_path_buf)).flatten(){if let Err(e)=file_actions::share(hwnd,&p){file_failure(hwnd,&e);}}},
        Action::Print=>print_current(hwnd),
        Action::DeleteFile=>recycle_current(hwnd),
        Action::Wallpaper=>{if let Some(p)=with_app(|s|s.current().map(Path::to_path_buf)).flatten(){if MessageBoxW(hwnd,wide("¿Usar esta foto como fondo de pantalla?").as_ptr(),wide("Rvisor").as_ptr(),0x20|4|0x100)==6{match file_actions::wallpaper(&p){Ok(())=>set_status("Fondo de pantalla cambiado"),Err(e)=>file_failure(hwnd,&e)}}}},
        Action::More|Action::SortMenu|Action::ThemeMenu|Action::RatioMenu|Action::SaveMenu=>button_menu(hwnd,a),
        Action::OpenWith=>{if let Some(p)=with_app(|s|s.current().map(Path::to_path_buf)).flatten(){let path:Vec<u16>=p.as_os_str().encode_wide().chain(Some(0)).collect();let info=OpenAsInfo{file:path.as_ptr(),class:ptr::null(),flags:0x4|0x20};SHOpenWithDialog(hwnd,&info);}},
        Action::CopyPath=>{with_app(|s|{if let Some(p)=s.current(){let chars:Vec<u16>=p.as_os_str().encode_wide().chain(Some(0)).collect();let bytes=std::slice::from_raw_parts(chars.as_ptr().cast::<u8>(),chars.len()*2);s.status=if clipboard_bytes(hwnd,13,bytes){"Ruta copiada"}else{"No se pudo copiar la ruta"}.into();s.redraw();}});},
        Action::Reveal=>{with_app(|s|{if let Some(p)=s.current(){let args=wide(&format!("/select,\"{}\"",p.display()));ShellExecuteW(hwnd,wide("open").as_ptr(),wide("explorer.exe").as_ptr(),args.as_ptr(),ptr::null(),1);}});},
        Action::Full=>{if !with_app(|s|s.editing||s.gallery).unwrap_or(true){end_slide(hwnd);toggle_fullscreen(hwnd)}},
        Action::Slide=>{
            if with_app(|s|s.slideshow).unwrap_or(false){end_slide(hwnd)}
            else if with_app(|s|!s.gallery&&!s.editing&&s.files.len()>1).unwrap_or(false){let full=with_app(|s|{s.slideshow=true;s.timer(TIMER_SLIDE,4000);s.fullscreen}).unwrap_or(true);if !full{toggle_fullscreen(hwnd);with_app(|s|s.slide_full=true);}}
        },
        Action::Minimize=>{ShowWindow(hwnd,6);},
        Action::Maximize=>{ShowWindow(hwnd,if IsZoomed(hwnd)!=0{9}else{3});},
        Action::Close=>{PostMessageW(hwnd,WM_CLOSE,0,0);},
        Action::Update=>{set_status("Buscando actualizaciones…");update::check_now(hwnd);},
        _=>{with_app(|s|s.simple_action(a));}
    }
}
/// Detiene la presentación y sale de pantalla completa si ella la activó.
unsafe fn end_slide(hwnd:Hwnd){if with_app(|s|{s.stop_slide();std::mem::take(&mut s.slide_full)&&s.fullscreen}).unwrap_or(false){toggle_fullscreen(hwnd)}}
fn set_status(text:&str){with_app(|a|{a.status=text.into();a.redraw();});}
unsafe fn handle_update(hwnd:Hwnd){
    let Some(event)=update::take()else{return};
    // No interrumpir una edición, una presentación ni otro cuadro abierto.
    if IsWindowEnabled(hwnd)==0||with_app(|a|a.editing||a.slideshow||a.fullscreen).unwrap_or(true){update::put(event);SetTimer(hwnd,TIMER_UPDATE,15_000,ptr::null_mut());return}
    let title=wide("Rvisor | Actualizaciones");
    match event{
        update::Event::Available(r)=>{
            let text=format!("Hay una versión nueva de Rvisor: {}.\nTienes la {}.\n\n¿Quieres actualizar ahora?",r.version,update::CURRENT);
            if MessageBoxW(hwnd,wide(&text).as_ptr(),title.as_ptr(),0x40|4)==6{set_status("Descargando la actualización…");update::download(hwnd,r)}else{set_status("Actualización pendiente")}
        },
        update::Event::Ready(setup)=>{
            if !can_leave(hwnd){set_status("Actualización pendiente");return}
            match update::install(hwnd,&setup){Ok(())=>{DestroyWindow(hwnd);},Err(e)=>file_failure(hwnd,&e)}
        },
        update::Event::UpToDate=>{set_status("Rvisor está al día");MessageBoxW(hwnd,wide(&format!("Ya tienes la versión más reciente: {}.",update::CURRENT)).as_ptr(),title.as_ptr(),0x40);},
        update::Event::Failed(e)=>file_failure(hwnd,&e),
    }
}
/// Coloca el buscador dentro de su recuadro, solo visible en la galería.
unsafe fn resize_search(a:&App){
    if a.search_box.is_null(){return}let mut c=Rect::default();GetClientRect(a.hwnd,&mut c);let s=a.search_rect(to_ui(c));
    MoveWindow(a.search_box,dp(s.left+34),dp(s.top+7),dp(s.width()-42),dp(20),1);ShowWindow(a.search_box,if a.gallery&&!a.fullscreen{5}else{0});
}
unsafe fn search_font(search:Hwnd){let old=SendMessageW(search,0x31,0,0)as Handle;let font=make_font("Segoe UI",14,400);if !font.is_null(){SendMessageW(search,0x30,font as usize,1);if !old.is_null(){DeleteObject(old);}}}
unsafe fn dark_frame(hwnd:Hwnd){if hwnd.is_null(){return}let dark=i32::from(is_dark());if DwmSetWindowAttribute(hwnd,20,(&dark as *const i32).cast(),4)<0{DwmSetWindowAttribute(hwnd,19,(&dark as *const i32).cast(),4);}}
unsafe fn resize_children(hwnd:Hwnd){
    with_app(|a|{a.layout_children();resize_search(a);if a.gallery{a.scroll_to(a.scroll)}});InvalidateRect(hwnd,ptr::null(),0);
}
unsafe fn toggle_fullscreen(hwnd:Hwnd){
    let full=with_app(|s|s.fullscreen).unwrap_or(false);
    if !full{
        let mut old=Rect::default();GetWindowRect(hwnd,&mut old);let style=GetWindowLongPtrW(hwnd,-16);
        let Some(mi)=monitor_info(hwnd)else{return};
        with_app(|s|{s.fullscreen=true;s.old_rect=old;s.old_style=style;s.fit=true;s.pan=(0,0);});set_black(true);
        SetWindowLongPtrW(hwnd,-16,style&!(0x00CF0000isize));let r=mi.monitor;
        SetWindowPos(hwnd,ptr::null_mut(),r.left,r.top,r.width(),r.height(),0x20|0x4);
    }else if let Some((r,style))=with_app(|s|{s.fullscreen=false;s.fit=true;s.pan=(0,0);(s.old_rect,s.old_style)}){
        set_black(false);SetWindowLongPtrW(hwnd,-16,style);SetWindowPos(hwnd,ptr::null_mut(),r.left,r.top,r.width(),r.height(),0x20|0x4);
    }
    with_app(|s|s.touch());resize_children(hwnd);
}
unsafe fn monitor_info(hwnd:Hwnd)->Option<MonitorInfo>{let mut mi=MonitorInfo{size:std::mem::size_of::<MonitorInfo>()as u32,monitor:Rect::default(),work:Rect::default(),flags:0};(GetMonitorInfoW(MonitorFromWindow(hwnd,2),&mut mi)!=0).then_some(mi)}
unsafe fn handle_drop(parent:Hwnd,w:Wparam){
    let h=w as Handle;let n=DragQueryFileW(h,0,ptr::null_mut(),0);
    if n>0&&n<32768{let mut b=vec![0u16;n as usize+1];DragQueryFileW(h,0,b.as_mut_ptr(),n+1);let p=PathBuf::from(OsString::from_wide(&b[..n as usize]));
        if can_leave(parent){with_app(|a|if p.is_dir(){a.open_folder(p)}else{a.open(p)});}
    }DragFinish(h);
}
/// Posición del ratón en unidades de diseño.
fn mouse_ui(l:Lparam)->(i32,i32){let(x,y)=mouse(l);(ui(x),ui(y))}
unsafe fn client_ui(hwnd:Hwnd)->Rect{let mut r=Rect::default();GetClientRect(hwnd,&mut r);to_ui(r)}
fn hit(list:Vec<Button>,x:i32,y:i32)->Option<Action>{list.into_iter().find(|b|b.enabled&&b.rect.contains(x,y)).map(|b|b.action)}
unsafe extern "system" fn parent_proc(hwnd:Hwnd,msg:u32,w:Wparam,l:Lparam)->Lresult{
    match msg{
        WM_ERASEBKGND=>return 1,
        // Keep the normal overlapped-window style for native move, resize,
        // minimize, maximize and taskbar behavior; paint a single client caption.
        0x83=>return 0, // WM_NCCALCSIZE
        0x84=>{ // WM_NCHITTEST
            let(x,y)=mouse(l);let mut point=Point{x,y};ScreenToClient(hwnd,&mut point);
            let mut r=Rect::default();GetClientRect(hwnd,&mut r);
            if with_app(|a|a.fullscreen).unwrap_or(false){return 1}
            if IsZoomed(hwnd)==0{
                let e=dp(6);let left=point.x<e;let right=point.x>=r.right-e;let top=point.y<e;let bottom=point.y>=r.bottom-e;
                if top&&left{return 13}if top&&right{return 14}if bottom&&left{return 16}if bottom&&right{return 17}
                if left{return 10}if right{return 11}if top{return 12}if bottom{return 15}
            }
            let(x,y)=(ui(point.x),ui(point.y));
            if y<VIEW_TOP&&with_app(|a|!a.buttons(to_ui(r)).iter().any(|b|b.rect.contains(x,y))).unwrap_or(false){return 2}
            return 1
        },
        0xa0=>{with_app(|a|{if a.hover.take().is_some(){a.redraw()}});},
        WM_GETMINMAXINFO=>{if l!=0{let m=&mut*(l as *mut MinMaxInfo);m.min_track_size=Point{x:dp(MIN_W),y:dp(MIN_H)};if let Some(mi)=monitor_info(hwnd){
            m.min_track_size=Point{x:m.min_track_size.x.min(mi.work.width()),y:m.min_track_size.y.min(mi.work.height())};
            m.max_position=Point{x:mi.work.left-mi.monitor.left,y:mi.work.top-mi.monitor.top};m.max_size=Point{x:mi.work.width(),y:mi.work.height()};}}return 0},
        WM_SIZE=>{resize_children(hwnd);return 0},
        0x2e0=>{ // WM_DPICHANGED
            set_dpi((w&0xffff)as u32);if let Some(s)=with_app(|a|a.search_box){search_font(s);}
            if l!=0{let r=*(l as *const Rect);SetWindowPos(hwnd,ptr::null_mut(),r.left,r.top,r.width(),r.height(),0x14);}resize_children(hwnd);with_app(|a|a.touch());return 0},
        0x1a=>{with_app(|a|{if a.settings.apply(){a.apply_theme()}});}, // WM_SETTINGCHANGE
        0x133=>{ // WM_CTLCOLOREDIT
            thread_local!{static BRUSH:RefCell<(u32,Handle)>=const{RefCell::new((u32::MAX,ptr::null_mut()))};}
            let dc=w as Hdc;SetTextColor(dc,fore());SetBkColor(dc,control());
            return BRUSH.with(|b|{let mut b=b.borrow_mut();if b.0!=control(){if !b.1.is_null(){DeleteObject(b.1);}*b=(control(),CreateSolidBrush(control()));}b.1 as isize})},
        WM_CLOSE=>{if let Some(e)=with_app(|a|{a.flush_turn();a.turn_error.take()}).flatten(){file_failure(hwnd,&e);}if can_leave(hwnd){DestroyWindow(hwnd);}return 0},
        0x7b=>{let(x,y)=mouse(l);show_context(hwnd,Point{x,y});return 0}, // WM_CONTEXTMENU
        0x2c=>{if context_menu::measure(l){return 1}}, // WM_MEASUREITEM
        0x2b=>{if context_menu::draw(l){return 1}}, // WM_DRAWITEM
        0x11=>{return if with_app(|a|{a.flush_turn();a.has_changes()}).unwrap_or(false){0}else{1}}, // WM_QUERYENDSESSION
        WM_UPDATE=>{handle_update(hwnd);return 0},
        WM_DESTROY=>{PostQuitMessage(0);return 0},
        WM_LOADED=>{with_app(|a|a.receive());return 0},
        WM_THUMBNAIL=>{with_app(|a|a.receive_thumbs());return 0},
        WM_TIMER=>{match w{
            TIMER_SLIDE=>{with_app(|a|if a.slideshow{a.navigate(true)});}
            TIMER_SETTLE=>{KillTimer(hwnd,w);with_app(|a|{a.fast_interaction=false;a.redraw_canvas();});}
            TIMER_FRAME=>{with_app(|a|a.next_frame());}
            TIMER_TURN=>{KillTimer(hwnd,w);with_app(|a|{a.flush_turn();a.turn_error=None;});}
            TIMER_UPDATE=>{KillTimer(hwnd,w);handle_update(hwnd);}_=>{}}return 0},
        WM_COMMAND=>{
            if (w>>16)&0xffff==0x300&&l!=0{
                let control=l as Hwnd;
                if with_app(|a|a.search_box==control&&a.gallery).unwrap_or(false){
                    let n=GetWindowTextLengthW(control).max(0)as usize;let mut buf=vec![0u16;n+1];GetWindowTextW(control,buf.as_mut_ptr(),buf.len()as i32);
                    with_app(|a|{a.query=String::from_utf16_lossy(&buf[..n]);a.update_visible();if !a.visible.contains(&a.index){if let Some(i)=a.visible.first(){a.index=*i}}a.scroll_to(0)});
                }
            }return 0
        },
        WM_PAINT=>{let mut p:Paint=std::mem::zeroed();let dc=BeginPaint(hwnd,&mut p);let mut r=Rect::default();GetClientRect(hwnd,&mut r);
            if !dc.is_null(){with_app(|a|a.paint_chrome(dc,r));}EndPaint(hwnd,&p);return 0},
        WM_DROPFILES=>{handle_drop(hwnd,w);return 0},
        WM_LBUTTONDOWN=>{let(x,y)=mouse_ui(l);let r=client_ui(hwnd);SetFocus(hwnd);
            if with_app(|s|{
                if !s.gallery&&!s.fullscreen&&s.image.is_some()&&!s.loading&&s.zoom_slider(r).contains(x,y){s.zoom_slider_drag=true;s.slider_set(r,x);true}
                else if s.editing&&s.crop&&s.angle_track(r).contains(x,y){s.remember_tone();s.angle_drag=true;s.set_angle(r,x);true}else{false}}).unwrap_or(false){SetCapture(hwnd);return 0}
            let film=with_app(|s|s.film_tiles(r).into_iter().find(|(_,t)|t.contains(x,y)).map(|(i,_)|i)).flatten();if let Some(i)=film{with_app(|s|s.open_index(i));return 0}
            if let Some(a)=with_app(|s|hit(s.buttons(r),x,y)).flatten(){execute(hwnd,a)}return 0},
        WM_MOUSEMOVE=>{let(x,y)=mouse_ui(l);let r=client_ui(hwnd);with_app(|s|{if s.zoom_slider_drag{s.slider_set(r,x);return}if s.angle_drag{s.set_angle(r,x);return}let next=hit(s.buttons(r),x,y);if next!=s.hover{s.hover=next;s.redraw()}});return 0},
        WM_LBUTTONUP|WM_CAPTURECHANGED=>{let dragging=with_app(|s|{let d=s.zoom_slider_drag||s.angle_drag;s.zoom_slider_drag=false;s.angle_drag=false;if d{s.redraw()}d}).unwrap_or(false);if dragging&&msg==WM_LBUTTONUP{ReleaseCapture();}return 0},
        WM_MOUSEWHEEL=>{wheel(w,l);return 0},
        WM_KEYDOWN=>{
            let ctrl=GetKeyState(0x11)<0;let shift=GetKeyState(0x10)<0;
            if !ctrl&&with_app(|a|{
                if a.gallery{return a.gallery_key(w)}
                if !a.editing||!a.crop||!matches!(w,0x25..=0x28){return false}let n=if shift{10}else{1};let delta=match w{0x25=>(-n,0),0x26=>(0,-n),0x27=>(n,0),_=>(0,n)};
                if let(Some(c),Some(im))=(a.selection,a.image.as_ref()){a.selection=Some(c.shift(delta,im.width,im.height));a.redraw();}true
            }).unwrap_or(false){return 0}
            if (w==0x79&&shift)||w==0x5d{show_context(hwnd,Point{x:-1,y:-1});return 0}
            let act=if ctrl{match w{0x4f=>Some(Action::Open),0x53=>Some(Action::Save),0x5a=>Some(Action::Undo),0x59=>Some(Action::Redo),0x43=>Some(if shift{Action::CopyPath}else{Action::CopyImage}),0x50=>Some(Action::Print),0x45=>Some(Action::Edit),0x30|0x60=>Some(Action::Fit),0x31|0x61=>Some(Action::Actual),0x6b|0xbb=>Some(Action::Plus),0x6d|0xbd=>Some(Action::Minus),_=>None}}
                else{match w{0x25=>Some(Action::Prev),0x27=>Some(Action::Next),0x20=>Some(if with_app(|a|a.slideshow).unwrap_or(false){Action::Slide}else{Action::Next}),0x46=>Some(Action::Filmstrip),0x24=>Some(Action::Fit),0x31=>Some(Action::Actual),0x6d|0xbd=>Some(Action::Minus),0x6b|0xbb=>Some(Action::Plus),0x52=>Some(Action::Rotate),0x7a=>Some(Action::Full),0x74=>Some(Action::Slide),0x2e=>Some(Action::DeleteFile),0x0d=>Some(Action::Apply),0x49=>Some(Action::Info),_=>None}};
            if w==0x1b{
                let(slide,full,edit)=with_app(|a|(a.slideshow,a.fullscreen,a.editing)).unwrap_or_default();
                if slide{end_slide(hwnd)}else if full{toggle_fullscreen(hwnd)}else if edit{execute(hwnd,Action::Leave)}
                return 0}
            if let Some(a)=act{execute(hwnd,a);return 0}
        },
        _=>{}
    }DefWindowProcW(hwnd,msg,w,l)
}
unsafe fn wheel(w:Wparam,l:Lparam){let d=((w>>16)as u16 as i16)as f64;let(x,y)=mouse(l);with_app(|a|{let mut p=Point{x,y};ScreenToClient(a.canvas,&mut p);if a.gallery{a.scroll_to(a.scroll-(d*1.1).round()as i32)}else if a.view_area(a.canvas_rect()).contains(p.x,p.y){a.zoom_at(1.2f64.powf(d/120.0),Some((p.x,p.y)))}});}
unsafe extern "system" fn canvas_proc(hwnd:Hwnd,msg:u32,w:Wparam,l:Lparam)->Lresult{
    let parent=GetParent(hwnd);
    match msg{
        WM_ERASEBKGND=>return 1,
        WM_SIZE=>{InvalidateRect(hwnd,ptr::null(),0);return 0},
        WM_PAINT=>{let mut p:Paint=std::mem::zeroed();let dc=BeginPaint(hwnd,&mut p);let mut r=Rect::default();GetClientRect(hwnd,&mut r);
            if !dc.is_null()&&r.width()>0&&r.height()>0{
                // The Direct2D renderer paints its HWND directly. GDI is used for the
                // gallery, annotations/selection and when Direct2D is unavailable.
                if with_app(|a|a.paint_canvas(dc,r)).is_none(){fill_px(dc,r,canvas())}
            }EndPaint(hwnd,&p);return 0},
        WM_DROPFILES=>{handle_drop(parent,w);return 0},
        0x7b=>{ // WM_CONTEXTMENU
            let(x,y)=mouse(l);let mut p=Point{x,y};ScreenToClient(hwnd,&mut p);
            with_app(|a|if a.gallery{if let Some((i,_))=a.tiles().into_iter().find(|(_,r)|r.contains(ui(p.x),ui(p.y))){a.index=i;a.redraw()}});
            show_context(parent,Point{x,y});return 0},
        WM_MOUSEWHEEL=>{wheel(w,l);return 0},
        WM_LBUTTONDOWN|WM_LBUTTONDBLCLK=>{
            SetFocus(parent);let(x,y)=mouse(l);let(ux,uy)=(ui(x),ui(y));let double=msg==WM_LBUTTONDBLCLK;
            enum Press{Capture,Run(Action),Done}
            let press=with_app(|a|{
                let r=a.canvas_ui();
                if a.gallery{
                    if let Some((track,thumb))=a.scroll_bar(){if track.contains(ux,uy){let grip=if thumb.contains(ux,uy){uy-thumb.top}else{thumb.height()/2};a.scroll_grip=Some(grip);a.scroll_drag(uy,grip);return Press::Capture}}
                    if let Some((i,_))=a.tiles().into_iter().find(|(_,r)|r.contains(ux,uy)){a.open_index(i)}return Press::Done
                }
                if a.editing&&!a.crop&&!a.pen&&!a.filters{if let Some(i)=(0..5).find(|i|a.adjust_track(r,*i).contains(ux,uy)){
                    a.remember_tone();if double{a.tone.tuning.0[i]=0;a.update_preview();return Press::Done} // doble clic: a cero
                    a.adjust_drag=Some(i);a.update_adjust_slider(r,i,ux);return Press::Capture}}
                if let Some(b)=hit(a.side_buttons(r),ux,uy){return Press::Run(b)}
                if a.image.is_none()||a.loading||!a.view_area(a.canvas_rect()).contains(x,y){return Press::Done}
                if a.crop{return if a.crop_press(x,y){Press::Capture}else{Press::Done}}
                if a.pen{return if let Some(p)=a.map_pixel(x,y).filter(|_|a.snapshot()){a.pen_last=Some(p);a.stroke(p,p);Press::Capture}else{Press::Done}}
                if double&&!a.editing{a.toggle_zoom(x,y);return Press::Done}
                a.drag=Some((x,y));Press::Capture
            }).unwrap_or(Press::Done);
            match press{Press::Capture=>{SetCapture(hwnd);}Press::Run(a)=>execute(parent,a),Press::Done=>{}}return 0
        },
        WM_MOUSEMOVE=>{let(x,y)=mouse(l);let(ux,uy)=(ui(x),ui(y));with_app(|a|{
            if a.gallery{
                if let Some(g)=a.scroll_grip{a.scroll_drag(uy,g);return}
                let next=a.tiles().into_iter().find(|(_,r)|r.contains(ux,uy)).map(|(i,_)|i);if next!=a.hover_tile||a.hover.is_some(){a.hover_tile=next;a.hover=None;a.redraw();}return
            }
            if let Some(i)=a.adjust_drag{a.update_adjust_slider(a.canvas_ui(),i,ux);return}
            let next=hit(a.side_buttons(a.canvas_ui()),ux,uy);if next!=a.hover{a.hover=next;a.redraw();}
            if a.crop{a.crop_move(x,y);}
            else if a.pen{if let(Some(from),Some(to))=(a.pen_last,a.map_pixel(x,y)){if from!=to{a.stroke(from,to);a.pen_last=Some(to);}}}
            else if let Some((px,py))=a.drag{if (px,py)!=(x,y){a.pan.0=a.pan.0.saturating_add(x-px);a.pan.1=a.pan.1.saturating_add(y-py);a.drag=Some((x,y));a.clamp_pan();a.interaction();a.redraw_canvas()}}
        });return 0},
        WM_LBUTTONUP|WM_CAPTURECHANGED=>{with_app(|a|{if msg==WM_LBUTTONUP&&a.crop{let(x,y)=mouse(l);a.crop_move(x,y);}a.drag=None;a.pen_last=None;a.crop_gesture=None;a.adjust_drag=None;a.scroll_grip=None;a.redraw();});if msg==WM_LBUTTONUP{ReleaseCapture();}return 0},
        _=>{}
    }DefWindowProcW(hwnd,msg,w,l)
}
/// Dibuja una pantalla en un PNG para revisar el diseño sin abrir la ventana.
/// `modes`: palabras separadas por guiones; `size`: por ejemplo 1500x900@120.
unsafe fn design_test(input:&Path,out:&Path,modes:&str,size:&str){
    let has=|m:&str|modes.split('-').any(|x|x==m);
    let(area,dpi)=size.split_once('@').unwrap_or((size,"96"));let(w,h)=area.split_once('x').unwrap_or(("1200","780"));let px=Rect::new(0,0,w.parse().unwrap_or(1200),h.parse().unwrap_or(780));
    set_dpi(dpi.parse().unwrap_or(96));
    let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);a.gpu=false;a.settings.mode=if has("light"){Mode::Light}else{Mode::Dark};a.settings.apply();
    if has("dates"){a.settings.order=Order::Newest;}a.fullscreen=has("full");set_black(a.fullscreen);
    a.preview_rect=Some(Rect::new(0,0,px.right,px.bottom-dp(VIEW_TOP+VIEW_BOTTOM)));
    let wait=|a:&mut App|{let start=Instant::now();while start.elapsed().as_secs()<8&&(a.loading||a.upgrading){std::thread::sleep(std::time::Duration::from_millis(5));a.receive();}};
    if has("gallery"){a.open_folder(input.to_path_buf());let start=Instant::now();while start.elapsed().as_secs()<8&&a.tiles().iter().any(|(i,_)|a.thumbs.get(&a.files[*i]).is_none()){std::thread::sleep(std::time::Duration::from_millis(10));a.receive_thumbs();}}
    else{
        a.filmstrip=has("film");a.open(input.to_path_buf());wait(&mut a);
        if ["edit","crop","filters","pen"].iter().any(|m|has(m)){a.enter_editor();wait(&mut a);a.editor_tab(if has("edit"){Tool::Adjust}else if has("filters"){Tool::Filters}else if has("pen"){Tool::Pen}else{Tool::Crop});}
        if has("selection"){a.set_ratio(Ratio::Wide);if let Some(im)=a.image.as_ref(){a.selection=Some(Crop{x:im.width/5,y:im.height/5,w:im.width*3/5,h:im.height*3/5}.fit_ratio(Ratio::Wide));}}
        if has("angle"){a.tone.angle=12;a.update_preview();}if has("tone"){a.tone.tuning=Adjustments([12,20,30,0,0]);a.tone.filter=Adjustments::preset(2);a.update_preview();}
        if has("stroke"){if let Some((w,h))=a.image.as_ref().map(|i|(i.width,i.height)){a.stroke((w/4,h/4),(w/2,h/2));a.stroke((w/2,h/2),(w*3/4,h/4));}}
        a.info=has("info");if has("native"){a.actual();wait(&mut a);}
        if has("film"){let start=Instant::now();while start.elapsed().as_secs()<5&&a.film_range().any(|i|a.thumbs.get(&a.files[i]).is_none()){std::thread::sleep(std::time::Duration::from_millis(10));a.receive_thumbs();}}
    }
    let(top,bottom)=a.chrome_heights();let(top,bottom)=(dp(top),dp(bottom));let cr=Rect::new(0,0,px.right,px.bottom-top-bottom);a.preview_rect=Some(cr);
    let screen=GetDC(ptr::null_mut());let mut shot=Surface::new();
    if let Some(dc)=shot.ensure(screen,px.width(),px.height()){
        fill_px(dc,px,surface());a.paint_ui(dc,to_ui(px));let saved=SaveDC(dc);SetViewportOrgEx(dc,0,top,ptr::null_mut());IntersectClipRect(dc,0,0,cr.right,cr.bottom);a.paint_gdi(dc,cr);RestoreDC(dc,saved);
        if has("context"){context_menu::paint_for_qa(dc,&contextual_entries(&a),500,60);}let _=shot.save_png(out);
    }ReleaseDC(ptr::null_mut(),screen);
}
fn main(){
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|s|s=="--smoke-resize")&&args.len()==2{let result=unsafe{resize_dialog::smoke()};let _=std::fs::write(Path::new(&args[1]),format!("resize={result:?}\n"));return}
    if args.first().is_some_and(|s|s=="--design-test")&&args.len()>=4{unsafe{design_test(Path::new(&args[1]),Path::new(&args[2]),&args[3].to_string_lossy(),&args.get(4).map_or("1200x780@96".into(),|s|s.to_string_lossy()));}return}
    if args.first().is_some_and(|s|s=="--probe")&&args.len()==3{
        let t=Instant::now();let result=decode::decode(Path::new(&args[1]),false);
        let report=match result{Ok(i)=>format!("OK\noriginal={}x{}\ndecoded={}x{}\npixel_bytes={}\nms={}\n",i.original_width,i.original_height,i.width,i.height,i.pixels.len(),t.elapsed().as_millis()),Err(e)=>format!("ERROR {e}\n")};
        let _=std::fs::write(Path::new(&args[2]),report);return
    }
    // Prueba sin ventana: busca, descarga y verifica, pero no instala.
    if args.first().is_some_and(|s|s=="--update-probe")&&args.len()==2{
        let report=match update::latest(){Ok(None)=>format!("al dia {}\n",update::CURRENT),Err(e)=>format!("ERROR {e}\n"),Ok(Some(r))=>match update::fetch_setup(&r){Ok(p)=>format!("nueva {}\ndescargada {}\n",r.version,p.display()),Err(e)=>format!("ERROR {e}\n")}};
        let _=std::fs::write(Path::new(&args[1]),report);return
    }
    let explicit_mode=args.first().is_some_and(|s|s=="--cpu"||s=="--gpu");
    let gpu=args.first().is_some_and(|s|s=="--gpu"||s=="--smoke");
    let smoke_zoom=args.first().is_some_and(|s|s=="--smoke-zoom");
    let (initial,smoke)=if args.first().is_some_and(|s|s=="--smoke"||s=="--smoke-cpu"||s=="--smoke-zoom")&&args.len()==3{(Some(PathBuf::from(&args[1])),Some(PathBuf::from(&args[2])))}else{(args.get(usize::from(explicit_mode)).map(PathBuf::from),None)};
    unsafe{
        let com=CoInitializeEx(ptr::null_mut(),2);
        if SetProcessDpiAwarenessContext(-4isize as Handle)==0{SetProcessDPIAware();} // por monitor, v2
        let settings=Settings::load();settings.apply();
        let instance=GetModuleHandleW(ptr::null());let class=wide("RvisorWindow");let cc=wide("RvisorCanvas");let title=wide("Rvisor");
        let icon=LoadIconW(instance,1usize as *const u16);
        for (name,proc,style) in [(&class,parent_proc as unsafe extern "system" fn(Hwnd,u32,Wparam,Lparam)->Lresult,3),(&cc,canvas_proc,3|8)]{ // CS_DBLCLKS
            let wc=WndClass{style,wnd_proc:Some(proc),cls_extra:0,wnd_extra:0,instance,icon,cursor:LoadCursorW(ptr::null_mut(),32512usize as *const u16),brush:ptr::null_mut(),menu:ptr::null(),name:name.as_ptr()};
            if RegisterClassW(&wc)==0{return}
        }
        let default=0x8000_0000u32 as i32;
        let hwnd=CreateWindowExW(0,class.as_ptr(),title.as_ptr(),0x02CF0000,default,default,1240,820,ptr::null_mut(),ptr::null_mut(),instance,ptr::null_mut());
        if hwnd.is_null(){return}
        set_dpi(GetDpiForWindow(hwnd));
        if !icon.is_null(){SendMessageW(hwnd,0x80,0,icon as isize);SendMessageW(hwnd,0x80,1,icon as isize);}
        dark_frame(hwnd);
        let corner=2i32;DwmSetWindowAttribute(hwnd,33,(&corner as *const i32).cast(),4);
        let(mut x,mut y,mut w,mut h)=(100,100,dp(1180),dp(760));
        if let Some(mi)=monitor_info(hwnd){let work=mi.work;w=w.min(work.width()*9/10);h=h.min(work.height()*9/10);x=work.left+(work.width()-w)/2;y=work.top+(work.height()-h)/2;}
        SetWindowPos(hwnd,ptr::null_mut(),x,y,w,h,0x20|0x4);
        let canvas=CreateWindowExW(0,cc.as_ptr(),wide("").as_ptr(),0x50000000,0,dp(VIEW_TOP),1000,650,hwnd,ptr::null_mut(),instance,ptr::null_mut());if canvas.is_null(){DestroyWindow(hwnd);return}
        let search=CreateWindowExW(0,wide("EDIT").as_ptr(),wide("").as_ptr(),0x40010080,0,0,230,28,hwnd,10usize as Handle,instance,ptr::null_mut());
        if !search.is_null(){let cue=wide("Buscar por nombre");SendMessageW(search,0x1501,1,cue.as_ptr()as isize);search_font(search);}
        if smoke.is_none(){update::check_daily(hwnd);}
        APP.with(|a|{let mut app=App::new(hwnd,canvas,search,smoke);app.settings=settings;app.gpu=gpu;app.smoke_zoom=smoke_zoom;*a.borrow_mut()=Some(app);});
        DragAcceptFiles(hwnd,1);DragAcceptFiles(canvas,1);resize_children(hwnd);ShowWindow(hwnd,5);UpdateWindow(hwnd);
        if let Some(p)=initial{with_app(|a|if p.is_dir(){a.open_folder(p)}else{a.open(p)});}
        let mut msg:Msg=std::mem::zeroed();while GetMessageW(&mut msg,ptr::null_mut(),0,0)>0{
            // Desde el buscador, Entrar, Esc y las flechas verticales pasan a la galería.
            if msg.message==WM_KEYDOWN&&msg.hwnd==search&&matches!(msg.wparam,0x0d|0x1b|0x26|0x28){SetFocus(hwnd);if msg.wparam!=0x1b{msg.hwnd=hwnd;DispatchMessageW(&msg);}continue}
            TranslateMessage(&msg);DispatchMessageW(&msg);
        }
        APP.with(|a|a.borrow_mut().take());file_actions::rv_share_release();if com>=0{CoUninitialize();}
    }
}

#[cfg(test)] mod interaction_tests{
    use super::*;
    fn app()->App{App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None)}
    fn image()->Image{let(w,h)=(400,300);let mut pixels=Vec::with_capacity(w*h*4);for y in 0..h{for x in 0..w{pixels.extend_from_slice(&[(x%251)as u8,(y%251)as u8,80,255]);}}Image{original_width:w as u32,original_height:h as u32,width:w as u32,height:h as u32,pixels,capture_date:None}}
    fn editor()->App{let mut a=app();a.preview_rect=Some(Rect::new(0,0,1200,640));a.image=Some(image());a.start_editing();a}
    fn dir(name:&str)->PathBuf{let d=std::env::temp_dir().join(format!("rvisor-{name}-{}-{}",std::process::id(),std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));std::fs::create_dir(&d).unwrap();d}
    fn wait(a:&mut App){let start=Instant::now();while(a.loading||a.upgrading)&&start.elapsed().as_secs()<10{std::thread::sleep(std::time::Duration::from_millis(5));a.receive();}assert!(!a.loading&&!a.upgrading);}
    fn px(a:&App)->&Vec<u8>{&a.image.as_ref().unwrap().pixels}
    fn no_overlap(b:&[Button],w:i32,h:i32){for(i,p)in b.iter().enumerate(){assert!(p.rect.left>=0&&p.rect.right<=w&&p.rect.top>=0&&p.rect.bottom<=h,"{:?} fuera",p.action);for q in b.iter().skip(i+1){assert!(p.rect.right<=q.rect.left||q.rect.right<=p.rect.left||p.rect.bottom<=q.rect.top||q.rect.bottom<=p.rect.top,"{:?} pisa {:?}",p.action,q.action);}}}

    #[test]fn settled_zoom_cache_matches_geometry_and_revision(){
        let mut a=app();a.image=Some(image());a.preview_rect=Some(Rect::new(0,0,320,220));
        let r=a.canvas_rect();let key=a.prepare_quality(r).unwrap();
        let serial=a.quality_frame.as_ref().unwrap().serial;
        assert_eq!(a.prepare_quality(r),Some(key));assert_eq!(a.quality_frame.as_ref().unwrap().serial,serial);
        a.fast_interaction=true;a.zoom_at(1.25,None);assert!(a.prepare_quality(r).is_none());
        a.fast_interaction=false;let updated=a.prepare_quality(r).unwrap();assert_ne!(updated,key);
        assert_ne!(a.quality_frame.as_ref().unwrap().serial,serial);
        a.actual();assert!(a.prepare_quality(r).is_none());assert!(a.quality_frame.is_none());
        a.fit=true;a.touch();assert_ne!(a.prepare_quality(r),Some(key));
    }
    #[test]fn color_edits_stay_live_and_every_step_is_undoable(){
        let mut a=editor();let original=px(&a).clone();a.editor_tab(Tool::Filters);a.set_filter(2);
        assert_eq!(px(&a),&original);assert!(a.has_changes());assert_ne!(a.adjust_preview.as_ref().unwrap().pixels,original);
        a.editor_tab(Tool::Adjust);a.remember_tone();a.tone.tuning.0[0]=40;a.update_preview();
        // Volver a los filtros no pierde el ajuste.
        a.editor_tab(Tool::Filters);assert_eq!(a.tone.tuning.0[0],40);assert_eq!(a.tone.filter,Adjustments::preset(2));
        let seen=a.adjust_preview.as_ref().unwrap().pixels.clone();assert_eq!(a.flattened().unwrap().pixels,seen);
        a.commit_pending();assert_eq!(px(&a),&seen);assert!(a.dirty&&a.tone.neutral());
        a.undo_edit();assert_eq!(px(&a),&original);assert_eq!(a.tone.tuning.0[0],40);a.undo_edit();assert_eq!(a.tone.tuning.0[0],0);a.undo_edit();assert!(!a.has_changes());
        for _ in 0..3{a.redo_edit()}assert_eq!(px(&a),&seen);
    }
    #[test]fn turning_keeps_the_crop_over_the_same_pixels(){
        for action in[Action::Rotate,Action::RotateLeft,Action::Flip,Action::FlipV]{
            let mut a=editor();a.selection=Some(Crop{x:50,y:40,w:200,h:150});let mut expected=a.flattened().unwrap();
            match action{Action::Rotate=>expected.rotate_clockwise(),Action::RotateLeft=>for _ in 0..3{expected.rotate_clockwise()},Action::Flip=>expected.flip_horizontal(),_=>expected.flip_vertical()}
            a.turn_edit(action);let got=a.flattened().unwrap();assert_eq!((got.width,got.height),(expected.width,expected.height));assert_eq!(got.pixels,expected.pixels,"{action:?}");
            a.undo_edit();assert_eq!(a.selection,Some(Crop{x:50,y:40,w:200,h:150}));
        }
    }
    #[test]fn straighten_is_live_and_never_leaves_empty_corners(){
        let mut a=editor();a.remember_tone();a.tone.angle=15;a.update_preview();assert!(a.adjust_preview.is_some());assert!(a.has_changes());
        let out=a.flattened().unwrap();assert_eq!((out.width,out.height),(400,300));assert!(out.pixels.chunks_exact(4).all(|p|p[3]==255));
        a.editor_tab(Tool::Adjust);assert_eq!(a.tone.angle,0);assert_eq!(px(&a),&out.pixels);
    }
    #[test]fn crop_full_width_and_context_actions(){
        let mut a=app();
        assert!(!contextual_entries(&a).iter().find(|e|e.action==Some(Action::CopyImage)).unwrap().enabled);
        a.image=Some(image());a.files=vec![PathBuf::from("a.png"),PathBuf::from("b.png")];
        for action in [Action::CopyImage,Action::CopyFile,Action::CopyPath,Action::Share,Action::SaveAs,Action::ResizeCustom,Action::Print,Action::DeleteFile,Action::Filmstrip]{
            assert!(contextual_entries(&a).iter().any(|e|e.action==Some(action)&&e.enabled),"missing context action");
        }
        a.start_editing();let r=Rect::new(0,0,1200,630);assert_eq!(a.view_area(r).width(),r.width());
        let selection=Crop{x:50,y:40,w:200,h:150};a.selection=Some(selection);a.editor_tab(Tool::Crop);assert_eq!(a.selection,Some(selection));assert!(!a.dirty);
    }
    #[test]fn controls_never_overlap_in_any_mode(){
        for w in[MIN_W,900,1010,1200,1920]{for h in[MIN_H,780]{let r=Rect::new(0,0,w,h);
            let mut a=app();a.image=Some(image());a.files=vec!["a.png".into(),"b.png".into()];
            for film in[false,true]{a.filmstrip=film;let b=a.buttons(r);no_overlap(&b,w,h);assert!(b.iter().all(|b|!b.rect.contains(a.zoom_slider(r).left+10,a.zoom_slider(r).top+5)));}
            a.info=true;let side=Rect::new(0,0,w,h-VIEW_TOP-VIEW_BOTTOM);no_overlap(&a.side_buttons(side),w,side.bottom);a.info=false;
            a.gallery=true;let b=a.buttons(r);no_overlap(&b,w,h);let s=a.search_rect(r);assert!(b.iter().all(|b|b.rect.right<=s.left||b.rect.left>=s.right)&&s.width()>60);a.gallery=false;
            a.start_editing();for tool in[Tool::Crop,Tool::Adjust,Tool::Filters,Tool::Pen]{a.editor_tab(tool);no_overlap(&a.buttons(r),w,h);no_overlap(&a.side_buttons(side),w,side.bottom);
                for(i,b)in a.side_buttons(side).iter().enumerate(){if tool==Tool::Adjust{assert!(b.rect.top>=a.adjust_track(side,4).bottom,"botón {i} sobre un control");}}}
            a.editor_tab(Tool::Crop);let t=a.angle_track(r);assert!(a.buttons(r).iter().all(|b|b.rect.right<=t.left||b.rect.left>=t.right||b.rect.bottom<=t.top||b.rect.top>=t.bottom));
        }}
    }
    #[test]fn leave_dialog_answers_are_unambiguous(){
        assert!(leave_after_answer(7,||panic!("No must not save")));
        assert!(!leave_after_answer(2,||panic!("Cancel must not save")));
        assert!(!leave_after_answer(0,||panic!("Closed dialog must not save")));
        assert!(leave_after_answer(6,||true));
        assert!(!leave_after_answer(6,||false));
    }
    #[test]fn discard_exits_editor_and_reloads_original(){
        let dir=dir("discard");let path=dir.join("original.png");let src=image();decode::encode(&path,&src,"png").unwrap();
        let original_bytes=std::fs::read(&path).unwrap();let expected=decode::decode(&path,true).unwrap();
        let mut a=app();a.files=vec![path.clone()];a.image=Some(expected.clone());a.editing=true;
        a.resize_image(200,150);assert!(a.dirty);assert_eq!(a.image.as_ref().unwrap().width,200);
        assert!(!leave_after_answer(2,||false));assert!(a.editing&&a.dirty);
        assert!(!a.save_copy(path.clone()));assert!(a.editing&&a.dirty);
        if leave_after_answer(7,||panic!("No must not save")){a.exit_editor();}
        assert!(!a.editing&&!a.dirty);assert!(a.undo.is_empty()&&a.redo.is_empty()&&!a.crop&&!a.pen);
        wait(&mut a);let restored=a.image.as_ref().unwrap();assert_eq!((restored.width,restored.height),(400,300));assert_eq!(restored.pixels,expected.pixels);assert_eq!(std::fs::read(&path).unwrap(),original_bytes);
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn zoom_slider_mapping_is_reversible(){for scale in [0.03,0.10,0.25,1.0,2.0,8.0]{assert!((zoom_from_fraction(zoom_fraction(scale))-scale).abs()<1e-9);}}
    #[test]fn double_click_goes_to_real_size_and_back(){let mut a=app();a.preview_rect=Some(Rect::new(0,0,216,166));a.image=Some(image());assert_eq!(a.scale(a.canvas_rect()),0.5);a.toggle_zoom(20,20);assert!(!a.fit&&(a.zoom-1.0).abs()<1e-9);a.toggle_zoom(20,20);assert!(a.fit);}
    #[test]fn crop_drag_zoom_apply_undo_redo(){
        let mut a=editor();let expected=Crop{x:40,y:30,w:240,h:180};a.selection=Some(expected);a.ratio=Ratio::FourThree;
        a.zoom_at(1.8,None);assert_eq!(a.selection,Some(expected));let d=a.dest(a.canvas_rect());let screen=crop::to_screen(expected,d,400,300);let (x,y)=(screen.left+screen.width()/2,screen.top+screen.height()/2);assert!(a.crop_press(x,y));let scale=a.scale(a.canvas_rect());a.crop_move(x+(30.0*scale).round()as i32,y+(20.0*scale).round()as i32);a.crop_gesture=None;let c=a.selection.unwrap();assert_eq!((c.x,c.y,c.w,c.h),(70,50,240,180));
        a.commit_pending();let im=a.image.as_ref().unwrap();assert_eq!((im.width,im.height),(240,180));assert_eq!(&im.pixels[..4],&[70,50,80,255]);a.undo_edit();assert_eq!((a.image.as_ref().unwrap().width,a.image.as_ref().unwrap().height),(400,300));assert_eq!(a.selection,Some(c));a.redo_edit();assert_eq!(a.image.as_ref().unwrap().width,240);
    }
    #[test]fn resize_checks_dimensions_and_transparent_edges(){let mut i=Image{original_width:2,original_height:1,width:2,height:1,pixels:vec![255,0,0,0,0,0,255,255],capture_date:None};assert!(!i.resize_to(12000,12000));assert!(i.resize_to(3,1));assert_eq!(i.width,3);assert_eq!(i.pixels[4],0);assert_eq!(i.pixels[6],255);assert!((126..=129).contains(&i.pixels[7]));}
    #[test]fn original_save_creates_hidden_byte_identical_backup(){
        let dir=dir("test");let path=dir.join("test.png");let src=image();decode::encode(&path,&src,"png").unwrap();let before=std::fs::read(&path).unwrap();
        let mut a=app();a.scan(&dir);a.image=Some(src);a.editing=true;a.resize_image(200,150);let ok=a.save_original();assert!(ok&&!a.dirty,"{}",a.status);
        let current=decode::decode(&path,true).unwrap();assert_eq!((current.width,current.height),(200,150));
        let backup=std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).map(|e|e.path()).find(|p|p.file_name().unwrap().to_string_lossy().starts_with(".rvisor-respaldo-")).unwrap();
        assert_eq!(std::fs::read(&backup).unwrap(),before);assert_ne!(std::fs::metadata(&backup).unwrap().file_attributes()&2,0);
        a.scan(&dir);assert_eq!(a.files,vec![path]);std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn files_follow_natural_and_date_order(){
        let dir=dir("orden");for(i,n)in["foto 10.jpg","foto 2.jpg","Foto 1.jpg","nota.txt"].iter().enumerate(){let p=dir.join(n);std::fs::write(&p,b"x").unwrap();std::fs::OpenOptions::new().write(true).open(&p).unwrap().set_modified(std::time::UNIX_EPOCH+std::time::Duration::from_secs(1_700_000_000+i as u64*1000)).unwrap();}
        let mut a=app();a.scan(&dir);let names=|a:&App|a.files.iter().map(|p|path_name(p)).collect::<Vec<_>>();
        assert_eq!(names(&a),["Foto 1.jpg","foto 2.jpg","foto 10.jpg"]);a.index=1;
        a.settings.order=Order::Newest;a.sort_files();assert_eq!(names(&a),["Foto 1.jpg","foto 2.jpg","foto 10.jpg"]);
        a.settings.order=Order::Oldest;a.sort_files();assert_eq!(names(&a),["foto 10.jpg","foto 2.jpg","Foto 1.jpg"]);assert_eq!(path_name(a.current().unwrap()),"foto 2.jpg");
        std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn turning_in_the_viewer_is_written_when_moving_on(){
        for ext in["jpg","png","bmp","tiff"]{
            let dir=dir("giro");let p=dir.join(format!("a.{ext}"));let q=dir.join("b.png");decode::encode(&p,&image(),ext).unwrap();decode::encode(&q,&image(),"png").unwrap();
            let mut a=app();a.open(p.clone());wait(&mut a);let seen={let mut i=a.image.as_ref().unwrap().clone();i.rotate_clockwise();i};let time=std::fs::metadata(&p).unwrap().modified().unwrap();
            a.turn_view(1);assert_eq!(px(&a),&seen.pixels);a.navigate(true);wait(&mut a);assert_eq!(a.current(),Some(q.as_path()));
            let saved=decode::decode(&p,true).unwrap();assert_eq!((saved.width,saved.height),(300,400),"{ext}");assert_eq!(saved.pixels,seen.pixels,"{ext}");assert_eq!(std::fs::metadata(&p).unwrap().modified().unwrap(),time);
            a.navigate(false);wait(&mut a);assert_eq!(px(&a),&seen.pixels);assert_eq!(std::fs::read_dir(&dir).unwrap().count(),2);std::fs::remove_dir_all(dir).unwrap();
        }
    }
    #[test]fn reads_started_before_a_turn_are_discarded(){
        let dir=dir("carrera");let p=dir.join("a.jpg");decode::encode(&p,&image(),"jpg").unwrap();let mut a=app();a.open(p.clone());wait(&mut a);
        a.id+=1;a.upgrading=a.loader.request(a.id,p.clone(),Job::Image{full:true});a.loader.prepare(a.epoch,vec![p.clone()]);
        let old:Vec<_>=(0..2).map(|_|a.loader.rx.recv_timeout(std::time::Duration::from_secs(5)).unwrap()).collect();
        a.turn_view(1);a.flush_turn();let(tx,rx)=std::sync::mpsc::channel();for r in old{tx.send(r).unwrap();}a.loader.rx=rx;a.files.push(dir.join("b.jpg"));a.receive();
        assert_eq!(a.image.as_ref().unwrap().width,300);a.index=1;assert!(a.cache.is_empty());std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn a_failed_turn_is_reported_after_moving_on(){
        let dir=dir("fallo");let p=dir.join("a.png");for n in["a.png","b.png"]{decode::encode(&dir.join(n),&image(),"png").unwrap();}
        let before=std::fs::read(&p).unwrap();let mut a=app();a.open(p.clone());wait(&mut a);
        let mut perm=std::fs::metadata(&p).unwrap().permissions();perm.set_readonly(true);std::fs::set_permissions(&p,perm.clone()).unwrap();
        a.turn_view(1);a.navigate(true);wait(&mut a);assert!(a.status.contains("a.png"),"{}",a.status);assert_eq!(std::fs::read(&p).unwrap(),before);
        #[allow(clippy::permissions_set_readonly_false)]perm.set_readonly(false);std::fs::set_permissions(&p,perm).unwrap();std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn saving_over_a_photo_forgets_its_old_pixels(){
        let dir=dir("encima");for n in["a.png","b.png"]{decode::encode(&dir.join(n),&image(),"png").unwrap();}
        let mut a=app();a.open(dir.join("a.png"));wait(&mut a);while a.loader.rx.recv_timeout(std::time::Duration::from_millis(300)).is_ok(){}
        let q=dir.join("b.png");let m=stamp(&q).unwrap();a.store(q.clone(),m,image());let epoch=a.epoch;a.start_editing();assert!(a.save_copy(q.clone()),"{}",a.status);
        assert!(a.epoch!=epoch&&a.cache.iter().all(|c|c.0!=q));std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn previous_photo_stays_until_the_next_is_ready(){
        let dir=dir("paso");for n in["a.png","b.png"]{decode::encode(&dir.join(n),&image(),"png").unwrap();}
        let mut a=app();a.open(dir.join("a.png"));wait(&mut a);a.navigate(true);assert!(a.image.is_some());wait(&mut a);
        // Volver es inmediato: la foto anterior sigue guardada.
        a.navigate(false);assert!(!a.loading);assert_eq!(a.current(),Some(dir.join("a.png").as_path()));
        // Si el archivo cambió en disco no se usa la copia guardada.
        let mut other=image();other.flip_vertical();other.resize_to(80,60);decode::encode(&dir.join("b.png"),&other,"png").unwrap();
        while a.loader.rx.recv_timeout(std::time::Duration::from_millis(300)).is_ok(){}
        a.navigate(true);wait(&mut a);assert_eq!(a.image.as_ref().unwrap().width,80);std::fs::remove_dir_all(dir).unwrap();
    }
    #[test]fn gallery_keys_move_and_keep_selection_visible(){
        let mut a=app();a.preview_rect=Some(Rect::new(0,0,820,460));a.files=(0..50).map(|i|PathBuf::from(format!("{i}.jpg"))).collect();a.times=vec![0;50];a.gallery=true;a.update_visible();
        let cols=a.gallery_layout().cols;a.gallery_key(0x28);assert_eq!(a.index,cols);a.gallery_key(0x27);assert_eq!(a.index,cols+1);a.gallery_key(0x23);assert_eq!(a.index,49);
        assert!(a.tiles().iter().any(|(i,r)|*i==49&&r.bottom<=460));a.gallery_key(0x24);assert_eq!((a.index,a.scroll),(0,0));assert!(!a.gallery_key(0x41));
        a.query="4".into();a.update_visible();assert!(a.visible.iter().all(|i|i.to_string().contains('4')));
    }
}
