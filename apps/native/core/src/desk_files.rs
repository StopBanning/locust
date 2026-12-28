//! Browser file reads (Electron index.ts:6763–6766,6855–6858,
//! 7028–7119). A browser path is only a request against the host's
//! worked-in folders and recorded handovers; it never creates a new root.
use crate::{desk_host::DeskValue,file_authority::{self,CheckedRead,ReadRefusal},store::Store};
use serde_json::{Value,json};
use std::path::{Path,PathBuf};

pub const CHANNELS:&[&str]=&["workspace:text","workspace:image","pdf:pages","workspace:download"];
const OUTSIDE:&str="That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not open it.";
const LINKED:&str="That file is a link to somewhere outside the folder your teammates work in, so Locust will not open it.";
const DOWNLOAD_LARGE:&str="That file is too large to send to a browser (24 MB at most). Save a copy in Locust on your computer.";
const DOWNLOAD_OUTSIDE:&str="That file is outside the folders your teammates work in, and no teammate wrote it or handed it over, so Locust will not copy it.";
const DOWNLOAD_FAILED:&str="That file could not be read. Nothing was changed.";
const UNREADABLE:&str="Locust could not read the folders your teammates work in.";

struct Authority<'a>{store:&'a Store,roots:Vec<PathBuf>,folders:Vec<String>,ledger:Vec<PathBuf>,compare:PathBuf}
impl<'a> Authority<'a> {
    fn read(store:&'a Store,workspace:Option<&Path>)->Result<Self,String>{
        // A malformed roster or folder receipt is not an empty list.
        let file=crate::desk_reads::profile_json(store,crate::folders::FOLDERS_FILE)?;
        let mut folders=match file {
            Some(v) if v["schemaVersion"]==1 && v["folders"].is_array()=>crate::folders::parse_folders(&v).into_iter().map(|f|f.path).collect::<Vec<_>>(),
            None=>Vec::new(),
            _=>return Err(UNREADABLE.into()),
        };
        let team=crate::people::team_read_only(store)?;
        folders.extend(crate::native::parse_roster(&team.to_string())?.into_iter().filter_map(|t|t.folder));
        if let Some(folder)=workspace{folders.push(folder.to_string_lossy().into_owned());}
        let mut roots=folders.iter().filter(|s|file_authority::local_path(s)).map(PathBuf::from).filter(|p|p.is_absolute()).collect::<Vec<_>>();
        let compare=crate::compare_copies::compare_root(store);
        roots.push(compare.clone());
        let ledger=vec![store.ledger_dir().map_err(|_|UNREADABLE)?,store.electron().join("mission-ledger")];
        Ok(Self{store,roots,folders,ledger,compare})
    }
    fn named(&self,p:&Path)->bool{
        crate::named_files::named_by_a_teammate(&self.ledger,&p.to_string_lossy(),&self.folders)
    }
    fn private(&self,path:&Path)->bool{
        // Electron's ledgerDirectory is a text-viewer root in the desktop
        // host. A paired browser must not read raw profile secrets/ledgers;
        // the public history projection is its route to those records.
        let under=|p:&Path|p.canonicalize().is_ok_and(|r|file_authority::contains(&r,path));
        (under(self.store.root())||under(self.store.electron()))&&!under(&self.compare)
    }
    fn folder(&self,folder:&Path)->Option<PathBuf>{
        if !folder.is_absolute()||!file_authority::local_path(&folder.to_string_lossy())||!self.roots.iter().any(|r|file_authority::contains(r,folder)){return None;}
        let real=folder.canonicalize().ok()?;
        (real.is_dir()&&!self.private(&real)&&self.roots.iter().any(|r|r.canonicalize().is_ok_and(|r|file_authority::contains(&r,&real)))).then_some(real)
    }
    fn checked(&self,requested:&str,roots:&[PathBuf],can_be_named:bool)->Result<CheckedRead,ReadRefusal>{
        let read=file_authority::checked_read(requested,roots,|path|can_be_named&&self.named(path))?;
        if self.private(&read.path){return Err(ReadRefusal::Outside);}
        Ok(read)
    }
}
fn no(message:impl Into<String>)->Value{json!({"ok":false,"message":message.into()})}
fn str_arg(v:&DeskValue)->Option<&str>{match v{DeskValue::Json(Value::String(s))=>Some(s),_=>None}}
fn text_error(e:ReadRefusal,ext:&str)->Value{
    use ReadRefusal::*;
    no(match e{
        Outside=>OUTSIDE.into(),LinkedOut=>LINKED.into(),Missing=>crate::text_files::NOT_THERE.into(),
        NotFile=>"That is a folder, not a file.".into(),
        TooLarge(n) if matches!(ext,"csv"|"tsv"|"xlsx")=>format!("That spreadsheet is {}KB, too big to show here. Save a copy and open it in Excel or Sheets.",(n as f64/1024.0).round()),
        TooLarge(n) if matches!(ext,"docx"|"pptx")=>format!("That file is {}MB, too big to show here. Save a copy and open it in {}.",(n as f64/(1024.0*1024.0)).round(),if ext=="pptx"{"PowerPoint"}else{"Word"}),
        TooLarge(n)=>crate::text_files::too_big_to_show(n),
    })
}
fn image_error(e:ReadRefusal,pdf:bool)->Value{
    use ReadRefusal::*;
    no(match e{Outside|LinkedOut=>"Outside the workspace.",NotFile=>"Not a file.",TooLarge(_)=>if pdf{"Too large for Locust to draw."}else{"Too large to preview."},Missing=>if pdf{"Locust could not read that PDF."}else{"Could not be read."}})
}
pub fn answer(store:&Store,workspace:Option<&Path>,channel:&str,args:&[DeskValue])->Result<DeskValue,String>{
    if !CHANNELS.contains(&channel){return Err("Locust on your computer does not know that call.".into());}
    if channel=="workspace:download" {return download(store,workspace,args);}
    let asked=args.first().and_then(str_arg).filter(|s|!s.is_empty());
    let Some(asked)=asked else{return Ok(DeskValue::Json(no(if channel=="workspace:text"{"There is no file to open."}else{"No path."})));};
    // Validate the request's shape, never expand a URL or user-supplied root.
    let folder=match args.get(1){
        None|Some(DeskValue::Undefined)|Some(DeskValue::Json(Value::Null))=>workspace,
        Some(v)=>str_arg(v).map(Path::new),
    };
    if (channel=="workspace:text"&&args.len()!=1)||args.len()>2{return Ok(DeskValue::Json(no("That request was rejected.")));}
    let authority=Authority::read(store,workspace)?;
    let v=if channel=="workspace:text"{read_text(&authority,asked)}
    else{
        let Some(folder)=folder.and_then(|f|authority.folder(f))else{return Ok(DeskValue::Json(no("No workspace.")));};
        let pdf=channel=="pdf:pages";
        let media=crate::image_files::image_media_type(asked);
        if pdf&&!crate::pdf::is_pdf_path(asked){return Ok(DeskValue::Json(no("Not a PDF.")));}
        if !pdf&&media.is_none(){return Ok(DeskValue::Json(no("Not an image this app draws.")));}
        if !file_authority::local_path(asked){return Ok(DeskValue::Json(no(if pdf{"Not a local file."}else{"Not a local image."})));}
        let path=folder.join(asked);
        let roots=[folder.clone()];
        match authority.checked(&path.to_string_lossy(),&roots,!pdf){
            Err(e)=>image_error(e,pdf),
            Ok(file) if pdf=>pdf_pages(&authority,&folder,file),
            Ok(file)=>{
                let path=file.path.clone();
                match file.bytes(crate::image_files::MAX_PREVIEW_BYTES){
                    Ok(bytes)=>{
                        let mut encoded=crate::relay_crypto::to_base64url(&bytes).replace('-',"+").replace('_',"/");
                        while encoded.len()%4!=0{encoded.push('=');}
                        json!({"ok":true,"path":path,"dataUrl":format!("data:{};base64,{}",media.unwrap(),encoded)})
                    },
                    Err(e)=>image_error(e,false),
                }
            }
        }
    };
    Ok(DeskValue::Json(v))
}
/// Electron index.ts:6722–6747. Same recorded file authority as the
/// thread's text viewer, but return original bytes to the browser download
/// and never write anything here. A nested $bytes is deskDecode's exact
/// Uint8Array encoding (shared/desk.ts:90–98).
fn download(store:&Store,workspace:Option<&Path>,args:&[DeskValue])->Result<DeskValue,String>{
    let asked=match args {
        [value]=>str_arg(value).filter(|s|!s.trim().is_empty()),
        []=>None,
        _=>return Ok(DeskValue::Json(no("That request was rejected."))),
    };
    let Some(asked)=asked else{return Ok(DeskValue::Json(no("There is no file to save.")));};
    let authority=Authority::read(store,workspace)?;
    let file=match authority.checked(asked,&authority.roots,true){
        Ok(file)=>file,
        Err(ReadRefusal::Outside|ReadRefusal::LinkedOut)=>return Ok(DeskValue::Json(no(DOWNLOAD_OUTSIDE))),
        Err(_)=>return Ok(DeskValue::Json(no(DOWNLOAD_FAILED))),
    };
    let Some(name)=Path::new(asked.trim()).file_name().and_then(|n|n.to_str()).map(str::to_owned)else{return Ok(DeskValue::Json(no(DOWNLOAD_FAILED)));};
    let answer=match file.bytes(crate::attachments::MAX_PASTED_BYTES as u64){
        Ok(bytes)=>json!({"ok":true,"name":name,"bytes":{"$bytes":crate::desk_host::to_base64(&bytes)}}),
        Err(ReadRefusal::TooLarge(_))=>no(DOWNLOAD_LARGE),
        Err(_)=>no(DOWNLOAD_FAILED),
    };
    Ok(DeskValue::Json(answer))
}

/// Electron index.ts:7139–7175. The browser supplies a name and exactly
/// one Uint8Array, never a source pathname or a destination folder.
pub fn paste(store:&Store,workspace:Option<&Path>,args:&[DeskValue])->Result<DeskValue,String>{
    let Some(folder)=workspace else{return Ok(DeskValue::Json(no("Choose the folder your teammates work in first.")));};
    let answer=(||->Result<Value,String>{
        let [DeskValue::Json(input)]=args else{return Ok(no("There was nothing on the clipboard to attach."));};
        let Some(fields)=input.as_object() else{return Ok(no("There was nothing on the clipboard to attach."));};
        if fields.keys().any(|name|!matches!(name.as_str(),"bytes"|"name")) {return Ok(no("That request was rejected."));}
        let name=input["name"].as_str().unwrap_or("");
        if name.is_empty()||name=="."||name==".."||name.contains(['/', '\\', ':'])||name.chars().any(char::is_control){
            return Ok(no("That file cannot be attached: the name is not a file name."));
        }
        let Some(bytes)=input["bytes"].as_object().filter(|obj|obj.len()==1).and_then(|obj|obj.get("$bytes")).and_then(Value::as_str)else{return Ok(no("There was nothing on the clipboard to attach."));};
        let max=crate::attachments::MAX_PASTED_BYTES;
        let large=||no("That is too large to paste. Attach it with the + button instead.");
        // Reject from the base64 size before allocating a second buffer.
        if bytes.len()>max.div_ceil(3)*4{return Ok(large());}
        let Ok(decoded)=crate::desk_host::from_base64(bytes)else{return Ok(no("There was nothing on the clipboard to attach."));};
        // Match deskDecode's bytes marker rather than accepting arbitrary
        // alternate encodings or a malformed base64 marker.
        if crate::desk_host::to_base64(&decoded)!=bytes||decoded.is_empty(){return Ok(no("There was nothing on the clipboard to attach."));}
        if decoded.len()>max{return Ok(large());}
        let authority=Authority::read(store,Some(folder))?;
        let Some(folder)=authority.folder(folder)else{return Ok(no("Choose the folder your teammates work in first."));};
        // Use the same anchored writer as a fresh PDF cache. It cannot
        // follow a symlink or replace another attachment on a collision.
        let relative=match paste_anchored(&folder,name,&decoded){Ok(path)=>path,Err(why)=>return Ok(no(why))};
        if crate::pdf::is_pdf_path(&relative){
            if let Ok(file)=authority.checked(&folder.join(&relative).to_string_lossy(),std::slice::from_ref(&folder),false){
                let _=pdf_pages(&authority,&folder,file);
            }
        }
        Ok(json!({"ok":true,"paths":[relative],"copied":[relative]}))
    })()?;
    Ok(DeskValue::Json(answer))
}

fn read_text(a:&Authority<'_>,asked:&str)->Value{
    let ext=crate::text_files::extension_of(asked);
    let sheet=matches!(ext.as_str(),"csv"|"tsv"|"xlsx");
    let office=matches!(ext.as_str(),"docx"|"pptx");
    if !sheet&&!office&&!crate::text_files::is_viewable_text(asked){return no(crate::text_files::NOT_OPENED);}
    let limit=if sheet{8*1024*1024}else if office{crate::office::MAX_OFFICE_FILE_BYTES}else{crate::text_files::MAX_TEXT_BYTES};
    let bytes=match a.checked(asked,&a.roots,true).and_then(|f|f.bytes(limit)){
        Ok(bytes)=>bytes,Err(e)=>return text_error(e,&ext),
    };
    if office{return match crate::office::read_office(&bytes,&ext){
        Ok(document)=>json!({"ok":true,"path":asked,"text":"","mode":"document","document":document_json(document)}),Err(why)=>no(why),
    };}
    let text=String::from_utf8_lossy(&bytes);
    if sheet{
        let name=asked.rsplit(['/', '\\']).next().unwrap_or(asked);
        let book=if ext=="xlsx"{crate::office::read_xlsx(&bytes)}else{Ok(crate::office::read_csv(name,&text,ext=="tsv"))};
        return match book{Ok(book)=>json!({"ok":true,"path":asked,"text":"","mode":"table","workbook":workbook_json(book)}),Err(why)=>no(why)};
    }
    json!({"ok":true,"path":asked,"text":text,"mode":match crate::text_files::viewer_mode(asked){crate::text_files::ViewerMode::Markdown=>"markdown",_=>"code"}})
}
fn workbook_json(b:crate::office::Workbook)->Value{
    use crate::office::SheetCellKind::*;
    json!({"sheets":b.sheets.into_iter().map(|s|json!({"name":s.name,"rows":s.rows.into_iter().map(|r|r.into_iter().map(|c|json!({"text":c.text,"kind":match c.kind{Text=>"text",Number=>"number",Formula=>"formula",Boolean=>"boolean",Error=>"error"}})).collect::<Vec<_>>()).collect::<Vec<_>>(),"moreRows":s.more_rows,"moreColumns":s.more_columns})).collect::<Vec<_>>(),"moreSheets":b.more_sheets})
}
fn document_json(d:crate::office::OfficeDocument)->Value{
    use crate::office::{DocumentBlock::*,DocumentKind};
    json!({"kind":match d.kind{DocumentKind::Word=>"word",DocumentKind::Slides=>"slides"},"more":d.more,"blocks":d.blocks.into_iter().map(|b|match b{
        Heading{level,text}=>json!({"kind":"heading","level":level,"text":text}),Paragraph{text}=>json!({"kind":"paragraph","text":text}),Item{depth,text}=>json!({"kind":"item","depth":depth,"text":text}),Table{rows}=>json!({"kind":"table","rows":rows}),Slide{number,title}=>{let mut v=json!({"kind":"slide","number":number});if let Some(title)=title{v["title"]=json!(title);}v}
    }).collect::<Vec<_>>()})
}

/// Reuse a verified attachment reading, or create a new cache without
/// reopening the source path or deleting/replacing existing outputs.
fn pdf_pages(a:&Authority<'_>,folder:&Path,file:CheckedRead)->Value{
    pdf_pages_with(a,folder,file,crate::pdf::read_pdf_bytes)
}
fn pdf_pages_with(a:&Authority<'_>,folder:&Path,file:CheckedRead,read:impl FnOnce(&[u8])->Result<crate::pdf::PdfReading,String>)->Value{
    use sha2::{Digest,Sha256};
    let failed=||no("Locust could not read that PDF.");
    let name=match file.path.file_name().and_then(|s|s.to_str()){Some(n)=>n.to_owned(),None=>return failed()};
    let Ok(relative)=file.path.strip_prefix(folder) else{return failed()};
    // Keep the original top-level reading names. A nested file is named
    // by its checked project-relative path, never by its basename or content
    // alone (a changed source must still find, and refuse, its old reading).
    let cache=if relative.parent().is_some_and(|parent|parent.as_os_str().is_empty()){
        name.clone()
    }else{
        format!("pdf-path-{:x}",Sha256::digest(relative.as_os_str().as_encoded_bytes()))
    };
    let (_source,bytes)=match file.locked_bytes(crate::pdf::MAX_PDF_BYTES){Ok(b)=>b,Err(e)=>return image_error(e,true)};
    if bytes.is_empty(){return failed();}
    let digest=format!("{:x}",Sha256::digest(&bytes));
    let dir=format!("{}/{cache}-pages",crate::attachments::ATTACHMENT_DIR);
    let record=folder.join(&dir).join("locust-reading.json");
    let roots=[folder.to_owned()];
    let receipt=match a.checked(&record.to_string_lossy(),&roots,false).and_then(|f|f.bytes(256*1024)){
        Ok(bytes)=>bytes,
        Err(ReadRefusal::Missing)=>{
            // A genuinely new cache is written by the anchored writer.
            // Existing/stale/incomplete output is not ours to replace.
            return fresh_pdf(folder,&name,&cache,&digest,&bytes,read).unwrap_or_else(|_|failed());
        },
        Err(_)=>return failed(),
    };
    let Ok(v)=serde_json::from_slice::<Value>(&receipt)else{return failed();};
    if v["digest"]!=digest{return failed();}
    let r=&v["readable"];
    let Some(pages)=r["pages"].as_u64()else{return failed();};
    let Some(pictures)=r["pictures"].as_array()else{return failed();};
    if pictures.len()>crate::pdf::MAX_PICTURES||pictures.len() as u64>pages{return failed();}
    for (i,picture) in pictures.iter().enumerate(){
        let expected=format!("{dir}/{}",crate::pdf::picture_name(i+1));
        if picture!=&json!(expected)||a.checked(&folder.join(expected).to_string_lossy(),&roots,false).is_err(){return failed();}
    }
    let mut answer=json!({"ok":true,"pages":pages,"pictures":pictures});
    if let Some(text)=r["text"].as_str(){
        let expected=format!("{}/{cache}.txt",crate::attachments::ATTACHMENT_DIR);
        if text!=expected||a.checked(&folder.join(expected).to_string_lossy(),&roots,false).is_err(){return failed();}
        answer["text"]=json!(text);
    }else if !r["text"].is_null(){return failed();}
    answer
}

#[cfg(test)]
#[cfg(any(target_os="macos",target_os="linux"))]
mod tests{
    use super::*;
    struct Fixture{root:PathBuf,store:Store,folder:PathBuf}
    impl Fixture{
        fn new()->Self{
            let root=std::env::temp_dir().join(format!("locust-desk-files-{}",crate::invariants::unique_nanos()));
            let folder=root.join("project");std::fs::create_dir_all(&folder).unwrap();
            let folder=folder.canonicalize().unwrap();
            std::fs::create_dir_all(root.join("electron")).unwrap();
            let store=Store::with_codex(root.join("native"),root.join("electron"),vec![]).unwrap();
            Self{root,store,folder}
        }
        fn ask(&self,channel:&str,args:Vec<Value>)->Result<Value,String>{
            answer(&self.store,Some(&self.folder),channel,&args.into_iter().map(DeskValue::Json).collect::<Vec<_>>()).map(|v|v.to_json_lossy())
        }
    }
    impl Drop for Fixture{fn drop(&mut self){let _=std::fs::remove_dir_all(&self.root);}}
    #[test]
    fn job221_desk_files_real_text_image_and_sheet_shapes(){
        let f=Fixture::new();
        let md=f.folder.join("note.md");std::fs::write(&md,"# Words\n").unwrap();
        let png=f.folder.join("pic.png");std::fs::write(&png,[0xfb,0xff,0x00,0x10]).unwrap();
        let csv=f.folder.join("sheet.csv");std::fs::write(&csv,"a,b\n1,2").unwrap();
        assert_eq!(f.ask("workspace:text",vec![json!(md)]).unwrap(),json!({"ok":true,"path":md,"mode":"markdown","text":"# Words\n"}));
        assert_eq!(f.ask("workspace:image",vec![json!("pic.png")]).unwrap(),json!({"ok":true,"path":png,"dataUrl":"data:image/png;base64,+/8AEA=="}));
        let table=f.ask("workspace:text",vec![json!(csv)]).unwrap();
        assert_eq!(table["mode"],"table");
        assert_eq!(table["workbook"]["sheets"][0]["rows"][0][1],json!({"text":"b","kind":"text"}));
        std::fs::write(f.folder.join("note.svg"),"<svg/>").unwrap();
        assert_eq!(f.ask("workspace:image",vec![json!("note.svg")]).unwrap()["ok"],false);
        assert_eq!(f.ask("workspace:image",vec![json!("https://example.invalid/pic.png")]).unwrap()["message"],"Not a local image.");
    }
    #[test]
    fn job221_desk_files_never_widen_roots_or_follow_outbound_links(){
        let f=Fixture::new();
        let outside=f.root.join("outside.txt");std::fs::write(&outside,"private").unwrap();
        std::fs::write(f.root.join("outside.png"),"private").unwrap();
        std::fs::write(f.folder.join("inside.txt"),"ok").unwrap();
        std::os::unix::fs::symlink(&outside,f.folder.join("linked.txt")).unwrap();
        std::os::unix::fs::symlink(f.root.join("outside.png"),f.folder.join("linked.png")).unwrap();
        assert_eq!(f.ask("workspace:text",vec![json!(outside)]).unwrap()["message"],OUTSIDE);
        assert_eq!(f.ask("workspace:text",vec![json!(f.folder.join("linked.txt"))]).unwrap()["message"],LINKED);
        assert_eq!(f.ask("workspace:image",vec![json!("linked.png")]).unwrap()["message"],"Outside the workspace.");
        assert_eq!(f.ask("workspace:image",vec![json!("outside.png"),json!(f.root)]).unwrap()["message"],"No workspace.");
        std::fs::write(f.folder.join("inside.png"),"project").unwrap();
        let alias=f.root.join("alias");std::os::unix::fs::symlink(&f.folder,&alias).unwrap();
        assert_eq!(f.ask("workspace:image",vec![json!("inside.png"),json!(alias)]).unwrap()["message"],"No workspace.");
        let below=f.folder.join("outside-dir");std::os::unix::fs::symlink(&f.root,&below).unwrap();
        assert_eq!(f.ask("workspace:image",vec![json!("outside.png"),json!(below)]).unwrap()["message"],"No workspace.");
        assert_eq!(f.ask("workspace:text",vec![json!("inside.txt")]).unwrap()["ok"],false);
        assert_eq!(f.ask("workspace:image",vec![json!("pic.png"),json!(f.folder),json!("extra")]).unwrap()["ok"],false);
        assert!(crate::text_files::read_for_copy_checked("linked.txt",&f.folder.join("linked.txt"),&[f.folder.clone()]).is_err());
    }
    #[test]
    fn job221_desk_files_unreadable_authority_is_not_an_empty_receipt_and_sizes_are_bounded(){
        let f=Fixture::new();
        let large=f.folder.join("large.txt");let file=std::fs::File::create(&large).unwrap();file.set_len(crate::text_files::MAX_TEXT_BYTES+1).unwrap();
        let v=f.ask("workspace:text",vec![json!(large)]).unwrap();
        assert_eq!(v["ok"],false);assert!(v["message"].as_str().unwrap().contains("too big"));
        let image=f.folder.join("huge.png");std::fs::File::create(&image).unwrap().set_len(crate::image_files::MAX_PREVIEW_BYTES+1).unwrap();
        assert_eq!(f.ask("workspace:image",vec![json!(image)]).unwrap()["message"],"Too large to preview.");
        let receipt=f.store.root().join(crate::folders::FOLDERS_FILE);std::fs::create_dir_all(receipt.parent().unwrap()).unwrap();
        std::fs::write(&receipt,"bad").unwrap();
        assert!(f.ask("workspace:text",vec![json!(large)]).is_err());
        std::fs::write(&receipt,r#"{"schemaVersion":9,"folders":[]}"#).unwrap();
        assert!(f.ask("workspace:text",vec![json!(large)]).is_err());
    }
    #[test]
    fn job221_desk_files_recorded_handover_can_read_named_file_but_not_profile_or_unnamed_neighbor(){
        let f=Fixture::new();
        let report=f.root.join("report.txt");std::fs::write(&report,"recorded").unwrap();
        let other=f.root.join("other.txt");std::fs::write(&other,"unrecorded").unwrap();
        std::fs::create_dir_all(f.store.root()).unwrap();
        let private=f.store.root().join("private.txt");std::fs::write(&private,"profile secret").unwrap();
        let mut writer=crate::ledger_write::LedgerWriter::create_runtime_with(&f.store,"m_file_proof","Write report","model","fixture","codex",&[],None,
            &json!({"workspaceId":crate::people::workspace_id(&f.folder),"mode":"accept-edits"})).unwrap();
        writer.append("message.delta",json!({"itemId":"reply","operation":"append","text":format!("<locust-file>\n{}\n{}\n</locust-file>",report.display(),private.display()),"final":true}),None).unwrap();
        writer.append("run.completed",json!({"process":{"exitCode":0}}),None).unwrap();
        assert_eq!(f.ask("workspace:text",vec![json!(report)]).unwrap()["text"],"recorded");
        assert_eq!(f.ask("workspace:text",vec![json!(other)]).unwrap()["ok"],false);
        assert_eq!(f.ask("workspace:text",vec![json!(private)]).unwrap()["ok"],false);
        std::fs::remove_file(f.store.ledger_dir().unwrap().join("m_file_proof.jsonl")).unwrap();
        assert_eq!(f.ask("workspace:text",vec![json!(report)]).unwrap()["ok"],false);
    }
    #[test]
    fn job221_desk_pdf_only_returns_its_own_verified_cached_pages(){
        use sha2::{Digest,Sha256};
        let f=Fixture::new();
        let pdf=f.folder.join("report.pdf");std::fs::write(&pdf,"fake PDF bytes").unwrap();
        let pages=f.folder.join(".locust/attachments/report.pdf-pages");std::fs::create_dir_all(&pages).unwrap();
        let picture=pages.join(crate::pdf::picture_name(1));std::fs::write(&picture,"fake PNG bytes").unwrap();
        let relative=picture.strip_prefix(&f.folder).unwrap().to_string_lossy();
        let record=pages.join("locust-reading.json");
        let v=json!({"digest":format!("{:x}",Sha256::digest(b"fake PDF bytes")),"readable":{"pages":1,"pictures":[relative],"text":null}});
        std::fs::write(&record,v.to_string()).unwrap();
        assert_eq!(f.ask("pdf:pages",vec![json!(pdf)]).unwrap(),json!({"ok":true,"pages":1,"pictures":[relative]}));
        let outside=f.root.join("secret.png");std::fs::write(&outside,"private").unwrap();
        std::fs::remove_file(&picture).unwrap();std::os::unix::fs::symlink(&outside,&picture).unwrap();
        assert_eq!(f.ask("pdf:pages",vec![json!(pdf)]).unwrap()["ok"],false);
        std::fs::remove_file(&picture).unwrap();std::fs::write(&picture,"fake PNG").unwrap();
        let mut wrong=v.clone();wrong["readable"]["pictures"][0]=json!(outside);std::fs::write(&record,wrong.to_string()).unwrap();
        assert_eq!(f.ask("pdf:pages",vec![json!(pdf)]).unwrap()["ok"],false);
        std::fs::write(&record,v.to_string()).unwrap();std::fs::write(&pdf,"changed").unwrap();
        assert_eq!(f.ask("pdf:pages",vec![json!(pdf)]).unwrap()["ok"],false);
    }
    fn fake_pdf(a:&Authority<'_>,folder:&Path,source:&Path,read:impl FnOnce(&[u8])->Result<crate::pdf::PdfReading,String>)->Value{
        let file=a.checked(&source.to_string_lossy(),&[folder.to_owned()],false).unwrap();
        pdf_pages_with(a,folder,file,read)
    }
    fn one_page()->crate::pdf::PdfReading{
        crate::pdf::PdfReading{pages:1,text:vec!["read words".into()],pictures:vec![b"fake PNG".to_vec()]}
    }
    #[test]
    fn job221_desk_fresh_pdf_uses_checked_bytes_and_only_publishes_complete_new_cache(){
        let f=Fixture::new();let source=f.folder.join("report.pdf");
        std::fs::write(&source,"fake PDF bytes").unwrap();
        let a=Authority::read(&f.store,Some(&f.folder)).unwrap();
        let v=fake_pdf(&a,&f.folder,&source,|bytes|{
            assert_eq!(bytes,b"fake PDF bytes");
            // The desktop reader holds this same OS-file lock. A second
            // reading cannot start while this one is writing its receipt.
            let another=std::fs::File::open(&source).unwrap();
            assert!(another.try_lock().is_err());
            Ok(one_page())
        });
        let page=".locust/attachments/report.pdf-pages/page-01.png";
        let text=".locust/attachments/report.pdf.txt";
        assert_eq!(v,json!({"ok":true,"pages":1,"pictures":[page],"text":text}));
        assert_eq!(f.ask("workspace:image",vec![json!(page)]).unwrap()["dataUrl"],"data:image/png;base64,ZmFrZSBQTkc=");
        assert!(std::fs::read_to_string(f.folder.join(text)).unwrap().contains("read words"));
        assert_eq!(fake_pdf(&a,&f.folder,&source,|_|panic!("complete cache must not render twice")),v);
        std::fs::write(&source,"changed source").unwrap();
        assert_eq!(fake_pdf(&a,&f.folder,&source,|_|panic!("stale cache must not be replaced"))["ok"],false);
        assert_eq!(std::fs::read(f.folder.join(page)).unwrap(),b"fake PNG");
    }
    #[test]
    fn job254_two_nested_pdfs_with_the_same_name_keep_separate_readings() {
        let f=Fixture::new();
        let a_dir=f.folder.join("a");
        let b_dir=f.folder.join("b");
        std::fs::create_dir(&a_dir).unwrap();
        std::fs::create_dir(&b_dir).unwrap();
        let first=a_dir.join("report.pdf");
        let second=b_dir.join("report.pdf");
        std::fs::write(&first,b"first original").unwrap();
        std::fs::write(&second,b"second original").unwrap();
        let a=Authority::read(&f.store,Some(&f.folder)).unwrap();
        let first_reading=fake_pdf(&a,&f.folder,&first,|bytes|{
            assert_eq!(bytes,b"first original");
            Ok(crate::pdf::PdfReading{pages:1,text:vec!["first words".into()],pictures:vec![b"first picture".to_vec()]})
        });
        assert_eq!(first_reading["ok"],true);
        let first_page=first_reading["pictures"][0].as_str().unwrap();
        let first_text=first_reading["text"].as_str().unwrap();
        let before_page=std::fs::read(f.folder.join(first_page)).unwrap();
        let before_text=std::fs::read(f.folder.join(first_text)).unwrap();
        let second_reading=fake_pdf(&a,&f.folder,&second,|bytes|{
            assert_eq!(bytes,b"second original");
            Ok(crate::pdf::PdfReading{pages:1,text:vec!["second words".into()],pictures:vec![b"second picture".to_vec()]})
        });
        assert_eq!(second_reading["ok"],true);
        let second_page=second_reading["pictures"][0].as_str().unwrap();
        let second_text=second_reading["text"].as_str().unwrap();
        assert_ne!(first_page,second_page);
        assert_ne!(first_text,second_text);
        assert_eq!(before_page,b"first picture");
        assert_eq!(std::fs::read(f.folder.join(first_page)).unwrap(),before_page);
        assert_eq!(std::fs::read(f.folder.join(first_text)).unwrap(),before_text);
        assert_eq!(std::fs::read(f.folder.join(second_page)).unwrap(),b"second picture");
        let words=std::fs::read_to_string(f.folder.join(second_text)).unwrap();
        assert!(words.contains("report.pdf, 1 page:"));
        assert!(words.contains("second words"));
        assert_eq!(f.ask("pdf:pages",vec![json!(first)]).unwrap(),first_reading);
        assert_eq!(f.ask("pdf:pages",vec![json!(second)]).unwrap(),second_reading);
        assert_eq!(std::fs::read(&first).unwrap(),b"first original");
        assert_eq!(std::fs::read(&second).unwrap(),b"second original");
        std::fs::write(&second,b"changed original").unwrap();
        assert_eq!(fake_pdf(&a,&f.folder,&second,|_|panic!("stale reading must not be replaced"))["ok"],false);
        assert_eq!(std::fs::read(f.folder.join(first_page)).unwrap(),before_page);
        assert_eq!(std::fs::read(f.folder.join(second_page)).unwrap(),b"second picture");
        assert_eq!(f.ask("pdf:pages",vec![json!(first)]).unwrap(),first_reading);
    }
    #[test]
    fn job221_desk_fresh_pdf_does_not_follow_output_links_or_overwrite_foreign_files(){
        for part in [".locust",".locust/attachments",".locust/attachments/report.pdf-pages",".locust/attachments/report.pdf.txt"]{
            let f=Fixture::new();let source=f.folder.join("report.pdf");
            std::fs::write(&source,"fake PDF").unwrap();
            let outside=f.root.join("outside");std::fs::create_dir(&outside).unwrap();
            let target=if part.ends_with(".txt"){let file=outside.join("old.txt");std::fs::write(&file,"foreign words").unwrap();file}else{outside.clone()};
            let link=f.folder.join(part);std::fs::create_dir_all(link.parent().unwrap()).unwrap();
            std::os::unix::fs::symlink(&target,&link).unwrap();
            let a=Authority::read(&f.store,Some(&f.folder)).unwrap();
            assert_eq!(fake_pdf(&a,&f.folder,&source,|_|Ok(one_page()))["ok"],false,"{part}");
            if target.is_file(){assert_eq!(std::fs::read_to_string(target).unwrap(),"foreign words");}
            else{assert_eq!(std::fs::read_dir(&outside).unwrap().count(),0);}
        }
        for part in [".locust/attachments/report.pdf-pages/page-99.png",".locust/attachments/report.pdf.txt"]{
            let f=Fixture::new();let source=f.folder.join("report.pdf");std::fs::write(&source,"fake PDF").unwrap();
            let foreign=f.folder.join(part);std::fs::create_dir_all(foreign.parent().unwrap()).unwrap();std::fs::write(&foreign,"foreign").unwrap();
            let a=Authority::read(&f.store,Some(&f.folder)).unwrap();
            assert_eq!(fake_pdf(&a,&f.folder,&source,|_|Ok(one_page()))["ok"],false,"{part}");
            assert_eq!(std::fs::read_to_string(foreign).unwrap(),"foreign");
            assert!(!f.folder.join(".locust/attachments/report.pdf-pages/locust-reading.json").exists());
        }
    }
    #[test]
    fn job221_desk_fresh_pdf_invalid_page_count_and_oversize_page_are_refused(){
        for oversize in [false,true]{
            let f=Fixture::new();let source=f.folder.join("report.pdf");std::fs::write(&source,"fake PDF").unwrap();
            let a=Authority::read(&f.store,Some(&f.folder)).unwrap();
            let v=fake_pdf(&a,&f.folder,&source,|_|Ok(if oversize{
                crate::pdf::PdfReading{pages:1,text:vec![],pictures:vec![vec![0;crate::image_files::MAX_PREVIEW_BYTES as usize+1]]}
            }else{crate::pdf::PdfReading{pages:0,text:vec![],pictures:vec![b"one".to_vec()]}}));
            assert_eq!(v["ok"],false);
            assert!(!f.folder.join(".locust/attachments/report.pdf-pages/locust-reading.json").exists());
        }
    }
    #[test]
    fn job221_desk_fresh_pdf_refuses_a_replaced_project_and_failed_reader_creates_no_cache(){
        let f=Fixture::new();let source=f.folder.join("report.pdf");std::fs::write(&source,"fake PDF").unwrap();
        let a=Authority::read(&f.store,Some(&f.folder)).unwrap();
        assert_eq!(fake_pdf(&a,&f.folder,&source,|_|Err("parse failed".into()))["ok"],false);
        assert!(!f.folder.join(".locust").exists());
        let outside=f.root.join("outside");std::fs::create_dir_all(&outside).unwrap();
        let old=f.root.join("old-project");
        assert_eq!(fake_pdf(&a,&f.folder,&source,|bytes|{
            assert_eq!(bytes,b"fake PDF");
            std::fs::rename(&f.folder,&old).unwrap();std::os::unix::fs::symlink(&outside,&f.folder).unwrap();
            Ok(one_page())
        })["ok"],false);
        assert_eq!(std::fs::read_dir(outside).unwrap().count(),0);
        assert!(!old.join(".locust").exists());
    }
    #[test]
    fn job221_desk_folder_diff_does_not_run_a_repository_textconv_driver(){
        let f=Fixture::new();
        let git=|args:&[&str]|assert!(std::process::Command::new("git").args(args).current_dir(&f.folder).status().unwrap().success());
        git(&["init","-q"]);
        std::fs::write(f.folder.join(".gitattributes"),"*.txt diff=fixture\n").unwrap();
        std::fs::write(f.folder.join("tracked.txt"),"old\n").unwrap();
        git(&["add","."]);git(&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid","commit","-q","-m","Base"]);
        let marker=f.root.join("driver-was-called");
        let script=f.root.join("textconv.sh");
        std::fs::write(&script,format!("#!/bin/sh\nprintf called > '{}'\ncat \"$1\"\n",marker.display())).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&script,std::fs::Permissions::from_mode(0o700)).unwrap();
        git(&["config","diff.fixture.textconv",&script.to_string_lossy()]);
        std::fs::write(f.folder.join("tracked.txt"),"new\n").unwrap();
        let v=crate::desk_project::ProjectHandlers::default().answer(&f.store,Some(&f.folder),&crate::engine_api::InProcess,"folder:diff",&[]).unwrap().to_json_lossy();
        assert_eq!(v["kind"],"diff");assert!(v["text"].as_str().unwrap().contains("+new"));
        assert!(!marker.exists(),"browser diff may not execute a configured textconv driver");
    }
    #[test]
    fn job221_desk_folder_diff_skips_untracked_outbound_symlink_but_window_keeps_it(){
        let f=Fixture::new();
        let git=|args:&[&str]|assert!(std::process::Command::new("git").args(args).current_dir(&f.folder).status().unwrap().success());
        git(&["init","-q"]);git(&["-c","user.name=Fixture","-c","user.email=fixture@example.invalid","commit","-q","--allow-empty","-m","Base"]);
        std::fs::write(f.folder.join("ok.txt"),"shown in diff").unwrap();
        let outside=f.root.join("secret.txt");std::fs::write(&outside,"NEVER EXPORTED").unwrap();
        std::os::unix::fs::symlink(&outside,f.folder.join("link.txt")).unwrap();
        let local=crate::changes::read(&f.folder,None).unwrap();
        assert!(local.raw.contains("NEVER EXPORTED"));
        let v=crate::desk_project::ProjectHandlers::default().answer(&f.store,Some(&f.folder),&crate::engine_api::InProcess,"folder:diff",&[]).unwrap().to_json_lossy();
        assert_eq!(v["kind"],"diff");assert!(v["text"].as_str().unwrap().contains("shown in diff"));
        assert!(!v["text"].as_str().unwrap().contains("NEVER EXPORTED"));
        assert_eq!(crate::desk_project::ProjectHandlers::default().answer(&f.store,Some(&f.folder),&crate::engine_api::InProcess,"folder:diff",&[DeskValue::Json(json!("--all"))]).unwrap().to_json_lossy(),json!({"kind":"none","why":"not-a-repository"}));
    }
    #[test]
    fn job222_browser_download_preserves_exact_bytes_and_checks_24_mbs_and_file_authority(){
        let f=Fixture::new();let name=f.folder.join("file.bin");std::fs::write(&name,[0xff,0x00,0x04]).unwrap();
        let request=|p:&Path|f.ask("workspace:download",vec![json!(p)]).unwrap();
        assert_eq!(request(&name),json!({"ok":true,"name":"file.bin","bytes":{"$bytes":"/wAE"}}));
        let link=f.folder.join("alias.bin");std::os::unix::fs::symlink(&name,&link).unwrap();
        assert_eq!(request(&link)["name"],"alias.bin");
        let other=f.root.join("outside.bin");std::fs::write(&other,"not shared").unwrap();
        assert_eq!(request(&other)["message"],DOWNLOAD_OUTSIDE);
        let outbound=f.folder.join("outgoing.bin");std::os::unix::fs::symlink(&other,&outbound).unwrap();
        assert_eq!(request(&outbound)["message"],DOWNLOAD_OUTSIDE);
        std::fs::create_dir_all(f.store.root()).unwrap();let private=f.store.root().join("private.bin");std::fs::write(&private,"private").unwrap();
        assert_eq!(request(&private)["message"],DOWNLOAD_OUTSIDE);
        assert_eq!(answer(&f.store,Some(&f.root),"workspace:download",&[DeskValue::Json(json!(private))]).unwrap().to_json_lossy()["message"],DOWNLOAD_OUTSIDE);
        assert_eq!(request(&f.folder)["message"],DOWNLOAD_FAILED);
        assert_eq!(request(&f.folder.join("gone"))["message"],DOWNLOAD_FAILED);
        assert_eq!(f.ask("workspace:download",vec![]).unwrap()["message"],"There is no file to save.");
        let huge=f.folder.join("too-big");let file=std::fs::File::create(&huge).unwrap();file.set_len(crate::attachments::MAX_PASTED_BYTES as u64+1).unwrap();
        assert_eq!(request(&huge)["message"],DOWNLOAD_LARGE);
        assert_eq!(f.ask("workspace:download",vec![json!(name),json!(other)]).unwrap()["ok"],false);
    }
    #[test]
    fn job222_browser_paste_checks_bytes_and_names_and_never_replaces_an_attachment(){
        let f=Fixture::new();let args=|name:&str,bytes:&str|[DeskValue::Json(json!({"name":name,"bytes":{"$bytes":bytes}}))];
        let ask=|name:&str,bytes:&str|paste(&f.store,Some(&f.folder),&args(name,bytes)).unwrap().to_json_lossy();
        std::fs::create_dir_all(f.folder.join(".git/info")).unwrap();
        let exclude=f.folder.join(".git/info/exclude");std::fs::write(&exclude,"# kept
").unwrap();
        assert_eq!(ask("note.bin","AQID"),json!({"ok":true,"paths":[".locust/attachments/note.bin"],"copied":[".locust/attachments/note.bin"]}));
        assert_eq!(ask("note.bin","BAUG")["paths"][0],".locust/attachments/note-2.bin");
        assert_eq!(std::fs::read(f.folder.join(".locust/attachments/note.bin")).unwrap(),[1,2,3]);
        assert_eq!(std::fs::read(f.folder.join(".locust/attachments/note-2.bin")).unwrap(),[4,5,6]);
        assert_eq!(std::fs::read_to_string(&exclude).unwrap(),"# kept
.locust/
");
        for bad in ["","../other","nested/file","x:alt",".","..","a\\b","a
"]{assert_eq!(ask(bad,"AQID")["ok"],false);}
        for bad in ["", "bad!", "AQI", "AQI==="]{assert_eq!(ask("bad.bin",bad)["ok"],false);}
        assert_eq!(paste(&f.store,None,&args("good","AQID")).unwrap().to_json_lossy()["ok"],false);
        // Make this an otherwise valid, existing host-chosen folder.
        // The private-profile refusal is the only reason not to write.
        std::fs::create_dir_all(f.store.root()).unwrap();
        let private=f.store.root().canonicalize().unwrap();
        let result=paste(&f.store,Some(&private),&args("good","AQID")).unwrap().to_json_lossy();
        assert_eq!(result,json!({"ok":false,"message":"Choose the folder your teammates work in first."}));
        assert!(!private.join(".locust/attachments/good").exists());
        assert!(!private.join(".locust").exists());
        let big="A".repeat(crate::attachments::MAX_PASTED_BYTES.div_ceil(3)*4+4);
        assert_eq!(ask("big",&big)["message"],"That is too large to paste. Attach it with the + button instead.");
        let forged=DeskValue::Json(json!({"name":"bad","bytes":{"$bytes":"AQID"},"folder":f.root}));
        assert_eq!(paste(&f.store,Some(&f.folder),&[forged]).unwrap().to_json_lossy()["ok"],false);
        let forged_bytes=DeskValue::Json(json!({"name":"bad","bytes":{"$bytes":"AQID","extra":true}}));
        assert_eq!(paste(&f.store,Some(&f.folder),&[forged_bytes]).unwrap().to_json_lossy()["ok"],false);

        assert_eq!(std::fs::read_dir(f.folder.join(".locust/attachments")).unwrap().count(),2);
    }
    #[test]
    fn job222_browser_paste_refuses_outside_attachment_directory_and_git_exclude_links(){
        let f=Fixture::new();let outside=f.root.join("outside");std::fs::create_dir(&outside).unwrap();
        let ask=||paste(&f.store,Some(&f.folder),&[DeskValue::Json(json!({"name":"fixture.bin","bytes":{"$bytes":"AQID"}}))]).unwrap().to_json_lossy();
        std::os::unix::fs::symlink(&outside,f.folder.join(".locust")).unwrap();
        assert_eq!(ask()["ok"],false);assert_eq!(std::fs::read_dir(&outside).unwrap().count(),0);
        std::fs::remove_file(f.folder.join(".locust")).unwrap();
        std::fs::create_dir_all(f.folder.join(".git/info")).unwrap();let foreign=outside.join("exclude");
        std::fs::write(&foreign,"unchanged").unwrap();let exclude=f.folder.join(".git/info/exclude");
        std::os::unix::fs::symlink(&foreign,&exclude).unwrap();
        assert_eq!(ask()["ok"],false);assert_eq!(std::fs::read_to_string(&foreign).unwrap(),"unchanged");
        std::fs::remove_file(&exclude).unwrap();std::fs::hard_link(&foreign,&exclude).unwrap();
        assert_eq!(ask()["ok"],false);assert_eq!(std::fs::read_to_string(&foreign).unwrap(),"unchanged");
    }

}

#[cfg(any(target_os="macos",target_os="linux"))]
mod anchored {
    use super::*;
    use std::{ffi::CString,fs::{File,OpenOptions},io::{self,Read,Write},os::{fd::{AsRawFd,FromRawFd},unix::fs::{OpenOptionsExt,MetadataExt}}};
    fn c(name:&str)->io::Result<CString>{
        if name.is_empty()||name=="."||name==".."||name.contains('/')||name.contains('\\') {
            return Err(io::Error::other("Invalid cache component"));
        }
        CString::new(name).map_err(io::Error::other)
    }
    pub(super) struct Directory { file:File, path:PathBuf, root:PathBuf }
    impl Directory {
        pub(super) fn root(folder:&Path)->io::Result<Self>{
            let file=OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC).open(folder)?;
            let root=Self{file,path:folder.to_owned(),root:folder.to_owned()};root.here()?;Ok(root)
        }
        // Like the local attachment road, never write the owner's
        // .gitignore. An existing .git file (worktree) has no local exclude.
        // The actual exclude file is opened by descriptor, never via a link.
        pub(super) fn exclude(&self)->io::Result<()>{
            match std::fs::symlink_metadata(self.path.join(".git")){
                Err(e) if e.kind()==io::ErrorKind::NotFound=>return Ok(()),
                Ok(meta) if meta.is_file()=>return Ok(()),
                Ok(meta) if meta.is_dir()=>{},
                _=>return Err(io::Error::other("Could not keep the attachment out of Git")),
            }
            let info=self.child(".git",false)?.child("info",false)?;
            info.here()?;
            let name=c("exclude")?;
            let fd=unsafe{libc::openat(info.file.as_raw_fd(),name.as_ptr(),libc::O_RDWR|libc::O_CREAT|libc::O_NOFOLLOW|libc::O_CLOEXEC|libc::O_NONBLOCK,0o600)};
            if fd<0{return Err(io::Error::last_os_error());}
            let f=unsafe{File::from_raw_fd(fd)};
            if !f.metadata()?.is_file()||f.metadata()?.nlink()!=1||!file_authority::opened_here(&f,&info.path.join("exclude"),std::slice::from_ref(&self.root))?{
                return Err(io::Error::other("Could not keep the attachment out of Git"));
            }
            f.try_lock().map_err(|_|io::Error::other("Git exclude file is busy"))?;
            let mut f=crate::shared_write::Locked::new(f);
            let mut text=String::new();
            (&mut *f).take(1024*1024+1).read_to_string(&mut text)?;
            if text.len()>1024*1024{return Err(io::Error::other("Git exclude file is too large"));}
            if let Some(next)=crate::attachments::exclude_with(&text){
                // exclude_with preserves the old exact prefix. Append
                // only the missing line, never replace somebody's rules.
                f.write_all(next[text.len()..].as_bytes())?;f.sync_all()?;
            }
            Ok(())
        }
        pub(super) fn here(&self)->io::Result<()>{
            if !file_authority::opened_here(&self.file,&self.path,std::slice::from_ref(&self.root))? {
                return Err(io::Error::other("The cache directory moved"));
            }
            Ok(())
        }
        pub(super) fn child(&self,name:&str,exclusive:bool)->io::Result<Self>{
            self.here()?;
            let component=c(name)?;
            // mkdirat never follows a final symlink: a preexisting entry
            // must then pass O_NOFOLLOW|O_DIRECTORY on its opened fd.
            let made=unsafe{libc::mkdirat(self.file.as_raw_fd(),component.as_ptr(),0o700)};
            if made!=0 {
                let error=io::Error::last_os_error();
                if exclusive||error.kind()!=io::ErrorKind::AlreadyExists{return Err(error);}
            }
            let fd=unsafe{libc::openat(self.file.as_raw_fd(),component.as_ptr(),libc::O_RDONLY|libc::O_DIRECTORY|libc::O_NOFOLLOW|libc::O_CLOEXEC)};
            if fd<0{return Err(io::Error::last_os_error());}
            let file=unsafe{File::from_raw_fd(fd)};
            let child=Self{file,path:self.path.join(name),root:self.root.clone()};
            child.here()?;
            Ok(child)
        }
        pub(super) fn new_file(&self,name:&str,bytes:&[u8])->io::Result<()>{
            self.here()?;
            let component=c(name)?;
            let fd=unsafe{libc::openat(self.file.as_raw_fd(),component.as_ptr(),libc::O_WRONLY|libc::O_CREAT|libc::O_EXCL|libc::O_NOFOLLOW|libc::O_CLOEXEC,0o600)};
            if fd<0{return Err(io::Error::last_os_error());}
            let mut file=unsafe{File::from_raw_fd(fd)};
            if !file_authority::opened_here(&file,&self.path.join(name),std::slice::from_ref(&self.root))? {
                return Err(io::Error::other("The cache file moved"));
            }
            file.write_all(bytes)?;
            file.sync_all()
        }
    }
}

#[cfg(any(target_os="macos",target_os="linux"))]
fn paste_anchored(folder:&Path,name:&str,bytes:&[u8])->Result<String,String>{
    use anchored::Directory;
    use std::{collections::HashSet,io::ErrorKind};
    const BAD:&str="That could not be attached.";
    let root=Directory::root(folder).map_err(|_|BAD)?;
    let base=root.child(".locust",false).and_then(|d|d.child("attachments",false)).map_err(|_|BAD)?;
    root.exclude().map_err(|_|BAD)?;
    let mut taken=HashSet::new();
    loop{
        let relative=crate::attachments::attachment_destination(name,&taken)?;
        let leaf=relative.strip_prefix(".locust/attachments/").ok_or(BAD)?;
        match base.new_file(leaf,bytes){
            Ok(())=>return Ok(relative),
            Err(e) if e.kind()==ErrorKind::AlreadyExists=>{taken.insert(leaf.to_owned());},
            Err(_)=>return Err(BAD.into()),
        }
    }
}
#[cfg(not(any(target_os="macos",target_os="linux")))]
fn paste_anchored(_folder:&Path,_name:&str,_bytes:&[u8])->Result<String,String>{
    Err("That could not be attached.".into())
}

/// Create only a new attachment reading, never overwrite or remove one.
/// macOS and Linux can anchor these writes to directory descriptors and
/// verify their identities before opening an output. No browser-selected
/// path is used as a component.
#[cfg(any(target_os="macos",target_os="linux"))]
fn fresh_pdf(folder:&Path,name:&str,cache:&str,digest:&str,bytes:&[u8],
    read:impl FnOnce(&[u8])->Result<crate::pdf::PdfReading,String>)->Result<Value,String>{
    use std::io;
    use anchored::Directory;
    let folder=folder.to_owned();
    let write=(||->io::Result<Value>{
        // Read the source bytes given by the checked descriptor. Rendering
        // does not touch the project, so a failed parser creates nothing.
        let reading=read(bytes).map_err(io::Error::other)?;
        if reading.pictures.len()>crate::pdf::MAX_PICTURES||reading.pictures.len()>reading.pages{return Err(io::Error::other("Invalid page count"));}
        let root=Directory::root(&folder)?;
        let base=root.child(".locust",false)?.child("attachments",false)?;
        let page_dir=format!("{cache}-pages");
        let pages=base.child(&page_dir,true)?;
        let mut pictures=Vec::new();
        for (i,png) in reading.pictures.iter().enumerate(){
            if png.len() as u64>crate::image_files::MAX_PREVIEW_BYTES{return Err(io::Error::other("Too large to preview"));}
            let picture=crate::pdf::picture_name(i+1);
            pages.new_file(&picture,png)?;
            pictures.push(format!("{}/{page_dir}/{picture}",crate::attachments::ATTACHMENT_DIR));
        }
        let text=if reading.text.iter().any(|t|!t.trim().is_empty()){
            let text_name=format!("{cache}.txt");
            let text=crate::pdf::reading_text(name,&reading);
            base.new_file(&text_name,text.as_bytes())?;
            Some(format!("{}/{text_name}",crate::attachments::ATTACHMENT_DIR))
        }else{None};
        // Receipt last. A failure leaves no claim to a complete reading,
        // and subsequent attempts refuse the incomplete cache rather
        // than guessing which of its files belong to the browser.
        let receipt=json!({"digest":digest,"readable":{"pages":reading.pages,"pictures":pictures,"text":text}});
        pages.new_file("locust-reading.json",receipt.to_string().as_bytes())?;
        let mut answer=json!({"ok":true,"pages":reading.pages,"pictures":pictures});
        if let Some(text)=text{answer["text"]=json!(text);}
        Ok(answer)
    })();
    write.map_err(|_|"Locust could not read that PDF.".into())
}
#[cfg(not(any(target_os="macos",target_os="linux")))]
fn fresh_pdf(_folder:&Path,_name:&str,_cache:&str,_digest:&str,_bytes:&[u8],
    _read:impl FnOnce(&[u8])->Result<crate::pdf::PdfReading,String>)->Result<Value,String>{
    Err("Locust could not read that PDF.".into())
}
