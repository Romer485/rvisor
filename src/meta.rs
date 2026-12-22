//! Giro sin pérdida: cambia solo la etiqueta de orientación de JPEG y TIFF.
//! Los píxeles comprimidos y el resto de los datos quedan byte a byte iguales.

/// Orientación EXIF que resulta de girar `turns` cuartos a la derecha.
pub fn turned(orientation:u16,turns:u32)->u16{
    let mut o=if (1..=8).contains(&orientation){orientation}else{1};
    for _ in 0..turns%4{o=match o{1=>6,6=>3,3=>8,8=>1,2=>7,7=>4,4=>5,_=>2};}
    o
}
struct Tiff{little:bool}
impl Tiff{
    fn open(b:&[u8])->Option<Self>{match b.get(..4)?{b"II*\0"=>Some(Self{little:true}),b"MM\0*"=>Some(Self{little:false}),_=>None}}
    fn u16(&self,b:&[u8],i:usize)->Option<u16>{let v:[u8;2]=b.get(i..i.checked_add(2)?)?.try_into().ok()?;Some(if self.little{u16::from_le_bytes(v)}else{u16::from_be_bytes(v)})}
    fn u32(&self,b:&[u8],i:usize)->Option<u32>{let v:[u8;4]=b.get(i..i.checked_add(4)?)?.try_into().ok()?;Some(if self.little{u32::from_le_bytes(v)}else{u32::from_be_bytes(v)})}
    fn b16(&self,v:u16)->[u8;2]{if self.little{v.to_le_bytes()}else{v.to_be_bytes()}}
    fn b32(&self,v:u32)->[u8;4]{if self.little{v.to_le_bytes()}else{v.to_be_bytes()}}
    /// (inicio de las entradas, cantidad, posición de la orientación)
    fn ifd0(&self,b:&[u8])->Option<(usize,usize,Option<usize>)>{
        let at=self.u32(b,4)?as usize;let n=self.u16(b,at)?as usize;let first=at+2;
        b.get(first..first.checked_add(n*12+4)?)?;
        let tag=(0..n).map(|i|first+i*12).find(|e|self.u16(b,*e)==Some(274));
        if let Some(e)=tag{if self.u16(b,e+2)!=Some(3)||self.u32(b,e+4)!=Some(1){return None}}
        Some((first,n,tag))
    }
}
pub fn tiff_orientation(b:&[u8])->Option<u16>{let t=Tiff::open(b)?;let(_,_,tag)=t.ifd0(b)?;t.u16(b,tag?+8)}
fn turn_tiff(b:&[u8],turns:u32)->Option<Vec<u8>>{
    let t=Tiff::open(b)?;let(first,n,tag)=t.ifd0(b)?;let mut out=b.to_vec();
    if let Some(e)=tag{let v=turned(t.u16(b,e+8)?,turns);out[e+8..e+10].copy_from_slice(&t.b16(v));return Some(out)}
    // Sin etiqueta: se agrega al final una copia del índice con la entrada nueva.
    if out.len()%2!=0{out.push(0)}
    let at=u32::try_from(out.len()).ok()?;
    let mut entry=Vec::with_capacity(12);entry.extend(t.b16(274));entry.extend(t.b16(3));entry.extend(t.b32(1));entry.extend(t.b16(turned(1,turns)));entry.extend([0,0]);
    let before=(0..n).take_while(|i|t.u16(b,first+i*12).is_some_and(|v|v<274)).count();
    out.extend(t.b16(u16::try_from(n+1).ok()?));
    out.extend_from_slice(&b[first..first+before*12]);out.extend(entry);out.extend_from_slice(&b[first+before*12..first+n*12+4]);
    out[4..8].copy_from_slice(&t.b32(at));Some(out)
}
fn turn_jpeg(b:&[u8],turns:u32)->Option<Vec<u8>>{
    if b.get(..2)?!=[0xff,0xd8]{return None}
    let mut i=2;let mut insert=2;
    while let Some(&[0xff,kind])=b.get(i..i+2){
        if kind==0xff{i+=1;continue}
        if kind==0xda||kind==0xd9{break}
        let len=u16::from_be_bytes(b.get(i+2..i+4)?.try_into().ok()?)as usize;let end=i+2+len;
        if len<2{return None}let data=b.get(i+4..end)?;
        if kind==0xe1&&data.starts_with(b"Exif\0\0"){
            let tiff=turn_tiff(&data[6..],turns)?;let size=u16::try_from(tiff.len()+8).ok()?;
            let mut out=Vec::with_capacity(b.len()+64);out.extend_from_slice(&b[..i+2]);out.extend(size.to_be_bytes());out.extend_from_slice(b"Exif\0\0");out.extend(tiff);out.extend_from_slice(&b[end..]);return Some(out)
        }
        if kind==0xe0&&i==2{insert=end}
        i=end;
    }
    let mut tiff=b"II*\0\x08\0\0\0\0\0\0\0\0\0".to_vec();tiff=turn_tiff(&tiff,turns)?;
    let mut out=Vec::with_capacity(b.len()+64);out.extend_from_slice(&b[..insert]);out.extend([0xff,0xe1]);out.extend(u16::try_from(tiff.len()+8).ok()?.to_be_bytes());out.extend_from_slice(b"Exif\0\0");out.extend(tiff);out.extend_from_slice(&b[insert..]);Some(out)
}
pub fn turn_file_bytes(b:&[u8],turns:u32)->Option<Vec<u8>>{if b.starts_with(&[0xff,0xd8]){turn_jpeg(b,turns)}else{turn_tiff(b,turns)}}
/// PNG que se pueden reescribir sin perder nada: 8 bits por canal y sin animación.
pub fn png_is_simple(b:&[u8])->bool{
    b.starts_with(b"\x89PNG\r\n\x1a\n")&&b.get(24).is_some_and(|d|*d<=8)&&{
        let mut i=8;let mut simple=true;
        while let Some(h)=b.get(i..i+8){let len=u32::from_be_bytes(h[..4].try_into().unwrap())as usize;if &h[4..]==b"acTL"{simple=false}if &h[4..]==b"IDAT"{break}i=match i.checked_add(len+12){Some(v)=>v,None=>break}}
        simple
    }
}

#[cfg(test)]mod tests{
    use super::*;
    fn jpeg_orientation(b:&[u8])->Option<u16>{let at=b.windows(6).position(|w|w==b"Exif\0\0")?;tiff_orientation(&b[at+6..])}
    #[test]fn four_turns_return_to_start(){for o in 1..=8{assert_eq!(turned(o,4),o);assert_eq!(turned(turned(o,1),3),o);}assert_eq!(turned(1,1),6);assert_eq!(turned(0,2),3);}
    #[test]fn jpeg_without_exif_gains_only_the_tag(){
        let src=[&[0xff,0xd8,0xff,0xe0,0,4,1,2][..],&[0xff,0xda,0,2,9,9,9,0xff,0xd9]].concat();
        let out=turn_file_bytes(&src,1).unwrap();assert_eq!(jpeg_orientation(&out),Some(6));assert!(out.starts_with(&src[..8])&&out.ends_with(&src[8..]));
        let back=turn_file_bytes(&out,3).unwrap();assert_eq!(jpeg_orientation(&back),Some(1));assert_eq!(back.len(),out.len());
    }
    #[test]fn tiff_index_keeps_order_and_next_pointer(){
        for little in[true,false]{
            let t=Tiff{little};let mut b=if little{b"II*\0".to_vec()}else{b"MM\0*".to_vec()};b.extend(t.b32(8));b.extend(t.b16(2));
            for tag in[256u16,305]{b.extend(t.b16(tag));b.extend(t.b16(3));b.extend(t.b32(1));b.extend(t.b32(7));}b.extend(t.b32(1234));
            let out=turn_file_bytes(&b,2).unwrap();let(first,n,tag)=t.ifd0(&out).unwrap();
            assert_eq!(n,3);assert_eq!((0..n).map(|i|t.u16(&out,first+i*12).unwrap()).collect::<Vec<_>>(),[256,274,305]);
            assert_eq!(t.u16(&out,tag.unwrap()+8),Some(3));assert_eq!(t.u32(&out,first+n*12),Some(1234));
        }
    }
    #[test]fn damaged_files_are_refused(){for b in[&b""[..],b"II*\0",b"II*\0\xff\xff\xff\xff",&[0xff,0xd8,0xff,0xe1,0xff,0xff],b"hola"]{assert!(turn_file_bytes(b,1).is_none());}}
}
