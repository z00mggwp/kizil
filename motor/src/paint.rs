// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Çizim: kutu ağacını çizim listesine, listeyi piksellere çevirir.
use crate::{
    css::{Env, Len, Rgba},
    dom::{Dom, Id},
    layout::*,
    style::*,
    text::Shaper,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl R {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self { R { x, y, w, h } }
    pub fn has(&self, x: f32, y: f32) -> bool { x >= self.x && x < self.x + self.w && y >= self.y && y < self.y + self.h }
    pub fn and(&self, o: &R) -> R {
        let (x, y) = (self.x.max(o.x), self.y.max(o.y));
        R { x, y, w: ((self.x + self.w).min(o.x + o.w) - x).max(0.0), h: ((self.y + self.h).min(o.y + o.h) - y).max(0.0) }
    }
}
type Rad = [f32; 4];

#[derive(Debug, Clone)]
pub enum It {
    Rect(R, Rgba, Rad),
    Grad(R, Arc<Grad>, Rad),
    Border(R, [f32; 4], [Rgba; 4], Rad),
    /// Kesikli, noktalı ya da çift çizgili kenarlık
    Dash(R, [f32; 4], [Rgba; 4], [u8; 4], Rad),
    Shadow(R, Rad, Arc<Shadow>),
    /// (yer, anahtar, görünür alan, köşe, opaklık)
    Img(R, Arc<str>, R, Rad, f32),
    Text { x: f32, base: f32, w: f32, text: Arc<str>, face: u16, size: f32, spacing: f32, c: Rgba, node: Id },
    /// Yazının gölgesi; seçme, arama ve kopyalama bunu görmez
    Glow { x: f32, base: f32, text: Arc<str>, face: u16, size: f32, spacing: f32, c: Rgba, blur: f32 },
    Clip(R, Rad),
    Unclip,
    /// Bundan önceki kırpma alanının içi kaydırılmış; `Unclip` ile biter
    Roll(Arc<Area>),
    /// Kaydırınca kenara yapışan öğe; `Unstick` ile biter
    Stick(Stick),
    Unstick,
}

/// Sayfanın içinde kendi kendine kayan alan
#[derive(Debug, Clone, PartialEq)]
pub struct Area {
    pub node: Id,
    pub r: R,
    /// Kırpmalardan sonra ekranda kalan bölüm
    pub vis: R,
    pub fixed: bool,
    /// Listenin çizildiği andaki yer ve gidilebilecek en uzak yer
    pub at: (f32, f32),
    pub max: (f32, f32),
    /// Kullanıcı bu eksende kaydırabilir mi
    pub user: (bool, bool),
    pub bare: bool,
    /// Betik yeri her değiştirdiğinde artar
    pub seq: u32,
}
/// `position:sticky`: doğal yeri, yapışacağı kenarlar ve oynayabileceği pay
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stick { y: f32, h: f32, top: Option<f32>, bottom: Option<f32>, up: f32, down: f32, area: Option<usize> }
impl Stick {
    /// Görünen aralık `lo..hi` iken ne kadar kayar
    fn shift(&self, y: f32, k: f32, lo: f32, hi: f32) -> f32 {
        let d = self.top.map_or(0.0, |t| (lo + t * k - y).clamp(0.0, self.down * k));
        if d > 0.0 { d } else { self.bottom.map_or(0.0, |b| -(y + self.h * k - hi + b * k).clamp(0.0, self.up * k)) }
    }
}

#[derive(Default, Debug, Clone)]
pub struct List {
    pub items: Vec<It>,
    /// Kaydırmayla oynamayan öğeler
    pub fixed: Vec<It>,
    /// (yer, düğüm, sabit mi, yapışkan mı)
    pub hits: Vec<(R, Id, bool, Option<usize>)>,
    pub areas: Vec<Arc<Area>>,
    pub sticks: Vec<Stick>,
    pub canvas: Option<Rgba>,
    /// id → sayfadaki yeri (#bölüm bağlantıları için)
    pub anchors: HashMap<String, f32>,
    /// İlk iki ekrandaki yazının (gizli, görünen) uzunluğu; açılır menüler sayılmaz
    pub veil: (usize, usize),
}

/// (anahtar, en, boy) → ekrana hazır pikseller
pub type Pics = HashMap<(Arc<str>, u32, u32), Arc<Vec<[u8; 4]>>>;
pub fn pixels(r: &R) -> (u32, u32) {
    (r.w.round().clamp(1.0, 6000.0) as u32, r.h.round().clamp(1.0, 6000.0) as u32)
}

pub fn is_svg(d: &[u8]) -> bool {
    let h = String::from_utf8_lossy(&d[..d.len().min(1024)]).to_ascii_lowercase();
    h.contains("<svg") || h.contains("<!doctype svg")
}
fn svg(d: &[u8], db: &Arc<fontdb::Database>, size: Option<(u32, u32)>) -> Option<resvg::usvg::Tree> {
    let mut o = resvg::usvg::Options { fontdb: db.clone(), ..Default::default() };
    // Boyu ve viewBox'ı olmayan SVG'nin çizim alanı, resmin sayfadaki boyudur
    let (w, h) = size.unwrap_or((300, 150));
    if let Some(s) = resvg::usvg::Size::from_wh(w as f32, h as f32) {
        o.default_size = s;
    }
    let mut own = vec![];
    if let Some(i) = d.windows(4).position(|x| x.eq_ignore_ascii_case(b"<svg")) {
        let head = d[i..].split(|b| *b == b'>').next().unwrap_or(&[]).to_ascii_lowercase();
        let has = |k: &[u8]| head.windows(k.len()).any(|x| x == k);
        if !has(b"viewbox") && !has(b" width=") && !has(b" height=") {
            own.extend(&d[..i + 4]);
            own.extend(format!(" width=\"{w}\" height=\"{h}\"").as_bytes());
            own.extend(&d[i + 4..]);
        }
    }
    let d = if own.is_empty() { d } else { &own[..] };
    // SVG içinden dosya ya da ağ adresi yüklenemez
    o.image_href_resolver.resolve_string = Box::new(|_, _| None);
    resvg::usvg::Tree::from_data(d, &o).ok()
}
const MAX_SIDE: u32 = 16_000;
/// Resmin kendi boyutu; bozuk ya da aşırı büyükse None
pub fn natural(d: &[u8], db: &Arc<fontdb::Database>) -> Option<Natural> {
    if is_svg(d) {
        let s = svg(d, db, None)?.size();
        return Some(Natural { w: s.width(), h: s.height() });
    }
    let (w, h) = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().ok()?.into_dimensions().ok()?;
    (w > 0 && h > 0 && w <= MAX_SIDE && h <= MAX_SIDE && w as u64 * h as u64 <= 60_000_000).then_some(Natural { w: w as f32, h: h as f32 })
}
/// Resmi istenen piksel boyutunda açar
pub fn decode(d: &[u8], w: u32, h: u32, db: &Arc<fontdb::Database>) -> Option<Vec<[u8; 4]>> {
    if is_svg(d) {
        let t = svg(d, db, Some((w, h)))?;
        let mut m = resvg::tiny_skia::Pixmap::new(w, h)?;
        let s = t.size();
        resvg::render(&t, resvg::tiny_skia::Transform::from_scale(w as f32 / s.width(), h as f32 / s.height()), &mut m.as_mut());
        return Some(m.pixels().iter().map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect());
    }
    natural(d, db)?;
    let mut r = image::ImageReader::new(std::io::Cursor::new(d)).with_guessed_format().ok()?;
    let mut l = image::Limits::default();
    l.max_alloc = Some(400 << 20);
    r.limits(l);
    let i = r.decode().ok()?;
    let i = if (i.width(), i.height()) == (w, h) { i.to_rgba8() } else if w * 2 <= i.width() || h * 2 <= i.height() { i.thumbnail_exact(w, h).to_rgba8() } else { i.resize_exact(w, h, image::imageops::FilterType::Triangle).to_rgba8() };
    Some(i.pixels().map(|p| p.0).collect())
}

/// Tek renge boyanmış simge anahtarı: "boya:rrggbb:adres"
pub const TINT: &str = "boya:";
/// Boyalı anahtarı (renk, asıl adres) olarak ayırır
pub fn tint(k: &str) -> (Option<[u8; 3]>, &str) {
    let Some((c, u)) = k.strip_prefix(TINT).and_then(|x| x.split_once(':')) else { return (None, k) };
    let h = |i: usize| c.get(i..i + 2).and_then(|x| u8::from_str_radix(x, 16).ok()).unwrap_or(0);
    (Some([h(0), h(2), h(4)]), u)
}
/// Zemin resminin ölçüsü
fn sized(z: &BgSize, n: &Natural, r: &R, em: f32, env: Env) -> (f32, f32) {
    let px = |l: &Len, b: f32| l.px(em, Some(b), env);
    match z {
        BgSize::Auto => (n.w, n.h),
        BgSize::Cover => { let f = (r.w / n.w).max(r.h / n.h); (n.w * f, n.h * f) }
        BgSize::Contain => { let f = (r.w / n.w).min(r.h / n.h); (n.w * f, n.h * f) }
        BgSize::Fixed(a, b) => match (px(a, r.w), px(b, r.h)) { (Some(a), Some(b)) => (a, b), (Some(a), None) => (a, a * n.h / n.w), (None, Some(b)) => (b * n.w / n.h, b), _ => (n.w, n.h) },
    }
}

pub struct Builder<'a> {
    pub dom: &'a Dom,
    pub sh: &'a mut Shaper,
    pub env: Env,
    pub focus: Option<(Id, usize)>,
    pub values: &'a HashMap<Id, String>,
    pub sizes: &'a HashMap<Arc<str>, Natural>,
    pub key: &'a dyn Fn(&str) -> Arc<str>,
    pub wanted: Vec<Arc<str>>,
    pub list: List,
    /// Betikler için her öğenin yeri: (kutu, düğüm, sabit mi, tıklanabilir bölümü)
    pub all: Option<Vec<Place>>,
    /// Kaydırılmış alanların yeri ve sıra sayısı
    pub rolls: HashMap<Id, (f32, f32, u32)>,
    area: Option<usize>,
    stick: Option<usize>,
    clips: Vec<Cut>,
    /// Üstteki katmanların kırpma alanı
    outer: Option<R>,
    /// Akıştan çıkarılmış bir kutunun içinde
    away: bool,
}
pub type Place = (R, Id, bool, Option<R>, Option<usize>);
/// Kırpma alanı; içi kaydırılmışsa kaçıncı alan olduğu
type Cut = (R, Rad, Option<usize>);

struct Late<'b> { z: i32, k: &'b Bx, x: f32, y: f32, clips: Vec<Cut>, area: Option<usize>, stick: Option<usize> }
type Later<'b> = Vec<Late<'b>>;

/// İçeriğin kutunun köşesine göre ulaştığı en uzak yer
fn reach(b: &Bx) -> (f32, f32) {
    let (mut w, mut h) = (0f32, 0f32);
    for k in b.kids.iter().filter(|k| k.s.pos != Pos::Fixed && k.s.visible) {
        let r = if k.s.clip || k.rolls() { (0.0, 0.0) } else { reach(k) };
        (w, h) = (w.max(k.x + k.w.max(r.0)), h.max(k.y + k.h.max(r.1)));
    }
    for f in &b.frags {
        match f {
            Frag::Text { x, base, w: fw, s, .. } => (w, h) = (w.max(x + fw), h.max(base + s.size * 0.25)),
            Frag::Box { x, y, w: fw, h: fh, .. } => (w, h) = (w.max(x + fw), h.max(y + fh)),
        }
    }
    (w, h)
}

fn fade(c: Rgba, o: f32) -> Rgba {
    Rgba(c.0, c.1, c.2, (c.3 as f32 * o) as u8)
}

fn frame(s: &Style, r: R, bw: [f32; 4], rad: Rad) -> It {
    let c = std::array::from_fn(|i| fade(s.bc[i].unwrap_or(s.color), s.opacity));
    if s.bk == [0; 4] { It::Border(r, bw, c, rad) } else { It::Dash(r, bw, c, s.bk, rad) }
}

impl<'a> Builder<'a> {
    pub fn new(dom: &'a Dom, sh: &'a mut Shaper, env: Env, focus: Option<(Id, usize)>, values: &'a HashMap<Id, String>, sizes: &'a HashMap<Arc<str>, Natural>, key: &'a dyn Fn(&str) -> Arc<str>) -> Self {
        Self { dom, sh, env, focus, values, sizes, key, wanted: vec![], list: List::default(), all: None, rolls: HashMap::new(), area: None, stick: None, clips: vec![], outer: None, away: false }
    }

    pub fn run(mut self, root: &Bx) -> (List, Vec<Arc<str>>, Option<Vec<Place>>) {
        // Kök ya da body arka planı bütün pencereyi kaplar
        let body = root.kids.iter().find(|k| k.node.is_some_and(|n| self.dom.tag(n) == "body"));
        let src = if root.s.bg.3 > 0 || root.s.bg_img.is_some() || root.s.grad.is_some() { Some(root) } else { body };
        if let Some(b) = src {
            self.list.canvas = (b.s.bg.3 > 0).then_some(b.s.bg);
        }
        let mut items = vec![];
        self.stack(root, 0.0, 0.0, &mut items, false);
        self.list.items = items;
        (self.list, self.wanted, self.all)
    }
    /// Kırpma alanlarından sonra görünen bölüm
    fn seen(&self, r: R) -> Option<R> {
        let q = self.clips.iter().fold(self.outer.map_or(r, |o| r.and(&o)), |a, c| a.and(&c.0));
        (q.w > 0.0 && q.h > 0.0).then_some(q)
    }
    fn place(&mut self, r: R, n: Id, fixed: bool, on: bool) {
        let s = if on { self.seen(r) } else { None };
        if let Some(l) = &mut self.all { l.push((r, n, fixed, s, self.stick)) }
    }

    fn stack(&mut self, b: &Bx, ox: f32, oy: f32, out: &mut Vec<It>, fixed: bool) {
        let mut later: Later = vec![];
        self.own(b, ox, oy, out, fixed);
        let mut inner = vec![];
        self.inside(b, ox, oy, &mut inner, &mut later, fixed);
        later.sort_by_key(|l| l.z);
        let mut done = false;
        let away = self.away;
        let (area, held) = (self.area, self.stick);
        for Late { z, k, x, y, clips, area, stick } in later {
            (self.area, self.stick) = (area, stick.or(held));
            self.away = away || matches!(k.s.pos, Pos::Absolute | Pos::Fixed);
            if z >= 0 && !done {
                out.append(&mut inner);
                done = true;
            }
            if k.s.pos == Pos::Fixed && !fixed {
                let mut f = vec![];
                let keep = std::mem::take(&mut self.clips);
                let o = self.outer.take();
                self.stack(k, 0.0, 0.0, &mut f, true);
                (self.clips, self.outer) = (keep, o);
                self.list.fixed.append(&mut f);
                continue;
            }
            for c in &clips {
                out.push(It::Clip(c.0, c.1));
                if let Some(i) = c.2 { out.push(It::Roll(self.list.areas[i].clone())) }
            }
            if let Some(i) = stick { out.push(It::Stick(self.list.sticks[i])) }
            let n = clips.len();
            let keep = std::mem::replace(&mut self.clips, vec![]);
            let o = self.outer;
            self.outer = clips.iter().fold(o, |a, c| Some(a.map_or(c.0, |a| a.and(&c.0))));
            self.stack(k, x, y, out, fixed);
            (self.clips, self.outer) = (keep, o);
            if stick.is_some() { out.push(It::Unstick) }
            (0..n).for_each(|_| out.push(It::Unclip));
        }
        (self.area, self.stick) = (area, held);
        self.away = away;
        out.append(&mut inner);
    }

    fn radius(&self, b: &Bx) -> Rad {
        let m = b.w.min(b.h) / 2.0;
        std::array::from_fn(|i| b.s.radius[i].px(b.s.size, Some(b.w), self.env).unwrap_or(0.0).clamp(0.0, m.max(0.0)))
    }

    /// Kutunun kendi zemini, kenarlığı, resmi ve işareti
    fn own(&mut self, b: &Bx, ox: f32, oy: f32, out: &mut Vec<It>, fixed: bool) {
        let s = &b.s;
        let (mut x, mut y) = (ox + b.x, oy + b.y);
        if let Some((dx, dy)) = &s.shift {
            x += dx.px(s.size, Some(b.w), self.env).unwrap_or(0.0);
            y += dy.px(s.size, Some(b.h), self.env).unwrap_or(0.0);
        }
        if let Some(id) = b.node.and_then(|n| self.dom.attr(n, "id").or_else(|| self.dom.attr(n, "name"))) {
            self.list.anchors.entry(id.into()).or_insert(y);
        }
        let r = R::new(x, y, b.w, b.h);
        if let Some(n) = b.node { self.place(r, n, fixed, s.visible) }
        if !s.visible || s.opacity <= 0.01 {
            return;
        }
        let rad = self.radius(b);
        if let Some(n) = b.node.filter(|_| matches!(b.k, Kind::Image(_) | Kind::Control) || s.link || matches!(s.display, Display::Block | Display::Flex | Display::InlineBlock | Display::InlineFlex)) {
            if let Some(t) = target(self.dom, n) {
                if let Some(r) = self.seen(r) { self.list.hits.push((r, t, fixed, self.stick)) }
            }
        }
        if let Some(sh) = &s.shadow {
            out.push(It::Shadow(r, rad, sh.clone()));
        }
        let root = b.node.is_some_and(|n| matches!(self.dom.tag(n), "html" | "body")) && self.list.canvas == Some(s.bg);
        self.ground(s, r, rad, out, root);
        if let Some(sh) = &s.inner {
            out.push(It::Shadow(r, rad, sh.clone()));
        }
        let bw: [f32; 4] = std::array::from_fn(|i| s.border(i));
        if bw.iter().any(|w| *w > 0.0) {
            out.push(frame(s, r, bw, rad));
        }
        let e: [f32; 4] = std::array::from_fn(|i| s.p[i].px(s.size, Some(b.w), self.env).unwrap_or(0.0) + bw[i]);
        let inn = R::new(x + e[3], y + e[0], (b.w - e[1] - e[3]).max(0.0), (b.h - e[0] - e[2]).max(0.0));
        match &b.k {
            Kind::Image(k) => match self.sizes.get(k) {
                Some(n) if n.w > 0.0 => {
                    let mut q = inn;
                    if s.fit > 0 && n.h > 0.0 {
                        let f = match s.fit { 1 => (inn.w / n.w).min(inn.h / n.h), 2 => (inn.w / n.w).max(inn.h / n.h), _ => 1.0 };
                        q = R::new(inn.x + (inn.w - n.w * f) / 2.0, inn.y + (inn.h - n.h * f) / 2.0, n.w * f, n.h * f);
                    }
                    out.push(It::Img(q, k.clone(), inn, if e == [0.0; 4] { rad } else { [0.0; 4] }, s.opacity));
                    if b.node.is_some_and(|n| self.dom.tag(n) == "video") && !k.starts_with("film:") && inn.w > 60.0 && inn.h > 60.0 {
                        // Oynat düğmesi: MP4 KızılFire'da oynar, başka biçimde basınca sistem motoruna geçilir
                        let d = 56.0;
                        let c = R::new(inn.x + (inn.w - d) / 2.0, inn.y + (inn.h - d) / 2.0, d, d);
                        out.push(It::Rect(c, Rgba(0, 0, 0, 170), [d / 2.0; 4]));
                        for i in 0..22 { let h = 22.0 - i as f32; out.push(It::Rect(R::new(c.x + 19.0 + i as f32, c.y + (d - h) / 2.0, 1.0, h), Rgba(255, 255, 255, 255), [0.0; 4])) }
                    }
                }
                _ => {
                    if let Some((t, _)) = b.label.as_ref().filter(|l| !l.0.is_empty() && inn.w > 8.0) {
                        self.label(s, t, inn, s.color, Align::Start, out, b.node.unwrap_or(0));
                    }
                }
            },
            Kind::Control => self.control(b, inn, out),
            _ => {}
        }
        if let Some((t, kind)) = &b.mark {
            let base = b.base.map_or(y + s.line_height() * 0.8, |l| y + l.0);
            let c = fade(s.color, s.opacity);
            match t {
                Some(t) => {
                    let f = self.sh.pick(&s.family, s.weight, s.italic);
                    let w = self.sh.width(f, s.size, 0.0, t);
                    out.push(It::Text { x: x - w - s.size * 0.4, base, w, text: t.as_str().into(), face: f, size: s.size, spacing: 0.0, c, node: 0 });
                }
                None => {
                    let d = s.size * 0.32;
                    let q = R::new(x - s.size * 0.95, base - s.size * 0.42, d, d);
                    match &**kind {
                        "circle" => out.push(It::Border(q, [1.0; 4], [c; 4], [d / 2.0; 4])),
                        "square" => out.push(It::Rect(q, c, [0.0; 4])),
                        _ => out.push(It::Rect(q, c, [d / 2.0; 4])),
                    }
                }
            }
        }
    }

    fn ground(&mut self, s: &Style, r: R, rad: Rad, out: &mut Vec<It>, skip: bool) {
        if let Some(m) = s.mask.as_ref().filter(|m| !m.0.is_empty()) {
            // Zemin rengi, simgenin biçiminde boyanır
            let k = (self.key)(&m.0);
            let Some(n) = self.sizes.get(&k) else { self.wanted.push(k); return };
            if n.w > 0.0 && n.h > 0.0 && r.w > 0.0 && r.h > 0.0 && s.bg.3 > 0 && !k.is_empty() {
                let (w, h) = sized(&m.1, n, &r, s.size, self.env);
                let at = |l: &Len, room: f32| l.px(s.size, Some(room), self.env).unwrap_or(0.0);
                let q = R::new(r.x + at(&m.2 .0, r.w - w), r.y + at(&m.2 .1, r.h - h), w, h);
                let c = s.bg;
                out.push(It::Img(q, format!("{TINT}{:02x}{:02x}{:02x}:{k}", c.0, c.1, c.2).into(), r, rad, s.opacity * c.3 as f32 / 255.0));
            }
            return;
        }
        if s.blur > 2.0 && s.bg.3 > 0 && !skip {
            // Bulanık zemin, aynı biçimde bir gölge gibi çizilir
            out.push(It::Shadow(r, rad, Arc::new(Shadow { x: 0.0, y: 0.0, blur: s.blur * 2.0, spread: 0.0, color: fade(s.bg, s.opacity), inset: false, under: true })));
        } else if s.bg.3 > 0 && !skip {
            out.push(It::Rect(r, fade(s.bg, s.opacity), rad));
        }
        if let Some(g) = &s.grad {
            let g = if s.opacity < 1.0 { let mut g = (**g).clone(); g.stops.iter_mut().for_each(|x| x.0 = fade(x.0, s.opacity)); Arc::new(g) } else { g.clone() };
            out.push(It::Grad(r, g, rad));
        }
        let Some(u) = &s.bg_img else { return };
        let k = (self.key)(u);
        let Some(n) = self.sizes.get(&k) else {
            self.wanted.push(k);
            return;
        };
        if n.w <= 0.0 || n.h <= 0.0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let px = |l: &Len, b: f32| l.px(s.size, Some(b), self.env);
        let (w, h) = sized(&s.bg_size, n, &r, s.size, self.env);
        if w < 0.5 || h < 0.5 {
            return;
        }
        let at = |l: &Len, room: f32| px(l, room).unwrap_or(0.0);
        let (x0, y0) = (r.x + at(&s.bg_pos.0, r.w - w), r.y + at(&s.bg_pos.1, r.h - h));
        let run = |start: f32, step: f32, lo: f32, hi: f32, rep: bool| -> Vec<f32> {
            if !rep { return vec![start] }
            let first = start - ((start - lo) / step).ceil() * step;
            (0..400).map(|i| first + i as f32 * step).take_while(|v| *v < hi).collect()
        };
        let ys = run(y0, h, r.y, r.y + r.h, s.bg_rep.1);
        for x in run(x0, w, r.x, r.x + r.w, s.bg_rep.0) {
            for y in &ys {
                out.push(It::Img(R::new(x, *y, w, h), k.clone(), r, rad, s.opacity));
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn label(&mut self, s: &Style, t: &str, r: R, c: Rgba, a: Align, out: &mut Vec<It>, node: Id) {
        let f = self.sh.pick(&s.family, s.weight, s.italic);
        let fc = self.sh.face(f).clone();
        let w = self.sh.width(f, s.size, s.spacing, t);
        let x = r.x + match a { Align::Center => ((r.w - w) / 2.0).max(0.0), Align::End => (r.w - w).max(0.0), _ => 0.0 };
        let base = r.y + r.h / 2.0 + (fc.asc - fc.desc) * s.size / 2.0;
        out.push(It::Text { x, base, w, text: t.into(), face: f, size: s.size, spacing: s.spacing, c: fade(c, s.opacity), node });
    }

    fn control(&mut self, b: &Bx, r: R, out: &mut Vec<It>) {
        let (Some(n), s) = (b.node, &b.s) else { return };
        let tag = self.dom.tag(n);
        let ty = self.dom.attr(n, "type").unwrap_or("");
        let ink = fade(s.color, s.opacity);
        match (tag, ty) {
            ("input", "checkbox" | "radio") => {
                let on = self.values.get(&n).map_or(self.dom.attr(n, "checked").is_some(), |v| v == "1");
                if on {
                    let q = R::new(r.x + r.w * 0.22, r.y + r.h * 0.22, r.w * 0.56, r.h * 0.56);
                    out.push(It::Rect(q, Rgba(255, 51, 85, 255), [if ty == "radio" { q.w / 2.0 } else { 1.5 }; 4]));
                }
                return;
            }
            ("progress" | "meter", _) => {
                let g = |a: &str, d: f32| self.dom.attr(n, a).and_then(|v| v.parse().ok()).unwrap_or(d);
                let f = (g("value", 0.0) / g("max", 1.0).max(0.001)).clamp(0.0, 1.0);
                out.push(It::Rect(R::new(r.x, r.y, r.w * f, r.h), Rgba(255, 51, 85, 255), [r.h / 2.0; 4]));
                return;
            }
            _ => {}
        }
        out.push(It::Clip(R::new(r.x - 1.0, r.y - 2.0, r.w + 2.0, r.h + 4.0), [0.0; 4]));
        let focus = self.focus.filter(|f| f.0 == n);
        if let Some((t, hint)) = &b.label {
            let c = if *hint { b.hint.map_or(fade(ink, 0.55), |c| fade(c, s.opacity)) } else { ink };
            let f = self.sh.pick(&s.family, s.weight, s.italic);
            if tag == "textarea" {
                let fc = self.sh.face(f).clone();
                let lh = s.line_height();
                let mut y = r.y + fc.asc * s.size;
                let mut left = focus.map(|f| f.1);
                for l in t.split('\n') {
                    if let Some(p) = left {
                        let len = l.chars().count();
                        if p <= len && !hint {
                            let x = self.sh.width(f, s.size, s.spacing, &l.chars().take(p).collect::<String>());
                            out.push(It::Rect(R::new(r.x + x, y - fc.asc * s.size, 1.2, lh), ink, [0.0; 4]));
                            left = None;
                        } else {
                            left = p.checked_sub(len + 1);
                        }
                    }
                    out.push(It::Text { x: r.x, base: y, w: r.w, text: l.into(), face: f, size: s.size, spacing: s.spacing, c, node: 0 });
                    y += lh;
                }
            } else {
                let button = tag == "button" || matches!(ty, "submit" | "button" | "reset" | "file");
                // Uzun metinde imleç görünür kalsın
                let mut q = r;
                if let Some((_, p)) = focus {
                    let x = if *hint { 0.0 } else { self.sh.width(f, s.size, s.spacing, &t.chars().take(p).collect::<String>()) };
                    q.x -= (x - r.w + 2.0).max(0.0);
                    out.push(It::Rect(R::new(q.x + x, r.y + r.h / 2.0 - s.size * 0.6, 1.2, s.size * 1.2), ink, [0.0; 4]));
                }
                self.label(s, t, q, c, if button { Align::Center } else { s.align }, out, 0);
            }
        }
        out.push(It::Unclip);
        if tag == "select" && s.bg_img.is_none() {
            let (x, y) = (r.x + r.w + 7.0, r.y + r.h / 2.0 - 2.0);
            for i in 0..4 {
                out.push(It::Rect(R::new(x + i as f32, y + i as f32, 8.0 - 2.0 * i as f32, 1.0), ink, [0.0; 4]));
            }
        }
    }

    fn inside<'b>(&mut self, b: &'b Bx, ox: f32, oy: f32, out: &mut Vec<It>, later: &mut Later<'b>, fixed: bool) {
        let s = &b.s;
        let (mut x, mut y) = (ox + b.x, oy + b.y);
        if let Some((dx, dy)) = &s.shift {
            x += dx.px(s.size, Some(b.w), self.env).unwrap_or(0.0);
            y += dy.px(s.size, Some(b.h), self.env).unwrap_or(0.0);
        }
        let held = self.area;
        // Yapışkan öğenin gezebileceği boy: kayan alanda içeriğin tamamı
        let mut tall = b.h;
        let clip = (s.clip || b.rolls()) && !b.node.is_some_and(|n| matches!(self.dom.tag(n), "html" | "body"));
        if clip {
            let c = (R::new(x + s.border(3), y + s.border(0), b.w - s.border(1) - s.border(3), b.h - s.border(0) - s.border(2)), self.radius(b), None);
            let mut c: Cut = c;
            out.push(It::Clip(c.0, c.1));
            let (w, mut h) = reach(b);
            if let Some(k) = b.kids.iter().rev().find(|k| !k.out() && k.s.float == 0) { h = h.max(k.y + k.h + k.s.m[2].px(k.s.size, Some(b.w), self.env).unwrap_or(0.0)) }
            let pad = |i: usize| s.p[i].px(s.size, Some(b.w), self.env).unwrap_or(0.0);
            let far = |v: f32| if v > 0.9 { v.ceil() } else { 0.0 };
            let max = (far(w - s.border(3) - c.0.w), far(h - s.border(0) + if s.roll.1 { pad(2) } else { 0.0 } - c.0.h));
            if let Some(node) = b.node.filter(|_| max.0 > 0.0 || max.1 > 0.0) {
                let (ax, ay, seq) = self.rolls.get(&node).copied().unwrap_or_default();
                let at = (ax.clamp(0.0, max.0), ay.clamp(0.0, max.1));
                let a = Arc::new(Area { node, r: c.0, vis: self.seen(c.0).unwrap_or(R::new(0.0, 0.0, 0.0, 0.0)), fixed, at, max, user: s.roll, bare: s.bare, seq });
                out.push(It::Roll(a.clone()));
                c.2 = Some(self.list.areas.len());
                self.area = c.2;
                self.list.areas.push(a);
                (x, y) = (x - at.0, y - at.1);
                tall += max.1;
            }
            self.clips.push(c);
        }
        // Önce bloklar, sonra float'lar, en üstte metin
        let order = |k: &Bx| (k.s.float != 0) as u8;
        for pass in 0..2 {
            for k in b.kids.iter().filter(|k| order(k) == pass) {
                if k.s.pos != Pos::Static || (k.s.z.is_some() && matches!(b.k, Kind::Flex | Kind::Grid)) || k.s.opacity < 1.0 && s.opacity == 1.0 {
                    let stick = (k.s.pos == Pos::Sticky).then(|| {
                        let at = |i: usize| k.s.inset[i].px(k.s.size, Some(self.env.vh), self.env);
                        let e = |i: usize| s.border(i) + s.p[i].px(s.size, Some(b.w), self.env).unwrap_or(0.0);
                        Stick { y: y + k.y, h: k.h, top: at(0), bottom: at(2), up: (k.y - e(0)).max(0.0), down: (tall - e(2) - k.y - k.h).max(0.0), area: self.area }
                    }).filter(|s| s.top.is_some() || s.bottom.is_some());
                    let stick = stick.map(|s| { self.list.sticks.push(s); self.list.sticks.len() - 1 });
                    later.push(Late { z: k.s.z.unwrap_or(0), k, x, y, clips: self.clips.clone(), area: self.area, stick });
                    continue;
                }
                self.own(k, x, y, out, fixed);
                self.inside(k, x, y, out, later, fixed);
            }
        }
        for f in &b.frags {
            if let (Frag::Text { base, text, s, .. }, false) = (f, self.away) {
                if y + base < self.env.vh * 2.0 {
                    let v = &mut self.list.veil;
                    *(if !s.visible || s.opacity < 0.05 { &mut v.0 } else { &mut v.1 }) += text.trim().len();
                }
            }
            match f {
                Frag::Box { x: fx, y: fy, w, h, s, node, first, last } if s.visible => {
                    if let Some(id) = self.dom.attr(*node, "id").or_else(|| self.dom.attr(*node, "name")).filter(|_| *first) {
                        self.list.anchors.entry(id.into()).or_insert(y + fy);
                    }
                    let r = R::new(x + fx, y + fy, *w, *h);
                    self.place(r, *node, fixed, true);
                    let m = r.w.min(r.h) / 2.0;
                    let g = |i: usize| s.radius[i].px(s.size, Some(r.w), self.env).unwrap_or(0.0).clamp(0.0, m.max(0.0));
                    let rad = [if *first { g(0) } else { 0.0 }, if *last { g(1) } else { 0.0 }, if *last { g(2) } else { 0.0 }, if *first { g(3) } else { 0.0 }];
                    self.ground(s, r, rad, out, false);
                    let bw = [s.border(0), if *last { s.border(1) } else { 0.0 }, s.border(2), if *first { s.border(3) } else { 0.0 }];
                    if bw.iter().any(|w| *w > 0.0) {
                        out.push(frame(s, r, bw, rad));
                    }
                    if let Some(t) = target(self.dom, *node) {
                        if let Some(r) = self.seen(r) { self.list.hits.push((r, t, fixed, self.stick)) }
                    }
                }
                Frag::Text { x: fx, base, w, text, s, node } if s.visible => {
                    let c = fade(s.fill.unwrap_or(s.color), s.opacity);
                    let f = self.sh.pick(&s.family, s.weight, s.italic);
                    let (tx, ty) = (x + fx, y + base);
                    let dc = fade(s.deco_color.unwrap_or(s.color), s.opacity);
                    let t = (s.size / 14.0).max(1.0).round();
                    // İlk yazılan gölge en üsttedir
                    for g in s.glow.iter().flat_map(|g| g.iter().rev()) {
                        out.push(It::Glow { x: tx + g.x, base: ty + g.y, text: text.as_str().into(), face: f, size: s.size, spacing: s.spacing, c: fade(g.color, s.opacity), blur: g.blur });
                    }
                    if s.deco & 1 != 0 {
                        out.push(It::Rect(R::new(tx, ty + (s.size * 0.12).max(1.5), *w, t), dc, [0.0; 4]));
                    }
                    if s.deco & 4 != 0 {
                        out.push(It::Rect(R::new(tx, ty - s.size * 0.95, *w, t), dc, [0.0; 4]));
                    }
                    if let Some(g) = s.ink.as_ref().filter(|_| c.3 < 128) {
                        // Geçişli yazı: her harf, kutudaki yerinin rengini alır
                        let a = g.angle.to_radians();
                        let (l, py, mut dx) = ((a.sin().abs() * b.w + a.cos().abs() * b.h).max(1.0), base - s.size * 0.35 - b.h / 2.0, 0.0);
                        for ch in text.chars() {
                            let mut one = [0; 4];
                            let one = &*ch.encode_utf8(&mut one);
                            let cw = self.sh.width(f, s.size, s.spacing, one);
                            let t = if g.radial || g.conic { 0.5 } else { ((fx + dx + cw / 2.0 - b.w / 2.0) * a.sin() - py * a.cos()) / l + 0.5 };
                            out.push(It::Text { x: tx + dx, base: ty, w: cw, text: one.into(), face: f, size: s.size, spacing: s.spacing, c: fade(along(g, t), s.opacity), node: *node });
                            dx += cw;
                        }
                    } else {
                        out.push(It::Text { x: tx, base: ty, w: *w, text: text.as_str().into(), face: f, size: s.size, spacing: s.spacing, c, node: *node });
                    }
                    if s.deco & 2 != 0 {
                        out.push(It::Rect(R::new(tx, ty - s.size * 0.3, *w, t), dc, [0.0; 4]));
                    }
                }
                _ => {}
            }
        }
        if clip {
            out.push(It::Unclip);
            self.clips.pop();
            self.area = held;
        }
    }
}

/// Kayan alanın çubukları (dikey, yatay)
pub fn thumbs(a: &Area, at: (f32, f32)) -> [Option<R>; 2] {
    let r = &a.r;
    let len = |view: f32, max: f32| (view * view / (view + max)).max(24.0).min(view);
    let v = (a.user.1 && a.max.1 > 0.0 && r.h > 30.0).then(|| { let l = len(r.h, a.max.1); R::new(r.x + r.w - 6.0, r.y + (r.h - l) * at.1 / a.max.1, 4.0, l) });
    let h = (a.user.0 && a.max.0 > 0.0 && r.w > 30.0).then(|| { let l = len(r.w, a.max.0); R::new(r.x + (r.w - l) * at.0 / a.max.0, r.y + r.h - 6.0, l, 4.0) });
    [v, h]
}
impl List {
    /// Yapışkan öğenin, görünen aralık `y..y+vh` iken kayması
    pub fn stuck(&self, i: Option<usize>, y: f32, vh: f32) -> f32 {
        let Some(s) = i.and_then(|i| self.sticks.get(i)) else { return 0.0 };
        let (lo, hi) = s.area.and_then(|a| self.areas.get(a)).map_or((y, y + vh), |a| (a.r.y, a.r.y + a.r.h));
        s.shift(s.y, 1.0, lo, hi)
    }
}

/// Geçişin `t` (0-1) konumundaki rengi
fn along(g: &Grad, t: f32) -> Rgba {
    let n = (g.stops.len() - 1).max(1) as f32;
    let at = |i: usize| match &g.stops[i].1 { Some(Len::Pct(p)) => p / 100.0, _ => i as f32 / n };
    let Some(i) = (1..g.stops.len()).find(|i| t <= at(*i)) else { return g.stops[g.stops.len() - 1].0 };
    let (a, b) = (g.stops[i - 1].0, g.stops[i].0);
    let k = ((t - at(i - 1)) / (at(i) - at(i - 1)).max(0.001)).clamp(0.0, 1.0);
    let m = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * k) as u8;
    Rgba(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2), m(a.3, b.3))
}

/// Tıklanabilir en yakın ata
pub fn target(d: &Dom, n: Id) -> Option<Id> {
    d.up(n, |d, x| match d.tag(x) {
        "a" => d.attr(x, "href").is_some(),
        "input" => d.attr(x, "type") != Some("hidden"),
        "button" | "select" | "textarea" | "summary" | "label" | "video" => true,
        "iframe" => d.attr(x, "src").is_some_and(|s| s.starts_with("http") || s.starts_with('/')),
        _ => false,
    })
}

// ---- pikseller ----

pub struct Canvas {
    /// Kayan alanların şu anki yeri; liste bundan farklı bir yerde çizilmişse fark uygulanır
    pub rolls: HashMap<Id, (f32, f32)>,
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
    clip: Vec<(R, Rad)>,
}

#[inline]
fn mix(d: &mut u32, c: Rgba, cov: u32) {
    let a = c.3 as u32 * cov / 255;
    if a == 0 {
        return;
    }
    if a >= 255 {
        *d = (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
        return;
    }
    let ia = 255 - a;
    let f = |s: u32, sh: u32| ((s * a + (*d >> sh & 255) * ia + 127) / 255) << sh;
    *d = f(c.0 as u32, 16) | f(c.1 as u32, 8) | f(c.2 as u32, 0);
}

/// Yuvarlatılmış dikdörtgene işaretli uzaklık (içeride eksi)
fn sdf(r: &R, rad: &Rad, x: f32, y: f32) -> f32 {
    let (cx, cy) = (x - r.x - r.w / 2.0, y - r.y - r.h / 2.0);
    let q = match (cx < 0.0, cy < 0.0) { (true, true) => rad[0], (false, true) => rad[1], (false, false) => rad[2], _ => rad[3] };
    let (dx, dy) = (cx.abs() - r.w / 2.0 + q, cy.abs() - r.h / 2.0 + q);
    // Köşe bölgesinin dışında uzaklık tek eksendedir; karekök yalnızca köşede gerekir
    if dx > 0.0 && dy > 0.0 { dx.hypot(dy) - q } else { dx.max(dy) - q }
}

/// Yuvarlak köşeli kutunun `y` satırında köşe hesabı gerektirmeyen iç aralık
fn core(r: &R, m: f32, b: &[f32; 4], y: usize) -> (usize, usize) {
    let y = y as f32 + 0.5;
    let (a, z) = if y > r.y + m && y < r.y + r.h - m { (r.x + b[3] + 1.0, r.x + r.w - b[1] - 1.0) } else if y > r.y + b[0] + 1.0 && y < r.y + r.h - b[2] - 1.0 { (r.x + m, r.x + r.w - m) } else { return (0, 0) };
    let (a, z) = (a.max(0.0).ceil() as usize, z.max(0.0).floor() as usize);
    if a < z { (a, z) } else { (0, 0) }
}

/// Üç kez kutu ortalaması, Gauss bulanıklığına yakındır; süresi yarıçapa bağlı değildir
fn soften(a: &mut [u8], w: usize, h: usize, r: usize) {
    let mut line = vec![0u32; w.max(h)];
    let mut pass = |start: usize, step: usize, n: usize| {
        for _ in 0..3 {
            for i in 0..n {
                line[i] = a[start + i * step] as u32;
            }
            let mut sum: u32 = line[..r.min(n)].iter().sum();
            for i in 0..n {
                sum += if i + r < n { line[i + r] } else { 0 };
                a[start + i * step] = ((sum + r as u32) / (2 * r as u32 + 1)) as u8;
                sum -= if i >= r { line[i - r] } else { 0 };
            }
        }
    };
    (0..h).for_each(|y| pass(y * w, 1, w));
    (0..w).for_each(|x| pass(x, w, h));
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self { rolls: HashMap::new(), w, h, px: vec![0xffffff; w * h], clip: vec![] }
    }
    pub fn resize(&mut self, w: usize, h: usize) {
        if (w, h) != (self.w, self.h) {
            (self.w, self.h) = (w, h);
            self.px = vec![0xffffff; w * h];
        }
    }
    fn bounds(&self, r: &R) -> Option<(usize, usize, usize, usize)> {
        let c = self.clip.last().map_or(R::new(0.0, 0.0, self.w as f32, self.h as f32), |c| c.0);
        let r = r.and(&c);
        let (x0, y0) = (r.x.floor().max(0.0) as usize, r.y.floor().max(0.0) as usize);
        let (x1, y1) = (((r.x + r.w).ceil().max(0.0) as usize).min(self.w), ((r.y + r.h).ceil().max(0.0) as usize).min(self.h));
        (x0 < x1 && y0 < y1).then_some((x0, y0, x1, y1))
    }
    /// Etkin yuvarlak köşeli kırpmanın bu pikseldeki payı
    #[inline]
    fn cover(&self, x: usize, y: usize) -> u32 {
        match self.clip.last() {
            Some((r, rad)) if *rad != [0.0; 4] => ((0.5 - sdf(r, rad, x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0) * 255.0) as u32,
            _ => 255,
        }
    }
    pub fn push(&mut self, r: R, rad: Rad) {
        let (r, rad) = match self.clip.last() {
            Some(c) => (r.and(&c.0), if rad == [0.0; 4] && c.0.and(&r) == c.0 { c.1 } else { rad }),
            None => (r.and(&R::new(0.0, 0.0, self.w as f32, self.h as f32)), rad),
        };
        self.clip.push((r, rad));
    }
    pub fn pop(&mut self) {
        self.clip.pop();
    }
    pub fn rect(&mut self, r: R, c: Rgba, rad: Rad) {
        if c.3 == 0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        if rad == [0.0; 4] {
            // Keskin kenar: piksele oturt, en az bir piksel kalınlık bırak
            let (x0, y0) = (r.x.round(), r.y.round());
            let q = R::new(x0, y0, ((r.x + r.w).round() - x0).max(1.0), ((r.y + r.h).round() - y0).max(1.0));
            let Some((x0, y0, x1, y1)) = self.bounds(&q) else { return };
            let round = self.clip.last().is_some_and(|c| c.1 != [0.0; 4]);
            for y in y0..y1 {
                if round {
                    for x in x0..x1 {
                        let k = self.cover(x, y);
                        mix(&mut self.px[y * self.w + x], c, k);
                    }
                } else {
                    let row = &mut self.px[y * self.w + x0..y * self.w + x1];
                    if c.3 == 255 { row.fill((c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32) } else { row.iter_mut().for_each(|d| mix(d, c, 255)) }
                }
            }
            return;
        }
        let Some((x0, y0, x1, y1)) = self.bounds(&r) else { return };
        let m = rad.iter().fold(0f32, |a, b| a.max(*b)) + 1.0;
        let plain = self.clip.last().is_none_or(|c| c.1 == [0.0; 4]);
        let solid = (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32;
        for y in y0..y1 {
            let (i0, i1) = if plain { core(&r, m, &[0.0; 4], y) } else { (0, 0) };
            let (i0, i1) = (i0.clamp(x0, x1), i1.clamp(x0, x1));
            if i0 < i1 {
                let row = &mut self.px[y * self.w + i0..y * self.w + i1];
                if c.3 == 255 { row.fill(solid) } else { row.iter_mut().for_each(|d| mix(d, c, 255)) }
            }
            let edge = if i0 < i1 { (x0..i0).chain(i1..x1) } else { (x0..x1).chain(0..0) };
            for x in edge {
                let a = (0.5 - sdf(&r, &rad, x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0);
                if a > 0.0 {
                    let k = (a * self.cover(x, y) as f32) as u32;
                    mix(&mut self.px[y * self.w + x], c, k);
                }
            }
        }
    }
    fn border(&mut self, r: R, w: [f32; 4], c: [Rgba; 4], rad: Rad) {
        if rad == [0.0; 4] {
            let p = |v: f32| if v > 0.0 { v.max(1.0).round() } else { 0.0 };
            let (x0, y0, x1, y1) = (r.x.round(), r.y.round(), (r.x + r.w).round(), (r.y + r.h).round());
            let w = w.map(p);
            if (0..4).any(|i| w[i] > 0.0 && c[i] != c[(i + 1) % 4] && w[(i + 1) % 4] > 0.0) && w.iter().any(|w| *w > 1.0) {
                // Farklı renkli kenarlar köşede çapraz birleşir (CSS üçgenleri böyle çizilir)
                let q = R::new(x0, y0, x1 - x0, y1 - y0);
                let Some((a0, b0, a1, b1)) = self.bounds(&q) else { return };
                for y in b0..b1 {
                    for x in a0..a1 {
                        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                        let d = [fy - y0, x1 - fx, y1 - fy, fx - x0];
                        if (0..4).all(|i| d[i] > w[i]) { continue }
                        if let Some(i) = (0..4).filter(|i| w[*i] > 0.0).min_by(|a, b| (d[*a] / w[*a]).total_cmp(&(d[*b] / w[*b]))) {
                            let k = self.cover(x, y);
                            mix(&mut self.px[y * self.w + x], c[i], k);
                        }
                    }
                }
                return;
            }
            self.edge(R::new(x0, y0, x1 - x0, w[0]), c[0]);
            self.edge(R::new(x0, y1 - w[2], x1 - x0, w[2]), c[2]);
            self.edge(R::new(x0, y0 + w[0], w[3], y1 - y0 - w[0] - w[2]), c[3]);
            self.edge(R::new(x1 - w[1], y0 + w[0], w[1], y1 - y0 - w[0] - w[2]), c[1]);
            return;
        }
        let inn = R::new(r.x + w[3], r.y + w[0], (r.w - w[1] - w[3]).max(0.0), (r.h - w[0] - w[2]).max(0.0));
        let ir = [(rad[0] - w[0].max(w[3])).max(0.0), (rad[1] - w[0].max(w[1])).max(0.0), (rad[2] - w[2].max(w[1])).max(0.0), (rad[3] - w[2].max(w[3])).max(0.0)];
        let Some((x0, y0, x1, y1)) = self.bounds(&r) else { return };
        let m = rad.iter().fold(0f32, |a, b| a.max(*b)) + 1.0 + w.iter().fold(0f32, |a, b| a.max(*b));
        for y in y0..y1 {
            // Kutunun içi boştur, yalnızca kenarlar taranır
            let (i0, i1) = core(&r, m, &w, y);
            let (i0, i1) = (i0.clamp(x0, x1), i1.clamp(x0, x1));
            let edge = if i0 < i1 { (x0..i0).chain(i1..x1) } else { (x0..x1).chain(0..0) };
            for x in edge {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let a = (0.5 - sdf(&r, &rad, fx, fy)).clamp(0.0, 1.0) - (0.5 - sdf(&inn, &ir, fx, fy)).clamp(0.0, 1.0);
                if a > 0.0 {
                    // En yakın kenarın rengi
                    let d = [(fy - r.y, 0), (r.x + r.w - fx, 1), (r.y + r.h - fy, 2), (fx - r.x, 3)];
                    let i = d.iter().filter(|d| w[d.1] > 0.0).min_by(|a, b| a.0.total_cmp(&b.0)).map_or(0, |d| d.1);
                    let k = (a * self.cover(x, y) as f32) as u32;
                    mix(&mut self.px[y * self.w + x], c[i], k);
                }
            }
        }
    }
    fn dashed(&mut self, r: R, w: [f32; 4], c: [Rgba; 4], kd: [u8; 4], rad: Rad) {
        let two = |i: usize| kd[i] == 3 && w[i] >= 3.0;
        if (0..4).any(two) {
            let t: [f32; 4] = std::array::from_fn(|i| if two(i) { (w[i] / 3.0).round().max(1.0) } else { 0.0 });
            let g: [f32; 4] = std::array::from_fn(|i| if two(i) { w[i] - t[i] } else { 0.0 });
            self.border(r, t, c, rad);
            let q = R::new(r.x + g[3], r.y + g[0], (r.w - g[1] - g[3]).max(0.0), (r.h - g[0] - g[2]).max(0.0));
            self.border(q, t, c, std::array::from_fn(|i| (rad[i] - g[i].max(g[(i + 3) % 4])).max(0.0)));
        }
        let one: [f32; 4] = std::array::from_fn(|i| if two(i) { 0.0 } else { w[i] });
        let th = one.map(|v| if v > 0.0 { v.max(1.0).round() } else { 0.0 });
        if th == [0.0; 4] {
            return;
        }
        let (x0, y0, x1, y1) = (r.x.round(), r.y.round(), (r.x + r.w).round(), (r.y + r.h).round());
        let flat = rad == [0.0; 4];
        // Yuvarlak köşeler düz çizilir, kesikler köşelerin arasında başlar
        for (i, d) in rad.map(f32::ceil).into_iter().enumerate().filter(|x| x.1 > 0.0) {
            let q = match i { 0 => R::new(x0, y0, d, d), 1 => R::new(x1 - d, y0, d, d), 2 => R::new(x1 - d, y1 - d, d, d), _ => R::new(x0, y1 - d, d, d) };
            self.push(q, [0.0; 4]);
            self.border(r, one, c, rad);
            self.pop();
        }
        let area = self.clip.last().map_or(R::new(0.0, 0.0, self.w as f32, self.h as f32), |c| c.0);
        for i in 0..4 {
            let (t, across) = (th[i], i % 2 == 0);
            let (a, b) = match i { 0 => (x0 + rad[0].ceil(), x1 - rad[1].ceil()), 1 => (y0 + rad[1].ceil(), y1 - rad[2].ceil()), 2 => (x0 + rad[3].ceil(), x1 - rad[2].ceil()), _ => (y0 + rad[0].ceil(), y1 - rad[3].ceil()) };
            let len = b - a;
            if t <= 0.0 || len.is_nan() || len <= 0.0 {
                continue;
            }
            let (d, gap) = match kd[i] { 1 if t < 3.0 => (3.0 * t, 2.0 * t), 1 => (2.0 * t, t), 2 => (t, t), _ => (len, 0.0) };
            let n = ((len + gap) / (d + gap)).floor().max(1.0);
            // Aralık, çizginin iki ucu da dolu bitecek kadar açılır
            let step = if n < 2.0 { len } else { (len - d) / (n - 1.0) };
            let (lo, hi) = if across { (area.x, area.x + area.w) } else { (area.y, area.y + area.h) };
            let first = ((lo - a - d) / step).floor().max(0.0);
            let last = ((hi - a) / step).ceil().min(n - 1.0);
            for j in (0..20_000).map(|j| first + j as f32).take_while(|j| *j <= last) {
                let (mut p, mut q) = ((a + j * step).round(), (a + j * step + d).round().min(b));
                let dot = kd[i] == 2 && t >= 2.0;
                if !across && flat {
                    // Köşeyi yatay kenar çizdi
                    if dot && (j == 0.0 && th[0] > 0.0 || j == n - 1.0 && th[2] > 0.0) {
                        continue;
                    }
                    (p, q) = (p.max(y0 + th[0]), q.min(y1 - th[2]));
                }
                if q <= p {
                    continue;
                }
                let s = match i { 0 => R::new(p, y0, q - p, t), 1 => R::new(x1 - t, p, t, q - p), 2 => R::new(p, y1 - t, q - p, t), _ => R::new(x0, p, t, q - p) };
                if dot || flat {
                    self.rect(s, c[i], if dot { [t / 2.0; 4] } else { [0.0; 4] });
                } else {
                    self.push(s, [0.0; 4]);
                    self.border(r, one, c, rad);
                    self.pop();
                }
            }
        }
    }
    fn edge(&mut self, r: R, c: Rgba) {
        if r.w > 0.0 && r.h > 0.0 {
            self.rect(r, c, [0.0; 4]);
        }
    }
    fn shadow(&mut self, r: R, rad: Rad, s: &Shadow, k: f32) {
        let (b, sp) = (s.blur * k, s.spread * k);
        if s.inset {
            let q = R::new(r.x + s.x * k + sp, r.y + s.y * k + sp, (r.w - 2.0 * sp).max(0.0), (r.h - 2.0 * sp).max(0.0));
            let all = q.w <= 0.0 || q.h <= 0.0;
            let Some((x0, y0, x1, y1)) = self.bounds(&r) else { return };
            for y in y0..y1 {
                for x in x0..x1 {
                    let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                    let a = if all { 1.0 } else { (0.5 + sdf(&q, &[0.0; 4], fx, fy) / (2.0 * b.max(0.5))).clamp(0.0, 1.0) };
                    if a > 0.0 {
                        let e = (0.5 - sdf(&r, &rad, fx, fy)).clamp(0.0, 1.0);
                        let c = (a * e * self.cover(x, y) as f32) as u32;
                        mix(&mut self.px[y * self.w + x], s.color, c);
                    }
                }
            }
            return;
        }
        let q = R::new(r.x + s.x * k - sp, r.y + s.y * k - sp, r.w + 2.0 * sp, r.h + 2.0 * sp);
        let rad = rad.map(|v| (v + sp.max(0.0) + if s.under { 0.0 } else { b * 0.3 }).min(q.w.min(q.h) / 2.0));
        let big = R::new(q.x - b, q.y - b, q.w + 2.0 * b, q.h + 2.0 * b);
        let Some((x0, y0, x1, y1)) = self.bounds(&big) else { return };
        for y in y0..y1 {
            // Kutunun altı görünmez; bulanık zeminde (`under`) içi de boyanır
            let (i0, i1) = if s.under { (0, 0) } else { core(&r, 1.0, &[0.0; 4], y) };
            let (i0, i1) = (i0.clamp(x0, x1), i1.clamp(x0, x1));
            let mut edge = [(x0, x1), (0, 0)];
            if i0 < i1 {
                edge = [(x0, i0), (i1, x1)];
            } else if !s.under && self.clip.last().is_none_or(|c| c.1 == [0.0; 4]) {
                // Köşelerden uzakta uzaklık yalnızca satıra bağlıdır: o aralık tek değerle boyanır
                let fy = y as f32 + 0.5;
                let cy = fy - q.y - q.h / 2.0;
                let (r0, r1) = if cy < 0.0 { (rad[0], rad[1]) } else { (rad[3], rad[2]) };
                let near = q.h / 2.0 - cy.abs();
                let (l, r) = (q.x + near.max(r0), q.x + q.w - near.max(r1));
                let (a, z) = ((l.max(0.0).ceil() as usize).clamp(x0, x1), (r.max(0.0).floor() as usize).clamp(x0, x1));
                if a < z && l <= q.x + q.w / 2.0 && r >= q.x + q.w / 2.0 {
                    let t = (0.5 - (-near) / (2.0 * b.max(0.5))).clamp(0.0, 1.0);
                    let k = (t * t * (3.0 - 2.0 * t) * 255.0) as u32;
                    for d in &mut self.px[y * self.w + a..y * self.w + z] {
                        mix(d, s.color, k);
                    }
                    edge = [(x0, a), (z, x1)];
                }
            }
            for x in edge.into_iter().flat_map(|(a, z)| a..z) {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let soft = |d: f32| { let t = (0.5 - d / (2.0 * b.max(0.5))).clamp(0.0, 1.0); t * t * (3.0 - 2.0 * t) };
                let a = if s.under && rad[0] < q.w.min(q.h) * 0.3 {
                    // Bulanık dikdörtgen iki yönde ayrı ayrı yumuşar
                    soft(q.x - fx) * soft(fx - q.x - q.w) * soft(q.y - fy) * soft(fy - q.y - q.h)
                } else { soft(sdf(&q, &rad, fx, fy)) };
                let k = (a * self.cover(x, y) as f32) as u32;
                mix(&mut self.px[y * self.w + x], s.color, k);
            }
        }
    }
    fn grad(&mut self, r: R, g: &Grad, rad: Rad, k: f32) {
        let Some((x0, y0, x1, y1)) = self.bounds(&r) else { return };
        let a = g.angle.to_radians();
        let (dx, dy) = (a.sin(), -a.cos());
        let len = if g.conic { 1.0 } else if g.radial { r.w.hypot(r.h) / 2.0 } else { (r.w * dx.abs() + r.h * dy.abs()).max(1.0) };
        let n = g.stops.len();
        let mut at: Vec<Option<f32>> = g.stops.iter().map(|s| s.1.as_ref().and_then(|l| l.px(16.0, Some(len / k), Env { rem: 16.0, vw: 0.0, vh: 0.0 })).map(|v| v * k / len)).collect();
        at[0] = at[0].or(Some(0.0));
        at[n - 1] = at[n - 1].or(Some(1.0));
        let mut pos = vec![0f32; n];
        for i in 0..n {
            pos[i] = at[i].unwrap_or_else(|| {
                let l = (0..i).rev().find(|j| at[*j].is_some()).unwrap_or(0);
                let h = (i..n).find(|j| at[*j].is_some()).unwrap_or(n - 1);
                at[l].unwrap() + (at[h].unwrap() - at[l].unwrap()) * (i - l) as f32 / (h - l).max(1) as f32
            });
            if i > 0 {
                pos[i] = pos[i].max(pos[i - 1]);
            }
        }
        // Renkler önceden tabloya konur; piksel başına yalnızca konum hesaplanır
        const N: usize = 1024;
        let at = |t: f32| {
            let i = pos.iter().position(|p| *p > t).unwrap_or(n);
            if i == 0 { return g.stops[0].0 }
            if i == n { return g.stops[n - 1].0 }
            let f = (t - pos[i - 1]) / (pos[i] - pos[i - 1]).max(1e-5);
            let (a, b) = (g.stops[i - 1].0, g.stops[i].0);
            // Saydama geçişte rengin kararmaması için öteki ucun rengi kullanılır
            let (a, b) = (if a.3 == 0 { Rgba(b.0, b.1, b.2, 0) } else { a }, if b.3 == 0 { Rgba(a.0, a.1, a.2, 0) } else { b });
            let m = |p: u8, q: u8| (p as f32 + (q as f32 - p as f32) * f) as u8;
            Rgba(m(a.0, b.0), m(a.1, b.1), m(a.2, b.2), m(a.3, b.3))
        };
        // Yinelenen geçişte tablo tek bir döneme yayılır
        let (from, span) = (pos[0], pos[n - 1] - pos[0]);
        let rep = g.repeat && span > 1e-6;
        let fold = |t: f32| if rep { ((t - from) / span).rem_euclid(1.0) } else { t };
        let at = |t: f32| at(if rep { from + t * span } else { t });
        let lut: Vec<Rgba> = (0..=N).map(|i| at(i as f32 / N as f32)).collect();
        let plain = rad == [0.0; 4] && self.clip.last().is_none_or(|c| c.1 == [0.0; 4]);
        let flat = plain && !g.radial && !g.conic && lut.iter().all(|c| c.3 == 255);
        let solid: Vec<u32> = lut.iter().map(|c| (c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32).collect();
        for y in y0..y1 {
            let fy = y as f32 + 0.5 - r.y - r.h / 2.0;
            let row = fy * dy / len + 0.5;
            if !g.radial && !g.conic && dx.abs() < 1e-4 && plain {
                // Dikey geçişte satır tek renktir
                let c = at(fold(row));
                let px = &mut self.px[y * self.w + x0..y * self.w + x1];
                if c.3 == 255 { px.fill((c.0 as u32) << 16 | (c.1 as u32) << 8 | c.2 as u32) } else { px.iter_mut().for_each(|d| mix(d, c, 255)) }
                continue;
            }
            if let (true, false) = (flat, rep) {
                // Eğik ama saydamsız geçiş: karıştırma ve köşe hesabı gerekmez
                let (step, start) = (dx / len * N as f32, ((x0 as f32 + 0.5 - r.x - r.w / 2.0) * dx / len + row) * N as f32);
                for (i, d) in self.px[y * self.w + x0..y * self.w + x1].iter_mut().enumerate() { *d = solid[(start + i as f32 * step).clamp(0.0, N as f32) as usize] }
                continue;
            }
            for x in x0..x1 {
                let fx = x as f32 + 0.5 - r.x - r.w / 2.0;
                let t = if g.conic { ((fx.atan2(-fy).to_degrees() - g.angle) / 360.0).rem_euclid(1.0) } else if g.radial { fx.hypot(fy) / len } else { fx * dx / len + row };
                let c = lut[(fold(t).clamp(0.0, 1.0) * N as f32) as usize];
                let k = if plain { 255 } else {
                    let e = if rad == [0.0; 4] { 1.0 } else { (0.5 - sdf(&r, &rad, x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0) };
                    (e * self.cover(x, y) as f32) as u32
                };
                mix(&mut self.px[y * self.w + x], c, k);
            }
        }
    }
    fn image(&mut self, r: R, key: &Arc<str>, vis: R, rad: Rad, op: f32, pics: &Pics) {
        let (w, h) = pixels(&r);
        let Some((x0, y0, x1, y1)) = self.bounds(&vis.and(&r)) else { return };
        let Some(img) = pics.get(&(key.clone(), w, h)) else { return };
        let (ox, oy) = (r.x.round() as i64, r.y.round() as i64);
        for y in y0..y1 {
            for x in x0..x1 {
                let (sx, sy) = (x as i64 - ox, y as i64 - oy);
                if sx < 0 || sy < 0 || sx >= w as i64 || sy >= h as i64 {
                    continue;
                }
                let Some(c) = img.get(sy as usize * w as usize + sx as usize) else { continue };
                if c[3] == 0 {
                    continue;
                }
                let e = if rad == [0.0; 4] { 1.0 } else { (0.5 - sdf(&vis, &rad, x as f32 + 0.5, y as f32 + 0.5)).clamp(0.0, 1.0) };
                let k = (e * op * self.cover(x, y) as f32) as u32;
                mix(&mut self.px[y * self.w + x], Rgba(c[0], c[1], c[2], c[3]), k);
            }
        }
    }
    pub fn stamp(&mut self, p: &[[u8; 4]], w: usize, x: i64, y: i64) {
        // Simge de kırpma alanının dışına taşmaz
        let Some((x0, y0, x1, y1)) = self.bounds(&R::new(x as f32, y as f32, w as f32, p.len().div_ceil(w.max(1)) as f32)) else { return };
        for (i, c) in p.iter().enumerate() {
            let (a, b) = (x + (i % w) as i64, y + (i / w) as i64);
            if a >= x0 as i64 && b >= y0 as i64 && a < x1 as i64 && b < y1 as i64 {
                mix(&mut self.px[b as usize * self.w + a as usize], Rgba(c[0], c[1], c[2], c[3]), 255);
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, sh: &mut Shaper, x: f32, base: f32, t: &str, face: u16, px: f32, spacing: f32, c: Rgba) {
        if px < 1.0 || c.3 == 0 {
            return;
        }
        let clip = self.clip.last().map_or(R::new(0.0, 0.0, self.w as f32, self.h as f32), |c| c.0);
        if base + px < clip.y || base - px * 1.5 > clip.y + clip.h {
            return;
        }
        let (cx0, cy0, cx1, cy1) = (clip.x.floor().max(0.0) as i64, clip.y.floor().max(0.0) as i64, ((clip.x + clip.w).ceil() as i64).min(self.w as i64), ((clip.y + clip.h).ceil() as i64).min(self.h as i64));
        let by = base.round() as i64;
        let round = self.clip.last().is_some_and(|c| c.1 != [0.0; 4]);
        let mut x = x;
        for ch in t.chars() {
            let g = sh.glyph(face, ch);
            if g.id != 0 && ch != ' ' && x < cx1 as f32 + px && x > cx0 as f32 - px * 3.0 {
                let q = (x * 4.0).round() as i64;
                let b = sh.bitmap(g, px, q.rem_euclid(4) as u8);
                let gx = q.div_euclid(4) + b.x as i64;
                let gy = by + b.y as i64;
                // Kırpma sınırı satır satır değil, harf başına bir kez hesaplanır
                let (r0, r1) = ((cy0 - gy).max(0), (cy1 - gy).min(b.h as i64));
                let (k0, k1) = ((cx0 - gx).max(0), (cx1 - gx).min(b.w as i64));
                if r0 < r1 && k0 < k1 {
                    for row in r0..r1 {
                        let y = (gy + row) as usize;
                        let from = (row * b.w as i64 + k0) as usize;
                        let at = y * self.w + (gx + k0) as usize;
                        let n = (k1 - k0) as usize;
                        if round {
                            for (i, a) in b.a[from..from + n].iter().enumerate() {
                                let k = *a as u32 * self.cover((gx + k0) as usize + i, y) / 255;
                                mix(&mut self.px[at + i], c, k);
                            }
                        } else {
                            for (d, a) in self.px[at..at + n].iter_mut().zip(&b.a[from..from + n]) {
                                if *a > 0 {
                                    mix(d, c, *a as u32);
                                }
                            }
                        }
                    }
                }
            }
            x += g.adv * px + spacing;
        }
    }

    /// Bulanık yazı: harfler ayrı bir maskeye çizilir, maske yumuşatılıp renkle basılır
    #[allow(clippy::too_many_arguments)]
    fn glow(&mut self, sh: &mut Shaper, x: f32, base: f32, t: &str, face: u16, px: f32, spacing: f32, c: Rgba, blur: f32) {
        if px < 1.0 || c.3 == 0 {
            return;
        }
        if blur < 0.5 {
            return self.text(sh, x, base, t, face, px, spacing, c);
        }
        let r = ((blur * 0.47).round() as usize).clamp(1, 200);
        let pad = (3 * r + 1) as f32;
        let clip = self.clip.last().map_or(R::new(0.0, 0.0, self.w as f32, self.h as f32), |c| c.0);
        if base + px + pad < clip.y || base - px * 1.5 - pad > clip.y + clip.h {
            return;
        }
        let wide = sh.width(face, px, spacing, t);
        let area = R::new(x - pad, base - px * 1.5 - pad, wide + px + 2.0 * pad, px * 2.5 + 2.0 * pad).and(&R::new(clip.x - pad, clip.y - pad, clip.w + 2.0 * pad, clip.h + 2.0 * pad));
        if area.w.is_nan() || area.h.is_nan() || area.w < 1.0 || area.h < 1.0 {
            return;
        }
        let Some((x0, y0, x1, y1)) = self.bounds(&area) else { return };
        let (ax, ay) = (area.x.floor(), area.y.floor());
        let (w, h) = (area.w.ceil() as usize + 1, area.h.ceil() as usize + 1);
        let mut m = Canvas::new(w, h);
        m.text(sh, x - ax, base - ay, t, face, px, spacing, Rgba(0, 0, 0, 255));
        let mut a: Vec<u8> = m.px.iter().map(|p| (255 - (p & 255)) as u8).collect();
        soften(&mut a, w, h, r);
        for y in y0..y1 {
            for x in x0..x1 {
                let (u, v) = ((x as i64 - ax as i64) as usize, (y as i64 - ay as i64) as usize);
                if u >= w || v >= h || a[v * w + u] == 0 {
                    continue;
                }
                let k = a[v * w + u] as u32 * self.cover(x, y) / 255;
                mix(&mut self.px[y * self.w + x], c, k);
            }
        }
    }

    /// `k`: ekran ölçeği, (dx, dy): sayfanın ekrandaki konumu (piksel)
    pub fn draw(&mut self, items: &[It], sh: &mut Shaper, pics: &Pics, k: f32, dx: f32, dy: f32) {
        let depth = self.clip.len();
        let (mut dx, mut dy) = (dx, dy);
        // İç içe kaydırma ve yapışma: (dx, dy, görünen üst, alt, kapanınca çubuğu çizilecek alan)
        type Frame = (f32, f32, f32, f32, Option<(Arc<Area>, (f32, f32))>);
        let mut frames: Vec<Frame> = vec![];
        let (top, bottom) = self.clip.last().map_or((0.0, self.h as f32), |c| (c.0.y, c.0.y + c.0.h));
        let seen = |r: &R| r.y < bottom && r.y + r.h > top;
        let (mut lo, mut hi) = (top, bottom);
        for i in items {
            let m = |r: &R| R::new(r.x * k + dx, r.y * k + dy, r.w * k, r.h * k);
            match i {
                It::Rect(r, c, rad) => { let r = m(r); if seen(&r) { self.rect(r, *c, rad.map(|v| v * k)) } }
                It::Grad(r, g, rad) => { let r = m(r); if seen(&r) { self.grad(r, g, rad.map(|v| v * k), k) } }
                It::Border(r, w, c, rad) => { let r = m(r); if seen(&r) { self.border(r, w.map(|v| v * k), *c, rad.map(|v| v * k)) } }
                It::Dash(r, w, c, kd, rad) => { let r = m(r); if seen(&r) { self.dashed(r, w.map(|v| v * k), *c, *kd, rad.map(|v| v * k)) } }
                It::Shadow(r, rad, s) => self.shadow(m(r), rad.map(|v| v * k), s, k),
                It::Img(r, key, vis, rad, op) => { let r = m(r); if seen(&r) { self.image(r, key, m(vis), rad.map(|v| v * k), *op, pics) } }
                It::Text { x, base, text, face, size, spacing, c, .. } => self.text(sh, x * k + dx, base * k + dy, text, *face, size * k, spacing * k, *c),
                It::Glow { x, base, text, face, size, spacing, c, blur } => self.glow(sh, x * k + dx, base * k + dy, text, *face, size * k, spacing * k, *c, blur * k),
                It::Clip(r, rad) => { frames.push((dx, dy, lo, hi, None)); self.push(m(r), rad.map(|v| v * k)) }
                It::Unclip => if self.clip.len() > depth {
                    let f = frames.pop();
                    if let Some((x, y, a, b, bar)) = f {
                        (dx, dy, lo, hi) = (x, y, a, b);
                        if let Some((a, at)) = bar { for r in thumbs(&a, at).into_iter().flatten() { self.rect(R::new(r.x * k + dx, r.y * k + dy, r.w * k, r.h * k), Rgba(130, 130, 150, 150), [2.0 * k; 4]) } }
                    }
                    self.pop();
                },
                It::Roll(a) => {
                    let r = m(&a.r);
                    let at = self.rolls.get(&a.node).copied().unwrap_or(a.at);
                    (dx, dy, lo, hi) = ((dx + (a.at.0 - at.0) * k).round(), (dy + (a.at.1 - at.1) * k).round(), r.y, r.y + r.h);
                    if let Some(f) = frames.last_mut().filter(|_| !a.bare) { f.4 = Some((a.clone(), at)) }
                }
                It::Stick(s) => { frames.push((dx, dy, lo, hi, None)); dy += s.shift(s.y * k + dy, k, lo, hi).round() }
                It::Unstick => if let Some(f) = frames.pop() { (dx, dy, lo, hi) = (f.0, f.1, f.2, f.3) },
            }
        }
        self.clip.truncate(depth);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const INK: Rgba = Rgba(0, 0, 0, 255);
    fn dark(c: &Canvas, x: usize, y: usize) -> bool { c.px[y * c.w + x] & 255 < 128 }
    /// Satırda renk kaç kez değişiyor
    fn turns(c: &Canvas, y: usize) -> usize { (1..c.w).filter(|x| dark(c, *x, y) != dark(c, x - 1, y)).count() }

    #[test]
    fn blur() {
        let mut a = vec![0u8; 41 * 41];
        for y in 15..26 { for x in 15..26 { a[y * 41 + x] = 255 } }
        let sum = |a: &[u8]| a.iter().map(|v| *v as f32).sum::<f32>();
        let before = sum(&a);
        soften(&mut a, 41, 41, 3);
        assert!((sum(&a) / before - 1.0).abs() < 0.05, "{} {before}", sum(&a));
        assert!(a[20 * 41 + 20] > 180 && (1..250).contains(&a[20 * 41 + 12]) && a[0] == 0);
        assert_eq!(a[20 * 41 + 12], a[20 * 41 + 28]);
        soften(&mut [9], 1, 1, 50);
    }
    #[test]
    fn gradients() {
        let (a, b) = (INK, Rgba(255, 255, 255, 255));
        let p = |x: f32| Some(Len::Pct(x));
        let mut c = Canvas::new(80, 80);
        let all = R::new(0.0, 0.0, 80.0, 80.0);
        // Dörtte biri dolu pasta: yalnızca sağ üst
        let g = Grad { angle: 0.0, stops: vec![(a, p(0.0)), (a, p(25.0)), (b, p(25.0)), (b, p(100.0))], radial: false, conic: true, repeat: false };
        c.grad(all, &g, [0.0; 4], 1.0);
        assert_eq!([(60, 20), (60, 60), (20, 60), (20, 20)].map(|(x, y)| dark(&c, x, y)), [true, false, false, false]);
        // 10 piksel dolu, 10 piksel boş; her iki yönde
        let stops = vec![(a, Some(Len::Px(0.0))), (a, Some(Len::Px(10.0))), (b, Some(Len::Px(10.0))), (b, Some(Len::Px(20.0)))];
        for angle in [90.0, 180.0] {
            c.grad(all, &Grad { angle, stops: stops.clone(), radial: false, conic: false, repeat: true }, [0.0; 4], 1.0);
            let at = |i: usize| if angle == 90.0 { dark(&c, i, 40) } else { dark(&c, 40, i) };
            assert_eq!([5, 15, 25, 35, 65, 75].map(at), [true, false, true, false, true, false], "{angle}");
        }
    }
    #[test]
    fn border_lines() {
        let draw = |w: f32, kind: u8, rad: f32| {
            let mut c = Canvas::new(120, 60);
            c.dashed(R::new(0.0, 0.0, 120.0, 60.0), [w; 4], [INK; 4], [kind; 4], [rad; 4]);
            c
        };
        for kind in [1, 2] {
            for rad in [0.0, 12.0] {
                let c = draw(4.0, kind, rad);
                assert!(turns(&c, 2) >= 14, "çeşit {kind} köşe {rad}: {}", turns(&c, 2));
                assert!((8..52).any(|y| dark(&c, 2, y)) && (8..52).any(|y| !dark(&c, 2, y)));
                assert!(!dark(&c, 60, 30));
            }
        }
        let c = draw(4.0, 1, 0.0);
        assert!([(1, 1), (118, 1), (1, 58), (118, 58)].into_iter().all(|(x, y)| dark(&c, x, y)));
        for rad in [0.0, 12.0] {
            let c = draw(6.0, 3, rad);
            assert_eq!([0, 1, 2, 3, 4, 5, 6].map(|y| dark(&c, 60, y)), [true, true, false, false, true, true, false]);
        }
        // Uçuk boylar da sınırlı sürede biter
        let t = std::time::Instant::now();
        for w in [0.1, 1.0, 1e30, f32::INFINITY] {
            Canvas::new(300, 300).dashed(R::new(-1e30, -5.0, 1e38, 1e38), [w; 4], [INK; 4], [1, 2, 3, 1], [0.0, 5.0, 1e30, 0.0]);
        }
        assert!(t.elapsed().as_secs() < 2);
    }
}
