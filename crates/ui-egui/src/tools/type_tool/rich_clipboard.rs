use super::{PhotocraftApp,TextLayer,byte_range};
use serde_json::{Value,json};
use std::ops::Range;

#[derive(Clone)]
struct Fragment {
    text:String,
    styles:Value,
    marker:String,
    html:String,
}
fn id()->egui::Id {egui::Id::new("station-rich-selection")}
fn escape(s:&str)->String {
    s.replace('&',"&amp;").replace('<',"&lt;").replace('>',"&gt;").replace('"',"&quot;").replace('\'',"&#39;")
}
fn slice(layer:&TextLayer,range:Range<usize>)->Option<Fragment>{
    let (a,b)=byte_range(&layer.text,range.start,range.end);
    if a>=b {return None;}
    let text=layer.text.get(a..b)?.to_string();
    let marker=format!("pcs-{:x}",std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_nanos());
    let mut html=format!(r#"<div data-station="{marker}" style="white-space:pre-wrap">"#);
    let mut chars=vec![];
    let mut pos=0;
    for mut run in layer.char_runs(){
        let start=pos.max(a);
        pos+=run.len;
        let end=pos.min(b);
        if end<=start {continue;}
        run.len=end-start;
        let s=&run.style;
        let [r,g,blue,alpha]=s.color.to_rgba8();
        let font=escape(&s.font_family.replace(['\'','"',';','\\','\n','\r'],""));
        let weight=if s.faux_bold{700}else{s.weight};
        let italic=if s.italic||s.faux_italic {"italic"}else{"normal"};
        let decor=match(s.underline,s.strikethrough){(true,true)=>"underline line-through",(true,_)=>"underline",(_,true)=>"line-through",_=>"none"};
        html+=&format!(r#"<span style="font-family:'{font}';font-size:{}pt;font-weight:{weight};font-style:{italic};color:rgba({r},{g},{blue},{});letter-spacing:{}em;text-decoration:{decor}">{}</span>"#,s.size_pt,f32::from(alpha)/255.,s.tracking/1000.,escape(layer.text.get(start..end)?).replace('\n',"<br>"));
        chars.push(run);
    }
    let mut paragraphs=vec![];
    pos=0;
    for mut run in layer.paragraph_runs(){
        let start=pos.max(a);
        pos+=run.len;
        run.len=pos.min(b).saturating_sub(start);
        if run.len>0{paragraphs.push(run);}
    }
    html+="</div>";
    Some(Fragment{text,html,marker,styles:json!([chars,paragraphs])})
}
pub(super) fn capture(app:&PhotocraftApp,t:&TextLayer,range:Range<usize>)->Option<String>{
    let fragment=slice(t,range)?;
    let html=fragment.html.clone();
    app.ctx().data_mut(|d|d.insert_temp(id().with("pending"),Some(fragment)));
    Some(html)
}
pub(super) fn flush(app:&mut PhotocraftApp){
    let Some(f)=app.ctx().data_mut(|d|d.remove_temp::<Option<Fragment>>(id().with("pending")).flatten()) else{return};
    let Some(set)=app.services.clipboard_set_rich.as_mut() else{return};
    if set(f.html.clone(),f.text.clone()){
        app.ctx().output_mut(|o|o.commands.retain(|c|!matches!(c,egui::OutputCommand::CopyText(t) if t==&f.text)));
        app.ctx().data_mut(|d|d.insert_temp(id(),f));
    }
}
pub(super) fn pasted(app:&mut PhotocraftApp,text:&str)->Option<Value>{
    let f=app.ctx().data(|d|d.get_temp::<Fragment>(id()))?;
    // Never deserialize formatting from arbitrary HTML supplied by another program.
    if f.text!=text.replace("\r\n","\n").replace('\r',"\n") {return None;}
    (app.services.clipboard_get_html.as_mut()?()?.contains(&f.marker)).then_some(f.styles)
}


#[test]
fn station_ui_copy_unicode_runs() {
    let mut layer=TextLayer{text:"A中🍎<B".to_owned(),..Default::default()};
    let mut a=layer.char_runs().remove(0);
    let mut b=a.clone();
    a.len="A中".len();
    a.style.font_family="Font A".into();
    a.style.size_pt=24.;
    b.len="🍎<B".len();
    b.style.font_family="Font B".into();
    b.style.size_pt=36.;
    layer.runs=vec![a,b];
    let f=slice(&layer,1..4).unwrap();
    assert_eq!(f.text,"中🍎<");
    assert!(f.html.contains("&lt;") && f.html.contains(&f.marker));
    let runs:Vec<photocraft_doc::text::TextRun>=serde_json::from_value(f.styles[0].clone()).unwrap();
    assert_eq!(runs.len(),2);
    assert_eq!(runs[0].len,3);
    assert_eq!(runs[1].len,5);
    assert_eq!(runs[1].style.font_family,"Font B");
    assert_eq!(runs[1].style.size_pt,36.);
    assert!(slice(&layer,2..2).is_none());
}
