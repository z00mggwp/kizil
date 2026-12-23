// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Pencere: sekmeler, adres çubuğu, kaydırma, metin seçme, menüler. Hepsi kendi çizicimizle çizilir.
use crate::{
    css::Rgba,
    dom::Id,
    net::{self, Kind, Net, Req},
    own,
    page::{self, Cmd, Ev, Key, Scene},
    paint::{self, Canvas, It, R},
    store::{self, Store},
    text::{Fonts, Shaper},
    web::{self, Setup, Shared, View, WebEv},
    VERSION,
};
use serde_json::json;
use std::{
    collections::HashMap,
    path::PathBuf,
    rc::Rc,
    sync::{atomic::Ordering::Relaxed, Arc},
    time::{Duration, Instant},
};
use url::Url;
use winit::{
    application::ApplicationHandler,
    event::{ElementState, Ime, MouseButton, MouseScrollDelta, WindowEvent},
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy},
    keyboard::{Key as WKey, ModifiersState, NamedKey},
    window::{CursorIcon, Fullscreen, Icon, Theme, Window, WindowId},
};

const TABS: f32 = 40.0;
const BAR: f32 = 46.0;
const TOP: f32 = TABS + BAR;
const BG: Rgba = Rgba(13, 13, 18, 255);
const PANEL: Rgba = Rgba(23, 23, 31, 255);
const FIELD: Rgba = Rgba(32, 32, 43, 255);
const LINE: Rgba = Rgba(44, 44, 57, 255);
const INK: Rgba = Rgba(236, 236, 242, 255);
const DIM: Rgba = Rgba(143, 143, 160, 255);
const RED: Rgba = Rgba(255, 51, 85, 255);
const PILL: f32 = 112.0;
const HOME: &str = "kizil:baslat";

pub enum Msg {
    Page(u64, Ev),
    /// Sistem motorunda açık sekmeden
    Web(u64, WebEv),
    Down(usize, u64, u64),
    Saved(usize, Result<u64, String>),
    /// Engelleyici listesi hazır
    Ready,
    /// Program yeniden açılmak istendi (boş ya da adres)
    Again(String),
}

#[derive(Clone, Default)]
struct Edit {
    t: Vec<char>,
    at: usize,
    from: usize,
}
impl Edit {
    fn new(s: &str) -> Self {
        let t: Vec<char> = s.chars().collect();
        Self { at: t.len(), from: 0, t }
    }
    fn text(&self) -> String {
        self.t.iter().collect()
    }
    fn span(&self) -> (usize, usize) {
        (self.at.min(self.from), self.at.max(self.from))
    }
    fn put(&mut self, s: &str) {
        let (a, b) = self.span();
        let c: Vec<char> = s.chars().filter(|c| !c.is_control()).take(8000).collect();
        let n = c.len();
        self.t.splice(a..b, c);
        (self.at, self.from) = (a + n, a + n);
    }
    fn go(&mut self, at: usize, keep: bool) {
        self.at = at.min(self.t.len());
        if !keep { self.from = self.at }
    }
    /// true: metin değişti
    fn key(&mut self, k: Key, m: ModifiersState) -> bool {
        let word = |t: &[char], mut p: usize, back: bool| {
            let sep = |c: char| !c.is_alphanumeric();
            if back {
                while p > 0 && sep(t[p - 1]) { p -= 1 }
                while p > 0 && !sep(t[p - 1]) { p -= 1 }
            } else {
                while p < t.len() && sep(t[p]) { p += 1 }
                while p < t.len() && !sep(t[p]) { p += 1 }
            }
            p
        };
        let (a, b) = self.span();
        let sh = m.shift_key();
        match k {
            Key::Back | Key::Del => {
                if a == b {
                    self.from = match (k == Key::Back, m.control_key()) { (true, false) => a.saturating_sub(1), (true, true) => word(&self.t, a, true), (false, false) => (a + 1).min(self.t.len()), _ => word(&self.t, a, false) };
                }
                self.put("");
                return true;
            }
            Key::Left => self.go(if a != b && !sh { a } else if m.control_key() { word(&self.t, self.at, true) } else { self.at.saturating_sub(1) }, sh),
            Key::Right => self.go(if a != b && !sh { b } else if m.control_key() { word(&self.t, self.at, false) } else { self.at + 1 }, sh),
            Key::Home => self.go(0, sh),
            Key::End => self.go(usize::MAX, sh),
            _ => {}
        }
        false
    }
}

enum Nav { New, To(usize), Same }
/// Geçmiş kaydı. `doc`: aynı belge içindeki gezinmeler (history.pushState) ortak numara taşır
struct Past { url: String, y: f32, web: bool, doc: u64 }

struct Tab {
    id: u64,
    tx: Option<page::Worker>,
    scene: Option<Arc<Scene>>,
    url: String,
    own: bool,
    title: String,
    icon: Vec<[u8; 4]>,
    load: f32,
    /// Ekranda görünen ilerleme (yumuşatılmış)
    shown: f32,
    y: f32,
    to: f32,
    x: f32,
    seen: f32,
    hist: Vec<Past>,
    pos: usize,
    nav: Nav,
    back_to: Option<f32>,
    zoom: f32,
    w: f32,
    sel: Option<[(usize, usize); 2]>,
    /// Öteki motorla açma önerisi (nedeni)
    offer: Option<String>,
    asked: Option<Req>,
    // ---- sistem motoru ----
    /// Bu sekme sistem motorunda mı
    eng: bool,
    web: Option<View>,
    /// Görünümün ilk sayfasının geçmişteki yeri ve o sayfanın motordaki sırası
    base: usize,
    off: Option<i32>,
    used: Instant,
    /// Sayfa form gönderimiyle açıldı; başka motorda yeniden açmak formu tekrarlayamaz
    posted: bool,
}
impl Tab {
    fn new(id: u64, url: &str, title: &str) -> Self {
        Tab { id, tx: None, scene: None, url: url.into(), own: url.starts_with("kizil:"), title: title.into(), icon: vec![], load: 1.0, shown: 1.0, y: 0.0, to: 0.0, x: 0.0, seen: 0.0, hist: vec![], pos: 0, nav: Nav::New, back_to: None, zoom: 1.0, w: 0.0, sel: None, offer: None, asked: None, eng: false, web: None, base: 0, off: None, used: Instant::now(), posted: false }
    }
}

#[derive(Clone, PartialEq, Debug)]
enum Act {
    Tab(usize), Shut(usize), New, Back, Fwd, Reload, Home, Addr, Star, Full, Engine, Menu, Pick(usize), Suggest(usize), Yes, No, Hint(bool), FindUp, FindDown, FindShut,
}
#[derive(Clone)]
enum Do { Choose(Id, String), Open(String, bool), Copy(String), CopySel, Act(Act), Own(&'static str), Zoom(f32), Find, Reopen, None }
struct Menu { at: (f32, f32), w: f32, items: Vec<(String, Do)>, top: usize }
/// Sistem motorunun üstünde duran küçük pencere: menü, öneriler ve arama kutusu burada görünür.
/// Kendi çizimi yoktur; ana tuvalin `at` bölümünü gösterir, fare de ana pencereye taşınır.
struct Pop { win: Rc<Window>, surf: softbuffer::Surface<Rc<Window>, Rc<Window>>, at: R, on: bool, key: bool, over: bool }
/// Kapatılan sekmenin küçülen görüntüsü
struct Ghost { at: usize, w: f32, full: f32, on: bool, title: String, icon: Vec<[u8; 4]> }
struct Ask { name: String, size: u64, req: Req }
struct Down { name: String, path: PathBuf, got: u64, size: u64, end: Option<Result<u64, String>> }

struct App {
    ctx: Arc<page::Ctx>,
    _rt: tokio::runtime::Runtime,
    proxy: EventLoopProxy<Msg>,
    win: Option<Rc<Window>>,
    surf: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    cv: Canvas,
    sh: Shaper,
    s: Store,
    tabs: Vec<Tab>,
    cur: usize,
    next: u64,
    k: f32,
    mouse: (f32, f32),
    /// Farenin pencereden çıktığı yer
    left: (f32, f32),
    mods: ModifiersState,
    hot: Vec<(R, Act)>,
    addr: Option<Edit>,
    sugg: Vec<(String, String)>,
    pick: usize,
    find: Option<(Edit, usize)>,
    menu: Option<Menu>,
    asks: Vec<Ask>,
    downs: Vec<Down>,
    say: Option<(String, Instant)>,
    press: Option<((f32, f32), bool)>,
    bar: Option<f32>,
    dbl: (Instant, (f32, f32)),
    closed: Vec<String>,
    icons: HashMap<(&'static str, u32, u32), Vec<[u8; 4]>>,
    logo: Vec<[u8; 4]>,
    last: Instant,
    live: bool,
    clip: Option<arboard::Clipboard>,
    first: Option<String>,
    dirty: Option<Instant>,
    web: Option<Shared>,
    docs: u64,
    popup: Instant,
    hover: Instant,
    /// Açık menü ya da öneri listesi için sayfanın aşağı kaydırıldığı pay
    push: f32,
    pop: Option<Pop>,
    ghosts: Vec<Ghost>,
    /// Pencere odağı kaybetti; açılır pencereye geçmediyse menüler kapanır
    lost: Option<Instant>,
}

fn svg_icon(n: &str) -> &'static str {
    match n {
        "geri" => "M15 5l-7 7 7 7",
        "ileri" => "M9 5l7 7-7 7",
        "yenile" => "M19 12a7 7 0 1 1-2.1-5M19 4v4.5h-4.5",
        "dur" | "kapat" => "M6.5 6.5l11 11M17.5 6.5l-11 11",
        "arti" => "M12 5.5v13M5.5 12h13",
        "ev" => "M4.5 11.5L12 5l7.5 6.5M6.5 10v9h11v-9",
        "yildiz" => "M12 4.5l2.3 4.8 5.2.7-3.8 3.6.9 5.2-4.6-2.5-4.6 2.5.9-5.2L4.5 10l5.2-.7z",
        "kilit" => "M7 11h10v8H7zM9 11V8.5a3 3 0 0 1 6 0V11",
        "uyari" => "M12 4.5l8.5 15h-17zM12 10v4.5M12 16.8v.4",
        "menu" => "M5 7h14M5 12h14M5 17h14",
        "tam" => "M10 6H5.5v12.5H18V14M13.5 5H19v5.5M19 5l-8 8",
        "yukari" => "M6 15l6-6 6 6",
        "asagi" => "M6 9l6 6 6-6",
        "kalkan" => "M12 4l7 2.5v5c0 4.2-2.8 7-7 8.5-4.2-1.500-7-4.300-7-8.500v-5z",
        _ => "",
    }
}

/// Yazılanı adrese çevirir; adres değilse arama yapar
pub fn go_to(t: &str, engine: &str) -> String {
    let t = t.trim();
    if t.starts_with("http://") || t.starts_with("https://") || t.starts_with("kizil:") {
        if let Ok(u) = Url::parse(t) {
            return u.to_string();
        }
    }
    let host = t.split(['/', '?', '#', ':']).next().unwrap_or("");
    let ip = host.parse::<std::net::IpAddr>().is_ok();
    let name = host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && host.rsplit('.').next().is_some_and(|x| x.len() > 1 && !x.chars().all(|c| c.is_ascii_digit()));
    if !t.contains(char::is_whitespace) && (ip || name || host == "localhost") && !t.contains('@') {
        let pre = if ip || host == "localhost" { "http" } else { "https" };
        if let Ok(u) = Url::parse(&format!("{pre}://{t}")) {
            return u.to_string();
        }
    }
    let q: String = url::form_urlencoded::byte_serialize(t.as_bytes()).collect();
    match engine {
        "google" => format!("https://www.google.com/search?q={q}"),
        "mojeek" => format!("https://www.mojeek.com/search?q={q}"),
        "wiki" => format!("https://tr.wikipedia.org/w/index.php?search={q}"),
        _ => format!("https://html.duckduckgo.com/html/?q={q}"),
    }
}

fn mb(n: u64) -> String {
    if n >= 1 << 20 { format!("{:.1} MB", n as f64 / 1048576.0) } else { format!("{} KB", n.div_ceil(1024)) }
}
fn risky(n: &str) -> bool {
    let x = n.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    ["exe", "msi", "bat", "cmd", "com", "scr", "ps1", "vbs", "js", "jse", "wsf", "hta", "lnk", "reg", "jar", "dll", "iso", "img", "appx", "msix", "apk", "dmg", "pkg", "sh"].contains(&x.as_str())
}

/// Adresi Chromium'lu Kızıl'da (yanında duruyorsa) ya da varsayılan tarayıcıda açar. Kabuk kullanılmaz.
fn full(u: &str) -> bool {
    let Some(u) = Url::parse(u).ok().filter(|u| matches!(u.scheme(), "http" | "https")) else { return false };
    let u = u.as_str();
    use std::process::Command;
    if cfg!(windows) {
        let near = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten().map(|e| e.path()).find(|p| {
            let n = p.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            n.starts_with("kizil") && n.ends_with(".exe") && (n.contains("0.2.") || n == "kizil.exe")
        });
        if let Some(p) = near.filter(|p| std::env::current_exe().ok().as_ref() != Some(p)) {
            if Command::new(p).arg(u).spawn().is_ok() {
                return true;
            }
        }
        return Command::new("rundll32").args(["url.dll,FileProtocolHandler", u]).spawn().is_ok();
    }
    Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" }).arg(u).spawn().is_ok()
}
fn reveal(p: &std::path::Path) {
    use std::process::Command;
    let _ = if cfg!(windows) { Command::new("explorer").arg("/select,").arg(p).spawn() } else if cfg!(target_os = "macos") { Command::new("open").arg("-R").arg(p).spawn() } else { Command::new("xdg-open").arg(p.parent().unwrap_or(p)).spawn() };
}

pub fn run(first: Option<String>) {
    let mut ev = EventLoop::<Msg>::with_user_event();
    #[cfg(target_os = "linux")]
    {
        use winit::platform::x11::EventLoopBuilderExtX11;
        ev.with_x11();
        // Görünümlerin zararsız X11 hataları programı kapatmasın
        winit::platform::x11::register_xlib_error_hook(Box::new(|_, _| true));
    }
    let ev = match ev.build() { Ok(e) => e, Err(e) => return store::log(&format!("olay döngüsü: {e}")) };
    let s = Store::open();
    let Ok(rt) = tokio::runtime::Builder::new_multi_thread().worker_threads(2).max_blocking_threads(4).enable_all().build() else { return };
    let net = Net::new(&s.str("dns", "cloudflare"));
    net.adblock.store(s.on("adblock", true), Relaxed);
    net.https_only.store(s.on("https", false), Relaxed);
    let fonts = Fonts::load();
    let ctx = Arc::new(page::Ctx { net: net.clone(), fonts: fonts.clone(), rt: rt.handle().clone(), js: std::sync::atomic::AtomicBool::new(s.on("js", true)), shelf: Default::default() });
    let proxy = ev.create_proxy();
    let p2 = proxy.clone();
    std::thread::spawn(move || {
        *net.block.write().unwrap() = net::Block::load();
        let _ = p2.send_event(Msg::Ready);
    });
    let p3 = proxy.clone();
    store::listen(rt.handle(), move |u| drop(p3.send_event(Msg::Again(u))));
    let logo = paint::decode(own::LOGO.as_bytes(), 64, 64, &fonts.db).unwrap_or_default();
    let mut a = App {
        ctx, _rt: rt, proxy, win: None, surf: None, cv: Canvas::new(1, 1), sh: Shaper::new(fonts), s, tabs: vec![], cur: 0, next: 1, k: 1.0, mouse: (0.0, 0.0), left: (-1.0, -1.0), mods: ModifiersState::empty(), hot: vec![], addr: None, sugg: vec![], pick: usize::MAX, find: None, menu: None, asks: vec![],
        downs: vec![], say: None, press: None, bar: None, dbl: (Instant::now() - Duration::from_secs(9), (0.0, 0.0)), closed: vec![], icons: HashMap::new(), logo, last: Instant::now(), live: false, clip: arboard::Clipboard::new().ok(), first, dirty: None, web: None, docs: 0, popup: Instant::now() - Duration::from_secs(9), hover: Instant::now(), push: 0.0, pop: None, ghosts: vec![], lost: None,
    };
    let _ = ev.run_app(&mut a);
    a.keep();
    store::closed();
    // Görünümler pencereden önce kapanmalı
    a.tabs.clear();
    (a.web, a.pop) = (None, None);
}

impl App {
    fn size(&self) -> (f32, f32) {
        self.win.as_ref().map_or((1000.0, 700.0), |w| { let s = w.inner_size(); (s.width as f32 / self.k, s.height as f32 / self.k) })
    }
    fn paint(&self) {
        if let Some(w) = &self.win { w.request_redraw() }
    }
    fn tab(&mut self) -> &mut Tab {
        let i = self.cur.min(self.tabs.len() - 1);
        &mut self.tabs[i]
    }
    fn send(&self, i: usize, c: Cmd) {
        if let Some(t) = self.tabs.get(i).and_then(|t| t.tx.as_ref()) { let _ = t.send(c); }
    }
    fn measure(&self, i: usize) {
        let (w, h) = self.size();
        let z = self.tabs[i].zoom;
        self.send(i, Cmd::Size(w.max(200.0) / z, (h - TOP).max(100.0) / z, self.k * z));
    }
    fn tell(&mut self, t: impl Into<String>) {
        self.say = Some((t.into(), Instant::now()));
        self.paint();
    }
    fn later(&mut self) {
        self.dirty.get_or_insert(Instant::now() + Duration::from_secs(20));
    }
    fn keep(&mut self) {
        let l: Vec<_> = self.tabs.iter().filter(|t| t.url != HOME).map(|t| json!([t.url, t.title])).collect();
        self.s.v["tabs"] = json!(l);
        self.s.save();
        self.dirty = None;
    }

    // ---- sekmeler ----

    fn open(&mut self, url: &str, show: bool, req: Option<Req>) {
        let id = self.next;
        self.next += 1;
        let at = if self.tabs.is_empty() { 0 } else if show && url == HOME { self.tabs.len() } else { self.cur + 1 };
        let mut t = Tab::new(id, url, "Yeni sekme");
        (t.asked, t.shown, t.own) = (req, 0.0, true);
        self.tabs.insert(at, t);
        for g in &mut self.ghosts { if g.at > at || g.at == at && at < self.tabs.len() - 1 { g.at += 1 } }
        if show { self.show(at) } else { self.wake(at); self.send(at, Cmd::Show(false)) }
    }
    /// Uyuyan sekmeyi başlatır ve sayfasını yükler
    fn wake(&mut self, i: usize) {
        let t = &mut self.tabs[i];
        if t.tx.is_some() || t.web.is_some() {
            return;
        }
        let r = t.asked.take();
        let u = t.url.clone();
        if !t.hist.is_empty() { t.nav = Nav::Same }
        // Geçmişi olan sekme kaldığı motorda uyanır
        let eng = t.eng;
        let url = Url::parse(&u).ok();
        if let Some(url) = url.as_ref().filter(|x| r.as_ref().is_none_or(|r| r.body.is_none()) && (eng || self.pick(x))) {
            let url = url.clone();
            return self.to_web(i, &url);
        }
        self.worker(i);
        match r {
            Some(r) => { self.tabs[i].load = 0.05; self.tabs[i].posted = r.body.is_some(); self.send(i, Cmd::Go(r)) }
            None => self.load(i, &u),
        }
    }
    /// Sekmeyi kendi motorumuza hazırlar
    fn worker(&mut self, i: usize) {
        let (p, id) = (self.proxy.clone(), self.tabs[i].id);
        let t = &mut self.tabs[i];
        (t.web, t.eng) = (None, false);
        if t.tx.is_some() { return }
        self.tabs[i].tx = Some(page::start(self.ctx.clone(), self.s.on("dark", true), move |e| drop(p.send_event(Msg::Page(id, e)))));
        self.measure(i);
        if i != self.cur { self.send(i, Cmd::Show(false)) }
    }
    fn show(&mut self, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        if self.cur != i && self.cur < self.tabs.len() {
            let c = self.cur;
            // Gizlenen sayfada kalan klavye geri alınır, yoksa yeni sekmeye yazı yazılamaz
            self.keys();
            self.tabs[c].scene = None;
            self.tabs[c].used = Instant::now();
            self.send(c, Cmd::Show(false));
        }
        self.cur = i;
        (self.addr, self.menu, self.find) = (None, None, None);
        self.sugg.clear();
        if self.tabs[i].tx.is_none() && self.tabs[i].web.is_none() { self.wake(i) } else if !self.tabs[i].eng { self.measure(i); self.send(i, Cmd::Show(true)) }
        if self.tabs[i].url == HOME && self.tabs[i].hist.is_empty() {
            self.addr = Some(Edit::new(""));
        }
        self.name();
        self.place();
        match &self.tabs[i].web { Some(v) if self.addr.is_none() => v.focus(), _ => {} }
        self.trim();
        self.paint();
    }

    // ---- motor seçimi ----

    /// Bu adres sistem motorunda mı açılsın?
    fn pick(&self, u: &Url) -> bool {
        if !u.scheme().starts_with("http") { return false }
        let site = self.s.engine(&net::site(u.host_str().unwrap_or("")));
        match self.s.str("engine", "auto").as_str() {
            "own" => site == Some("web"),
            "web" => site != Some("own"),
            _ => site.map_or_else(|| web::heavy(u), |s| s == "web"),
        }
    }
    /// Aynı sekmede sistem motoruyla açar
    fn to_web(&mut self, i: usize, u: &Url) {
        let Some(win) = self.win.clone() else { return };
        if !web::available() {
            self.tell(if full(u.as_str()) { "Bu bilgisayarda WebView2 yok; site varsayılan tarayıcıda açıldı." } else { "Bu site için WebView2 gerekiyor." });
            if self.tabs[i].tx.is_none() { self.worker(i); self.load_own(i, "kizil:baslat") }
            return;
        }
        let t = &mut self.tabs[i];
        (t.load, t.shown, t.offer, t.posted) = (0.15, 0.0, None, false);
        let nav = std::mem::replace(&mut t.nav, Nav::New);
        let at = match nav { Nav::To(p) => p, Nav::Same => t.pos, Nav::New => if t.hist.is_empty() { 0 } else { t.pos + 1 } };
        // Açık görünüm yalnızca kendi geçmişinin devamında kullanılır
        if let Some(v) = t.web.as_ref().filter(|_| matches!(nav, Nav::New | Nav::Same)) {
            v.load(u.as_str());
            return self.paint();
        }
        t.web = None;
        if matches!(nav, Nav::New) { t.hist.truncate(at) }
        (t.base, t.off, t.tx, t.scene, t.eng, t.own, t.sel) = (at, None, None, None, true, false, None);
        t.url = u.to_string();
        if self.web.is_none() {
            // Bağlantılar şifreli DNS aktarıcısından geçer
            let port = if self.s.str("dns", "cloudflare") == "system" && !cfg!(target_os = "linux") || cfg!(target_os = "macos") { 0 } else { self.ctx.net.relay(&self.ctx.rt, self.s.v["port"].as_u64().unwrap_or(0) as u16).unwrap_or(0) };
            if port != 0 && self.s.v["port"] != json!(port) { self.s.v["port"] = json!(port); self.s.save() }
            let mut sh = Shared::new(port);
            sh.wipe = self.s.on("wipe", false);
            self.s.v["wipe"] = json!(false);
            self.web = Some(sh);
        }
        let (w, h) = self.size();
        let k = self.k;
        let id = self.tabs[i].id;
        let p = self.proxy.clone();
        let set = Setup { url: u.as_str(), at: R::new(0.0, TOP * k, w * k, (h - TOP) * k), adblock: self.s.on("adblock", true), https: self.s.on("https", false), dark: self.s.on("dark", true), downloads: store::downloads() };
        let Some(sh) = self.web.as_mut() else { return };
        match sh.open(&*win, set, move |e| drop(p.send_event(Msg::Web(id, e)))) {
            Ok(v) => {
                if self.tabs[i].zoom != 1.0 { v.zoom(self.tabs[i].zoom) }
                if i == self.cur && self.addr.is_none() { v.focus() }
                self.tabs[i].web = Some(v);
            }
            Err(e) => {
                store::log(&format!("sistem motoru: {e}"));
                self.worker(i);
                let h = own::error(u.as_str(), &format!("Bu site {} ile açılamadı. ({e})", web::NAME));
                self.send(i, Cmd::Own(u.clone(), h));
            }
        }
        self.place();
        self.trim();
        self.name();
        self.paint();
    }
    /// Görünümleri pencereye yerleştirir: yalnızca seçili sekmeninki görünür
    fn place(&self) {
        let (w, h) = self.size();
        for (i, t) in self.tabs.iter().enumerate() {
            if let Some(v) = &t.web {
                let r = if v.fullscreen { R::new(0.0, 0.0, w, h) } else { R::new(0.0, TOP + self.push, w, (h - TOP).max(1.0)) };
                v.place(R::new(r.x * self.k, r.y * self.k, r.w * self.k, r.h * self.k), i == self.cur);
            }
        }
    }
    /// Arka planda en çok üç ağır sekme açık kalır; ötekiler uyur, tıklanınca yeniden yüklenir
    fn trim(&mut self) {
        let mut l: Vec<(Instant, usize)> = self.tabs.iter().enumerate().filter(|(i, t)| *i != self.cur && t.web.as_ref().is_some_and(|v| !v.sound)).map(|(i, t)| (t.used, i)).collect();
        l.sort();
        for (_, i) in l.iter().take(l.len().saturating_sub(3)) { self.tabs[*i].web = None }
    }
    /// Sitenin motorunu değiştirir ve hatırlar
    fn swap(&mut self) {
        let c = self.cur;
        let Ok(u) = Url::parse(&self.tabs[c].url) else { return };
        if !u.scheme().starts_with("http") { return }
        let to = !self.tabs[c].eng;
        let site = net::site(u.host_str().unwrap_or(""));
        self.s.set_engine(&site, Some(if to { "web" } else { "own" }));
        self.later();
        self.tabs[c].nav = Nav::Same;
        if to { self.to_web(c, &u) } else { self.worker(c); self.load_own(c, u.as_str()) }
        self.tell(format!("{site} bundan sonra {} ile açılacak", if to { web::NAME } else { web::OWN }));
    }
    fn web_event(&mut self, id: u64, e: WebEv) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id && t.eng) else { return };
        let here = i == self.cur;
        match e {
            WebEv::Title(n) => {
                let n: String = n.chars().filter(|c| !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(200).collect();
                let t = &mut self.tabs[i];
                if n.is_empty() || t.web.is_none() { return }
                t.title = n.clone();
                let u = t.url.clone();
                self.s.visit(&u, &n);
                self.later();
                if here { self.name() }
            }
            WebEv::Load(done, u) => {
                let t = &mut self.tabs[i];
                if !done && t.load >= 1.0 { t.shown = 0.0 }
                t.load = if done { 1.0 } else { 0.7 };
                if u.starts_with("http") && t.url != u { self.at(i, &u, -1) }
            }
            WebEv::At(u, n) => self.at(i, &u, n),
            WebEv::Icon(u) => self.icon_of(i, &u),
            WebEv::Key(k, shift) if here => self.web_key(k, shift),
            WebEv::Key(..) => {}
            WebEv::New(u) => {
                // Reklam pencereleri ve art arda açılanlar engellenir
                let Ok(x) = Url::parse(&u) else { return };
                let top = Url::parse(&self.tabs[i].url).ok();
                let ad = self.s.on("adblock", true) && top.is_some_and(|t| self.ctx.net.block.read().is_ok_and(|b| b.hit(&x, &t)));
                if !x.scheme().starts_with("http") || ad || self.popup.elapsed() < Duration::from_millis(500) || self.tabs.len() > 150 { return }
                self.popup = Instant::now();
                self.open(&u, here, None);
            }
            WebEv::Up(u) => if let Some(v) = &self.tabs[i].web { v.load(&u.replacen("http://", "https://", 1)) },
            WebEv::Full(on) => {
                if let Some(v) = &mut self.tabs[i].web { v.fullscreen = on && here }
                if here { if let Some(w) = &self.win { w.set_fullscreen(on.then_some(Fullscreen::Borderless(None))) } }
                self.place();
            }
            WebEv::Focus => if here { if let Some(v) = &self.tabs[i].web { v.focus() } (self.addr, self.menu, self.lost) = (None, None, None) },
            WebEv::Sound(on) => if let Some(v) = &mut self.tabs[i].web { v.sound = on },
            WebEv::Down(p) => {
                let name = p.file_name().unwrap_or_default().to_string_lossy().to_string();
                self.tell(format!("{name} indiriliyor…"));
                self.downs.push(Down { name, path: p, got: 0, size: 0, end: None });
            }
            WebEv::Saved(p, ok) => {
                let n = std::fs::metadata(&p).map_or(0, |m| m.len());
                if let Some(d) = self.downs.iter_mut().rev().find(|d| d.path == p && d.end.is_none()) {
                    d.end = Some(if ok { Ok(n) } else { Err("indirme yarıda kaldı".into()) });
                    let m = if ok { format!("{} indirildi", d.name) } else { format!("{} indirilemedi", d.name) };
                    self.tell(m);
                }
            }
        }
        self.paint();
    }
    /// Sistem motorundaki sekmenin adresi değişti. `n`: motorun kendi geçmişindeki sıra
    fn at(&mut self, i: usize, u: &str, n: i32) {
        if !u.starts_with("http") { return }
        let t = &mut self.tabs[i];
        let p = if n >= 0 { t.base + (n - *t.off.get_or_insert(n)).max(0) as usize } else if t.hist.get(t.pos).is_some_and(|h| h.url == u) || t.off.is_none() && t.hist.len() <= t.base { t.pos.max(t.base) } else { return t.url = u.to_string() };
        let p = p.min(t.hist.len());
        if t.hist.get(p).is_none_or(|h| h.url != u) {
            t.hist.truncate(p);
            t.hist.push(Past { url: u.into(), y: 0.0, web: true, doc: 0 });
        }
        t.hist[p].web = true;
        t.pos = p;
        if t.url != u {
            let site = |u: &str| Url::parse(u).ok().and_then(|u| u.host_str().map(net::site));
            if site(&t.url) != site(u) { t.icon = vec![] }
            t.url = u.into();
        }
        self.later();
    }
    fn icon_of(&self, i: usize, u: &str) {
        let (n, db, p, id) = (self.ctx.net.clone(), self.ctx.fonts.db.clone(), self.proxy.clone(), self.tabs[i].id);
        let (data, url, from) = (page::data_url(u), Url::parse(u).ok().filter(|u| u.scheme().starts_with("http")), Url::parse(&self.tabs[i].url).ok());
        self.ctx.rt.spawn(async move {
            let b = match (data, url) { (Some(d), _) => d, (_, Some(u)) => match n.get(Req::new(u, Kind::Image, from)).await { Ok(r) if r.status == 200 => r.body, _ => return }, _ => return };
            if b.len() > 1 << 20 { return }
            if let Some(q) = tokio::task::spawn_blocking(move || paint::decode(&b, page::ICON, page::ICON, &db)).await.ok().flatten() { let _ = p.send_event(Msg::Page(id, Ev::Icon(q))); }
        });
    }
    /// Klavye sayfadan pencereye geçer
    fn keys(&self) {
        if let Some(v) = &self.tabs[self.cur].web {
            v.blur();
            if let Some(w) = &self.win { w.focus_window(); web::grab(&**w) }
        }
    }
    fn web_key(&mut self, k: char, shift: bool) {
        let n = self.tabs.len();
        match k {
            'T' if shift => self.run_do(Do::Reopen),
            'T' => self.open(HOME, true, None),
            'W' => self.shut(self.cur),
            'L' => { self.keys(); let u = self.tabs[self.cur].url.clone(); self.addr = Some(Edit::new(&u)); self.sugg.clear() }
            'H' => self.run_do(Do::Own("kizil:gecmis")),
            'J' => self.run_do(Do::Own("kizil:indirilenler")),
            'B' => self.run_do(Do::Own("kizil:yerimleri")),
            'D' => self.act(Act::Star),
            '/' => { self.run_do(Do::Find); self.paint() }
            'R' => self.reload(),
            '+' => self.zoom(self.tabs[self.cur].zoom * 1.1),
            '-' => self.zoom(self.tabs[self.cur].zoom / 1.1),
            '0' => self.zoom(1.0),
            '<' => self.hop(-1),
            '>' => self.hop(1),
            '\t' => self.show((self.cur + if shift { n - 1 } else { 1 }) % n),
            'F' => if let Some(w) = &self.win { w.set_fullscreen(if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) }) },
            c => { let d = (c as u8).wrapping_sub(b'1') as usize; self.show(if d >= 8 { n - 1 } else { d.min(n - 1) }) }
        }
    }

    fn shut(&mut self, i: usize) {
        let Some(t) = self.tabs.get(i) else { return };
        if t.url != HOME { self.closed.push(t.url.clone()) }
        // Kapanan sekme yerinde küçülerek kaybolur
        if t.w > 12.0 { self.ghosts.push(Ghost { at: i, w: t.w, full: t.w, on: i == self.cur, title: t.title.clone(), icon: if t.icon.is_empty() && t.own { self.logo.clone() } else { t.icon.clone() } }) }
        for g in &mut self.ghosts { if g.at > i { g.at -= 1 } }
        if i == self.cur { self.keys() }
        // Kanal kapanınca işçi de sonlanır
        self.tabs.remove(i);
        if self.tabs.is_empty() {
            self.cur = 0;
            self.open(HOME, true, None);
            return;
        }
        if i < self.cur { self.cur -= 1 } else if i == self.cur {
            let n = i.min(self.tabs.len() - 1);
            self.cur = usize::MAX;
            self.show(n);
        }
        self.paint();
    }
    fn name(&self) {
        if let (Some(w), Some(t)) = (&self.win, self.tabs.get(self.cur)) {
            w.set_title(&format!("{} - {VERSION}", t.title));
        }
    }

    fn load(&mut self, i: usize, u: &str) {
        let Ok(url) = Url::parse(u) else { return };
        if url.scheme() == "kizil" {
            self.worker(i);
            return self.own(i, &url);
        }
        let mut url = url;
        net::clean(&mut url);
        if self.pick(&url) { return self.to_web(i, &url) }
        self.worker(i);
        self.load_own(i, url.as_str());
    }
    fn load_own(&mut self, i: usize, u: &str) {
        let Ok(url) = Url::parse(u) else { return };
        if url.scheme() == "kizil" { return self.own(i, &url) }
        let t = &mut self.tabs[i];
        (t.load, t.shown, t.posted) = (0.05, 0.0, false);
        self.send(i, Cmd::Go(Req::new(url, Kind::Page, None)));
        self.paint();
    }
    fn go(&mut self, t: &str) {
        let e = self.s.str("search", "ddg");
        let u = go_to(t, &e);
        self.addr = None;
        let c = self.cur;
        self.tabs[c].nav = Nav::New;
        self.load(c, &u);
    }
    fn hop(&mut self, d: isize) {
        let c = self.cur;
        let t = &mut self.tabs[c];
        let Some(p) = t.pos.checked_add_signed(d).filter(|p| *p < t.hist.len()) else { return };
        if let Some(v) = t.web.as_ref().filter(|_| t.eng && t.hist[p].web && p >= t.base) { return v.hop(p as i32 - t.pos as i32) }
        let (u, web, doc) = (t.hist[p].url.clone(), t.hist[p].web, t.hist[p].doc);
        let Ok(url) = Url::parse(&u) else { return };
        if !t.eng && !web && doc != 0 && doc == t.hist[t.pos].doc {
            // Aynı belge: yeniden yüklenmez, sayfaya haber verilir
            (t.pos, t.url) = (p, u);
            return self.send(c, Cmd::Pop(url));
        }
        t.nav = Nav::To(p);
        t.back_to = Some(t.hist[p].y);
        if web { self.to_web(c, &url) } else { self.worker(c); self.load_own(c, &u) }
    }
    fn reload(&mut self) {
        let c = self.cur;
        let t = &mut self.tabs[c];
        if let Some(v) = &t.web {
            if t.load < 1.0 { v.stop(); t.load = 1.0 } else { v.reload() }
            return self.paint();
        }
        if t.load < 1.0 {
            self.send(c, Cmd::Stop);
            return;
        }
        t.nav = Nav::Same;
        t.back_to = Some(t.y);
        let u = t.url.clone();
        self.load_own(c, &u);
    }

    /// kizil: sayfaları ve düğmeleri. Bu adresler yalnızca kendi sayfalarımızdan ya da adres çubuğundan gelir.
    fn own(&mut self, i: usize, u: &Url) {
        let q: HashMap<String, String> = u.query_pairs().into_owned().collect();
        let arg = q.get("u").cloned().unwrap_or_default();
        let list = |s: &Self, k: &str| if k == "visits" { own::links(&s.s, "visits", "Geçmiş", "Geçmiş boş.", "gecmisten-sil") } else { own::links(&s.s, "marks", "Yer imleri", "Henüz yer imi yok. Adres çubuğundaki yıldıza bas.", "yerimi-sil") };
        let (at, html) = match u.path() {
            "ara" => {
                let t = q.get("q").cloned().unwrap_or_default();
                if !t.trim().is_empty() {
                    let e = self.s.str("search", "ddg");
                    self.tabs[i].nav = Nav::New;
                    self.load(i, &go_to(&t, &e));
                }
                return;
            }
            "git" => { self.tabs[i].nav = Nav::Same; return self.load(i, &arg) }
            "tam" => { if !full(&arg) { self.tell("Açılamadı.") } return }
            "goster" => { if let Some(d) = q.get("i").and_then(|n| n.parse::<usize>().ok()).and_then(|n| self.downs.get(n)) { reveal(&d.path) } return }
            "yerimi-sil" => { if self.s.marked(&arg) { self.s.mark(&arg, ""); } self.tabs[i].nav = Nav::Same; ("yerimleri", list(self, "marks")) }
            "gecmisten-sil" => { if let Some(l) = self.s.v["visits"].as_array_mut() { l.retain(|x| x[0] != arg.as_str()) } self.s.save(); self.tabs[i].nav = Nav::Same; ("gecmis", list(self, "visits")) }
            "gecmisi-sil" => { self.s.v["visits"] = json!([]); self.s.save(); self.tabs[i].nav = Nav::Same; ("gecmis", list(self, "visits")) }
            "motor-sil" => { self.s.set_engine(&arg, None); self.s.save(); self.tabs[i].nav = Nav::Same; let n = &self.ctx.net; ("ayarlar", own::settings(&self.s, &n.dns_name(), n.jar.lock().unwrap().count(), n.blocked.load(Relaxed))) }
            "chromium" => {
                if let Ok(x) = Url::parse(&arg) { if x.scheme().starts_with("http") { self.tabs[i].nav = Nav::Same; self.to_web(i, &x) } }
                return;
            }
            "cerez-sil" | "kaydet" | "ayarlar" => {
                if u.path() == "cerez-sil" {
                    self.ctx.net.jar.lock().unwrap().clear();
                    if let Ok(mut m) = self.ctx.shelf.lock() { m.clear() }
                    // Sistem motorunun profili ortaktır: açık bir görünüm yoksa ilk açılışta silinir
                    match self.tabs.iter().find_map(|t| t.web.as_ref()) { Some(v) => v.wipe(), None => { self.s.v["wipe"] = json!(true); self.s.save() } }
                    self.tell("Çerezler ve site verileri silindi; açık oturumlar kapandı.")
                }
                if u.path() == "kaydet" {
                    for k in ["search", "dns", "engine"] { if let Some(v) = q.get(k) { self.s.v[k] = json!(v) } }
                    for k in ["restore", "dark", "adblock", "https", "history", "js"] { self.s.v[k] = json!(q.contains_key(k)) }
                    self.s.save();
                    let n = &self.ctx.net;
                    n.set_dns(&self.s.str("dns", "cloudflare"));
                    n.adblock.store(self.s.on("adblock", true), Relaxed);
                    n.https_only.store(self.s.on("https", false), Relaxed);
                    self.ctx.js.store(self.s.on("js", true), Relaxed);
                    for t in 0..self.tabs.len() { self.send(t, Cmd::Dark(self.s.on("dark", true))) }
                    self.tell("Ayarlar kaydedildi.");
                }
                if u.path() != "ayarlar" { self.tabs[i].nav = Nav::Same }
                let n = &self.ctx.net;
                ("ayarlar", own::settings(&self.s, &n.dns_name(), n.jar.lock().unwrap().count(), n.blocked.load(Relaxed)))
            }
            "yerimleri" => ("yerimleri", list(self, "marks")),
            "gecmis" => ("gecmis", list(self, "visits")),
            "indirilenler" => {
                let l: Vec<_> = self.downs.iter().map(|d| (d.name.clone(), match &d.end { None => format!("{} / {}", mb(d.got), if d.size > 0 { mb(d.size) } else { "?".into() }), Some(Ok(n)) => mb(*n), Some(Err(e)) => format!("Hata: {e}") }, matches!(d.end, Some(Ok(_))))).collect();
                ("indirilenler", own::downloads(&l))
            }
            "hakkinda" => ("hakkinda", own::about()),
            "lisanslar" => ("lisanslar", own::licenses()),
            _ => ("baslat", own::start(&self.s)),
        };
        if let Ok(u) = Url::parse(&format!("kizil:{at}")) {
            self.send(i, Cmd::Own(u, html));
        }
    }

    fn event(&mut self, id: u64, e: Ev) {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return };
        // Kapanan işçiden geç gelen iletiler
        if self.tabs[i].eng && !matches!(e, Ev::Icon(_)) { return }
        let here = i == self.cur;
        match e {
            Ev::Commit { url, own, swap } => {
                let u = url.to_string();
                self.docs += 1;
                let doc = self.docs;
                let t = &mut self.tabs[i];
                let y = t.y;
                if let Some(h) = t.hist.get_mut(t.pos) { h.y = y }
                let new = Past { url: u.clone(), y: 0.0, web: false, doc };
                match std::mem::replace(&mut t.nav, Nav::New) {
                    Nav::To(p) if p < t.hist.len() => { t.pos = p; t.hist[p] = new }
                    Nav::Same if !t.hist.is_empty() => { let p = t.pos; t.hist[p] = new }
                    _ if !t.hist.is_empty() && (swap || t.hist[t.pos.min(t.hist.len() - 1)].url == u) => { let p = t.pos.min(t.hist.len() - 1); t.hist[p] = new }
                    _ => {
                        t.hist.truncate(t.pos + 1);
                        t.hist.push(new);
                        if t.hist.len() > 100 { t.hist.remove(0); }
                        t.pos = t.hist.len() - 1;
                    }
                }
                (t.url, t.own, t.scene, t.sel) = (u, own, None, None);
                (t.y, t.to, t.x, t.offer) = (0.0, 0.0, 0.0, None);
                t.icon = vec![];
                self.later();
            }
            Ev::Moved(u, new) => {
                let t = &mut self.tabs[i];
                let u = u.to_string();
                if let Some(h) = t.hist.get_mut(t.pos) {
                    let (y, doc) = (t.y, h.doc);
                    h.y = y;
                    if new && h.url != u {
                        t.hist.truncate(t.pos + 1);
                        t.hist.push(Past { url: u.clone(), y, web: false, doc });
                        if t.hist.len() > 100 { t.hist.remove(0); }
                        t.pos = t.hist.len() - 1;
                    } else { h.url = u.clone() }
                }
                t.url = u;
            }
            Ev::Hop(d) => if here && d != 0 { self.hop(d as isize) },
            Ev::Copy(x) => if here { self.copy(x); self.tell("Kopyalandı") },
            Ev::Need(_) if self.tabs[i].eng => {}
            Ev::Need(why) => {
                let Ok(u) = Url::parse(&self.tabs[i].url) else { return };
                let site = net::site(u.host_str().unwrap_or(""));
                let auto = self.s.str("engine", "auto") != "own" && self.s.engine(&site) != Some("own") && !self.tabs[i].posted && web::available();
                if auto {
                    // Site öğrenilir: bir dahaki sefere doğrudan doğru motorda açılır
                    self.s.set_engine(&site, Some("web"));
                    self.later();
                    self.tabs[i].nav = Nav::Same;
                    self.to_web(i, &u);
                    if here { self.tell(format!("{why}; {} ile açıldı", web::NAME)) }
                } else {
                    self.tabs[i].offer = Some(why);
                }
            }
            Ev::Title(n) => {
                let u = self.tabs[i].url.clone();
                if !self.tabs[i].own { self.s.visit(&u, &n) }
                self.tabs[i].title = n;
                if here { self.name() }
            }
            Ev::Icon(p) => self.tabs[i].icon = p,
            Ev::Progress(p) => { let t = &mut self.tabs[i]; if p < t.load && t.load >= 1.0 { t.shown = 0.0 } t.load = p }
            Ev::Scene(s) => {
                if !here { return }
                let h = (self.size().1 - TOP) / self.tabs[i].zoom;
                let t = &mut self.tabs[i];
                let max = (s.h - h).max(0.0);
                if let Some(y) = t.back_to.filter(|y| *y <= max || t.load >= 1.0) {
                    (t.y, t.to, t.back_to) = (y.min(max), y.min(max), None);
                    self.send(i, Cmd::View(y.min(max)));
                }
                let t = &mut self.tabs[i];
                t.to = t.to.min(max);
                if t.scene.as_ref().is_some_and(|o| o.list.items.len() != s.list.items.len()) { t.sel = None }
                t.scene = Some(s);
            }
            Ev::Scroll(y) => self.tabs[i].to = (y - 8.0).max(0.0),
            Ev::Error(u, m) => {
                self.tabs[i].load = 1.0;
                self.send(i, Cmd::Own(u.clone(), own::error(u.as_str(), &m)));
            }
            Ev::File { view: true, ref req, ref name, .. } if !self.tabs[i].posted && self.s.str("engine", "auto") != "own" && web::available() => { let u = req.url.clone(); self.tabs[i].title = name.clone(); self.to_web(i, &u) }
            Ev::File { name, size, req, .. } => { self.tabs[i].load = 1.0; if self.asks.len() < 5 { self.asks.push(Ask { name, size, req }) } }
            Ev::Menu { node, at, opts } => {
                let z = self.tabs[i].zoom;
                let y = TOP + (at.y + at.h - self.tabs[i].y) * z;
                self.menu = Some(Menu { at: ((at.x - self.tabs[i].x) * z, y), w: (at.w * z).max(160.0), items: opts.into_iter().map(|(v, n)| (n, Do::Choose(node, v))).collect(), top: 0 });
            }
            Ev::Open(r, true) => { let u = r.url.to_string(); self.open(&u, false, Some(r)) }
            Ev::Open(r, false) => {
                let t = &mut self.tabs[i];
                (t.load, t.shown, t.nav, t.posted) = (0.05, 0.0, Nav::New, r.body.is_some());
                if r.body.is_none() && self.pick(&r.url) { self.to_web(i, &r.url) } else { self.send(i, Cmd::Go(r)) }
            }
            Ev::Own(u, new) => if new { let u = u.to_string(); self.open(&u, false, None) } else { self.tabs[i].nav = Nav::New; self.own(i, &u) },
            Ev::Say(t) => self.tell(t),
            Ev::Crash => {
                self.tabs[i].load = 1.0;
                if let Ok(u) = Url::parse(&self.tabs[i].url) {
                    let h = own::error(u.as_str(), "Bu sayfa motorda bir hataya yol açtı ve durduruldu. Öteki sekmelerin etkilenmedi.");
                    self.send(i, Cmd::Own(u, h));
                }
            }
        }
        self.paint();
    }

    // ---- indirme ----

    fn fetch(&mut self) {
        if self.asks.is_empty() { return }
        let a = self.asks.remove(0);
        let dir = store::downloads();
        let _ = std::fs::create_dir_all(&dir);
        let path = store::unused(&dir, &a.name);
        let i = self.downs.len();
        self.downs.push(Down { name: path.file_name().unwrap_or_default().to_string_lossy().into(), path: path.clone(), got: 0, size: a.size, end: None });
        let (net, p) = (self.ctx.net.clone(), self.proxy.clone());
        self.ctx.rt.spawn(async move {
            let part = path.with_file_name(format!("{}.yarim", path.file_name().unwrap_or_default().to_string_lossy()));
            let from = a.req.url.to_string();
            let mut last = Instant::now();
            let cell = std::sync::Mutex::new(&mut last);
            let r = net.save(a.req, &part, |n, t| {
                if let Ok(mut l) = cell.lock() { if l.elapsed() > Duration::from_millis(150) { **l = Instant::now(); let _ = p.send_event(Msg::Down(i, n, t)); } }
                true
            }).await;
            let r = match r {
                Ok(n) => {
                    // Windows dosyanın internetten geldiğini bilsin (SmartScreen uyarısı çalışır)
                    if cfg!(windows) {
                        let mut z = part.clone().into_os_string();
                        z.push(":Zone.Identifier");
                        let _ = std::fs::write(z, format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={from}\r\n"));
                    }
                    std::fs::rename(&part, &path).map(|_| n).map_err(|e| e.to_string())
                }
                Err(e) => { let _ = std::fs::remove_file(&part); Err(e) }
            };
            let _ = p.send_event(Msg::Saved(i, r));
        });
        self.tell("İndiriliyor…");
    }

    // ---- çizim ----

    fn label(&mut self, r: R, s: &str, size: f32, weight: u16, c: Rgba, center: bool) -> f32 {
        let k = self.k;
        let f = self.sh.pick(&"system-ui".into(), weight, false);
        let mut t = s.to_string();
        let mut w = self.sh.width(f, size, 0.0, &t);
        if w > r.w {
            let dots = self.sh.width(f, size, 0.0, "…");
            let (mut x, mut o) = (0.0, String::new());
            for ch in s.chars() {
                let a = self.sh.glyph(f, ch).adv * size;
                if x + a + dots > r.w { break }
                x += a;
                o.push(ch);
            }
            (t, w) = (o + "…", x + dots);
        }
        let fc = self.sh.face(f).clone();
        let x = r.x + if center { ((r.w - w) / 2.0).max(0.0) } else { 0.0 };
        let base = r.y + r.h / 2.0 + (fc.asc - fc.desc) * size / 2.0;
        self.cv.text(&mut self.sh, x * k, base * k, &t, f, size * k, 0.0, c);
        w
    }
    fn rect(&mut self, r: R, c: Rgba, rad: f32) {
        let k = self.k;
        self.cv.rect(R::new(r.x * k, r.y * k, r.w * k, r.h * k), c, [rad * k; 4]);
    }
    fn icon(&mut self, n: &'static str, cx: f32, cy: f32, size: f32, c: Rgba, fill: bool) {
        let px = (size * self.k).round() as u32;
        let key = (n, px, (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32 | (fill as u32) << 24);
        if !self.icons.contains_key(&key) {
            let col = format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2);
            let s = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\"><path d=\"{}\" fill=\"{}\" stroke=\"{col}\" stroke-width=\"1.7\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/></svg>", svg_icon(n), if fill { &col } else { "none" });
            self.icons.insert(key, paint::decode(s.as_bytes(), px, px, &self.ctx.fonts.db).unwrap_or_default());
        }
        let p = self.icons[&key].clone();
        self.stamp(&p, px, cx * self.k - px as f32 / 2.0, cy * self.k - px as f32 / 2.0);
    }
    fn stamp(&mut self, p: &[[u8; 4]], w: u32, x: f32, y: f32) {
        self.cv.stamp(p, w as usize, x.round() as i64, y.round() as i64);
    }
    fn button(&mut self, r: R, icon: &'static str, a: Act, on: bool) {
        if r.has(self.mouse.0, self.mouse.1) && on && self.menu.is_none() {
            self.rect(r, FIELD, 8.0);
        }
        self.icon(icon, r.x + r.w / 2.0, r.y + r.h / 2.0, 20.0, if on { INK } else { Rgba(78, 78, 92, 255) }, false);
        if on { self.hot.push((r, a)) }
    }

    fn draw(&mut self, ev: &ActiveEventLoop) {
        let Some(win) = self.win.clone() else { return };
        let s = win.inner_size();
        let (Some(pw), Some(ph)) = (std::num::NonZeroU32::new(s.width), std::num::NonZeroU32::new(s.height)) else { return };
        let dt = self.last.elapsed().as_secs_f32().min(0.05);
        self.last = Instant::now();
        self.live = false;
        // Yumuşak geçiş: her karede kalan yolun sabit bir oranı alınır
        let ease = |v: &mut f32, to: f32, speed: f32, live: &mut bool, tiny: f32| {
            if (*v - to).abs() <= tiny { *v = to } else { *v += (to - *v) * (1.0 - (-dt * speed).exp()); *live = true }
        };
        let (w, h) = self.size();
        let n = self.tabs.len() as f32;
        let each = ((w - 60.0) / n).clamp(44.0, 210.0);
        let mut live = false;
        let c = self.cur.min(self.tabs.len() - 1);
        self.cur = c;
        for t in &mut self.tabs { ease(&mut t.w, each, 20.0, &mut live, 0.4) }
        for g in &mut self.ghosts { ease(&mut g.w, 0.0, 13.0, &mut live, 1.5) }
        self.ghosts.retain(|g| g.w > 0.0);
        {
            let z = self.tabs[c].zoom;
            let t = &mut self.tabs[c];
            if let Some(sc) = &t.scene {
                t.to = t.to.clamp(0.0, (sc.h - (h - TOP) / z).max(0.0));
                t.x = t.x.clamp(0.0, (sc.w - w / z).max(0.0));
            }
            ease(&mut t.y, t.to, 16.0, &mut live, 0.3);
            let l = t.load;
            ease(&mut t.shown, l, if l >= 1.0 { 14.0 } else { 5.0 }, &mut live, 0.004);
            let live = t.scene.as_ref().is_some_and(|s| s.live & 8 != 0);
            if (t.y - t.seen).abs() > if live { 6.0 } else { (h - TOP) / z * 0.4 } { t.seen = t.y; let y = t.y; self.send(c, Cmd::View(y)) }
        }
        self.live = live;
        self.cv.resize(s.width as usize, s.height as usize);
        self.hot.clear();
        let web = self.tabs[c].web.is_some();
        if web {
            // Menü ve öneriler sayfanın üstüne çizilemez; açıkken sayfa aşağı kayar, boyu değişmez
            let float = self.float(ev, w, h);
            let push = if float { if self.asks.is_empty() { 0.0 } else { 62.0 } } else { self.room(w, h) };
            self.rect(R::new(0.0, TOP, w, h - TOP), PANEL, 0.0);
            if push != self.push { self.push = push; self.place() }
        } else {
            self.push = 0.0;
            if let Some(p) = self.pop.as_mut().filter(|p| p.on) { p.on = false; p.win.set_visible(false) }
            self.draw_page(w, h);
        }
        self.draw_bars(w);
        self.draw_over(w, h);
        self.float_show();
        if let Some(sf) = &mut self.surf {
            if sf.resize(pw, ph).is_ok() {
                if let Ok(mut b) = sf.buffer_mut() {
                    if b.len() == self.cv.px.len() { b.copy_from_slice(&self.cv.px) }
                    win.pre_present_notify();
                    let _ = b.present();
                }
            }
        }
    }

    /// Menü, öneri ya da arama kutusunu ayrı küçük pencerede gösterir. false: açılamadı, sayfa aşağı kaydırılsın
    fn float(&mut self, ev: &ActiveEventLoop, w: f32, h: f32) -> bool {
        let at = if let Some(m) = &self.menu { Some(menu_at(m, w, h)) } else if self.addr.is_some() && !self.sugg.is_empty() { Some(self.sugg_at(w)) } else if self.find.is_some() { Some(find_at(w)) } else { None };
        let Some(at) = at else {
            if let Some(p) = self.pop.as_mut().filter(|p| p.on) { p.on = false; p.win.set_visible(false) }
            return true;
        };
        let (Some(main), k) = (self.win.clone(), self.k) else { return false };
        let at = R::new(at.x - 1.0, at.y.max(TOP) - 1.0, at.w + 2.0, at.h + at.y - at.y.max(TOP) + 2.0);
        if self.pop.is_none() {
            let a = Window::default_attributes().with_title("").with_decorations(false).with_resizable(false).with_visible(false).with_active(false).with_inner_size(winit::dpi::PhysicalSize::new(10, 10));
            #[cfg(windows)]
            let a = {
                use winit::{platform::windows::{CornerPreference, WindowAttributesExtWindows}, raw_window_handle::{HasWindowHandle, RawWindowHandle}};
                let a = a.with_skip_taskbar(true).with_corner_preference(CornerPreference::Round);
                match main.window_handle().map(|h| h.as_raw()) { Ok(RawWindowHandle::Win32(h)) => a.with_owner_window(h.hwnd.get()), _ => a }
            };
            #[cfg(target_os = "linux")]
            let a = winit::platform::x11::WindowAttributesExtX11::with_override_redirect(a, true);
            #[cfg(target_os = "macos")]
            let a = a.with_window_level(winit::window::WindowLevel::AlwaysOnTop);
            let Ok(p) = ev.create_window(a).map(Rc::new) else { return false };
            let Some(surf) = softbuffer::Context::new(p.clone()).ok().and_then(|c| softbuffer::Surface::new(&c, p.clone()).ok()) else { return false };
            self.pop = Some(Pop { win: p, surf, at: R::new(0.0, 0.0, 0.0, 0.0), on: false, key: false, over: false });
        }
        let (Some(p), Ok(o)) = (self.pop.as_mut(), main.inner_position()) else { return false };
        let same = |a: &R, b: &R| (a.x - b.x).abs() + (a.y - b.y).abs() + (a.w - b.w).abs() + (a.h - b.h).abs() < 0.5;
        if !p.on || !same(&p.at, &at) {
            p.win.set_outer_position(winit::dpi::PhysicalPosition::new(o.x + (at.x * k).round() as i32, o.y + (at.y * k).round() as i32));
            let _ = p.win.request_inner_size(winit::dpi::PhysicalSize::new((at.w * k).round() as u32, (at.h * k).round() as u32));
            p.at = at;
        }
        true
    }
    /// Ana tuvalin ilgili bölümünü küçük pencereye kopyalar
    fn float_show(&mut self) {
        let k = self.k;
        let cv = &self.cv;
        let need = self.tabs.get(self.cur).is_some_and(|t| t.web.is_some()) && (self.menu.is_some() || self.find.is_some() || self.addr.is_some() && !self.sugg.is_empty());
        let Some(p) = self.pop.as_mut().filter(|_| need) else { return };
        let (w, h) = ((p.at.w * k).round() as u32, (p.at.h * k).round() as u32);
        let (Some(nw), Some(nh)) = (std::num::NonZeroU32::new(w), std::num::NonZeroU32::new(h)) else { return };
        if p.surf.resize(nw, nh).is_err() { return }
        if let Ok(mut b) = p.surf.buffer_mut() {
            let (x0, y0) = ((p.at.x * k).round().max(0.0) as usize, (p.at.y * k).round().max(0.0) as usize);
            let bw = b.len() / h as usize;
            for y in 0..h as usize {
                for x in 0..bw {
                    b[y * bw + x] = if x0 + x < cv.w { cv.px.get((y0 + y) * cv.w + x0 + x).copied().unwrap_or(0) } else { 0 };
                }
            }
            let _ = b.present();
        }
        if !p.on { p.on = true; p.win.set_visible(true) }
    }
    fn sugg_at(&self, w: f32) -> R {
        R::new(150.0, TOP - 2.0, (w - 200.0 - if w > 620.0 && self.tabs[self.cur].url.starts_with("http") { PILL } else { 0.0 }).max(80.0), 36.0 * self.sugg.len() as f32 + 12.0)
    }
    /// Açık menü, öneri listesi, arama kutusu ve sorular için gereken boy
    fn room(&self, w: f32, h: f32) -> f32 {
        let mut p: f32 = 0.0;
        if let Some(m) = &self.menu { let r = menu_at(m, w, h); p = p.max(r.y + r.h + 8.0 - TOP) }
        if self.addr.is_some() && !self.sugg.is_empty() { p = p.max(36.0 * self.sugg.len() as f32 + 18.0) }
        if self.find.is_some() { p = p.max(62.0) }
        if !self.asks.is_empty() { p = p.max(62.0) }
        p.min(h - TOP)
    }
    fn draw_page(&mut self, w: f32, h: f32) {
        let k = self.k;
        let c = self.cur;
        let z = self.tabs[c].zoom;
        let view = R::new(0.0, TOP * k, w * k, (h - TOP) * k);
        self.cv.push(view, [0.0; 4]);
        let Some(s) = self.tabs[c].scene.clone() else {
            let b = if self.tabs[c].own { BG } else { Rgba(20, 20, 26, 255) };
            self.cv.rect(view, b, [0.0; 4]);
            self.cv.pop();
            return;
        };
        self.cv.rect(view, s.back, [0.0; 4]);
        let (dx, dy) = ((-self.tabs[c].x * z * k).round(), (TOP * k - self.tabs[c].y * z * k).round());
        self.cv.draw(&s.list.items, &mut self.sh, &s.pics, z * k, dx, dy);
        // Seçili metin ve bulunan sözcükler
        let mut marks: Vec<(R, Rgba)> = vec![];
        let fixed = |i: &It, a: usize, b: usize, sh: &mut Shaper| if let It::Text { x, base, text, face, size, spacing, .. } = i {
            let pre: String = text.chars().take(a).collect();
            let mid: String = text.chars().skip(a).take(b.saturating_sub(a)).collect();
            Some(R::new(x + sh.width(*face, *size, *spacing, &pre), base - size * 0.95, sh.width(*face, *size, *spacing, &mid), size * 1.25))
        } else { None };
        if let Some([a, b]) = self.tabs[c].sel {
            let (a, b) = (a.min(b), a.max(b));
            for i in a.0..=b.0.min(s.list.items.len().saturating_sub(1)) {
                let r = fixed(&s.list.items[i], if i == a.0 { a.1 } else { 0 }, if i == b.0 { b.1 } else { 1 << 20 }, &mut self.sh);
                marks.extend(r.map(|r| (r, Rgba(80, 140, 255, 95))));
            }
        }
        if let Some((e, at)) = &self.find {
            for (n, (i, a, l)) in finds(&s, &e.text()).into_iter().enumerate() {
                let r = fixed(&s.list.items[i], a, a + l, &mut self.sh);
                marks.extend(r.map(|r| (r, if n == *at { Rgba(255, 120, 0, 150) } else { Rgba(255, 220, 0, 95) })));
            }
        }
        for (r, col) in marks {
            self.cv.rect(R::new(r.x * z * k + dx, r.y * z * k + dy, r.w * z * k, r.h * z * k), col, [0.0; 4]);
        }
        self.cv.draw(&s.list.fixed, &mut self.sh, &s.pics, z * k, 0.0, TOP * k);
        // Kaydırma çubuğu
        let vh = h - TOP;
        if s.h * z > vh + 1.0 {
            let t = self.thumb(h);
            let hot = self.bar.is_some() || self.mouse.0 > w - 14.0 && self.mouse.1 > TOP;
            self.rect(R::new(w - if hot { 10.0 } else { 7.0 }, t.0, if hot { 7.0 } else { 4.0 }, t.1), Rgba(130, 130, 150, if hot { 220 } else { 150 }), 3.5);
        }
        self.cv.pop();
    }
    /// (y, boy)
    fn thumb(&self, h: f32) -> (f32, f32) {
        let t = &self.tabs[self.cur];
        let Some(s) = &t.scene else { return (TOP, 0.0) };
        let vh = h - TOP;
        let all = (s.h * t.zoom).max(1.0);
        let l = (vh * vh / all).max(36.0);
        (TOP + (vh - l) * (t.y * t.zoom / (all - vh).max(1.0)).clamp(0.0, 1.0), l)
    }

    fn draw_bars(&mut self, w: f32) {
        self.rect(R::new(0.0, 0.0, w, TABS), BG, 0.0);
        self.rect(R::new(0.0, TABS, w, BAR), PANEL, 0.0);
        self.rect(R::new(0.0, TOP - 1.0, w, 1.0), LINE, 0.0);
        let mut x = 6.0;
        let (mx, my) = self.mouse;
        for i in 0..=self.tabs.len() {
            x = self.fade_out(i, x, w);
            if i == self.tabs.len() { break }
            let tw = self.tabs[i].w;
            let r = R::new(x, 6.0, (tw - 4.0).max(4.0), TABS - 6.0);
            let on = i == self.cur;
            let over = r.has(mx, my) && self.menu.is_none();
            if on || over {
                self.rect(R::new(r.x, r.y, r.w, r.h + 10.0).and(&R::new(0.0, 0.0, w, TABS)), if on { PANEL } else { Rgba(20, 20, 27, 255) }, 9.0);
                if on { self.rect(R::new(r.x, TABS - 9.0, r.w, 9.0), PANEL, 0.0); self.rect(R::new(r.x + 10.0, 6.0, (r.w - 20.0).max(0.0), 2.0), RED, 1.0) }
            }
            self.hot.push((r, Act::Tab(i)));
            let cy = r.y + r.h / 2.0;
            let t = &self.tabs[i];
            let (busy, icon, own, title) = (t.load < 1.0, t.icon.clone(), t.own, t.title.clone());
            if busy {
                // Dönen nokta
                let a = self.last.elapsed().as_secs_f32() + std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| (d.as_millis() % 100_000) as f32 / 1000.0);
                for q in 0..3 { let g = a * 6.0 - q as f32 * 0.7; self.rect(R::new(r.x + 17.0 + g.cos() * 6.0 - 1.8, cy + g.sin() * 6.0 - 1.8, 3.6, 3.6), Rgba(255, 51, 85, 255 - q * 80), 1.8) }
                self.live = true;
            } else {
                let p = if icon.is_empty() && own { self.logo.clone() } else { icon };
                let src = if p.len() == 64 * 64 { 64 } else { page::ICON };
                if p.is_empty() {
                    self.rect(R::new(r.x + 9.0, cy - 8.0, 16.0, 16.0), Rgba(70, 70, 86, 255), 4.0);
                    let c: String = title.chars().next().unwrap_or('?').to_uppercase().collect();
                    self.label(R::new(r.x + 9.0, cy - 8.0, 16.0, 16.0), &c, 11.0, 600, INK, true);
                } else {
                    let d = (16.0 * self.k).round() as u32;
                    let small = shrink(&p, src, d);
                    self.stamp(&small, d, (r.x + 9.0) * self.k, (cy - 8.0) * self.k);
                }
            }
            let close = tw > 90.0 || on;
            let room = r.w - 34.0 - if close { 26.0 } else { 6.0 };
            if room > 12.0 { self.label(R::new(r.x + 33.0, r.y, room, r.h), &title, 13.0, 400, if on { INK } else { DIM }, false); }
            if close && r.w > 40.0 {
                let q = R::new(r.x + r.w - 25.0, cy - 10.0, 20.0, 20.0);
                if q.has(mx, my) { self.rect(q, LINE, 6.0) }
                if on || over { self.icon("kapat", q.x + 10.0, q.y + 10.0, 15.0, DIM, false) }
                self.hot.push((q, Act::Shut(i)));
            }
            x += tw;
        }
        self.button(R::new(x + 4.0, 9.0, 28.0, 26.0), "arti", Act::New, true);

        let t = &self.tabs[self.cur];
        let (b, f, busy, url, own, risk, y) = (t.pos > 0, t.pos + 1 < t.hist.len(), t.load < 1.0, t.url.clone(), t.own, t.scene.as_ref().is_some_and(|s| s.risky), TABS + 7.0);
        self.button(R::new(8.0, y, 32.0, 32.0), "geri", Act::Back, b);
        self.button(R::new(42.0, y, 32.0, 32.0), "ileri", Act::Fwd, f);
        self.button(R::new(76.0, y, 32.0, 32.0), if busy { "dur" } else { "yenile" }, Act::Reload, true);
        self.button(R::new(110.0, y, 32.0, 32.0), "ev", Act::Home, true);
        let web = url.starts_with("http");
        self.button(R::new(w - 40.0, y, 32.0, 32.0), "menu", Act::Menu, true);
        // Sayfayı hangi motorun gösterdiği; basınca değişir
        let eng = self.tabs[self.cur].eng;
        let side = if web && w > 620.0 { PILL } else { 0.0 };
        if side > 0.0 {
            let q = R::new(w - 48.0 - PILL + 8.0, y + 2.0, PILL - 12.0, 28.0);
            let over = q.has(mx, my) && self.menu.is_none();
            self.rect(q, if over { LINE } else { FIELD }, 14.0);
            self.rect(R::new(q.x + 12.0, q.y + 10.5, 7.0, 7.0), if eng { Rgba(90, 150, 255, 255) } else { RED }, 3.5);
            self.label(R::new(q.x + 25.0, q.y, q.w - 32.0, q.h), if eng { web::NAME } else { web::OWN }, 12.5, 600, if over { INK } else { Rgba(200, 200, 214, 255) }, false);
            self.hot.push((q, Act::Engine));
        }
        let bar = R::new(150.0, y - 1.0, (w - 150.0 - 50.0 - side).max(80.0), 34.0);
        let edit = self.addr.clone();
        if edit.is_some() { self.rect(R::new(bar.x - 1.5, bar.y - 1.5, bar.w + 3.0, bar.h + 3.0), RED, 12.0) }
        self.rect(bar, if edit.is_some() { Rgba(20, 20, 28, 255) } else { FIELD }, 10.5);
        self.hot.push((bar, Act::Addr));
        let tls = url.starts_with("https://");
        let mut x = bar.x + 32.0;
        if web && !own { self.icon(if tls && !risk { "kilit" } else { "uyari" }, bar.x + 18.0, bar.y + 17.0, 17.0, if tls { Rgba(60, 200, 130, 255) } else { Rgba(255, 170, 60, 255) }, false) } else { self.stamp_logo(bar.x + 9.0, bar.y + 8.0, 18.0) }
        let inner = R::new(x, bar.y, bar.w - 32.0 - 44.0, bar.h);
        if let Some(e) = edit {
            self.field(&e, inner, "Ara ya da adres yaz");
        } else if web && !own || web {
            if !tls || risk { x += 6.0 + self.label(R::new(x, bar.y, 200.0, bar.h), if risk { "Parola yazma, bağlantı şifresiz" } else { "Şifresiz" }, 13.0, 600, Rgba(255, 170, 60, 255), false) }
            // Alan adı parlak, adresin kalanı soluk: sahte adresler kolay görülür
            let u = Url::parse(&url).ok();
            let host = u.as_ref().and_then(|u| u.host_str()).unwrap_or("").to_string();
            let rest = url.split_once(&host).map_or("", |x| x.1).to_string();
            let hw = self.label(R::new(x, bar.y, bar.x + bar.w - 50.0 - x, bar.h), &host, 14.0, 400, INK, false);
            self.label(R::new(x + hw, bar.y, (bar.x + bar.w - 50.0 - x - hw).max(0.0), bar.h), if rest == "/" { "" } else { &rest }, 14.0, 400, DIM, false);
        } else {
            self.label(inner, "Ara ya da adres yaz", 14.0, 400, DIM, false);
        }
        if web {
            let m = self.s.marked(&url);
            let q = R::new(bar.x + bar.w - 36.0, bar.y + 3.0, 28.0, 28.0);
            if q.has(mx, my) { self.rect(q, LINE, 7.0) }
            self.icon("yildiz", q.x + 14.0, q.y + 14.0, 18.0, if m { RED } else { DIM }, m);
            self.hot.push((q, Act::Star));
        }
        let p = self.tabs[self.cur].shown;
        if p < 0.995 { self.rect(R::new(0.0, TOP - 2.5, w * p, 2.5), RED, 0.0) }
    }
    /// `i` sırasındaki kapanan sekmeleri çizer; sonraki sekmenin yerini döndürür
    fn fade_out(&mut self, i: usize, mut x: f32, w: f32) -> f32 {
        for g in std::mem::take(&mut self.ghosts) {
            if g.at == i {
                let f = (g.w / g.full).clamp(0.0, 1.0);
                let a = |c: Rgba, k: f32| Rgba(c.0, c.1, c.2, (c.3 as f32 * k) as u8);
                // Daralırken hafifçe aşağı iner ve solar
                let r = R::new(x, 6.0 + (1.0 - f) * 12.0, (g.w - 4.0).max(0.0), TABS - 6.0);
                if r.w > 2.0 {
                    self.rect(R::new(r.x, r.y, r.w, r.h + 10.0).and(&R::new(0.0, 0.0, w, TABS)), a(if g.on { PANEL } else { Rgba(20, 20, 27, 255) }, f), 9.0);
                    if g.on { self.rect(R::new(r.x + 8.0, r.y, (r.w - 16.0).max(0.0), 2.0), a(RED, f), 1.0) }
                    if g.icon.len() >= 32 * 32 && r.w > 30.0 {
                        let d = (16.0 * self.k).round() as u32;
                        let src = if g.icon.len() == 64 * 64 { 64 } else { page::ICON };
                        let mut s = shrink(&g.icon, src, d);
                        s.iter_mut().for_each(|p| p[3] = (p[3] as f32 * f) as u8);
                        self.stamp(&s, d, (r.x + 9.0) * self.k, (r.y + r.h / 2.0 - 8.0) * self.k);
                    }
                    if r.w > 60.0 { self.label(R::new(r.x + 33.0, r.y, r.w - 40.0, r.h), &g.title, 13.0, 400, a(DIM, f * f), false); }
                }
                x += g.w;
            }
            self.ghosts.push(g);
        }
        x
    }
    fn stamp_logo(&mut self, x: f32, y: f32, size: f32) {
        let d = (size * self.k).round() as u32;
        let s = shrink(&self.logo, 64, d);
        self.stamp(&s, d, x * self.k, y * self.k);
    }
    fn field(&mut self, e: &Edit, r: R, hint: &str) {
        let k = self.k;
        let f = self.sh.pick(&"system-ui".into(), 400, false);
        let at = |s: &mut Self, n: usize| { let t: String = e.t[..n.min(e.t.len())].iter().collect(); s.sh.width(f, 14.0, 0.0, &t) };
        let cx = at(self, e.at);
        let off = (cx - r.w + 4.0).max(0.0);
        self.cv.push(R::new(r.x * k, r.y * k, r.w * k, r.h * k), [0.0; 4]);
        let (a, b) = e.span();
        if a != b {
            let (x0, x1) = (at(self, a), at(self, b));
            self.rect(R::new(r.x + x0 - off, r.y + 7.0, x1 - x0, r.h - 14.0), Rgba(255, 51, 85, 110), 2.0);
        }
        if e.t.is_empty() { self.label(r, hint, 14.0, 400, DIM, false); } else {
            let t = e.text();
            self.label(R::new(r.x - off, r.y, 1e6, r.h), &t, 14.0, 400, INK, false);
        }
        self.rect(R::new(r.x + cx - off, r.y + 8.0, 1.3, r.h - 16.0), INK, 0.0);
        self.cv.pop();
    }

    fn draw_over(&mut self, w: f32, h: f32) {
        let (mx, my) = self.mouse;
        // Üzerinde durulan bağlantının gerçek adresi
        let eng = self.tabs[self.cur].web.is_some();
        if my > TOP && self.menu.is_none() && self.bar.is_none() && !eng {
            if let Some(u) = self.hit(mx, my).and_then(|n| self.tabs[self.cur].scene.as_ref()?.links.get(&n).cloned()).filter(|u| !u.is_empty() && !u.starts_with("kizil:")) {
                let f = self.sh.pick(&"system-ui".into(), 400, false);
                let tw = self.sh.width(f, 12.5, 0.0, &u).min(w * 0.7) + 20.0;
                self.rect(R::new(0.0, h - 25.0, tw, 25.0), Rgba(26, 26, 36, 245), 0.0);
                self.label(R::new(10.0, h - 25.0, tw - 18.0, 25.0), &u, 12.5, 400, Rgba(200, 200, 214, 255), false);
            }
        }
        let mut y = h;
        if let Some(a) = self.asks.first() {
            let bad = risky(&a.name);
            let host = a.req.url.host_str().unwrap_or("").to_string();
            let (t, p) = (format!("{} indirilsin mi?{}", a.name, if a.size > 0 { format!("  ({})", mb(a.size)) } else { String::new() }), if bad { format!("Bu dosya program çalıştırabilir. {host} adresine güvenmiyorsan indirme.") } else { format!("Kaynak: {host}") });
            y = if eng { TOP } else { y - 62.0 };
            self.panel(w, y, 62.0, if bad { Rgba(58, 24, 26, 255) } else { PANEL });
            self.label(R::new(18.0, y + 9.0, w - 260.0, 24.0), &t, 14.5, 600, INK, false);
            self.label(R::new(18.0, y + 32.0, w - 260.0, 20.0), &p, 13.0, 400, if bad { Rgba(255, 170, 150, 255) } else { DIM }, false);
            self.pill(R::new(w - 214.0, y + 14.0, 92.0, 34.0), "İndir", RED, Act::Yes);
            self.pill(R::new(w - 112.0, y + 14.0, 94.0, 34.0), "Vazgeç", LINE, Act::No);
        } else {
            let t = &self.tabs[self.cur];
            if let Some(m) = t.offer.clone().filter(|_| t.load >= 1.0 && !eng) {
                y -= 54.0;
                self.panel(w, y, 54.0, PANEL);
                self.label(R::new(18.0, y, w - 330.0, 54.0), &format!("{m}. KızılFire bu sayfaya yetmeyebilir."), 14.0, 400, INK, false);
                self.pill(R::new(w - 288.0, y + 10.0, 168.0, 34.0), &format!("{} ile aç", web::NAME), RED, Act::Hint(true));
                self.pill(R::new(w - 112.0, y + 10.0, 94.0, 34.0), "Kapat", LINE, Act::Hint(false));
            }
        }
        if let Some(d) = self.downs.iter().rev().find(|d| d.end.is_none()).filter(|_| !eng) {
            let f = if d.size > 0 { d.got as f32 / d.size as f32 } else { 0.3 };
            let t = format!("{}  {}", d.name, mb(d.got));
            self.rect(R::new(w - 300.0, y - 52.0, 286.0, 40.0), Rgba(32, 32, 43, 250), 10.0);
            self.label(R::new(w - 286.0, y - 50.0, 258.0, 26.0), &t, 13.0, 400, INK, false);
            self.rect(R::new(w - 286.0, y - 22.0, 258.0 * f.min(1.0), 3.0), RED, 1.5);
        }
        if let Some((e, at)) = self.find.clone() {
            let n = self.tabs[self.cur].scene.as_ref().map_or(0, |s| finds(s, &e.text()).len());
            let r = find_at(w);
            self.rect(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), LINE, 12.0);
            self.rect(r, PANEL, 11.0);
            self.field(&e, R::new(r.x + 14.0, r.y + 5.0, 196.0, 34.0), "Sayfada bul");
            self.label(R::new(r.x + 214.0, r.y, 62.0, r.h), &if n > 0 { format!("{}/{n}", at + 1) } else if e.t.is_empty() || eng { String::new() } else { "yok".into() }, 13.0, 400, DIM, true);
            for (i, (ic, a)) in [("yukari", Act::FindUp), ("asagi", Act::FindDown), ("kapat", Act::FindShut)].into_iter().enumerate() {
                self.button(R::new(r.x + 278.0 + 33.0 * i as f32, r.y + 7.0, 30.0, 30.0), ic, a, true);
            }
        }
        if self.addr.is_some() && !self.sugg.is_empty() {
            let r = self.sugg_at(w);
            self.rect(R::new(r.x - 1.0, r.y - 1.0, r.w + 2.0, r.h + 2.0), LINE, 12.0);
            self.rect(r, PANEL, 11.0);
            for (i, (u, n)) in self.sugg.clone().into_iter().enumerate() {
                let q = R::new(r.x + 6.0, r.y + 6.0 + 36.0 * i as f32, r.w - 12.0, 36.0);
                if i == self.pick || q.has(mx, my) { self.rect(q, FIELD, 8.0) }
                let a = self.label(R::new(q.x + 12.0, q.y, q.w * 0.5, q.h), &n, 14.0, 400, INK, false);
                self.label(R::new(q.x + 24.0 + a, q.y, (q.w - a - 40.0).max(0.0), q.h), &u, 12.5, 400, DIM, false);
                self.hot.push((q, Act::Suggest(i)));
            }
        }
        if let Some(m) = &self.menu {
            let (n, top) = (m.items.len().min(12), m.top);
            let names: Vec<String> = m.items.iter().skip(top).take(n).map(|i| i.0.clone()).collect();
            let R { x, y, w: mw, h: mh } = menu_at(m, w, h);
            self.hot.clear();
            self.rect(R::new(x - 1.0, y - 1.0, mw + 2.0, mh + 2.0), LINE, 11.0);
            self.rect(R::new(x, y, mw, mh), Rgba(27, 27, 37, 255), 10.0);
            for (i, t) in names.iter().enumerate() {
                let q = R::new(x + 6.0, y + 6.0 + 32.0 * i as f32, mw - 12.0, 32.0);
                if q.has(mx, my) { self.rect(q, RED, 7.0) }
                self.label(R::new(q.x + 12.0, q.y, q.w - 20.0, q.h), t, 13.5, 400, INK, false);
                self.hot.push((q, Act::Pick(top + i)));
            }
        }
        if let Some((t, at)) = self.say.clone() {
            let a = at.elapsed().as_secs_f32();
            if a > 3.4 { self.say = None } else {
                let o = ((a * 7.0).min(1.0) * ((3.4 - a) * 4.0).min(1.0)).clamp(0.0, 1.0);
                let f = self.sh.pick(&"system-ui".into(), 400, false);
                let tw = self.sh.width(f, 14.0, 0.0, &t).min(w - 80.0) + 36.0;
                let v = |c: Rgba| Rgba(c.0, c.1, c.2, (c.3 as f32 * o) as u8);
                if eng {
                    // Sayfanın üstüne çizilemediği için ileti araç çubuğunda gösterilir
                    let r = R::new(150.0, TABS + 6.0, (w - 200.0 - if w > 620.0 { PILL } else { 0.0 }).max(80.0), 34.0);
                    self.rect(r, v(Rgba(58, 26, 38, 255)), 10.5);
                    self.label(R::new(r.x + 16.0, r.y, r.w - 32.0, r.h), &t, 14.0, 400, v(INK), false);
                    if o < 1.0 { self.live = true }
                    return;
                }
                self.rect(R::new((w - tw) / 2.0, h - 74.0 - 8.0 * o, tw, 40.0), v(Rgba(38, 38, 52, 250)), 20.0);
                self.label(R::new((w - tw) / 2.0 + 18.0, h - 74.0 - 8.0 * o, tw - 34.0, 40.0), &t, 14.0, 400, v(INK), false);
                if o < 1.0 { self.live = true }
            }
        }
    }
    fn panel(&mut self, w: f32, y: f32, h: f32, c: Rgba) {
        self.rect(R::new(0.0, y - 1.0, w, 1.0), LINE, 0.0);
        self.rect(R::new(0.0, y, w, h), c, 0.0);
    }
    fn pill(&mut self, r: R, t: &str, c: Rgba, a: Act) {
        self.rect(r, c, 9.0);
        self.label(r, t, 14.0, 600, INK, true);
        self.hot.push((r, a));
    }

    // ---- fare ----

    /// Ekran noktası → sayfa noktası
    fn spot(&self, x: f32, y: f32, fixed: bool) -> (f32, f32) {
        let t = &self.tabs[self.cur];
        let (px, py) = (x / t.zoom, (y - TOP) / t.zoom);
        if fixed { (px, py) } else { (px + t.x, py + t.y) }
    }
    fn hit(&self, x: f32, y: f32) -> Option<Id> {
        if y < TOP { return None }
        let s = self.tabs[self.cur].scene.as_ref()?;
        let (a, b) = (self.spot(x, y, true), self.spot(x, y, false));
        let find = |fx: bool, p: (f32, f32)| s.list.hits.iter().rev().find(|h| h.2 == fx && h.0.has(p.0, p.1)).map(|h| h.1);
        find(true, a).or_else(|| find(false, b))
    }
    /// En yakın metin konumu (öğe, harf)
    fn caret(&mut self, x: f32, y: f32) -> Option<(usize, usize)> {
        let (px, py) = self.spot(x, y, false);
        let s = self.tabs[self.cur].scene.clone()?;
        let mut best: Option<(f32, usize)> = None;
        for (i, it) in s.list.items.iter().enumerate() {
            if let It::Text { x, base, w, size, .. } = it {
                let dy = if py < base - size { base - size - py } else if py > base + size * 0.4 { py - base - size * 0.4 } else { 0.0 };
                let dx = if px < *x { x - px } else if px > x + w { px - x - w } else { 0.0 };
                let d = dy * 20.0 + dx;
                if best.is_none_or(|b| d < b.0) { best = Some((d, i)) }
            }
        }
        let i = best?.1;
        let It::Text { x, text, face, size, spacing, .. } = &s.list.items[i] else { return None };
        let (mut cx, mut n) = (*x, 0);
        let mut last = None;
        for c in text.chars() {
            let (k, g) = self.sh.step(&mut last, *face, c);
            let a = (k + g.adv) * size + spacing;
            if cx + a / 2.0 > px { break }
            cx += a;
            n += 1;
        }
        Some((i, n))
    }
    fn selected(&self) -> String {
        let t = &self.tabs[self.cur];
        let (Some([a, b]), Some(s)) = (t.sel, &t.scene) else { return String::new() };
        let (a, b) = (a.min(b), a.max(b));
        let (mut o, mut last): (String, Option<(f32, f32)>) = (String::new(), None);
        for i in a.0..=b.0.min(s.list.items.len().saturating_sub(1)) {
            let It::Text { x, base, w, text, size, .. } = &s.list.items[i] else { continue };
            let (p, q) = (if i == a.0 { a.1 } else { 0 }, if i == b.0 { b.1 } else { usize::MAX });
            if let Some((lb, lx)) = last {
                if (base - lb).abs() > size * 0.8 { o.push('\n') } else if x - lx > size * 0.15 && !o.ends_with(' ') { o.push(' ') }
            }
            o.extend(text.chars().skip(p).take(q.saturating_sub(p)));
            last = Some((*base, x + w));
        }
        o
    }
    fn copy(&mut self, t: String) {
        if !t.is_empty() {
            if let Some(c) = &mut self.clip { let _ = c.set_text(t); }
        }
    }
    fn paste(&mut self) -> String {
        self.clip.as_mut().and_then(|c| c.get_text().ok()).unwrap_or_default()
    }

    fn down(&mut self, b: MouseButton) {
        let (x, y) = self.mouse;
        // Araç çubuğuna tıklanınca klavye sayfadan pencereye geçer
        let eng = self.tabs[self.cur].web.is_some();
        if eng { self.keys() }
        let hot = self.hot.iter().rev().find(|h| h.0.has(x, y)).map(|h| h.1.clone());
        if self.menu.is_some() {
            match hot { Some(a @ Act::Pick(_)) if b == MouseButton::Left => self.act(a), _ => self.menu = None }
            return self.paint();
        }
        if let Some(a) = hot {
            match (b, a) {
                (MouseButton::Left, Act::Addr) => {
                    let u = self.tabs[self.cur].url.clone();
                    let was = self.addr.is_some();
                    let mut e = self.addr.take().unwrap_or_else(|| Edit::new(if u.starts_with("kizil:") { "" } else { &u }));
                    if was {
                        // Tıklanan harfe git
                        let f = self.sh.pick(&"system-ui".into(), 400, false);
                        let (mut cx, mut n) = (182.0, 0);
                        for c in &e.t { let a = self.sh.glyph(f, *c).adv * 14.0; if cx + a / 2.0 > x { break } cx += a; n += 1 }
                        e.go(n, false);
                    }
                    self.addr = Some(e);
                    self.find = None;
                    self.suggest();
                }
                (MouseButton::Left, a) => self.act(a),
                (MouseButton::Middle, Act::Tab(i) | Act::Shut(i)) => self.shut(i),
                (MouseButton::Right, Act::Tab(i)) => {
                    self.menu = Some(Menu { at: (x, y), w: 210.0, top: 0, items: vec![("Yeni sekme".into(), Do::Act(Act::New)), ("Sekmeyi kapat".into(), Do::Act(Act::Shut(i))), ("Kapatılan sekmeyi aç".into(), Do::Reopen)] });
                }
                _ => {}
            }
            return self.paint();
        }
        self.addr = None;
        if y < TOP || eng { return self.paint() }
        let (w, h) = self.size();
        match b {
            MouseButton::Left if x > w - 13.0 => {
                let t = self.thumb(h);
                self.bar = Some(if y >= t.0 && y <= t.0 + t.1 { y - t.0 } else { t.1 / 2.0 });
                self.drag_bar(h);
            }
            MouseButton::Left => {
                let near = (self.dbl.1 .0 - x).abs() < 4.0 && (self.dbl.1 .1 - y).abs() < 4.0;
                let twice = near && self.dbl.0.elapsed() < Duration::from_millis(400);
                self.dbl = (Instant::now(), (x, y));
                self.press = Some(((x, y), false));
                self.tab().sel = None;
                if twice && self.hit(x, y).is_none() { self.word(x, y) }
            }
            MouseButton::Middle => if let Some(n) = self.hit(x, y) { let q = self.spot(x, y, false); self.send(self.cur, Cmd::Click { node: Some(n), x: q.0, y: q.1, new: true }) },
            MouseButton::Right => {
                let link = self.hit(x, y).and_then(|n| self.tabs[self.cur].scene.as_ref()?.links.get(&n).cloned()).filter(|u| u.starts_with("http"));
                let mut items = vec![];
                if let Some(u) = link { items.push(("Bağlantıyı yeni sekmede aç".into(), Do::Open(u.clone(), true))); items.push(("Bağlantı adresini kopyala".into(), Do::Copy(u))) }
                if self.tabs[self.cur].sel.is_some() {
                    items.push(("Kopyala".into(), Do::CopySel));
                    let q = self.selected();
                    if q.chars().count() < 200 { let e = self.s.str("search", "ddg"); items.push(("Seçileni ara".into(), Do::Open(go_to(&format!("{q} "), &e), true))) }
                }
                items.extend([("Geri".into(), Do::Act(Act::Back)), ("Yenile".into(), Do::Act(Act::Reload)), ("Sayfada bul".into(), Do::Find), (format!("{} ile aç", web::NAME), Do::Act(Act::Engine))]);
                self.menu = Some(Menu { at: (x, y), w: 230.0, items, top: 0 });
            }
            MouseButton::Back => self.hop(-1),
            MouseButton::Forward => self.hop(1),
            _ => {}
        }
        self.paint();
    }
    fn word(&mut self, x: f32, y: f32) {
        let Some((i, n)) = self.caret(x, y) else { return };
        let Some(s) = self.tabs[self.cur].scene.clone() else { return };
        if let It::Text { text, .. } = &s.list.items[i] {
            let c: Vec<char> = text.chars().collect();
            let (mut a, mut b) = (n.min(c.len()), n.min(c.len()));
            while a > 0 && c[a - 1].is_alphanumeric() { a -= 1 }
            while b < c.len() && c[b].is_alphanumeric() { b += 1 }
            if a < b { self.tab().sel = Some([(i, a), (i, b)]) }
        }
    }
    fn drag_bar(&mut self, h: f32) {
        let Some(g) = self.bar else { return };
        let l = self.thumb(h).1;
        let y = self.mouse.1;
        let t = self.tab();
        let Some(s) = &t.scene else { return };
        let vh = h - TOP;
        let f = ((y - g - TOP) / (vh - l).max(1.0)).clamp(0.0, 1.0);
        t.to = f * (s.h - vh / t.zoom).max(0.0);
        t.y = t.to;
    }
    fn up(&mut self) {
        self.bar = None;
        let Some((p, moved)) = self.press.take() else { return };
        if !moved && self.tabs[self.cur].sel.is_none() {
            let n = self.hit(p.0, p.1);
            let (x, y) = self.spot(p.0, p.1, false);
            let c = self.cur;
            let new = self.mods.control_key() || self.mods.super_key();
            let live = self.tabs[c].scene.as_ref().is_some_and(|s| s.live & 1 != 0 || s.focus.is_some());
            if n.is_some() || live { self.send(c, Cmd::Click { node: n, x, y, new }) }
        }
        self.paint();
    }
    fn moved(&mut self) {
        let (x, y) = self.mouse;
        let (_, h) = self.size();
        if self.bar.is_some() { self.drag_bar(h) }
        if let Some((p, m)) = self.press {
            if m || (p.0 - x).hypot(p.1 - y) > 5.0 {
                if let (Some(a), Some(b)) = (self.caret(p.0, p.1), self.caret(x, y.max(TOP))) {
                    self.press = Some((p, true));
                    self.tab().sel = Some([a, b]);
                }
            }
        }
        let hot = self.hot.iter().rev().find(|q| q.0.has(x, y)).map(|q| q.1.clone());
        let c = match hot {
            Some(Act::Addr) => CursorIcon::Text,
            Some(_) => CursorIcon::Pointer,
            None if y > TOP => match self.hit(x, y) {
                Some(_) => CursorIcon::Pointer,
                None => {
                    let q = self.spot(x, y, false);
                    let over = self.tabs[self.cur].scene.as_ref().is_some_and(|s| s.list.items.iter().any(|i| matches!(i, It::Text { x, base, w, size, .. } if q.0 >= *x && q.0 <= x + w && q.1 > base - size && q.1 < base + size * 0.3)));
                    if over { CursorIcon::Text } else { CursorIcon::Default }
                }
            },
            None => CursorIcon::Default,
        };
        if let Some(w) = &self.win { w.set_cursor(c) }
        if y > TOP && self.hover.elapsed() > Duration::from_millis(30) && self.tabs[self.cur].scene.as_ref().is_some_and(|s| s.live & 2 != 0) {
            self.hover = Instant::now();
            let q = self.spot(x, y, false);
            self.send(self.cur, Cmd::Hover(q.0, q.1));
        }
        self.paint();
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Tab(i) => self.show(i),
            Act::Shut(i) => self.shut(i),
            Act::New => self.open(HOME, true, None),
            Act::Back => self.hop(-1),
            Act::Fwd => self.hop(1),
            Act::Reload => self.reload(),
            Act::Home => self.go(HOME),
            Act::Addr => {}
            Act::Star => {
                let (u, t) = (self.tabs[self.cur].url.clone(), self.tabs[self.cur].title.clone());
                if u.starts_with("http") { let on = self.s.mark(&u, &t); self.tell(if on { "Yer imlerine eklendi" } else { "Yer imi silindi" }) }
            }
            Act::Full => { let u = self.tabs[self.cur].url.clone(); if u.starts_with("http") && !full(&u) { self.tell("Açılamadı.") } }
            Act::Engine => self.swap(),
            Act::Hint(y) => {
                self.tab().offer = None;
                let c = self.cur;
                if y {
                    self.tabs[c].nav = Nav::Same;
                    if let Ok(u) = Url::parse(&self.tabs[c].url) { self.to_web(c, &u) }
                } else { self.send(c, Cmd::Settle) }
            }
            Act::Menu => {
                let (w, _) = self.size();
                let z = self.tabs[self.cur].zoom;
                self.menu = Some(Menu { at: (w - 250.0, TOP - 4.0), w: 240.0, top: 0, items: vec![
                    ("Yeni sekme".into(), Do::Act(Act::New)), ("Kapatılan sekmeyi aç".into(), Do::Reopen), ("Yer imleri".into(), Do::Own("kizil:yerimleri")), ("Geçmiş".into(), Do::Own("kizil:gecmis")), ("İndirilenler".into(), Do::Own("kizil:indirilenler")), ("Sayfada bul".into(), Do::Find), ("Varsayılan tarayıcıda aç".into(), Do::Act(Act::Full)),
                    ("Yakınlaştır".into(), Do::Zoom(z * 1.1)), (format!("Uzaklaştır  (şu an %{:.0})", z * 100.0), Do::Zoom(z / 1.1)), ("Ayarlar".into(), Do::Own("kizil:ayarlar")), (format!("{VERSION} hakkında"), Do::Own("kizil:hakkinda")),
                ] });
            }
            Act::Pick(i) => {
                let Some(m) = self.menu.take() else { return };
                let d = m.items.get(i).map_or(Do::None, |x| x.1.clone());
                self.run_do(d);
            }
            Act::Suggest(i) => if let Some((u, _)) = self.sugg.get(i).cloned() { self.go(&u) },
            Act::Yes => self.fetch(),
            Act::No => { self.asks.remove(0); }
            Act::FindUp => self.seek(-1),
            Act::FindDown => self.seek(1),
            Act::FindShut => self.find = None,
        }
        self.paint();
    }
    fn run_do(&mut self, d: Do) {
        match d {
            Do::Choose(n, v) => self.send(self.cur, Cmd::Choose(n, v)),
            Do::Open(u, new) => if new { self.open(&u, false, None) } else { self.go(&u) },
            Do::Copy(t) => { self.copy(t); self.tell("Kopyalandı") }
            Do::CopySel => { let t = self.selected(); self.copy(t) }
            Do::Act(a) => self.act(a),
            Do::Own(u) => if self.tabs[self.cur].own { self.go(u) } else { self.open(u, true, None) },
            Do::Zoom(z) => self.zoom(z),
            Do::Find => { self.keys(); self.find = Some((Edit::default(), 0)); self.addr = None }
            Do::Reopen => if let Some(u) = self.closed.pop() { self.open(&u, true, None) },
            Do::None => {}
        }
    }
    fn zoom(&mut self, z: f32) {
        let c = self.cur;
        let z = if (z - 1.0).abs() < 0.04 { 1.0 } else { z.clamp(0.4, 4.0) };
        let t = &mut self.tabs[c];
        // Okunan yer ekranda kalsın
        let f = t.scene.as_ref().map_or(0.0, |s| t.y / s.h.max(1.0));
        t.zoom = z;
        t.back_to = t.scene.as_ref().map(|s| f * s.h);
        if let Some(v) = &t.web { v.zoom(z) }
        self.measure(c);
        self.tell(format!("%{:.0}", z * 100.0));
    }
    fn seek(&mut self, d: isize) {
        let c = self.cur;
        let h = self.size().1;
        let Some((e, at)) = &mut self.find else { return };
        if let Some(v) = &self.tabs[c].web { if !e.t.is_empty() { v.find(&e.text(), d < 0) } return }
        let Some(s) = self.tabs[c].scene.clone() else { return };
        let l = finds(&s, &e.text());
        if l.is_empty() { *at = 0; return }
        *at = (*at as isize + d).rem_euclid(l.len() as isize) as usize;
        if let It::Text { base, .. } = &s.list.items[l[*at].0] {
            let t = &mut self.tabs[c];
            let vh = (h - TOP) / t.zoom;
            if *base < t.to + 60.0 || *base > t.to + vh - 40.0 { t.to = base - vh / 2.0 }
        }
    }
    fn suggest(&mut self) {
        self.pick = usize::MAX;
        self.sugg.clear();
        let Some(e) = &self.addr else { return };
        let q = e.text().to_lowercase();
        let own = self.tabs[self.cur].url.to_lowercase();
        if q.trim().is_empty() || q == own { return }
        let words: Vec<&str> = q.split_whitespace().collect();
        for (u, n) in self.s.list("marks").into_iter().chain(self.s.list("visits")) {
            let hay = format!("{} {}", u.to_lowercase(), n.to_lowercase());
            if words.iter().all(|w| hay.contains(w)) && !self.sugg.iter().any(|s| s.0 == u) {
                self.sugg.push((u, n));
                if self.sugg.len() == 6 { break }
            }
        }
    }

    // ---- klavye ----

    fn key(&mut self, k: &WKey, text: Option<&str>) {
        let ctrl = self.mods.control_key() && !self.mods.alt_key() || self.mods.super_key();
        let shift = self.mods.shift_key();
        let (_, h) = self.size();
        let named = match k {
            WKey::Named(n) => Some(*n),
            _ => None,
        };
        let c = self.cur;
        if let (WKey::Character(s), true) = (k, ctrl) {
            let l = s.to_lowercase();
            match l.as_str() {
                "t" if shift => return self.run_do(Do::Reopen),
                "t" => return self.open(HOME, true, None),
                "w" => return self.shut(c),
                "l" | "e" => { let u = self.tabs[c].url.clone(); self.addr = Some(Edit::new(if u.starts_with("kizil:") { "" } else { &u })); self.sugg.clear(); return self.paint() }
                "r" => return self.reload(),
                "f" => { self.run_do(Do::Find); return self.paint() }
                "d" => return self.act(Act::Star),
                "h" => { self.run_do(Do::Own("kizil:gecmis")); return }
                "j" => { self.run_do(Do::Own("kizil:indirilenler")); return }
                "b" => { self.run_do(Do::Own("kizil:yerimleri")); return }
                "+" | "=" => { let z = self.tabs[c].zoom * 1.1; return self.zoom(z) }
                "-" => { let z = self.tabs[c].zoom / 1.1; return self.zoom(z) }
                "0" => return self.zoom(1.0),
                "a" => {
                    if let Some(e) = self.addr.as_mut().or(self.find.as_mut().map(|f| &mut f.0)) { (e.from, e.at) = (0, e.t.len()) } else if let Some(s) = &self.tabs[c].scene {
                        let t: Vec<usize> = s.list.items.iter().enumerate().filter(|i| matches!(i.1, It::Text { .. })).map(|i| i.0).collect();
                        if let (Some(a), Some(b)) = (t.first(), t.last()) { self.tabs[c].sel = Some([(*a, 0), (*b, 1 << 20)]) }
                    }
                    return self.paint();
                }
                "c" | "x" => {
                    let t = match self.addr.as_mut().or(self.find.as_mut().map(|f| &mut f.0)) {
                        Some(e) => { let (a, b) = e.span(); let t: String = e.t[a..b].iter().collect(); if l == "x" { e.put("") } t }
                        None => self.selected(),
                    };
                    self.copy(t);
                    return self.paint();
                }
                "v" => {
                    let t = self.paste();
                    if let Some(e) = &mut self.addr { e.put(&t); self.suggest() } else if let Some((e, at)) = &mut self.find { e.put(&t); *at = 0 } else { self.send(c, Cmd::Text(t)) }
                    return self.paint();
                }
                n if n.len() == 1 && n.as_bytes()[0].is_ascii_digit() => { let i = (n.as_bytes()[0] - b'1') as usize; return self.show(if i >= 8 { self.tabs.len() - 1 } else { i.min(self.tabs.len() - 1) }) }
                _ => return,
            }
        }
        match named {
            Some(NamedKey::Tab) if ctrl => { let n = self.tabs.len(); return self.show((c + if shift { n - 1 } else { 1 }) % n) }
            Some(NamedKey::F5) => return self.reload(),
            Some(NamedKey::F4) if ctrl => return self.shut(c),
            Some(NamedKey::ArrowLeft) if self.mods.alt_key() => return self.hop(-1),
            Some(NamedKey::ArrowRight) if self.mods.alt_key() => return self.hop(1),
            Some(NamedKey::BrowserBack) => return self.hop(-1),
            Some(NamedKey::BrowserForward) => return self.hop(1),
            Some(NamedKey::F11) => { if let Some(w) = &self.win { w.set_fullscreen(if w.fullscreen().is_some() { None } else { Some(Fullscreen::Borderless(None)) }) } return }
            Some(NamedKey::Escape) => {
                if self.menu.take().is_some() || self.addr.take().is_some() || self.find.take().is_some() {
                    // Klavye web sayfasına geri döner
                    if let (None, None, Some(v)) = (&self.addr, &self.find, &self.tabs[c].web) { v.focus() }
                    return self.paint();
                }
                if self.tabs[c].load < 1.0 { self.send(c, Cmd::Stop) }
                self.send(c, Cmd::Key(Key::Esc));
                return;
            }
            _ => {}
        }
        let ed = match named {
            Some(NamedKey::Backspace) => Some(Key::Back), Some(NamedKey::Delete) => Some(Key::Del), Some(NamedKey::ArrowLeft) => Some(Key::Left), Some(NamedKey::ArrowRight) => Some(Key::Right), Some(NamedKey::ArrowUp) => Some(Key::Up), Some(NamedKey::ArrowDown) => Some(Key::Down),
            Some(NamedKey::Home) => Some(Key::Home), Some(NamedKey::End) => Some(Key::End), Some(NamedKey::Enter) => Some(Key::Enter), Some(NamedKey::Tab) => Some(if shift { Key::BackTab } else { Key::Tab }), _ => None,
        };
        let typed = text.filter(|t| !ctrl && !t.chars().any(char::is_control));
        let m = self.mods;
        if let Some(e) = &mut self.addr {
            match ed {
                Some(Key::Enter) => { let t = self.sugg.get(self.pick).map_or(e.text(), |s| s.0.clone()); if t.trim().is_empty() { self.addr = None } else { self.go(&t) } }
                Some(Key::Down | Key::Up) if !self.sugg.is_empty() => {
                    let n = self.sugg.len();
                    self.pick = if ed == Some(Key::Down) { if self.pick >= n - 1 && self.pick != usize::MAX { 0 } else { self.pick.wrapping_add(1) } } else if self.pick == 0 || self.pick >= n { n - 1 } else { self.pick - 1 };
                }
                Some(k) => if e.key(k, m) { self.suggest() },
                None => if let Some(t) = typed { e.put(t); self.suggest() },
            }
            return self.paint();
        }
        if let Some((e, at)) = &mut self.find {
            match ed {
                Some(Key::Enter) => self.seek(if shift { -1 } else { 1 }),
                Some(k) => if e.key(k, m) { *at = 0 },
                None => if let Some(t) = typed { e.put(t); *at = 0; self.seek(0) },
            }
            return self.paint();
        }
        let (focus, live) = self.tabs[c].scene.as_ref().map_or((false, false), |s| (s.focus.is_some(), s.live & 4 != 0));
        if focus || live {
            if let Some(k) = ed { self.send(c, Cmd::Key(k)) } else if let Some(t) = typed { self.send(c, Cmd::Text(t.into())) }
            if focus { return }
        }
        let t = &mut self.tabs[c];
        let page = (h - TOP) / t.zoom * 0.9;
        match named {
            Some(NamedKey::ArrowDown) => t.to += 70.0,
            Some(NamedKey::ArrowUp) => t.to -= 70.0,
            Some(NamedKey::ArrowLeft) => t.x -= 60.0,
            Some(NamedKey::ArrowRight) => t.x += 60.0,
            Some(NamedKey::PageDown) => t.to += page,
            Some(NamedKey::PageUp) => t.to -= page,
            Some(NamedKey::Space) => t.to += if shift { -page } else { page },
            Some(NamedKey::Home) => t.to = 0.0,
            Some(NamedKey::End) => t.to = f32::MAX / 4.0,
            _ => {}
        }
        t.to = t.to.max(0.0);
        self.paint();
    }
}

fn find_at(w: f32) -> R {
    R::new((w - 396.0).max(4.0), TOP + 10.0, 380.0, 44.0)
}
fn menu_at(m: &Menu, w: f32, h: f32) -> R {
    let (mw, mh) = (m.w.max(190.0), m.items.len().min(12) as f32 * 32.0 + 12.0);
    R::new(m.at.0.min(w - mw - 6.0).max(4.0), if m.at.1 + mh > h { (h - mh - 6.0).max(4.0) } else { m.at.1 }, mw, mh)
}
/// Aranan metnin geçtiği yerler: (öğe, ilk harf, harf sayısı)
fn finds(s: &Scene, q: &str) -> Vec<(usize, usize, usize)> {
    let low = |c: char| match c { 'İ' | 'I' | 'ı' => 'i', c => c.to_lowercase().next().unwrap_or(c) };
    let q: Vec<char> = q.chars().map(low).collect();
    let mut o = vec![];
    if q.is_empty() { return o }
    for (i, it) in s.list.items.iter().enumerate() {
        let It::Text { text, .. } = it else { continue };
        let t: Vec<char> = text.chars().map(low).collect();
        let mut a = 0;
        while a + q.len() <= t.len() {
            if t[a..a + q.len()] == q[..] { o.push((i, a, q.len())); a += q.len() } else { a += 1 }
            if o.len() >= 2000 { return o }
        }
    }
    o
}
/// Kare simgeyi küçültür (alan ortalaması)
fn shrink(p: &[[u8; 4]], n: u32, d: u32) -> Vec<[u8; 4]> {
    let mut o = Vec::with_capacity((d * d) as usize);
    for y in 0..d {
        for x in 0..d {
            let (x0, y0) = (x * n / d, y * n / d);
            let (x1, y1) = (((x + 1) * n).div_ceil(d).max(x0 + 1).min(n), ((y + 1) * n).div_ceil(d).max(y0 + 1).min(n));
            let (mut s, mut a, mut c) = ([0u32; 3], 0u32, 0u32);
            for v in y0..y1 { for u in x0..x1 {
                if let Some(q) = p.get((v * n + u) as usize) { for i in 0..3 { s[i] += q[i] as u32 * q[3] as u32 } a += q[3] as u32; c += 1 }
            } }
            o.push(if a == 0 { [0; 4] } else { [(s[0] / a) as u8, (s[1] / a) as u8, (s[2] / a) as u8, (a / c.max(1)) as u8] });
        }
    }
    o
}

impl ApplicationHandler<Msg> for App {
    fn resumed(&mut self, ev: &ActiveEventLoop) {
        if self.win.is_some() { return }
        let icon = paint::decode(own::LOGO.as_bytes(), 64, 64, &self.ctx.fonts.db).and_then(|p| Icon::from_rgba(p.into_flattened(), 64, 64).ok());
        let a = Window::default_attributes().with_title(VERSION).with_inner_size(winit::dpi::LogicalSize::new(1240.0, 800.0)).with_min_inner_size(winit::dpi::LogicalSize::new(480.0, 320.0)).with_theme(Some(Theme::Dark)).with_window_icon(icon);
        #[cfg(target_os = "linux")]
        let a = winit::platform::x11::WindowAttributesExtX11::with_name(a, "kizil", "kizil");
        let w = match ev.create_window(a) { Ok(w) => w, Err(e) => { store::log(&format!("pencere açılamadı: {e}")); return ev.exit() } };
        let w = Rc::new(w);
        w.set_ime_allowed(true);
        self.k = w.scale_factor() as f32;
        self.surf = softbuffer::Context::new(w.clone()).ok().and_then(|c| softbuffer::Surface::new(&c, w.clone()).ok());
        self.win = Some(w);
        let old = if self.s.on("restore", true) { self.s.list("tabs") } else { vec![] };
        for (u, t) in old.into_iter().take(60) {
            // Önceki sekmeler uyur hâlde gelir; tıklanınca yüklenir
            let id = self.next;
            self.next += 1;
            self.tabs.push(Tab::new(id, &u, &t));
        }
        self.cur = usize::MAX;
        let e = self.s.str("search", "ddg");
        let first = self.first.take().filter(|u| u.starts_with("http")).map_or(HOME.to_string(), |u| go_to(&u, &e));
        self.open(&first, true, None);
    }
    fn user_event(&mut self, _: &ActiveEventLoop, m: Msg) {
        match m {
            Msg::Page(id, e) => self.event(id, e),
            Msg::Web(id, e) => self.web_event(id, e),
            Msg::Down(i, n, t) => { if let Some(d) = self.downs.get_mut(i) { d.got = n; if t > 0 { d.size = t } } self.paint() }
            Msg::Saved(i, r) => {
                let Some(d) = self.downs.get_mut(i) else { return };
                let t = match &r { Ok(_) => format!("{} indirildi", d.name), Err(e) => format!("İndirilemedi: {e}") };
                d.end = Some(r);
                self.tell(t);
            }
            Msg::Ready => {}
            Msg::Again(u) => {
                if u.starts_with("http") { let u = go_to(&u, "ddg"); self.open(&u, true, None) }
                if let Some(w) = &self.win { w.set_minimized(false); w.focus_window() }
            }
        }
    }
    fn window_event(&mut self, ev: &ActiveEventLoop, id: WindowId, e: WindowEvent) {
        if let Some(p) = self.pop.as_mut().filter(|p| p.win.id() == id) {
            // Küçük penceredeki fare, ana penceredeki yerine çevrilir
            let at = p.at;
            match e {
                WindowEvent::CursorMoved { position, .. } => { p.over = true; self.mouse = (at.x + position.x as f32 / self.k, at.y + position.y as f32 / self.k); return self.paint() }
                // Pencereler arası geçişte "ayrıldı" iletisi, yeni yerden sonra gelebilir
                WindowEvent::CursorLeft { .. } => { if std::mem::take(&mut p.over) { self.left = self.mouse; self.mouse = (-1.0, -1.0); self.paint() } return }
                WindowEvent::Focused(on) => { if on { self.lost = None } else if p.key { self.lost = Some(Instant::now()) } p.key = on; return }
                WindowEvent::RedrawRequested => return self.paint(),
                WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. } | WindowEvent::KeyboardInput { .. } | WindowEvent::ModifiersChanged(_) | WindowEvent::Ime(_) => self.lost = None,
                _ => return,
            }
        }
        match e {
            WindowEvent::CloseRequested => { self.keep(); ev.exit() }
            WindowEvent::RedrawRequested => self.draw(ev),
            WindowEvent::Resized(_) => { if !self.tabs.is_empty() { self.measure(self.cur.min(self.tabs.len() - 1)); self.place() } self.paint() }
            // Klavye sayfaya geçti: açık adres kutusu ve menü kapanır
            WindowEvent::Focused(false) => self.lost = Some(Instant::now()),
            WindowEvent::Focused(true) => {
                self.lost = None;
                // Araç çubuğunda yazılmıyorsa klavye sayfanındır (başka programdan dönünce de)
                if let (None, None, None, Some(v)) = (&self.addr, &self.menu, &self.find, self.tabs.get(self.cur).and_then(|t| t.web.as_ref())) { v.focus() }
            }
            WindowEvent::Moved(_) if self.pop.as_ref().is_some_and(|p| p.on) => { self.menu = None; if let Some(p) = &mut self.pop { p.at.w = 0.0 } self.paint() }
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => { self.k = scale_factor as f32; self.icons.clear(); if !self.tabs.is_empty() { self.measure(self.cur); self.place() } self.paint() }
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::CursorMoved { position, .. } => { if let Some(p) = &mut self.pop { p.over = false } self.mouse = (position.x as f32 / self.k, position.y as f32 / self.k); self.moved() }
            WindowEvent::CursorLeft { .. } => if !self.pop.as_ref().is_some_and(|p| p.on && p.over) { self.left = self.mouse; self.mouse = (-1.0, -1.0); self.paint() },
            // Fare çıktığı noktadan geri girerse Windows yeni konum bildirmez
            WindowEvent::CursorEntered { .. } if self.mouse.0 < 0.0 => self.mouse = self.left,
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => self.down(button),
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => self.up(),
            WindowEvent::MouseWheel { delta, .. } => {
                let (dx, dy) = match delta { MouseScrollDelta::LineDelta(x, y) => (x * 60.0, y * 110.0), MouseScrollDelta::PixelDelta(p) => (p.x as f32 / self.k, p.y as f32 / self.k) };
                if let Some(m) = &mut self.menu {
                    let max = m.items.len().saturating_sub(12);
                    m.top = if dy < 0.0 { (m.top + 1).min(max) } else { m.top.saturating_sub(1) };
                } else if self.mods.control_key() {
                    let z = self.tabs[self.cur].zoom * if dy > 0.0 { 1.1 } else { 1.0 / 1.1 };
                    self.zoom(z);
                } else {
                    let side = self.mods.shift_key();
                    let t = self.tab();
                    if side { t.x -= dy / t.zoom } else { t.to = (t.to - dy / t.zoom).max(0.0); t.x -= dx / t.zoom }
                }
                self.paint();
            }
            // Yapay basış: odak gelirken basılı duran tuş (Ctrl+L'nin L'si gibi); yazı değildir
            WindowEvent::KeyboardInput { event, is_synthetic: false, .. } if event.state == ElementState::Pressed => self.key(&event.logical_key, event.text.as_deref()),
            WindowEvent::Ime(Ime::Commit(t)) => {
                if let Some(e) = &mut self.addr { e.put(&t); self.suggest() } else if let Some((e, _)) = &mut self.find { e.put(&t) } else { self.send(self.cur, Cmd::Text(t)) }
                self.paint();
            }
            _ => {}
        }
    }
    fn about_to_wait(&mut self, ev: &ActiveEventLoop) {
        if self.dirty.is_some_and(|d| d <= Instant::now()) { self.keep() }
        if self.lost.is_some_and(|t| t.elapsed() > Duration::from_millis(180)) {
            self.lost = None;
            if self.tabs.get(self.cur).is_some_and(|t| t.web.is_some()) { (self.addr, self.menu) = (None, None); self.paint() }
        }
        web::pump();
        if cfg!(target_os = "linux") && self.tabs.iter().any(|t| t.web.is_some()) {
            // Görünüm açıkken GTK olayları sık sık işlenir
            ev.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(8)));
            if self.live || self.say.is_some() { self.paint() }
            return;
        }
        {
        // Hareket yokken işlemci hiç kullanılmaz
        if self.live {
            self.paint();
            ev.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(8)));
        } else if let Some((_, t)) = &self.say {
            let end = *t + Duration::from_millis(3150);
            if end <= Instant::now() { self.paint(); ev.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(16))) } else { ev.set_control_flow(ControlFlow::WaitUntil(end)) }
        } else {
            let t = [self.dirty, self.lost.map(|t| t + Duration::from_millis(190))].into_iter().flatten().min();
            ev.set_control_flow(t.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
        }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn address() {
        for (t, w) in [("ornek.com", "https://ornek.com/"), ("ornek.com/a b", "https://html.duckduckgo.com/html/?q=ornek.com%2Fa+b"), ("192.168.1.1", "http://192.168.1.1/"), ("localhost:8080/x", "http://localhost:8080/x"), ("kedi", "https://html.duckduckgo.com/html/?q=kedi"), ("javascript:alert(1)", "https://html.duckduckgo.com/html/?q=javascript%3Aalert%281%29"), ("file:///etc/passwd", "https://html.duckduckgo.com/html/?q=file%3A%2F%2F%2Fetc%2Fpasswd"), ("3.14", "https://html.duckduckgo.com/html/?q=3.14"), ("http://a.com", "http://a.com/"), ("a@b.com", "https://html.duckduckgo.com/html/?q=a%40b.com")] {
            assert_eq!(go_to(t, ""), w, "{t}");
        }
        assert!(risky("a.EXE") && !risky("a.pdf"));
    }
    #[test]
    fn edit() {
        let m = ModifiersState::empty();
        let mut e = Edit::new("çok güzel");
        e.put("a");
        assert_eq!(e.text(), "a");
        e.put("bir iki");
        e.key(Key::Back, ModifiersState::CONTROL);
        assert_eq!(e.text(), "abir ");
        e.key(Key::Home, m);
        e.key(Key::Del, m);
        e.key(Key::Right, ModifiersState::SHIFT);
        e.put("Ş");
        assert_eq!(e.text(), "Şir ");
    }
}
