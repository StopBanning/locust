//! The file-type drawings used by the finished Files card.
use rune::{El, Image, ImageCache, row};
use std::sync::{Arc, LazyLock, Mutex, OnceLock, Weak};

const SIZE: f32 = 14.0;
/// The windows set up in this process (one in the app). An icon decodes off the window's thread, so a Files card
/// drawn before its icons are ready is drawn again once they land, not only when something else redraws.
type WeakWaker = Weak<dyn Fn() + Send + Sync>;
static WAKERS: Mutex<Vec<WeakWaker>> = Mutex::new(Vec::new());
fn live_wakers(saved: &mut Vec<WeakWaker>) -> Vec<rune::Waker> {
    saved.retain(|wake| wake.strong_count() > 0);
    saved.iter().filter_map(Weak::upgrade).collect()
}
static CACHE: LazyLock<ImageCache> = LazyLock::new(|| {
    ImageCache::new(Arc::new(|| {
        let wakes = live_wakers(&mut WAKERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner));
        for wake in wakes { wake(); }
    }))
});

/// Called from the window's setup with its waker.
pub(crate) fn wake_on_ready(waker: rune::Waker) {
    register_waker(&mut WAKERS.lock().unwrap_or_else(std::sync::PoisonError::into_inner), &waker);
}

fn register_waker(saved: &mut Vec<WeakWaker>, waker: &rune::Waker) {
    saved.retain(|wake| wake.strong_count() > 0);
    let weak = Arc::downgrade(waker);
    if !saved.iter().any(|known| known.ptr_eq(&weak)) { saved.push(weak); }
}
const LICENSE: &[u8] = include_bytes!("../../assets/file-icons/LICENSE");

macro_rules! icons {
    ($($kind:ident => $asset:literal,)+) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        enum Kind { $($kind,)+ }

        impl Kind {
            #[cfg(test)]
            const ALL: &[Self] = &[$(Self::$kind,)+];

            fn image(self, dark: bool) -> &'static Image {
                match self {
                    $(Self::$kind => {
                        static MOCHA: OnceLock<Image> = OnceLock::new();
                        static LATTE: OnceLock<Image> = OnceLock::new();
                        if dark {
                            MOCHA.get_or_init(|| decode(include_bytes!(
                                concat!("../../assets/file-icons/mocha/", $asset, ".svg")
                            )))
                        } else {
                            LATTE.get_or_init(|| decode(include_bytes!(
                                concat!("../../assets/file-icons/latte/", $asset, ".svg")
                            )))
                        }
                    },)+
                }
            }
        }
    };
}

icons! {
    Rust => "rust",
    TypeScript => "typescript",
    TypeScriptReact => "typescript-react",
    JavaScript => "javascript",
    JavaScriptReact => "javascript-react",
    Python => "python",
    Go => "go",
    Json => "json",
    Toml => "toml",
    Yaml => "yaml",
    Markdown => "markdown",
    Css => "css",
    Sass => "sass",
    Html => "html",
    Bash => "bash",
    PowerShell => "powershell",
    Batch => "batch",
    C => "c",
    CHeader => "c-header",
    Cpp => "cpp",
    CppHeader => "cpp-header",
    CSharp => "csharp",
    Java => "java",
    Kotlin => "kotlin",
    Swift => "swift",
    Ruby => "ruby",
    Php => "php",
    Vue => "vue",
    Svelte => "svelte",
    Database => "database",
    Csv => "csv",
    Log => "log",
    Text => "text",
    Svg => "svg",
    Image => "image",
    Lock => "lock",
    Cargo => "cargo",
    CargoLock => "cargo-lock",
    File => "_file",
    Folder => "_folder",
}

fn decode(svg: &[u8]) -> Image {
    // Keep the upstream notice with the drawings in standalone binaries too.
    let licensed = [b"<!--\n", LICENSE, b"-->\n", svg].concat();
    // A fixed set of small drawings, rasterized once for 2× displays and reused in every row.
    CACHE.svg(licensed, SIZE, 2.0)
}

fn kind(path: &str) -> Kind {
    use Kind::*;
    if path.ends_with(['/', '\\']) {
        return Folder;
    }
    let name = crate::file_menu::file_base_name(path).to_ascii_lowercase();
    let extension = name
        .rsplit_once('.')
        .filter(|(stem, _)| !stem.is_empty())
        .map(|(_, ext)| ext);
    match extension {
        Some("rs") => Rust,
        Some("ts" | "mts" | "cts") => TypeScript,
        Some("tsx") => TypeScriptReact,
        Some("js" | "mjs" | "cjs") => JavaScript,
        Some("jsx") => JavaScriptReact,
        Some("py") => Python,
        Some("go") => Go,
        Some("json" | "jsonl") => Json,
        Some("toml") if name == "cargo.toml" => Cargo,
        Some("toml") => Toml,
        Some("yml" | "yaml") => Yaml,
        Some("md" | "mdx" | "markdown") => Markdown,
        Some("css") => Css,
        Some("sass" | "scss") => Sass,
        Some("html" | "htm") => Html,
        Some("sh" | "bash") => Bash,
        Some("ps1") => PowerShell,
        Some("bat" | "cmd") => Batch,
        Some("c") => C,
        Some("h") => CHeader,
        Some("cpp") => Cpp,
        Some("hpp") => CppHeader,
        Some("cs") => CSharp,
        Some("java") => Java,
        Some("kt") => Kotlin,
        Some("swift") => Swift,
        Some("rb") => Ruby,
        Some("php") => Php,
        Some("vue") => Vue,
        Some("svelte") => Svelte,
        Some("sql") => Database,
        Some("csv") => Csv,
        Some("log") => Log,
        Some("txt" | "rst") => Text,
        Some("svg") => Svg,
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" | "avif") => Image,
        Some("lock") if name == "cargo.lock" => CargoLock,
        Some("lock") => Lock,
        _ => File,
    }
}

/// A file's drawing by its name, for a line of words: `None` for one no icon was drawn for.
pub(super) fn before_name(path: &str, dark: bool) -> Option<rune::Pixels> {
    let kind = kind(path);
    (!matches!(kind, Kind::File)).then(|| ready(kind, dark).pixels().clone())
}

fn ready(kind: Kind, dark: bool) -> &'static Image {
    let image = kind.image(dark);
    if (cfg!(test) || crate::HEADLESS.load(std::sync::atomic::Ordering::Relaxed))
        && image.wait().is_ok()
    {
        // Rune publishes the decoded dimensions just before it installs the pixels.
        while image.pixels().size().0 == 0 {
            std::thread::yield_now();
        }
    }
    image
}

pub(super) fn badge(path: &str, dark: bool) -> El {
    let kind = kind(path);
    // shell.css gives the old letters a 16 px column and the page/image glyphs 14 px.
    let width = match kind {
        Kind::Markdown
        | Kind::Csv
        | Kind::Log
        | Kind::Text
        | Kind::Svg
        | Kind::Image
        | Kind::Lock
        | Kind::CargoLock
        | Kind::File
        | Kind::Folder => SIZE,
        _ => 16.0,
    };
    let image = ready(kind, dark);
    let icon = row()
        .size(SIZE, SIZE)
        .pixels_fit(image.pixels(), rune::SurfaceFit::Fit);
    row()
        .size(width, SIZE)
        .center()
        .radius(crate::look::shape::ACTIVITY_DRAWERS_FILE_BADGE_BADGE)
        .child(icon)
}

#[cfg(test)]
#[path = "file_icons_tests.rs"]
mod file_icons_tests;

#[cfg(test)]
#[test]
fn job225_file_icon_setup_keeps_only_distinct_live_windows() {
    let mut saved = Vec::new();
    let wake: rune::Waker = Arc::new(|| {});
    let old = Arc::downgrade(&wake);
    register_waker(&mut saved, &wake);
    register_waker(&mut saved, &wake);
    assert_eq!(saved.iter().filter(|w| w.ptr_eq(&old)).count(), 1);
    drop(wake);
    assert_eq!(old.strong_count(), 0, "the icons do not own the window");
    let next: rune::Waker = Arc::new(|| {});
    let live = Arc::downgrade(&next);
    register_waker(&mut saved, &next);
    assert!(!saved.iter().any(|w| w.ptr_eq(&old)));
    assert!(saved.iter().any(|w| w.ptr_eq(&live)));
}

#[cfg(test)]
#[test]
fn job225_an_icon_answer_prunes_a_closed_window_without_new_setup() {
    let mut saved = Vec::new();
    let wake: rune::Waker = Arc::new(|| {});
    let old = Arc::downgrade(&wake);
    register_waker(&mut saved, &wake);
    drop(wake);
    let _ = live_wakers(&mut saved);
    assert!(!saved.iter().any(|w| w.ptr_eq(&old)));
}

#[cfg(test)]
#[test]
fn job225_window_setup_uses_the_distinct_registration() {
    let wake: rune::Waker = Arc::new(|| {});
    let reference = Arc::downgrade(&wake);
    wake_on_ready(wake.clone());
    wake_on_ready(wake.clone());
    assert_eq!(WAKERS.lock().unwrap().iter().filter(|w| w.ptr_eq(&reference)).count(), 1);
}
