#![cfg_attr(not(test), windows_subsystem = "windows")]
mod decode;
mod d2d;
mod win;
mod crop;
mod surface;
mod resize_dialog;
mod adjustments;
mod file_actions;
mod context_menu;
mod quality;
mod update;
use decode::Image;
use crop::{Crop,Ratio,Corner,Edge,Gesture};
use adjustments::Adjustments;
use surface::Surface;
use win::*;
use std::{cell::RefCell, collections::{HashMap,VecDeque}, ffi::OsString, os::windows::ffi::{OsStringExt,OsStrExt}, path::{Path,PathBuf}, ptr, sync::{mpsc,Arc,atomic::{AtomicU64,Ordering}}, time::Instant};

const BACK:u32=rgb(28,28,28);
const SURFACE:u32=rgb(34,34,37);
const CONTROL:u32=rgb(48,48,52);
const BORDER:u32=rgb(58,58,62);
const FORE:u32=rgb(239,242,246);
const MUTED:u32=rgb(162,172,185);
const ACCENT:u32=rgb(255,161,79);
const ACCENT_DARK:u32=rgb(76,49,32);
const TOP:i32=106;
const BOTTOM:i32=34;
const VIEW_TOP:i32=50;
const VIEW_BOTTOM:i32=46;
const EDIT_TOP:i32=94;
const CROP_BOTTOM:i32=126;
const FILM_HEIGHT:i32=92;
const SIDE:i32=296;
const PAGE:usize=12;

#[derive(Clone,Copy,PartialEq,Eq)]
enum Action{Open,Folder,Gallery,Edit,Save,SaveOriginal,Info,Prev,Next,Fit,Actual,Minus,Plus,Rotate,RotateLeft,Full,Slide,Engine,More,OpenWith,Sort,Crop,Apply,CancelCrop,Flip,FlipV,LightUp,LightDown,Contrast,ContrastDown,Sat,SatDown,Gray,Half,ResizeCustom,CopyImage,CopyPath,Reveal,Pen,Undo,Redo,Reset,AdjustTab,RatioFree,RatioSquare,Ratio43,Ratio32,Ratio169,Ratio916,PenRed,PenWhite,PenTeal,PenThin,PenThick,Minimize,Maximize,Close,SaveAs,CopyFile,Print,Share,DeleteFile,Wallpaper,Filmstrip,Filters,ApplyAdjust,CancelAdjust,FilterNeutral,FilterVivid,FilterWarm,FilterCool,FilterMono,FilterFade,Straighten,Compare,Update}
struct Button{rect:Rect,label:&'static str,action:Action,on:bool,enabled:bool}
struct Request{id:u64,path:PathBuf,full:bool}
struct Ready{id:u64,result:Result<Image,String>,ms:u128}
struct ThumbJob{generation:u64,files:Vec<(usize,PathBuf)>}
struct ThumbReady{generation:u64,index:usize,result:Result<Image,String>}
struct App{
    hwnd:Hwnd,canvas:Hwnd,search_box:Hwnd,
    files:Vec<PathBuf>,index:usize,folder:Option<PathBuf>,image:Option<Image>,file_len:Option<u64>,
    tx:mpsc::Sender<Request>,rx:mpsc::Receiver<Ready>,id:u64,
    thumb_tx:mpsc::Sender<ThumbJob>,thumb_rx:mpsc::Receiver<ThumbReady>,thumb_generation:Arc<AtomicU64>,thumbs:HashMap<usize,Result<Image,String>>,
    gallery:bool,page:usize,query:String,descending:bool,
    renderer:Option<d2d::Renderer>,gpu:bool,engine:&'static str,revision:u64,
    fit:bool,zoom:f64,pan:(i32,i32),drag:Option<(i32,i32)>,
    editing:bool,edit_pending:bool,dirty:bool,undo:VecDeque<(Image,bool)>,redo:VecDeque<(Image,bool)>,
    crop:bool,selection:Option<Crop>,ratio:Ratio,crop_gesture:Option<Gesture>,pen:bool,pen_last:Option<(u32,u32)>,pen_color:[u8;4],pen_thick:bool,
    filmstrip:bool,filters:bool,tuning:Adjustments,adjust_base:Option<Image>,adjust_preview:Option<Image>,adjust_drag:Option<usize>,compare:bool,straighten_angle:i32,straighten_drag:bool,
    quality_frame:Option<quality::Frame>,quality_serial:u64,quality_ms:u128,canvas_buffer:Surface,ui_buffer:Surface,display_revision:u64,display_copy:Option<Vec<u8>>,hover:Option<Action>,preview_rect:Option<Rect>,fast_interaction:bool,zoom_slider_drag:bool,
    loading:bool,status:String,turns:u32,ms:u128,info:bool,
    slideshow:bool,fullscreen:bool,old_rect:Rect,old_style:isize,
    smoke:Option<PathBuf>,smoke_zoom:bool,
}
thread_local!{static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
fn with_app<R>(f:impl FnOnce(&mut App)->R)->Option<R>{
    APP.with(|c|c.try_borrow_mut().ok().and_then(|mut a|a.as_mut().map(f)))
}
fn supported(p:&Path)->bool{
    p.extension().and_then(|x|x.to_str()).is_some_and(|e|matches!(e.to_ascii_lowercase().as_str(),"jpg"|"jpeg"|"jfif"|"png"|"bmp"|"gif"|"tif"|"tiff"|"ico"|"webp"|"heic"|"heif"|"avif"|"jxr"|"wdp"|"dng"|"arw"|"cr2"|"cr3"|"nef"|"raf"|"rw2"|"orf"|"raw"))
}
fn path_name(p:&Path)->String{p.file_name().unwrap_or_default().to_string_lossy().into_owned()}

impl App{
    fn new(hwnd:Hwnd,canvas:Hwnd,search_box:Hwnd,smoke:Option<PathBuf>)->Self{
        let (tx,requests)=mpsc::channel::<Request>();let (results,rx)=mpsc::channel::<Ready>();let target=hwnd as usize;
        std::thread::spawn(move||{while let Ok(mut req)=requests.recv(){
            while let Ok(next)=requests.try_recv(){req=next}
            let start=Instant::now();let result=decode::decode(&req.path,req.full);
            if results.send(Ready{id:req.id,result,ms:start.elapsed().as_millis()}).is_err(){break}
            unsafe{PostMessageW(target as Hwnd,WM_LOADED,0,0);}
        }});
        let (thumb_tx,jobs)=mpsc::channel::<ThumbJob>();let (thumb_results,thumb_rx)=mpsc::channel::<ThumbReady>();
        let generation=Arc::new(AtomicU64::new(0));let worker_gen=generation.clone();
        std::thread::spawn(move||{while let Ok(mut job)=jobs.recv(){
            while let Ok(next)=jobs.try_recv(){job=next}
            for (index,path) in job.files{
                if worker_gen.load(Ordering::Relaxed)!=job.generation{break}
                let result=decode::thumbnail(&path);
                if worker_gen.load(Ordering::Relaxed)!=job.generation{break}
                if thumb_results.send(ThumbReady{generation:job.generation,index,result}).is_err(){return}
                unsafe{PostMessageW(target as Hwnd,WM_THUMBNAIL,0,0);}
            }
        }});
        Self{hwnd,canvas,search_box,files:Vec::new(),index:0,folder:None,image:None,file_len:None,tx,rx,id:0,thumb_tx,thumb_rx,
            thumb_generation:generation,thumbs:HashMap::new(),gallery:false,page:0,query:String::new(),descending:false,
            renderer:Some(d2d::Renderer::new(canvas)),gpu:true,engine:"GDI",revision:0,fit:true,zoom:1.0,pan:(0,0),drag:None,
            editing:false,edit_pending:false,dirty:false,undo:VecDeque::new(),redo:VecDeque::new(),crop:false,selection:None,ratio:Ratio::Free,crop_gesture:None,pen:false,pen_last:None,pen_color:[70,75,245,255],pen_thick:false,
            filmstrip:false,filters:false,tuning:Adjustments::default(),adjust_base:None,adjust_preview:None,adjust_drag:None,compare:false,straighten_angle:0,straighten_drag:false,
            quality_frame:None,quality_serial:0,quality_ms:0,canvas_buffer:Surface::new(),ui_buffer:Surface::new(),display_revision:u64::MAX,display_copy:None,hover:None,preview_rect:None,fast_interaction:false,zoom_slider_drag:false,
            loading:false,status:String::new(),turns:0,ms:0,info:false,slideshow:false,fullscreen:false,old_rect:Rect::default(),
            old_style:0,smoke,smoke_zoom:false}
    }
    fn viewer_mode(&self)->bool{!self.gallery&&!self.editing&&!self.fullscreen}
    fn chrome_heights(&self)->(i32,i32){if self.fullscreen{(0,0)}else if self.viewer_mode(){(VIEW_TOP,VIEW_BOTTOM+if self.filmstrip{FILM_HEIGHT}else{0})}else if self.editing{(EDIT_TOP,if self.crop{CROP_BOTTOM}else{BOTTOM})}else{(TOP,BOTTOM)}}
    unsafe fn frame_inset(&self)->i32{if self.fullscreen||self.hwnd.is_null()||IsZoomed(self.hwnd)!=0{0}else{6}}
    unsafe fn layout_children(&self){if self.hwnd.is_null()||self.canvas.is_null(){return}let mut parent=Rect::default();GetClientRect(self.hwnd,&mut parent);let (top,bottom)=self.chrome_heights();let inset=self.frame_inset();let w=(parent.width()-inset*2).max(1);let h=(parent.height()-top-bottom).max(1);let mut child=Rect::default();GetClientRect(self.canvas,&mut child);let mut actual=Rect::default();GetWindowRect(self.canvas,&mut actual);let mut po=Point{x:actual.left,y:actual.top};ScreenToClient(self.hwnd,&mut po);if child.width()!=w||child.height()!=h||po.x!=inset||po.y!=top{MoveWindow(self.canvas,inset,top,w,h,1);}}
    fn redraw(&self){unsafe{if !self.hwnd.is_null(){self.layout_children();InvalidateRect(self.hwnd,ptr::null(),0);}if !self.canvas.is_null(){InvalidateRect(self.canvas,ptr::null(),0);}}}
    fn redraw_canvas(&self){unsafe{if !self.canvas.is_null(){InvalidateRect(self.canvas,ptr::null(),0);}}}
    fn interaction(&mut self){self.fast_interaction=true;if !self.hwnd.is_null(){unsafe{SetTimer(self.hwnd,2,130,ptr::null_mut());}}}
    fn touch(&mut self){self.revision=self.revision.wrapping_add(1);self.redraw()}
    fn current(&self)->Option<&Path>{self.files.get(self.index).map(PathBuf::as_path)}
    fn canvas_rect(&self)->Rect{if let Some(r)=self.preview_rect{return r}let mut r=Rect::default();unsafe{GetClientRect(self.canvas,&mut r);}r}
    fn view_area(&self,r:Rect)->Rect{if !self.fullscreen&&((self.editing&&!self.crop)||self.info){Rect::new(0,0,(r.right-SIDE).max(1),r.bottom)}else{r}}
    fn clear_edit(&mut self){self.editing=false;self.edit_pending=false;self.dirty=false;self.undo.clear();self.redo.clear();self.crop=false;self.selection=None;self.crop_gesture=None;self.ratio=Ratio::Free;self.pen=false;self.pen_last=None;self.turns=0;self.filters=false;self.clear_adjust();self.straighten_angle=0;self.straighten_drag=false;}
    fn stop_slide(&mut self){self.slideshow=false;unsafe{KillTimer(self.hwnd,1);}}
    fn request(&mut self,full:bool){
        let Some(path)=self.current().map(Path::to_path_buf)else{return};
        self.id=self.id.wrapping_add(1);if !full{self.image=None;self.display_copy=None;self.quality_frame=None;}self.loading=true;self.status.clear();self.ms=0;
        if let Some(r)=self.renderer.as_mut(){r.release_texture();}
        if self.tx.send(Request{id:self.id,path,full}).is_err(){self.loading=false;self.status="No se pudo iniciar la lectura.".into()}
        self.touch();
    }
    fn scan(&mut self,dir:&Path){
        self.files=std::fs::read_dir(dir).ok().map(|entries|entries.filter_map(Result::ok)
            .filter(|e|e.file_type().is_ok_and(|t|t.is_file())&&supported(&e.path())).map(|e|e.path()).collect()).unwrap_or_default();
        self.files.sort_by_cached_key(|p|path_name(p).to_lowercase());
        if self.descending{self.files.reverse()}
        self.folder=Some(dir.to_path_buf());
    }
    fn open(&mut self,path:PathBuf){
        let path=if path.is_absolute(){path}else{std::env::current_dir().unwrap_or_default().join(path)};
        if !path.is_file(){self.status="El archivo no existe.".into();self.redraw();return}
        if let Some(parent)=path.parent(){self.scan(parent)}
        if !self.files.iter().any(|p|p==&path){self.files.push(path.clone());self.files.sort_by_cached_key(|p|path_name(p).to_lowercase())}
        self.index=self.files.iter().position(|p|p==&path).unwrap_or(0);
        self.open_index(self.index);
    }
    fn open_index(&mut self,index:usize){
        if index>=self.files.len(){return}
        self.index=index;self.gallery=false;self.clear_edit();self.stop_thumbs();self.fit=true;self.pan=(0,0);
        self.file_len=self.current().and_then(|p|std::fs::metadata(p).ok()).map(|m|m.len());
        unsafe{ShowWindow(self.search_box,0);SetFocus(self.hwnd);}
        self.request(false);
        if self.filmstrip{self.refresh_filmstrip();}
    }
    fn open_folder(&mut self,dir:PathBuf){
        self.clear_edit();self.stop_slide();self.scan(&dir);self.index=0;self.page=0;self.query.clear();
        unsafe{SetWindowTextW(self.search_box,wide("").as_ptr());}
        self.show_gallery()
    }
    fn stop_thumbs(&mut self){self.thumb_generation.fetch_add(1,Ordering::Relaxed);self.thumbs.clear();}
    fn filtered(&self)->Vec<usize>{
        let query=self.query.to_lowercase();
        self.files.iter().enumerate().filter(|(_,p)|query.is_empty()||path_name(p).to_lowercase().contains(&query)).map(|(i,_)|i).collect()
    }
    fn page_count(&self)->usize{self.filtered().len().div_ceil(PAGE).max(1)}
    fn refresh_thumbs(&mut self){
        self.page=self.page.min(self.page_count()-1);self.thumbs.clear();
        let generation=self.thumb_generation.fetch_add(1,Ordering::Relaxed)+1;
        let files=self.filtered().into_iter().skip(self.page*PAGE).take(PAGE).map(|i|(i,self.files[i].clone())).collect();
        let _=self.thumb_tx.send(ThumbJob{generation,files}); self.redraw();
    }
    fn film_range(&self)->std::ops::Range<usize>{let n=self.files.len();let count=n.min(7);let start=self.index.saturating_sub(count/2).min(n.saturating_sub(count));start..start+count}
    fn refresh_filmstrip(&mut self){
        if !self.filmstrip||self.gallery||self.editing{return}
        self.thumbs.clear();let generation=self.thumb_generation.fetch_add(1,Ordering::Relaxed)+1;
        let files=self.film_range().map(|i|(i,self.files[i].clone())).collect();let _=self.thumb_tx.send(ThumbJob{generation,files});self.redraw();
    }
    fn film_tiles(&self,r:Rect)->Vec<(usize,Rect)>{
        if !self.filmstrip||!self.viewer_mode(){return Vec::new()}
        let range=self.film_range();let n=range.len()as i32;let size=84;let gap=8;let left=(r.right-(n*size+(n-1).max(0)*gap))/2;
        let y=r.bottom-VIEW_BOTTOM-FILM_HEIGHT+10;
        range.enumerate().map(|(k,i)|{let x=left+k as i32*(size+gap);(i,Rect::new(x,y,x+size,y+72))}).collect()
    }
    fn toggle_filmstrip(&mut self){if self.gallery||self.editing{return}self.filmstrip=!self.filmstrip;if self.filmstrip{self.refresh_filmstrip()}else{self.stop_thumbs();self.redraw()}}
    fn show_gallery(&mut self){
        self.gallery=true;self.clear_edit();self.stop_slide();self.id=self.id.wrapping_add(1);self.loading=false;self.image=None;self.display_copy=None;self.quality_frame=None;self.info=false;
        self.status.clear();self.engine="GDI";
        if let Some(r)=self.renderer.as_mut(){r.release_texture();}
        self.page=self.filtered().iter().position(|i|*i==self.index).unwrap_or(0)/PAGE;
        unsafe{SetWindowTextW(self.hwnd,wide("Rvisor | Galería").as_ptr());if !self.fullscreen{ShowWindow(self.search_box,5);}}
        self.refresh_thumbs();
    }
    fn change_page(&mut self,forward:bool){
        let n=self.page_count();if n<2{return}
        self.page=if forward{(self.page+1)%n}else{(self.page+n-1)%n};self.refresh_thumbs();
    }
    fn navigate(&mut self,forward:bool){
        if self.gallery{self.change_page(forward);return}
        if self.files.len()<2{return}
        let next=if forward{(self.index+1)%self.files.len()}else{(self.index+self.files.len()-1)%self.files.len()};
        self.open_index(next);
    }
    fn receive(&mut self){
        while let Ok(r)=self.rx.try_recv(){
            if r.id!=self.id||self.gallery{continue}
            self.loading=false;self.ms=r.ms;
            match r.result{Ok(mut im)=>{
                for _ in 0..self.turns%4{im.rotate_clockwise()}
                let enter=self.edit_pending;
                if self.edit_pending{
                    self.edit_pending=false;
                    if im.is_full(){self.editing=true;self.fit=true;self.pan=(0,0);self.dirty=self.turns!=0;self.status="Editando la imagen".into()}
                    else{self.status="Esta imagen supera el límite de edición a resolución original.".into();}
                }
                self.image=Some(im);
                if enter&&self.editing{self.begin_crop();}
            },Err(e)=>{self.edit_pending=false;self.status=e}}
        }
        let title=self.current().map_or_else(||"Rvisor".into(),|f|format!("{} | Rvisor",path_name(f)));
        unsafe{SetWindowTextW(self.hwnd,wide(&title).as_ptr());}
        self.touch();
        // Exercise the actual HWND render path even in a hidden smoke-test
        // process, where Windows doesn't guarantee natural WM_PAINT messages.
        if self.image.is_some()&&self.smoke.is_some()&&!self.canvas.is_null(){unsafe{let dc=GetDC(self.canvas);let r=self.canvas_rect();if !dc.is_null()&&r.width()>0&&r.height()>0{self.paint_canvas(dc,r);}if !dc.is_null(){ReleaseDC(self.canvas,dc);}}}
    }
    fn receive_thumbs(&mut self){
        let current=self.thumb_generation.load(Ordering::Relaxed);
        while let Ok(r)=self.thumb_rx.try_recv(){if (self.gallery||self.filmstrip)&&r.generation==current{self.thumbs.insert(r.index,r.result);}}
        self.redraw();
    }
    fn scale(&self,r:Rect)->f64{
        if !self.fit{return self.zoom}
        let r=self.view_area(r);
        self.image.as_ref().map_or(1.0,|im|{
            let width=(r.width()-48).max(1)as f64;let height=(r.height()-48).max(1)as f64;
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
    fn zoom_at(&mut self,f:f64,point:Option<(i32,i32)>){if self.image.is_none(){return}let r=self.canvas_rect();let a=self.view_area(r);let d=self.dest(r);let (x,y)=point.filter(|(x,y)|a.contains(*x,*y)).unwrap_or((a.left+a.width()/2,a.top+a.height()/2));let ux=(x-d.left)as f64/d.width().max(1)as f64;let uy=(y-d.top)as f64/d.height().max(1)as f64;let scale=self.scale(r);self.fit=false;self.zoom=(scale*f).clamp(0.03,8.0);self.pan=(0,0);let nd=self.dest(r);self.pan=((x-nd.left)-(ux*nd.width()as f64).round()as i32,(y-nd.top)-(uy*nd.height()as f64).round()as i32);self.clamp_pan();self.interaction();self.redraw()}
    fn zoom_by(&mut self,f:f64){self.zoom_at(f,None)}
    fn actual(&mut self){
        self.fit=false;self.zoom=1.0;self.pan=(0,0);
        if !self.editing&&self.image.as_ref().is_some_and(|im|!im.is_full()&&u64::from(im.original_width)*u64::from(im.original_height)<=22_000_000){self.request(true)}
        self.redraw();
    }
    fn enter_editor(&mut self){
        if self.gallery||self.loading||self.image.is_none(){return}
        if self.editing{self.redraw();return}
        self.stop_slide();self.info=false;
        if self.image.as_ref().is_some_and(Image::is_full){self.editing=true;self.fit=true;self.pan=(0,0);self.dirty=self.turns!=0;self.begin_crop();}
        else if self.image.as_ref().is_some_and(|i|u64::from(i.original_width)*u64::from(i.original_height)<=22_000_000){
            self.edit_pending=true;self.request(true)
        }else{self.status="Para proteger la memoria, todavía no se pueden editar imágenes de más de 22 megapíxeles.".into();self.redraw()}
    }
    fn snapshot(&mut self)->bool{
        if !self.editing{return false}let Some(im)=self.image.as_ref()else{return false};
        if !im.is_full(){return false}
        self.redo.clear();self.undo.push_back((im.clone(),self.dirty));Self::trim_history(&mut self.undo);true
    }
    fn trim_history(stack:&mut VecDeque<(Image,bool)>){while stack.len()>1&&(stack.len()>5||stack.iter().map(|(i,_)|i.pixels.len()).sum::<usize>()>96*1024*1024){stack.pop_front();}}
    fn edit(&mut self,a:Action){
        self.commit_pending();
        if !self.snapshot(){return}
        let was_crop=self.crop;
        if let Some(im)=self.image.as_mut(){match a{
            Action::Rotate=>im.rotate_clockwise(),
            Action::RotateLeft=>{im.rotate_clockwise();im.rotate_clockwise();im.rotate_clockwise();},
            Action::Flip=>im.flip_horizontal(),
            Action::FlipV=>im.flip_vertical(),
            Action::LightUp=>im.adjust(14.0,1.0,1.0),
            Action::LightDown=>im.adjust(-14.0,1.0,1.0),
            Action::Contrast=>im.adjust(0.0,1.15,1.0),
            Action::ContrastDown=>im.adjust(0.0,0.87,1.0),
            Action::Sat=>im.adjust(0.0,1.0,1.20),
            Action::SatDown=>im.adjust(0.0,1.0,0.83),
            Action::Gray=>im.adjust(0.0,1.0,0.0),
            Action::Half=>im.half_size(),
            _=>return,
        }}
        self.dirty=true;self.selection=None;self.crop_gesture=None;self.pan=(0,0);self.status="Cambios sin guardar".into();if was_crop{self.begin_crop();}self.touch();
    }
    fn undo_edit(&mut self){
        if !self.tuning.is_neutral(){self.clear_adjust();self.touch();return}
        if let Some((im,was_dirty))=self.undo.pop_back(){if let Some(old)=self.image.replace(im){self.redo.push_back((old,self.dirty));Self::trim_history(&mut self.redo)}self.dirty=was_dirty;self.crop=false;self.selection=None;self.pan=(0,0);self.status="Cambio deshecho".into();self.touch()}
    }
    fn redo_edit(&mut self){self.clear_adjust();if let Some((im,was_dirty))=self.redo.pop_back(){if let Some(old)=self.image.replace(im){self.undo.push_back((old,self.dirty));Self::trim_history(&mut self.undo)}self.dirty=was_dirty;self.crop=false;self.selection=None;self.pan=(0,0);self.status="Cambio rehecho".into();self.touch();}}
    fn resize_image(&mut self,w:u32,h:u32){if self.image.as_ref().is_some_and(|i|(i.width,i.height)==(w,h)){return}if !self.snapshot(){return}if self.image.as_mut().is_some_and(|i|i.resize_to(w,h)){self.dirty=true;self.crop=false;self.selection=None;self.fit=true;self.pan=(0,0);self.status=format!("Tamaño ajustado · {w} × {h}");self.touch();}}
    fn reset_edit(&mut self){
        let editing=self.editing;self.clear_edit();self.fit=true;self.pan=(0,0);self.edit_pending=editing;self.request(editing);
    }
    fn exit_editor(&mut self){self.clear_edit();self.fit=true;self.pan=(0,0);self.request(false);}
    fn map_pixel(&self,x:i32,y:i32)->Option<(u32,u32)>{
        let im=self.image.as_ref()?;let d=self.dest(self.canvas_rect());if d.width()<=0||d.height()<=0{return None}
        if !d.contains(x,y)||!self.view_area(self.canvas_rect()).contains(x,y){return None}
        let px=((x-d.left)as f64/d.width()as f64*im.width as f64).floor();
        let py=((y-d.top)as f64/d.height()as f64*im.height as f64).floor();
        Some((px.clamp(0.0,(im.width-1)as f64)as u32,py.clamp(0.0,(im.height-1)as f64)as u32))
    }
    fn begin_crop(&mut self){if !self.editing{return}if !self.tuning.is_neutral(){self.apply_tuning();}if let Some(im)=self.image.as_ref(){self.crop=true;self.pen=false;self.filters=false;self.fit=true;self.pan=(0,0);self.selection=Some(Crop::full(im.width,im.height).fit_ratio(self.ratio));self.crop_gesture=None;self.straighten_angle=0;self.status="Arrastra las esquinas o los bordes del marco".into();self.touch();}}
    fn set_ratio(&mut self,ratio:Ratio){self.ratio=ratio;if let Some(im)=self.image.as_ref(){self.selection=Some(self.selection.unwrap_or(Crop::full(im.width,im.height)).reaspect(ratio,im.width,im.height));}self.redraw();}
    fn crop_press(&mut self,x:i32,y:i32)->bool{let Some(im)=self.image.as_ref()else{return false};let d=self.dest(self.canvas_rect());let Some(p)=crop::map_boundary(x,y,d,im.width,im.height)else{return false};if let Some(c)=self.selection{let s=crop::to_screen(c,d,im.width,im.height);for (cx,cy,corner) in [(s.left,s.top,Corner::TL),(s.right,s.top,Corner::TR),(s.left,s.bottom,Corner::BL),(s.right,s.bottom,Corner::BR)]{if (x-cx).abs()<=14&&(y-cy).abs()<=14{self.crop_gesture=Some(Gesture::Resize{anchor:c.anchor(corner)});return true}}for (cx,cy,edge) in [(s.left,(s.top+s.bottom)/2,Edge::Left),(s.right,(s.top+s.bottom)/2,Edge::Right),((s.left+s.right)/2,s.top,Edge::Top),((s.left+s.right)/2,s.bottom,Edge::Bottom)]{if (x-cx).abs()<=14&&(y-cy).abs()<=14{self.crop_gesture=Some(Gesture::Edge{edge,crop:c});return true}}if s.contains(x,y){self.crop_gesture=Some(Gesture::Move{start:p,crop:c});return true;}}
        if d.contains(x,y){self.crop_gesture=Some(Gesture::Resize{anchor:p});return true}false
    }
    fn crop_move(&mut self,x:i32,y:i32){let Some(im)=self.image.as_ref()else{return};let Some(g)=self.crop_gesture else{return};let Some(p)=crop::map_boundary(x,y,self.dest(self.canvas_rect()),im.width,im.height)else{return};let next=match g{Gesture::Move{start,crop}=>Some(crop.shift((p.0-start.0,p.1-start.1),im.width,im.height)),Gesture::Resize{anchor}=>crop::drag(anchor,p,im.width,im.height,self.ratio),Gesture::Edge{edge,crop:c}=>Some(crop::drag_edge(c,edge,p,im.width,im.height,self.ratio))};if let Some(c)=next{self.selection=Some(c);self.interaction();self.redraw();}}
    fn apply_crop(&mut self){
        if !self.crop{return}
        let Some(c)=self.selection else{return};
        if self.image.as_ref().is_some_and(|im|c==Crop::full(im.width,im.height)){return}
        if !self.snapshot(){return}
        if self.image.as_mut().is_some_and(|im|im.crop(c.x,c.y,c.w,c.h)){
            self.dirty=true;self.fit=true;self.pan=(0,0);self.status=format!("Recorte aplicado · {} × {}",c.w,c.h);self.touch();
        }
        if let Some(im)=self.image.as_ref(){self.selection=Some(Crop::full(im.width,im.height));}self.redraw();
    }
    fn clear_adjust(&mut self){self.tuning=Adjustments::default();self.adjust_base=None;self.adjust_preview=None;self.adjust_drag=None;self.compare=false;}
    fn pending_crop(&self)->bool{self.crop&&self.selection.zip(self.image.as_ref()).is_some_and(|(c,im)|c!=Crop::full(im.width,im.height))}
    fn has_changes(&self)->bool{self.dirty||self.pending_crop()||!self.tuning.is_neutral()||self.straighten_angle!=0}
    fn update_adjust_preview(&mut self){
        if !self.editing{return}
        if self.tuning.is_neutral(){self.adjust_preview=None;self.compare=false;self.touch();return}
        if self.adjust_base.is_none(){if let Some(im)=self.image.as_ref(){self.adjust_base=Some(adjustments::preview_base(im));}}
        if let Some(base)=self.adjust_base.as_ref(){
            if let Some(out)=self.adjust_preview.as_mut(){out.pixels.copy_from_slice(&base.pixels);}
            else{self.adjust_preview=Some(base.clone())}
            if let Some(out)=self.adjust_preview.as_mut(){self.tuning.apply(&mut out.pixels);}
        }self.compare=false;self.touch();
    }
    fn apply_tuning(&mut self){
        if self.tuning.is_neutral(){return}
        let tuning=self.tuning;if self.snapshot(){if let Some(im)=self.image.as_mut(){tuning.apply(&mut im.pixels);self.dirty=true;self.status="Ajustes aplicados".into();}}
        self.clear_adjust();self.touch();
    }
    fn apply_straighten(&mut self){
        let angle=self.straighten_angle;self.straighten_angle=0;
        if angle==0||!self.editing{return}
        if self.snapshot(){if let Some(im)=self.image.as_mut(){if adjustments::straighten(im,angle as f32){self.dirty=true;self.status="Ángulo aplicado; recorta los bordes si lo deseas".into();}}self.ratio=Ratio::Free;self.begin_crop();self.touch();}
    }
    fn commit_pending(&mut self){if self.crop{if self.pending_crop(){self.apply_crop();}if self.straighten_angle!=0{self.apply_straighten();}}self.apply_tuning();}
    fn editor_tab(&mut self,action:Action){
        if matches!(action,Action::Crop) && self.crop || matches!(action,Action::Pen) && self.pen || matches!(action,Action::Filters) && self.filters || matches!(action,Action::AdjustTab) && !self.crop && !self.pen && !self.filters {return;}
        self.commit_pending();self.crop=false;self.selection=None;self.crop_gesture=None;self.pen=false;self.filters=false;self.clear_adjust();
        match action{Action::Crop=>{self.begin_crop();return},Action::Pen=>{self.pen=true;self.status="Dibuja sobre la foto".into()},Action::Filters=>{self.filters=true;self.status.clear()},_=>self.status.clear()}
        self.fit=true;self.pan=(0,0);self.touch();
    }
    fn stroke(&mut self,from:(u32,u32),to:(u32,u32)){
        let Some(im)=self.image.as_mut()else{return};
        let dx=to.0 as i32-from.0 as i32;let dy=to.1 as i32-from.1 as i32;let steps=dx.abs().max(dy.abs()).max(1);
        let radius=(im.width.max(im.height)/if self.pen_thick{180}else{500}).clamp(2,24)as i32;
        for k in 0..=steps{
            let x=from.0 as i32+dx*k/steps;let y=from.1 as i32+dy*k/steps;
            for cy in (y-radius).max(0)..=(y+radius).min(im.height as i32-1){for cx in (x-radius).max(0)..=(x+radius).min(im.width as i32-1){
                if (cx-x).pow(2)+(cy-y).pow(2)<=radius.pow(2){let i=(cy as usize*im.width as usize+cx as usize)*4;im.pixels[i..i+4].copy_from_slice(&self.pen_color);}
            }}
        }
        self.dirty=true;self.status="Cambios sin guardar".into();self.touch();
    }
    fn save_copy(&mut self,path:PathBuf)->bool{
        let Some(im)=self.image.as_ref()else{return false};
        if !self.editing||!im.is_full(){self.status="Entra en edición para guardar una copia a tamaño original.".into();self.redraw();return false}
        let same=self.current().is_some_and(|p|p==path||p.canonicalize().ok().zip(path.canonicalize().ok()).is_some_and(|(a,b)|a==b));
        if same{self.status="Elige otro nombre: Rvisor protege el original.".into();self.redraw();return false}
        let Some(ext)=path.extension().and_then(|s|s.to_str())else{self.status="Elige un formato de salida.".into();self.redraw();return false};
        let Some(parent)=path.parent()else{return false};
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let tmp=parent.join(format!(".rvisor-{}-{stamp}.tmp",std::process::id()));
        let result=(||->Result<(),String>{
            std::fs::OpenOptions::new().create_new(true).write(true).open(&tmp).map_err(|e|e.to_string())?;
            decode::encode(&tmp,im,ext)?;
            std::fs::rename(&tmp,&path).map_err(|e|e.to_string())?;Ok(())
        })();
        if result.is_err(){let _=std::fs::remove_file(&tmp);}
        let ok=result.is_ok();
        match result{Ok(())=>{self.dirty=false;self.status=format!("Copia guardada: {}",path_name(&path))},Err(e)=>self.status=format!("No se pudo guardar: {e}")}
        self.redraw();ok
    }
    fn save_original(&mut self){
        let Some(path)=self.current().map(Path::to_path_buf)else{return};let Some(im)=self.image.as_ref()else{return};
        if !self.editing||!self.dirty||!im.is_full(){return}
        let Some(ext)=path.extension().and_then(|p|p.to_str())else{return};let ext=ext.to_ascii_lowercase();if !matches!(ext.as_str(),"jpg"|"jpeg"|"png"|"bmp"|"tif"|"tiff"){self.status="Usa Guardar copia para este formato.".into();self.redraw();return}
        let Some(parent)=path.parent()else{return};let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_nanos();
        let temp=parent.join(format!(".rvisor-{}-{stamp}.tmp",std::process::id()));let backup=parent.join(format!(".rvisor-respaldo-{stamp}-{}",path_name(&path)));
        let result=(||->Result<(),String>{
            std::fs::OpenOptions::new().create_new(true).write(true).open(&temp).map_err(|e|e.to_string())?;
            decode::encode(&temp,im,&ext)?;
            let mut original=std::fs::File::open(&path).map_err(|e|e.to_string())?;let mut copy=std::fs::OpenOptions::new().create_new(true).write(true).open(&backup).map_err(|e|e.to_string())?;std::io::copy(&mut original,&mut copy).map_err(|e|e.to_string())?;copy.sync_all().map_err(|e|e.to_string())?;drop(copy);drop(original);
            std::fs::rename(&temp,&path).map_err(|e|e.to_string())?;Ok(())
        })();
        if result.is_err(){let _=std::fs::remove_file(&temp);}
        match result{Ok(())=>{self.dirty=false;self.turns=0;self.undo.clear();self.redo.clear();self.status=format!("Guardado. Respaldo: {}",path_name(&backup))},Err(e)=>self.status=format!("No se pudo guardar el original: {e}")};self.redraw();
    }
    fn simple_action(&mut self,a:Action){match a{
        Action::Prev=>self.navigate(false),Action::Next=>self.navigate(true),
        Action::Fit=>{self.fit=true;self.pan=(0,0);self.redraw()},
        Action::Actual=>self.actual(),Action::Minus=>self.zoom_by(0.8),Action::Plus=>self.zoom_by(1.25),
        Action::Rotate if !self.editing=>{if let Some(im)=self.image.as_mut(){im.rotate_clockwise();self.turns=(self.turns+1)%4;self.pan=(0,0);self.touch()}},
        Action::Edit=>{if self.editing{self.exit_editor()}else{self.enter_editor()}},
        Action::Info=>{if !self.editing{self.info=!self.info;self.pan=(0,0);self.redraw()}},
        Action::Engine=>{self.gpu=!self.gpu;if !self.gpu{self.renderer=Some(d2d::Renderer::new(self.canvas));self.engine="GDI"}self.redraw()},
        Action::Sort=>{self.descending=!self.descending;self.files.reverse();self.page=0;self.refresh_thumbs()},
        Action::Gallery=>{if self.gallery{if !self.files.is_empty(){self.open_index(self.index.min(self.files.len()-1))}else{self.gallery=false;unsafe{ShowWindow(self.search_box,0);}self.redraw()}}else{self.show_gallery()}},
        Action::Crop|Action::AdjustTab|Action::Filters|Action::Pen=>{if self.editing{self.editor_tab(a)}},
        Action::Apply=>self.apply_crop(),Action::Undo=>self.undo_edit(),Action::Redo=>self.redo_edit(),Action::Reset=>self.reset_edit(),
        Action::CancelCrop=>{self.ratio=Ratio::Free;self.begin_crop()},
        Action::RatioFree=>self.set_ratio(Ratio::Free),Action::RatioSquare=>self.set_ratio(Ratio::Square),Action::Ratio43=>self.set_ratio(Ratio::FourThree),Action::Ratio32=>self.set_ratio(Ratio::ThreeTwo),Action::Ratio169=>self.set_ratio(Ratio::Wide),Action::Ratio916=>self.set_ratio(Ratio::Portrait),
        Action::ApplyAdjust=>self.apply_tuning(),Action::CancelAdjust=>{self.clear_adjust();self.touch()},
        Action::FilterNeutral|Action::FilterVivid|Action::FilterWarm|Action::FilterCool|Action::FilterMono|Action::FilterFade=>{let n=match a{Action::FilterVivid=>1,Action::FilterWarm=>2,Action::FilterCool=>3,Action::FilterMono=>4,Action::FilterFade=>5,_=>0};self.tuning=Adjustments::preset(n);self.update_adjust_preview();},
        Action::Straighten=>self.apply_straighten(),Action::Compare=>{self.compare=!self.compare;self.touch()},
        Action::Filmstrip=>self.toggle_filmstrip(),
        Action::PenRed=>{self.pen_color=[70,75,245,255];self.redraw()},Action::PenWhite=>{self.pen_color=[255,255,255,255];self.redraw()},Action::PenTeal=>{self.pen_color=[193,213,99,255];self.redraw()},Action::PenThin=>{self.pen_thick=false;self.redraw()},Action::PenThick=>{self.pen_thick=true;self.redraw()},
        Action::Slide=>{if self.gallery||self.editing||self.files.len()<2{return}self.slideshow=!self.slideshow;unsafe{if self.slideshow{SetTimer(self.hwnd,1,3000,ptr::null_mut());}else{KillTimer(self.hwnd,1);}}self.redraw()},
        Action::Rotate|Action::RotateLeft|Action::Flip|Action::FlipV|Action::LightUp|Action::LightDown|Action::Contrast|Action::ContrastDown|Action::Sat|Action::SatDown|Action::Gray|Action::Half=>self.edit(a),
        _=>{}
    }}


    fn viewer_buttons(&self,r:Rect)->Vec<Button>{
        let has=self.image.is_some()&&!self.loading;let count=has&&self.files.len()>1;let mut v=Vec::new();
        let mut add=|x:i32,y:i32,w:i32,h:i32,label,action,on,enabled|v.push(Button{rect:Rect::new(x,y,x+w,y+h),label,action,on,enabled});
        let y=7;let x=r.right-402;
        add(104,y,36,36,"Abrir foto",Action::Open,false,true);add(143,y,36,36,"Abrir carpeta",Action::Folder,false,true);
        add(182,y,36,36,"Galería",Action::Gallery,false,true);add(221,y,36,36,"Tira de fotos",Action::Filmstrip,self.filmstrip,has);
        add(x,y,37,36,"Girar",Action::Rotate,false,has);add(x+40,y,37,36,"Copiar imagen",Action::CopyImage,false,has);
        add(x+80,y,37,36,"Información",Action::Info,self.info,has);
        add(x+124,y,82,36,"Editar",Action::Edit,false,has);add(x+210,y,36,36,"Más opciones",Action::More,false,true);
        let by=r.bottom-VIEW_BOTTOM+5;let center=self.viewer_nav_center(r);
        add(center-96,by,34,36,"Anterior",Action::Prev,false,count);add(center+22,by,34,36,"Siguiente",Action::Next,false,count);
        add(center+60,by,34,36,"Presentación",Action::Slide,self.slideshow,count);
        add(r.right-344,by,36,36,"Ajustar a ventana",Action::Fit,self.fit&&has,has);
        add(r.right-304,by,58,36,"Tamaño real",Action::Actual,false,has);
        add(r.right-240,by,34,36,"Alejar",Action::Minus,false,has);add(r.right-88,by,34,36,"Ampliar",Action::Plus,false,has);
        add(r.right-50,by,36,36,"Pantalla completa",Action::Full,false,has);
        v.extend(self.caption_buttons(r));v
    }
    fn caption_buttons(&self,r:Rect)->Vec<Button>{
        let maximized=unsafe{!self.hwnd.is_null()&&IsZoomed(self.hwnd)!=0};
        [(Action::Minimize,"Minimizar",false),(Action::Maximize,if maximized{"Restaurar"}else{"Maximizar"},maximized),(Action::Close,"Cerrar",false)].into_iter().enumerate().map(|(i,(action,label,on))|{let x=r.right-145+i as i32*46;Button{rect:Rect::new(x,5,x+44,45),label,action,on,enabled:true}}).collect()
    }
    fn viewer_nav_center(&self,r:Rect)->i32{(r.right/2).min(r.right-448)}
    fn zoom_slider(&self,r:Rect)->Rect{Rect::new(r.right-200,r.bottom-VIEW_BOTTOM+8,r.right-92,r.bottom-8)}
    fn zoom_track_fraction(&self)->f64{zoom_fraction(self.scale(self.canvas_rect()))}
    fn slider_set(&mut self,r:Rect,x:i32){if !self.viewer_mode()||self.image.is_none()||self.loading{return}let track=self.zoom_slider(r);let f=((x-track.left)as f64/track.width().max(1)as f64).clamp(0.0,1.0);let target=zoom_from_fraction(f);let current=self.scale(self.canvas_rect());if current>0.0{self.zoom_at(target/current,None);}}
    unsafe fn paint_viewer(&self,dc:Hdc,r:Rect){
        let top=Rect::new(0,0,r.right,VIEW_TOP);let bottom=Rect::new(0,r.bottom-VIEW_BOTTOM,r.right,r.bottom);
        fill(dc,top,BACK);fill(dc,bottom,SURFACE);fill(dc,Rect::new(0,bottom.top,r.right,bottom.top+1),BORDER);
        draw_brand(dc,14,12,26);
        label(dc,"Rvisor",Rect::new(46,0,100,VIEW_TOP),FORE,15,600,0);
        let name=self.current().map(path_name).unwrap_or_else(||"Visor de imágenes".into());
        label(dc,&name,Rect::new(268,0,(r.right-414).max(270),VIEW_TOP),FORE,14,400,1);
        for b in self.viewer_buttons(r){draw_viewer_button(dc,&b,self.hover,((self.scale(self.canvas_rect())*100.0).round()as i32).max(1));}
        let center=self.viewer_nav_center(r);let count=if self.files.is_empty(){"-".into()}else{format!("{} de {}",self.index+1,self.files.len())};
        label(dc,&count,Rect::new(center-58,bottom.top,center+18,bottom.bottom),MUTED,13,400,1);
        let reserve=(center-102).max(80);
        if let Some(im)=self.image.as_ref(){
            let format=self.current().and_then(Path::extension).map(|e|e.to_string_lossy().to_uppercase()).unwrap_or_else(||"IMG".into());
            let size=self.file_len.map(|n|if n>=1_000_000{format!("{:.1} MB",n as f64/1_000_000.0)}else{format!("{:.0} KB",n as f64/1000.0)}).unwrap_or("-".into());
            let meta=format!("{}  ·  {} × {}  ·  {}",format,im.original_width,im.original_height,size);
            let help=self.hover.map(action_hint).filter(|s|!s.is_empty()).or_else(||(!self.status.is_empty()).then_some(self.status.as_str()));
            label(dc,help.unwrap_or(&meta),Rect::new(18,bottom.top,reserve,bottom.bottom),MUTED,13,400,0);
        }else{label(dc,if self.loading{"Cargando imagen…"}else{"Sin imagen"},Rect::new(18,bottom.top,reserve,bottom.bottom),MUTED,13,400,0);}
        if self.image.is_some()&&!self.loading{
            let track=self.zoom_slider(r);let y=track.top+track.height()/2;let x=track.left+(track.width()as f64*self.zoom_track_fraction()).round()as i32;
            rounded(dc,Rect::new(track.left,y-2,track.right,y+2),BORDER,BORDER,4);
            if x>track.left{rounded(dc,Rect::new(track.left,y-2,x,y+2),ACCENT,ACCENT,4);}
            rounded(dc,Rect::new(x-5,y-5,x+6,y+6),ACCENT,ACCENT,11);
        }else{let track=self.zoom_slider(r);let y=track.top+track.height()/2;rounded(dc,Rect::new(track.left,y-2,track.right,y+2),BORDER,BORDER,4);}
        fill(dc,Rect::new(r.right-352,bottom.top+10,r.right-351,bottom.bottom-10),BORDER);
        if self.filmstrip{
            let band=Rect::new(0,bottom.top-FILM_HEIGHT,r.right,bottom.top);
            fill(dc,band,SURFACE);fill(dc,Rect::new(0,band.top,r.right,band.top+1),BORDER);
            for (i,tile) in self.film_tiles(r){
                let selected=i==self.index;rounded(dc,tile,CONTROL,if selected{ACCENT}else{CONTROL},9);
                let inner=Rect::new(tile.left+4,tile.top+4,tile.right-4,tile.bottom-4);
                if let Some(Ok(im))=self.thumbs.get(&i){let f=(inner.width()as f64/im.width.max(1)as f64).min(inner.height()as f64/im.height.max(1)as f64);let w=(im.width as f64*f).round()as i32;let h=(im.height as f64*f).round()as i32;let(x,y)=(inner.left+(inner.width()-w)/2,inner.top+(inner.height()-h)/2);draw_image(dc,im,Rect::new(x,y,x+w,y+h));}else{label(dc,"…",inner,MUTED,15,400,1);}
            }
        }
    }

    fn straighten_slider(&self,r:Rect)->Rect{let x=(r.right-690)/2;Rect::new(x+137,r.bottom-CROP_BOTTOM+53,x+420,r.bottom-CROP_BOTTOM+80)}
    fn set_straighten_slider(&mut self,r:Rect,x:i32){let t=self.straighten_slider(r);self.straighten_angle=(((x-t.left)as f64/t.width().max(1)as f64).clamp(0.0,1.0)*90.0-45.0).round()as i32;self.redraw();}
    fn editor_buttons(&self,r:Rect)->Vec<Button>{
        let mut v=Vec::new();let has=self.image.is_some()&&!self.loading;
        let mut add=|x:i32,y:i32,w:i32,h:i32,label,action,on,enabled|v.push(Button{rect:Rect::new(x,y,x+w,y+h),label,action,on,enabled});
        add(12,7,89,36,"‹ Volver",Action::Edit,false,true);
        add(r.right-438,7,137,36,"Guardar copia",Action::Save,true,has);
        add(r.right-296,7,137,36,"Guardar original",Action::SaveOriginal,false,has&&self.has_changes());
        add(14,54,35,32,"−",Action::Minus,false,has);add(53,54,35,32,"+",Action::Plus,false,has);
        add(94,54,68,32,"Ajustar",Action::Fit,self.fit&&has,has);add(166,54,62,32,"100 %",Action::Actual,!self.fit&&self.zoom==1.0,has);
        add(243,54,78,32,"Deshacer",Action::Undo,false,!self.undo.is_empty()||!self.tuning.is_neutral());add(325,54,76,32,"Rehacer",Action::Redo,false,!self.redo.is_empty());
        add(405,54,103,32,"Restablecer",Action::Reset,false,has);
        let x=r.right-446;
        for (k,(name,action,on)) in [("Recorte",Action::Crop,self.crop),("Luz y color",Action::AdjustTab,!self.crop&&!self.filters&&!self.pen),("Filtros",Action::Filters,self.filters),("Dibujo",Action::Pen,self.pen)].into_iter().enumerate(){add(x+k as i32*108,54,103,32,name,action,on,has);}
        if self.crop{
            let x=(r.right-906)/2;let y=r.bottom-CROP_BOTTOM+9;
            add(x,y,40,34,"↶",Action::RotateLeft,false,has);add(x+44,y,40,34,"↷",Action::Rotate,false,has);
            add(x+92,y,40,34,"↔",Action::Flip,false,has);add(x+136,y,40,34,"↕",Action::FlipV,false,has);
            for (i,(name,action,ratio)) in [("Libre",Action::RatioFree,Ratio::Free),("1:1",Action::RatioSquare,Ratio::Square),("4:3",Action::Ratio43,Ratio::FourThree),("3:2",Action::Ratio32,Ratio::ThreeTwo),("16:9",Action::Ratio169,Ratio::Wide),("9:16",Action::Ratio916,Ratio::Portrait)].into_iter().enumerate(){add(x+194+i as i32*65,y,61,34,name,action,self.ratio==ratio,has);}
            add(x+598,y,149,34,"Aplicar recorte",Action::Apply,true,has&&self.pending_crop());add(x+751,y,155,34,"Restablecer marco",Action::CancelCrop,false,has);
            let xx=(r.right-690)/2;add(xx+433,y+43,128,32,"Aplicar ángulo",Action::Straighten,false,has&&self.straighten_angle!=0);
        }
        v.extend(self.caption_buttons(r));v
    }
    unsafe fn paint_editor_chrome(&self,dc:Hdc,r:Rect){
        fill(dc,Rect::new(0,0,r.right,EDIT_TOP),BACK);
        let name=self.current().map(path_name).unwrap_or_else(||"Edición".into());
        label(dc,&name,Rect::new(116,0,r.right-455,50),FORE,15,400,0);
        fill(dc,Rect::new(14,48,r.right-14,49),BORDER);
        fill(dc,Rect::new(0,r.bottom-if self.crop{CROP_BOTTOM}else{BOTTOM},r.right,r.bottom),SURFACE);
        for b in self.editor_buttons(r){draw_button(dc,&b,self.hover);}
        if self.crop{
            let t=self.straighten_slider(r);let y=t.top+t.height()/2;let x=t.left+(((self.straighten_angle+45)as f64/90.0)*t.width()as f64).round()as i32;
            label(dc,&format!("Enderezar  {:+}°",self.straighten_angle),Rect::new(t.left-137,t.top,t.left-6,t.bottom),FORE,14,400,0);
            rounded(dc,Rect::new(t.left,y-2,t.right,y+2),BORDER,BORDER,4);
            let center=(t.left+t.right)/2;fill(dc,Rect::new(center,y-5,center+1,y+5),MUTED);rounded(dc,Rect::new(x-6,y-6,x+7,y+7),ACCENT,ACCENT,12);
            let dims=self.selection.map(|c|format!("{} × {} px",c.w,c.h)).unwrap_or_default();label(dc,&dims,Rect::new(t.right+148,t.top,r.right-18,t.bottom),MUTED,13,400,0);
        }
        let foot=Rect::new(18,r.bottom-27,r.right-18,r.bottom);let status=if self.has_changes(){"Cambios sin guardar"}else{"Edición"};
        label(dc,status,Rect::new(foot.left,foot.top,r.right/3,foot.bottom),if self.has_changes(){ACCENT}else{MUTED},12,400,0);
        label(dc,&self.status,Rect::new(r.right/3,foot.top,foot.right,foot.bottom),MUTED,12,400,2);
    }
    fn buttons(&self,r:Rect)->Vec<Button>{
        if self.fullscreen{return Vec::new()}
        if self.viewer_mode(){return self.viewer_buttons(r)}
        if self.editing{return self.editor_buttons(r)}
        let has=self.image.is_some()&&!self.loading;
        let mut v=Vec::new();
        let mut add=|x:i32,y:i32,w:i32,h:i32,label,action,on,enabled|v.push(Button{rect:Rect::new(x,y,x+w,y+h),label,action,on,enabled});
        add(126,12,94,36,"Abrir foto",Action::Open,false,true);
        add(226,12,96,36,"Carpeta",Action::Folder,false,true);
        add(334,12,101,36,if self.gallery{"Visor"}else{"Galería"},Action::Gallery,self.gallery,true);
        if !self.gallery {
            add(441,12,if self.editing{110}else{100},36,if self.editing{"Salir edición"}else{"Editar"},Action::Edit,self.editing,has);
            if self.editing{add(r.right-450,12,132,36,"Guardar original",Action::SaveOriginal,false,has&&self.dirty&&!self.crop);add(r.right-312,12,148,36,"Guardar copia",Action::Save,true,has&&!self.crop)}
            else{add(r.right-115,12,99,36,"Información",Action::Info,self.info,has)}
        }
        if self.gallery{
            add(18,66,42,30,"‹",Action::Prev,false,self.page_count()>1);add(64,66,42,30,"›",Action::Next,false,self.page_count()>1);
            add(118,66,118,30,if self.descending{"Orden Z–A"}else{"Orden A–Z"},Action::Sort,false,true);
        }else{
            let count=!self.editing&&self.files.len()>1;
            add(18,66,40,30,"‹",Action::Prev,false,count);add(62,66,40,30,"›",Action::Next,false,count);
            add(194,66,40,30,"−",Action::Minus,false,has);add(238,66,40,30,"+",Action::Plus,false,has);
            add(282,66,90,30,"Ajustar",Action::Fit,self.fit&&has,has);add(376,66,66,30,"100 %",Action::Actual,!self.fit&&self.zoom==1.0,has);
            if self.editing{
                add(462,66,94,30,"Deshacer",Action::Undo,false,!self.undo.is_empty());add(560,66,87,30,"Rehacer",Action::Redo,false,!self.redo.is_empty());add(651,66,106,30,"Restablecer",Action::Reset,false,has);
            }else{
                add(462,66,72,30,"Girar",Action::Rotate,false,has);add(546,66,112,30,"Presentación",Action::Slide,self.slideshow,count);
                add(r.right-209,66,106,30,"Pantalla",Action::Full,false,has);add(r.right-99,66,83,30,if self.gpu{"GPU"}else{"Ligero"},Action::Engine,self.gpu,true);
            }
        }v.extend(self.caption_buttons(r));v
    }
    fn adjust_track(&self,r:Rect,i:usize)->Rect{
        let x=r.right-SIDE+18;let y=62+i as i32*66;Rect::new(x,y+22,r.right-18,y+45)
    }
    fn update_adjust_slider(&mut self,r:Rect,i:usize,x:i32){
        if i>=5||self.crop||self.pen||self.filters||!self.editing{return}
        let t=self.adjust_track(r,i);let v=(((x-t.left)as f64/t.width().max(1)as f64).clamp(0.0,1.0)*200.0-100.0).round()as i32;
        if self.tuning.0[i]!=v{self.tuning.0[i]=v;self.update_adjust_preview();}
    }
    fn side_buttons(&self,r:Rect)->Vec<Button>{
        if self.fullscreen{return Vec::new()}
        if self.info&&!self.editing{let x=r.right-SIDE+16;let mut v=Vec::new();for (y,label,action)in [(414,"Copiar imagen",Action::CopyImage),(456,"Copiar ruta",Action::CopyPath),(498,"Abrir ubicación",Action::Reveal)]{v.push(Button{rect:Rect::new(x,y,r.right-16,y+34),label,action,on:false,enabled:self.image.is_some()});}return v}
        if !self.editing||self.crop{return Vec::new()}
        let x=r.right-SIDE+16;let w=SIDE-32;let half=(w-8)/2;let mut v=Vec::new();
        let mut add=|x:i32,y:i32,w:i32,h:i32,label,action,on,enabled|v.push(Button{rect:Rect::new(x,y,x+w,y+h),label,action,on,enabled});
        if self.pen{
            let third=(w-12)/3;
            add(x,85,third,36,"Rojo",Action::PenRed,self.pen_color==[70,75,245,255],true);add(x+third+6,85,third,36,"Blanco",Action::PenWhite,self.pen_color==[255;4],true);add(x+(third+6)*2,85,third,36,"Menta",Action::PenTeal,self.pen_color==[193,213,99,255],true);
            add(x,163,half,36,"Fino",Action::PenThin,!self.pen_thick,true);add(x+half+8,163,half,36,"Grueso",Action::PenThick,self.pen_thick,true);
        }else if self.filters{
            for(i,(name,action))in [("Original",Action::FilterNeutral),("Vivo",Action::FilterVivid),("Cálido",Action::FilterWarm),("Frío",Action::FilterCool),("Monocromo",Action::FilterMono),("Suave",Action::FilterFade)].into_iter().enumerate(){
                add(x+(i%2)as i32*(half+8),64+(i/2)as i32*52,half,44,name,action,self.tuning==Adjustments::preset(i),true);
            }
            let y=(r.bottom-130).max(240);
            add(x,y,w,35,if self.compare{"Ver ajustes"}else{"Comparar original"},Action::Compare,self.compare,!self.tuning.is_neutral());add(x,y+43,half,36,"Aplicar filtro",Action::ApplyAdjust,true,!self.tuning.is_neutral());add(x+half+8,y+43,half,36,"Cancelar",Action::CancelAdjust,false,!self.tuning.is_neutral());
        }else{
            add(x,397,w,34,"Cambiar tamaño…",Action::ResizeCustom,false,true);
            let y=(r.bottom-112).max(436);
            add(x,y,w,33,if self.compare{"Ver ajustes"}else{"Comparar original"},Action::Compare,self.compare,!self.tuning.is_neutral());
            add(x,y+40,half,36,"Aplicar ajustes",Action::ApplyAdjust,true,!self.tuning.is_neutral());add(x+half+8,y+40,half,36,"Reiniciar",Action::CancelAdjust,false,!self.tuning.is_neutral());
        }v
    }
    fn tiles(&self,r:Rect)->Vec<(usize,Rect)>{
        let gap=18;let start=60;let cw=((r.width()-5*gap)/4).max(1);let ch=((r.height()-start-4*gap)/3).max(1);
        self.filtered().into_iter().skip(self.page*PAGE).take(PAGE).enumerate().map(|(n,i)|{
            let x=gap+(n%4)as i32*(cw+gap);let y=start+gap+(n/4)as i32*(ch+gap);
            (i,Rect::new(x,y,x+cw,y+ch))
        }).collect()
    }
    unsafe fn paint_ui(&self,dc:Hdc,r:Rect){
        if self.fullscreen{return}
        if self.viewer_mode(){self.paint_viewer(dc,r);return}
        if self.editing{self.paint_editor_chrome(dc,r);return}
        fill(dc,Rect::new(0,0,r.right,TOP),SURFACE);
        draw_brand(dc,18,11,34);
        label(dc,"Rvisor",Rect::new(56,8,121,49),FORE,20,700,0);
        fill(dc,Rect::new(18,58,r.right-18,59),BORDER);fill(dc,Rect::new(0,TOP-1,r.right,TOP),BORDER);
        for b in self.buttons(r){draw_button(dc,&b,self.hover)}
        if self.gallery{
            let text=format!("{} imágenes  ·  Página {} de {}",self.filtered().len(),self.page+1,self.page_count());
            label(dc,&text,Rect::new(252,65,r.right-18,97),MUTED,13,400,0);
        }else{
            let count=if self.files.is_empty(){"—".into()}else{format!("{} / {}",self.index+1,self.files.len())};
            label(dc,&count,Rect::new(108,66,186,96),MUTED,13,500,1);
            if self.editing{label(dc,if self.dirty{"Cambios sin guardar"}else{"Edición"},Rect::new(767,65,r.right-18,98),if self.dirty{ACCENT}else{MUTED},13,500,2);}
        }
        let bottom=Rect::new(0,(r.bottom-BOTTOM).max(TOP),r.right,r.bottom);fill(dc,bottom,SURFACE);fill(dc,Rect::new(0,bottom.top,r.right,bottom.top+1),BORDER);
        let name=if self.gallery{self.folder.as_ref().map_or_else(||"Galería".into(),|p|p.display().to_string())}else{self.current().map(path_name).unwrap_or_else(||"Sin imagen".into())};
        label(dc,&name,Rect::new(18,bottom.top,r.right/3,bottom.bottom),FORE,12,500,0);
        let detail=if !self.status.is_empty(){self.status.clone()}else if self.gallery{format!("{} archivos de imagen",self.files.len())}
            else if let Some(im)=self.image.as_ref(){format!("{} × {}    ·    {} %    ·    {}{}",im.original_width,im.original_height,(self.scale(self.canvas_rect())*100.0).round()as i32,self.engine,if !im.is_full(){"    ·    Vista optimizada"}else{""})}
            else if self.loading{"Cargando…".into()}else{"Ctrl + O para abrir".into()};
        label(dc,&detail,Rect::new(r.right/3,bottom.top,r.right-18,bottom.bottom),MUTED,12,400,2);
    }


    unsafe fn paint_chrome(&mut self,dc:Hdc,r:Rect){
        if self.fullscreen{return}
        let (top,bottom)=self.chrome_heights();
        let inset=self.frame_inset();
        if inset>0{fill(dc,Rect::new(0,top,inset,r.bottom-bottom),BACK);fill(dc,Rect::new(r.right-inset,top,r.right,r.bottom-bottom),BACK);}
        if let Some(buf)=self.ui_buffer.ensure(dc,r.width(),r.height()){
            self.paint_ui(buf,r);
            self.ui_buffer.present(dc,Rect::new(0,0,r.right,top.min(r.bottom)));
            self.ui_buffer.present(dc,Rect::new(0,(r.bottom-bottom).max(top),r.right,r.bottom));
        }else{self.paint_ui(dc,r)}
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
        if self.fast_interaction||self.drag.is_some()||self.crop_gesture.is_some()||self.adjust_drag.is_some(){return None}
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
                rendered=renderer.draw(im,texture_id,r.width().max(0)as u32,r.height().max(0)as u32,d2d::RectF{left:target.left as f32,top:target.top as f32,right:target.right as f32,bottom:target.bottom as f32});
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
        fill(dc,r,BACK);
        if self.gallery{
            let title=self.folder.as_ref().and_then(|p|p.file_name()).map(|p|p.to_string_lossy().into_owned()).unwrap_or_else(||"Galería".into());
            label(dc,&title,Rect::new(22,10,r.right-22,44),FORE,24,650,0);
            label(dc,&format!("{} imágenes",self.filtered().len()),Rect::new(22,43,r.right-22,65),MUTED,13,400,0);
            let tiles=self.tiles(r);
            if tiles.is_empty(){label(dc,"No hay imágenes para mostrar",Rect::new(20,r.height()/2-35,r.right-20,r.height()/2+5),FORE,24,600,1);label(dc,"Abre una carpeta o cambia la búsqueda.",Rect::new(20,r.height()/2+7,r.right-20,r.height()/2+39),MUTED,15,400,1);}
            for(index,tile)in tiles{
                rounded(dc,tile,SURFACE,if index==self.index{ACCENT_DARK}else{BORDER},10);
                let image_area=Rect::new(tile.left+8,tile.top+8,tile.right-8,tile.bottom-37);fill(dc,image_area,BACK);
                if let Some(Ok(im))=self.thumbs.get(&index){
                    let f=(image_area.width().max(1)as f64/im.width as f64).min(image_area.height().max(1)as f64/im.height as f64);
                    let w=(im.width as f64*f)as i32;let h=(im.height as f64*f)as i32;let x=image_area.left+(image_area.width()-w)/2;let y=image_area.top+(image_area.height()-h)/2;
                    draw_image(dc,im,Rect::new(x,y,x+w,y+h));
                }else{label(dc,if self.thumbs.contains_key(&index){"Sin vista previa"}else{"Cargando…"},image_area,MUTED,13,400,1)}
                label(dc,&path_name(&self.files[index]),Rect::new(tile.left+12,tile.bottom-34,tile.right-12,tile.bottom-5),FORE,13,500,0);
            }return
        }
        let area=self.view_area(r);let dest=self.dest(r);let key=self.prepare_quality(r);
        if let Some(im)=if self.compare{self.image.as_ref()}else{self.adjust_preview.as_ref().or(self.image.as_ref())}{
            let saved=SaveDC(dc);IntersectClipRect(dc,area.left,area.top,area.right,area.bottom);
            if let Some(frame)=key.and_then(|key|self.quality_frame.as_ref().filter(|f|f.key==key)){
                draw_pixels(dc,&frame.image,&frame.image.pixels,frame.key.rect(),false);
            }else{
                let pixels=self.display_copy.as_deref().unwrap_or(&im.pixels);
                draw_pixels(dc,im,pixels,dest,self.fast_interaction||self.drag.is_some()||self.crop_gesture.is_some());
            }
            if self.crop{if let Some(c)=self.selection{draw_crop(dc,crop::to_screen(c,dest,im.width,im.height),dest);}}
            if saved!=0{RestoreDC(dc,saved);}
        }else{
            let center=area.height()/2;let title=if self.loading{"Abriendo imagen…"}else if self.status.is_empty(){"Abre una fotografía"}else{"No se pudo abrir"};
            rounded(dc,Rect::new(area.width()/2-28,center-98,area.width()/2+28,center-42),CONTROL,BORDER,16);
            label_font(dc,"\u{E91B}",Rect::new(area.width()/2-28,center-98,area.width()/2+28,center-42),ACCENT,27,400,1,"Segoe MDL2 Assets");
            label(dc,title,Rect::new(18,center-34,area.right-18,center+6),FORE,26,600,1);
            let tip=if self.loading{"Un momento…"}else if self.status.is_empty(){"Arrastra una imagen aquí o usa Abrir foto."}else{&self.status};
            label(dc,tip,Rect::new(18,center+9,area.right-18,center+40),MUTED,15,400,1);
        }
        if self.editing&&!self.crop&&!self.fullscreen{self.paint_editor(dc,r);}
        else if self.info&&!self.fullscreen{self.paint_info(dc,r);}
    }
    unsafe fn paint_editor(&self,dc:Hdc,r:Rect){
        let left=r.right-SIDE;fill(dc,Rect::new(left,0,r.right,r.bottom),SURFACE);fill(dc,Rect::new(left,0,left+1,r.bottom),BORDER);
        let x=left+18;let end=r.right-18;
        let title=if self.pen{"Dibujo"}else if self.filters{"Filtros"}else{"Luz y color"};
        label(dc,title,Rect::new(x,12,end,46),FORE,22,600,0);
        if self.pen{
            section(dc,"Color",x,56,end);section(dc,"Grosor",x,133,end);
            label(dc,"Puedes deshacer cada trazo.",Rect::new(x,218,end,247),MUTED,13,400,0);
        }else if self.filters{
            label(dc,"Previsualización local",Rect::new(x,225,end,252),MUTED,13,400,0);
        }else{
            for (i,name) in adjustments::LABELS.iter().enumerate(){
                let t=self.adjust_track(r,i);let value=self.tuning.0[i];let y=t.top+t.height()/2;
                label(dc,name,Rect::new(t.left,t.top-22,t.right-51,t.top),FORE,14,400,0);
                label(dc,&format!("{:+}",value),Rect::new(t.right-51,t.top-22,t.right,t.top),if value!=0{ACCENT}else{MUTED},13,400,2);
                rounded(dc,Rect::new(t.left,y-2,t.right,y+2),BORDER,BORDER,4);
                let center=(t.left+t.right)/2;let px=t.left+(((value+100)as f64/200.0)*t.width()as f64).round()as i32;
                if px!=center{rounded(dc,Rect::new(px.min(center),y-2,px.max(center),y+2),ACCENT,ACCENT,4);}
                rounded(dc,Rect::new(px-6,y-6,px+7,y+7),ACCENT,ACCENT,13);
            }
        }
        for b in self.side_buttons(r){draw_button(dc,&b,self.hover);}
    }
    unsafe fn paint_info(&self,dc:Hdc,r:Rect){
        let x=r.right-SIDE;fill(dc,Rect::new(x,0,r.right,r.bottom),SURFACE);fill(dc,Rect::new(x,0,x+1,r.bottom),BORDER);
        let left=x+18;let right=r.right-18;
        label(dc,"Información",Rect::new(left,10,right,46),FORE,23,650,0);
        let Some(im)=self.image.as_ref()else{return};
        let file=self.current().map(path_name).unwrap_or_default();let size=self.current().and_then(|p|std::fs::metadata(p).ok()).map_or("—".into(),|m|format!("{:.2} MB",m.len()as f64/1_000_000.0));
        let format=self.current().and_then(Path::extension).unwrap_or_default().to_string_lossy().to_uppercase();
        let rows=[("Archivo",file),("Dimensiones",format!("{} × {} px",im.original_width,im.original_height)),("Tamaño",size),("Formato",format),("Vista actual",format!("{} × {} px",im.width,im.height)),("Fecha de captura",im.capture_date.clone().unwrap_or("No disponible".into()))];
        for (i,(k,v))in rows.iter().enumerate(){let y=54+i as i32*58;label(dc,k,Rect::new(left,y,right,y+21),MUTED,12,500,0);label(dc,v,Rect::new(left,y+21,right,y+45),FORE,14,500,0);fill(dc,Rect::new(left,y+50,right,y+51),BORDER);}
        for b in self.side_buttons(r){draw_button(dc,&b,self.hover);}
    }

}


fn zoom_fraction(scale:f64)->f64{((scale.clamp(0.03,8.0)/0.03).ln()/(8.0f64/0.03).ln()).clamp(0.0,1.0)}
fn zoom_from_fraction(f:f64)->f64{0.03*(8.0f64/0.03).powf(f.clamp(0.0,1.0))}
fn action_hint(a:Action)->&'static str{match a{
    Action::Open=>"Abrir foto · Ctrl+O",Action::Folder=>"Abrir carpeta",Action::Gallery=>"Galería de la carpeta",Action::Rotate=>"Girar a la derecha · R",Action::CopyImage=>"Copiar imagen · Ctrl+C",Action::Info=>"Información · I",Action::Edit=>"Editar fotografía",Action::More=>"Más opciones",Action::Filmstrip=>"Tira de fotos · F",Action::Prev=>"Imagen anterior · ←",Action::Next=>"Imagen siguiente · →",Action::Slide=>"Iniciar o detener presentación",Action::Fit=>"Ajustar a la ventana · F",Action::Actual=>"Ver al tamaño real · 1",Action::Minus=>"Reducir zoom",Action::Plus=>"Aumentar zoom",Action::Full=>"Pantalla completa · F11",_=>""}}
unsafe fn draw_brand(dc:Hdc,x:i32,y:i32,size:i32){
    let h=LoadIconW(GetModuleHandleW(ptr::null()),1usize as *const u16);
    if h.is_null()||DrawIconEx(dc,x,y,h,size,size,0,ptr::null_mut(),3)==0{
        rounded(dc,Rect::new(x,y,x+size,y+size),CONTROL,BORDER,10);label(dc,"R",Rect::new(x,y,x+size,y+size),ACCENT,24,800,1)
    }
}
unsafe fn viewer_glyph(dc:Hdc,a:Action,cx:i32,cy:i32,color:u32){
    let x=cx-11;let y=cy-11;let pen=CreatePen(0,2,color);if pen.is_null(){return}let old=SelectObject(dc,pen);
    let null_brush=GetStockObject(5);let old_brush=SelectObject(dc,null_brush);
    let path=|pts:&[(i32,i32)]|{if let Some((first,rest))=pts.split_first(){MoveToEx(dc,x+first.0,y+first.1,ptr::null_mut());for &(px,py) in rest{LineTo(dc,x+px,y+py);}}};
    let rect=|l:i32,t:i32,r:i32,b:i32|{Rectangle(dc,x+l,y+t,x+r,y+b);};
    match a {
        Action::Open=>{path(&[(5,2),(14,2),(18,6),(18,12),(21,12)]);path(&[(14,2),(14,7),(18,7)]);path(&[(5,2),(5,19),(14,19)]);path(&[(12,15),(21,15)]);path(&[(17,11),(21,15),(17,19)]);}
        Action::Folder=>{path(&[(2,6),(2,19),(20,19),(20,7),(11,7),(8,4),(2,4),(2,6)]);path(&[(2,9),(20,9)]);}
        Action::Gallery=>{for (l,t)in [(3,3),(12,3),(3,12),(12,12)]{rect(l,t,l+7,t+7);}} Action::Filmstrip=>{rect(2,4,20,18);for x0 in [7,14]{path(&[(x0,5),(x0,18)]);}}
        Action::Rotate=>{path(&[(17,5),(12,3),(7,4),(3,8),(3,13),(6,17),(12,19),(17,17),(19,13)]);path(&[(17,1),(17,6),(12,6)]);}
        Action::CopyImage=>{path(&[(6,6),(6,3),(19,3),(19,16),(16,16)]);rect(3,6,16,19);}
        Action::Info=>{Ellipse(dc,x+3,y+3,x+20,y+20);path(&[(11,10),(11,16)]);fill(dc,Rect::new(x+10,y+7,x+12,y+9),color);}
        Action::Edit=>{path(&[(4,18),(5,13),(15,3),(19,7),(9,17),(4,18)]);path(&[(13,5),(17,9)]);path(&[(4,21),(20,21)]);}
        Action::More=>{for dx in [5,11,17]{rounded(dc,Rect::new(x+dx-1,y+10,x+dx+2,y+13),color,color,3);}}
        Action::Prev=>{path(&[(14,4),(7,11),(14,18)]);}
        Action::Next=>{path(&[(8,4),(15,11),(8,18)]);}
        Action::Slide=>{path(&[(7,4),(18,11),(7,18),(7,4)]);}
        Action::Fit=>{rect(3,5,20,17);path(&[(6,8),(9,8),(9,10)]);path(&[(17,14),(14,14),(14,12)]);}
        Action::Minus=>{path(&[(5,11),(17,11)]);}
        Action::Plus=>{path(&[(5,11),(17,11)]);path(&[(11,5),(11,17)]);}
        Action::Full=>{path(&[(9,3),(3,3),(3,9)]);path(&[(13,3),(19,3),(19,9)]);path(&[(3,13),(3,19),(9,19)]);path(&[(19,13),(19,19),(13,19)]);}
        _=>{}
    }
    SelectObject(dc,old_brush);SelectObject(dc,old);DeleteObject(pen);
}
unsafe fn draw_viewer_button(dc:Hdc,b:&Button,hover:Option<Action>,percent:i32){
    let is_caption=matches!(b.action,Action::Minimize|Action::Maximize|Action::Close);
    let is_edit=b.action==Action::Edit&&b.enabled;let active=b.on&&b.enabled&&!is_caption;let over=b.enabled&&hover==Some(b.action);
    let fg=if !b.enabled{rgb(105,105,110)}else if is_edit||active{ACCENT}else{FORE};
    if is_edit{let bg=if over{ACCENT_DARK}else{CONTROL};rounded(dc,b.rect,bg,bg,10);}
    else if active||over||b.action==Action::Actual{
        let color=if b.action==Action::Close&&over{rgb(157,47,47)}else if active{ACCENT_DARK}else if over{CONTROL}else{BACK};
        rounded(dc,b.rect,color,color,8);
    }
    let cy=b.rect.top+b.rect.height()/2;
    if b.action==Action::Edit{label_font(dc,"\u{E70F}",Rect::new(b.rect.left+6,b.rect.top,b.rect.left+30,b.rect.bottom),fg,15,400,1,"Segoe MDL2 Assets");label(dc,"Editar",Rect::new(b.rect.left+32,b.rect.top,b.rect.right-3,b.rect.bottom),fg,14,500,0);}
    else if b.action==Action::Actual{let text=if b.enabled{format!("{percent}%")}else{"-".into()};label(dc,&text,b.rect,fg,13,400,1);}
    else if b.action==Action::Slide&&b.on{fill(dc,Rect::new(b.rect.left+13,cy-7,b.rect.left+17,cy+7),fg);fill(dc,Rect::new(b.rect.left+21,cy-7,b.rect.left+25,cy+7),fg);}
    else{
        let glyph=match b.action{
            Action::Open=>Some("\u{E8E5}"),Action::Gallery=>Some("\u{E8A9}"),Action::Rotate=>Some("\u{E7AD}"),Action::CopyImage=>Some("\u{E8C8}"),Action::Info=>Some("\u{E946}"),Action::More=>Some("\u{E712}"),Action::Prev=>Some("\u{E76B}"),Action::Next=>Some("\u{E76C}"),Action::Slide=>Some("\u{E768}"),Action::Minus=>Some("\u{E71F}"),Action::Plus=>Some("\u{E8A3}"),Action::Full=>Some("\u{E740}"),Action::Minimize=>Some("\u{E921}"),Action::Maximize if b.on=>Some("\u{E923}"),Action::Maximize=>Some("\u{E922}"),Action::Close=>Some("\u{E8BB}"),_=>None};
        if let Some(g)=glyph{label_font(dc,g,b.rect,fg,if is_caption{11}else{17},400,1,"Segoe MDL2 Assets");}else{viewer_glyph(dc,b.action,b.rect.left+b.rect.width()/2,cy,fg);}
    }
}

unsafe fn fill(dc:Hdc,r:Rect,color:u32){if r.width()<=0||r.height()<=0{return}let brush=CreateSolidBrush(color);if !brush.is_null(){FillRect(dc,&r,brush);DeleteObject(brush);}}
unsafe fn outline(dc:Hdc,r:Rect,c:u32,t:i32){fill(dc,Rect::new(r.left,r.top,r.right,r.top+t),c);fill(dc,Rect::new(r.left,r.bottom-t,r.right,r.bottom),c);fill(dc,Rect::new(r.left,r.top,r.left+t,r.bottom),c);fill(dc,Rect::new(r.right-t,r.top,r.right,r.bottom),c);}
unsafe fn rounded(dc:Hdc,r:Rect,color:u32,border:u32,radius:i32){if r.width()<=0||r.height()<=0{return}let pen=CreatePen(0,1,border);let brush=CreateSolidBrush(color);if pen.is_null()||brush.is_null(){if !pen.is_null(){DeleteObject(pen);}if !brush.is_null(){DeleteObject(brush);}return}let op=SelectObject(dc,pen);let ob=SelectObject(dc,brush);RoundRect(dc,r.left,r.top,r.right,r.bottom,radius,radius);SelectObject(dc,ob);SelectObject(dc,op);DeleteObject(pen);DeleteObject(brush);}
unsafe fn label(dc:Hdc,s:&str,r:Rect,color:u32,size:i32,weight:i32,align:u32){label_font(dc,s,r,color,size,weight,align,"Segoe UI")}
unsafe fn label_font(dc:Hdc,s:&str,mut r:Rect,color:u32,size:i32,weight:i32,align:u32,font_name:&str){
    if r.width()<=0||r.height()<=0{return}let face=wide(font_name);let font=CreateFontW(-size,0,0,0,weight,0,0,0,1,0,0,5,0,face.as_ptr());
    let old=if font.is_null(){ptr::null_mut()}else{SelectObject(dc,font)};
    SetBkMode(dc,1);SetTextColor(dc,color);let text=wide(s);DrawTextW(dc,text.as_ptr(),(text.len()-1)as i32,&mut r,align|4|0x20|0x800|0x8000);
    if !font.is_null(){if !old.is_null(){SelectObject(dc,old);}DeleteObject(font);}
}
unsafe fn section(dc:Hdc,name:&str,x:i32,y:i32,end:i32){label(dc,name,Rect::new(x,y,end,y+23),MUTED,13,600,0);}
unsafe fn draw_button(dc:Hdc,b:&Button,hover:Option<Action>){
    if matches!(b.action,Action::Minimize|Action::Maximize|Action::Close){draw_viewer_button(dc,b,hover,100);return}
    let primary=matches!(b.action,Action::Save|Action::Apply|Action::ApplyAdjust)&&b.enabled;
    let active=b.on&&b.enabled;let over=hover==Some(b.action)&&b.enabled;
    let bg=if primary{if over{rgb(255,189,125)}else{ACCENT}}else if active{ACCENT_DARK}else if over{rgb(49,54,63)}else{CONTROL};
    let fg=if !b.enabled{rgb(93,100,112)}else if primary{BACK}else if active{ACCENT}else{FORE};
    rounded(dc,b.rect,bg,bg,8);
    let glyph=match b.action{Action::Open=>Some("\u{E8E5}"),Action::Save=>Some("\u{E74E}"),Action::Gallery=>Some("\u{E8A9}"),_=>None};
    if let Some(g)=glyph{label_font(dc,g,Rect::new(b.rect.left+8,b.rect.top,b.rect.left+28,b.rect.bottom),fg,15,400,1,"Segoe MDL2 Assets");label(dc,b.label,Rect::new(b.rect.left+28,b.rect.top,b.rect.right-5,b.rect.bottom),fg,13,if primary||active{600}else{500},0)}else{label(dc,b.label,b.rect,fg,if matches!(b.action,Action::Prev|Action::Next|Action::Plus|Action::Minus){19}else{13},if primary||active{600}else{500},1)}
}
unsafe fn draw_crop(dc:Hdc,c:Rect,d:Rect){
    let mut clip=Rect::default();GetClipBox(dc,&mut clip);let mut black=Surface::new();if let Some(src)=black.ensure(dc,1,1){fill(src,Rect::new(0,0,1,1),rgb(0,0,0));for r in [Rect::new(d.left,d.top,d.right,c.top),Rect::new(d.left,c.bottom,d.right,d.bottom),Rect::new(d.left,c.top,c.left,c.bottom),Rect::new(c.right,c.top,d.right,c.bottom)]{let r=Rect::new(r.left.max(clip.left),r.top.max(clip.top),r.right.min(clip.right),r.bottom.min(clip.bottom));if r.width()>0&&r.height()>0{AlphaBlend(dc,r.left,r.top,r.width(),r.height(),src,0,0,1,1,BlendFunction{op:0,flags:0,alpha:145,format:0});}}}
    outline(dc,c,FORE,2);
    for i in [1,2]{let x=c.left+c.width()*i/3;let y=c.top+c.height()*i/3;fill(dc,Rect::new(x,c.top,x+1,c.bottom),rgb(210,215,219));fill(dc,Rect::new(c.left,y,c.right,y+1),rgb(210,215,219));}
    for(x,y)in [(c.left,c.top),(c.right,c.top),(c.left,c.bottom),(c.right,c.bottom)]{rounded(dc,Rect::new(x-6,y-6,x+7,y+7),FORE,ACCENT,5);}
    for(x,y)in [(c.left,(c.top+c.bottom)/2),(c.right,(c.top+c.bottom)/2),((c.left+c.right)/2,c.top),((c.left+c.right)/2,c.bottom)]{rounded(dc,Rect::new(x-5,y-5,x+6,y+6),FORE,ACCENT,5);}
}
unsafe fn draw_image(dc:Hdc,im:&Image,d:Rect){
    if d.width()<=0||d.height()<=0{return}
    let pixels=im.display_pixels();
    draw_pixels(dc,im,&pixels,d,false);
}
unsafe fn draw_pixels(dc:Hdc,im:&Image,pixels:&[u8],d:Rect,fast:bool){
    if d.width()<=0||d.height()<=0{return}
    let info=BitmapInfo{size:40,width:im.width as i32,height:-(im.height as i32),planes:1,bits:32,compression:0,image_size:pixels.len()as u32,xppm:0,yppm:0,used:0,important:0,color:0};
    SetStretchBltMode(dc,if fast{3}else{4});SetBrushOrgEx(dc,0,0,ptr::null_mut());
    StretchDIBits(dc,d.left,d.top,d.width(),d.height(),0,0,im.width as i32,im.height as i32,pixels.as_ptr().cast(),&info,0,SRCCOPY);
}
unsafe fn file_dialog(hwnd:Hwnd,save:bool,initial:&str)->Option<PathBuf>{
    let mut file=vec![0u16;32768];
    if save{let name=wide(initial);let n=name.len().min(file.len()-1);file[..n].copy_from_slice(&name[..n]);}
    let filter:Vec<u16>=if save{"PNG\0*.png\0JPEG\0*.jpg;*.jpeg\0BMP\0*.bmp\0TIFF\0*.tif;*.tiff\0\0"}else{
        "Imágenes\0*.jpg;*.jpeg;*.jfif;*.png;*.bmp;*.gif;*.tiff;*.tif;*.ico;*.webp;*.heic;*.heif;*.avif;*.dng;*.nef;*.cr2;*.cr3;*.arw;*.raf;*.rw2;*.orf;*.raw;*.jxr;*.wdp\0Todos los archivos\0*.*\0\0"
    }.encode_utf16().collect();
    let title=wide(if save{"Guardar copia"}else{"Abrir imagen"});let mut info:OpenFileName=std::mem::zeroed();
    info.size=std::mem::size_of::<OpenFileName>()as u32;info.owner=hwnd;info.filter=filter.as_ptr();info.filter_index=1;info.file=file.as_mut_ptr();info.max_file=file.len()as u32;info.title=title.as_ptr();
    info.flags=0x00080000|0x0800|0x00000008|if save{0x2}else{0x1000};
    let ok=if save{GetSaveFileNameW(&mut info)}else{GetOpenFileNameW(&mut info)};
    if ok==0{return None}
    let end=file.iter().position(|x|*x==0).unwrap_or(file.len());let mut p=PathBuf::from(OsString::from_wide(&file[..end]));
    if save&&p.extension().is_none(){p.set_extension(match info.filter_index{2=>"jpg",3=>"bmp",4=>"tiff",_=>"png"});}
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
unsafe fn save_copy_dialog(hwnd:Hwnd)->bool{
    let stem=with_app(|s|s.current().and_then(Path::file_stem).map(|n|format!("{}-editada.png",n.to_string_lossy())).unwrap_or_else(||"Imagen-editada.png".into())).unwrap_or_else(||"Imagen-editada.png".into());
    let Some(p)=file_dialog(hwnd,true,&stem)else{return false};
    let ok=with_app(|s|{s.commit_pending();s.save_copy(p)}).unwrap_or(false);
    if !ok{let detail=with_app(|s|s.status.clone()).unwrap_or_else(||"No se pudo guardar la imagen.".into());MessageBoxW(hwnd,wide(&detail).as_ptr(),wide("Rvisor | Error al guardar").as_ptr(),0x10);}
    ok
}
unsafe fn can_leave(hwnd:Hwnd)->bool{
    if !with_app(|a|a.has_changes()).unwrap_or(false){return true}
    let message="¿Quieres guardar los cambios antes de continuar?\n\nSí: guardar una copia con los ajustes.\nNo: salir sin guardar.\nCancelar: seguir editando.";
    let answer=MessageBoxW(hwnd,wide(message).as_ptr(),wide("Rvisor | Guardar cambios").as_ptr(),0x30|3|0x200);
    leave_after_answer(answer,||save_copy_dialog(hwnd))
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
unsafe fn copy_image(hwnd:Hwnd,a:&mut App){
    if let Some(current)=a.image.as_ref(){
        let full=if !a.editing&&!current.is_full(){a.current().and_then(|p|file_actions::full_image(p,a.turns).ok())}else{None};
        let im=if a.editing&&!a.compare{a.adjust_preview.as_ref().unwrap_or(current)}else{full.as_ref().unwrap_or(current)};
        let ok=clipboard_bitmap(hwnd,im);
        a.status=if ok{if im.is_full(){"Imagen copiada a resolución completa"}else{"Vista optimizada copiada al portapapeles"}}else{"No se pudo abrir el portapapeles"}.into();a.redraw();
    }
}
fn contextual_entries(a:&App)->Vec<context_menu::Entry>{
    use context_menu::Entry as M;
    let has=a.image.is_some()&&!a.loading&&a.current().is_some();
    if a.editing{return vec![
        M::item(Action::Save,"Guardar copia","Ctrl+S",has),M::item(Action::SaveOriginal,"Guardar original","",has&&a.has_changes()),
        M::separator(),M::item(Action::Undo,"Deshacer","Ctrl+Z",!a.undo.is_empty()||!a.tuning.is_neutral()),M::item(Action::Redo,"Rehacer","Ctrl+Y",!a.redo.is_empty()),
        M::item(Action::ResizeCustom,"Cambiar tamaño…","",has),M::item(Action::Edit,"Volver al visor","Esc",true)]}
    vec![
        M::item(Action::CopyImage,"Copiar imagen","Ctrl+C",has),
        M::item(Action::CopyFile,"Copiar archivo","",has),
        M::item(Action::Share,"Compartir archivo…","",has),
        M::item(Action::Print,"Imprimir…","Ctrl+P",has),
        M::item(Action::DeleteFile,"Enviar a la papelera…","Supr",has),
        M::separator(),M::item(Action::SaveAs,"Guardar como…","Ctrl+S",has),
        M::item(Action::OpenWith,"Abrir con…","",has),
        M::item(Action::CopyPath,"Copiar ruta","Ctrl+Mayús+C",has),
        M::item(Action::Reveal,"Mostrar en carpeta","",has),
        M::separator(),M::item(Action::ResizeCustom,"Cambiar tamaño…","",has),
        M::item(Action::Wallpaper,"Establecer fondo de escritorio…","",has),
        M::separator(),M::toggle(Action::Filmstrip,"Tira de fotos","F",has,a.filmstrip),
        M::toggle(Action::Slide,"Presentación","F5",has&&a.files.len()>1,a.slideshow),
        M::item(Action::Info,"Información de la foto","I",has),
        M::item(Action::Full,"Pantalla completa","F11",has),
        M::toggle(Action::Engine,"Aceleración GPU","",true,a.gpu),
        M::item(Action::Update,"Buscar actualizaciones…","",true)
    ]
}
unsafe fn show_context(hwnd:Hwnd,mut point:Point){
    if point.x==-1&&point.y==-1{
        let mut r=Rect::default();GetClientRect(hwnd,&mut r);point=Point{x:r.right/2,y:r.bottom/2};ClientToScreen(hwnd,&mut point);
    }
    if let Some(items)=with_app(|a|contextual_entries(a)){
        if let Some(action)=context_menu::show(hwnd,items,point){execute(hwnd,action);}
    }
}
unsafe fn more_menu(hwnd:Hwnd){
    let mut r=Rect::default();GetClientRect(hwnd,&mut r);let mut point=Point{x:r.right-195,y:VIEW_TOP};ClientToScreen(hwnd,&mut point);show_context(hwnd,point);
}
unsafe fn file_failure(hwnd:Hwnd,text:&str){MessageBoxW(hwnd,wide(text).as_ptr(),wide("Rvisor").as_ptr(),0x30);with_app(|a|{a.status=text.into();a.redraw();});}
unsafe fn viewer_export(hwnd:Hwnd,resize:Option<(u32,u32)>){
    let Some((source,turns))=with_app(|a|a.current().map(|p|(p.to_path_buf(),a.turns))).flatten()else{return};
    let ext=source.extension().and_then(|s|s.to_str()).unwrap_or("png");let stem=source.file_stem().unwrap_or_default().to_string_lossy();
    let initial=if resize.is_some(){format!("{stem}-redimensionada.png")}else{format!("{stem}-copia.{ext}")};
    let Some(target)=file_dialog(hwnd,true,&initial)else{return};
    let result=if resize.is_none()&&turns==0&&file_actions::same_encoding(&source,&target){file_actions::export(&source,&target,None)}
        else{file_actions::full_image(&source,turns).and_then(|mut im|{
            if let Some((w,h))=resize{if !im.resize_to(w,h){return Err("Las dimensiones exceden los límites del editor.".into())}}
            file_actions::export(&source,&target,Some(&im))
        })};
    match result{Ok(())=>{with_app(|a|{a.status=format!("Guardado: {}",path_name(&target));a.redraw();});},Err(e)=>file_failure(hwnd,&e)}
}
unsafe fn print_current(hwnd:Hwnd){
    with_app(|a|if a.editing{a.commit_pending()});
    let Some((source,turns,edited))=with_app(|a|a.current().map(|p|(p.to_path_buf(),a.turns,a.editing))).flatten()else{return};
    let image=if edited{with_app(|a|a.image.clone()).flatten().ok_or_else(||"No hay una imagen activa.".into())}else{file_actions::full_image(&source,turns)};
    match image.and_then(|im|file_actions::print(hwnd,&path_name(&source),&im)){
        Ok(true)=>{with_app(|a|{a.status="Imagen enviada a la impresora".into();a.redraw();});},Ok(false)=>{},Err(e)=>file_failure(hwnd,&e)
    }
}
unsafe fn recycle_current(hwnd:Hwnd){
    let Some(path)=with_app(|a|if a.editing{None}else{a.current().map(Path::to_path_buf)}).flatten()else{return};
    let msg=format!("¿Enviar {} a la papelera de reciclaje?\n\nPodrás recuperarla desde la papelera si Windows admite esa operación.",path_name(&path));
    if MessageBoxW(hwnd,wide(&msg).as_ptr(),wide("Rvisor | Papelera").as_ptr(),0x30|4|0x100)!=6{return}
    match file_actions::recycle(hwnd,&path){
        Ok(())=>{with_app(|a|{let index=a.index;a.stop_slide();a.id=a.id.wrapping_add(1);a.image=None;a.clear_edit();a.stop_thumbs();if let Some(parent)=path.parent(){a.scan(parent);}if a.files.is_empty(){a.loading=false;a.file_len=None;a.status="Imagen enviada a la papelera".into();a.touch();}else{a.open_index(index.min(a.files.len()-1));}});},
        Err(e)=>file_failure(hwnd,&e)
    }
}
unsafe fn execute(hwnd:Hwnd,a:Action){
    if matches!(a,Action::Prev|Action::Next)&&!with_app(|s|s.gallery||s.files.len()>1).unwrap_or(false){return}
    if matches!(a,Action::Gallery|Action::Prev|Action::Next|Action::Reset)&&!can_leave(hwnd){return}
    if a==Action::Edit&&with_app(|s|s.editing).unwrap_or(false)&&!can_leave(hwnd){return}
    match a{
        Action::Open=>{if let Some(p)=file_dialog(hwnd,false,""){if can_leave(hwnd){with_app(|s|s.open(p));}}},
        Action::Folder=>{if let Some(p)=folder_dialog(hwnd){if can_leave(hwnd){with_app(|s|s.open_folder(p));}}},
        Action::Save=>{
            if with_app(|s|s.editing&&s.image.as_ref().is_some_and(Image::is_full)).unwrap_or(false){save_copy_dialog(hwnd);}
            else if with_app(|s|!s.editing&&s.image.is_some()).unwrap_or(false){viewer_export(hwnd,None);}
        },
        Action::SaveAs=>viewer_export(hwnd,None),
        Action::SaveOriginal=>{if with_app(|s|s.editing&&s.has_changes()).unwrap_or(false)&&MessageBoxW(hwnd,wide("¿Reemplazar el archivo original? Rvisor creará antes un respaldo con los bytes originales. La exportación puede perder metadatos y recomprimir JPEG.").as_ptr(),wide("Guardar original").as_ptr(),0x30|4|0x100)==6{with_app(|s|{s.commit_pending();s.save_original();});}},
        Action::ResizeCustom=>{let editing=with_app(|s|s.editing).unwrap_or(false);if editing{with_app(|s|s.commit_pending());}if let Some((w,h))=with_app(|s|s.image.as_ref().map(|i|(i.original_width,i.original_height))).flatten(){if let Some((nw,nh))=resize_dialog::show(hwnd,w,h){if editing{with_app(|s|s.resize_image(nw,nh));}else{viewer_export(hwnd,Some((nw,nh)));}}}},
        Action::CopyImage=>{with_app(|s|copy_image(hwnd,s));},
        Action::CopyFile=>{with_app(|s|{if let Some(p)=s.current(){let ok=clipboard_bytes(hwnd,15,&file_actions::file_drop_bytes(p));s.status=if ok{"Archivo copiado para pegar"}else{"No se pudo abrir el portapapeles"}.into();s.redraw();}});},
        Action::Share=>{if let Some(p)=with_app(|s|s.current().map(Path::to_path_buf)).flatten(){if let Err(e)=file_actions::share(hwnd,&p){file_failure(hwnd,&e);}}},
        Action::Print=>print_current(hwnd),
        Action::DeleteFile=>recycle_current(hwnd),
        Action::Wallpaper=>{if let Some(p)=with_app(|s|s.current().map(Path::to_path_buf)).flatten(){if MessageBoxW(hwnd,wide("¿Establecer este archivo como fondo del escritorio de Windows?").as_ptr(),wide("Rvisor | Fondo de escritorio").as_ptr(),0x30|4|0x100)==6{match file_actions::wallpaper(&p){Ok(())=>{with_app(|s|{s.status="Fondo de escritorio actualizado".into();s.redraw();});},Err(e)=>file_failure(hwnd,&e)}}}},
        Action::More=>more_menu(hwnd),
        Action::OpenWith=>{if let Some(p)=with_app(|s|s.current().map(Path::to_path_buf)).flatten(){let path:Vec<u16>=p.as_os_str().encode_wide().chain(Some(0)).collect();let info=OpenAsInfo{file:path.as_ptr(),class:ptr::null(),flags:0x4|0x20};SHOpenWithDialog(hwnd,&info);}},
        Action::CopyPath=>{with_app(|s|{if let Some(p)=s.current(){let chars:Vec<u16>=p.as_os_str().encode_wide().chain(Some(0)).collect();let bytes=std::slice::from_raw_parts(chars.as_ptr().cast::<u8>(),chars.len()*2);s.status=if clipboard_bytes(hwnd,13,bytes){"Ruta copiada"}else{"No se pudo copiar la ruta"}.into();s.redraw();}});},
        Action::Reveal=>{with_app(|s|{if let Some(p)=s.current(){let args=wide(&format!("/select,\"{}\"",p.display()));ShellExecuteW(hwnd,wide("open").as_ptr(),wide("explorer.exe").as_ptr(),args.as_ptr(),ptr::null(),1);}});},
        Action::Full=>{if !with_app(|s|s.editing||s.gallery).unwrap_or(false){toggle_fullscreen(hwnd)}},
        Action::Minimize=>{ShowWindow(hwnd,6);},
        Action::Maximize=>{ShowWindow(hwnd,if IsZoomed(hwnd)!=0{9}else{3});},
        Action::Close=>{PostMessageW(hwnd,WM_CLOSE,0,0);},
        Action::Update=>{set_status("Buscando actualizaciones…");update::check_now(hwnd);},
        _=>{with_app(|s|s.simple_action(a));}
    }
}
fn set_status(text:&str){with_app(|a|{a.status=text.into();a.redraw();});}
unsafe fn handle_update(hwnd:Hwnd){
    let Some(event)=update::take()else{return};
    // No interrumpir una edición, una presentación ni otro cuadro abierto.
    if IsWindowEnabled(hwnd)==0||with_app(|a|a.editing||a.slideshow||a.fullscreen).unwrap_or(true){update::put(event);SetTimer(hwnd,7,15_000,ptr::null_mut());return}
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
unsafe fn resize_children(hwnd:Hwnd){
    let Some((search,full,gallery))=with_app(|a|{a.layout_children();(a.search_box,a.fullscreen,a.gallery)})else{return};
    let mut r=Rect::default();GetClientRect(hwnd,&mut r);
    MoveWindow(search,(r.right-402).max(540),15,238,30,1);ShowWindow(search,if gallery&&!full{5}else{0});
    InvalidateRect(hwnd,ptr::null(),0);
}
unsafe fn toggle_fullscreen(hwnd:Hwnd){
    let full=with_app(|s|s.fullscreen).unwrap_or(false);
    if !full{
        let mut old=Rect::default();GetWindowRect(hwnd,&mut old);let style=GetWindowLongPtrW(hwnd,-16);
        let monitor=MonitorFromWindow(hwnd,2);let mut mi=MonitorInfo{size:std::mem::size_of::<MonitorInfo>()as u32,monitor:Rect::default(),work:Rect::default(),flags:0};
        if GetMonitorInfoW(monitor,&mut mi)==0{return}
        with_app(|s|{s.fullscreen=true;s.old_rect=old;s.old_style=style;});
        SetWindowLongPtrW(hwnd,-16,style&!(0x00CF0000isize));let r=mi.monitor;
        SetWindowPos(hwnd,ptr::null_mut(),r.left,r.top,r.width(),r.height(),0x20|0x4);
    }else if let Some((r,style))=with_app(|s|{s.fullscreen=false;(s.old_rect,s.old_style)}){
        SetWindowLongPtrW(hwnd,-16,style);SetWindowPos(hwnd,ptr::null_mut(),r.left,r.top,r.width(),r.height(),0x20|0x4);
    }
    resize_children(hwnd);
}
unsafe fn handle_drop(parent:Hwnd,w:Wparam){
    let h=w as Handle;let n=DragQueryFileW(h,0,ptr::null_mut(),0);
    if n>0&&n<32768{let mut b=vec![0u16;n as usize+1];DragQueryFileW(h,0,b.as_mut_ptr(),n+1);let p=PathBuf::from(OsString::from_wide(&b[..n as usize]));
        if can_leave(parent){with_app(|a|if p.is_dir(){a.open_folder(p)}else{a.open(p)});}
    }DragFinish(h);
}
unsafe extern "system" fn parent_proc(hwnd:Hwnd,msg:u32,w:Wparam,l:Lparam)->Lresult{
    match msg{
        WM_ERASEBKGND=>return 1,
        // Keep the normal overlapped-window style for native move, resize,
        // minimize, maximize and taskbar behavior; paint a single client caption.
        0x83=>return 0, // WM_NCCALCSIZE
        0x84=>{ // WM_NCHITTEST
            let(x,y)=mouse(l);let mut point=Point{x,y};ScreenToClient(hwnd,&mut point);
            let mut r=Rect::default();GetClientRect(hwnd,&mut r);
            let full=with_app(|a|a.fullscreen).unwrap_or(false);
            if full{return 1}
            if IsZoomed(hwnd)==0{
                let left=point.x<6;let right=point.x>=r.right-6;let top=point.y<6;let bottom=point.y>=r.bottom-6;
                if top&&left{return 13}if top&&right{return 14}if bottom&&left{return 16}if bottom&&right{return 17}
                if left{return 10}if right{return 11}if top{return 12}if bottom{return 15}
            }
            if point.y<50&&with_app(|a|!a.buttons(r).iter().any(|b|b.rect.contains(point.x,point.y))).unwrap_or(false){return 2}
            return 1
        },
        0xa0=>{with_app(|a|{if a.hover.take().is_some(){a.redraw()}});},
        WM_GETMINMAXINFO=>{if l!=0{let m=&mut*(l as *mut MinMaxInfo);m.min_track_size=Point{x:1010,y:720};let mon=MonitorFromWindow(hwnd,2);let mut mi=MonitorInfo{size:std::mem::size_of::<MonitorInfo>()as u32,monitor:Rect::default(),work:Rect::default(),flags:0};if GetMonitorInfoW(mon,&mut mi)!=0{m.max_position=Point{x:mi.work.left-mi.monitor.left,y:mi.work.top-mi.monitor.top};m.max_size=Point{x:mi.work.width(),y:mi.work.height()};}}return 0},
        WM_SIZE=>{resize_children(hwnd);return 0},
        WM_CLOSE=>{if can_leave(hwnd){DestroyWindow(hwnd);}return 0},
        0x7b=>{let(x,y)=mouse(l);show_context(hwnd,Point{x,y});return 0}, // WM_CONTEXTMENU
        0x2c=>{if context_menu::measure(l){return 1}}, // WM_MEASUREITEM
        0x2b=>{if context_menu::draw(l){return 1}}, // WM_DRAWITEM
        0x11=>{return if with_app(|a|a.has_changes()).unwrap_or(false){0}else{1}}, // WM_QUERYENDSESSION
        WM_UPDATE=>{handle_update(hwnd);return 0},
        WM_DESTROY=>{PostQuitMessage(0);return 0},
        WM_LOADED=>{with_app(|a|a.receive());return 0},
        WM_THUMBNAIL=>{with_app(|a|a.receive_thumbs());return 0},
        WM_TIMER=>{if w==1&&with_app(|a|a.slideshow).unwrap_or(false){with_app(|a|a.navigate(true));}if w==2{KillTimer(hwnd,2);with_app(|a|{a.fast_interaction=false;a.redraw_canvas();});}if w==7{KillTimer(hwnd,7);handle_update(hwnd);}return 0},
        WM_COMMAND=>{
            if (w>>16)&0xffff==0x300&&l!=0{
                let control=l as Hwnd;
                if with_app(|a|a.search_box==control&&a.gallery).unwrap_or(false){
                    let n=GetWindowTextLengthW(control).max(0)as usize;let mut buf=vec![0u16;n+1];GetWindowTextW(control,buf.as_mut_ptr(),buf.len()as i32);
                    with_app(|a|{a.query=String::from_utf16_lossy(&buf[..n]);a.page=0;a.refresh_thumbs()});
                }
            }return 0
        },
        WM_PAINT=>{let mut p:Paint=std::mem::zeroed();let dc=BeginPaint(hwnd,&mut p);let mut r=Rect::default();GetClientRect(hwnd,&mut r);
            if !dc.is_null(){with_app(|a|a.paint_chrome(dc,r));}EndPaint(hwnd,&p);return 0},
        WM_DROPFILES=>{handle_drop(hwnd,w);return 0},
        WM_LBUTTONDOWN=>{let(x,y)=mouse(l);let mut r=Rect::default();GetClientRect(hwnd,&mut r);
            if with_app(|s|{if s.viewer_mode()&&s.image.is_some()&&!s.loading&&s.zoom_slider(r).contains(x,y){s.zoom_slider_drag=true;s.slider_set(r,x);true}else if s.editing&&s.crop&&s.straighten_slider(r).contains(x,y){s.straighten_drag=true;s.set_straighten_slider(r,x);true}else{false}}).unwrap_or(false){SetCapture(hwnd);return 0}
            let film=with_app(|s|s.film_tiles(r).into_iter().find(|(_,t)|t.contains(x,y)).map(|(i,_)|i)).flatten();if let Some(i)=film{with_app(|s|s.open_index(i));return 0}
            let a=with_app(|s|s.buttons(r).into_iter().find(|b|b.enabled&&b.rect.contains(x,y)).map(|b|b.action)).flatten();if let Some(a)=a{execute(hwnd,a)}return 0},
        WM_MOUSEMOVE=>{let(x,y)=mouse(l);let mut r=Rect::default();GetClientRect(hwnd,&mut r);with_app(|s|{if s.zoom_slider_drag{s.slider_set(r,x);return}if s.straighten_drag{s.set_straighten_slider(r,x);return}let next=s.buttons(r).into_iter().find(|b|b.enabled&&b.rect.contains(x,y)).map(|b|b.action);if next!=s.hover{s.hover=next;s.redraw()}});return 0},
        WM_LBUTTONUP|WM_CAPTURECHANGED=>{let dragging=with_app(|s|{let d=s.zoom_slider_drag||s.straighten_drag;s.zoom_slider_drag=false;s.straighten_drag=false;d}).unwrap_or(false);if dragging&&msg==WM_LBUTTONUP{ReleaseCapture();}return 0},
        WM_MOUSEWHEEL=>{wheel(w,l);return 0},
        WM_KEYDOWN=>{
            let ctrl=GetKeyState(0x11)<0;let shift=GetKeyState(0x10)<0;
            if !ctrl&&matches!(w,0x25|0x26|0x27|0x28)&&with_app(|a|{
                if !a.editing||!a.crop{return false}let n=if shift{10}else{1};let delta=match w{0x25=>(-n,0),0x26=>(0,-n),0x27=>(n,0),_=>(0,n)};
                if let (Some(c),Some(im))=(a.selection,a.image.as_ref()){a.selection=Some(c.shift(delta,im.width,im.height));a.redraw();}true
            }).unwrap_or(false){return 0}
            if (w==0x79&&shift)||w==0x5d{show_context(hwnd,Point{x:-1,y:-1});return 0}
            let act=if ctrl{match w{0x4f=>Some(Action::Open),0x53=>Some(Action::Save),0x5a=>Some(Action::Undo),0x59=>Some(Action::Redo),0x43=>Some(if shift{Action::CopyPath}else{Action::CopyImage}),0x50=>Some(Action::Print),_=>None}}
                else{match w{0x25=>Some(Action::Prev),0x27=>Some(Action::Next),0x46=>Some(if with_app(|a|a.editing).unwrap_or(false){Action::Fit}else{Action::Filmstrip}),0x24=>Some(Action::Fit),0x31=>Some(Action::Actual),0x6d|0xbd=>Some(Action::Minus),0x6b|0xbb=>Some(Action::Plus),0x52=>Some(Action::Rotate),0x7a=>Some(Action::Full),0x74=>Some(Action::Slide),0x2e=>Some(Action::DeleteFile),0x0d=>Some(Action::Apply),0x49=>Some(Action::Info),_=>None}};
            if w==0x1b{if with_app(|a|a.fullscreen).unwrap_or(false){toggle_fullscreen(hwnd)}else if with_app(|a|a.editing).unwrap_or(false){execute(hwnd,Action::Edit)}else{with_app(|a|{a.stop_slide();a.redraw()});}return 0}
            if let Some(a)=act{execute(hwnd,a);return 0}
        },
        _=>{}
    }DefWindowProcW(hwnd,msg,w,l)
}
unsafe fn wheel(w:Wparam,l:Lparam){let d=((w>>16)as u16 as i16)as f64;let(x,y)=mouse(l);with_app(|a|{let mut p=Point{x,y};ScreenToClient(a.canvas,&mut p);if a.gallery{a.change_page(d<0.0)}else if a.view_area(a.canvas_rect()).contains(p.x,p.y){a.zoom_at(1.2f64.powf(d/120.0),Some((p.x,p.y)))}});}
unsafe extern "system" fn canvas_proc(hwnd:Hwnd,msg:u32,w:Wparam,l:Lparam)->Lresult{
    match msg{
        WM_ERASEBKGND=>return 1,
        WM_SIZE=>{InvalidateRect(hwnd,ptr::null(),0);return 0},
        WM_PAINT=>{let mut p:Paint=std::mem::zeroed();let dc=BeginPaint(hwnd,&mut p);let mut r=Rect::default();GetClientRect(hwnd,&mut r);
            if !dc.is_null()&&r.width()>0&&r.height()>0{
                // The Direct2D renderer paints its HWND directly. GDI is used for the
                // gallery, annotations/selection and when Direct2D is unavailable.
                if with_app(|a|a.paint_canvas(dc,r)).is_none(){fill(dc,r,BACK)}
            }EndPaint(hwnd,&p);return 0},
        WM_DROPFILES=>{handle_drop(GetParent(hwnd),w);return 0},
        0x7b=>{let(x,y)=mouse(l);show_context(GetParent(hwnd),Point{x,y});return 0},
        WM_MOUSEWHEEL=>{wheel(w,l);return 0},
        WM_LBUTTONDOWN=>{
            SetFocus(GetParent(hwnd));let (x,y)=mouse(l);
            if with_app(|a|{if a.editing&&!a.crop&&!a.pen&&!a.filters{let r=a.canvas_rect();if let Some(i)=(0..5).find(|i|a.adjust_track(r,*i).contains(x,y)){a.adjust_drag=Some(i);a.update_adjust_slider(r,i,x);return true}}false}).unwrap_or(false){SetCapture(hwnd);return 0}
            let tool=with_app(|a|a.side_buttons(a.canvas_rect()).into_iter().find(|b|b.enabled&&b.rect.contains(x,y)).map(|b|b.action)).flatten();
            if let Some(a)=tool{execute(GetParent(hwnd),a);return 0}
            let selected=with_app(|a|if a.gallery{a.tiles(a.canvas_rect()).into_iter().find(|(_,r)|r.contains(x,y)).map(|(i,_)|i)}else{None}).flatten();
            if let Some(i)=selected{with_app(|a|a.open_index(i));return 0}
            let capture=with_app(|a|{
                if a.image.is_none()||!a.view_area(a.canvas_rect()).contains(x,y){return false}
                if a.crop{return a.crop_press(x,y)}
                else if a.pen{if let Some(p)=a.map_pixel(x,y){if a.snapshot(){a.pen_last=Some(p);a.stroke(p,p);}}else{return false}}
                else{a.drag=Some((x,y));}a.redraw();true
            }).unwrap_or(false);if capture{SetCapture(hwnd);}return 0
        },
        WM_MOUSEMOVE=>{let(x,y)=mouse(l);with_app(|a|{
            if let Some(i)=a.adjust_drag{a.update_adjust_slider(a.canvas_rect(),i,x);return}
            let next=a.side_buttons(a.canvas_rect()).into_iter().find(|b|b.enabled&&b.rect.contains(x,y)).map(|b|b.action);if next!=a.hover{a.hover=next;a.redraw();}
            if a.crop{a.crop_move(x,y);}
            else if a.pen{if let(Some(from),Some(to))=(a.pen_last,a.map_pixel(x,y)){a.stroke(from,to);a.pen_last=Some(to);}}
            else if let Some((px,py))=a.drag{a.pan.0=a.pan.0.saturating_add(x-px);a.pan.1=a.pan.1.saturating_add(y-py);a.drag=Some((x,y));a.clamp_pan();a.interaction();a.redraw_canvas()}
        });return 0},
        WM_LBUTTONUP|WM_CAPTURECHANGED=>{with_app(|a|{if msg==WM_LBUTTONUP&&a.crop{let(x,y)=mouse(l);a.crop_move(x,y);}a.drag=None;a.pen_last=None;a.crop_gesture=None;a.adjust_drag=None;a.redraw();});if msg==WM_LBUTTONUP{ReleaseCapture();}return 0},
        _=>{}
    }DefWindowProcW(hwnd,msg,w,l)
}
fn main(){
    let args:Vec<_>=std::env::args_os().skip(1).collect();
    if args.first().is_some_and(|s|s=="--smoke-resize")&&args.len()==2{let result=unsafe{resize_dialog::smoke()};let _=std::fs::write(Path::new(&args[1]),format!("resize={result:?}\n"));return}
    if args.first().is_some_and(|s|s=="--design-test")&&args.len()==4{
        // The same native drawing functions are rendered to a DIB for visual QA.
        unsafe{let wide_r=Rect::new(0,0,1200,780);
            let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);a.gpu=false;
            let input=PathBuf::from(&args[1]);let is_crop=args[3]=="crop"||args[3]=="crop-selection";let is_edit=is_crop||args[3]=="edit";
            if let Ok(im)=decode::decode(&input,is_edit){
                a.file_len=std::fs::metadata(&input).ok().map(|m|m.len());a.files.push(input);a.image=Some(im);a.editing=is_edit;
                if is_crop {a.begin_crop();if args[3]=="crop-selection"{a.ratio=Ratio::FourThree;if let Some(im)=a.image.as_ref(){a.selection=Some(Crop{x:im.width/5,y:im.height/5,w:im.width*3/5,h:im.height*3/5}.fit_ratio(a.ratio));}}}
                let(top,bottom)=a.chrome_heights();let cr=Rect::new(0,0,wide_r.right,wide_r.bottom-top-bottom);a.preview_rect=Some(cr);a.status.clear();if args[3]=="native"{a.fit=false;a.zoom=1.0;a.pan=(0,0);}
                let screen=GetDC(ptr::null_mut());let mut shot=Surface::new();if let Some(dc)=shot.ensure(screen,wide_r.width(),wide_r.height()){fill(dc,wide_r,BACK);a.paint_ui(dc,wide_r);let saved=SaveDC(dc);SetViewportOrgEx(dc,0,top,ptr::null_mut());IntersectClipRect(dc,0,0,cr.right,cr.bottom);a.paint_gdi(dc,cr);RestoreDC(dc,saved);if args[3]=="context"{context_menu::paint_for_qa(dc,&contextual_entries(&a),wide_r.right/2-165,72);}let _=shot.save_png(Path::new(&args[2]));}ReleaseDC(ptr::null_mut(),screen);
            }
        }return
    }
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
        let com=CoInitializeEx(ptr::null_mut(),2);SetProcessDPIAware();
        let instance=GetModuleHandleW(ptr::null());let class=wide("RvisorWindow");let cc=wide("RvisorCanvas");let title=wide("Rvisor");
        let icon=LoadIconW(instance,1usize as *const u16);
        for (name,proc) in [(&class,parent_proc as unsafe extern "system" fn(Hwnd,u32,Wparam,Lparam)->Lresult),(&cc,canvas_proc)]{
            let wc=WndClass{style:3,wnd_proc:Some(proc),cls_extra:0,wnd_extra:0,instance,icon,cursor:LoadCursorW(ptr::null_mut(),32512usize as *const u16),brush:ptr::null_mut(),menu:ptr::null(),name:name.as_ptr()};
            if RegisterClassW(&wc)==0{return}
        }
        let default=0x8000_0000u32 as i32;
        let hwnd=CreateWindowExW(0,class.as_ptr(),title.as_ptr(),0x02CF0000,default,default,1240,820,ptr::null_mut(),ptr::null_mut(),instance,ptr::null_mut());
        if hwnd.is_null(){return}
        if !icon.is_null(){SendMessageW(hwnd,0x80,0,icon as isize);SendMessageW(hwnd,0x80,1,icon as isize);}
        let dark=1i32;if DwmSetWindowAttribute(hwnd,20,(&dark as *const i32).cast(),4)<0{DwmSetWindowAttribute(hwnd,19,(&dark as *const i32).cast(),4);}
        let corner=2i32;DwmSetWindowAttribute(hwnd,33,(&corner as *const i32).cast(),4);
        SetWindowPos(hwnd,ptr::null_mut(),0,0,0,0,0x20|0x4|0x2|0x1);
        let canvas=CreateWindowExW(0,cc.as_ptr(),wide("").as_ptr(),0x50000000,0,TOP,1000,650,hwnd,ptr::null_mut(),instance,ptr::null_mut());if canvas.is_null(){DestroyWindow(hwnd);return}
        let search=CreateWindowExW(0x200,wide("EDIT").as_ptr(),wide("").as_ptr(),0x40010080,880,12,230,28,hwnd,10usize as Handle,instance,ptr::null_mut());
        if !search.is_null(){let cue=wide("Buscar por nombre");SendMessageW(search,0x1501,1,cue.as_ptr()as isize);SendMessageW(search,0x30,GetStockObject(17)as usize,1);}
        if smoke.is_none(){update::check_daily(hwnd);}
        APP.with(|a|{let mut app=App::new(hwnd,canvas,search,smoke);app.gpu=gpu;app.smoke_zoom=smoke_zoom;*a.borrow_mut()=Some(app);});
        DragAcceptFiles(hwnd,1);DragAcceptFiles(canvas,1);resize_children(hwnd);ShowWindow(hwnd,5);UpdateWindow(hwnd);
        if let Some(p)=initial{with_app(|a|if p.is_dir(){a.open_folder(p)}else{a.open(p)});}
        let mut msg:Msg=std::mem::zeroed();while GetMessageW(&mut msg,ptr::null_mut(),0,0)>0{TranslateMessage(&msg);DispatchMessageW(&msg);}
        APP.with(|a|a.borrow_mut().take());file_actions::rv_share_release();if com>=0{CoUninitialize();}
    }
}

#[cfg(test)] mod interaction_tests{
    use super::*;
    #[test]fn settled_zoom_cache_matches_geometry_and_revision(){
        let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);
        a.image=Some(image());a.preview_rect=Some(Rect::new(0,0,320,220));
        let r=a.canvas_rect();let key=a.prepare_quality(r).unwrap();
        let serial=a.quality_frame.as_ref().unwrap().serial;
        assert_eq!(a.prepare_quality(r),Some(key));assert_eq!(a.quality_frame.as_ref().unwrap().serial,serial);
        a.zoom_at(1.25,None);assert!(a.prepare_quality(r).is_none());
        a.fast_interaction=false;let updated=a.prepare_quality(r).unwrap();assert_ne!(updated,key);
        assert_ne!(a.quality_frame.as_ref().unwrap().serial,serial);
        a.actual();assert!(a.prepare_quality(r).is_none());assert!(a.quality_frame.is_none());
        a.fit=true;a.touch();assert_ne!(a.prepare_quality(r),Some(key));
    }
    #[test]fn preview_is_non_destructive_and_undoable(){
        let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);a.image=Some(image());a.editing=true;
        let original=a.image.as_ref().unwrap().pixels.clone();a.tuning=Adjustments::preset(2);a.update_adjust_preview();
        assert_eq!(a.image.as_ref().unwrap().pixels,original);assert!(a.has_changes());assert_ne!(a.adjust_preview.as_ref().unwrap().pixels,original);
        a.apply_tuning();assert_ne!(a.image.as_ref().unwrap().pixels,original);assert!(a.dirty);a.undo_edit();assert_eq!(a.image.as_ref().unwrap().pixels,original);
    }
    #[test]fn crop_full_width_and_context_actions(){
        let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);
        assert!(!contextual_entries(&a).iter().find(|e|e.action==Some(Action::CopyImage)).unwrap().enabled);
        a.image=Some(image());a.files=vec![PathBuf::from("a.png"),PathBuf::from("b.png")];
        for action in [Action::CopyImage,Action::CopyFile,Action::CopyPath,Action::Share,Action::SaveAs,Action::ResizeCustom,Action::Print,Action::DeleteFile,Action::Filmstrip]{
            assert!(contextual_entries(&a).iter().any(|e|e.action==Some(action)&&e.enabled),"missing context action");
        }
        a.editing=true;a.begin_crop();let r=Rect::new(0,0,1200,630);assert_eq!(a.view_area(r).width(),r.width());
        let selection=Crop{x:50,y:40,w:200,h:150};a.selection=Some(selection);a.editor_tab(Action::Crop);assert_eq!(a.selection,Some(selection));assert!(!a.dirty);
    }
    #[test]fn editor_and_gallery_caption_buttons_do_not_overlap(){
        let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);a.image=Some(image());
        for gallery in [false,true]{a.gallery=gallery;a.editing=!gallery;for width in [1010,1200,1920]{let r=Rect::new(0,0,width,780);let b=a.buttons(r);for(i,p)in b.iter().enumerate(){assert!(p.rect.left>=0&&p.rect.right<=width);for q in b.iter().skip(i+1){assert!(p.rect.right<=q.rect.left||q.rect.right<=p.rect.left||p.rect.bottom<=q.rect.top||q.rect.bottom<=p.rect.top,"overlapping editor or caption control");}}}}
    }
    #[test]fn leave_dialog_answers_are_unambiguous(){
        assert!(leave_after_answer(7,||panic!("No must not save")));
        assert!(!leave_after_answer(2,||panic!("Cancel must not save")));
        assert!(!leave_after_answer(0,||panic!("Closed dialog must not save")));
        assert!(leave_after_answer(6,||true));
        assert!(!leave_after_answer(6,||false));
    }
    #[test]fn discard_exits_editor_and_reloads_original(){
        let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir=std::env::temp_dir().join(format!("rvisor-discard-{}-{stamp}",std::process::id()));
        std::fs::create_dir(&dir).unwrap();
        let path=dir.join("original.png");let src=image();decode::encode(&path,&src,"png").unwrap();
        let original_bytes=std::fs::read(&path).unwrap();let expected=decode::decode(&path,true).unwrap();
        let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);a.files=vec![path.clone()];a.image=Some(expected.clone());a.editing=true;
        a.resize_image(200,150);assert!(a.dirty);assert_eq!(a.image.as_ref().unwrap().width,200);
        assert!(!leave_after_answer(2,||false));assert!(a.editing&&a.dirty);
        assert!(!a.save_copy(path.clone()));assert!(a.editing&&a.dirty);
        if leave_after_answer(7,||panic!("No must not save")){a.exit_editor();}
        assert!(!a.editing&&!a.dirty);assert!(a.undo.is_empty()&&a.redo.is_empty()&&!a.crop&&!a.pen);
        let start=Instant::now();while a.loading&&start.elapsed().as_secs()<5{std::thread::sleep(std::time::Duration::from_millis(10));a.receive();}
        assert!(!a.loading);let restored=a.image.as_ref().unwrap();assert_eq!((restored.width,restored.height),(400,300));assert_eq!(restored.pixels,expected.pixels);assert_eq!(std::fs::read(&path).unwrap(),original_bytes);
        std::fs::remove_file(path).unwrap();std::fs::remove_dir(dir).unwrap();
    }
    #[test]fn zoom_slider_mapping_and_toolbar_bounds(){for scale in [0.03,0.10,0.25,1.0,2.0,8.0]{assert!((zoom_from_fraction(zoom_fraction(scale))-scale).abs()<1e-9);}let a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);for w in [994,1200,1920]{let r=Rect::new(0,0,w,780);let buttons=a.viewer_buttons(r);for b in &buttons{assert!(b.rect.left>=0&&b.rect.right<=w&&b.rect.top>=0&&b.rect.bottom<=r.bottom);assert!(!b.rect.contains(a.zoom_slider(r).left+10,a.zoom_slider(r).top+5));}for(i,p)in buttons.iter().enumerate(){for q in buttons.iter().skip(i+1){assert!(p.rect.right<=q.rect.left||q.rect.right<=p.rect.left||p.rect.bottom<=q.rect.top||q.rect.bottom<=p.rect.top);}}}}
    fn image()->Image{let(w,h)=(400,300);let mut pixels=Vec::with_capacity(w*h*4);for y in 0..h{for x in 0..w{pixels.extend_from_slice(&[(x%251)as u8,(y%251)as u8,80,255]);}}Image{original_width:w as u32,original_height:h as u32,width:w as u32,height:h as u32,pixels,capture_date:None}}
    #[test]fn crop_drag_zoom_apply_undo_redo(){
        let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);a.preview_rect=Some(Rect::new(0,0,1200,640));a.image=Some(image());a.editing=true;a.begin_crop();a.selection=Some(Crop{x:40,y:30,w:240,h:180});a.ratio=Ratio::FourThree;
        let expected=Crop{x:40,y:30,w:240,h:180};a.zoom_at(1.8,None);assert_eq!(a.selection,Some(expected));let d=a.dest(a.canvas_rect());let screen=crop::to_screen(expected,d,400,300);let (x,y)=(screen.left+screen.width()/2,screen.top+screen.height()/2);assert!(a.crop_press(x,y));let scale=a.scale(a.canvas_rect());a.crop_move(x+(30.0*scale).round()as i32,y+(20.0*scale).round()as i32);a.crop_gesture=None;let c=a.selection.unwrap();assert_eq!((c.x,c.y,c.w,c.h),(70,50,240,180));a.apply_crop();let im=a.image.as_ref().unwrap();assert_eq!((im.width,im.height),(240,180));assert_eq!(&im.pixels[..4],&[70,50,80,255]);a.undo_edit();assert_eq!((a.image.as_ref().unwrap().width,a.image.as_ref().unwrap().height),(400,300));a.redo_edit();assert_eq!(a.image.as_ref().unwrap().width,240);
    }
    #[test]fn resize_checks_dimensions_and_transparent_edges(){let mut i=Image{original_width:2,original_height:1,width:2,height:1,pixels:vec![255,0,0,0,0,0,255,255],capture_date:None};assert!(!i.resize_to(6000,6000));assert!(i.resize_to(3,1));assert_eq!(i.width,3);assert_eq!(i.pixels[4],0);assert_eq!(i.pixels[6],255);assert!((126..=129).contains(&i.pixels[7]));}
    #[test]fn original_save_creates_byte_identical_backup(){let stamp=std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();let dir=std::env::temp_dir().join(format!("rvisor-test-{}-{stamp}",std::process::id()));std::fs::create_dir(&dir).unwrap();let path=dir.join("test.png");let src=image();decode::encode(&path,&src,"png").unwrap();let before=std::fs::read(&path).unwrap();let mut a=App::new(ptr::null_mut(),ptr::null_mut(),ptr::null_mut(),None);a.files=vec![path.clone()];a.image=Some(src);a.editing=true;a.resize_image(200,150);a.save_original();assert!(!a.dirty,"{}",a.status);let current=decode::decode(&path,true).unwrap();assert_eq!((current.width,current.height),(200,150));let backup=std::fs::read_dir(&dir).unwrap().filter_map(Result::ok).map(|e|e.path()).find(|p|p.file_name().unwrap().to_string_lossy().starts_with(".rvisor-respaldo-")).unwrap();assert_eq!(std::fs::read(&backup).unwrap(),before);std::fs::remove_file(backup).unwrap();std::fs::remove_file(path).unwrap();std::fs::remove_dir(dir).unwrap();}
}
