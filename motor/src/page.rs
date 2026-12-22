// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Sekme işçisi. Her sekmenin sayfası kendi iş parçacığında okunur, yerleştirilir ve çizim listesine çevrilir.
//! Bir sayfa çökerse ya da takılırsa pencere ve öteki sekmeler etkilenmez.
use crate::{
    css::{self, Env, Media, Rgba, Sheet},
    dom::{Dom, Id},
    html,
    layout::{option_value, Layouter, Natural},
    net::{self, Kind, Net, Req, Resp},
    paint::{self, Builder, It, List, Pics, R},
    style::{self, Cascade},
    text::{Fonts, Shaper},
};
use std::{
    collections::{HashMap, HashSet},
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use url::Url;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Key { Back, Del, Left, Right, Up, Down, Home, End, Enter, Tab, BackTab, Esc }

pub enum Cmd {
    Go(Req),
    /// Programın kendi sayfası
    Own(Url, String),
    /// Görünen alan (css pikseli) ve ekran ölçeği
    Size(f32, f32, f32),
    /// Kaydırma yeri; yalnızca yakındaki resimler açık tutulur
    View(f32),
    Click { node: Id, x: f32, new: bool },
    Key(Key),
    Text(String),
    Choose(Id, String),
    Dark(bool),
    Show(bool),
    Stop,
    #[cfg(test)]
    Boom,
    Net(u64, What),
}
pub enum What {
    Page(Result<Resp, String>, Url),
    Css(usize, Option<String>),
    Img(Arc<str>, Option<(Arc<Vec<u8>>, Natural)>),
    Pic((Arc<str>, u32, u32), Option<Vec<[u8; 4]>>),
    Icon(Vec<[u8; 4]>),
}

pub enum Ev {
    Commit { url: Url, own: bool },
    Title(String),
    Icon(Vec<[u8; 4]>),
    Progress(f32),
    Scene(Arc<Scene>),
    Scroll(f32),
    Error(Url, String),
    File { name: String, size: u64, req: Req },
    Menu { node: Id, at: R, opts: Vec<(String, String)> },
    Open(Req, bool),
    /// kizil: adresi
    Own(Url, bool),
    Say(String),
    Crash,
}

pub struct Scene {
    pub list: List,
    pub pics: Pics,
    pub links: HashMap<Id, String>,
    pub h: f32,
    pub w: f32,
    pub k: f32,
    pub back: Rgba,
    pub focus: Option<Id>,
    /// Sayfa neredeyse boş ve betik istiyor
    pub wants_js: bool,
    /// Şifresiz bağlantıda parola kutusu var
    pub risky: bool,
}

pub const ICON: u32 = 32;

pub struct Ctx {
    pub net: Arc<Net>,
    pub fonts: Arc<Fonts>,
    pub rt: tokio::runtime::Handle,
}

pub fn start(ctx: Arc<Ctx>, dark: bool, out: impl Fn(Ev) + Send + Clone + 'static) -> Sender<Cmd> {
    let (tx, rx) = channel();
    let back = tx.clone();
    let spawn = std::thread::Builder::new().name("sekme".into()).stack_size(64 << 20).spawn(move || {
        let mut size = (1000.0, 700.0, 1.0);
        let mut dark = dark;
        loop {
            let mut p = Page::new(ctx.clone(), back.clone(), Box::new(out.clone()), dark);
            (p.vw, p.vh, p.k) = size;
            let r = catch_unwind(AssertUnwindSafe(|| p.run(&rx)));
            (size, dark) = ((p.vw, p.vh, p.k), p.dark);
            // Yarım kalmış sayfa bırakılırken yeni bir hata çıkmasın
            let _ = catch_unwind(AssertUnwindSafe(move || drop(p)));
            match r {
                Ok(()) => return,
                Err(_) => out(Ev::Crash),
            }
        }
    });
    drop(spawn);
    tx
}

struct Page {
    ctx: Arc<Ctx>,
    tx: Sender<Cmd>,
    out: Box<dyn Fn(Ev) + Send>,
    sh: Shaper,
    gen: u64,
    url: Url,
    own: bool,
    dom: Option<Dom>,
    css: Vec<Option<Sheet>>,
    imports: usize,
    sheets_left: usize,
    css_until: Instant,
    sizes: HashMap<Arc<str>, Natural>,
    bytes: HashMap<Arc<str>, Arc<Vec<u8>>>,
    asked: HashSet<Arc<str>>,
    busy: usize,
    total: usize,
    pics: Pics,
    decoding: HashSet<(Arc<str>, u32, u32)>,
    values: HashMap<Id, String>,
    focus: Option<(Id, usize)>,
    vw: f32,
    vh: f32,
    k: f32,
    y: f32,
    dark: bool,
    shown: bool,
    cascade: Option<Cascade>,
    due: Option<Instant>,
    /// Yalnızca resimler değiştiyse yerleşim yeniden yapılmaz
    last: Option<(Vec<(R, Arc<str>)>, Arc<Scene>)>,
    refresh: u32,
    tr: bool,
}

impl Page {
    fn new(ctx: Arc<Ctx>, tx: Sender<Cmd>, out: Box<dyn Fn(Ev) + Send>, dark: bool) -> Self {
        let sh = Shaper::new(ctx.fonts.clone());
        Self { ctx, tx, out, sh, gen: 0, url: Url::parse("about:blank").expect("adres"), own: false, dom: None, css: vec![], imports: 0, sheets_left: 0, css_until: Instant::now(), sizes: HashMap::new(), bytes: HashMap::new(), asked: HashSet::new(), busy: 0, total: 0, pics: HashMap::new(), decoding: HashSet::new(), values: HashMap::new(), focus: None, vw: 1000.0, vh: 700.0, k: 1.0, y: 0.0, dark, shown: true, cascade: None, due: None, last: None, refresh: 0, tr: true }
    }

    fn run(&mut self, rx: &Receiver<Cmd>) {
        loop {
            let c = match self.due {
                None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
                Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
            };
            match c {
                Ok(c) => self.cmd(c),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            if self.due.is_some_and(|t| t <= Instant::now()) {
                self.due = None;
                if self.sheets_left == 0 || self.css_until <= Instant::now() {
                    self.show();
                } else {
                    self.due = Some(self.css_until);
                }
            }
        }
    }
    fn soon(&mut self, ms: u64) {
        let t = Instant::now() + Duration::from_millis(ms);
        self.due = Some(self.due.map_or(t, |d| d.min(t)));
    }

    fn cmd(&mut self, c: Cmd) {
        match c {
            Cmd::Go(r) => {
                self.gen += 1;
                self.refresh = 0;
                self.load(r);
            }
            Cmd::Own(u, h) => {
                self.gen += 1;
                self.open(u, &h, true);
            }
            Cmd::Size(w, h, k) => {
                if (w, h, k) != (self.vw, self.vh, self.k) {
                    (self.vw, self.vh, self.k) = (w, h, k);
                    self.cascade = None;
                    self.soon(0);
                }
            }
            Cmd::View(y) => {
                self.y = y;
                self.pictures();
            }
            Cmd::Show(b) => {
                self.shown = b;
                if b { self.soon(0) } else {
                    // Arka plandaki sekme çizilmiş hiçbir şey tutmaz
                    self.pics = HashMap::new();
                    self.last = None;
                    self.cascade = None;
                    self.sh = Shaper::new(self.ctx.fonts.clone());
                }
            }
            Cmd::Dark(d) => {
                if d != self.dark {
                    // Ortam sorguları yeniden değerlendirilsin
                    self.dark = d;
                    self.cascade = None;
                    self.soon(0);
                }
            }
            Cmd::Stop => {
                self.gen += 1;
                (self.busy, self.sheets_left) = (0, 0);
                (self.out)(Ev::Progress(1.0));
                self.soon(0);
            }
            Cmd::Click { node, x, new } => self.click(node, x, new),
            Cmd::Key(k) => self.key(k),
            Cmd::Text(t) => self.type_in(&t),
            Cmd::Choose(n, v) => {
                self.values.insert(n, v);
                self.soon(0);
            }
            #[cfg(test)]
            Cmd::Boom => panic!("deneme"),
            Cmd::Net(g, w) if g == self.gen => self.got(w),
            Cmd::Net(..) => {}
        }
    }

    fn task(&self, f: impl std::future::Future<Output = What> + Send + 'static) {
        let (tx, g) = (self.tx.clone(), self.gen);
        self.ctx.rt.spawn(async move { let _ = tx.send(Cmd::Net(g, f.await)); });
    }
    fn load(&mut self, r: Req) {
        (self.out)(Ev::Progress(0.1));
        let n = self.ctx.net.clone();
        let from = r.url.clone();
        self.task(async move { What::Page(n.get(r).await, from) });
    }
    fn progress(&self) {
        let left = self.busy + self.sheets_left;
        (self.out)(Ev::Progress(if left == 0 { 1.0 } else { 0.4 + 0.55 * (1.0 - left as f32 / self.total.max(1) as f32).max(0.0) }));
    }

    fn got(&mut self, w: What) {
        match w {
            What::Page(Err(e), u) => (self.out)(Ev::Error(u, e)),
            What::Page(Ok(r), _) => self.page(r),
            What::Css(slot, t) => {
                self.sheets_left = self.sheets_left.saturating_sub(1);
                if let Some(t) = t {
                    self.sheet(slot, &t);
                }
                self.cascade = None;
                self.progress();
                self.soon(if self.sheets_left == 0 { 0 } else { 80 });
            }
            What::Img(k, d) => {
                self.busy = self.busy.saturating_sub(1);
                let n = match d {
                    Some((b, n)) => { self.bytes.insert(k.clone(), b); n }
                    None => Natural { w: 0.0, h: 0.0 },
                };
                self.sizes.insert(k, n);
                self.progress();
                self.soon(if self.busy == 0 { 0 } else { 120 });
            }
            What::Pic(k, d) => {
                self.decoding.remove(&k);
                if let (Some(d), true) = (d, self.shown) {
                    self.pics.insert(k, Arc::new(d));
                    if self.decoding.is_empty() { self.send() } else if self.pics.len() % 6 == 0 { self.send() }
                }
            }
            What::Icon(p) => (self.out)(Ev::Icon(p)),
        }
    }

    fn page(&mut self, r: Resp) {
        if let Some((name, size)) = r.file {
            (self.out)(Ev::Progress(1.0));
            (self.out)(Ev::File { name, size, req: Req { url: r.url, kind: Kind::Page, body: None, from: None } });
            return;
        }
        let mime = r.mime();
        let text = |b: &[u8]| decode_text(b, r.head.get("content-type").map(String::as_str).unwrap_or(""));
        let src = if mime.starts_with("image/") || mime.is_empty() && image::guess_format(&r.body).is_ok() {
            format!("<title>{0}</title><body style=\"margin:0;background:#0e0e12;display:flex;align-items:center;justify-content:center;min-height:100vh\"><img src=\"{0}\" style=\"max-width:100%\">", html_escape(r.url.as_str()))
        } else if mime.starts_with("text/") && mime != "text/html" || mime.contains("json") || mime.contains("javascript") {
            format!("<pre style=\"white-space:pre-wrap;overflow-wrap:break-word\">{}</pre>", html_escape(&text(&r.body)))
        } else {
            text(&r.body)
        };
        self.open(r.url, &src, false);
    }

    fn open(&mut self, url: Url, src: &str, own: bool) {
        // Betikler çalıştırılmaz; <noscript> içeriği gösterilir
        let dom = html::parse(src, false);
        self.sizes = HashMap::new();
        self.bytes = HashMap::new();
        self.pics = HashMap::new();
        self.asked = HashSet::new();
        self.decoding = HashSet::new();
        self.values = HashMap::new();
        self.css = vec![];
        (self.imports, self.sheets_left, self.busy, self.total) = (0, 0, 0, 0);
        (self.focus, self.cascade, self.last) = (None, None, None);
        self.y = 0.0;
        self.own = own;
        self.url = dom.find("base").and_then(|b| dom.attr(b, "href")).and_then(|h| url.join(h).ok()).filter(|b| !own && matches!(b.scheme(), "http" | "https") && url.scheme().starts_with("http")).unwrap_or(url.clone());
        let page = url.clone();
        (self.out)(Ev::Commit { url, own });
        let title = dom.find("title").map(|t| dom.text(t).split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).unwrap_or_else(|| page.host_str().unwrap_or("Kızıl").to_string());
        (self.out)(Ev::Title(title.chars().filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(200).collect()));
        self.tr = dom.elem_kids(0).next().and_then(|h| dom.attr(h, "lang")).is_some_and(|l| l.to_ascii_lowercase().starts_with("tr"));
        let (mut links, mut inline, mut icon, mut go) = (vec![], vec![], None, None);
        dom.walk(0, &mut |d, n| {
            match d.tag(n) {
                "style" => { inline.push((links.len() + inline.len(), d.text(n), d.attr(n, "media").unwrap_or("").to_string())) }
                "link" => {
                    let rel = d.attr(n, "rel").unwrap_or("").to_ascii_lowercase();
                    let href = d.attr(n, "href").unwrap_or("");
                    if rel.split_whitespace().any(|r| r == "stylesheet") && !rel.contains("alternate") && !href.is_empty() && links.len() < 60 {
                        links.push((links.len() + inline.len(), href.to_string(), d.attr(n, "media").unwrap_or("").to_string()));
                    } else if rel.split_whitespace().any(|r| r == "icon") && !href.is_empty() {
                        icon = Some(href.to_string());
                    }
                }
                "meta" if d.attr(n, "http-equiv").is_some_and(|h| h.eq_ignore_ascii_case("refresh")) => {
                    let c = d.attr(n, "content").unwrap_or("");
                    let (s, u) = c.split_once([';', ',']).unwrap_or((c, ""));
                    let u = u.trim();
                    let u = if u.to_ascii_lowercase().starts_with("url") { u[3..].trim_start().trim_start_matches('=').trim().trim_matches(['"', '\'']) } else { u };
                    if s.trim().parse::<f32>().is_ok_and(|s| s <= 5.0) && !u.is_empty() {
                        go = Some(u.to_string());
                    }
                }
                _ => {}
            }
            true
        });
        self.dom = Some(dom);
        self.css.resize_with(links.len() + inline.len(), || None);
        // Kendi kendini yenileyen sayfa en çok beş kez izlenir
        if let Some(u) = go.filter(|_| !own && self.refresh < 5).and_then(|u| self.url.join(&u).ok()).filter(|u| u.scheme().starts_with("http") && (!net::is_local(u) || net::is_local(&self.url))) {
            self.refresh += 1;
            self.load(Req { url: u, kind: Kind::Page, body: None, from: Some(self.url.clone()) });
            return;
        }
        for (i, t, m) in inline {
            if css::media(&m, self.media()) {
                self.sheet(i, &t);
            }
        }
        for (i, h, m) in links {
            if css::media(&m, self.media()) {
                self.fetch_css(i, &h);
            }
        }
        if !own && page.scheme().starts_with("http") {
            if let Some(u) = page.join(icon.as_deref().unwrap_or("/favicon.ico")).ok().filter(|u| u.scheme().starts_with("http")) {
                let (n, db) = (self.ctx.net.clone(), self.ctx.fonts.db.clone());
                self.task(async move {
                    let r = n.get(Req { url: u, kind: Kind::Image, body: None, from: Some(page) }).await;
                    let p = match r {
                        Ok(r) if r.status == 200 && r.body.len() < 1 << 20 => tokio::task::spawn_blocking(move || paint::decode(&r.body, ICON, ICON, &db)).await.ok().flatten(),
                        _ => None,
                    };
                    What::Icon(p.unwrap_or_default())
                });
            }
        }
        self.css_until = Instant::now() + Duration::from_millis(2500);
        self.progress();
        self.due = None;
        self.soon(0);
    }

    fn media(&self) -> Media {
        Media { w: self.vw, h: self.vh, dark: self.dark || self.own }
    }
    fn sheet(&mut self, slot: usize, t: &str) {
        let mut s = Sheet::default();
        css::sheet(t, self.media(), &mut s);
        let imports = std::mem::take(&mut s.imports);
        if let Some(x) = self.css.get_mut(slot) {
            // İçe aktarılan sayfa, aktaran kuraldan önce gelir
            match x { Some(old) => old.rules.append(&mut s.rules), None => *x = Some(s) }
        }
        for u in imports {
            if self.imports < 20 {
                self.imports += 1;
                self.css.insert(slot, None);
                self.fetch_css(slot, &u);
            }
        }
    }
    fn fetch_css(&mut self, slot: usize, href: &str) {
        let Ok(u) = self.url.join(href.trim()) else { return };
        let (n, from) = (self.ctx.net.clone(), self.url.clone());
        self.sheets_left += 1;
        self.total += 1;
        let base = u.clone();
        self.task(async move {
            let r = n.get(Req { url: u, kind: Kind::Style, body: None, from: Some(from) }).await;
            // Biçim dosyası gibi istenen ama öyle olmayan yanıt kullanılmaz
            What::Css(slot, r.ok().filter(|r| r.status == 200 && !r.mime().contains("html") && !r.mime().contains("json")).map(|r| absolute(&decode_text(&r.body, r.head.get("content-type").map(String::as_str).unwrap_or("")), &base)))
        });
    }

    // ---- yerleşim ve çizim listesi ----

    fn show(&mut self) {
        let Some(dom) = self.dom.take() else { return };
        if !self.shown {
            self.dom = Some(dom);
            return;
        }
        let env = Env { rem: 16.0, vw: self.vw, vh: self.vh };
        if self.cascade.is_none() {
            let ua = style::ua();
            let mut v = vec![(0u8, &ua)];
            v.extend(self.css.iter().flatten().map(|s| (1, s)));
            let mut c = Cascade::new(&v, env);
            c.dark = self.dark && !self.own;
            self.cascade = Some(c);
        }
        let base = self.url.clone();
        let own = self.own;
        let key = move |s: &str| -> Arc<str> {
            let s = s.trim();
            if s.starts_with("data:") || s.starts_with("svg:") { return s.into() }
            // İnternet sayfası programın iç adreslerini ya da dosyaları isteyemez
            base.join(s).ok().filter(|u| u.scheme().starts_with("http") && !own).map_or("".into(), |u| u.as_str().into())
        };
        self.sizes.entry("".into()).or_insert(Natural { w: 0.0, h: 0.0 });
        let Some(css) = self.cascade.as_ref() else { return };
        let mut l = Layouter { dom: &dom, css, sh: &mut self.sh, env, images: &self.sizes, key: &key, values: &self.values, dark: self.dark || own, dark_page: false, budget: 400_000, work: 2_000_000, tr: self.tr, wanted: vec![] };
        let mut b = l.tree();
        let env = l.env;
        let h = l.page(&mut b);
        let dark_page = l.dark_page;
        let mut want = l.wanted;
        let (list, w2) = Builder::new(&dom, &mut self.sh, env, self.focus, &self.values, &self.sizes, &key).run(&b);
        drop(b);
        want.extend(w2);
        let mut links = HashMap::new();
        for (_, n, _) in &list.hits {
            if let (false, "a", Some(h)) = (links.contains_key(n), dom.tag(*n), dom.attr(*n, "href")) {
                links.insert(*n, self.resolve(h).map_or(String::new(), |u| u.to_string()));
            }
        }
        let texts: usize = list.items.iter().map(|i| if let It::Text { text, .. } = i { text.len() } else { 0 }).sum();
        let mut w = self.vw;
        for i in &list.items {
            if let It::Text { x, w: tw, .. } = i {
                w = w.max(x + tw.min(4000.0));
            }
        }
        let has = |t: &str, f: &dyn Fn(Id) -> bool| { let mut hit = false; dom.walk(0, &mut |d, n| { hit |= d.tag(n) == t && f(n); !hit }); hit };
        let wants_js = !own && texts < 250 && self.busy == 0 && list.items.len() < 60 && has("script", &|_| true);
        let risky = !own && self.url.scheme() == "http" && !net::is_local(&self.url) && has("input", &|n| dom.attr(n, "type").is_some_and(|t| t.eq_ignore_ascii_case("password")));
        let back = list.canvas.unwrap_or(if dark_page { Rgba(28, 28, 32, 255) } else { Rgba(255, 255, 255, 255) });
        // Resimlerin ekrandaki yerleri: yakın olanlar açılır
        let spots: Vec<(R, Arc<str>)> = list.items.iter().chain(&list.fixed).filter_map(|i| if let It::Img(r, k, ..) = i { Some((*r, k.clone())) } else { None }).collect();
        self.dom = Some(dom);
        let scene = Scene { list, pics: HashMap::new(), links, h, w: if w > self.vw + 8.0 { w.min(20_000.0) + 8.0 } else { self.vw }, k: self.k, back, focus: self.focus.map(|f| f.0), wants_js, risky };
        self.last = Some((spots, Arc::new(scene)));
        for k in want {
            self.want(k);
        }
        self.pictures();
        self.send();
    }
    fn send(&mut self) {
        let Some((spots, s)) = self.last.take() else { return };
        // Çizim listesi paylaşılır, yalnızca resim tablosu yenilenir
        let s = match Arc::try_unwrap(s) {
            Ok(mut s) => { s.pics = self.pics.clone(); s }
            Err(s) => Scene { list: List { items: s.list.items.clone(), fixed: s.list.fixed.clone(), hits: s.list.hits.clone(), canvas: s.list.canvas, anchors: s.list.anchors.clone() }, pics: self.pics.clone(), links: s.links.clone(), ..*s },
        };
        let s = Arc::new(s);
        (self.out)(Ev::Scene(s.clone()));
        self.last = Some((spots, s));
    }
    fn want(&mut self, k: Arc<str>) {
        if k.is_empty() || !self.asked.insert(k.clone()) || self.asked.len() > 800 {
            return;
        }
        self.busy += 1;
        self.total += 1;
        let (n, from, db) = (self.ctx.net.clone(), self.url.clone(), self.ctx.fonts.db.clone());
        self.task(async move {
            let b = if let Some(s) = k.strip_prefix("svg:") {
                Some(s.as_bytes().to_vec())
            } else if k.starts_with("data:") {
                data_url(&k)
            } else if let Ok(url) = Url::parse(&k) {
                n.get(Req { url, kind: Kind::Image, body: None, from: Some(from) }).await.ok().filter(|r| r.status == 200).map(|r| r.body)
            } else {
                None
            };
            let d = match b {
                Some(b) => tokio::task::spawn_blocking(move || paint::natural(&b, &db).map(|n| (Arc::new(b), n))).await.ok().flatten(),
                None => None,
            };
            What::Img(k, d)
        });
    }
    /// Görünen yerin yakınındaki resimleri ekran boyutunda açar, uzaktakileri bırakır.
    fn pictures(&mut self) {
        let Some((spots, _)) = &self.last else { return };
        let (lo, hi) = (self.y - 1.5 * self.vh, self.y + 2.5 * self.vh);
        let mut near = HashSet::new();
        for (r, k) in spots {
            if r.y + r.h > lo && r.y < hi && r.w > 0.5 && r.h > 0.5 {
                let (w, h) = paint::pixels(&R::new(0.0, 0.0, r.w * self.k, r.h * self.k));
                if w as u64 * h as u64 <= 24_000_000 {
                    near.insert((k.clone(), w, h));
                }
            }
        }
        if self.pics.values().map(|v| v.len()).sum::<usize>() > 6_000_000 {
            self.pics.retain(|k, _| near.contains(k));
        }
        for k in near {
            if self.pics.contains_key(&k) || self.decoding.contains(&k) {
                continue;
            }
            let Some(b) = self.bytes.get(&k.0).cloned() else { continue };
            self.decoding.insert(k.clone());
            let db = self.ctx.fonts.db.clone();
            self.task(async move {
                let (w, h) = (k.1, k.2);
                What::Pic(k, tokio::task::spawn_blocking(move || paint::decode(&b, w, h, &db)).await.ok().flatten())
            });
        }
    }

    // ---- etkileşim ----

    fn resolve(&self, h: &str) -> Option<Url> {
        let h = h.trim();
        if self.own {
            return Url::parse(h).ok();
        }
        self.url.join(h).ok().filter(|u| matches!(u.scheme(), "http" | "https"))
    }
    fn attr(&self, n: Id, a: &str) -> Option<String> {
        self.dom.as_ref()?.attr(n, a).map(String::from)
    }
    fn tag(&self, n: Id) -> String {
        self.dom.as_ref().map(|d| d.tag(n).to_string()).unwrap_or_default()
    }
    fn kind(&self, n: Id) -> String {
        self.attr(n, "type").unwrap_or_default().to_ascii_lowercase()
    }
    fn editable(&self, n: Id) -> bool {
        match self.tag(n).as_str() {
            "textarea" => true,
            "input" => !matches!(self.kind(n).as_str(), "submit" | "button" | "reset" | "checkbox" | "radio" | "file" | "image" | "hidden" | "range" | "color"),
            _ => false,
        }
    }
    fn value(&self, n: Id) -> String {
        self.values.get(&n).cloned().or_else(|| if self.tag(n) == "textarea" { self.dom.as_ref().map(|d| d.text(n)) } else { self.attr(n, "value") }).unwrap_or_default()
    }
    fn follow(&mut self, h: &str, new: bool) {
        if let Some(f) = h.trim().strip_prefix('#').filter(|_| !new) {
            let id = net::unpercent(f);
            let y = self.last.as_ref().and_then(|l| l.1.list.anchors.get(&id).copied()).or((id.is_empty() || id == "top").then_some(0.0));
            if let Some(y) = y {
                (self.out)(Ev::Scroll(y));
            }
            return;
        }
        let Some(mut u) = self.resolve(h) else {
            let k = h.split(':').next().unwrap_or("").to_ascii_lowercase();
            (self.out)(Ev::Say(match k.as_str() { "javascript" => "Bu düğme JavaScript ile çalışıyor; Kızıl'ın motoru betik çalıştırmaz.".into(), "mailto" => format!("E-posta: {}", h.get(7..).unwrap_or("")), _ => "Bu bağlantı türü güvenlik için açılmıyor.".into() }));
            return;
        };
        if u.scheme() == "kizil" {
            (self.out)(Ev::Own(u, new));
            return;
        }
        // Arama sayfasının ara yönlendirmesini atla
        if u.host_str().is_some_and(|h| h.ends_with("duckduckgo.com")) && u.path() == "/l/" {
            if let Some(t) = u.query_pairs().find(|q| q.0 == "uddg").and_then(|q| Url::parse(&q.1).ok()).filter(|t| t.scheme().starts_with("http")) {
                u = t;
            }
        }
        net::clean(&mut u);
        let mut a = u.clone();
        let mut b = self.url.clone();
        (a.set_fragment(None), b.set_fragment(None));
        if let (true, Some(f), false) = (a == b, u.fragment(), new) {
            let f = format!("#{f}");
            return self.follow(&f, false);
        }
        let from = (!self.own).then(|| self.url.clone());
        (self.out)(Ev::Open(Req { url: u, kind: Kind::Page, body: None, from }, new));
    }

    fn click(&mut self, n: Id, x: f32, new: bool) {
        if self.dom.as_ref().is_none_or(|d| n >= d.nodes.len()) {
            return;
        }
        let old = self.focus.take();
        if old.is_some() {
            self.soon(0);
        }
        let off = self.attr(n, "disabled").is_some();
        match self.tag(n).as_str() {
            _ if off => {}
            "a" => {
                let h = self.attr(n, "href").unwrap_or_default();
                let new = new || self.attr(n, "target").is_some_and(|t| t == "_blank");
                self.follow(&h, new);
            }
            "label" => {
                let t = {
                    let Some(d) = self.dom.as_ref() else { return };
                    match d.attr(n, "for") {
                        Some(f) => d.by_id(f),
                        None => { let mut hit = None; d.walk(n, &mut |d, k| { if hit.is_none() && matches!(d.tag(k), "input" | "select" | "textarea") { hit = Some(k) } true }); hit }
                    }
                };
                if let Some(t) = t.filter(|t| self.tag(*t) != "label") {
                    self.click(t, 0.0, false);
                }
            }
            "summary" => {
                if let Some(d) = self.dom.as_mut() {
                    if let Some(p) = d.nodes[n].parent {
                        let open = d.attr(p, "open").is_some();
                        d.set_attr(p, "open", if open { None } else { Some("") });
                        self.soon(0);
                    }
                }
            }
            "select" => {
                let Some(d) = self.dom.as_ref() else { return };
                let mut o = vec![];
                d.walk(n, &mut |d, k| { if d.tag(k) == "option" && o.len() < 500 { o.push((option_value(d, k), d.text(k).split_whitespace().collect::<Vec<_>>().join(" "))) } true });
                if let Some(at) = self.last.as_ref().and_then(|l| l.1.list.hits.iter().find(|h| h.1 == n)).map(|h| h.0) {
                    (self.out)(Ev::Menu { node: n, at, opts: o });
                }
            }
            "input" | "button" | "textarea" => {
                let k = self.kind(n);
                match k.as_str() {
                    "checkbox" => {
                        let on = self.values.get(&n).map_or(self.attr(n, "checked").is_some(), |v| v == "1");
                        self.values.insert(n, if on { "0" } else { "1" }.into());
                        self.soon(0);
                    }
                    "radio" => {
                        let name = self.attr(n, "name");
                        let form = self.form(n);
                        let Some(d) = self.dom.as_ref() else { return };
                        let mut same = vec![];
                        d.walk(0, &mut |d, x| { if d.tag(x) == "input" && d.attr(x, "type") == Some("radio") && d.attr(x, "name") == name.as_deref() { same.push(x) } true });
                        for x in same {
                            if self.form(x) == form {
                                self.values.insert(x, "0".into());
                            }
                        }
                        self.values.insert(n, "1".into());
                        self.soon(0);
                    }
                    "file" => (self.out)(Ev::Say("Kızıl'ın motoru henüz dosya yükleyemiyor.".into())),
                    "reset" => { self.values.clear(); self.soon(0) }
                    _ if self.editable(n) => {
                        let v = self.value(n);
                        // Tıklanan harfin yanına imleç koy
                        let at = self.last.as_ref().and_then(|l| l.1.list.hits.iter().find(|h| h.1 == n)).map_or(0.0, |h| h.0.x);
                        let (mut w, mut i) = (4.0, 0);
                        let f = self.sh.pick(&"Arial, sans-serif".into(), 400, false);
                        for c in v.chars() {
                            let a = self.sh.glyph(f, c).adv * 13.333;
                            if w + a / 2.0 > x - at { break }
                            w += a;
                            i += 1;
                        }
                        self.focus = Some((n, if x == 0.0 || self.tag(n) == "textarea" || self.kind(n) == "password" { v.chars().count() } else { i }));
                        self.soon(0);
                    }
                    "button" => (self.out)(Ev::Say("Bu düğme JavaScript ile çalışıyor; Kızıl'ın motoru betik çalıştırmaz.".into())),
                    _ => if self.form(n).is_some() { self.submit(Some(n), n) } else { (self.out)(Ev::Say("Bu düğme JavaScript ile çalışıyor; Kızıl'ın motoru betik çalıştırmaz.".into())) },
                }
            }
            _ => {}
        }
    }

    fn form(&self, n: Id) -> Option<Id> {
        let d = self.dom.as_ref()?;
        d.attr(n, "form").and_then(|f| d.by_id(f)).or_else(|| d.up(n, |d, x| d.tag(x) == "form"))
    }
    fn submit(&mut self, by: Option<Id>, at: Id) {
        let Some(form) = self.form(at) else { return };
        let Some(d) = self.dom.as_ref() else { return };
        let mut q = url::form_urlencoded::Serializer::new(String::new());
        let mut list = vec![];
        d.walk(0, &mut |d, n| { if matches!(d.tag(n), "input" | "select" | "textarea" | "button") { list.push(n) } true });
        for n in list {
            if self.form(n) != Some(form) || d.attr(n, "disabled").is_some() {
                continue;
            }
            let Some(name) = d.attr(n, "name").filter(|n| !n.is_empty()) else { continue };
            let k = self.kind(n);
            match (d.tag(n), k.as_str()) {
                ("button", _) | ("input", "submit" | "image" | "button" | "reset") => if by == Some(n) { q.append_pair(name, &self.value(n)); },
                ("input", "file") => {}
                ("input", "checkbox" | "radio") => {
                    if self.values.get(&n).map_or(d.attr(n, "checked").is_some(), |v| v == "1") {
                        q.append_pair(name, d.attr(n, "value").unwrap_or("on"));
                    }
                }
                ("select", _) => {
                    let mut o = vec![];
                    d.walk(n, &mut |d, x| { if d.tag(x) == "option" { o.push(x) } true });
                    let v = self.values.get(&n).cloned().or_else(|| o.iter().find(|x| d.attr(**x, "selected").is_some()).or(o.first()).map(|x| option_value(d, *x)));
                    if let Some(v) = v { q.append_pair(name, &v); }
                }
                _ => { q.append_pair(name, &self.value(n)); }
            }
        }
        let q = q.finish();
        let act = by.and_then(|b| d.attr(b, "formaction")).or_else(|| d.attr(form, "action")).unwrap_or("").to_string();
        let post = by.and_then(|b| d.attr(b, "formmethod")).or_else(|| d.attr(form, "method")).is_some_and(|m| m.eq_ignore_ascii_case("post"));
        let Some(mut u) = (if act.is_empty() { Some(self.url.clone()) } else { self.resolve(&act) }) else {
            (self.out)(Ev::Say("Form bu adrese gönderilemez.".into()));
            return;
        };
        u.set_fragment(None);
        if !post {
            u.set_query(Some(&q));
        }
        if u.scheme() == "kizil" {
            (self.out)(Ev::Own(u, false));
            return;
        }
        // Güvenli sayfadaki form şifresiz adrese gönderilmez
        if self.url.scheme() == "https" && u.scheme() == "http" && u.set_scheme("https").is_err() {
            return;
        }
        (self.out)(Ev::Open(Req { url: u, kind: Kind::Page, body: post.then(|| q.into_bytes()), from: (!self.own).then(|| self.url.clone()) }, false));
    }

    fn edit(&mut self, f: impl FnOnce(&mut Vec<char>, &mut usize)) {
        let Some((n, mut p)) = self.focus else { return };
        let mut v: Vec<char> = self.value(n).chars().collect();
        p = p.min(v.len());
        f(&mut v, &mut p);
        let max = self.attr(n, "maxlength").and_then(|m| m.parse().ok()).unwrap_or(100_000usize);
        v.truncate(max);
        self.focus = Some((n, p.min(v.len())));
        if self.attr(n, "readonly").is_none() {
            self.values.insert(n, v.into_iter().collect());
        }
        self.soon(0);
    }
    fn type_in(&mut self, t: &str) {
        let multi = self.focus.is_some_and(|f| self.tag(f.0) == "textarea");
        let t: Vec<char> = t.chars().filter(|c| !c.is_control() || multi && *c == '\n').collect();
        self.edit(|v, p| { let n = t.len(); v.splice(*p..*p, t); *p += n });
    }
    fn key(&mut self, k: Key) {
        let Some((n, _)) = self.focus else { return };
        let multi = self.tag(n) == "textarea";
        match k {
            Key::Back => self.edit(|v, p| if *p > 0 { *p -= 1; v.remove(*p); }),
            Key::Del => self.edit(|v, p| if *p < v.len() { v.remove(*p); }),
            Key::Left => self.edit(|_, p| *p = p.saturating_sub(1)),
            Key::Right => self.edit(|_, p| *p += 1),
            Key::Home => self.edit(|v, p| while *p > 0 && v[*p - 1] != '\n' { *p -= 1 }),
            Key::End => self.edit(|v, p| while *p < v.len() && v[*p] != '\n' { *p += 1 }),
            Key::Up | Key::Down if multi => self.edit(|v, p| {
                let start = |p: usize| (0..p).rev().find(|i| v[*i] == '\n').map_or(0, |i| i + 1);
                let (s, col) = (start(*p), *p - start(*p));
                if k == Key::Up {
                    if s > 0 { let q = start(s - 1); *p = q + col.min(s - 1 - q) }
                } else if let Some(e) = (*p..v.len()).find(|i| v[*i] == '\n') {
                    let end = (e + 1..v.len()).find(|i| v[*i] == '\n').unwrap_or(v.len());
                    *p = (e + 1 + col).min(end);
                }
            }),
            Key::Up | Key::Down => {}
            Key::Enter if multi => self.type_in("\n"),
            Key::Enter => self.submit(None, n),
            Key::Esc => { self.focus = None; self.soon(0) }
            Key::Tab | Key::BackTab => {
                let Some(d) = self.dom.as_ref() else { return };
                let mut l = vec![];
                d.walk(0, &mut |_, x| { l.push(x); true });
                let l: Vec<Id> = l.into_iter().filter(|x| self.editable(*x)).collect();
                let i = l.iter().position(|x| *x == n).unwrap_or(0) + if k == Key::Tab { 1 } else { l.len().max(1) - 1 };
                if let Some(t) = l.get(i % l.len().max(1)) {
                    self.focus = Some((*t, self.value(*t).chars().count()));
                    self.soon(0);
                }
            }
        }
    }
}

// ---- yardımcılar ----

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// CSS içindeki göreli resim adreslerini dosyanın kendi adresine göre tamamlar
fn absolute(t: &str, base: &Url) -> String {
    // @import "x.css" biçimi de aynı yoldan geçer
    let t = &t.replace("@import \"", "@import url(\"").replace("@import '", "@import url('");
    let t = &if t.contains("@import url(") { t.split_inclusive(';').map(|x| match x.find("@import url(").filter(|i| !x[*i..].contains(')')) { Some(_) => x.replacen(['"', '\''], "", 1).replacen(['"', '\''], ")", 1), None => x.to_string() }).collect::<String>() } else { t.to_string() };
    let mut o = String::with_capacity(t.len());
    let mut r = t.as_str();
    while let Some(i) = r.find("url(") {
        o += &r[..i + 4];
        r = &r[i + 4..];
        let Some(e) = r.find(')') else { break };
        let u = r[..e].trim().trim_matches(['"', '\'']);
        // Tırnak içinde ) geçen data: adresleri olduğu gibi kalır
        if u.is_empty() || u.starts_with("data:") || u.starts_with('#') { continue }
        match base.join(u) {
            Ok(a) => { o += &format!("\"{}\"", a.as_str().replace('"', "%22")); r = &r[e..] }
            Err(_) => {}
        }
    }
    o + r
}

pub fn data_url(s: &str) -> Option<Vec<u8>> {
    let (h, d) = s.strip_prefix("data:")?.split_once(',')?;
    if !h.trim_end().to_ascii_lowercase().ends_with(";base64") {
        return Some(net::unpercent(d).into_bytes());
    }
    let (mut o, mut acc, mut n) = (vec![], 0u32, 0);
    for b in net::unpercent(d).bytes() {
        let v = match b { b'A'..=b'Z' => b - b'A', b'a'..=b'z' => b - b'a' + 26, b'0'..=b'9' => b - b'0' + 52, b'+' | b'-' => 62, b'/' | b'_' => 63, b'=' => break, b if b.is_ascii_whitespace() => continue, _ => return None };
        acc = acc << 6 | v as u32;
        n += 6;
        if n >= 8 {
            n -= 8;
            o.push((acc >> n) as u8);
        }
    }
    Some(o)
}

fn decode_text(b: &[u8], ctype: &str) -> String {
    let low = ctype.to_ascii_lowercase();
    let named = low.split("charset=").nth(1).map(|c| c.trim_matches(['"', '\'', ' ', ';']).to_string());
    let sniff = || {
        let h = String::from_utf8_lossy(&b[..b.len().min(2048)]).to_ascii_lowercase();
        let i = h.find("charset")? + 7;
        let v: String = h[i..].trim_start_matches([' ', '=', '"', '\'']).chars().take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')).collect();
        Some(v)
    };
    let e = named.or_else(sniff).and_then(|n| encoding_rs::Encoding::for_label(n.as_bytes())).unwrap_or_else(|| if std::str::from_utf8(b).is_ok() { encoding_rs::UTF_8 } else { encoding_rs::WINDOWS_1254 });
    e.decode(b).0.into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn ctx() -> (Arc<Ctx>, &'static tokio::runtime::Runtime) {
        static C: OnceLock<(tokio::runtime::Runtime, Arc<Fonts>)> = OnceLock::new();
        let (rt, f) = C.get_or_init(|| (tokio::runtime::Builder::new_multi_thread().worker_threads(1).enable_all().build().unwrap(), Fonts::load()));
        (Arc::new(Ctx { net: Net::new("system"), fonts: f.clone(), rt: rt.handle().clone() }), rt)
    }
    /// Sayfayı işçide açar; (sahne, çöktü mü, süre)
    fn open(html: &str, w: f32) -> (Option<Arc<Scene>>, bool, Duration) {
        let (tx, rx) = channel();
        let p = start(ctx().0, false, move |e| drop(tx.send(e)));
        let t = Instant::now();
        p.send(Cmd::Size(w, 600.0, 1.0)).unwrap();
        // Bir internet sayfası gibi (kendi sayfamız değil)
        p.send(Cmd::Net(0, What::Page(Ok(Resp { url: Url::parse("https://deneme.test/a/").unwrap(), status: 200, head: HashMap::from([("content-type".into(), "text/html; charset=utf-8".into())]), body: html.as_bytes().to_vec(), file: None }), Url::parse("https://deneme.test/").unwrap()))).unwrap();
        while let Ok(e) = rx.recv_timeout(Duration::from_secs(25)) {
            match e {
                Ev::Scene(s) => return (Some(s), false, t.elapsed()),
                Ev::Crash => return (None, true, t.elapsed()),
                _ => {}
            }
        }
        (None, false, t.elapsed())
    }
    fn at(s: &Scene, t: &str) -> (f32, f32) {
        s.list.items.iter().find_map(|i| if let It::Text { x, base, text, .. } = i { text.contains(t).then_some((*x, *base)) } else { None }).unwrap_or_else(|| panic!("{t} yok"))
    }

    #[test]
    fn hostile_pages() {
        let n = |s: &str, k: usize| s.repeat(k);
        let cases = [
            ("iç içe flex", format!("<style>div{{display:flex;flex-direction:column;padding:1px}}</style>{}x", n("<div>", 210))),
            ("iç içe flex satır", format!("<style>div{{display:flex}}</style>{}x", n("<div><b>a</b>", 210))),
            ("iç içe grid", format!("<style>div{{display:grid;grid-template-columns:1fr 1fr}}</style>{}x", n("<div>", 210))),
            ("iç içe tablo", format!("{}x", n("<table><tr><td>", 80))),
            ("iç içe float", format!("<style>div{{float:left}}</style>{}x", n("<div>a", 210))),
            ("satır içi blok", format!("<style>span{{display:inline-block}}</style>{}x", n("<span>a", 210))),
            ("dev kolon", "<table><tr><td colspan=999999999 rowspan=99999999>a<td>b</table><div style='display:grid;grid-template-columns:repeat(99999999,1px);grid-auto-rows:0'><p style='grid-column:99999999/-99999999;grid-row:999999999'>x</div>".into()),
            ("dev sayılar", "<div style='width:1e38px;height:1e38px;margin:-1e38px;font-size:1e30px;border:1e30px solid;border-radius:1e30px;box-shadow:0 0 1e30px 1e30px red'>x</div><p style='font-size:0;line-height:-5;letter-spacing:-1e9px'>y<p style='width:calc(1px/0);height:calc(100%*1e39)'>z".into()),
            ("css var döngüsü", "<style>:root{--a:var(--b);--b:var(--a);--c:var(--c) var(--c)}p{color:var(--a);width:var(--c)}</style><p>x".into()),
            ("css var patlaması", format!("<style>:root{{--v0:aaaaaaaaaa;{}}}p{{width:var(--v40)}}</style><p>x", (1..=40).map(|i| format!("--v{i}:var(--v{0}) var(--v{0});", i - 1)).collect::<String>())),
            ("bozuk css", "<style>@media (((((((((((((((((((((((((a{b:c}}}}}}}} @import url( ; p{color:rgb(1,,,);background:url(;} :not(:not(:not(:is(a,b{</style><p>x".into()),
            ("derin seçici", format!("<style>{}{{color:red}}</style><p>x", ":not(".repeat(3000))),
            ("çok öğe", n("<p class=a>merhaba <b>dünya</b> <i>x</i></p>", 20_000)),
            ("uzun kelime", format!("<div style='width:50px;word-break:break-all'>{}</div>", n("a", 200_000))),
            ("bozuk svg", format!("<svg width=9e9 height=9e9 viewBox='0 0 0 0'><use href='#a'/><g id=a><use href='#a'/></g>{}</svg><p>x", n("<g>", 3000))),
            ("arka plan tekrarı", "<div style='width:5000px;height:5000px;background:url(data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7)'></div>x".into()),
            ("bozuk yazı", "<p>\u{0}\u{ffff}\u{202e}\u{10ffff}👨‍👩‍👧‍👦 e\u{301}\u{301}\u{301} مرحبا שלום 你好".into()),
            ("details", n("<details open><summary>", 200)),
            ("negatif", "<div style='display:flex;gap:-50px;width:-5px'><p style='flex:-1 -1 -50px;margin:-9999px'>x</div><div style='display:grid;gap:-9px;grid-template-columns:-5px minmax(-1px,-9fr)'><p>y</div>".into()),
        ];
        for (name, html) in cases {
            let (s, crash, t) = open(&html, 900.0);
            assert!(!crash, "{name}: çöktü");
            assert!(s.is_some(), "{name}: sonuç yok ({t:?})");
            assert!(t < Duration::from_secs(12), "{name}: çok yavaş ({t:?})");
            let s = s.unwrap();
            assert!(s.h.is_finite() && s.w.is_finite(), "{name}: boy sonsuz");
            // Çizim de sınırlı sürede biter
            let mut c = paint::Canvas::new(900, 600);
            let d = Instant::now();
            c.draw(&s.list.items, &mut Shaper::new(ctx().0.fonts.clone()), &s.pics, 1.0, 0.0, 0.0);
            assert!(d.elapsed() < Duration::from_secs(3), "{name}: çizim yavaş ({:?})", d.elapsed());
            eprintln!("{name}: {t:?} çizim {:?}", d.elapsed());
        }
    }

    #[test]
    fn fuzz() {
        // Rastgele bozulmuş sayfalar: hiçbiri işçiyi düşürmemeli
        let seed = "<!doctype html><style>.a{display:flex;gap:4px}.b{float:left;width:30%}@media(max-width:900px){.c{display:grid;grid-template:\"x y\" 1fr/auto 2fr}}td{border:1px solid}</style><div class=a><p class=b>bir<span class=c>iki</span></p><table><tr><td rowspan=2>1<td>2<tr><td>3</table><ul><li>a<li>b</ul><form><input value=x><select><option>q</select><textarea>t</textarea></form><svg viewBox='0 0 9 9'><path d='M0 0L9 9'/></svg><details><summary>s</summary>i</details></div><img src=x alt=y>";
        let mut r = 0x9E3779B97F4A7C15u64;
        let mut rnd = |n: usize| { r ^= r << 13; r ^= r >> 7; r ^= r << 17; (r % n as u64) as usize };
        let bits = ["<", ">", "\"", "{", "}", "(", ")", ";", ":", "</div>", "<td>", "<table>", "<li>", "position:absolute;", "display:grid;", "100%", "-1", "calc(", "var(--x)", "<select>", "<svg>", "\u{0}", "é", "<!--", "]]>", "&#x;", "width:"];
        for k in 0..150 {
            let mut s: Vec<char> = seed.chars().collect();
            for _ in 0..1 + rnd(12) {
                let i = rnd(s.len());
                match rnd(3) { 0 => { s.remove(i); } 1 => { let b: Vec<char> = bits[rnd(bits.len())].chars().collect(); s.splice(i..i, b); } _ => { let e = (i + rnd(60)).min(s.len()); s.drain(i..e); } }
                if s.is_empty() { s.push('x') }
            }
            let h: String = s.into_iter().collect();
            let (sc, crash, _) = open(&h, 200.0 + 10.0 * k as f32);
            assert!(!crash && sc.is_some(), "{h}");
        }
    }

    #[test]
    fn layout_numbers() {
        // Bilinen yerleşimlerin sayısal sonucu
        let s = open("<body style='margin:0;font:16px Arial'><div style='display:flex;width:600px'><p style='flex:1;margin:0'>A1</p><p style='flex:2;margin:0'>B1</p></div><div style='display:grid;grid-template-columns:100px 1fr 2fr;gap:20px;width:460px'><b>C1</b><b>C2</b><b>C3</b></div><table style='border-spacing:0;width:300px'><tr><td style='padding:0;width:100px'>D1<td style='padding:0'>D2</table><div style='position:relative;margin-left:50px'><i style='position:absolute;left:10px;top:0'>E1</i></div><div style='width:200px;margin:0 auto;padding-left:5px'>F1</div><p style='margin:30px 0'>G1</p><p style='margin:20px 0'>H1</p><div style='float:right;width:100px'>I1</div>", 800.0).0.unwrap();
        for (t, x) in [("A1", 0.0), ("B1", 200.0), ("C1", 0.0), ("C2", 120.0), ("C3", 246.67), ("D2", 100.0), ("E1", 60.0), ("F1", 302.5), ("I1", 700.0)] {
            assert!((at(&s, t).0 - x).abs() < 1.0, "{t}: {} beklenen {x}", at(&s, t).0);
        }
        // Kenar boşlukları birleşir: büyüğü geçerli
        let d = at(&s, "H1").1 - at(&s, "G1").1;
        assert!((47.0..50.0).contains(&d), "{d}");
    }

    #[test]
    fn picture() {
        let s = open(include_str!("../ornek.html"), 800.0).0.unwrap();
        let mut c = paint::Canvas::new(1600, 1500);
        c.draw(&s.list.items, &mut Shaper::new(ctx().0.fonts.clone()), &s.pics, 2.0, 0.0, 0.0);
        let mut o = b"P6 1600 1500 255\n".to_vec();
        c.px.iter().for_each(|p| o.extend([(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
        std::fs::write("ornek.ppm", o).unwrap();
    }
    #[test]
    fn crash_is_contained() {
        let (tx, rx) = channel();
        let p = start(ctx().0, false, move |e| drop(tx.send(e)));
        p.send(Cmd::Boom).unwrap();
        // Çökme bildirilir ve aynı sekme yeni sayfa açabilir
        assert!(matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Ev::Crash)));
        p.send(Cmd::Own(Url::parse("kizil:baslat").unwrap(), "<p>iyi".into())).unwrap();
        assert!((0..5).any(|_| matches!(rx.recv_timeout(Duration::from_secs(5)), Ok(Ev::Scene(_)))));
    }

    #[test]
    fn isolation() {
        // Sayfa kizil: ve file: adreslerine bağlanamaz, resim isteyemez
        let s = open("<a href='kizil:kaydet?dns=x'>k</a><a href='file:///c:/x'>f</a><a href='/iyi'>i</a><img src='file:///c:/a.png'><img src='kizil:x'>", 500.0).0.unwrap();
        let l: Vec<&String> = s.links.values().filter(|l| !l.is_empty()).collect();
        assert_eq!(l, ["https://deneme.test/iyi"]);
        // Kendiliğinden yönlendirme modeme istek gönderemez: sayfa olduğu yerde kalır
        assert!(open("<meta http-equiv=refresh content='0;url=http://192.168.1.1/kapat'><p>x", 500.0).0.is_some());
        assert!(s.list.items.iter().all(|i| !matches!(i, It::Img(_, k, ..) if k.contains("file") || k.contains("kizil"))));
    }

    #[test]
    fn helpers() {
        assert_eq!(data_url("data:text/plain;base64,TWVyaGFiYQ==").unwrap(), b"Merhaba");
        assert_eq!(data_url("data:image/svg+xml,%3Csvg%3E").unwrap(), b"<svg>");
        let b = Url::parse("https://a.com/css/x.css").unwrap();
        assert_eq!(absolute("a{b:url( '../i.png' )} c{d:url(data:x)}", &b), "a{b:url(\"https://a.com/i.png\")} c{d:url(data:x)}");
        assert_eq!(absolute("@import \"y.css\";@import 'z.css' print;a{}", &b), "@import url(\"https://a.com/css/y.css\");@import url(\"https://a.com/css/z.css\") print;a{}");
        assert_eq!(decode_text(&[0xFE, 0xF0], "text/html; charset=windows-1254"), "şğ");
        assert_eq!(decode_text(b"<meta charset=\"iso-8859-9\">\xfe", ""), "<meta charset=\"iso-8859-9\">ş");
    }
}
