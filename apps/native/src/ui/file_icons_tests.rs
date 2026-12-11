use super::*;
use crate::{Palette, State};
use rune::{ElementInfo, Env, Runtime, render::KIND_IMAGE};

#[test]
fn maps_every_icon_kind_and_keeps_electrons_extensions() {
    use Kind::*;
    let cases = [
        (Rust, &["lib.rs", r"C:\src\LIB.RS"][..]),
        (TypeScript, &["lib.ts", "lib.mts", "lib.cts", "lib.d.ts"]),
        (TypeScriptReact, &["view.tsx"]),
        (JavaScript, &["lib.js", "lib.mjs", "lib.cjs"]),
        (JavaScriptReact, &["view.jsx"]),
        (Python, &["tool.py"]),
        (Go, &["main.go"]),
        (Json, &["events.json", "events.jsonl", ".config.json"]),
        (Toml, &["settings.toml"]),
        (Yaml, &["settings.yaml", "settings.yml"]),
        (Markdown, &["notes.md", "notes.mdx", "notes.markdown"]),
        (Css, &["app.css"]),
        (Sass, &["app.sass", "app.scss"]),
        (Html, &["index.html", "index.htm"]),
        (Bash, &["run.sh", "run.bash"]),
        (PowerShell, &["run.ps1"]),
        (Batch, &["run.bat", "run.cmd"]),
        (C, &["main.c"]),
        (CHeader, &["main.h"]),
        (Cpp, &["main.cpp"]),
        (CppHeader, &["main.hpp"]),
        (CSharp, &["main.cs"]),
        (Java, &["Main.java"]),
        (Kotlin, &["main.kt"]),
        (Swift, &["main.swift"]),
        (Ruby, &["main.rb"]),
        (Php, &["main.php"]),
        (Vue, &["view.vue"]),
        (Svelte, &["view.svelte"]),
        (Database, &["schema.sql"]),
        (Csv, &["rows.csv"]),
        (Log, &["output.log"]),
        (Text, &["notes.txt", "notes.rst"]),
        (Svg, &["mark.SVG"]),
        (
            Image,
            &[
                "a.png", "a.jpg", "a.jpeg", "a.gif", "a.webp", "a.ico", "a.bmp", "a.avif",
            ],
        ),
        (Lock, &["deps.lock"]),
        (Cargo, &["crate/Cargo.toml"]),
        (CargoLock, &["crate/Cargo.lock"]),
        (
            File,
            &[
                "README",
                ".gitignore",
                ".rs",
                "archive.unknown",
                "name.",
                "folder.rs/README",
            ],
        ),
        (Folder, &["src/", r"C:\src.rs\"]),
    ];
    assert_eq!(
        cases.iter().map(|(icon, _)| *icon).collect::<Vec<_>>(),
        Kind::ALL
    );
    for (expected, names) in cases {
        for name in names {
            assert_eq!(kind(name), expected, "{name}");
        }
    }
}

#[test]
fn all_eighty_embedded_svgs_decode_through_rune_at_fourteen_points() {
    assert_eq!(Kind::ALL.len(), 40);
    for &kind in Kind::ALL {
        for dark in [false, true] {
            let image = kind.image(dark);
            assert_eq!(image.wait(), Ok([28, 28]), "{kind:?}, dark={dark}");
        }
    }
}

fn scene(dark: bool, seen: bool) -> Runtime<State> {
    let mut state = State::default();
    crate::scenes::thread_files_turn(&mut state, seen);
    let mut rt = Runtime::with_text(
        state,
        |s, cx| {
            crate::messages::message_column(
                &s.ledger.as_ref().unwrap().items,
                "Codec",
                &Palette::new(cx.env().system_dark),
                s,
            )
        },
        (740.0, 1500.0),
        Env::new(dark, 1.0),
        rune::text::TextSystem::new(crate::look::FONTS, ("Figtree", "Geist Mono")),
    );
    rt.frame(0.0);
    rt.frame(0.02);
    rt
}

fn file_name(rt: &Runtime<State>, name: &str) -> ElementInfo {
    rt.elements()
        .into_iter()
        .find(|e| !e.exiting && e.text.as_deref() == Some(name))
        .unwrap_or_else(|| panic!("missing file row {name}"))
}

fn row_icon(rt: &Runtime<State>, name: &str, column: f32) -> rune::render::Instance {
    let file = file_name(rt, name);
    let [x, y, _, h] = file.rect;
    let icon_x = x - 12.0 - (column + 14.0) / 2.0;
    let near = |a: f32, b: f32| (a - b).abs() < 1.0;
    let icon = rt
        .instances
        .iter()
        .find(|i| {
            i.params[1] == KIND_IMAGE
                && near(i.rect[0], icon_x)
                && near(i.rect[1] + 7.0, y + h / 2.0)
        })
        .unwrap_or_else(|| panic!("{name} has no raster icon before its file name"));
    assert_eq!(icon.rect[2..], [14.0, 14.0]);
    assert!(
        !rt.elements().iter().any(|e| e.text.is_some()
            && (icon_x - 1.0..x).contains(&e.rect[0])
            && near(e.rect[1] + e.rect[3] / 2.0, y + h / 2.0)),
        "{name} has text in its icon column"
    );
    *icon
}

#[test]
fn activity_drawers_counted_file_row_paints_an_icon_in_the_sixteen_point_column() {
    row_icon(&scene(true, false), "receipt.ts", 16.0);
}

#[test]
fn activity_drawers_seen_file_row_paints_an_icon_in_the_fourteen_point_column() {
    row_icon(&scene(true, true), "totals.bin", 14.0);
}

fn pixels(data: &[u8], stride: u32, [x, y, w, h]: [u32; 4]) -> Vec<u8> {
    (y..y + h)
        .flat_map(|y| {
            let start = ((y * stride + x) * 4) as usize;
            data[start..start + w as usize * 4].iter().copied()
        })
        .collect()
}

#[test]
fn dark_rows_paint_mocha_and_light_rows_paint_latte() {
    let assets = [
        (
            true,
            &include_bytes!("../../assets/file-icons/mocha/typescript.svg")[..],
        ),
        (
            false,
            &include_bytes!("../../assets/file-icons/latte/typescript.svg")[..],
        ),
    ];
    let cache = ImageCache::new(Arc::new(|| {}));
    let mut reference_scene = scene(true, false);
    let mut drawn = Vec::new();
    for (dark, asset) in assets {
        let rt = scene(dark, false);
        let icon = row_icon(&rt, "receipt.ts", 16.0);
        let page = &rt.images.pages[icon.params[0] as usize];
        let frame = pixels(&page.data, page.width, icon.uv.map(|v| v as u32));
        let reference = cache.svg(asset, 14.0, 2.0);
        reference.wait().unwrap();
        while reference.pixels().size().0 == 0 {
            std::thread::yield_now();
        }
        let spot = reference_scene
            .images
            .place(reference.pixels(), [14.0; 2])
            .unwrap();
        let page = &reference_scene.images.pages[spot.page];
        assert_eq!(
            frame,
            pixels(&page.data, page.width, spot.rect),
            "wrong palette for dark={dark}"
        );
        drawn.push(frame);
    }
    assert_ne!(drawn[0], drawn[1]);
}

// An icon decodes off the window's thread: the window's setup arms its wake, or a finished Files card drawn before
// its icons land shows empty badges until something else redraws (orchestrator's lane check, 11 Dec).
#[test]
fn the_window_is_woken_when_an_icon_lands() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let mut s = crate::State { demo: true, ..Default::default() };
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    crate::setup(&mut s, Arc::new(move || {
        count.fetch_add(1, Ordering::SeqCst);
    }));
    let before = woken.load(Ordering::SeqCst);
    // A drawing no other test decodes, so this decode is fresh and lands after setup.
    let image = decode(br##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 16 16"><rect x="3" y="3" width="10" height="9" fill="#a6e3a1"/></svg>"##);
    assert!(image.wait().is_ok());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while woken.load(Ordering::SeqCst) == before && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert!(woken.load(Ordering::SeqCst) > before, "the window was never woken when the icon landed");
}
