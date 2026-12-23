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
    /// Döndürülmüş ya da eğilmiş bölüm: (içindekiler, [a b c d e f], ara çizimin ölçeği)
    Turn(Arc<Vec<It>>, [f32; 6], f32),
}

fn map(t: &[f32; 6], x: f32, y: f32) -> (f32, f32) {
    (t[0] * x + t[2] * y + t[4], t[1] * x + t[3] * y + t[5])
}
/// Dönüşümden sonra kutuyu içine alan dik kutu
fn hull(t: &[f32; 6], r: &R) -> R {
    let p = [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)].map(|(x, y)| map(t, x, y));
    let (x0, y0) = p.iter().fold((f32::MAX, f32::MAX), |a, p| (a.0.min(p.0), a.1.min(p.1)));
    let (x1, y1) = p.iter().fold((f32::MIN, f32::MIN), |a, p| (a.0.max(p.0), a.1.max(p.1)));
    R::new(x0, y0, x1 - x0, y1 - y0)
}
impl It {
    /// Kapladığı yer
    fn area(&self) -> Option<R> {
        Some(match self {
            It::Rect(r, ..) | It::Grad(r, ..) | It::Border(r, ..) | It::Dash(r, ..) => *r,
            It::Img(r, _, v, ..) => r.and(v),
            It::Shadow(r, _, s) if s.inset => *r,
            It::Shadow(r, _, s) => { let g = s.blur + s.spread.max(0.0); R::new(r.x + s.x - g, r.y + s.y - g, r.w + 2.0 * g, r.h + 2.0 * g) }
            It::Text { x, base, w, size, .. } => R::new(*x - size * 0.2, base - size * 1.4, w + size * 0.4, size * 2.0),
            It::Glow { x, base, text, size, blur, .. } => { let g = blur * 1.5; R::new(x - g, base - size * 1.4 - g, text.chars().count() as f32 * size + 2.0 * g, size * 2.0 + 2.0 * g) }
            It::Turn(l, t, _) => hull(t, &area(l)?),
            It::Clip(..) | It::Unclip => return None,
        })
    }
    /// Büyütülmüş kopyası; yazılar keskin ve seçilebilir kalır
    fn zoom(&self, k: f32, dx: f32, dy: f32) -> It {
        let m = |r: &R| R::new(r.x * k + dx, r.y * k + dy, r.w * k, r.h * k);
        let q = |r: &Rad| r.map(|v| v * k);
        match self {
            It::Rect(r, c, a) => It::Rect(m(r), *c, q(a)),
            It::Grad(r, g, a) => It::Grad(m(r), g.clone(), q(a)),
            It::Border(r, w, c, a) => It::Border(m(r), q(w), *c, q(a)),
            It::Dash(r, w, c, d, a) => It::Dash(m(r), q(w), *c, *d, q(a)),
            It::Shadow(r, a, s) => It::Shadow(m(r), q(a), Arc::new(Shadow { x: s.x * k, y: s.y * k, blur: s.blur * k, spread: s.spread * k, color: s.color, inset: s.inset })),
            It::Img(r, u, v, a, o) => It::Img(m(r), u.clone(), m(v), q(a), *o),
            It::Text { x, base, w, text, face, size, spacing, c, node } => It::Text { x: x * k + dx, base: base * k + dy, w: w * k, text: text.clone(), face: *face, size: size * k, spacing: spacing * k, c: *c, node: *node },
            It::Glow { x, base, text, face, size, spacing, c, blur } => It::Glow { x: x * k + dx, base: base * k + dy, text: text.clone(), face: *face, size: size * k, spacing: spacing * k, c: *c, blur: blur * k },
            It::Clip(r, a) => It::Clip(m(r), q(a)),
            It::Unclip => It::Unclip,
            It::Turn(l, t, z) => It::Turn(l.clone(), [t[0] * k, t[1] * k, t[2] * k, t[3] * k, t[4] * k + dx, t[5] * k + dy], z * k),
        }
    }
    /// Resimlerin ekrandaki yeri ve çizileceği boy
    pub fn pictures(&self, out: &mut Vec<(R, Arc<str>)>) {
        match self {
            It::Img(r, k, ..) => out.push((*r, k.clone())),
            It::Turn(l, t, z) => {
                let n = out.len();
                l.iter().for_each(|i| i.pictures(out));
                for (r, _) in &mut out[n..] { let h = hull(t, r); *r = R::new(h.x, h.y, r.w * z, r.h * z) }
            }
            _ => {}
        }
    }
    /// Yazılarda geçen harfler
    pub fn letters(&self, out: &mut std::collections::HashSet<char>) {
        match self {
            It::Text { text, .. } => out.extend(text.chars()),
            It::Turn(l, ..) => l.iter().for_each(|i| i.letters(out)),
            _ => {}
        }
    }
}
fn area(l: &[It]) -> Option<R> {
    l.iter().filter_map(It::area).filter(|r| r.w > 0.0 && r.h > 0.0 && (r.x + r.y + r.w + r.h).is_finite()).reduce(|a, b| {
        let (x, y) = (a.x.min(b.x), a.y.min(b.y));
        R::new(x, y, (a.x + a.w).max(b.x + b.w) - x, (a.y + a.h).max(b.y + b.h) - y)
    })
}

#[derive(Default, Debug)]
pub struct List {
    pub items: Vec<It>,
    /// Kaydırmayla oynamayan öğeler
    pub fixed: Vec<It>,
    pub hits: Vec<(R, Id, bool)>,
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
    clips: Vec<(R, Rad)>,
    /// Üstteki katmanların kırpma alanı
    outer: Option<R>,
    /// Akıştan çıkarılmış bir kutunun içinde
    away: bool,
    /// İç içe dönüşüm sayısı ve hepsinin toplam çizim yükü
    turns: u32,
    spent: f32,
}
pub type Place = (R, Id, bool, Option<R>);

type Later<'b> = Vec<(i32, usize, &'b Bx, f32, f32, Vec<(R, Rad)>)>;

fn fade(c: Rgba, o: f32) -> Rgba {
    Rgba(c.0, c.1, c.2, (c.3 as f32 * o) as u8)
}

fn frame(s: &Style, r: R, bw: [f32; 4], rad: Rad) -> It {
    let c = std::array::from_fn(|i| fade(s.bc[i].unwrap_or(s.color), s.opacity));
    if s.bk == [0; 4] { It::Border(r, bw, c, rad) } else { It::Dash(r, bw, c, s.bk, rad) }
}

impl<'a> Builder<'a> {
    pub fn new(dom: &'a Dom, sh: &'a mut Shaper, env: Env, focus: Option<(Id, usize)>, values: &'a HashMap<Id, String>, sizes: &'a HashMap<Arc<str>, Natural>, key: &'a dyn Fn(&str) -> Arc<str>) -> Self {
        Self { dom, sh, env, focus, values, sizes, key, wanted: vec![], list: List::default(), all: None, clips: vec![], outer: None, away: false, turns: 0, spent: 0.0 }
    }

    pub fn run(mut self, root: &Bx) -> (List, Vec<Arc<str>>, Option<Vec<Place>>) {
        // Kök ya da body arka planı bütün pencereyi kaplar
        let body = root.kids.iter().find(|k| k.node.is_some_and(|n| self.dom.tag(n) == "body"));
        let src = if root.s.bg.3 > 0 || root.s.bg_img.is_some() || root.s.grads.is_some() { Some(root) } else { body };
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
        if let Some(l) = &mut self.all { l.push((r, n, fixed, s)) }
    }

    /// `translate` kayması
    fn slide(&self, b: &Bx) -> (f32, f32) {
        let p = |l: &Len, of: f32| l.px(b.s.size, Some(of), self.env).unwrap_or(0.0);
        b.s.shift.as_ref().map_or((0.0, 0.0), |(x, y)| (p(x, b.w), p(y, b.h)))
    }

    fn stack(&mut self, b: &Bx, ox: f32, oy: f32, out: &mut Vec<It>, fixed: bool) {
        let Some(m) = b.s.turn else { return self.flat(b, ox, oy, out, fixed) };
        let (hits, all) = (self.list.hits.len(), self.all.as_ref().map_or(0, Vec::len));
        let mut sub = vec![];
        self.turns += 1;
        self.flat(b, ox, oy, &mut sub, fixed);
        self.turns -= 1;
        let (sx, sy) = self.slide(b);
        let p = |l: &Len, of: f32| l.px(b.s.size, Some(of), self.env).unwrap_or(of / 2.0);
        let (px, py) = b.s.turn_at.as_ref().map_or((b.w / 2.0, b.h / 2.0), |a| (p(&a.0, b.w), p(&a.1, b.h)));
        let (cx, cy) = (ox + b.x + sx + px, oy + b.y + sy + py);
        let t = [m[0], m[1], m[2], m[3], cx - m[0] * cx - m[2] * cy, cy - m[1] * cx - m[3] * cy];
        if (m[0] * m[3] - m[1] * m[2]).abs() < 1e-5 {
            // Sıfıra küçültülmüş ya da yandan görünen kutu
            self.list.hits.truncate(hits);
            return;
        }
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        let even = near(m[1], 0.0) && near(m[2], 0.0) && near(m[0], m[3]) && m[0] > 0.0;
        let Some(r) = area(&sub) else { return };
        let norm = m[0].hypot(m[1]).max(m[2].hypot(m[3]));
        let size = (r.w * r.h).min(self.env.vw * self.env.vh * 4.0) * norm * norm;
        // Küçük parçalar iki kat ayrıntılı çizilip küçültülür; kenarlar ve yazılar pürüzsüz olur
        let z = norm * if size < 250_000.0 { 2.0 } else { 1.0 };
        let cost = size * (z / norm).powi(2) * (1u32 << self.turns.min(8)) as f32;
        if !even && (self.turns > 2 || self.spent + cost > 3e7 || !cost.is_finite()) {
            out.append(&mut sub);
            return;
        }
        for h in &mut self.list.hits[hits..] { h.0 = hull(&t, &h.0) }
        for a in self.all.iter_mut().flat_map(|a| a[all..].iter_mut()) {
            a.0 = hull(&t, &a.0);
            a.3 = a.3.map(|r| hull(&t, &r));
        }
        if even { out.extend(sub.iter().map(|i| i.zoom(m[0], t[4], t[5]))) } else {
            self.spent += cost;
            out.push(It::Turn(Arc::new(sub), t, z));
        }
    }

    fn flat(&mut self, b: &Bx, ox: f32, oy: f32, out: &mut Vec<It>, fixed: bool) {
        let mut later: Later = vec![];
        self.own(b, ox, oy, out, fixed);
        let mut inner = vec![];
        self.inside(b, ox, oy, &mut inner, &mut later, fixed);
        later.sort_by_key(|l| (l.0, l.1));
        let mut done = false;
        let away = self.away;
        for (z, _, k, x, y, clips) in later {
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
            clips.iter().for_each(|c| out.push(It::Clip(c.0, c.1)));
            let n = clips.len();
            let keep = std::mem::replace(&mut self.clips, vec![]);
            let o = self.outer;
            self.outer = clips.iter().fold(o, |a, c| Some(a.map_or(c.0, |a| a.and(&c.0))));
            self.stack(k, x, y, out, fixed);
            (self.clips, self.outer) = (keep, o);
            (0..n).for_each(|_| out.push(It::Unclip));
        }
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
        let (dx, dy) = self.slide(b);
        (x, y) = (x + dx, y + dy);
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
                if let Some(r) = self.seen(r) { self.list.hits.push((r, t, fixed)) }
            }
        }
        for sh in s.shadow.iter().rev() {
            out.push(It::Shadow(r, rad, sh.clone()));
        }
        let root = b.node.is_some_and(|n| matches!(self.dom.tag(n), "html" | "body")) && self.list.canvas == Some(s.bg);
        self.ground(s, r, rad, out, root);
        for sh in s.inner.iter().rev() {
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
        if s.bg.3 > 0 && !skip {
            out.push(It::Rect(r, fade(s.bg, s.opacity), rad));
        }
        self.grads(s, r, rad, out, false);
        self.picture(s, r, rad, out);
        self.grads(s, r, rad, out, true);
    }
    /// Zemindeki geçişler: `over` resmin üstündekiler
    fn grads(&mut self, s: &Style, r: R, rad: Rad, out: &mut Vec<It>, over: bool) {
        for (g, _) in s.grads.iter().flat_map(|g| g.iter()).filter(|g| g.1 == over) {
            let g = if s.opacity < 1.0 { let mut g = (**g).clone(); g.stops.iter_mut().for_each(|x| x.0 = fade(x.0, s.opacity)); Arc::new(g) } else { g.clone() };
            // Boyu verilmiş geçiş döşenir (kareli ve noktalı zeminler)
            if let (BgSize::Fixed(a, b), None) = (&s.bg_size, &s.bg_img) {
                let px = |l: &Len, of: f32| l.px(s.size, Some(of), self.env);
                let (w, h) = (px(a, r.w).unwrap_or(r.w), px(b, r.h).unwrap_or(r.h));
                let (nx, ny) = (if s.bg_rep.0 { r.w / w + 2.0 } else { 1.0 }, if s.bg_rep.1 { r.h / h + 2.0 } else { 1.0 });
                if w >= 1.0 && h >= 1.0 && nx * ny < 3000.0 && (w < r.w || h < r.h) {
                    let (x0, y0) = (r.x + px(&s.bg_pos.0, r.w - w).unwrap_or(0.0), r.y + px(&s.bg_pos.1, r.h - h).unwrap_or(0.0));
                    let run = |at: f32, step: f32, lo: f32, hi: f32, rep: bool| -> Vec<f32> {
                        if !rep { return vec![at] }
                        let first = at - ((at - lo) / step).ceil() * step;
                        (0..3000).map(|i| first + i as f32 * step).take_while(|v| *v < hi).collect()
                    };
                    out.push(It::Clip(r, rad));
                    let ys = run(y0, h, r.y, r.y + r.h, s.bg_rep.1);
                    for x in run(x0, w, r.x, r.x + r.w, s.bg_rep.0) {
                        out.extend(ys.iter().map(|y| It::Grad(R::new(x, *y, w, h), g.clone(), [0.0; 4])));
                    }
                    out.push(It::Unclip);
                    continue;
                }
            }
            out.push(It::Grad(r, g, rad));
        }
    }
    fn picture(&mut self, s: &Style, r: R, rad: Rad, out: &mut Vec<It>) {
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
        let (dx, dy) = self.slide(b);
        (x, y) = (x + dx, y + dy);
        let clip = s.clip && !b.node.is_some_and(|n| matches!(self.dom.tag(n), "html" | "body"));
        if clip {
            let c = (R::new(x + s.border(3), y + s.border(0), b.w - s.border(1) - s.border(3), b.h - s.border(0) - s.border(2)), self.radius(b));
            out.push(It::Clip(c.0, c.1));
            self.clips.push(c);
        }
        // Önce bloklar, sonra float'lar, en üstte metin
        let order = |k: &Bx| (k.s.float != 0) as u8;
        for pass in 0..2 {
            for k in b.kids.iter().filter(|k| order(k) == pass) {
                if k.s.pos != Pos::Static || (k.s.z.is_some() && matches!(b.k, Kind::Flex | Kind::Grid)) || k.s.opacity < 1.0 && s.opacity == 1.0 || k.s.turn.is_some() {
                    later.push((k.s.z.unwrap_or(0), later.len(), k, x, y, self.clips.clone()));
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
                        if let Some(r) = self.seen(r) { self.list.hits.push((r, t, fixed)) }
                    }
                }
                Frag::Text { x: fx, base, w, text, s, node } if s.visible => {
                    let c = fade(s.color, s.opacity);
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
                    out.push(It::Text { x: tx, base: ty, w: *w, text: text.as_str().into(), face: f, size: s.size, spacing: s.spacing, c, node: *node });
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
        }
    }
}

/// Tıklanabilir en yakın ata
pub fn target(d: &Dom, n: Id) -> Option<Id> {
    d.up(n, |d, x| match d.tag(x) {
        "a" => d.attr(x, "href").is_some(),
        "input" => d.attr(x, "type") != Some("hidden"),
        "button" | "select" | "textarea" | "summary" | "label" => true,
        _ => false,
    })
}

// ---- pikseller ----

pub struct Canvas {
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
    dx.max(dy).min(0.0) + dx.max(0.0).hypot(dy.max(0.0)) - q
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

/// Harf kenarlarının koyuluğu. Koyu yazı olduğu gibi basılınca soluk ve ince görünür; öteki tarayıcılar da kenarı koyultur.
fn tones() -> &'static [[u8; 256]; 4] {
    static T: std::sync::OnceLock<[[u8; 256]; 4]> = std::sync::OnceLock::new();
    T.get_or_init(|| std::array::from_fn(|i| std::array::from_fn(|a| {
        let (a, k) = (a as f32 / 255.0, i as f32 * 0.25);
        (a * (k + 1.0) / (a * k + 1.0) * 255.0).round() as u8
    })))
}
/// Açık renkli yazıda düzeltme yapılmaz
fn tone(c: Rgba) -> usize {
    let l = (c.0 as f32 * 0.3 + c.1 as f32 * 0.59 + c.2 as f32 * 0.11) / 255.0;
    ((1.0 - l) * 3.99) as usize
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![0xffffff; w * h], clip: vec![] }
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
        let rad = rad.map(|v| (v + sp.max(0.0) + b * 0.3).min(q.w.min(q.h) / 2.0));
        let big = R::new(q.x - b, q.y - b, q.w + 2.0 * b, q.h + 2.0 * b);
        let Some((x0, y0, x1, y1)) = self.bounds(&big) else { return };
        for y in y0..y1 {
            // Kutunun altı görünmez
            let (i0, i1) = core(&r, 1.0, &[0.0; 4], y);
            let (i0, i1) = (i0.clamp(x0, x1), i1.clamp(x0, x1));
            let edge = if i0 < i1 { (x0..i0).chain(i1..x1) } else { (x0..x1).chain(0..0) };
            for x in edge {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = (0.5 - sdf(&q, &rad, fx, fy) / (2.0 * b.max(0.5))).clamp(0.0, 1.0);
                let a = t * t * (3.0 - 2.0 * t);
                let k = (a * self.cover(x, y) as f32) as u32;
                mix(&mut self.px[y * self.w + x], s.color, k);
            }
        }
    }
    fn grad(&mut self, r: R, g: &Grad, rad: Rad, k: f32) {
        let Some((x0, y0, x1, y1)) = self.bounds(&r) else { return };
        let a = g.angle.to_radians();
        let (dx, dy) = (a.sin(), -a.cos());
        let mid = |l: &Len, of: f32| l.px(16.0, Some(of / k), Env { rem: 16.0, vw: 0.0, vh: 0.0 }).map_or(of / 2.0, |v| v * k);
        let (cx, cy) = (mid(&g.at.0, r.w), mid(&g.at.1, r.h));
        // Dairesel geçişin yatay ve dikey yarıçapı
        let (rx, ry) = {
            let (l, m) = ((cx.abs(), (r.w - cx).abs()), (cy.abs(), (r.h - cy).abs()));
            let (x, y) = if g.reach < 2 { (l.0.min(l.1), m.0.min(m.1)) } else { (l.0.max(l.1), m.0.max(m.1)) };
            let corner = g.reach % 2 == 1;
            match &g.ray {
                Some((a, b)) => (mid(a, r.w), if g.circle { mid(a, r.w) } else { mid(b, r.h) }),
                None if g.circle => { let v = if corner { x.hypot(y) } else if g.reach < 2 { x.min(y) } else { x.max(y) }; (v, v) }
                None => { let q = if corner { std::f32::consts::SQRT_2 } else { 1.0 }; (x * q, y * q) }
            }
        };
        let (rx, ry) = (rx.max(0.01), ry.max(0.01));
        let len = if g.conic { 1.0 } else if g.radial { rx } else { (r.w * dx.abs() + r.h * dy.abs()).max(1.0) };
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
        let steps = ((if g.conic { r.w + r.h } else { len }) * 2.0).clamp(64.0, 1024.0) as usize;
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
        let lut: Vec<Rgba> = (0..=steps).map(|i| at(i as f32 / steps as f32)).collect();
        let plain = rad == [0.0; 4] && self.clip.last().is_none_or(|c| c.1 == [0.0; 4]);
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
            for x in x0..x1 {
                let fx = x as f32 + 0.5 - r.x - r.w / 2.0;
                let (gx, gy) = (fx + r.w / 2.0 - cx, fy + r.h / 2.0 - cy);
                let t = if g.conic { ((gx.atan2(-gy).to_degrees() - g.angle) / 360.0).rem_euclid(1.0) } else if g.radial { (gx / rx).hypot(gy / ry) } else { fx * dx / len + row };
                let c = lut[(fold(t).clamp(0.0, 1.0) * steps as f32) as usize];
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
        for (i, c) in p.iter().enumerate() {
            let (a, b) = (x + (i % w) as i64, y + (i / w) as i64);
            if a >= 0 && b >= 0 && (a as usize) < self.w && (b as usize) < self.h {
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
        let tone = &tones()[tone(c)];
        let mut last = None;
        for ch in t.chars() {
            let (kern, g) = sh.step(&mut last, face, ch);
            x += kern * px;
            if g.id != 0 && ch != ' ' && x < cx1 as f32 + px && x > cx0 as f32 - px * 3.0 {
                let q = (x * 4.0).round() as i64;
                let b = sh.bitmap(g, px, q.rem_euclid(4) as u8);
                let gx = q.div_euclid(4) + b.x as i64;
                let gy = by + b.y as i64;
                for row in 0..b.h as i64 {
                    let y = gy + row;
                    if y < cy0 || y >= cy1 {
                        continue;
                    }
                    for col in 0..b.w as i64 {
                        let xx = gx + col;
                        let a = tone[b.a[(row * b.w as i64 + col) as usize] as usize];
                        if a > 0 && xx >= cx0 && xx < cx1 {
                            let k = if round { a as u32 * self.cover(xx as usize, y as usize) / 255 } else { a as u32 };
                            mix(&mut self.px[y as usize * self.w + xx as usize], c, k);
                        }
                    }
                }
            }
            x += g.adv * px + spacing;
        }
    }

    /// Döndürülmüş bölüm: önce kendi düzleminde, bir beyaz bir siyah zemine çizilir; ikisinin farkı saydamlığı verir
    fn turned(&mut self, l: &[It], t: &[f32; 6], z: f32, sh: &mut Shaper, pics: &Pics, k: f32, dx: f32, dy: f32) {
        let Some(all) = area(l) else { return };
        let t = [t[0] * k, t[1] * k, t[2] * k, t[3] * k, t[4] * k + dx, t[5] * k + dy];
        let det = t[0] * t[3] - t[1] * t[2];
        let Some((x0, y0, x1, y1)) = self.bounds(&hull(&t, &all)) else { return };
        if det.abs() < 1e-9 || !det.is_finite() { return }
        let back = [t[3] / det, -t[1] / det, -t[2] / det, t[0] / det, (t[2] * t[5] - t[3] * t[4]) / det, (t[1] * t[4] - t[0] * t[5]) / det];
        let q = z * k;
        let see = hull(&back, &R::new(x0 as f32, y0 as f32, (x1 - x0) as f32, (y1 - y0) as f32)).and(&all);
        let (ox, oy) = ((see.x * q).floor() - 2.0, (see.y * q).floor() - 2.0);
        let (w, h) = ((see.w * q).ceil() + 6.0, (see.h * q).ceil() + 6.0);
        if w.is_nan() || h.is_nan() || w * h > 1.6e7 { return }
        let (mut light, mut dark) = (Canvas::new(w as usize, h as usize), Canvas::new(w as usize, h as usize));
        dark.px.fill(0);
        light.draw(l, sh, pics, q, -ox, -oy);
        dark.draw(l, sh, pics, q, -ox, -oy);
        let w = light.w;
        for y in y0..y1 {
            for x in x0..x1 {
                let (u, v) = map(&back, x as f32 + 0.5, y as f32 + 0.5);
                let (u, v) = (u * q - ox - 0.5, v * q - oy - 0.5);
                if u < 0.0 || v < 0.0 || u >= (w - 1) as f32 || v >= (light.h - 1) as f32 { continue }
                let (i, fu, fv) = (v as usize * w + u as usize, ((u.fract()) * 256.0) as u32, ((v.fract()) * 256.0) as u32);
                let at = |p: &[u32], s: u32| {
                    let c = |j: usize| p[j] >> s & 255;
                    ((c(i) * (256 - fu) + c(i + 1) * fu) * (256 - fv) + (c(i + w) * (256 - fu) + c(i + w + 1) * fu) * fv) >> 16
                };
                let (lo, hi) = ([16, 8, 0].map(|s| at(&dark.px, s)), at(&light.px, 8));
                let a = 255 - hi.saturating_sub(lo[1]).min(255);
                if a == 0 { continue }
                let c = lo.map(|v| (v * 255 / a).min(255) as u8);
                let cover = self.cover(x, y);
                mix(&mut self.px[y * self.w + x], Rgba(c[0], c[1], c[2], a as u8), cover);
            }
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
        let m = |r: &R| R::new(r.x * k + dx, r.y * k + dy, r.w * k, r.h * k);
        let depth = self.clip.len();
        let (top, bottom) = self.clip.last().map_or((0.0, self.h as f32), |c| (c.0.y, c.0.y + c.0.h));
        let seen = |r: &R| r.y < bottom && r.y + r.h > top;
        for i in items {
            match i {
                It::Rect(r, c, rad) => { let r = m(r); if seen(&r) { self.rect(r, *c, rad.map(|v| v * k)) } }
                It::Grad(r, g, rad) => { let r = m(r); if seen(&r) { self.grad(r, g, rad.map(|v| v * k), k) } }
                It::Border(r, w, c, rad) => { let r = m(r); if seen(&r) { self.border(r, w.map(|v| v * k), *c, rad.map(|v| v * k)) } }
                It::Dash(r, w, c, kd, rad) => { let r = m(r); if seen(&r) { self.dashed(r, w.map(|v| v * k), *c, *kd, rad.map(|v| v * k)) } }
                It::Shadow(r, rad, s) => self.shadow(m(r), rad.map(|v| v * k), s, k),
                It::Img(r, key, vis, rad, op) => { let r = m(r); if seen(&r) { self.image(r, key, m(vis), rad.map(|v| v * k), *op, pics) } }
                It::Text { x, base, text, face, size, spacing, c, .. } => self.text(sh, x * k + dx, base * k + dy, text, *face, size * k, spacing * k, *c),
                It::Glow { x, base, text, face, size, spacing, c, blur } => self.glow(sh, x * k + dx, base * k + dy, text, *face, size * k, spacing * k, *c, blur * k),
                It::Clip(r, rad) => self.push(m(r), rad.map(|v| v * k)),
                It::Turn(l, t, z) => self.turned(l, t, *z, sh, pics, k, dx, dy),
                It::Unclip => if self.clip.len() > depth { self.pop() },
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
        let g = Grad { angle: 0.0, stops: vec![(a, p(0.0)), (a, p(25.0)), (b, p(25.0)), (b, p(100.0))], radial: false, conic: true, repeat: false, ..Default::default() };
        c.grad(all, &g, [0.0; 4], 1.0);
        assert_eq!([(60, 20), (60, 60), (20, 60), (20, 20)].map(|(x, y)| dark(&c, x, y)), [true, false, false, false]);
        // 10 piksel dolu, 10 piksel boş; her iki yönde
        let stops = vec![(a, Some(Len::Px(0.0))), (a, Some(Len::Px(10.0))), (b, Some(Len::Px(10.0))), (b, Some(Len::Px(20.0)))];
        for angle in [90.0, 180.0] {
            c.grad(all, &Grad { angle, stops: stops.clone(), radial: false, conic: false, repeat: true, ..Default::default() }, [0.0; 4], 1.0);
            let at = |i: usize| if angle == 90.0 { dark(&c, i, 40) } else { dark(&c, 40, i) };
            assert_eq!([5, 15, 25, 35, 65, 75].map(at), [true, false, true, false, true, false], "{angle}");
        }
    }
    #[test]
    fn radial() {
        let g = Grad { stops: vec![(INK, None), (INK, Some(Len::Pct(50.0))), (Rgba(255, 255, 255, 255), Some(Len::Pct(50.0)))], radial: true, reach: 2, at: (Len::Pct(50.0), Len::Pct(50.0)), ..Default::default() };
        let mut c = Canvas::new(80, 40);
        c.grad(R::new(0.0, 0.0, 80.0, 40.0), &g, [0.0; 4], 1.0);
        // Kutu yassıysa geçiş de yassıdır: yarıçap yatayda 20, dikeyde 10
        assert_eq!([(40, 20), (57, 20), (63, 20), (40, 28), (40, 32)].map(|(x, y)| dark(&c, x, y)), [true, true, false, true, false]);
        c.grad(R::new(0.0, 0.0, 80.0, 40.0), &Grad { circle: true, at: (Len::Px(0.0), Len::Px(0.0)), ..g }, [0.0; 4], 1.0);
        assert_eq!([(2, 2), (38, 2), (43, 2), (2, 38)].map(|(x, y)| dark(&c, x, y)), [true, true, false, true]);
    }
    #[test]
    fn turned() {
        let fonts = crate::text::Fonts::load();
        let mut sh = Shaper::new(fonts);
        let draw = |m: [f32; 4], sh: &mut Shaper| {
            let mut c = Canvas::new(100, 100);
            // Ortası (50, 50) olan 60x20 kutu
            let l = Arc::new(vec![It::Rect(R::new(20.0, 40.0, 60.0, 20.0), INK, [0.0; 4])]);
            let t = [m[0], m[1], m[2], m[3], 50.0 - m[0] * 50.0 - m[2] * 50.0, 50.0 - m[1] * 50.0 - m[3] * 50.0];
            c.draw(&[It::Turn(l, t, 2.0)], sh, &Pics::new(), 1.0, 0.0, 0.0);
            c
        };
        let c = draw([0.0, 1.0, -1.0, 0.0], &mut sh);
        assert_eq!([(50, 25), (50, 75), (45, 50), (25, 50), (75, 50)].map(|(x, y)| dark(&c, x, y)), [true, true, true, false, false]);
        assert_eq!(c.px[0], 0xffffff);
        let s = std::f32::consts::FRAC_1_SQRT_2;
        let c = draw([s, s, -s, s], &mut sh);
        assert_eq!([(50, 50), (65, 65), (35, 35), (35, 65), (65, 35)].map(|(x, y)| dark(&c, x, y)), [true, true, true, false, false]);
        assert!(tones()[3][128] > 160 && tones()[0][128] == 128 && tone(INK) == 3 && tone(Rgba(255, 255, 255, 255)) == 0);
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
