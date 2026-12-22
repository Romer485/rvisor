//! Lectura en segundo plano: foto actual, fotos vecinas, animaciones y miniaturas.
use crate::{anim::{self,Animation},decode::{self,Image},win::*};
use std::{collections::{HashMap,HashSet,VecDeque},path::{Path,PathBuf},sync::{mpsc,Arc,Condvar,Mutex},time::Instant};

#[derive(Clone,Copy)] pub enum Job{Image{full:bool},Frames}
pub enum Output{Image(Result<Image,String>),Ahead(Image),Frames(Option<Animation>)}
struct Request{id:u64,path:PathBuf,job:Job}
pub struct Ready{pub id:u64,pub path:PathBuf,pub output:Output,pub ms:u128}
pub struct Loader{tx:mpsc::Sender<Request>,ahead:mpsc::Sender<(u64,Vec<PathBuf>)>,pub rx:mpsc::Receiver<Ready>}
fn notify(target:usize,msg:u32){if target!=0{unsafe{PostMessageW(target as Hwnd,msg,0,0);}}}
impl Loader{
    pub fn new(hwnd:Hwnd)->Self{
        let target=hwnd as usize;let(results,rx)=mpsc::channel();
        let(tx,requests)=mpsc::channel::<Request>();let out=results.clone();
        std::thread::spawn(move||while let Ok(mut r)=requests.recv(){
            while let Ok(next)=requests.try_recv(){r=next} // solo interesa la última foto pedida
            let start=Instant::now();
            let output=match r.job{Job::Image{full}=>Output::Image(decode::decode(&r.path,full)),Job::Frames=>Output::Frames(anim::load(&r.path))};
            if out.send(Ready{id:r.id,path:r.path,output,ms:start.elapsed().as_millis()}).is_err(){break}notify(target,WM_LOADED);
        });
        let(ahead,lists)=mpsc::channel::<(u64,Vec<PathBuf>)>();
        std::thread::spawn(move||{let mut list=VecDeque::new();let mut epoch=0;loop{
            while let Ok((e,next))=lists.try_recv(){epoch=e;list=VecDeque::from(next)}
            let Some(path)=list.pop_front()else{match lists.recv(){Ok((e,next))=>{epoch=e;list=next.into();continue},Err(_)=>break}};
            if let Ok(im)=decode::decode(&path,false){if results.send(Ready{id:epoch,path,output:Output::Ahead(im),ms:0}).is_err(){break}notify(target,WM_LOADED);}
        }});
        Self{tx,ahead,rx}
    }
    pub fn request(&self,id:u64,path:PathBuf,job:Job)->bool{self.tx.send(Request{id,path,job}).is_ok()}
    /// `epoch` vuelve en `Ready::id`: descarta lo leído antes de que Rvisor escribiera un archivo.
    pub fn prepare(&self,epoch:u64,list:Vec<PathBuf>){let _=self.ahead.send((epoch,list));}
}

#[derive(Default)] struct Pool{queue:VecDeque<PathBuf>,busy:HashSet<PathBuf>,closed:bool}
type Shared=Arc<(Mutex<Pool>,Condvar)>;
type Thumb=(PathBuf,Result<Image,String>);
/// Miniaturas con memoria acotada: se descartan las que llevan más tiempo sin verse.
pub struct Thumbs{shared:Shared,rx:mpsc::Receiver<Thumb>,cache:HashMap<PathBuf,(Result<Image,String>,u64)>,stale:HashSet<PathBuf>,clock:u64}
const KEEP:usize=260;
impl Thumbs{
    pub fn new(hwnd:Hwnd)->Self{
        let shared:Shared=Arc::default();let(tx,rx)=mpsc::channel();let target=hwnd as usize;
        for _ in 0..std::thread::available_parallelism().map_or(1,|n|n.get()).saturating_sub(1).clamp(1,4){
            let shared=shared.clone();let tx=tx.clone();
            std::thread::spawn(move||loop{
                let path={let mut p=shared.0.lock().unwrap();loop{if p.closed{return}if let Some(x)=p.queue.pop_front(){p.busy.insert(x.clone());break x}p=shared.1.wait(p).unwrap();}};
                let result=decode::thumbnail(&path);
                if tx.send((path,result)).is_err(){return}notify(target,WM_THUMBNAIL);
            });
        }
        Self{shared,rx,cache:HashMap::new(),stale:HashSet::new(),clock:0}
    }
    /// Pide estas miniaturas, en orden; lo que estaba en espera y ya no se ve se olvida.
    pub fn want(&mut self,paths:&[PathBuf]){
        self.clock+=1;let mut missing=VecDeque::new();
        for p in paths{if let Some(t)=self.cache.get_mut(p){t.1=self.clock}else{missing.push_back(p.clone())}}
        let mut pool=self.shared.0.lock().unwrap();missing.retain(|p|!pool.busy.contains(p));pool.queue=missing;drop(pool);self.shared.1.notify_all();
    }
    pub fn receive(&mut self){
        while let Ok((path,result))=self.rx.try_recv(){let mut pool=self.shared.0.lock().unwrap();pool.busy.remove(&path);
            // Se leyó antes de cambiar el archivo: se pide otra vez.
            if self.stale.remove(&path){pool.queue.push_front(path);drop(pool);self.shared.1.notify_all();continue}
            drop(pool);self.cache.insert(path,(result,self.clock));}
        if self.cache.len()>KEEP{let mut ages:Vec<u64>=self.cache.values().map(|t|t.1).collect();ages.sort_unstable();let limit=ages[ages.len()-KEEP];let now=self.clock;self.cache.retain(|_,t|t.1>=limit||t.1==now);}
    }
    pub fn get(&self,path:&Path)->Option<&Result<Image,String>>{self.cache.get(path).map(|t|&t.0)}
    pub fn forget(&mut self,path:&Path){self.cache.remove(path);if self.shared.0.lock().unwrap().busy.contains(path){self.stale.insert(path.to_path_buf());}}
    pub fn clear(&mut self){self.cache.clear();}
}
impl Drop for Thumbs{fn drop(&mut self){if let Ok(mut p)=self.shared.0.lock(){p.closed=true}self.shared.1.notify_all();}}
