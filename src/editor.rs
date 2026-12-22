//! Editor: todo se ve al instante y nada toca los píxeles hasta guardar,
//! cambiar de recorte a otra herramienta o dibujar.
use crate::{*,theme::*,draw::*};

/// Hasta aquí se edita a tamaño original.
pub(crate) const EDIT_MAX:u64=65_000_000;
#[derive(Clone,Copy,Debug,Default,PartialEq,Eq)] pub(crate) struct Tone{pub filter:Adjustments,pub tuning:Adjustments,pub angle:i32}
impl Tone{
    fn colors(self,pixels:&mut[u8]){self.filter.apply(pixels);self.tuning.apply(pixels)}
    pub fn neutral(self)->bool{self==Self::default()}
}
/// Un paso del historial. `image` solo existe si el paso cambió los píxeles.
pub(crate) struct Step{image:Option<Image>,dirty:bool,tone:Tone,selection:Option<Crop>}
#[derive(Clone,Copy,PartialEq,Eq,Debug)] pub(crate) enum Tool{Crop,Adjust,Filters,Pen}
const FILTERS:[&str;6]=["Original","Vivo","Cálido","Frío","Monocromo","Suave"];

impl App{
    pub(crate) fn enter_editor(&mut self){
        if self.editing||self.gallery||self.loading||self.image.is_none(){return}
        self.stop_slide();self.stop_animation();self.info=false;self.flush_turn();
        let Some((pixels,full))=self.image.as_ref().map(|i|(u64::from(i.original_width)*u64::from(i.original_height),i.is_full()))else{return};
        if pixels>EDIT_MAX{self.status=format!("Esta foto tiene {} megapíxeles; se pueden editar hasta {}.",pixels/1_000_000,EDIT_MAX/1_000_000);self.redraw()}
        else if full{self.start_editing()}else{self.edit_pending=true;self.request(true)}
    }
    pub(crate) fn start_editing(&mut self){self.shown=None;self.editing=true;self.fit=true;self.pan=(0,0);self.dirty=self.turns!=0;self.status.clear();self.crop=false;self.begin_crop();}
    fn tool(&self)->Tool{if self.crop{Tool::Crop}else if self.pen{Tool::Pen}else if self.filters{Tool::Filters}else{Tool::Adjust}}
    /// Los píxeles cambiaron: las vistas derivadas ya no sirven.
    fn image_changed(&mut self){self.adjust_base=None;self.adjust_preview=None;self.filter_thumbs.clear();self.compare=false;self.update_preview();}
    fn full_crop(&self)->Option<Crop>{self.image.as_ref().map(|i|Crop::full(i.width,i.height))}
    fn push(stack:&mut VecDeque<Step>,step:Step){
        stack.push_back(step);
        while stack.len()>1&&(stack.len()>40||stack.iter().filter_map(|s|s.image.as_ref()).map(|i|i.pixels.len()).sum::<usize>()>420*1024*1024){stack.pop_front();}
    }
    fn step(&self,image:Option<Image>)->Step{Step{image,dirty:self.dirty,tone:self.tone,selection:if self.crop{self.selection}else{None}}}
    /// Guarda en el historial el estado previo a un cambio de color o ángulo.
    pub(crate) fn remember_tone(&mut self){if self.editing{let s=self.step(None);Self::push(&mut self.undo,s);self.redo.clear();}}
    pub(crate) fn snapshot(&mut self)->bool{
        if !self.editing||!self.image.as_ref().is_some_and(Image::is_full){return false}
        let s=self.step(self.image.clone());Self::push(&mut self.undo,s);self.redo.clear();true
    }
    fn swap_step(&mut self,mut step:Step)->Step{
        let back=self.step(None);let back=Step{image:step.image.take().and_then(|im|self.image.replace(im)),..back};
        self.dirty=step.dirty;self.tone=step.tone;self.fit=true;self.pan=(0,0);self.crop_gesture=None;
        if self.crop{self.selection=step.selection.or_else(||self.full_crop());self.ratio=Ratio::Free;}
        if back.image.is_some(){self.image_changed()}else{self.update_preview()}back
    }
    pub(crate) fn undo_edit(&mut self){if let Some(s)=self.undo.pop_back(){let b=self.swap_step(s);Self::push(&mut self.redo,b);self.status="Cambio deshecho".into();self.touch()}}
    pub(crate) fn redo_edit(&mut self){if let Some(s)=self.redo.pop_back(){let b=self.swap_step(s);Self::push(&mut self.undo,b);self.status="Cambio rehecho".into();self.touch()}}
    /// Giros y volteos de 90°. El recorte y el ángulo pendientes giran con la foto.
    pub(crate) fn turn_edit(&mut self,a:Action){
        if !self.snapshot(){return}
        let Some(im)=self.image.as_mut()else{return};let(w,h)=(im.width,im.height);let sel=self.selection;
        let right=|c:Crop,h:u32|Crop{x:h-c.y-c.h,y:c.x,w:c.h,h:c.w};
        let next=match a{
            Action::Rotate=>{im.rotate_clockwise();sel.map(|c|right(c,h))}
            Action::RotateLeft=>{for _ in 0..3{im.rotate_clockwise()}sel.map(|c|Crop{x:c.y,y:w-c.x-c.w,w:c.h,h:c.w})}
            Action::Flip=>{im.flip_horizontal();self.tone.angle=-self.tone.angle;sel.map(|c|Crop{x:w-c.x-c.w,..c})}
            _=>{im.flip_vertical();self.tone.angle=-self.tone.angle;sel.map(|c|Crop{y:h-c.y-c.h,..c})}
        };
        if matches!(a,Action::Rotate|Action::RotateLeft){self.ratio=match self.ratio{Ratio::Square=>Ratio::Square,Ratio::Wide=>Ratio::Portrait,Ratio::Portrait=>Ratio::Wide,_=>Ratio::Free};}
        self.selection=next;self.dirty=true;self.crop_gesture=None;self.pan=(0,0);self.status.clear();self.image_changed();self.touch();
    }
    pub(crate) fn resize_image(&mut self,w:u32,h:u32){
        if self.image.as_ref().is_some_and(|i|(i.width,i.height)==(w,h)){return}if !self.snapshot(){return}
        if self.image.as_mut().is_some_and(|i|i.resize_to(w,h)){self.dirty=true;if self.crop{self.selection=self.full_crop();}self.fit=true;self.pan=(0,0);self.status=format!("Tamaño nuevo: {w} × {h}");self.image_changed();self.touch();}
    }
    pub(crate) fn reset_edit(&mut self){self.clear_edit();self.fit=true;self.pan=(0,0);self.edit_pending=true;self.request(true);}
    pub(crate) fn exit_editor(&mut self){self.clear_edit();self.fit=true;self.pan=(0,0);self.request(false);}
    pub(crate) fn begin_crop(&mut self){
        if !self.editing||self.crop{return}
        self.crop=true;self.pen=false;self.filters=false;self.compare=false;self.fit=true;self.pan=(0,0);self.selection=self.full_crop();self.crop_gesture=None;self.touch();
    }
    pub(crate) fn set_ratio(&mut self,ratio:Ratio){self.ratio=ratio;if let Some(im)=self.image.as_ref(){self.selection=Some(self.selection.unwrap_or(Crop::full(im.width,im.height)).reaspect(ratio,im.width,im.height));}self.redraw();}
    pub(crate) fn crop_press(&mut self,x:i32,y:i32)->bool{
        let Some(im)=self.image.as_ref()else{return false};let d=self.dest(self.canvas_rect());let near=dp(16);
        let Some(p)=crop::map_boundary(x,y,d,im.width,im.height)else{return false};let hit=|cx:i32,cy:i32|(x-cx).abs()<=near&&(y-cy).abs()<=near;
        if let Some(c)=self.selection{
            let s=crop::to_screen(c,d,im.width,im.height);let(mx,my)=((s.left+s.right)/2,(s.top+s.bottom)/2);
            for(cx,cy,corner)in[(s.left,s.top,Corner::TL),(s.right,s.top,Corner::TR),(s.left,s.bottom,Corner::BL),(s.right,s.bottom,Corner::BR)]{if hit(cx,cy){self.crop_gesture=Some(Gesture::Resize{anchor:c.anchor(corner)});return true}}
            for(cx,cy,edge)in[(s.left,my,Edge::Left),(s.right,my,Edge::Right),(mx,s.top,Edge::Top),(mx,s.bottom,Edge::Bottom)]{if hit(cx,cy){self.crop_gesture=Some(Gesture::Edge{edge,crop:c});return true}}
            if s.contains(x,y){self.crop_gesture=Some(Gesture::Move{start:p,crop:c});return true}
        }
        if d.contains(x,y){self.crop_gesture=Some(Gesture::Resize{anchor:p});return true}false
    }
    pub(crate) fn crop_move(&mut self,x:i32,y:i32){
        let Some(im)=self.image.as_ref()else{return};let Some(g)=self.crop_gesture else{return};let Some(p)=crop::map_boundary(x,y,self.dest(self.canvas_rect()),im.width,im.height)else{return};
        let next=match g{Gesture::Move{start,crop}=>Some(crop.shift((p.0-start.0,p.1-start.1),im.width,im.height)),Gesture::Resize{anchor}=>crop::drag(anchor,p,im.width,im.height,self.ratio),Gesture::Edge{edge,crop:c}=>Some(crop::drag_edge(c,edge,p,im.width,im.height,self.ratio))};
        if let Some(c)=next{self.selection=Some(c);self.interaction();self.redraw();}
    }
    pub(crate) fn pending_crop(&self)->bool{self.crop&&self.selection.is_some_and(|c|Some(c)!=self.full_crop())}
    pub(crate) fn has_changes(&self)->bool{self.editing&&(self.dirty||self.pending_crop()||!self.tone.neutral())}
    /// La foto con todo lo pendiente aplicado, sin modificar el estado.
    pub(crate) fn flattened(&self)->Option<Image>{
        let im=self.image.as_ref()?;let mut out=if self.tone.angle!=0{adjustments::straightened(im,self.tone.angle as f32)}else{im.clone()};
        if self.pending_crop(){let c=self.selection?;if !out.crop(c.x,c.y,c.w,c.h){return None}}
        self.tone.colors(&mut out.pixels);Some(out)
    }
    pub(crate) fn commit_pending(&mut self){
        if !self.editing||(self.tone.neutral()&&!self.pending_crop()){return}
        let Some(out)=self.flattened()else{return};
        let mut step=self.step(None);step.image=self.image.replace(out);Self::push(&mut self.undo,step);self.redo.clear();
        self.tone=Tone::default();self.dirty=true;self.fit=true;self.pan=(0,0);if self.crop{self.selection=self.full_crop();}self.image_changed();self.touch();
    }
    /// Aplica solo recorte y ángulo; los colores siguen editables.
    fn commit_geometry(&mut self){
        if self.tone.angle==0&&!self.pending_crop(){return}
        let keep=self.tone;let mut step=self.step(None);self.tone=Tone{angle:keep.angle,..Tone::default()};
        let Some(out)=self.flattened()else{self.tone=keep;return};
        step.image=self.image.replace(out);Self::push(&mut self.undo,step);self.redo.clear();self.tone=Tone{angle:0,..keep};self.dirty=true;self.selection=self.full_crop();self.image_changed();
    }
    pub(crate) fn update_preview(&mut self){
        if !self.editing||self.tone.neutral(){self.adjust_preview=None;self.compare=false;self.touch();return}
        if self.adjust_base.is_none(){self.adjust_base=self.image.as_ref().map(adjustments::preview_base);}
        if let Some(base)=self.adjust_base.as_ref(){let mut out=if self.tone.angle!=0{adjustments::straightened(base,self.tone.angle as f32)}else{base.clone()};self.tone.colors(&mut out.pixels);self.adjust_preview=Some(out);}
        self.compare=false;self.touch();
    }
    pub(crate) fn set_filter(&mut self,n:usize){let next=Adjustments::preset(n);if self.tone.filter!=next{self.remember_tone();self.tone.filter=next;self.update_preview();}}
    pub(crate) fn editor_tab(&mut self,tool:Tool){
        if !self.editing||tool==self.tool(){return}
        self.commit_geometry();if tool==Tool::Pen{self.commit_pending();}
        self.crop=false;self.selection=None;self.crop_gesture=None;self.pen=tool==Tool::Pen;self.filters=tool==Tool::Filters;self.compare=false;self.status.clear();
        if tool==Tool::Crop{self.begin_crop()}self.fit=true;self.pan=(0,0);self.touch();
    }
    pub(crate) fn stroke(&mut self,from:(u32,u32),to:(u32,u32)){
        let color=PEN_COLORS[self.pen_color];let Some(im)=self.image.as_mut()else{return};
        // Cápsula suavizada entre los dos puntos.
        let radius=(im.width.max(im.height)as f32/[520.0,220.0,100.0][self.pen_size]).max(1.5);let(ax,ay,bx,by)=(from.0 as f32,from.1 as f32,to.0 as f32,to.1 as f32);
        let(dx,dy)=(bx-ax,by-ay);let len=(dx*dx+dy*dy).max(1e-6);let pad=radius.ceil()as i32+1;
        for y in (from.1.min(to.1)as i32-pad).max(0)..=(from.1.max(to.1)as i32+pad).min(im.height as i32-1){for x in (from.0.min(to.0)as i32-pad).max(0)..=(from.0.max(to.0)as i32+pad).min(im.width as i32-1){
            let(px,py)=(x as f32-ax,y as f32-ay);let t=((px*dx+py*dy)/len).clamp(0.0,1.0);let a=(radius-(px-t*dx).hypot(py-t*dy)+0.5).clamp(0.0,1.0);if a<=0.0{continue}
            let i=(y as usize*im.width as usize+x as usize)*4;let p=&mut im.pixels[i..i+4];let under=p[3]as f32/255.0*(1.0-a);let total=a+under;
            for c in 0..3{p[c]=((color[c]as f32*a+p[c]as f32*under)/total).round()as u8;}p[3]=(total*255.0).round()as u8;
        }}
        self.dirty=true;self.adjust_base=None;self.filter_thumbs.clear();self.touch();
    }
    // --- Barras ---
    pub(crate) fn crop_bar(&self,r:Rect)->(i32,i32){((r.right-664)/2,r.bottom-VIEW_BOTTOM-CROP_BAR)}
    pub(crate) fn angle_track(&self,r:Rect)->Rect{let(x,y)=self.crop_bar(r);Rect::new(x+262,y+14,x+484,y+42)}
    pub(crate) fn set_angle(&mut self,r:Rect,x:i32){
        let t=self.angle_track(r);let mut v=(((x-t.left)as f64/t.width().max(1)as f64).clamp(0.0,1.0)*90.0-45.0).round()as i32;if v.abs()<=1{v=0}
        if v!=self.tone.angle{self.tone.angle=v;self.interaction();self.update_preview();}
    }
    pub(crate) fn editor_buttons(&self,r:Rect)->Vec<Button>{
        let has=self.image.is_some()&&!self.loading;let changed=has&&self.has_changes();let mut v=Vec::new();
        for(x,name,action,on)in[(12,"Volver",Action::Leave,true),(56,"Deshacer",Action::Undo,!self.undo.is_empty()),(94,"Rehacer",Action::Redo,!self.redo.is_empty()),(132,"Restablecer",Action::Reset,changed)]{v.push(Button::new(x,7,36,36,name,action,false,on));}
        let save=r.right-262;v.push(Button::new(save,8,104,34,"Guardar",Action::SaveMenu,false,has));
        let w=((save-190)/4).min(112);let x=((r.right-w*4)/2).min(save-12-w*4).max(178);
        for(k,(name,action,tool))in[("Recortar",Action::Crop,Tool::Crop),("Ajustar",Action::AdjustTab,Tool::Adjust),("Filtros",Action::Filters,Tool::Filters),("Dibujar",Action::Pen,Tool::Pen)].into_iter().enumerate(){v.push(Button::new(x+k as i32*w+2,7,w-4,34,name,action,self.tool()==tool,has));}
        if self.crop{
            let(x,y)=self.crop_bar(r);
            for(k,(name,action))in[("Girar a la izquierda",Action::RotateLeft),("Girar a la derecha",Action::Rotate),("Voltear horizontal",Action::Flip),("Voltear vertical",Action::FlipV)].into_iter().enumerate(){v.push(Button::new(x+k as i32*42,y+10,38,36,name,action,false,has));}
            v.push(Button::new(x+544,y+11,120,34,ratio_name(self.ratio),Action::RatioMenu,self.ratio!=Ratio::Free,has));
        }
        v.extend(self.zoom_buttons(r));v.extend(self.caption_buttons(r));v
    }
    pub(crate) unsafe fn paint_editor_chrome(&self,dc:Hdc,r:Rect){
        fill(dc,Rect::new(0,0,r.right,VIEW_TOP),surface());
        if self.crop{let(x,y)=self.crop_bar(r);fill(dc,Rect::new(0,y,r.right,y+CROP_BAR),surface());line(dc,0,y,r.right,y,border());
            let t=self.angle_track(r);label(dc,"Enderezar",Rect::new(x+186,y,t.left-4,y+CROP_BAR),muted(),13,400,0);
            slider(dc,t,0.5,f64::from(self.tone.angle+45)/90.0,true);label(dc,&format!("{}°",self.tone.angle),Rect::new(x+490,y,x+534,y+CROP_BAR),if self.tone.angle!=0{accent()}else{muted()},13,400,2);
        }
        let bottom=Rect::new(0,r.bottom-VIEW_BOTTOM,r.right,r.bottom);fill(dc,bottom,surface());line(dc,0,bottom.top,r.right,bottom.top,border());
        let dims=if self.crop{self.selection.map(|c|(c.w,c.h))}else{self.image.as_ref().map(|i|(i.width,i.height))}.map(|(w,h)|format!("{w} × {h}")).unwrap_or_default();
        let hint=self.hover.map(action_hint).filter(|s|!s.is_empty()).or((!self.status.is_empty()).then_some(self.status.as_str())).map(str::to_string)
            .unwrap_or_else(||if self.has_changes(){format!("{dims}   ·   Cambios sin guardar")}else{dims});
        label(dc,&hint,Rect::new(18,bottom.top,r.right-360,bottom.bottom),muted(),13,400,0);
        for b in self.editor_buttons(r){button(dc,&b,self.hover);}self.paint_zoom(dc,r);
    }
    // --- Panel lateral ---
    pub(crate) fn adjust_track(&self,r:Rect,i:usize)->Rect{let y=52+i as i32*56;Rect::new(r.right-SIDE+18,y+24,r.right-18,y+44)}
    pub(crate) fn update_adjust_slider(&mut self,r:Rect,i:usize,x:i32){
        if i>=5||!self.editing||self.tool()!=Tool::Adjust{return}
        let t=self.adjust_track(r,i);let mut v=(((x-t.left)as f64/t.width().max(1)as f64).clamp(0.0,1.0)*200.0-100.0).round()as i32;if v.abs()<=2{v=0}
        if self.tone.tuning.0[i]!=v{self.tone.tuning.0[i]=v;self.update_preview();}
    }
    fn filter_tile(&self,r:Rect,i:usize)->Rect{let x=r.right-SIDE+18;let w=126;let(x,y)=(x+(i%2)as i32*(w+8),52+(i/2)as i32*110);Rect::new(x,y,x+w,y+84)}
    pub(crate) fn editor_side(&self,r:Rect)->Vec<Button>{
        let x=r.right-SIDE+18;let w=SIDE-36;let mut v=Vec::new();
        match self.tool(){
            Tool::Crop=>{}
            Tool::Pen=>{for n in 0..6u8{v.push(Button::new(x+n as i32*44,82,38,38,"",Action::PenColor(n),self.pen_color==n as usize,true));}for n in 0..3u8{v.push(Button::new(x+n as i32*60,162,52,38,"",Action::PenSize(n),self.pen_size==n as usize,true));}}
            Tool::Filters=>{for i in 0..6{let t=self.filter_tile(r,i);v.push(Button::new(t.left,t.top,t.width(),t.height()+22,FILTERS[i],Action::Filter(i as u8),self.tone.filter==Adjustments::preset(i),true));}v.push(self.compare_button(x,390,w));}
            Tool::Adjust=>{v.push(self.compare_button(x,342,w));v.push(Button::new(x,382,w,34,"Quitar ajustes",Action::CancelAdjust,false,!self.tone.tuning.is_neutral()));v.push(Button::new(x,422,w,34,"Cambiar tamaño…",Action::ResizeCustom,false,true));}
        }v
    }
    fn compare_button(&self,x:i32,y:i32,w:i32)->Button{Button::new(x,y,w,34,if self.compare{"Ver con cambios"}else{"Ver original"},Action::Compare,self.compare,!self.tone.neutral())}
    fn make_filter_thumbs(&mut self){
        if !self.filters||!self.filter_thumbs.is_empty(){return}
        if let Some(im)=self.image.as_ref(){let f=(260.0/im.width.max(im.height)as f64).min(1.0);let size=|v:u32|((v as f64*f)as u32).max(1);
            // Primero a la vista previa y luego a miniatura, para que no salga dentada.
            let base=adjustments::preview_base(im);if let Some(small)=base.shrunk(size(im.width),size(im.height)){self.filter_thumbs=(0..6).map(|i|{let mut t=small.clone();Adjustments::preset(i).apply(&mut t.pixels);t}).collect();}}
    }
    pub(crate) unsafe fn paint_editor(&mut self,dc:Hdc,r:Rect){
        self.make_filter_thumbs();
        let left=r.right-SIDE;fill(dc,Rect::new(left,0,r.right,r.bottom),surface());line(dc,left,0,left,r.bottom,border());let x=left+18;let end=r.right-18;
        label(dc,match self.tool(){Tool::Pen=>"Dibujar",Tool::Filters=>"Filtros",_=>"Ajustar"},Rect::new(x,10,end,44),fore(),20,600,0);
        match self.tool(){
            Tool::Pen=>{label(dc,"Color",Rect::new(x,54,end,78),muted(),13,400,0);label(dc,"Grosor",Rect::new(x,134,end,158),muted(),13,400,0);label(dc,"Ctrl + Z quita el último trazo.",Rect::new(x,212,end,238),muted(),13,400,0);}
            Tool::Filters=>for i in 0..6{let t=self.filter_tile(r,i);let on=self.tone.filter==Adjustments::preset(i);
                if let Some(im)=self.filter_thumbs.get(i){draw_cover(dc,im,to_px(t));}else{fill(dc,t,control());}
                if on{outline_px(dc,to_px(t),accent(),dp(3));}else if self.hover==Some(Action::Filter(i as u8)){outline_px(dc,to_px(t),fore(),dp(1));}
                label(dc,FILTERS[i],Rect::new(t.left,t.bottom+1,t.right,t.bottom+21),if on{accent()}else{fore()},13,if on{600}else{400},1);},
            _=>for(i,name)in adjustments::LABELS.iter().enumerate(){
                let t=self.adjust_track(r,i);let value=self.tone.tuning.0[i];
                label(dc,name,Rect::new(t.left,t.top-22,t.right-51,t.top),fore(),14,400,0);label(dc,&format!("{value}"),Rect::new(t.right-51,t.top-22,t.right,t.top),if value!=0{accent()}else{muted()},13,400,2);
                slider(dc,t,0.5,f64::from(value+100)/200.0,true);
            }
        }
        for b in self.editor_side(r){if !matches!(b.action,Action::Filter(_)){button(dc,&b,self.hover);}}
    }
}
pub(crate) fn ratio_name(r:Ratio)->&'static str{match r{Ratio::Free=>"Libre",Ratio::Square=>"Cuadrado",Ratio::FourThree=>"4:3",Ratio::ThreeTwo=>"3:2",Ratio::Wide=>"16:9",Ratio::Portrait=>"9:16"}}
