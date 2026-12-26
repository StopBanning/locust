//! The actual phone switch and device Remove; only the relay/socket and the
//! other device are stand-ins. Keys are generated, never logged or printed.
use super::*;
use rune::{Env, Runtime, Mods};

#[inline(never)]
fn whole_phone_window(store:locust_core::store::Store,relay:&FakeRelay)->Box<Runtime<State>>{
    let connector=relay.connector();
    let mut rt=Box::new(Runtime::new(headless_state(store,move |link|link.set_test_relay(connector,"https://relay.test",None)),crate::view,(1240.,860.),Env::new(true,1.)));
    rt.state.layout_pref="wide".into();rt.on_key=Some(crate::on_key);
    rt.update(|s,tx|{crate::poll(s,0.,tx);});rt.frame(0.);
    pump_until(&mut rt,"saved phone state receipt",|s|!s.phone_anywhere_link.phone_busy());rt
}
fn press(rt:&mut Runtime<State>,target:&str,keyboard:bool){
    if keyboard {
        rt.set_tab_visits_controls(true);
        for _ in 0..160 {
            if rt.elements().iter().any(|e|!e.exiting&&e.focused&&e.key.as_deref()==Some(target)) {
                rt.key(KeyEvent{key:Key::Text(" ".into()),mods:Mods::default()});rt.frame(0.05);return;
            }
            rt.key(KeyEvent{key:Key::Tab,mods:Mods::default()});rt.frame(0.05);
        }
        panic!("keyboard did not reach {target}");
    }
    for _ in 0..50 {
        rt.frame(0.05);
        let (x,y)=rt.find(target).unwrap_or_else(||panic!("no {target}"));
        if rt.element_at(x,y).is_some_and(|hit|hit.key()==Some(target)||hit.path().contains(&format!("/{target}"))){rt.pointer_down(x,y);rt.pointer_up(x,y);rt.frame(0.05);return;}
        let (px,py)=rt.find("settings-pane").unwrap();rt.wheel(px,py,if y>py{150.}else{-150.});rt.frame(0.2);
    }
    panic!("phone control never came into view: {target}");
}
fn saved_devices(store:&locust_core::store::Store)->Vec<serde_json::Value>{
    let raw=std::fs::read_to_string(store.root().join(PHONE_ANYWHERE_FILE)).expect("paired phone receipt file");
    let value:serde_json::Value=serde_json::from_str(&raw).expect("valid receipt file");
    value["devices"].as_array().expect("device list").clone()
}
#[test]
fn job242_b3_task16_pairs_and_removes_an_actual_phone_through_the_mounted_settings(){
    use locust_core::relay_crypto::{Direction,LinkSide,aad_of,device_id_of,link_keys,new_pc_keys,pairing_proof,seal_json};
    for keyboard in [false,true]{
        let (_root,store)=temp_store("whole-phone-task");let relay=FakeRelay::new();let mut rt=whole_phone_window(store.clone(),&relay);
        press(&mut rt,"phone-switch",keyboard);pump_until(&mut rt,"relay connected and phone code",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.enabled&&a.connected&&a.code.as_ref().is_some_and(|c|!c.desk)));
        assert!(current_phone_note(&rt,"phone-anywhere-status",CONNECTED_RELAY));
        let code=rt.state.phone_anywhere.as_ref().unwrap().code.as_ref().unwrap();
        let parts:Vec<_>=code.url.split("#p=").nth(1).unwrap().split('.').collect();assert_eq!(parts.len(),3,"ordinary phone pairing code, not full-window code");
        let (room,pc,secret)=(parts[0],parts[1],parts[2]);let mine=new_pc_keys();let device=device_id_of(&mine.public_key);
        let keys=link_keys(&mine.private_key,pc,room,LinkSide::Device).unwrap();
        let hello=seal_json(&keys.seal,&serde_json::json!({"v":1,"kind":"pair","proof":pairing_proof(secret),"name":"Fixture phone"}),&aad_of(room,&device,Direction::DeviceToPc)).unwrap();
        relay.push_frame(serde_json::json!({"t":"msg","from":"pairing:p1","n":hello.n,"c":hello.c,"k":mine.public_key}));
        pump_until(&mut rt,"ordinary phone paired",|s|s.phone_anywhere.as_ref().is_some_and(|a|a.devices.iter().any(|d|d.id==device&&d.desk!=Some(true))));
        let remove=format!("phone-remove-{device}");assert!(rt.find(&remove).is_some());assert!(all_text(&rt.elements()).contains("Fixture phone"));
        assert_eq!(saved_devices(&store).iter().filter(|d|d["id"]==device).count(),1);
        press(&mut rt,&remove,keyboard);pump_until(&mut rt,"phone removed",|s|!s.phone_anywhere_link.phone_busy()&&s.phone_anywhere.as_ref().is_some_and(|a|a.devices.is_empty()));
        assert!(rt.find(&remove).is_none());assert!(saved_devices(&store).is_empty());assert_eq!(sent(&relay,"remove"),1);
        assert!(rt.state.phone_anywhere.as_ref().unwrap().enabled,"removing one phone does not turn the link off");
    }
}
