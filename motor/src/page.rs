// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Sekme işçisi. Her sekmenin sayfası kendi iş parçacığında okunur, yerleştirilir ve çizim listesine çevrilir.
//! Bir sayfa çökerse ya da takılırsa pencere ve öteki sekmeler etkilenmez.
use crate::{
    canvas::{self, Board},
    css::{self, Env, Media, Rgba, Selector, Sheet},
    dom::{Data, Dom, Id, SHADE},
    html,
    layout::{self, option_value, Layouter, Natural},
    net::{self, Kind, Net, Req, Resp},
    paint::{self, Builder, It, List, Pics, R},
    style::{self, Cascade, Set, Style},
    text::{Fonts, Shaper},
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet, VecDeque},
    panic::{catch_unwind, AssertUnwindSafe},
    rc::Rc,
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Arc,
    },
    time::{Duration, Instant},
};
use url::Url;

#[path = "js.rs"]
mod js;
use js::{Job, Js};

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
    /// Sayfanın içindeki bir alan kaydırıldı
    Roll(Id, f32, f32),
    /// Tıklanan bağlantı ya da düğme (varsa) ve sayfadaki yer
    Click { node: Option<Id>, x: f32, y: f32, new: bool },
    /// Farenin sayfadaki yeri (yalnızca isteyen sayfalara gönderilir)
    Hover(f32, f32),
    /// Aynı belge içinde geri/ileri (history.pushState)
    Pop(Url),
    /// Sayfa Chromium'da açılsın mı kararı kullanıcıya kaldı; bir daha önerme
    Settle,
    Key(Key),
    Text(String),
    Choose(Id, String),
    /// Kayıtlı girişi sayfadaki kutulara yazar
    Fill(Box<crate::vault::Login>),
    Dark(bool),
    Show(bool),
    Stop,
    /// Sekme kapandı
    Bye,
    /// Videonun yeni karesi hazır
    Frame(Id),
    #[cfg(test)]
    Boom,
    Net(u64, What),
}
pub enum What {
    Page(Result<Resp, String>, Url),
    Css(u64, Option<String>),
    Script(Id, Option<String>),
    /// (istenen adres, yanıtın adresi ve içeriği, JSON mu)
    Module(String, Option<(String, String)>, bool),
    Fetch(u32, Result<Resp, String>),
    /// Engelleyicinin durdurduğu resim
    Ad(Arc<str>),
    Img(Arc<str>, Option<(Arc<Vec<u8>>, Natural)>),
    /// İndirilip ayrıştırılan video: (öğe, sessiz mi, sonuç)
    Film(Id, bool, Result<Arc<crate::media::Movie>, String>),
    Pic((Arc<str>, u32, u32), Option<Vec<[u8; 4]>>),
    Icon(Vec<[u8; 4]>),
    /// Simge dosyası (SVG parçaları)
    Sprite(Arc<str>, Option<Arc<Dom>>),
    /// Yazı tipi dosyası (kuraldaki adresler, açılmış içerik)
    Font(Vec<String>, Option<(Vec<u8>, Option<Arc<HashMap<String, char>>>)>),
}

pub enum Ev {
    /// `swap`: geçmişte yeni kayıt açma, sonuncunun yerine geç
    Commit { url: Url, own: bool, swap: bool },
    Title(String),
    Icon(Vec<[u8; 4]>),
    Progress(f32),
    Scene(Arc<Scene>),
    Scroll(f32),
    Error(Url, String),
    /// `view`: PDF, video ya da ses; sistem motoru gösterebilir
    File { name: String, size: u64, req: Req, view: bool },
    Menu { node: Id, at: R, opts: Vec<(String, String)> },
    Open(Req, bool),
    /// kizil: adresi
    Own(Url, bool),
    Say(String),
    Copy(String),
    /// Sayfa kendi adresini değiştirdi (yeni geçmiş kaydı mı?)
    Moved(Url, bool),
    Hop(i32),
    /// Bu sayfa tam bir tarayıcı motoru istiyor (nedeni)
    /// `must`: sayfa KızılFire'da kullanılamıyor; değilse yalnızca önerilir
    Need(String, bool),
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
    /// Betiklerin dinlediği olaylar: 1 tıklama, 2 fare gezinmesi, 4 klavye, 8 kaydırma
    pub live: u8,
    /// Görüntü ekranda kaldıkça sayfanın yazı tipleri bırakılmaz
    pub faces: Vec<Arc<crate::text::Web>>,
    /// Şifresiz bağlantıda parola kutusu var
    pub risky: bool,
}

pub const ICON: u32 = 32;

pub struct Ctx {
    pub net: Arc<Net>,
    pub fonts: Arc<Fonts>,
    pub rt: tokio::runtime::Handle,
    pub js: AtomicBool,
    /// Sitelerin localStorage alanı: kaynak → anahtar → değer. Diske yazılmaz.
    pub shelf: std::sync::Mutex<HashMap<String, HashMap<String, String>>>,
}

/// Derin iç içe betiklerin yığını taşırmaması için ayrılan yer. Yalnızca adres alanıdır, kullanılmayan kısmı bellek tüketmez.
const STACK: usize = if cfg!(target_pointer_width = "64") { 256 << 20 } else { 48 << 20 };

/// Sekmenin işçisine giden kanal; bırakılınca işçi sonlanır ve belleği geri verilir
pub struct Worker(Sender<Cmd>);
impl Worker {
    pub fn send(&self, c: Cmd) -> Result<(), ()> {
        self.0.send(c).map_err(drop)
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.0.send(Cmd::Bye);
    }
}

pub fn start(ctx: Arc<Ctx>, dark: bool, out: impl Fn(Ev) + Send + Clone + 'static) -> Worker {
    let (tx, rx) = channel();
    let back = tx.clone();
    let spawn = std::thread::Builder::new().name("sekme".into()).stack_size(STACK).spawn(move || {
        let mut size = (1000.0, 700.0, 1.0);
        let mut dark = dark;
        loop {
            let mut p = Page::new(ctx.clone(), back.clone(), Box::new(out.clone()), dark);
            (p.vw, p.vh, p.k) = size;
            let me = Rc::new(RefCell::new(p));
            let r = catch_unwind(AssertUnwindSafe(|| run(&me, &rx)));
            if let Ok(p) = me.try_borrow() { (size, dark) = ((p.vw, p.vh, p.k), p.dark) }
            // Yarım kalmış sayfa bırakılırken yeni bir hata çıkmasın
            let _ = catch_unwind(AssertUnwindSafe(move || drop(me)));
            match r {
                Ok(()) => return,
                Err(_) => out(Ev::Crash),
            }
        }
    });
    drop(spawn);
    Worker(tx)
}

fn run(me: &Rc<RefCell<Page>>, rx: &Receiver<Cmd>) {
    let mut js: Option<Js> = None;
    loop {
        let due = me.borrow().due();
        let c = match due {
            None => rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
            Some(t) => rx.recv_timeout(t.saturating_duration_since(Instant::now())),
        };
        {
            let mut p = me.borrow_mut();
            match c {
                Ok(Cmd::Bye) => return,
                Ok(c) => p.cmd(c),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return,
            }
            // Birikmiş istekler tek seferde ele alınır (fare ve kaydırma çok sık gelir)
            for _ in 0..60 {
                match rx.try_recv() { Ok(Cmd::Bye) => return, Ok(c) => p.cmd(c), Err(_) => break }
            }
        }
        // Betikler sayfa kilitli değilken çalışır; uzun iş kuyruğu kullanıcıyı bekletmez
        let t = Instant::now();
        while t.elapsed() < Duration::from_millis(40) {
            me.borrow_mut().pump();
            let Some(j) = me.borrow_mut().jobs.pop_front() else { break };
            js::step(me, &mut js, j);
        }
        let mut p = me.borrow_mut();
        if !p.scripting && js.is_some() {
            let _ = catch_unwind(AssertUnwindSafe(|| js = None));
        }
        p.settle();
    }
}

struct Page {
    ctx: Arc<Ctx>,
    tx: Sender<Cmd>,
    out: Box<dyn Fn(Ev) + Send>,
    sh: Shaper,
    gen: u64,
    /// Süren gezinmenin numarası; eski sayfa yenisi gelene kadar yaşar
    trip: u64,
    url: Url,
    own: bool,
    /// Adres çubuğundaki adres (`url` göreli bağlantıların kökü)
    addr: Url,
    dom: Option<Dom>,
    css: Vec<Slot>,
    slots: u64,
    imports: usize,
    sheets_left: usize,
    css_until: Instant,
    sizes: HashMap<Arc<str>, Natural>,
    bytes: HashMap<Arc<str>, Arc<Vec<u8>>>,
    asked: HashSet<Arc<str>>,
    /// Engelleyicinin durdurduğu resimler
    ads: HashSet<Arc<str>>,
    busy: usize,
    total: usize,
    pics: Pics,
    /// Betiğin çizdiği alanlar ve onlarda kullanılan açılmış resimler
    boards: HashMap<Id, Board>,
    /// Videolar; None: indiriliyor
    films: HashMap<Id, Option<crate::media::Player>>,
    stock: canvas::Stock,
    /// Çizim alanları değişti; bir sonraki kare zamanı
    frame: Option<Instant>,
    /// Betiğin yüklenmesini beklediği resimler
    eyes: Vec<(Id, Arc<str>)>,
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
    /// Aynı biçim sayfalarını kullanan gölge ağaçları kuralları paylaşır
    sets: Sets,
    /// Simge dosyaları (`<use href="/simgeler.svg#ad">`)
    sprites: HashMap<Arc<str>, Arc<Dom>>,
    /// Sayfanın içindeki kayan alanların yeri
    rolls: HashMap<Id, (f32, f32, u32)>,
    areas: HashMap<Id, Arc<paint::Area>>,
    /// Alan kaydı ama yerler henüz yenilenmedi
    slid: bool,
    /// Kayan alanı olan sayfada son yerleşim; kaydırınca baştan hesaplanmaz
    tree: Option<(layout::Bx, f32, bool, Env)>,
    parsed: HashMap<Arc<str>, Arc<Sheet>>,
    /// Betiğin kurduğu biçim sayfaları (CSSStyleSheet) ve onları kullanan kökler
    made: HashMap<u32, Arc<str>>,
    adopted: HashMap<Id, Vec<u32>>,
    due: Option<Instant>,
    /// Yalnızca resimler değiştiyse yerleşim yeniden yapılmaz
    last: Option<(Vec<(R, Arc<str>)>, Arc<Scene>)>,
    refresh: u32,
    tr: bool,
    // ---- betik ----
    scripting: bool,
    /// Betikler sayfayı bozduysa aynı sayfa betiksiz yeniden açılır
    plain: bool,
    src: String,
    csp: Csp,
    jobs: VecDeque<Job>,
    queue: VecDeque<(Id, Src)>,
    loose: Vec<Id>,
    /// 0 betikler sırada, 1 belge hazır, 2 her şey yüklendi
    phase: u8,
    /// WebGL istenen çizim alanları
    solid: HashSet<Id>,
    timers: Vec<(Instant, u32, Option<Duration>)>,
    types: HashSet<String>,
    /// Betiğin elinde nesnesi olan düğümler; yerleri geri kazanılamaz
    kept: HashSet<Id>,
    ran: HashSet<Id>,
    ids: Option<HashMap<String, Id>>,
    rects: HashMap<Id, [f32; 4]>,
    order: Vec<(R, Id, bool)>,
    stale: bool,
    forced: u32,
    restyle: bool,
    ready: Option<Laid>,
    looks: HashMap<Id, Rc<Style>>,
    picks: HashMap<String, Option<Rc<Vec<Selector>>>>,
    born: Instant,
    until: Instant,
    gesture: Instant,
    judge: Option<Instant>,
    /// İlk görüntüden sonraki kısa bakış; None: daha bakılmadı ya da bitti
    glance: Option<Instant>,
    glanced: bool,
    /// Başka sayfaya geçiliyor: eski sayfa için karar verilmez
    leaving: bool,
    judged: bool,
    typed: bool,
    over: Option<Id>,
    heavy: usize,
    files: usize,
    faults: u32,
    /// İstenmiş modüllerden henüz gelmeyenler ve bugüne kadar istenenlerin hepsi
    fetched: usize,
    coming: usize,
    brought: HashSet<String>,
    /// Betiklerin adresleri; import() çağrıları sıra numarasıyla gösterir
    bases: Vec<String>,
    /// Sayfanın içe aktarma haritası: (kapsam, ad, adres)
    atlas: Vec<(String, String, String)>,
    /// Sayfanın betik anahtarı (nonce); modüllerin içe aktardıkları da bununla yüklenir
    pass: String,
    says: u32,
    first: usize,
    mem0: usize,
    swap: bool,
}

/// Bir biçim sayfası; `scope` gölge köküdür (0: belge)
struct Slot { key: u64, node: Id, scope: Id, sig: Arc<str>, media: String, src: String, sheet: Option<Arc<Sheet>> }
type Sets = HashMap<Vec<usize>, (Vec<Arc<Sheet>>, Arc<Set>)>;
struct Laid { list: List, h: f32, dark: bool }
enum Src { Wait, Got(String), Mod, Bad }

/// Sitenin betik kuralı (Content-Security-Policy). Yalnızca betiklerle ilgili bölümü uygulanır.
#[derive(Default)]
struct Csp(Option<Vec<String>>);
impl Csp {
    fn new(h: &str) -> Self {
        let d: Vec<Vec<String>> = h.split(';').map(|d| d.split_whitespace().map(|w| if w.starts_with("'nonce-") || w.starts_with("'sha") { w.to_string() } else { w.to_ascii_lowercase() }).collect()).collect();
        let get = |n: &str| d.iter().find(|d| d.first().is_some_and(|x| x == n)).map(|d| d[1..].to_vec());
        Self(get("script-src-elem").or_else(|| get("script-src")).or_else(|| get("default-src")))
    }
    fn inline(&self, nonce: &str) -> bool {
        let Some(l) = &self.0 else { return true };
        let strict = l.iter().any(|w| w.starts_with("'nonce-") || w.starts_with("'sha"));
        // Özet (sha) ile izin verilenler denetlenemediği için engellenmez; yanlışlıkla siteyi bozmak yerine nonce'a bakılır
        !nonce.is_empty() && l.iter().any(|w| w.strip_prefix("'nonce-").and_then(|w| w.strip_suffix('\'')) == Some(nonce)) || l.iter().any(|w| w.starts_with("'sha")) || !strict && l.iter().any(|w| w == "'unsafe-inline'")
    }
    fn from(&self, u: &Url, page: &Url, nonce: &str) -> bool {
        let Some(l) = &self.0 else { return true };
        if !nonce.is_empty() && l.iter().any(|w| w.strip_prefix("'nonce-").and_then(|w| w.strip_suffix('\'')) == Some(nonce)) || l.iter().any(|w| w == "'strict-dynamic'" || w.starts_with("'sha")) { return true }
        let host = u.host_str().unwrap_or("");
        l.iter().any(|w| match w.as_str() {
            "'self'" => u.origin() == page.origin(),
            "*" => true,
            w if w.ends_with(':') => w.trim_end_matches(':') == u.scheme(),
            w if w.starts_with('\'') => false,
            w => {
                let w = w.split_once("://").map_or(w, |x| x.1);
                let (h, path) = w.split_once('/').map_or((w, ""), |(h, p)| (h, p));
                let h = h.split(':').next().unwrap_or("");
                (h == host || h.strip_prefix('*').is_some_and(|h| host.ends_with(h))) && (path.is_empty() || u.path()[1..].starts_with(path))
            }
        })
    }
}

impl Page {
    fn new(ctx: Arc<Ctx>, tx: Sender<Cmd>, out: Box<dyn Fn(Ev) + Send>, dark: bool) -> Self {
        let sh = Shaper::new(ctx.fonts.clone());
        Self { ctx, tx, out, sh, gen: 0, trip: 0, url: Url::parse("about:blank").expect("adres"), own: false, addr: Url::parse("about:blank").expect("adres"), dom: None, css: vec![], slots: 0, imports: 0, sheets_left: 0, css_until: Instant::now(), sizes: HashMap::new(), bytes: HashMap::new(), asked: HashSet::new(), ads: HashSet::new(), busy: 0, total: 0, pics: HashMap::new(), boards: HashMap::new(), films: HashMap::new(), stock: HashMap::new(), frame: None, eyes: vec![], decoding: HashSet::new(), values: HashMap::new(), focus: None, vw: 1000.0, vh: 700.0, k: 1.0, y: 0.0, dark, shown: true, cascade: None, sets: HashMap::new(), sprites: HashMap::new(), rolls: HashMap::new(), areas: HashMap::new(), slid: false, tree: None, parsed: HashMap::new(), made: HashMap::new(), adopted: HashMap::new(), due: None, last: None, refresh: 0, tr: true, scripting: false, plain: false, src: String::new(), csp: Csp::default(), jobs: VecDeque::new(), queue: VecDeque::new(), loose: vec![], phase: 0, solid: HashSet::new(), timers: vec![], types: HashSet::new(), kept: HashSet::new(), ran: HashSet::new(), ids: None, rects: HashMap::new(), order: vec![], stale: true, forced: 0, restyle: false, ready: None, looks: HashMap::new(), picks: HashMap::new(), born: Instant::now(), until: Instant::now(), gesture: Instant::now() - Duration::from_secs(60), judge: None, glance: None, glanced: false, leaving: false, judged: false, typed: false, over: None, heavy: 0, files: 0, faults: 0, fetched: 0, coming: 0, brought: HashSet::new(), bases: vec![], atlas: vec![], pass: String::new(), says: 0, first: 0, mem0: 0, swap: false }
    }

    /// Bir sonraki uyanma zamanı
    fn due(&self) -> Option<Instant> {
        if !self.jobs.is_empty() || self.scripting && self.phase == 0 && self.sheets_left == 0 && self.last.is_some() && !matches!(self.queue.front(), Some((_, Src::Wait))) { return Some(Instant::now()) }
        let slow = if self.shown { Duration::ZERO } else { Duration::from_secs(1) };
        let t = self.timers.iter().map(|t| t.0 + slow).min().filter(|_| self.scripting && self.phase > 0);
        let css = (self.scripting && self.phase == 0 && self.sheets_left > 0).then_some(self.css_until);
        let load = (self.scripting && self.phase == 1).then_some(self.css_until + Duration::from_secs(4));
        [self.due, t, css, load, self.judge, self.glance, self.frame.filter(|_| self.shown)].into_iter().flatten().min()
    }
    /// Sırası gelen betikleri ve zamanlayıcıları işe çevirir
    fn pump(&mut self) {
        if !self.scripting { return }
        let now = Instant::now();
        // Sayfa önce olduğu gibi görünür, betikler sonra çalışır
        if self.phase == 0 && self.shown && self.last.is_none() && self.due.is_some() { return }
        if self.phase == 0 && (self.sheets_left == 0 || self.css_until <= now) {
            while let Some((_, s)) = self.queue.front() {
                if matches!(s, Src::Wait) { return }
                let Some((n, s)) = self.queue.pop_front() else { return };
                match s {
                    Src::Got(s) => { let ext = self.attr(n, "src").is_some(); self.jobs.push_back(Job::Script(n, s)); if ext { self.jobs.push_back(Job::Loaded(n, true)) } }
                    Src::Mod => { self.jobs.push_back(Job::Run(n)); self.jobs.push_back(Job::Loaded(n, true)) }
                    _ => self.jobs.push_back(Job::Loaded(n, false)),
                }
            }
            self.phase = 1;
            self.css_until = now;
            self.jobs.push_back(Job::Ready);
        } else if self.phase == 1 && self.jobs.is_empty() && (self.busy == 0 && self.loose.is_empty() && self.sheets_left == 0 || now > self.css_until + Duration::from_secs(4)) {
            self.phase = 2;
            self.jobs.push_back(Job::Load);
        }
        if self.phase > 0 && self.jobs.is_empty() {
            let slow = if self.shown { Duration::ZERO } else { Duration::from_secs(1) };
            let mut l: Vec<(Instant, u32)> = self.timers.iter().filter(|t| t.0 + slow <= now).map(|t| (t.0, t.1)).collect();
            l.sort();
            for (_, i) in &l { self.jobs.push_back(Job::Timer(*i)) }
            self.timers.retain_mut(|t| if t.0 + slow <= now { t.2.is_some_and(|d| { t.0 = now + d; true }) } else { true });
        }
    }
    /// Bekleyen yerleşim ve kararlar
    fn settle(&mut self) {
        if self.due.is_some_and(|t| t <= Instant::now()) {
            self.due = None;
            if self.sheets_left == 0 || self.css_until <= Instant::now() { self.show() } else { self.due = Some(self.css_until) }
        }
        if self.shown && self.frame.is_some_and(|t| t <= Instant::now()) {
            self.frame = None;
            // Yalnızca çizim alanı değiştiyse yerleşim yeniden yapılmaz
            if self.last.is_some() && !self.stale { self.pictures(); self.send() }
        }
        // Sayfanın bütün betikleri beklenmeden anlaşılanlar
        if self.scripting && !self.glanced && self.shown && self.last.is_some() && self.sheets_left == 0 {
            self.glanced = true;
            self.glance = Some(Instant::now() + Duration::from_millis(3000));
        }
        if self.glance.is_some_and(|t| t <= Instant::now()) {
            self.glance = None;
            if self.veiled() { self.needs(VEIL) } else if let Some(w) = self.embeds() { self.needs(w) }
        }
        if self.judge.is_some_and(|t| t <= Instant::now()) {
            self.judge = None;
            self.verdict();
        }
    }
    fn soon(&mut self, ms: u64) {
        (self.stale, self.ready) = (true, None);
        self.looks.clear();
        let t = Instant::now() + Duration::from_millis(ms);
        self.due = Some(self.due.map_or(t, |d| d.min(t)));
    }

    /// Alanın yeri değişti: yerleşim aynıdır, yalnızca çizim listesi yenilenir
    fn rolled(&mut self, n: Id) {
        (self.ready, self.slid) = (None, true);
        let t = Instant::now() + Duration::from_millis(15);
        self.due = Some(self.due.map_or(t, |d| d.min(t)));
        if self.scripting && !self.jobs.iter().any(|j| matches!(j, Job::Roll(x) if *x == n)) { self.jobs.push_back(Job::Roll(n)) }
    }

    fn cmd(&mut self, c: Cmd) {
        match c {
            Cmd::Go(r) => {
                self.refresh = 0;
                self.plain = false;
                (self.judge, self.glance, self.leaving) = (None, None, true);
                self.load(r);
            }
            Cmd::Own(u, h) => {
                self.trip += 1;
                self.open(u, &h, true);
            }
            Cmd::Size(w, h, k) => {
                if (w, h, k) != (self.vw, self.vh, self.k) {
                    let wide = (w, h) != (self.vw, self.vh);
                    (self.vw, self.vh, self.k) = (w, h, k);
                    if wide { self.remedia() }
                    self.soon(0);
                    if wide && self.scripting && self.types.contains("resize") { self.jobs.push_back(Job::Win("resize")) }
                }
            }
            Cmd::View(y) => {
                self.y = y;
                self.pictures();
                if self.scripting && self.types.contains("scroll") && !self.jobs.iter().any(|j| matches!(j, Job::Win("scroll"))) { self.jobs.push_back(Job::Win("scroll")) }
            }
            Cmd::Show(b) => {
                self.shown = b;
                // Arka plandaki sekmenin videosu durur
                if !b {
                    let playing: Vec<Id> = self.films.iter().filter(|f| f.1.as_ref().is_some_and(|p| p.playing)).map(|f| *f.0).collect();
                    playing.into_iter().for_each(|n| { self.play(n, false, false); });
                }
                if b { self.soon(0) } else {
                    // Arka plandaki sekme çizilmiş hiçbir şey tutmaz
                    self.pics = HashMap::new();
                    self.last = None;
                    self.tree = None;
                    self.cascade = None;
                    self.sh.slim();
                }
            }
            Cmd::Dark(d) => {
                if d != self.dark {
                    // Ortam sorguları yeniden değerlendirilsin
                    self.dark = d;
                    self.remedia();
                    self.soon(0);
                }
            }
            Cmd::Stop => {
                self.gen += 1;
                self.trip += 1;
                (self.busy, self.sheets_left) = (0, 0);
                self.queue.iter_mut().for_each(|q| if matches!(q.1, Src::Wait) { q.1 = Src::Bad });
                self.loose.clear();
                (self.out)(Ev::Progress(1.0));
                self.soon(0);
            }
            Cmd::Roll(n, x, y) => if self.has(n) {
                let seq = self.rolls.get(&n).map_or(0, |r| r.2);
                self.rolls.insert(n, (x, y, seq));
                self.rolled(n);
            },
            Cmd::Click { node, x, y, new } => {
                let node = node.filter(|n| self.has(*n));
                if self.scripting {
                    self.fresh();
                    let at = self.under(x, y);
                    self.jobs.push_back(Job::Click { at, hit: node, x, y, new });
                } else if let Some(n) = node { self.click(n, x, new) } else { self.leave() }
            }
            Cmd::Hover(x, y) => if self.scripting && !self.stale {
                let n = self.under(x, y);
                if n != self.over { let o = std::mem::replace(&mut self.over, n); self.jobs.push_back(Job::Hover(o.filter(|o| self.has(*o)), n)) }
            },
            Cmd::Pop(u) => { self.shift(u); if self.scripting { self.jobs.push_back(Job::Pop) } }
            Cmd::Settle => self.judged = true,
            Cmd::Fill(l) => self.fill(&l),
            Cmd::Bye => {}
            Cmd::Frame(n) => self.framed(n),
            Cmd::Key(k) => if self.scripting { self.gesture = Instant::now(); self.jobs.push_back(Job::Key(k)) } else { self.key(k) },
            Cmd::Text(t) => if self.scripting { self.gesture = Instant::now(); self.jobs.push_back(Job::Text(t)) } else { self.type_in(&t) },
            Cmd::Choose(n, v) => {
                self.values.insert(n, v);
                self.soon(0);
                self.changed(n);
            }
            #[cfg(test)]
            Cmd::Boom => panic!("deneme"),
            Cmd::Net(g, w) if g == if matches!(w, What::Page(..)) { self.trip } else { self.gen } => self.got(w),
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
        self.trip += 1;
        let (tx, g) = (self.tx.clone(), self.trip);
        self.ctx.rt.spawn(async move { let _ = tx.send(Cmd::Net(g, What::Page(n.get(r).await, from))); });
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
                if let Some(n) = self.css.iter().find(|s| s.key == slot).map(|s| s.node).filter(|_| self.scripting && self.phase > 0) { self.jobs.push_back(Job::Loaded(n, t.is_some())) }
                if let Some(t) = t {
                    self.sheet(slot, t, None);
                }
                self.cascade = None;
                self.progress();
                self.soon(if self.sheets_left == 0 { 0 } else { 80 });
            }
            What::Script(n, t) => {
                self.heavy += t.as_ref().map_or(0, String::len);
                self.files += t.is_some() as usize;
                if self.heavy > HEAVY || self.files > MANY {
                    self.needs("Bu site ağır");
                }
                if let Some(q) = self.queue.iter_mut().find(|q| q.0 == n && matches!(q.1, Src::Wait)) {
                    q.1 = t.map_or(Src::Bad, Src::Got);
                } else {
                    self.loose.retain(|l| *l != n);
                    match t { Some(t) => { self.jobs.push_back(Job::Script(n, t)); self.jobs.push_back(Job::Loaded(n, true)) } None => self.jobs.push_back(Job::Loaded(n, false)) }
                }
                self.progress();
            }
            What::Module(u, got, json) => {
                self.coming = self.coming.saturating_sub(1);
                self.heavy += got.as_ref().map_or(0, |g| g.1.len());
                self.files += 1;
                if self.heavy > HEAVY || self.files > MANY { self.needs("Bu site ağır") }
                if self.scripting { self.jobs.push_back(Job::Module(u, got, json)) }
                self.progress();
            }
            What::Fetch(i, r) => {
                let (st, u, h, b) = match r {
                    Ok(r) => { let ct = r.head.get("content-type").cloned().unwrap_or_default(); let h = r.head.iter().filter(|h| !h.0.starts_with("set-cookie")).map(|h| format!("{}: {}\n", h.0, h.1)).collect(); (r.status, r.url.to_string(), h, decode_text(&r.body, if ct.contains("charset") { &ct } else { "charset=utf-8" })) }
                    Err(e) => (0, String::new(), String::new(), e),
                };
                if self.scripting { self.jobs.push_back(Job::Fetch(i, st, u, h, b)) }
            }
            What::Ad(k) => {
                self.ads.insert(k.clone());
                self.got(What::Img(k, None));
            }
            What::Film(n, muted, r) => match r {
                Ok(m) => {
                    if !self.films.contains_key(&n) { return }
                    let tx = self.tx.clone();
                    let mut player = crate::media::Player::new(m, muted, move || tx.send(Cmd::Frame(n)).is_ok());
                    player.set(self.shown);
                    self.films.insert(n, Some(player));
                    self.label_film(n);
                }
                Err(e) => {
                    self.films.remove(&n);
                    self.needs(&format!("Video ({e})"));
                }
            },
            What::Img(k, d) => {
                self.busy = self.busy.saturating_sub(1);
                let n = match d {
                    Some((b, n)) => { self.bytes.insert(k.clone(), b); n }
                    None => Natural { w: 0.0, h: 0.0 },
                };
                self.sizes.insert(k.clone(), n);
                self.seen(&k);
                self.progress();
                self.soon(if self.busy == 0 { 0 } else { 120 });
            }
            What::Sprite(k, d) => {
                self.busy = self.busy.saturating_sub(1);
                self.progress();
                if let Some(d) = d { self.sprites.insert(k, d); self.soon(20) }
            }
            What::Pic(k, d) => {
                self.decoding.remove(&k);
                if let (Some(d), true) = (d, self.shown) {
                    self.pics.insert(k, Arc::new(d));
                    if self.decoding.is_empty() { self.send() } else if self.pics.len() % 6 == 0 { self.send() }
                }
            }
            What::Font(u, got) => {
                self.busy = self.busy.saturating_sub(1);
                self.sh.arrived(&u, got);
                self.progress();
                self.soon(if self.busy == 0 { 0 } else { 60 });
            }
            What::Icon(p) => (self.out)(Ev::Icon(p)),
        }
    }

    fn page(&mut self, r: Resp) {
        if let Some((name, size)) = r.file {
            self.leaving = false;
            (self.out)(Ev::Progress(1.0));
            let has = |k: &str, l: &[&str]| r.head.get(k).is_some_and(|v| { let v = v.trim().to_ascii_lowercase(); l.iter().any(|p| v.starts_with(p)) });
            let view = r.status == 200 && has("content-type", &["application/pdf", "video/", "audio/"]) && !has("content-disposition", &["attachment"]);
            (self.out)(Ev::File { name, size, view, req: Req { url: r.url, kind: Kind::Page, body: None, from: None, extra: None } });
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
        // Robot denetimi yapan ara sayfalar yalnızca tam bir tarayıcıyı geçirir
        let guard = r.head.contains_key("cf-mitigated") || matches!(r.status, 403 | 429 | 503) && (r.head.get("server").is_some_and(|s| s.to_ascii_lowercase().contains("cloudflare")) || src.contains("captcha") || src.contains("challenge"));
        self.fetched = 0;
        self.csp = Csp::new(r.head.get("content-security-policy").map_or("", String::as_str));
        self.judged = false;
        self.open(r.url, &src, false);
        if guard {
            self.needs("Site robot denetimi yapıyor")
        } else if src.contains("elementor-invisible") {
            // Bu site yapıcının bölümleri ancak kendi canlandırmasıyla görünür
            self.needs(VEIL)
        }
    }

    fn open(&mut self, url: Url, src: &str, own: bool) {
        self.gen += 1;
        self.quit();
        let low = || { let s = src.as_bytes(); s.windows(7).any(|w| w.eq_ignore_ascii_case(b"<script")) || src.contains("javascript:") || src.contains(" onclick=") };
        self.scripting = !own && !self.plain && self.ctx.js.load(Relaxed) && low();
        // Betik çalışmayacaksa <noscript> içeriği gösterilir
        let mut dom = html::parse(src, self.scripting);
        self.src = if self.scripting { src.to_string() } else { String::new() };
        self.sizes = HashMap::new();
        self.bytes = HashMap::new();
        self.pics = HashMap::new();
        self.asked = HashSet::new();
        self.ads = HashSet::new();
        self.decoding = HashSet::new();
        self.values = HashMap::new();
        self.css = vec![];
        self.sprites = HashMap::new();
        (self.rolls, self.areas, self.tree) = Default::default();
        (self.sets, self.parsed, self.made, self.adopted) = Default::default();
        (self.imports, self.sheets_left, self.busy, self.total) = (0, 0, 0, 0);
        (self.focus, self.cascade, self.last) = (None, None, None);
        self.y = 0.0;
        self.own = own;
        self.addr = url.clone();
        self.url = dom.find("base").and_then(|b| dom.attr(b, "href")).and_then(|h| url.join(h).ok()).filter(|b| !own && matches!(b.scheme(), "http" | "https") && url.scheme().starts_with("http")).unwrap_or(url.clone());
        let page = url.clone();
        (self.out)(Ev::Commit { url, own, swap: std::mem::take(&mut self.swap) });
        self.tr = dom.elem_kids(0).next().and_then(|h| dom.attr(h, "lang")).is_some_and(|l| l.to_ascii_lowercase().starts_with("tr"));
        let (mut icon, mut go) = (None, None);
        dom.walk(0, &mut |d, n| {
            match d.tag(n) {
                "link" => {
                    let rel = d.attr(n, "rel").unwrap_or("").to_ascii_lowercase();
                    let href = d.attr(n, "href").unwrap_or("");
                    if rel.split_whitespace().any(|r| r == "icon") && !href.is_empty() {
                        icon = Some(href.to_string());
                    }
                }
                "meta" if d.attr(n, "http-equiv").is_some_and(|h| h.eq_ignore_ascii_case("content-security-policy")) && self.csp.0.is_none() => self.csp = Csp::new(d.attr(n, "content").unwrap_or("")),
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
        dom.declared();
        self.dom = Some(dom);
        self.retitle();
        // Kendi kendini yenileyen sayfa en çok beş kez izlenir
        if let Some(u) = go.filter(|_| !own && self.refresh < 5).and_then(|u| self.url.join(&u).ok()).filter(|u| u.scheme().starts_with("http") && (!net::is_local(u) || net::is_local(&self.url))) {
            self.refresh += 1;
            self.swap = true;
            self.load(Req { url: u, kind: Kind::Page, body: None, from: Some(self.url.clone()), extra: None });
            return;
        }
        self.css_until = Instant::now() + Duration::from_millis(2500);
        self.styles();
        if self.scripting { self.collect() }
        if !own && page.scheme().starts_with("http") {
            if let Some(u) = page.join(icon.as_deref().unwrap_or("/favicon.ico")).ok().filter(|u| u.scheme().starts_with("http")) {
                let (n, db) = (self.ctx.net.clone(), self.ctx.fonts.db.clone());
                self.task(async move {
                    let r = n.get(Req { url: u, kind: Kind::Image, body: None, from: Some(page), extra: None }).await;
                    let p = match r {
                        Ok(r) if r.status == 200 && r.body.len() < 1 << 20 => tokio::task::spawn_blocking(move || paint::decode(&r.body, ICON, ICON, &db)).await.ok().flatten(),
                        _ => None,
                    };
                    What::Icon(p.unwrap_or_default())
                });
            }
        }
        self.judge = (!own && !self.scripting).then(|| Instant::now() + Duration::from_millis(1500));
        self.progress();
        self.due = None;
        self.soon(0);
    }

    fn media(&self) -> Media {
        Media { w: self.vw, h: self.vh, dark: self.dark || self.own }
    }
    /// Belgedeki biçim öğelerini sırasıyla toplar; değişmeyenler yeniden okunmaz
    fn styles(&mut self) {
        self.restyle = false;
        let Some(d) = self.dom.as_ref() else { return };
        let mut l = vec![];
        let mut roots = vec![0];
        if !d.shades.is_empty() { d.deep(0, &mut |d, n| { roots.extend(d.shades.get(&n)); d.tag(n) != "template" }) }
        for scope in roots {
        d.walk(scope, &mut |d, n| {
            let tag = d.tag(n);
            if tag == "style" {
                l.push((n, scope, Arc::from(format!("s{}", d.text(n))), d.attr(n, "media").unwrap_or("").to_string()));
            } else if tag == "link" && d.attr(n, "disabled").is_none() {
                let rel = d.attr(n, "rel").unwrap_or("").to_ascii_lowercase();
                let href = d.attr(n, "href").unwrap_or("");
                if rel.split_whitespace().any(|r| r == "stylesheet") && !rel.contains("alternate") && !href.is_empty() && l.len() < 200 {
                    l.push((n, scope, Arc::from(format!("l{href}")), d.attr(n, "media").unwrap_or("").to_string()));
                }
            }
            tag != "template"
        });
        // Benimsenen sayfalar kökün kendi sayfalarından sonra gelir
        if let Some(a) = self.adopted.get(&scope) { l.extend(a.iter().filter_map(|i| Some((scope, scope, self.made.get(i)?.clone(), String::new())))) }
        }
        let mut old: HashMap<Id, Vec<Slot>> = HashMap::new();
        for s in std::mem::take(&mut self.css) { old.entry(s.node).or_default().push(s) }
        let mut todo = vec![];
        for (node, scope, sig, media) in l {
            let (mut same, rest): (Vec<Slot>, Vec<Slot>) = old.remove(&node).unwrap_or_default().into_iter().partition(|s| s.sig == sig && s.media == media && s.scope == scope);
            if !rest.is_empty() { old.insert(node, rest); }
            if same.is_empty() {
                self.slots += 1;
                let m = media.to_ascii_lowercase();
                // Yalnızca yazıcı için olan dosya indirilmez ("print"); "not print" ise ekranı da kapsar
                if m.split(',').any(|x| !x.trim().starts_with("print")) { todo.push((self.slots, sig.clone())) }
                same.push(Slot { key: self.slots, node, scope, sig, media, src: String::new(), sheet: None });
            }
            self.css.append(&mut same);
        }
        for (key, sig) in todo {
            if let Some(h) = sig.strip_prefix('l') { self.fetch_css(key, h) } else { self.sheet(key, sig[1..].to_string(), Some(&sig)) }
        }
        self.cascade = None;
    }
    /// Pencere boyu ya da tema değişince ortam sorgulu sayfalar yeniden okunur
    fn remedia(&mut self) {
        self.cascade = None;
        self.parsed.clear();
        let m = self.media();
        for s in &mut self.css {
            if s.sheet.is_some() && !s.src.is_empty() {
                let mut n = Sheet::default();
                css::sheet(&s.src, m, &mut n);
                s.sheet = Some(n.into());
            }
        }
    }
    /// `same`: aynı yazıyla kurulan sayfalar (bileşen örnekleri) bir kez okunur
    fn sheet(&mut self, slot: u64, t: String, same: Option<&Arc<str>>) {
        let Some(i) = self.css.iter().position(|x| x.key == slot) else { return };
        let s = match same.and_then(|k| self.parsed.get(k)) {
            Some(s) => s.clone(),
            None => {
                let mut s = Sheet::default();
                css::sheet(&t, self.media(), &mut s);
                let s = Arc::new(s);
                if self.parsed.len() > 2000 { self.parsed.clear() }
                if let Some(k) = same.filter(|_| s.imports.is_empty()) { self.parsed.insert(k.clone(), s.clone()); }
                s
            }
        };
        let imports = s.imports.clone();
        let keep = t.contains("@media") || t.contains("@container");
        self.css[i].sheet = Some(s);
        self.css[i].src = if keep { t } else { String::new() };
        self.cascade = None;
        let (node, scope, sig, media) = (self.css[i].node, self.css[i].scope, self.css[i].sig.clone(), self.css[i].media.clone());
        for (k, u) in imports.into_iter().enumerate() {
            if self.imports < 20 {
                // İçe aktarılan sayfa, aktaran kuraldan önce gelir
                self.imports += 1;
                self.slots += 1;
                let key = self.slots;
                self.css.insert(i + k, Slot { key, node, scope, sig: sig.clone(), media: media.clone(), src: String::new(), sheet: None });
                self.fetch_css(key, &u);
            }
        }
    }
    fn fetch_css(&mut self, slot: u64, href: &str) {
        let Ok(u) = self.url.join(href.trim()) else { return };
        let (n, from) = (self.ctx.net.clone(), self.url.clone());
        self.sheets_left += 1;
        self.total += 1;
        let base = u.clone();
        self.task(async move {
            let r = n.get(Req { url: u, kind: Kind::Style, body: None, from: Some(from), extra: None }).await;
            // Biçim dosyası gibi istenen ama öyle olmayan yanıt kullanılmaz
            What::Css(slot, r.ok().filter(|r| r.status == 200 && !r.mime().contains("html") && !r.mime().contains("json")).map(|r| absolute(&decode_text(&r.body, r.head.get("content-type").map(String::as_str).unwrap_or("")), &base)))
        });
    }

    // ---- yerleşim ve çizim listesi ----

    /// Yerleşimi hesaplar. Betikler ölçü sorunca da çağrılır; sonuç değişiklik yoksa yeniden kullanılır.
    fn lay(&mut self) -> Option<()> {
        if self.restyle { self.styles() }
        let dom = self.dom.take()?;
        let env = Env { rem: 16.0, vw: self.vw, vh: self.vh };
        let m = self.media();
        if self.cascade.is_none() {
            let l = self.css.iter().filter(|s| css::media(&s.media, m)).filter_map(|s| s.sheet.as_ref()).flat_map(|s| s.faces.iter().cloned()).collect();
            self.sh.set_web(l);
        }
        let css = self.cascade.take().unwrap_or_else(|| {
            let mut by: HashMap<Id, Vec<Arc<Sheet>>> = HashMap::from([(0, vec![])]);
            for s in self.css.iter().filter(|s| css::media(&s.media, m)) { if let Some(t) = &s.sheet { by.entry(s.scope).or_default().push(t.clone()) } }
            let mut seen = Sets::new();
            let mut set = |l: Vec<Arc<Sheet>>, ua: bool| -> Arc<Set> {
                let mut k: Vec<usize> = l.iter().map(|s| Arc::as_ptr(s) as usize).collect();
                k.push(ua as usize);
                if let Some(s) = seen.get(&k) { return s.1.clone() }
                let e = self.sets.remove(&k).unwrap_or_else(|| {
                    let u = if ua { style::ua() } else { Sheet::default() };
                    let mut v = vec![(0u8, &u)];
                    v.extend(l.iter().map(|s| (1, &**s)));
                    let s = Set::new(&v).into();
                    (l, s)
                });
                let r = e.1.clone();
                seen.insert(k, e);
                r
            };
            let base = set(by.remove(&0).unwrap_or_default(), true);
            let shades = by.into_iter().map(|(n, l)| (n, set(l, false))).collect();
            self.sets = seen;
            let mut c = Cascade::new(base, shades, env);
            (c.dark, c.scripts) = (self.dark && !self.own, self.scripting);
            c
        });
        let base = self.url.clone();
        let own = self.own;
        let key = move |s: &str| -> Arc<str> {
            let s = s.trim();
            if s.starts_with("data:") || s.starts_with("svg:") || s.starts_with("tuval:") || s.starts_with("film:") || s.starts_with("durdu:") { return s.into() }
            // İnternet sayfası programın iç adreslerini ya da dosyaları isteyemez
            base.join(s).ok().filter(|u| u.scheme().starts_with("http") && !own).map_or("".into(), |u| u.as_str().into())
        };
        let mut areas = vec![];
        if self.scripting { dom.deep(0, &mut |d, n| { if d.tag(n) == "canvas" { areas.push((format!("tuval:{n}"), side(d, n, "width", 300), side(d, n, "height", 150))) } true }) }
        for (k, w, h) in areas { self.sizes.insert(k.into(), Natural { w: w as f32, h: h as f32 }); }
        self.sizes.entry("".into()).or_insert(Natural { w: 0.0, h: 0.0 });
        let kept = self.tree.take().filter(|_| !self.stale);
        let (b, h, dark, env, mut want) = if let Some((b, h, dark, env)) = kept { (b, h, dark, env, vec![]) } else {
            let mut l = Layouter { dom: &dom, css: &css, sh: &mut self.sh, env, images: &self.sizes, sprites: &self.sprites, counts: HashMap::new(), held: vec![], key: &key, values: &self.values, dark: self.dark || own, dark_page: false, budget: 400_000, work: 2_000_000, tr: self.tr, wanted: vec![], ads: (!own && self.ctx.net.adblock.load(Relaxed)).then_some(crate::ads::Ads { blocked: &self.ads }) };
            let mut b = l.tree();
            let env = l.env;
            let h = l.page(&mut b);
            (b, h, l.dark_page, env, l.wanted)
        };
        let mut bl = Builder::new(&dom, &mut self.sh, env, self.focus, &self.values, &self.sizes, &key);
        bl.all = self.scripting.then(Vec::new);
        bl.rolls = self.rolls.clone();
        let (list, w2, all) = bl.run(&b);
        want.extend(w2);
        self.areas = list.areas.iter().map(|a| (a.node, a.clone())).collect();
        for (n, r) in &mut self.rolls { if let Some(a) = self.areas.get(n) { (r.0, r.1) = a.at } }
        if !list.areas.is_empty() { self.tree = Some((b, h, dark, env)) }
        if let Some(all) = all {
            self.rects.clear();
            self.order.clear();
            for (mut q, n, fixed, seen, stick) in all {
                // Yapışkan öğe, kaydırılmış sayfada göründüğü yerdedir
                let d = list.stuck(stick, self.y, self.vh);
                q.y += d;
                let e = self.rects.entry(n).or_insert([q.x, q.y + if fixed { self.y } else { 0.0 }, 0.0, 0.0]);
                let (x1, y1) = ((e[0] + e[2]).max(q.x + q.w), (e[1] + e[3]).max(q.y + q.h + if fixed { self.y } else { 0.0 }));
                (e[0], e[1]) = (e[0].min(q.x), e[1].min(q.y + if fixed { self.y } else { 0.0 }));
                (e[2], e[3]) = (x1 - e[0], y1 - e[1]);
                if let Some(mut q) = seen { q.y += d; self.order.push((q, n, fixed)) }
            }
        }
        self.dom = Some(dom);
        self.cascade = Some(css);
        for k in want { self.want(k) }
        for u in self.sh.wants() { self.want_font(u) }
        (self.stale, self.slid) = (false, false);
        self.ready = Some(Laid { list, h, dark });
        Some(())
    }

    fn show(&mut self) {
        if !self.shown { return }
        if (self.stale || self.ready.is_none()) && self.lay().is_none() { return }
        let (Some(Laid { list, h, dark: dark_page }), Some(dom)) = (self.ready.take(), self.dom.as_ref()) else { return };
        let mut links = HashMap::new();
        for (_, n, ..) in &list.hits {
            if let (false, "a", Some(h)) = (links.contains_key(n), dom.tag(*n), dom.attr(*n, "href")) {
                links.insert(*n, self.resolve(h).map_or(String::new(), |u| u.to_string()));
            }
        }
        let mut w = self.vw;
        // Kırpılmış bölümün dışına taşan yazı sayfayı genişletmez
        let mut cut: Vec<f32> = vec![];
        for i in &list.items {
            match i {
                It::Text { x, w: tw, .. } => w = w.max((x + tw.min(4000.0)).min(cut.last().copied().unwrap_or(f32::INFINITY))),
                It::Clip(r, _) => cut.push((r.x + r.w).min(cut.last().copied().unwrap_or(f32::INFINITY))),
                It::Unclip => drop(cut.pop()),
                _ => {}
            }
        }
        let has = |t: &str, f: &dyn Fn(Id) -> bool| { let mut hit = false; dom.walk(0, &mut |d, n| { hit |= d.tag(n) == t && f(n); !hit }); hit };
        let risky = !self.own && self.url.scheme() == "http" && !net::is_local(&self.url) && has("input", &|n| dom.attr(n, "type").is_some_and(|t| t.eq_ignore_ascii_case("password")));
        let back = list.canvas.unwrap_or(if dark_page { Rgba(28, 28, 32, 255) } else { Rgba(255, 255, 255, 255) });
        // Resimlerin ekrandaki yerleri: yakın olanlar açılır
        let spots: Vec<(R, Arc<str>)> = list.items.iter().chain(&list.fixed).filter_map(|i| if let It::Img(r, k, ..) = i { Some((*r, k.clone())) } else { None }).collect();
        let on = |l: &[&str]| self.scripting && l.iter().any(|t| self.types.contains(*t));
        let live = on(&["click", "mousedown", "mouseup", "pointerdown", "pointerup", "touchstart", "touchend"]) as u8 | (on(&["mouseover", "mouseout", "mouseenter", "mouseleave", "mousemove"]) as u8) << 1 | (on(&["keydown", "keyup", "keypress"]) as u8) << 2 | (on(&["scroll"]) as u8) << 3;
        let scene = Scene { list, pics: HashMap::new(), links, h, w: if w > self.vw + 8.0 { w.min(20_000.0) + 8.0 } else { self.vw }, k: self.k, back, focus: self.focus.map(|f| f.0), live, faces: self.sh.held(), risky };
        if self.scripting && self.phase == 0 { self.first = self.first.max(words_in(&scene.list).0) }
        self.last = Some((spots, Arc::new(scene)));
        self.pictures();
        self.send();
        // autoplay videoları kendiliğinden başlar
        let mut auto: Vec<(Id, bool)> = vec![];
        if let Some(d) = &self.dom {
            d.walk(0, &mut |d, n| { if d.tag(n) == "video" && d.attr(n, "autoplay").is_some() { auto.push((n, d.attr(n, "muted").is_some())) } true });
        }
        for (n, muted) in auto {
            if !self.films.contains_key(&n) { self.play(n, true, muted); }
        }
        // Görünürlük ve boyut gözcüleri yeni yerleşime baksın
        if self.types.contains("$bak") && !self.jobs.iter().any(|j| matches!(j, Job::Win("$bak"))) { self.jobs.push_back(Job::Win("$bak")) }
    }
    /// Betik ölçü sorduğunda bekleyen değişiklikleri yerleştirir (bir iş içinde sınırlı sayıda)
    fn fresh(&mut self) {
        if (self.stale && self.forced < 12 || self.slid && self.forced < 200) && self.shown {
            self.forced += 1;
            self.lay();
        }
    }
    fn rect(&mut self, n: Id) -> Option<[f32; 4]> {
        if !self.has(n) { return None }
        self.fresh();
        self.rects.get(&n).copied()
    }
    /// Sayfa noktasındaki en üst öğe
    fn under(&self, x: f32, y: f32) -> Option<Id> {
        let mut hit = None;
        for (r, n, fixed) in self.order.iter().rev() {
            if r.has(x, if *fixed { y - self.y } else { y }) && self.has(*n) {
                if *fixed { hit = Some(*n); break }
                hit = hit.or(Some(*n));
            }
        }
        let d = self.dom.as_ref()?;
        // Metin düğümü değil, onu taşıyan öğe hedeftir
        hit.and_then(|n| d.up(n, |d, x| d.is_elem(x)))
    }

    fn send(&mut self) {
        let Some((spots, s)) = self.last.take() else { return };
        // Çizim listesi paylaşılır, yalnızca resim tablosu yenilenir
        let s = match Arc::try_unwrap(s) {
            Ok(mut s) => { s.pics = self.pics.clone(); s }
            Err(s) => Scene { list: s.list.clone(), pics: self.pics.clone(), links: s.links.clone(), faces: s.faces.clone(), ..*s },
        };
        let s = Arc::new(s);
        (self.out)(Ev::Scene(s.clone()));
        self.last = Some((spots, s));
    }
    /// Yazıda gerçekten kullanılan yazı tipini indirir. Başka kaynaktan yalnızca o site izin verirse alınır.
    fn want_font(&mut self, l: Vec<String>) {
        self.fetched += 1;
        if self.fetched > 60 { return }
        self.busy += 1;
        self.total += 1;
        let (net, from, base) = (self.ctx.net.clone(), self.addr.clone(), self.url.clone());
        self.task(async move {
            for u in &l {
                let b = if u.starts_with("data:") { data_url(u) } else if let Some(url) = base.join(u).ok().filter(|u| u.scheme().starts_with("http")) {
                    let q = Req { url, kind: Kind::Fetch, body: None, from: Some(from.clone()), extra: Some(Box::new(net::Extra { method: "GET".into(), heads: vec![], ctype: String::new() })) };
                    tokio::time::timeout(Duration::from_secs(15), net.fetch(q)).await.ok().and_then(Result::ok).filter(|r| r.status == 200).map(|r| r.body)
                } else { None };
                let Some(b) = b else { continue };
                // Bozuk dosya okuyucuyu çökertse de yalnızca o yazı tipi atlanır
                if let Some(f) = tokio::task::spawn_blocking(move || crate::text::unwrap(b)).await.ok().flatten() { return What::Font(l, Some(f)) }
            }
            What::Font(l, None)
        });
    }
    fn want(&mut self, k: Arc<str>) {
        if k.is_empty() || &*k == layout::SPRITE || k.starts_with("tuval:") || k.starts_with("film:") || k.starts_with("durdu:") || !self.asked.insert(k.clone()) || self.asked.len() > 800 {
            return;
        }
        self.busy += 1;
        self.total += 1;
        let (n, from, db) = (self.ctx.net.clone(), self.url.clone(), self.ctx.fonts.db.clone());
        if let Some(url) = k.strip_prefix(layout::SPRITE).and_then(|u| Url::parse(u).ok()) {
            return self.task(async move {
                let r = n.get(Req { url, kind: Kind::Image, body: None, from: Some(from), extra: None }).await.ok().filter(|r| r.status == 200 && r.body.len() < 4 << 20);
                What::Sprite(k, r.map(|r| Arc::new(html::parse(&String::from_utf8_lossy(&r.body), false))))
            });
        }
        self.task(async move {
            let b = if let Some(s) = k.strip_prefix("svg:") {
                Some(s.as_bytes().to_vec())
            } else if k.starts_with("data:") {
                data_url(&k)
            } else if let Ok(url) = Url::parse(&k) {
                match n.get(Req { url, kind: Kind::Image, body: None, from: Some(from), extra: None }).await {
                    Err(e) if e == net::BLOCKED => return What::Ad(k),
                    r => r.ok().filter(|r| r.status == 200).map(|r| r.body),
                }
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
        let mut areas: Vec<(Arc<str>, u32, u32)> = vec![];
        for (r, k) in spots {
            if r.y + r.h > lo && r.y < hi && r.w > 0.5 && r.h > 0.5 {
                let (w, h) = paint::pixels(&R::new(0.0, 0.0, r.w * self.k, r.h * self.k));
                if w as u64 * h as u64 <= 24_000_000 {
                    if k.starts_with("tuval:") { areas.push((k.clone(), w, h)) }
                    if let Some(n) = k.strip_prefix("film:").or_else(|| k.strip_prefix("durdu:")).and_then(|n| n.parse::<Id>().ok()) {
                        if let (false, Some(Some(f))) = (self.pics.contains_key(&(k.clone(), w, h)), self.films.get(&n)) {
                            if let Some((p, pw, ph)) = &f.frame { self.pics.insert((k.clone(), w, h), Arc::new(crate::media::scale(p, *pw, *ph, w, h))); }
                        }
                        continue;
                    }
                    near.insert((k.clone(), w, h));
                }
            }
        }
        if self.pics.values().map(|v| v.len()).sum::<usize>() > 6_000_000 {
            self.pics.retain(|k, _| near.contains(k));
        }
        for k in areas {
            let Some(b) = k.0[6..].parse().ok().and_then(|n: Id| self.boards.get_mut(&n)) else { continue };
            if !std::mem::take(&mut b.dirty) && self.pics.contains_key(&k) { continue }
            let p = b.shot(k.1, k.2);
            self.pics.retain(|q, _| q.0 != k.0);
            if let Some(p) = p { self.pics.insert(k, Arc::new(p)); }
        }
        for k in near {
            if self.pics.contains_key(&k) || self.decoding.contains(&k) {
                continue;
            }
            let (color, raw) = paint::tint(&k.0);
            let Some(b) = self.bytes.get(raw).cloned() else { continue };
            self.decoding.insert(k.clone());
            let db = self.ctx.fonts.db.clone();
            self.task(async move {
                let (w, h) = (k.1, k.2);
                What::Pic(k, tokio::task::spawn_blocking(move || paint::decode(&b, w, h, &db).map(|mut p| { if let Some([r, g, b]) = color { p.iter_mut().for_each(|x| (x[0], x[1], x[2]) = (r, g, b)) } p })).await.ok().flatten())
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
    fn has(&self, n: Id) -> bool {
        self.dom.as_ref().is_some_and(|d| n < d.nodes.len())
    }
    fn checked(&self, n: Id) -> bool {
        self.values.get(&n).map_or(self.attr(n, "checked").is_some(), |v| v == "1")
    }
    /// Kutu ya da seçenek düğmesini değiştirir; eski değerleri döndürür
    fn toggle(&mut self, n: Id) -> Option<Vec<(Id, String)>> {
        if self.tag(n) != "input" || self.attr(n, "disabled").is_some() { return None }
        let bit = |b: bool| if b { "1" } else { "0" }.to_string();
        let mut old = vec![(n, bit(self.checked(n)))];
        match self.kind(n).as_str() {
            "checkbox" => { let on = self.checked(n); self.values.insert(n, bit(!on)); }
            "radio" => {
                let (name, form) = (self.attr(n, "name"), self.form(n));
                let mut same = vec![];
                self.dom.as_ref()?.walk(0, &mut |d, x| { if x != n && d.tag(x) == "input" && d.attr(x, "type").is_some_and(|t| t.eq_ignore_ascii_case("radio")) && d.attr(x, "name") == name.as_deref() && name.is_some() { same.push(x) } true });
                for x in same {
                    if self.form(x) == form {
                        old.push((x, bit(self.checked(x))));
                        self.values.insert(x, "0".into());
                    }
                }
                self.values.insert(n, "1".into());
            }
            _ => return None,
        }
        self.soon(0);
        Some(old)
    }
    /// Seçim kutusu dahil, öğenin şimdiki değeri
    fn current(&self, n: Id) -> String {
        let Some(d) = self.dom.as_ref() else { return String::new() };
        match d.tag(n) {
            "select" => {
                if let Some(v) = self.values.get(&n) { return v.clone() }
                let mut o = vec![];
                d.walk(n, &mut |d, x| { if d.tag(x) == "option" { o.push(x) } true });
                o.iter().find(|x| d.attr(**x, "selected").is_some()).or(o.first()).map(|x| option_value(d, *x)).unwrap_or_default()
            }
            "input" if matches!(self.kind(n).as_str(), "checkbox" | "radio") => d.attr(n, "value").unwrap_or("on").into(),
            _ => self.value(n),
        }
    }
    fn changed(&mut self, n: Id) {
        if self.scripting {
            self.jobs.push_back(Job::Input(n, "input"));
            self.jobs.push_back(Job::Input(n, "change"));
        }
    }
    fn fill(&mut self, l: &crate::vault::Login) {
        // Sayfa bu arada değişmiş olabilir
        if self.own || crate::vault::host(self.addr.as_str()).as_ref() != Some(&l.host) || l.https && self.addr.scheme() != "https" { return }
        let mut all = vec![];
        self.d().walk(0, &mut |d, n| { if d.tag(n) == "input" && d.attr(n, "disabled").is_none() && d.attr(n, "readonly").is_none() { all.push(n) } true });
        let pass = all.iter().copied().find(|n| self.kind(*n) == "password" && self.attr(*n, "autocomplete").as_deref() != Some("new-password"));
        let texts: Vec<Id> = all.iter().copied().take_while(|n| Some(*n) != pass).filter(|n| matches!(self.kind(*n).as_str(), "" | "text" | "email" | "tel") && pass.is_none_or(|p| self.form(*n) == self.form(p))).collect();
        let named = |n: &&Id| { let t = ["autocomplete", "name", "id", "placeholder"].map(|a| self.attr(**n, a).unwrap_or_default().to_lowercase()).join(" "); ["user", "mail", "login", "kullan", "posta", "telefon", "phone"].iter().any(|w| t.contains(w)) };
        let user = texts.iter().find(named).or(texts.last().filter(|_| pass.is_some())).copied();
        for (n, v) in [(user, &l.user), (pass, &l.pass)] {
            if let Some(n) = n { self.values.insert(n, v.clone()); self.changed(n) }
        }
        self.soon(0);
    }
    /// Yazma işlemi değeri değiştirdiyse sayfaya bildirir
    fn edited(&mut self, f: impl FnOnce(&mut Self)) {
        let a = self.focus.map(|f| (f.0, self.value(f.0)));
        f(self);
        let b = self.focus.map(|f| (f.0, self.value(f.0)));
        if let (Some(a), Some(b)) = (&a, &b) {
            if a.0 == b.0 && a.1 != b.1 { self.typed = true; self.jobs.push_back(Job::Input(b.0, "input")); return }
        }
        self.moved(a.map(|a| a.0));
    }
    /// Odak değişti: eski öğeye change/blur, yenisine focus
    fn moved(&mut self, old: Option<Id>) {
        let new = self.focus.map(|f| f.0);
        if !self.scripting || old == new { return }
        if let Some(o) = old.filter(|_| std::mem::take(&mut self.typed)) { self.jobs.push_back(Job::Input(o, "change")) }
        self.jobs.push_back(Job::Focus(new));
    }
    fn leave(&mut self) {
        if let Some(o) = self.focus.take() { self.soon(0); self.moved(Some(o.0)) }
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
            let mut u = self.addr.clone();
            u.set_fragment((!f.is_empty()).then_some(f));
            if u != self.addr { self.shift_to(u, false) }
            return;
        }
        let Some(mut u) = self.resolve(h) else {
            let k = h.split(':').next().unwrap_or("").to_ascii_lowercase();
            if k == "javascript" {
                let code = net::unpercent(h.trim().get(11..).unwrap_or(""));
                if self.scripting { if self.csp.inline("") { self.jobs.push_back(Job::Code(code)) } } else { self.needs("Bu düğme JavaScript istiyor") }
                return;
            }
            (self.out)(Ev::Say(match k.as_str() { "mailto" => format!("E-posta: {}", h.get(7..).unwrap_or("")), _ => "Bu bağlantı türü güvenlik için açılmıyor.".into() }));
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
        let mut b = self.addr.clone();
        (a.set_fragment(None), b.set_fragment(None));
        if let (true, Some(f), false) = (a == b, u.fragment(), new) {
            let f = format!("#{f}");
            return self.follow(&f, false);
        }
        let from = (!self.own).then(|| self.url.clone());
        (self.out)(Ev::Open(Req { url: u, kind: Kind::Page, body: None, from, extra: None }, new));
    }

    fn click(&mut self, n: Id, x: f32, new: bool) {
        if self.dom.as_ref().is_none_or(|d| n >= d.nodes.len()) {
            return;
        }
        let old = self.focus.take();
        if old.is_some() {
            self.soon(0);
        }
        self.press(n, x, new);
        self.moved(old.map(|o| o.0));
    }
    fn press(&mut self, n: Id, x: f32, new: bool) {
        let off = self.attr(n, "disabled").is_some();
        match self.tag(n).as_str() {
            _ if off => {}
            "a" => {
                let h = self.attr(n, "href").unwrap_or_default();
                let new = new || self.attr(n, "target").is_some_and(|t| t == "_blank");
                self.follow(&h, new);
            }
            "video" => { let on = self.films.get(&n).is_some_and(|f| f.as_ref().is_some_and(|p| p.playing)); if !self.play(n, !on, false) { self.needs("Video") } }
            "iframe" => if let Some(u) = self.attr(n, "src") { self.follow(&u, true) },
            "label" => {
                let t = {
                    let Some(d) = self.dom.as_ref() else { return };
                    match d.attr(n, "for") {
                        Some(f) => d.by_id(f),
                        None => { let mut hit = None; d.walk(n, &mut |d, k| { if hit.is_none() && matches!(d.tag(k), "input" | "select" | "textarea") { hit = Some(k) } true }); hit }
                    }
                };
                if let Some(t) = t.filter(|t| self.tag(*t) != "label") {
                    if self.scripting { self.jobs.push_back(Job::Click { at: Some(t), hit: Some(t), x: 0.0, y: 0.0, new: false }) } else { self.click(t, 0.0, false) }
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
                    "checkbox" | "radio" => drop(self.toggle(n)),
                    "file" => self.needs("Dosya yükleme"),
                    "reset" => { let f = self.form(n); let l: Vec<Id> = self.values.keys().copied().filter(|v| self.form(*v) == f).collect(); for v in l { self.values.remove(&v); } self.soon(0) }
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
                    "button" => if !self.scripting { self.needs("Bu düğme JavaScript istiyor") },
                    _ => if self.form(n).is_some() { self.submit(Some(n), n) } else if !self.scripting { self.needs("Bu düğme JavaScript istiyor") },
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
        if self.scripting {
            if let Some(f) = self.focus.filter(|_| std::mem::take(&mut self.typed)) { self.jobs.push_back(Job::Input(f.0, "change")) }
            return self.jobs.push_back(Job::Submit(form, by));
        }
        self.send_form(by, form);
    }
    fn send_form(&mut self, by: Option<Id>, form: Id) {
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
        (self.out)(Ev::Open(Req { url: u, kind: Kind::Page, body: post.then(|| q.into_bytes()), from: (!self.own).then(|| self.url.clone()), extra: None }, false));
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
                d.deep(0, &mut |_, x| { l.push(x); true });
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

/// Bundan fazla betik (bayt, dosya) isteyen siteler tam motorda açılır
const HEAVY: usize = 24_000_000;
const MANY: usize = 900;

// ---- betik köprüsü ----

impl Page {
    fn d(&self) -> &Dom {
        self.dom.as_ref().expect("belge")
    }
    fn dm(&mut self) -> &mut Dom {
        self.dom.as_mut().expect("belge")
    }
    /// Belge betikle değişti
    fn touch(&mut self, styles: bool) {
        self.restyle |= styles;
        self.soon(16);
    }
    /// Kullanıcı az önce bir şey yaptı mı? Yeni sekme, pano gibi işler yalnızca o zaman yapılabilir.
    fn touched(&self) -> bool {
        self.gesture.elapsed() < Duration::from_secs(3)
    }
    fn styled(&self, n: Id) -> bool {
        let mut hit = false;
        self.d().deep(n, &mut |d, x| { hit |= matches!(d.tag(x), "style" | "link" | SHADE); !hit });
        hit
    }
    /// Alt ağacı boşaltır; betiğin elinde olmayan düğümlerin yeri geri kazanılır
    fn empty(&mut self, n: Id) {
        for k in self.d().nodes[n].kids.clone() {
            self.dm().detach(k);
            let mut held = false;
            self.d().deep(k, &mut |_, x| { held |= self.kept.contains(&x); !held });
            if !held {
                let mut gone = vec![];
                self.dm().release(k, &mut |x| gone.push(x));
                for x in gone {
                    self.values.remove(&x);
                    self.ran.remove(&x);
                    self.adopted.remove(&x);
                    if self.focus.is_some_and(|f| f.0 == x) { self.focus = None }
                }
            }
        }
        self.ids = None;
    }
    fn byid(&mut self, k: &str) -> Option<Id> {
        if self.ids.is_none() {
            let mut m = HashMap::new();
            self.d().walk(0, &mut |d, n| { if let Some(i) = d.attr(n, "id") { m.entry(i.to_string()).or_insert(n); } true });
            self.ids = Some(m);
        }
        self.ids.as_ref()?.get(k).copied()
    }
    fn selector(&mut self, q: &str) -> Option<Rc<Vec<Selector>>> {
        if let Some(r) = self.picks.get(q) { return r.clone() }
        let r = css::selectors(q, 0).filter(|l| !l.is_empty()).map(Rc::new);
        if self.picks.len() > 600 { self.picks.clear() }
        self.picks.insert(q.into(), r.clone());
        r
    }
    fn query(&mut self, root: Id, q: &str, one: bool) -> Option<Vec<Id>> {
        if !self.has(root) { return Some(vec![]) }
        // :scope, sorgunun yapıldığı öğedir
        let scoped = q.contains(":scope");
        let l = if scoped { self.selector(&q.replace(":scope", "[kizil-kapsam]"))? } else { self.selector(q)? };
        if scoped { self.dm().set_attr(root, "kizil-kapsam", Some("")) }
        let mut o = vec![];
        self.d().walk(root, &mut |d, n| {
            if n != root && d.is_elem(n) && !(one && !o.is_empty()) && l.iter().any(|s| s.matches(d, n)) { o.push(n) }
            !(one && !o.is_empty()) && (n == root || d.tag(n) != "template")
        });
        if scoped { self.dm().set_attr(root, "kizil-kapsam", None) }
        Some(o)
    }
    fn retitle(&mut self) {
        let Some(d) = self.dom.as_ref() else { return };
        let t = d.find("title").map(|t| d.text(t).split_whitespace().collect::<Vec<_>>().join(" ")).filter(|t| !t.is_empty()).unwrap_or_else(|| self.addr.host_str().unwrap_or("Kızıl").to_string());
        (self.out)(Ev::Title(t.chars().filter(|c| !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')).take(200).collect()));
    }
    /// Öğenin gösterdiği resmin anahtarı (canvas'ta çizmek ve yüklenme olayı için)
    fn picture(&self, n: Id) -> Option<Arc<str>> {
        let s = self.attr(n, "src").filter(|s| !s.trim().is_empty())?;
        if s.starts_with("data:") { return Some(s.as_str().into()) }
        self.url.join(s.trim()).ok().filter(|u| u.scheme().starts_with("http")).map(|u| u.as_str().into())
    }
    /// Betik bir resmin yüklenmesini istiyor; belgede olmasa da indirilir
    fn watch(&mut self, n: Id) {
        self.eyes.retain(|e| e.0 != n);
        let Some(k) = self.picture(n) else { return };
        match self.sizes.get(&k) {
            Some(s) => { let ok = s.w > 0.0; self.jobs.push_back(Job::Loaded(n, ok)) }
            None => { if self.eyes.len() < 5000 { self.eyes.push((n, k.clone())) } self.want(k) }
        }
    }
    fn seen(&mut self, k: &Arc<str>) {
        if !self.scripting { return }
        let ok = self.sizes.get(k).is_some_and(|s| s.w > 0.0);
        let (now, rest): (Vec<_>, Vec<_>) = std::mem::take(&mut self.eyes).into_iter().partition(|e| e.1 == *k);
        self.eyes = rest;
        for (n, _) in now { self.jobs.push_back(Job::Loaded(n, ok)) }
    }
    /// Çizim alanı; ilk istendiğinde öğenin boyutuyla kurulur
    fn board(&mut self, n: Id) -> Option<&mut Board> {
        if !self.has(n) || self.tag(n) != "canvas" { return None }
        let (w, h) = (side(self.d(), n, "width", 300), side(self.d(), n, "height", 150));
        let old = self.boards.get(&n).map(|b| (b.pix.width(), b.pix.height()));
        if old != Some((w.clamp(1, 16384), h.clamp(1, 16384))) {
            let used: usize = self.boards.iter().filter(|b| *b.0 != n).map(|b| b.1.len()).sum();
            if used + w as usize * h as usize > canvas::MOST { return None }
            self.boards.insert(n, Board::new(w, h)?);
        }
        self.boards.get_mut(&n)
    }
    fn draw(&mut self, n: Id, cmds: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(cmds) else { return };
        if self.board(n).is_none() { return }
        let Some(mut b) = self.boards.remove(&n) else { return };
        let mut sh = std::mem::replace(&mut self.sh, Shaper::new(self.ctx.fonts.clone()));
        b.run(&v, &mut sh, &mut |i| self.source(i, n));
        self.sh = sh;
        self.boards.insert(n, b);
        if self.frame.is_none() { self.frame = Some(Instant::now() + Duration::from_millis(15)) }
    }
    /// Çizimde kullanılacak resim: <img> ya da başka bir <canvas>
    fn source(&mut self, n: Id, me: Id) -> Option<(Arc<resvg::tiny_skia::Pixmap>, bool)> {
        if !self.has(n) || n == me { return None }
        if self.tag(n) == "canvas" { let b = self.boards.get(&n)?; return Some((Arc::new(b.pix.clone()), b.taint)) }
        let k = self.picture(n)?;
        let far = !k.starts_with("data:") && Url::parse(&k).ok().is_none_or(|u| u.origin() != self.addr.origin());
        if let Some(p) = self.stock.get(&k) { return Some((p.clone(), far)) }
        let (s, b) = (self.sizes.get(&k)?, self.bytes.get(&k)?.clone());
        let (w, h) = (s.w.round() as u32, s.h.round() as u32);
        if w == 0 || h == 0 || w as usize * h as usize > canvas::MOST { return None }
        let p = Arc::new(canvas::from_pixels(&paint::decode(&b, w, h, &self.ctx.fonts.db)?, w, h)?);
        if self.stock.values().map(|p| p.width() as usize * p.height() as usize).sum::<usize>() > canvas::MOST / 2 { self.stock.clear() }
        self.stock.insert(k, p.clone());
        Some((p, far))
    }
    /// getComputedStyle
    fn look(&mut self, n: Id, k: &str) -> Option<String> {
        if !self.has(n) || !self.d().is_elem(n) { return None }
        self.fresh();
        let mut up = vec![n];
        while let Some(p) = self.d().over(up[up.len() - 1]).filter(|p| self.d().is_elem(*p)) { up.push(p) }
        let mut s = Rc::new(Style::root());
        let c = self.cascade.as_ref()?;
        for x in up.into_iter().rev() {
            s = match self.looks.get(&x) {
                Some(s) => s.clone(),
                None => { let v = Rc::new(c.style(self.dom.as_ref()?, x, &s).0); self.looks.insert(x, v.clone()); v }
            };
        }
        let r = self.rects.get(&n).copied();
        style::text(&s, k, r.map(|r| (r[2], r[3])), Env { rem: 16.0, vw: self.vw, vh: self.vh })
    }
    fn shelf<R>(&self, session: bool, f: impl FnOnce(&mut HashMap<String, String>) -> R) -> R {
        let k = format!("{}{}", if session { format!("{:?} ", std::thread::current().id()) } else { String::new() }, self.addr.origin().ascii_serialization());
        let mut m = self.ctx.shelf.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 400 && !m.contains_key(&k) { m.clear() }
        f(m.entry(k).or_default())
    }
    fn fetch(&mut self, i: u32, method: String, u: String, heads: String, ctype: String, body: Option<String>) {
        let url = self.url.join(&u).map_err(|_| "adres geçersiz".to_string());
        let heads = heads.lines().filter_map(|l| l.split_once(": ").map(|(a, b)| (a.to_string(), b.to_string()))).collect();
        let (n, from) = (self.ctx.net.clone(), self.addr.clone());
        self.task(async move {
            What::Fetch(i, match url {
                Ok(url) => n.fetch(Req { url, kind: Kind::Fetch, body: body.map(String::into_bytes), from: Some(from), extra: Some(Box::new(net::Extra { method, heads, ctype })) }).await,
                Err(e) => Err(e),
            })
        });
    }
    /// location.href = …
    fn navigate(&mut self, h: &str, replace: bool) {
        let Some(u) = self.url.join(h.trim()).ok().filter(|u| matches!(u.scheme(), "http" | "https")) else { return };
        let (mut a, mut b) = (u.clone(), self.addr.clone());
        (a.set_fragment(None), b.set_fragment(None));
        if a == b && u.fragment().is_some() && u != self.addr {
            let f = net::unpercent(u.fragment().unwrap_or(""));
            if let Some(y) = self.last.as_ref().and_then(|l| l.1.list.anchors.get(&f).copied()) { (self.out)(Ev::Scroll(y)) }
            return self.shift_to(u, replace);
        }
        let r = Req::new(u, Kind::Page, Some(self.addr.clone()));
        if self.touched() && !replace { return (self.out)(Ev::Open(r, false)) }
        // Kendiliğinden yönlendirme: ev ağına gidemez, sonsuza kadar da süremez
        if net::is_local(&r.url) && !net::is_local(&self.addr) { return }
        self.refresh += 1;
        if self.refresh > 6 { return self.needs("Sayfa sürekli yenileniyor") }
        self.swap = true;
        self.load(r);
    }
    /// history.pushState / replaceState
    fn push(&mut self, u: &str, replace: bool) -> bool {
        let Ok(u) = self.url.join(u.trim()) else { return false };
        if u.origin() != self.addr.origin() { return false }
        self.shift(u.clone());
        (self.out)(Ev::Moved(u, !replace));
        true
    }
    fn shift(&mut self, u: Url) {
        if u.origin() != self.addr.origin() { return }
        if self.url == self.addr { self.url = u.clone() }
        self.addr = u;
    }
    fn shift_to(&mut self, u: Url, replace: bool) {
        let old = self.addr.to_string();
        self.shift(u.clone());
        if self.scripting { self.jobs.push_back(Job::Hash(old, u.to_string())) }
        (self.out)(Ev::Moved(u, !replace));
    }
    /// Öğenin KızılFire'ın oynatabileceği (MP4) kaynağı
    fn mp4_source(&self, n: Id) -> Option<Url> {
        let d = self.dom.as_ref()?;
        let mp4 = |src: &str, kind: &str| {
            let u = self.url.join(src.trim()).ok().filter(|u| u.scheme().starts_with("http"))?;
            let path = u.path().to_ascii_lowercase();
            (kind.trim().to_ascii_lowercase().starts_with("video/mp4") || kind.is_empty() && (path.ends_with(".mp4") || path.ends_with(".m4v"))).then_some(u)
        };
        if let Some(s) = d.attr(n, "src").filter(|s| !s.trim().is_empty()) { return mp4(s, "") }
        d.elem_kids(n).filter(|k| d.tag(*k) == "source").find_map(|k| mp4(d.attr(k, "src")?, d.attr(k, "type").unwrap_or("")))
    }
    /// Videoyu oynatır ya da durdurur. false: KızılFire bunu oynatamaz.
    fn play(&mut self, n: Id, on: bool, muted: bool) -> bool {
        if !self.has(n) || self.own { return false }
        match self.films.get_mut(&n) {
            Some(Some(p)) => { p.set(on); self.label_film(n) }
            Some(None) => {}
            None if !on => {}
            None => {
                let Some(u) = self.mp4_source(n) else { return false };
                if self.films.len() >= 4 { return false }
                self.films.insert(n, None);
                let (net, from) = (self.ctx.net.clone(), self.url.clone());
                self.task(async move {
                    let r = net.get(Req { url: u, kind: Kind::Media, body: None, from: Some(from), extra: None }).await;
                    let r = match r {
                        Ok(r) if r.status == 200 => tokio::task::spawn_blocking(move || crate::media::open(r.body).map(Arc::new)).await.unwrap_or_else(|_| Err("video okunamadı".into())),
                        Ok(r) => Err(format!("video alınamadı ({})", r.status)),
                        Err(e) => Err(e),
                    };
                    What::Film(n, muted, r)
                });
            }
        }
        true
    }
    /// Oynayan ve duran video ayrı anahtar taşır: duranın üstüne oynat düğmesi çizilir
    fn label_film(&mut self, n: Id) {
        let Some(Some(p)) = self.films.get(&n) else { return };
        let (now, old) = if p.playing { ("film", "durdu") } else { ("durdu", "film") };
        let size = Natural { w: p.movie.w as f32, h: p.movie.h as f32 };
        let old: Arc<str> = format!("{old}:{n}").into();
        self.sizes.remove(&old);
        self.sizes.insert(format!("{now}:{n}").into(), size);
        self.pics.retain(|k, _| k.0 != old);
        self.soon(0);
    }
    fn framed(&mut self, n: Id) {
        let Some(Some(p)) = self.films.get_mut(&n) else { return };
        if p.ended.swap(false, std::sync::atomic::Ordering::AcqRel) {
            p.playing = false;
            self.label_film(n);
        }
        let Some(Some(p)) = self.films.get_mut(&n) else { return };
        let Some(f) = p.slot.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
        p.frame = Some(f);
        let (a, b) = (format!("film:{n}"), format!("durdu:{n}"));
        self.pics.retain(|k, _| *k.0 != *a && *k.0 != *b);
        if self.shown {
            self.pictures();
            self.send();
        }
    }
    fn needs(&mut self, why: &str) {
        if self.own || self.leaving || self.judged && !self.touched() { return }
        self.judged = true;
        (self.out)(Ev::Need(why.into(), true));
    }
    fn complain(&mut self, e: &str) {
        self.faults += 1;
        if cfg!(feature = "cek") { eprintln!("betik: {}", e.chars().take(400).collect::<String>()) }
    }
    fn quit(&mut self) {
        self.scripting = false;
        (self.jobs, self.queue, self.timers, self.loose) = (VecDeque::new(), VecDeque::new(), vec![], vec![]);
        (self.types, self.kept, self.ran) = (HashSet::new(), HashSet::new(), HashSet::new());
        (self.ids, self.judge, self.over, self.typed, self.restyle) = (None, None, None, false, false);
        (self.glance, self.glanced, self.leaving) = (None, false, false);
        (self.phase, self.heavy, self.files, self.faults, self.coming, self.says, self.first) = (0, 0, 0, 0, 0, 0, 0);
        (self.brought, self.bases, self.atlas, self.pass) = (HashSet::new(), vec![], vec![], String::new());
        self.solid = HashSet::new();
        (self.boards, self.stock, self.frame, self.eyes) = (HashMap::new(), HashMap::new(), None, vec![]);
        self.films = HashMap::new();
        (self.rects, self.order, self.born, self.mem0) = (HashMap::new(), vec![], Instant::now(), crate::MEM.allocated());
    }
    /// Betik motoru durduruldu; sayfa göründüğü hâliyle kalır
    fn give_up(&mut self) {
        if self.dom.is_none() { panic!("belge kayboldu") }
        let first = self.first;
        self.quit();
        (self.first, self.faults) = (first, 1);
        self.judge = Some(Instant::now() + Duration::from_millis(300));
        self.soon(0);
    }

    /// Betik öğesi çalıştırılacaksa türü: (modül mü)
    fn runnable(&self, n: Id) -> Option<bool> {
        let d = self.d();
        let t = d.attr(n, "type").or_else(|| d.attr(n, "language")).unwrap_or("").trim().to_ascii_lowercase();
        match t.split(';').next().unwrap_or("").trim() {
            "" | "text/javascript" | "application/javascript" | "application/x-javascript" | "text/ecmascript" | "application/ecmascript" | "javascript" | "text/jscript" => Some(false),
            "module" => Some(true),
            _ => None,
        }
    }
    fn fetch_script(&mut self, n: Id, h: &str) -> bool {
        let Ok(u) = self.url.join(h.trim()) else { return false };
        let nonce = self.attr(n, "nonce").unwrap_or_default();
        if !matches!(u.scheme(), "http" | "https") || !self.csp.from(&u, &self.addr, &nonce) || self.heavy > HEAVY { return false }
        let sum = self.attr(n, "integrity").unwrap_or_default();
        let (net, from) = (self.ctx.net.clone(), self.addr.clone());
        self.total += 1;
        self.task(async move {
            let r = tokio::time::timeout(Duration::from_secs(20), net.get(Req::new(u, Kind::Script, Some(from)))).await;
            What::Script(n, r.ok().and_then(Result::ok).filter(|r| r.status == 200 && !r.mime().contains("html") && intact(&sum, &r.body)).map(|r| decode_text(&r.body, r.head.get("content-type").filter(|c| c.contains("charset")).map_or("charset=utf-8", String::as_str))))
        });
        true
    }
    /// Betiğin adresi: dosyaysa kendi adresi, değilse belgenin kökü
    fn script_at(&self, n: Id) -> String {
        self.attr(n, "src").and_then(|h| self.url.join(h.trim()).ok()).unwrap_or_else(|| self.url.clone()).to_string()
    }
    fn base_no(&mut self, at: &str) -> usize {
        let at = if at.is_empty() { self.url.as_str() } else { at };
        self.bases.iter().position(|b| b == at).unwrap_or_else(|| { self.bases.push(at.into()); self.bases.len() - 1 })
    }
    /// <script type=importmap>
    fn chart(&mut self, t: &str) {
        let Ok(v) = serde_json::from_str::<serde_json::Value>(t) else { return self.complain("içe aktarma haritası okunamadı") };
        let mut add = |scope: String, m: &serde_json::Value| for (k, u) in m.as_object().into_iter().flatten() {
            let key = if k.starts_with(['/', '.']) { self.url.join(k).map_or(k.clone(), String::from) } else { k.clone() };
            if let Some(u) = u.as_str().and_then(|u| self.url.join(u).ok()).filter(|_| self.atlas.len() < 5000) { self.atlas.push((scope.clone(), key, u.into())) }
        };
        add(String::new(), &v["imports"]);
        for (s, m) in v["scopes"].as_object().into_iter().flatten() { if let Ok(s) = self.url.join(s) { add(s.into(), m) } }
    }
    /// İçe aktarma adını tam adrese çevirir
    fn locate(&self, name: &str, by: &str) -> Option<String> {
        let base = Url::parse(by).unwrap_or_else(|_| self.url.clone());
        let full = if name.starts_with(['/', '.']) { base.join(name).ok() } else { Url::parse(name).ok() }.map(String::from);
        let key = full.as_deref().unwrap_or(name);
        let mut best: Option<((usize, usize), String)> = None;
        for (scope, k, u) in &self.atlas {
            let inside = scope.is_empty() || by == scope || scope.ends_with('/') && by.starts_with(scope.as_str());
            let to = if k == key { Some(u.clone()) } else if k.ends_with('/') && key.starts_with(k.as_str()) { Some(format!("{u}{}", &key[k.len()..])) } else { None };
            if let Some(to) = to.filter(|_| inside) { if best.as_ref().is_none_or(|b| b.0 < (scope.len(), k.len())) { best = Some(((scope.len(), k.len()), to)) } }
        }
        best.map(|b| b.1).or(full).filter(|u| u.starts_with("http") || u.starts_with("data:"))
    }
    /// Modül dosyasını bir kez ister. Başka kaynaktan yalnızca o site izin verirse okunur.
    fn bring(&mut self, u: &str) {
        if !self.brought.insert(u.to_string()) { return }
        self.coming += 1;
        self.total += 1;
        let key = u.to_string();
        let ok = Url::parse(u).ok().filter(|u| u.scheme() == "data" || matches!(u.scheme(), "http" | "https") && self.csp.from(u, &self.addr, &self.pass) && self.brought.len() <= 3000);
        let (net, from) = (self.ctx.net.clone(), self.addr.clone());
        self.task(async move {
            let Some(url) = ok else { return What::Module(key, None, false) };
            if url.scheme() == "data" { let got = data_url(url.as_str()).map(|b| (key.clone(), decode_text(&b, "charset=utf-8"))); return What::Module(key, got, false) }
            let q = Req { url, kind: Kind::Fetch, body: None, from: Some(from), extra: Some(Box::new(net::Extra { method: "GET".into(), heads: vec![], ctype: String::new() })) };
            let r = tokio::time::timeout(Duration::from_secs(20), net.fetch(q)).await.ok().and_then(Result::ok).filter(|r| r.status == 200 && !r.mime().contains("html"));
            let json = r.as_ref().is_some_and(|r| r.mime().contains("json"));
            What::Module(key, r.map(|r| (r.url.to_string(), decode_text(&r.body, "charset=utf-8"))), json)
        });
    }
    /// Sayfadaki bir modülün bütün dosyaları hazır (ya da alınamadı)
    fn graphed(&mut self, n: Id, ok: bool) {
        if let Some(q) = self.queue.iter_mut().find(|q| q.0 == n && matches!(q.1, Src::Wait)) { q.1 = if ok { Src::Mod } else { Src::Bad }; return }
        self.loose.retain(|l| *l != n);
        if ok { self.jobs.push_back(Job::Run(n)) }
        self.jobs.push_back(Job::Loaded(n, ok));
    }
    /// Modül öğesini hazırlığa alır; false: sitenin kuralı izin vermiyor
    fn module(&mut self, n: Id) -> bool {
        let nonce = self.attr(n, "nonce").unwrap_or_default();
        if !nonce.is_empty() { self.pass = nonce.clone() }
        match self.attr(n, "src") {
            Some(h) => {
                let Some(u) = self.url.join(h.trim()).ok().filter(|u| self.csp.from(u, &self.addr, &nonce)) else { return false };
                self.jobs.push_back(Job::Graph(n, u.into(), None));
            }
            None => {
                if !self.csp.inline(&nonce) { return false }
                let t = self.d().text(n);
                self.jobs.push_back(Job::Graph(n, self.url.to_string(), Some(t)));
            }
        }
        true
    }
    /// Sayfadaki betikleri çalışma sırasına koyar: önce sıradakiler, sonra defer olanlar; async olanlar gelince
    fn collect(&mut self) {
        let mut l = vec![];
        self.d().walk(0, &mut |d, n| { if d.tag(n) == "script" { l.push(n) } d.tag(n) != "template" });
        let (mut sync, mut late) = (VecDeque::new(), VecDeque::new());
        self.jobs.push_back(Job::Boot);
        for n in l {
            self.ran.insert(n);
            match self.runnable(n) {
                None => { if self.attr(n, "type").is_some_and(|t| t.trim().eq_ignore_ascii_case("importmap")) { let t = self.d().text(n); self.chart(&t) } continue }
                Some(true) => {
                    let ok = self.module(n);
                    if ok && self.attr(n, "async").is_some() { self.loose.push(n) } else { late.push_back((n, if ok { Src::Wait } else { Src::Bad })) }
                    continue;
                }
                // Modül bilen motor, eski tarayıcılar için konan kopyayı atlar
                Some(false) => if self.attr(n, "nomodule").is_some() { continue },
            }
            if let Some(h) = self.attr(n, "src") {
                let ok = self.fetch_script(n, &h);
                if ok && self.attr(n, "async").is_some() { self.loose.push(n); continue }
                let s = (n, if ok { Src::Wait } else { Src::Bad });
                if self.attr(n, "defer").is_some() { late.push_back(s) } else { sync.push_back(s) }
            } else if self.csp.inline(&self.attr(n, "nonce").unwrap_or_default()) {
                sync.push_back((n, Src::Got(self.d().text(n))));
            }
        }
        sync.append(&mut late);
        self.queue = sync;
        // Satır içi olay öznitelikleri (onclick="…") de dinleyicidir
        let mut t = vec![];
        self.d().walk(0, &mut |d, n| { if let Data::Elem { attrs, .. } = &d.nodes[n].data { t.extend(attrs.iter().filter_map(|a| a.0.strip_prefix("on")).map(String::from)) } true });
        self.types.extend(t.into_iter().filter(|t| t.len() < 24));
        let mut l = vec![];
        self.d().walk(0, &mut |d, n| { if d.tag(n) == "img" && (d.attr(n, "onload").is_some() || d.attr(n, "onerror").is_some()) { l.push(n) } true });
        for n in l { self.watch(n) }
    }
    /// Betiğin belgeye eklediği betikler: satır içi olanlar hemen çalıştırılmak üzere döner
    fn inserted(&mut self, n: Id) -> Vec<(Id, String)> {
        let mut l = vec![];
        if !self.has(n) { return vec![] }
        self.d().walk(n, &mut |d, x| { if d.tag(x) == "script" { l.push(x) } true });
        let mut o = vec![];
        for x in l {
            if self.ran.contains(&x) { continue }
            match self.runnable(x) {
                None => { if self.attr(x, "type").is_some_and(|t| t.trim().eq_ignore_ascii_case("importmap")) { self.ran.insert(x); let t = self.d().text(x); self.chart(&t) } continue }
                Some(true) => { if self.attr(x, "src").is_some() || !self.d().text(x).trim().is_empty() { self.ran.insert(x); if self.module(x) { self.loose.push(x) } else { self.jobs.push_back(Job::Loaded(x, false)) } } continue }
                Some(false) => if self.attr(x, "nomodule").is_some() { continue },
            }
            if let Some(h) = self.attr(x, "src") {
                self.ran.insert(x);
                if self.fetch_script(x, &h) { self.loose.push(x) } else { self.jobs.push_back(Job::Loaded(x, false)) }
            } else {
                let t = self.d().text(x);
                if t.trim().is_empty() { continue }
                self.ran.insert(x);
                // Çalışan bir betiğin eklediği satır içi kod, onun yetkisiyle çalışır
                if self.csp.inline(&self.attr(x, "nonce").unwrap_or_default()) { o.push((x, t)) }
            }
        }
        o
    }

    /// Canlandırmayla açılacak bölümler gizli mi kaldı?
    fn veiled(&self) -> bool {
        self.last.as_ref().is_some_and(|(_, s)| s.list.veil.0 > 60 && s.list.veil.0 > s.list.veil.1)
    }
    /// Sayfanın asıl içeriği 3B bir çizim mi?
    fn embeds(&self) -> Option<&'static str> {
        self.solid.iter().any(|n| self.rects.get(n).is_some_and(|r| r[2] * r[3] >= self.vw * self.vh * 0.3)).then_some("Sayfada 3B çizim var")
    }
    /// Yazısı az ama görünür içeriği olan sayfa mı: çizim alanı, resim ya da yazı kutusu?
    fn drawn(&self) -> bool {
        self.boards.keys().any(|n| self.rects.get(n).is_some_and(|r| r[2] >= 200.0 && r[3] >= 100.0))
            || self.last.as_ref().is_some_and(|l| l.1.list.items.iter().any(|i| matches!(i, It::Img(r, ..) if r.w * r.h >= 20_000.0)) || l.1.list.hits.iter().any(|h| self.editable(h.1)))
    }
    /// Sayfa oturduktan sonra: bizim motor bu sayfaya yetti mi?
    fn verdict(&mut self) {
        if self.own { return }
        let Some((_, s)) = &self.last else {
            if self.shown { self.judge = Some(Instant::now() + Duration::from_millis(500)) }
            return;
        };
        let (n, low) = words_in(&s.list);
        let scripts = self.scripting || self.faults > 0 || self.d().find("script").is_some();
        if self.scripting && self.first > 400 && n * 5 < self.first * 2 {
            // Betikler sayfayı boşalttı: aynı sayfa betiksiz, olduğu gibi gösterilir
            let (u, src) = (self.addr.clone(), std::mem::take(&mut self.src));
            self.plain = true;
            return self.open(u, &src, false);
        }
        self.src = String::new();
        let title = self.d().find("title").map(|t| self.d().text(t).to_lowercase()).unwrap_or_default();
        let any = |t: &str, l: &[&str]| l.iter().any(|x| t.contains(x));
        let pass = { let mut hit = false; self.d().deep(0, &mut |d, x| { hit |= d.tag(x) == "input" && d.attr(x, "type").is_some_and(|t| t.eq_ignore_ascii_case("password")) && (!self.scripting || self.rects.get(&x).is_some_and(|r| r[2] > 20.0 && r[3] > 8.0)); !hit }); hit };
        if any(&title, &["just a moment", "attention required", "bir dakika", "are you a robot", "robot check", "human verification", "security check"]) || n < 1500 && any(&low, &["verify you are human", "verify you're not a robot", "not a robot", "robot değil", "robot olmad", "insan olduğunuzu"]) {
            self.needs("Site robot denetimi yapıyor");
        } else if n < 1800 && low.contains("javascript") && any(&low, &["enable", "disabled", "requires", "required", "need", "turn on", "etkin", "gerek", "açık", "açın", "devre"]) {
            self.needs("Site tam JavaScript desteği istiyor");
        } else if scripts && (n < 25 && !self.drawn() || n < 250 && !self.drawn() && (self.faults > 0 || !self.scripting)) {
            self.needs("Sayfa KızılFire'da boş kaldı");
        } else if let Some(w) = self.embeds() {
            self.needs(w);
        } else if self.veiled() {
            self.needs(VEIL);
        } else if self.faults > 3 && n < 400 {
            self.needs("Sitenin betikleri KızılFire'da hata verdi");
        } else if pass && !net::is_local(&self.addr) {
            // Sayfa çalışır ama oturum program kapanınca silinir; seçim kullanıcının
            if !self.judged { self.judged = true; (self.out)(Ev::Need("KızılFire oturumu program kapanınca unutur".into(), false)) }
        }
    }
}

const VEIL: &str = "Sayfanın bir bölümü KızılFire'da görünmüyor";
/// Görünen metnin uzunluğu ve küçük harfli ilk bölümü
fn words_in(l: &List) -> (usize, String) {
    let (mut n, mut o) = (0, String::new());
    for i in l.items.iter().chain(&l.fixed) {
        if let It::Text { text, .. } = i {
            n += text.trim().len();
            if o.len() < 4000 { o.push_str(&text.to_lowercase()); o.push(' ') }
        }
    }
    (n, o)
}

/// Alt kaynak bütünlüğü (integrity="sha384-…"): dosya değiştirilmişse çalıştırılmaz
fn intact(want: &str, b: &[u8]) -> bool {
    let l: Vec<(&str, &str)> = want.split_whitespace().filter_map(|w| w.split_once('-')).filter(|w| matches!(w.0, "sha256" | "sha384" | "sha512")).collect();
    let Some(best) = l.iter().map(|w| w.0).max() else { return true };
    let a = match best { "sha512" => &ring::digest::SHA512, "sha384" => &ring::digest::SHA384, _ => &ring::digest::SHA256 };
    let d = ring::digest::digest(a, b);
    l.iter().filter(|w| w.0 == best).any(|w| data_url(&format!("data:;base64,{}", w.1.split('?').next().unwrap_or(""))).is_some_and(|x| x == d.as_ref()))
}

// ---- yardımcılar ----

pub fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

/// CSS içindeki göreli resim adreslerini dosyanın kendi adresine göre tamamlar
/// Çizim alanının öznitelikteki eni ya da boyu
fn side(d: &Dom, n: Id, a: &str, or: u32) -> u32 {
    d.attr(n, a).and_then(|v| v.trim().trim_end_matches("px").parse::<f32>().ok()).filter(|v| *v >= 0.0).map_or(or, |v| v.min(1e6) as u32)
}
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
        (Arc::new(Ctx { net: Net::new("system"), fonts: f.clone(), rt: rt.handle().clone(), js: AtomicBool::new(true), shelf: Default::default() }), rt)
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
            ("çok gölge", format!("<div style='text-shadow:{}0 0 60px red'>{}</div>", n("0 0 60px red,", 7), n("<p>merhaba dünya merhaba dünya merhaba dünya merhaba dünya</p>", 500))),
            ("çok çizgi", format!("<style>p{{border:1px dotted;border-radius:9px;margin:0;line-height:3px}}</style>{}", n("<p>a</p>", 500))),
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

    /// Küçük bir sunucu: yol → (başlıklar, gövde). Gelen isteklerin tamamını kaydeder.
    fn serve(f: impl Fn(&str) -> (String, String) + Send + Sync + 'static) -> (u16, Arc<std::sync::Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        let log: Arc<std::sync::Mutex<Vec<String>>> = Arc::default();
        let (g, f) = (log.clone(), Arc::new(f));
        std::thread::spawn(move || for c in l.incoming() {
            let (Ok(mut c), g, f) = (c, g.clone(), f.clone()) else { continue };
            std::thread::spawn(move || {
                let mut b = vec![0; 65536];
                let n = c.read(&mut b).unwrap_or(0);
                let q = String::from_utf8_lossy(&b[..n]).into_owned();
                let path = q.split(' ').nth(1).unwrap_or("/").to_string();
                g.lock().unwrap().push(q);
                let (h, body) = f(&path);
                let _ = write!(c, "HTTP/1.1 200 OK\r\n{h}Content-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            });
        });
        (p, log)
    }
    /// Sayfayı betikleriyle açar; `until` görünene ya da süre dolana kadar bekler. (son sahnenin metni, öteki olaylar)
    fn play(addr: &str, head: &[(&str, &str)], html: &str, clicks: &[&str], until: &str, secs: u64) -> (String, Vec<String>) {
        let (tx, rx) = channel();
        let p = start(ctx().0, false, move |e| drop(tx.send(e)));
        p.send(Cmd::Size(900.0, 600.0, 1.0)).unwrap();
        let mut h: HashMap<String, String> = head.iter().map(|x| (x.0.into(), x.1.into())).collect();
        h.insert("content-type".into(), "text/html; charset=utf-8".into());
        p.send(Cmd::Net(0, What::Page(Ok(Resp { url: Url::parse(addr).unwrap(), status: 200, head: h, body: html.as_bytes().to_vec(), file: None }), Url::parse(addr).unwrap()))).unwrap();
        let (mut last, mut other, mut clicks) = (String::new(), vec![], clicks.iter());
        let end = Instant::now() + Duration::from_secs(secs);
        let mut next = clicks.next();
        let mut scene: Option<Arc<Scene>> = None;
        while Instant::now() < end {
            let e = rx.recv_timeout(Duration::from_millis(400));
            if let (Err(_), Some(s), Some(c)) = (&e, &scene, next) {
                if let Some((x, y)) = s.list.items.iter().find_map(|i| if let It::Text { x, base, text, .. } = i { text.contains(*c).then_some((*x + 2.0, *base - 3.0)) } else { None }) {
                    let node = s.list.hits.iter().rev().find(|h| h.0.has(x, y)).map(|h| h.1);
                    p.send(Cmd::Click { node, x, y, new: false }).unwrap();
                    next = clicks.next();
                }
            }
            let Ok(e) = e else { continue };
            match e {
                Ev::Scene(s) => {
                    last = s.list.items.iter().chain(&s.list.fixed).filter_map(|i| if let It::Text { text, .. } = i { Some(text.to_string()) } else { None }).collect::<Vec<_>>().join(" ");
                    scene = Some(s);
                    if next.is_none() && !until.is_empty() && last.contains(until) { break }
                }
                Ev::Need(w, must) => { if !must { other.push(format!("öneri {w}")); continue } other.push(format!("gerek {w}")); if until == "gerek" { break } }
                Ev::Open(r, n) => { other.push(format!("aç {} {n}", r.url)); if until == "aç" { break } }
                Ev::Moved(u, n) => other.push(format!("adres {u} {n}")),
                Ev::Title(t) => other.push(format!("başlık {t}")),
                Ev::Say(t) => other.push(format!("ileti {t}")),
                Ev::Crash => { other.push("ÇÖKTÜ".into()); break }
                _ => {}
            }
        }
        (last, other)
    }

    #[test]
    fn scripts_run() {
        let (t, o) = play("https://deneme.test/a/", &[], "<title>ilk</title><button id=b>bas</button><p id=o>boş</p><noscript>betiksiz</noscript><script>let n=0;b.onclick=e=>{n++;o.textContent='sayı '+n;if(n==1)setTimeout(()=>{document.title='yeni';history.pushState({},'','?s=2');o.textContent='bitti '+location.search},50)}</script>", &["bas"], "bitti ?s=2", 10);
        assert!(t.contains("bitti ?s=2") && !t.contains("betiksiz"), "{t} {o:?}");
        assert!(o.contains(&"başlık yeni".to_string()) && o.contains(&"adres https://deneme.test/a/?s=2 true".to_string()), "{o:?}");
        // Dinleyici engellerse bağlantı açılmaz; engellemezse açılır
        let (_, o) = play("https://deneme.test/", &[], "<a href=/x onclick='return false'>dur</a><br><a href=/y>geç</a>", &["dur", "geç"], "aç", 10);
        assert_eq!(o.iter().filter(|x| x.starts_with("aç")).collect::<Vec<_>>(), ["aç https://deneme.test/y false"]);
        // Form: submit olayı ve betiğin değiştirdiği değer
        let (_, o) = play("https://deneme.test/", &[], "<form action=/ara><input name=q value=a><button>Gönder</button></form><script>document.forms[0].addEventListener('submit',e=>{e.target.elements.q.value='ç'})</script>", &["Gönder"], "aç", 10);
        assert!(o.iter().any(|x| x == "aç https://deneme.test/ara?q=%C3%A7 false"), "{o:?}");
    }

    #[test]
    fn logins_are_filled() {
        let run = |addr: &str, host: &str| {
            let (tx, rx) = channel();
            let p = start(ctx().0, false, move |e| drop(tx.send(e)));
            p.send(Cmd::Size(900.0, 600.0, 1.0)).unwrap();
            let u = Url::parse(addr).unwrap();
            let html = "<form><input name=ara></form><form><input name=eposta><input type=password name=p></form><p id=o></p><script>document.querySelector('[type=password]').addEventListener('input',e=>{o.textContent='olay '+e.target.value.length})</script>";
            let head = [("content-type".to_string(), "text/html".to_string())].into();
            p.send(Cmd::Net(0, What::Page(Ok(Resp { url: u.clone(), status: 200, head, body: html.into(), file: None }), u))).unwrap();
            // Betikler dinlemeye başlasın
            std::thread::sleep(Duration::from_millis(1500));
            p.send(Cmd::Fill(Box::new(crate::vault::Login { host: host.into(), https: true, user: "ali".into(), pass: "dört".into() }))).unwrap();
            let (mut t, end) = (String::new(), Instant::now() + Duration::from_secs(4));
            while let Ok(e) = rx.recv_timeout(end.saturating_duration_since(Instant::now())) {
                if let Ev::Scene(s) = e { t = s.list.items.iter().filter_map(|i| if let It::Text { text, .. } = i { Some(text.to_string()) } else { None }).collect::<Vec<_>>().join(" ") }
                if t.contains("olay") { break }
            }
            t
        };
        assert_eq!(run("https://www.deneme.test/giris", "deneme.test").trim(), "ali •••• olay 4");
        for (a, h) in [("https://kotu.test/", "deneme.test"), ("http://deneme.test/", "deneme.test")] { assert_eq!(run(a, h).trim(), "", "{a}") }
    }

    #[test]
    fn scripts_are_limited() {
        let deep = "[".repeat(200_000);
        let chain = "!".repeat(500_000);
        let cases: Vec<(&str, String)> = vec![
            ("sonsuz döngü", "for(;;);".into()),
            ("yakalanan sonsuz döngü", "for(;;){try{for(;;){}}catch(e){}finally{continue}}".into()),
            ("söz döngüsü", "(function f(){Promise.resolve().then(f)})()".into()),
            ("zamanlayıcı fırtınası", "function f(){for(let i=0;i<50;i++)setTimeout(f,0)}f()".into()),
            ("özyineleme", "function f(){f()}try{f()}catch{};[1].map(function g(){[1].map(g)})".into()),
            ("bellek", "let a=[];for(;;)a.push(new Array(1000).fill('x'))".into()),
            ("dev metin", "let s='x';for(;;)s+=s".into()),
            ("tekrar", "'x'.repeat(2**30-1)".into()),
            ("derin kaynak", deep.clone()),
            ("derin eval", format!("eval('{deep}')")),
            ("zincir", format!("{chain}1")),
            ("derin belge", "let e=document.body;for(let i=0;i<5000;i++){const d=document.createElement('div');e.append(d);e=d}e.textContent='x'".into()),
            ("çok düğüm", "for(let i=0;i<400000;i++)document.body.append(document.createElement('i'))".into()),
            ("kendini besleyen", "new MutationObserver(()=>document.body.append('x')).observe(document.body,{childList:true});document.body.append('y')".into()),
            ("yapıyı bozan", "document.documentElement.remove();document.write('<p>z');Node.prototype.appendChild=null;Array.prototype.push=null;Object.prototype.x=1".into()),
            ("ölçü döngüsü", "for(let i=0;i<300;i++){document.body.append('a ');document.body.offsetHeight}".into()),
        ];
        for (n, s) in cases {
            let t = Instant::now();
            let (x, o) = play("https://deneme.test/", &[], &format!("<p>duran metin</p><script>{s}</script><script>document.title='sonraki'</script>"), &[], "gerek", 20);
            // İşçi ayakta kaldı ve sayfayı değerlendirebildi
            assert!(!o.contains(&"ÇÖKTÜ".to_string()) && (o.iter().any(|x| x.starts_with("gerek")) || x.len() > 100), "{n}: {o:?}");
            eprintln!("{n}: {:?} {:?} bellek {} MB", t.elapsed(), o.iter().filter(|x| x.starts_with("gerek")).collect::<Vec<_>>(), crate::MEM.allocated() >> 20);
        }
        // Betik takılsa da sekme yeni sayfa açabilir
        let (t, _) = play("https://deneme.test/", &[], "<p>sağlam</p><script>document.body.append(' çalışıyor')</script>", &[], "çalışıyor", 10);
        assert!(t.contains("sağlam"));
    }

    #[test]
    fn scripts_are_fenced() {
        let (p, log) = serve(|q| match q {
            "/acik" => ("Access-Control-Allow-Origin: *\r\n".into(), "herkese".into()),
            "/kapali" => (String::new(), "GIZLI-VERI".into()),
            "/k.js" => (String::new(), "document.getElementById('o').textContent+=' dosya'".into()),
            _ => ("Set-Cookie: gizli=1; HttpOnly\r\nSet-Cookie: acik=2\r\n".into(), "ok".into()),
        });
        let here = format!("http://127.0.0.1:{p}/");
        let show = "const y=t=>o.textContent+=' '+t;";
        // Aynı kaynak: çerezler gelir, HttpOnly olan betiğe görünmez ve betikle ezilemez
        let (t, _) = play(&here, &[], &format!("<p id=o></p><script>{show}fetch('/c').then(r=>r.text()).then(x=>{{document.cookie='gizli=calinti';y(x+' ['+document.cookie+'] son')}})</script>"), &[], "son", 10);
        assert!(t.contains("[acik=2]"), "{t}");
        // Başka kaynak: yalnızca izin verilen yanıt okunur, çerez gitmez
        let far = format!("http://localhost:{p}");
        let (t, _) = play(&here, &[], &format!("<p id=o></p><script>{show}(async()=>{{for(const u of ['{far}/acik','{far}/kapali'])try{{y(await(await fetch(u)).text())}}catch{{y('engel')}}for(const u of ['file:///etc/passwd','kizil:ayarlar'])try{{y(await(await fetch(u)).text())}}catch{{y('yok')}}y('son')}})()</script>"), &[], "son", 10);
        assert!(t.contains("herkese engel yok yok son"), "{t}");
        // Satır sonu ile istek bölme ve korunan başlıklar
        let (t, _) = play(&here, &[], &format!("<p id=o></p><script>{show}fetch('/b',{{headers:{{'X-A':'1\\r\\nEk: kotu'}}}}).then(()=>y('gitti'),()=>y('bozuk'));fetch('/b',{{headers:{{'Host':'baska.com','X-Iyi':'evet','Cookie':'a=b'}}}}).then(()=>y('son'),()=>y('son'))</script>"), &[], "son", 10);
        let l = log.lock().unwrap().iter().find(|q| q.starts_with("GET /b ")).cloned().unwrap_or_default();
        assert!(t.contains("bozuk") && l.contains("x-iyi: evet") && !l.contains("kotu") && !l.contains("baska.com") && !l.contains("a=b"), "{l}");
        // İnternetteki sayfa ev ağına istek gönderemez
        let n = log.lock().unwrap().len();
        let (t, _) = play("https://deneme.test/", &[], &format!("<p id=o></p><script>{show}fetch('http://127.0.0.1:{p}/acik').then(()=>y('girdi'),()=>y('engel'));new Image().src='http://127.0.0.1:{p}/r'</script>"), &[], "engel", 10);
        assert!(t.contains("engel") && log.lock().unwrap().len() == n, "{t}");
        // Kullanıcı dokunmadan yeni sekme açılamaz, ev ağına gidilemez
        let (_, o) = play("https://deneme.test/", &[], "<p>x</p><script>open('https://reklam.test');location='http://192.168.1.1/kapat';location='file:///c:/';alert('m')</script>", &[], "", 3);
        assert!(!o.iter().any(|x| x.starts_with("aç")) && o.iter().any(|x| x == "ileti Sayfa diyor ki: m"), "{o:?}");
        // Sitenin betik kuralı ve dosya bütünlüğü
        let csp = [("content-security-policy", "script-src 'nonce-abc'")];
        let (t, _) = play(&here, &csp, "<p id=o>x</p><script>o.textContent+=' kacak'</script><script nonce=abc>o.textContent+=' izinli'</script><script src=/k.js></script><img src=/yok onerror=\"o.textContent+=' satirici'\">", &[], "", 3);
        assert!(t.contains("izinli") && !t.contains("kacak") && !t.contains("dosya") && !t.contains("satirici"), "{t}");
        let (t, _) = play(&here, &[], "<p id=o>x</p><script src=/k.js integrity=sha256-AAAA></script>", &[], "", 3);
        assert!(!t.contains("dosya"), "{t}");
        let (t, _) = play(&here, &[], "<p id=o>x</p><script src=/k.js></script>", &[], "dosya", 10);
        assert!(t.contains("dosya"));
    }

    #[test]
    fn verdicts() {
        let long = "okunacak uzun bir yazı ".repeat(60);
        // Betik sayfayı boşaltırsa sayfa betiksiz hâliyle geri gelir
        let (t, _) = play("https://deneme.test/", &[], &format!("<p>{long}</p><script>setTimeout(()=>{{document.body.innerHTML=''}},100)</script>"), &[], "", 5);
        assert!(t.contains("okunacak"), "{t}");
        for (n, h) in [("iskelet", "<div id=app></div><script type=module src=/a.js></script>"), ("uyarı", "<h1>JavaScript is disabled</h1><p>In order to continue, we need to verify that you're not a robot. This requires JavaScript.</p>"), ("denetim", "<title>Just a moment...</title><p>x"), ("gizli", "<style>.g{opacity:0;animation:gel 1s forwards}</style><p>Üst bölüm</p><h1 class=g>Bu başlık canlandırmayla açılacaktı ama açılmadı</h1><section style=visibility:hidden>Bu bölüm de kaydırınca görünecekti, o da görünmedi</section><p>Alttaki kısa yazı burada"), ("kayıp modül", "<div id=app></div><script type=module>import {x} from '/yok.js';document.body.append('x')</script>")] {
            assert!(play("https://deneme.test/", &[], h, &[], "gerek", 8).1.iter().any(|x| x.starts_with("gerek")), "{n}");
        }
        assert!(!play("https://deneme.test/", &[], &format!("<p>{long}</p><script>let a=1</script>"), &[], "", 4).1.iter().any(|x| x.starts_with("gerek")));
    }

    /// Bunlar yüzünden sayfa öteki motora bırakılmaz
    #[test]
    fn stays() {
        let must = |h: &str, s| { let l = play("https://deneme.test/", &[], h, &[], "", s).1; (l.iter().any(|x| x.starts_with("gerek")), l.iter().any(|x| x.starts_with("öneri"))) };
        let p = "<p>Bu sayfada okunacak bir haber, altında da oynatılmamış bir video ve gömülü bir çerçeve var.</p>";
        for h in [
            format!("{p}<video width=600 height=400 src=/v.mp4></video><iframe width=600 height=300 src=https://baska.test/></iframe><script>1</script>"),
            "<canvas id=c width=400 height=300></canvas><script>c.getContext('2d').fillRect(0,0,400,300)</script>".into(),
            "<input placeholder=Ara><script>1</script>".into(),
        ] { assert_eq!(must(&h, 4), (false, false), "{h}") }
        assert_eq!(must("<form><input name=u><input type=password name=p></form><p>Hoş geldin, lütfen giriş yap", 4), (false, true));
    }

    /// Belge, seçici, gölge ağacı ve biçim sayfası davranışları; sayfa kendi kendini denetler (Chrome'da da geçer)
    #[test]
    fn dom_behaves() {
        let (_, o) = play("https://deneme.test/", &[], include_str!("dom_deneme.html"), &[], "HEPSİ", 3);
        assert!(o.iter().any(|x| x.starts_with("başlık HEPSİ TAMAM")), "{o:?}");
    }

    /// Sayfa içi kaydırma, yapışkan başlık, görünürlük/boyut gözcüleri, sayaç ve tablosuz hücre
    #[test]
    fn inner_scroll() {
        let h = "<style>body{margin:0}.k{height:200px;width:300px;overflow:auto}.k p{margin:0;height:50px}h4{position:sticky;top:0;margin:0;height:20px}.c{display:table-cell;width:40px}.g{height:0;overflow:hidden}.g div{height:70px}</style>\
            <div class=k id=k><h4 id=b>B</h4></div><div class=c id=c1>a</div><div class=c id=c2>b</div><div class=g id=g><div></div></div><div style='height:3000px'></div><p id=son>son</p>\
            <script>for(let i=0;i<20;i++){const p=document.createElement('p');p.textContent='satır'+i;k.append(p)}let o=[];k.addEventListener('scroll',()=>o.push('kay'+k.scrollTop));\
            new IntersectionObserver(l=>l.forEach(e=>o.push(e.target.id+e.isIntersecting))).observe(son);new ResizeObserver(l=>o.push('boy'+l[0].contentRect.height)).observe(g);\
            k.scrollTop=300;k.scrollLeft=9;let ust=k.querySelectorAll('p')[6].getBoundingClientRect().top;\
            setTimeout(()=>{g.style.height=g.scrollHeight+'px'},100);setTimeout(()=>{k.scrollTop=1e6;\
            document.title='SONUÇ '+[k.scrollTop,k.scrollHeight,k.clientHeight,ust,b.getBoundingClientRect().top,c2.getBoundingClientRect().left,g.scrollHeight,o].join()},500)</script>";
        let (s, o) = play("https://deneme.test/", &[], h, &[], "SONUÇ", 3);
        let t = o.iter().find(|x| x.starts_with("başlık SONUÇ")).expect("sonuç yok");
        assert!(t.starts_with("başlık SONUÇ 820,1020,200,20,0,40,70,"), "{t}");
        for x in ["kay300", "sonfalse", "boy0", "boy70"] { assert!(t.contains(x), "{x}: {t}") }
        // Uygulama düzeni: ekran boyunda esnek kutu ve ızgaradaki alanlar kendi içinde kayar
        let app = "<style>body{margin:0}.a{display:flex;height:300px}.b{display:grid;height:200px;grid-template-rows:20px 1fr}.s{overflow-y:auto}.s div{height:900px}</style><div class=a><div class=s id=x><div></div></div></div><div class=b><p style='margin:0'></p><div class=s id=y><div></div></div></div><script>onload=()=>{document.title='SONUÇ '+[x.clientHeight,x.scrollHeight,y.clientHeight,y.scrollHeight]}</script>";
        let (_, o) = play("https://deneme.test/", &[], app, &[], "SONUÇ", 3);
        assert!(o.iter().any(|x| x == "başlık SONUÇ 300,900,180,900"), "{o:?}");
        assert!(s.contains("satır19") && s.contains("son"), "{s}");
    }

    #[test]
    fn modules() {
        let js = "Content-Type: text/javascript\r\n";
        let (p, log) = serve(move |q| (js.into(), match q {
            "/ana.js" => "import yaz,{say as s} from './ortak.js';import * as T from 'paket/tas.js';import {geri} from '/dongu.js';yaz('ana'+s()+T.t+geri());const m=await import('./gec.js');yaz(m.default+import.meta.url.slice(-6));export {yaz}",
            "/ortak.js" => "let n=0;export const say=()=>++n;export default t=>{document.getElementById('o').textContent+=' '+t}",
            "/v/tas.js" => "export const t='taş'",
            "/dongu.js" => "import {ikinci} from './dongu2.js';export const geri=()=>ikinci;",
            "/dongu2.js" => "import {geri} from './dongu.js';export const ikinci='döngü'",
            "/gec.js" => { std::thread::sleep(Duration::from_millis(200)); "import {say} from './ortak.js';export default 'geç'+say()" }
            _ => "throw 1",
        }.into()));
        let h = "<p id=o></p><script type=importmap>{\"imports\":{\"paket/\":\"/v/\"}}</script><script nomodule src=/eski.js></script><script type=module src=/ana.js></script><script type=module>import {say} from '/ortak.js';import yaz from '/ortak.js';yaz('iç'+say());import('/yok.js').catch(()=>import('/ana.js')).then(()=>yaz('bitti'))</script>";
        let (t, _) = play(&format!("http://127.0.0.1:{p}/"), &[], h, &[], "bitti", 10);
        assert!(t.contains("ana1taş") && t.contains("ana.js"), "{t}");
        // Her modül bir kez indirilir ve bir kez çalışır; eski tarayıcı betiği hiç istenmez
        let l = log.lock().unwrap();
        assert_eq!(l.iter().filter(|q| q.contains("/ortak.js")).count(), 1);
        assert!(!l.iter().any(|q| q.contains("/eski.js")) && (t.contains("iç2") || t.contains("iç1") || t.contains("iç3")), "{t}");
    }

    #[test]
    fn text_shadow() {
        let red = |css: &str| {
            let s = open(&format!("<p style='font:40px Arial;color:transparent;{css}'>Kızıl</p>"), 400.0).0.unwrap();
            assert_eq!(s.list.items.iter().filter(|i| matches!(i, It::Text { .. })).count(), 1);
            let mut c = paint::Canvas::new(400, 200);
            c.draw(&s.list.items, &mut Shaper::new(ctx().0.fonts.clone()), &s.pics, 1.0, 0.0, 0.0);
            c.px.iter().filter(|p| **p >> 16 == 255 && **p & 255 < 250).count()
        };
        let (none, sharp, soft) = (red(""), red("text-shadow:2px 2px red"), red("text-shadow:0 0 8px red"));
        assert!(none == 0 && sharp > 300 && soft > sharp * 2, "{none} {sharp} {soft}");
        assert_eq!(red("text-shadow:1px 1px red;text-shadow:none"), 0);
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

    /// Reklam gidince tıklanabilir boş yer kalmaz; gerçek bağlantılar kalır
    #[test]
    fn ads_leave_nothing_clickable() {
        let html = "<style>a{display:block;height:250px}#w{height:282px}</style><p>üst</p>
            <div id=w><div><a rel='sponsored nofollow' href=https://magaza.test/><span><img src='data:,' alt='Kampanya'></span><span>Reklam</span></a></div></div>
            <div><a href=https://magaza.test/2><img src=https://doubleclick.net/a.png alt=Fırsat></a></div>
            <p>alt</p><a rel=sponsored href=https://magaza.test/3>ortaklık bağlantısı</a><a href=/reklam>Reklam</a><a href=/logo><img src='data:,' alt=Logo></a>";
        let run = |on: bool| {
            let c = ctx().0;
            c.net.adblock.store(on, Relaxed);
            *c.net.block.write().unwrap() = net::Block::load();
            let (tx, rx) = channel();
            let p = start(c, false, move |e| drop(tx.send(e)));
            p.send(Cmd::Size(900.0, 3000.0, 1.0)).unwrap();
            p.send(Cmd::Net(0, What::Page(Ok(Resp { url: Url::parse("https://deneme.test/").unwrap(), status: 200, head: HashMap::from([("content-type".into(), "text/html; charset=utf-8".into())]), body: html.as_bytes().to_vec(), file: None }), Url::parse("https://deneme.test/").unwrap()))).unwrap();
            let mut last = None;
            while let Ok(e) = rx.recv_timeout(Duration::from_secs(2)) {
                if let Ev::Scene(s) = e { last = Some(s) }
            }
            let s = last.unwrap();
            let mut l: Vec<String> = s.list.hits.iter().filter_map(|h| s.links.get(&h.1).cloned()).collect();
            l.sort();
            l.dedup();
            (l, at(&s, "alt").1 - at(&s, "üst").1)
        };
        let (l, gap) = run(true);
        assert_eq!(l, ["https://deneme.test/logo", "https://deneme.test/reklam", "https://magaza.test/3"]);
        assert!(gap < 100.0, "boşluk kaldı: {gap}");
        // Engelleyici kapalıyken sayfaya dokunulmaz
        assert!(run(false).0.iter().any(|l| l == "https://magaza.test/"));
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
