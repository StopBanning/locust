//! Job 225: actual mounted prose, distinct from chrome, with optional faces
//! declared before the same view builds and measured by the actual Rune fonts.
use super::*;
use locust_core::workspace_settings as settings;
use rune::Family;

struct Fixture(std::path::PathBuf, store::Store);
impl Drop for Fixture {
    fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
}
fn store() -> Fixture {
    let root = std::env::temp_dir().join(format!("locust-reading-fonts-{}", locust_core::invariants::unique_nanos()));
    let store = store::Store::new(root.join("native"),root.join("electron")).unwrap();
    store.save_json("teammates.json", &serde_json::json!({"schemaVersion":1,"teammates":[],"settings":{}})).unwrap();
    Fixture(root,store)
}

fn settle(rt: &mut rune::Runtime<State>) {
    rt.frame(0.016);
    rt.settle_all();
    rt.frame(0.016);
}

#[inline(never)]
fn mount(s: State) -> Box<rune::Runtime<State>> {
    let mut rt = Box::new(rune::Runtime::with_text(s, crate::view, (1700.0, 1200.0), rune::Env::new(true,1.0),
        rune::text::TextSystem::new(crate::look::BASE_FONTS,crate::look::FAMILIES)));
    rt.on_key = Some(crate::on_key);
    settle(&mut rt);
    rt
}

fn press(rt: &mut rune::Runtime<State>, key: &str) {
    let (x,y) = rt.find(key).unwrap_or_else(|| panic!("missing visible font control {key}"));
    rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.016);
}

fn font_receipt(rt: &mut rune::Runtime<State>) {
    rt.update(|s,_| crate::settings_panel::finish_io_test(s));
    settle(rt);
}

fn by_key(rt: &rune::Runtime<State>, key: &str) -> rune::ElementInfo {
    rt.elements().into_iter().find(|e| !e.exiting && e.key.as_deref()==Some(key)).unwrap_or_else(|| panic!("no {key} in mounted view"))
}

fn reading_words(rt: &rune::Runtime<State>, words: &[&str], window: &str) {
    let mut wrong=Vec::new();
    for word in words {
        let found:Vec<_>=rt.elements().into_iter().filter(|e| !e.exiting && e.text.as_deref()==Some(*word) && e.text_style.is_some()).collect();
        if found.is_empty() { wrong.push(format!("{window}: not drawn {word:?}")); }
        for e in found {
            if e.text_style.unwrap().family!=Family::Prose { wrong.push(format!("{window}: {:?} in {:?} at {}",word,e.text_style.unwrap().family,e.path)); }
        }
    }
    assert!(wrong.is_empty(), "reading face missed mounted prose:\n{}",wrong.join("\n"));
}

fn transcript(s:&mut State) {
    crate::scenes::ledger_scene(s,false,false);
    let items=vec![
        ledger::Item::User("Reader fixture user".into()),
        ledger::Item::Assistant{item_id:"reader-words".into(),text:"## Reader fixture heading\n\nReader fixture answer.\n\n#### Reader fixture deep heading\n\n**Bold fixture** and *Italic fixture* with `code fixture`.".into(),r#final:true},
        ledger::Item::Plan{id:"reader-plan".into(),steps:vec![ledger::PlanStep{text:"Reader fixture plan step".into(),state:"done".into()}],finished:true,stopped:false,proposed:false},
    ];
    let pane=s.ledger.as_mut().unwrap();pane.items=items.clone();pane.snapshot.items=items;
}

fn appearance(s: &mut State) {
    crate::pages::show(s,crate::pages::Page::Settings);
    s.settings_panel.page=Some(crate::settings_pages::SettingsPageId::Appearance);
}

#[test]
fn job225_real_font_radios_change_the_open_conversation_and_release_preview_faces() {
    let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
    let f=store();
    let mut s=State::default(); transcript(&mut s);
    s.data=Some(f.1.clone()); s.settings_panel.settings=settings::load(&f.1).unwrap();
    let mut rt=mount(s);
    let base_bytes=crate::look::BASE_FONTS.iter().map(|b|b.len()).sum::<usize>();
    assert_eq!(rt.embedded_font_sources(),(5,base_bytes),"startup must not parse Paper or any selectable extra face");
    let epoch = rune::text::font_epoch();
    for _ in 0..8 { rt.frame(0.016); }
    assert_eq!(rune::text::font_epoch(), epoch, "an unchanged reading list never invalidates measurements");
    // Runtime::update calls update_if(... true), invalidates the view and
    // commits it on the next frame even when font choices did not change.
    for n in 0..8 {
        rt.update(|s,_| s.settings_panel.error = format!("Reader fixture status {n}"));
        rt.frame(0.016);
    }
    assert_eq!(rune::text::font_epoch(), epoch, "ordinary thread redraws don't rebuild the same palette");
    rt.update(|s,_| s.settings_panel.error.clear());
    rt.update(|s,_|appearance(s));settle(&mut rt);
    let preview_bytes=base_bytes+crate::look::extra_faces("figtree","geist",true).iter().map(|f|f.bytes.len()).sum::<usize>();
    assert_eq!(rt.embedded_font_sources(),(14,preview_bytes),"the visible previews each require their actual face");
    let preview_epoch = rune::text::font_epoch();
    for _ in 0..8 { rt.frame(0.016); }
    assert_eq!(rune::text::font_epoch(), preview_epoch, "an idle open picker does not rebuild its fonts");
    for n in 0..8 {
        rt.update(|s,_| s.settings_panel.error = format!("Reader fixture status {n}"));
        rt.frame(0.016);
    }
    assert_eq!(rune::text::font_epoch(), preview_epoch, "ordinary picker redraws don't rebuild the same palette");
    rt.update(|s,_| s.settings_panel.error.clear());settle(&mut rt);
    assert!(by_key(&rt,"settings-line-reply-font").rect[1] < by_key(&rt,"settings-line-code-font").rect[1]);
    for (id,short,label) in [("figtree","Figtree","Figtree"),("geist","Geist","Geist"),("inter","Inter","Inter"),("atkinson","Atkinson","Atkinson Hyperlegible Next"),("system","System","System")] {
        let e=by_key(&rt,&format!("settings-reply-font-{id}"));
        assert_eq!(e.role,"radio"); assert_eq!(e.text.as_deref(),Some(short)); assert_eq!(e.label.as_deref(),Some(label));
        assert_eq!(e.text_style.unwrap().family,crate::look::preview_reply_face(id));
    }
    for (id,short,label) in [("geist","Geist","Geist Mono"),("paper","Paper","Paper Mono"),("jetbrains","JetBrains","JetBrains Mono"),("atkinson","Atkinson","Atkinson Hyperlegible Mono")] {
        let e=by_key(&rt,&format!("settings-code-font-{id}"));
        assert_eq!(e.role,"radio");assert_eq!(e.text.as_deref(),Some(short));assert_eq!(e.label.as_deref(),Some(label));
        assert_eq!(e.text_style.unwrap().family,Family::Named(label));
    }
    // Press the real radio, leave the actual Settings screen with Escape:
    // the same open Runtime and thread take the new face, with no restart.
    for reply in ["inter","geist","atkinson","system","figtree"] {
        press(&mut rt,&format!("settings-reply-font-{reply}"));
        assert_eq!(rt.prose_font_family(),crate::look::reply_face(reply));
        font_receipt(&mut rt);
        assert_eq!(settings::load(&f.1).unwrap().reply_font,reply);
        rt.key(rune::Key::Escape.into());settle(&mut rt);
        assert!(crate::pages::is(&rt.state,crate::pages::Page::Conversation),"Escape leaves the preview");
        reading_words(&rt,&["Reader fixture user","Reader fixture heading","Reader fixture deep heading","Reader fixture answer."],"thread");
        let extra=crate::look::extra_faces(reply,"geist",false);
        assert_eq!(rt.embedded_font_sources(),(5+extra.len(),base_bytes+extra.iter().map(|f|f.bytes.len()).sum::<usize>()),"unpicked preview faces released for {reply}");
        rt.update(|s,_|appearance(s));settle(&mut rt);
    }
    for code in ["jetbrains","atkinson","paper","geist"] {
        press(&mut rt,&format!("settings-code-font-{code}"));
        assert_eq!(rt.font_families(),crate::look::families_for(code));
        font_receipt(&mut rt);
        assert_eq!(settings::load(&f.1).unwrap().code_font,code);
        rt.key(rune::Key::Escape.into());settle(&mut rt);
        let extra=crate::look::extra_faces("figtree",code,false);
        assert_eq!(rt.embedded_font_sources(),(5+extra.len(),base_bytes+extra.iter().map(|f|f.bytes.len()).sum::<usize>()));
        rt.update(|s,_|appearance(s));settle(&mut rt);
    }
    // A real failed settings write must leave the visible face unchanged.
    press(&mut rt,"settings-reply-font-inter");
    font_receipt(&mut rt);
    let p=f.1.root().join("teammates.json");
    std::fs::remove_file(&p).unwrap();std::fs::create_dir(&p).unwrap();
    press(&mut rt,"settings-reply-font-geist");
    assert_eq!(rt.prose_font_family(),crate::look::reply_face("geist"),"the pressed preference is drawn while saving");
    font_receipt(&mut rt);
    assert!(!rt.state.settings_panel.error.is_empty(),"failed write is spoken");
    assert_eq!(rt.state.settings_panel.settings.reply_font,"inter");
    assert_eq!(rt.prose_font_family(),crate::look::reply_face("inter"));
    eprintln!("font registrations: launch 5/{base_bytes} bytes, preview 14/{preview_bytes} bytes; selected/left counts verified");
}

#[test]
fn job225_all_font_previews_fit_and_press_at_the_minimum_window_width() {
    let _families=rune::text::with_families(crate::look::FAMILIES.0,crate::look::FAMILIES.1);
    let f=store();
    let mut s=State::default();transcript(&mut s);
    s.data=Some(f.1.clone());s.settings_panel.settings=settings::load(&f.1).unwrap();
    appearance(&mut s);
    let mut rt=mount(s);
    rt.set_viewport((locust_core::window_bounds::MIN_WINDOW_WIDTH as f32,1200.0),1.0);
    settle(&mut rt);
    for (kind, ids) in [("reply",settings::REPLY_FONTS),("code",settings::CODE_FONTS)] {
        for &id in ids {
            let row=by_key(&rt,&format!("settings-line-{kind}-font-row"));
            let key=format!("settings-{kind}-font-{id}");
            let radio=by_key(&rt,&key);
            let [x,y,w,h]=radio.rect;
            let expected=rune::text::measure(radio.text.as_deref().unwrap(),&[],radio.text_style.unwrap(),None).0;
            assert!(w >= expected, "{key}: the whole preview fits, not a clipped shorter label: {w} vs {expected}");
            assert_eq!(h,24.0,"{key}: the original control height");
            let words=rt.elements().into_iter().find(|e|e.role=="heading"&&e.text.as_deref()==Some(if kind=="reply"{"Reply font"}else{"Code font"})).unwrap();
            assert!(x >= words.rect[0]+words.rect[2] && x+w <= row.rect[0]+row.rect[2]+0.5,
                "{key}: the preview is right of the words and inside its line: {:?} vs {:?}, {:?}",radio.rect,words.rect,row.rect);
            assert!(y >= row.rect[1] && y+h <= row.rect[1]+row.rect[3]+0.5);
            assert_eq!(y,by_key(&rt,&format!("settings-{kind}-font-{}",ids[0])).rect[1],"{key}: every choice is on the one line");
            press(&mut rt,&key);
            let selected=if kind=="reply" {&rt.state.settings_panel.settings.reply_font} else {&rt.state.settings_panel.settings.code_font};
            assert_eq!(selected.as_str(),id,"the actual visible radio accepted the press");
            settle(&mut rt);
        }
    }
}

fn with_reader(s:&mut State) {s.settings_panel.settings.reply_font="atkinson".into();}

#[inline(never)]
fn thread_reading(){
    let mut s=State::default();transcript(&mut s);with_reader(&mut s);
    let rt=mount(s);
    reading_words(&rt,&["Reader fixture user","Reader fixture heading","Reader fixture deep heading","Reader fixture answer.","Reader fixture plan step"],"thread/plan");
}
#[inline(never)]
fn beside_reading(){
    let mut s=State::default();crate::scenes::org_beside_scene(&mut s);
    let owner=s.teammates[0].name.clone();
    s.beside.as_mut().unwrap().owner_name=Some(owner.clone());
    with_reader(&mut s);
    s.beside.as_mut().unwrap().items=vec![
        ledger::Item::User("Reader fixture beside user".into()),
        ledger::Item::Assistant{item_id:"r".into(),text:"Reader fixture beside answer".into(),r#final:true}
    ];
    let rt=mount(s);
    reading_words(&rt,&["Reader fixture beside user","Reader fixture beside answer"],"beside");
    let label=by_key(&rt,"beside-name");
    assert_eq!(label.text.as_deref(),Some(owner.as_str()),"the panel names the actual teammate");
    assert_eq!(label.text_style.unwrap().family,Family::Sans,"the panel's teammate label stays Figtree");
}
#[inline(never)]
fn rooms_reading(){
    use locust_core::room_store::{PublicRoom,RoomPost};
    let mut s=State::default();crate::scenes::team_scene(&mut s);
    let id=s.teammates[0].id.clone(); let second=s.teammates[1].id.clone(); let room_id="reader-room".to_owned();
    let post=RoomPost{post_id:"reader-post".into(),text:"Reader fixture room user".into(),at:"2026-12-01T10:00:00Z".into(),
        missions:std::collections::BTreeMap::from([(id.clone(),"reader-m".into()),(second.clone(),"reader-m2".into())]),queued:vec![],starting:vec![],refused:Default::default(),to:vec![]};
    crate::pages::show(&mut s,crate::pages::Page::Rooms);
    s.rooms.active=crate::room_screen::RoomView::Room(room_id.clone());
    s.rooms.rooms=vec![PublicRoom{room_id,name:"Reader room".into(),teammate_ids:vec![id.clone(),second.clone()],created_at:String::new(),posts:vec![post],tasks:vec![]}];
    s.rooms.readable=true;
    s.mission_owners.insert("reader-m".into(),id);
    s.ledger_summaries.insert("reader-m".into(),ledger::Summary{mission_id:"reader-m".into(),runtime:"codex".into(),model:"model".into(),created_at:"2026-12-01T10:00:01Z".into(),..Default::default()});
    s.rooms.transcripts.insert("reader-m".into(),crate::room_screen::RoomTranscriptView{phase:"completed".into(),answer_text:"## Reader fixture room heading\n\nReader fixture room answer".into(),started_at:"2026-12-01T10:00:01Z".into(),runtime:"codex".into(),model:"model".into(),..Default::default()});
    s.mission_owners.insert("reader-m2".into(),second);
    s.ledger_summaries.insert("reader-m2".into(),ledger::Summary{mission_id:"reader-m2".into(),runtime:"codex".into(),model:"model".into(),created_at:"2026-12-01T10:00:02Z".into(),..Default::default()});
    s.rooms.transcripts.insert("reader-m2".into(),crate::room_screen::RoomTranscriptView{phase:"completed".into(),answer_text:"Reader fixture other room answer".into(),started_at:"2026-12-01T10:00:02Z".into(),runtime:"codex".into(),model:"model".into(),..Default::default()});
    with_reader(&mut s);
    let rt=mount(s);
    reading_words(&rt,&["Reader fixture room user","Reader fixture room heading","Reader fixture room answer","Reader fixture other room answer"],"room");
}
#[inline(never)]
fn compare_reading(){
    use locust_core::compare::{Compare,CompareRoute,CompareSlot,CompareSlotId};
    let mut s=State::default();crate::scenes::team_scene(&mut s);
    let slot=|slot:CompareSlotId,id:&str| CompareSlot{slot,route:CompareRoute::new("codex","model"),mission_ids:vec![id.into()],refused:None,retried:vec![],folder:None};
    for (id,words) in [("reader-a","Reader fixture compare answer A"),("reader-b","Reader fixture compare answer B")] {
        s.compare.snapshots.insert(id.into(),ledger::Snapshot{tip:id.into(),items:vec![ledger::Item::Assistant{item_id:id.into(),text:words.into(),r#final:true}],..Default::default()});
    }
    s.compare.compares=vec![Compare{compare_id:"reader-cmp".into(),teammate_id:None,prompt:"Reader fixture compare user".into(),created_at:"2026-12-01T10:00:00Z".into(),
        slots:vec![slot(CompareSlotId::A,"reader-a"),slot(CompareSlotId::B,"reader-b")],changes:false,changes_in:None,blind:false,kept:None,judge:None,base:None,rerun_of:None,reruns:vec![],settled:false,point_drafts:vec![]}];
    crate::pages::show(&mut s,crate::pages::Page::Compare);
    s.compare.active_id=Some("reader-cmp".into());s.compare.loaded=true;with_reader(&mut s);
    let rt=mount(s);
    reading_words(&rt,&["Reader fixture compare user","Reader fixture compare answer A","Reader fixture compare answer B"],"comparison");
}
#[inline(never)]
fn document_reading(){
    let mut s=State::default();crate::scenes::reply_code_scene(&mut s);
    s.file_view=Some((crate::reply_actions::FileTarget{path:"reader.md".into(),start:1,end:1},Ok("## Reader fixture document heading\n\nReader fixture document paragraph.".into())));
    with_reader(&mut s);
    let rt=mount(s);
    reading_words(&rt,&["Reader fixture document heading","Reader fixture document paragraph."],"File Viewer");
}
#[test]
fn job225_reading_font_walks_the_real_thread_beside_room_compare_and_file_viewer() {
    thread_reading(); beside_reading(); rooms_reading(); compare_reading(); document_reading();
}

/// Independent old source catalogue + Family::Sans vs new default
/// registrations + Family::Prose, on the same text, clips, sizes and style.
/// Use the actual renderer's quads and the atlas alpha bytes they sample.
fn painted_sample(dark:bool,reading:bool,reply:&'static str,code:&'static str,missing:bool)->(Vec<String>,Vec<Vec<u8>>,(usize,usize)){
    std::thread::Builder::new().stack_size(2*1024*1024).spawn(move||{
        let _families = rune::text::with_families(crate::look::FAMILIES.0, crate::look::FAMILIES.1);
        let settings=settings::WorkspaceSettings{reply_font:reply.into(),code_font:code.into(),..Default::default()};
        let mut rt=rune::Runtime::with_text((settings,reading,missing),|(s,reading,missing),cx|{
            if *reading {crate::look::configure_fonts(s,false);}
            let p=Palette::new(cx.system_dark());
            let family=if *reading {Family::Prose}else{Family::Sans};
            if *missing {
                return col().child(text("Жλ").font(type_::prose("standard").family(family)).color(p.text));
            }
            let sample="Reader bold italic -> code ⇧ Жλ";
            let mut spans=Vec::new();
            if !*missing {
                spans.push(rune::Span::new(7,11).bold());
                spans.push(rune::Span::new(12,18).italic());
                spans.push(rune::Span::new(19,26).mono());
            }
            col().w_full().gap(8.0).child(text("Reader UI").font(type_::BODY).color(p.text))
                .child(text("Reader title").font(type_::reply_heading("standard",1.15).family(family)).color(p.text))
                .child(rune::rich(sample,spans).font(type_::prose("standard").family(family)).color(p.text))
                .child(text("=> != ->").font(type_::REPLY_CODE).color(p.text))
        },(640.0,240.0),rune::Env::new(dark,1.0),rune::text::TextSystem::new(
            if reading {crate::look::BASE_FONTS}else{crate::look::FONTS},crate::look::FAMILIES));
        rt.frame(0.0);
        // For the fallback-only witness, a glyph's vertical origin is
        // still determined by the selected *primary* face's line metrics.
        // Compare its complete paint after that uniform baseline shift,
        // not the baseline of an unrelated chosen face. The default
        // entire-paint comparison below uses the original coordinates.
        let baseline = if missing { rt.instances.first().map_or(0.0, |i|i.rect[1]) } else {0.0};
        let elements=rt.instances.iter().map(|i| {
            let mut glyph=*i;
            glyph.rect[1]-=baseline;
            format!("{glyph:?}")
        }).collect::<Vec<_>>();
        let masks=(0..rt.glyph_atlas_page_count()).map(|n|rt.glyph_atlas_page(n).unwrap().to_vec()).collect::<Vec<_>>();
        (elements,masks,rt.embedded_font_sources())
    }).unwrap().join().unwrap()
}
#[test]
fn job225_default_paint_and_glyph_masks_are_identical_and_other_faces_are_really_drawn(){
    for dark in [true,false]{
        let old=painted_sample(dark,false,"figtree","geist",false);
        let def=painted_sample(dark,true,"figtree","geist",false);
        assert_eq!(old.0,def.0,"all painted instances at the old default");
        assert!(old.1==def.1,"every alpha texel at the old default");
        assert_eq!((old.2.0,def.2.0),(6,5),"actual parsed sources, eager old vs lazy native");
        for reply in ["geist","inter","atkinson","system"] {
            let new=painted_sample(dark,true,reply,"geist",false);
            assert!(new.0!=def.0 || new.1!=def.1,"{reply} fell back to the whole default face");
        }
        for code in ["paper","jetbrains","atkinson"] {
            let new=painted_sample(dark,true,"figtree",code,false);
            assert!(new.0!=def.0 || new.1!=def.1,"{code} fell back to the whole default face");
        }
    }
    // Inter and Atkinson Next's vendored files do not have Cyrillic Ж;
    // the selected families must still paint it in the existing fallback.
    let fallback=painted_sample(true,false,"figtree","geist",true);
    assert!(fallback.1.iter().any(|p|p.iter().any(|&v|v!=0)));
    for reply in ["inter","atkinson"] {
        let missing=painted_sample(true,true,reply,"geist",true);
        assert_eq!(missing.0,fallback.0,"{reply} did not lay out the fallback glyphs in the existing face, relative to the line baseline");
        assert!(missing.1==fallback.1,"{reply} did not paint the actual fallback glyphs");
    }
}

#[test]
fn job225_jetbrains_code_keeps_the_unligated_glyph_sequence_in_block_and_inline() {
    let prefs=settings::WorkspaceSettings{code_font:"jetbrains".into(),..Default::default()};
    let mut rt=rune::Runtime::with_text(prefs,|s,_|{
        crate::look::configure_fonts(s,false);
        col().child(text("a->b").key("plain-code").font(type_::REPLY_CODE))
            .child(rune::rich("a->b",vec![rune::Span::new(0,4).mono()]).key("inline-code").font(type_::REPLY_CODE.family(Family::Prose)))
    },(500.0,180.0),rune::Env::new(true,1.0),rune::text::TextSystem::new(crate::look::BASE_FONTS,crate::look::FAMILIES));
    rt.frame(0.0);
    assert_eq!(rt.font_families(),("Figtree, Geist","JetBrains Mono, Geist Mono"));
    for key in ["plain-code","inline-code"] {
        let [x,y,w,h]=rt.elements().into_iter().find(|n|n.key.as_deref()==Some(key)).unwrap().rect;
        let glyphs=rt.instances.iter().filter(|i|i.params[1]==rune::render::KIND_GLYPH && i.rect[0]<x+w && i.rect[0]+i.rect[2]>x && i.rect[1]<y+h && i.rect[1]+i.rect[3]>y).count();
        assert_eq!(glyphs,4,"{key}: a, hyphen, > and b remain individual glyphs");
    }
}

/// The approved Settings pictures are drawn on every computer the tests run on: no word in them may take a face the
/// computer brings.
#[test]
fn the_settings_picture_writes_system_in_a_face_locust_carries() {
    let mut s = State::default();
    crate::settings_panel::scene(&mut s);
    let rt = mount(s);
    let system = by_key(&rt, "settings-reply-font-system");
    assert_eq!(system.text.as_deref(), Some("System"));
    assert_eq!(system.text_style.unwrap().family, Family::Named("Geist"));
}
