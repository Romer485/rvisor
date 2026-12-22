//! Galería continua: filas de miniaturas, grupos por mes, barra de desplazamiento y teclado.
use crate::{*,theme::*,draw::*};

const EDGE:i32=20;const GAP:i32=4;const TILE:i32=188;const HEADER:i32=70;const MONTH:i32=44;
const MONTHS:[&str;12]=["enero","febrero","marzo","abril","mayo","junio","julio","agosto","septiembre","octubre","noviembre","diciembre"];
#[derive(Debug,Clone,PartialEq,Eq)] pub(crate) enum Row{Month(String),Tiles(std::ops::Range<usize>)}
/// Filas con su posición vertical dentro del contenido, en unidades de diseño.
pub(crate) struct Layout{pub rows:Vec<(i32,Row)>,pub height:i32,#[cfg_attr(not(test),allow(dead_code))] pub cols:usize,pub w:i32,pub h:i32}
/// `groups` da el mes de cada foto visible cuando se ordena por fecha.
pub(crate) fn layout(width:i32,count:usize,groups:Option<&dyn Fn(usize)->(u16,u16)>)->Layout{
    let inner=(width-EDGE*2).max(1);let cols=((inner+GAP)/(TILE+GAP)).max(1);let w=((inner-(cols-1)*GAP)/cols).max(1);let h=w*3/4;let cols=cols as usize;
    let mut rows=Vec::new();let mut y=HEADER;let mut start=0;
    while start<count{
        let end=if let Some(month)=groups{
            let m=month(start);let end=(start..count).find(|i|month(*i)!=m).unwrap_or(count);
            let name=MONTHS.get((m.1 as usize).wrapping_sub(1)).map_or_else(||"Sin fecha".to_string(),|n|{let mut c=n.chars();let first=c.next().unwrap().to_uppercase();format!("{first}{} de {}",c.as_str(),m.0)});
            rows.push((y,Row::Month(name)));y+=MONTH;end
        }else{count};
        while start<end{let next=(start+cols).min(end);rows.push((y,Row::Tiles(start..next)));y+=h+GAP;start=next}
    }
    Layout{rows,height:y+EDGE,cols,w,h}
}
impl App{
    pub(crate) fn gallery_rect(&self)->Rect{to_ui(self.canvas_rect())}
    pub(crate) fn gallery_layout(&self)->Layout{
        let month=|n:usize|self.visible.get(n).and_then(|i|self.times.get(*i)).map_or((0,0),|t|local_month(*t));
        let by_date=matches!(self.settings.order,Order::Newest|Order::Oldest);
        layout(self.gallery_rect().width(),self.visible.len(),if by_date{Some(&month)}else{None})
    }
    pub(crate) fn update_visible(&mut self){
        let query=self.query.trim().to_lowercase();
        self.visible=self.files.iter().enumerate().filter(|(_,p)|query.is_empty()||path_name(p).to_lowercase().contains(&query)).map(|(i,_)|i).collect();
    }
    /// (índice de archivo, rectángulo) de las miniaturas que tocan la pantalla.
    pub(crate) fn tiles(&self)->Vec<(usize,Rect)>{self.tiles_between(0,self.gallery_rect().bottom)}
    fn tiles_between(&self,top:i32,bottom:i32)->Vec<(usize,Rect)>{
        let l=self.gallery_layout();let mut out=Vec::new();
        for (y,row) in &l.rows{let y=y-self.scroll;if y>=bottom{break}
            if let Row::Tiles(range)=row{if y+l.h>top{for(c,n)in range.clone().enumerate(){let x=EDGE+c as i32*(l.w+GAP);out.push((self.visible[n],Rect::new(x,y,x+l.w,y+l.h)));}}}}
        out
    }
    fn max_scroll(&self,l:&Layout)->i32{(l.height-self.gallery_rect().bottom).max(0)}
    pub(crate) fn scroll_to(&mut self,y:i32){let l=self.gallery_layout();self.scroll=y.clamp(0,self.max_scroll(&l));self.want_gallery_thumbs();self.redraw();}
    pub(crate) fn want_gallery_thumbs(&mut self){
        let h=self.gallery_rect().bottom;let mut list:Vec<PathBuf>=self.tiles().iter().map(|(i,_)|self.files[*i].clone()).collect();
        for (i,r) in self.tiles_between(-h/2,h*2){if r.top>=h||r.bottom<=0{list.push(self.files[i].clone())}}
        self.thumbs.want(&list);
    }
    /// Zona y pulgar de la barra de desplazamiento.
    pub(crate) fn scroll_bar(&self)->Option<(Rect,Rect)>{
        let r=self.gallery_rect();let l=self.gallery_layout();let max=self.max_scroll(&l);if max==0{return None}
        let track=Rect::new(r.right-14,4,r.right-2,r.bottom-4);let h=(track.height()*r.bottom/l.height).clamp(36,track.height());
        let y=track.top+((track.height()-h)as i64*i64::from(self.scroll)/i64::from(max))as i32;
        Some((track,Rect::new(track.left,y,track.right,y+h)))
    }
    pub(crate) fn scroll_drag(&mut self,y:i32,grip:i32){
        if let Some((track,thumb))=self.scroll_bar(){let l=self.gallery_layout();let room=(track.height()-thumb.height()).max(1);let y=(i64::from(y-grip-track.top)*i64::from(self.max_scroll(&l))/i64::from(room))as i32;self.scroll_to(y)}
    }
    fn show_selected(&mut self){
        let l=self.gallery_layout();let Some(n)=self.visible.iter().position(|i|*i==self.index)else{return};
        if let Some((y,_))=l.rows.iter().find(|(_,r)|matches!(r,Row::Tiles(t)if t.contains(&n))){
            let view=self.gallery_rect().bottom;let y=*y;
            let to=if y-MONTH<self.scroll{y-MONTH-8}else if y+l.h>self.scroll+view{y+l.h+12-view}else{self.scroll};
            self.scroll_to(if y<=HEADER+MONTH{0}else{to});
        }
    }
    /// Mueve la selección; devuelve false si la tecla no es de la galería.
    pub(crate) fn gallery_key(&mut self,key:usize)->bool{
        if self.visible.is_empty(){return false}
        let l=self.gallery_layout();let last=self.visible.len()-1;let n=self.visible.iter().position(|i|*i==self.index).unwrap_or(0);
        let row=l.rows.iter().position(|(_,r)|matches!(r,Row::Tiles(t)if t.contains(&n))).unwrap_or(0);
        let page=(self.gallery_rect().bottom/(l.h+GAP)).max(1)as usize;
        // Subir o bajar conserva la columna aunque haya títulos de mes entre filas.
        let vertical=|down:bool,steps:usize|{
            let Row::Tiles(cur)=&l.rows[row].1 else{return n};let col=n-cur.start;
            let ranges:Vec<_>=l.rows.iter().filter_map(|(_,r)|if let Row::Tiles(t)=r{Some(t.clone())}else{None}).collect();
            let at=ranges.iter().position(|t|t==cur).unwrap_or(0);let to=if down{(at+steps).min(ranges.len()-1)}else{at.saturating_sub(steps)};
            (ranges[to].start+col).min(ranges[to].end-1)
        };
        let next=match key{0x25=>n.saturating_sub(1),0x27=>(n+1).min(last),0x26=>vertical(false,1),0x28=>vertical(true,1),0x21=>vertical(false,page),0x22=>vertical(true,page),0x24=>0,0x23=>last,_=>return false};
        self.index=self.visible[next];self.show_selected();self.redraw();true
    }
    pub(crate) fn show_gallery(&mut self){
        self.flush_turn();self.clear_edit();self.stop_slide();self.stop_animation();self.stash();
        self.gallery=true;self.id=self.id.wrapping_add(1);self.loading=false;self.upgrading=false;self.image=None;self.display_copy=None;self.quality_frame=None;self.info=false;
        self.status.clear();self.engine="GDI";
        if let Some(r)=self.renderer.as_mut(){r.release_texture();}
        self.update_visible();
        unsafe{SetWindowTextW(self.hwnd,wide("Rvisor | Galería").as_ptr());resize_search(self);}
        self.layout_now();self.show_selected();self.scroll_to(self.scroll);
    }
    pub(crate) fn set_order(&mut self,order:Order){
        self.settings.order=order;self.settings.save();self.sort_files();self.update_visible();
        if self.gallery{self.scroll=0;self.show_selected();self.scroll_to(self.scroll)}else{self.refresh_filmstrip();self.prepare_neighbours()}
        self.redraw();
    }
    pub(crate) unsafe fn paint_gallery(&self,dc:Hdc){
        let r=self.gallery_rect();
        let title=self.folder.as_ref().and_then(|p|p.file_name()).map(|p|p.to_string_lossy().into_owned()).unwrap_or_else(||"Galería".into());
        if HEADER>self.scroll{
            label(dc,&title,Rect::new(EDGE,8-self.scroll,r.right-EDGE,42-self.scroll),fore(),24,600,0);
            let n=self.visible.len();label(dc,&format!("{n} {}",if n==1{"foto"}else{"fotos"}),Rect::new(EDGE,41-self.scroll,r.right-EDGE,62-self.scroll),muted(),13,400,0);
        }
        if self.visible.is_empty(){
            let y=r.height()/2;let(t,s)=if self.files.is_empty(){("No hay fotos en esta carpeta","Elige otra carpeta con el botón de arriba.")}else{("Sin resultados","Prueba con otro nombre.")};
            label(dc,t,Rect::new(20,y-35,r.right-20,y+5),fore(),24,600,1);label(dc,s,Rect::new(20,y+7,r.right-20,y+39),muted(),15,400,1);return
        }
        for (y,row) in &self.gallery_layout().rows{let y=y-self.scroll;if y>r.bottom{break}if let Row::Month(name)=row{if y+MONTH>0{label(dc,name,Rect::new(EDGE,y+8,r.right-EDGE,y+MONTH-4),fore(),16,600,0);}}}
        for (index,tile) in self.tiles(){
            let path=&self.files[index];let px=to_px(tile);
            match self.thumbs.get(path){
                Some(Ok(im))=>draw_cover(dc,im,px),
                other=>{fill_px(dc,px,control());label_font(dc,if other.is_some(){"\u{E7BA}"}else{"\u{E91B}"},tile,disabled(),26,400,1,ICONS);}
            }
            let hover=self.hover_tile==Some(index);let selected=index==self.index;
            if hover||selected{
                let strip=Rect::new(tile.left,tile.bottom-28,tile.right,tile.bottom);shade_px(dc,to_px(strip),150);
                label(dc,&path_name(path),Rect::new(strip.left+9,strip.top,strip.right-9,strip.bottom),rgb(255,255,255),13,400,0);
            }
            if selected{outline_px(dc,px,accent(),dp(3));}else if hover{outline_px(dc,px,fore(),dp(1));}
        }
        if let Some((_,thumb))=self.scroll_bar(){rounded(dc,Rect::new(thumb.left+3,thumb.top,thumb.right-3,thumb.bottom),if self.scroll_grip.is_some(){muted()}else{disabled()},6);}
    }
}
#[cfg(test)]mod tests{
    use super::*;
    #[test]fn rows_cover_every_photo_once_without_overlap(){
        for width in[300,820,1536,2400]{for count in[0usize,1,7,1000]{for dated in[false,true]{
            let month=|i:usize|(2026,1+(i/9%12)as u16);let l=layout(width,count,if dated{Some(&month)}else{None});
            let mut next=0;let mut bottom=0;
            for (y,row) in &l.rows{assert!(*y>=bottom);match row{Row::Month(_)=>bottom=y+MONTH,Row::Tiles(t)=>{assert_eq!(t.start,next);assert!(t.len()<=l.cols&&!t.is_empty());if dated{assert!(t.clone().all(|i|month(i)==month(t.start)));}next=t.end;bottom=y+l.h}}}
            assert_eq!(next,count);assert!(l.height>=bottom);assert!(EDGE*2+l.cols as i32*l.w+(l.cols as i32-1)*GAP<=width.max(EDGE*2+l.w));
        }}}
    }
    #[test]fn month_titles_are_readable(){let l=layout(900,1,Some(&|_|(2026,12)));assert_eq!(l.rows[0].1,Row::Month("Diciembre de 2026".into()));}
}
