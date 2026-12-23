// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Yerleşim: stil ağacından kutu ağacı kurar, her kutunun yerini ve boyunu hesaplar.
use crate::{
    css::{Env, Len, Rgba},
    dom::{Data, Dom, Id},
    style::*,
    text::Shaper,
};
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Clone, PartialEq)]
pub enum Kind {
    Block,
    Flex,
    Grid,
    Table,
    Row,
    Cell,
    /// Resim: anahtar
    Image(Arc<str>),
    /// Form öğesi ya da içeriği olmayan gömülü öğe
    Control,
}

#[derive(Debug, Clone)]
pub enum Inl {
    Text(String, Arc<Style>, Id),
    Br(Arc<Style>),
    Atom(usize),
    Open(Arc<Style>, Id),
    Close,
}

#[derive(Debug, Clone)]
pub enum Frag {
    /// (x, taban çizgisi, genişlik)
    Text { x: f32, base: f32, w: f32, text: String, s: Arc<Style>, node: Id },
    Box { x: f32, y: f32, w: f32, h: f32, s: Arc<Style>, node: Id, first: bool, last: bool },
}

#[derive(Debug, Clone)]
pub struct Bx {
    pub node: Option<Id>,
    pub s: Arc<Style>,
    pub k: Kind,
    pub kids: Vec<Bx>,
    pub inl: Vec<Inl>,
    pub frags: Vec<Frag>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// ilk ve son satırın taban çizgisi (kutunun üstünden)
    pub base: Option<(f32, f32)>,
    pub mark: Option<(Option<String>, Arc<str>)>,
    pub span: (usize, usize),
    pub label: Option<(String, bool)>,
    pub hint: Option<Rgba>,
    /// Flex/grid öğesi: içindeki boşluklar dışarı taşmaz
    fc: bool,
    size: Option<(f32, f32)>,
    seen: Option<[f32; 4]>,
}

impl Bx {
    fn new(node: Option<Id>, s: Arc<Style>, k: Kind) -> Self {
        Bx { node, s, k, kids: vec![], inl: vec![], frags: vec![], x: 0.0, y: 0.0, w: 0.0, h: 0.0, base: None, mark: None, span: (1, 1), label: None, hint: None, fc: false, size: None, seen: None }
    }
    /// İçeriği aşağı kaydırır
    fn sink(&mut self, d: f32) {
        self.kids.iter_mut().for_each(|c| c.y += d);
        for f in &mut self.frags {
            match f { Frag::Text { base, .. } => *base += d, Frag::Box { y, .. } => *y += d }
        }
    }
    /// İçinde kaydırılabilen kutu
    pub fn rolls(&self) -> bool {
        self.s.roll.0 || self.s.roll.1
    }
    pub fn out(&self) -> bool {
        matches!(self.s.pos, Pos::Absolute | Pos::Fixed)
    }
    fn flow(&self) -> bool {
        !self.out() && self.s.float == 0
    }
    /// Kendi float alanını kuran kutu
    fn root(&self) -> bool {
        !matches!(self.k, Kind::Block) || self.fc || self.s.clip || self.rolls() || self.s.float != 0 || self.out() || matches!(self.s.display, Display::FlowRoot | Display::InlineBlock | Display::Cell | Display::Caption)
    }
}

pub struct Natural {
    pub w: f32,
    pub h: f32,
}

/// Simge dosyası anahtarlarının öneki
pub const SPRITE: &str = "simge:";

pub struct Layouter<'a> {
    pub dom: &'a Dom,
    pub css: &'a Cascade,
    pub sh: &'a mut Shaper,
    pub env: Env,
    /// Yüklenmiş resimlerin gerçek boyutu
    pub images: &'a HashMap<Arc<str>, Natural>,
    /// `<img src>` → tam adres anahtarı
    pub key: &'a dyn Fn(&str) -> Arc<str>,
    /// Düzenlenen form değerleri
    pub values: &'a HashMap<Id, String>,
    pub dark: bool,
    pub dark_page: bool,
    pub budget: u32,
    /// Kötü niyetli iç içe yapıların işlemciyi kilitlemesini önleyen iş sınırı
    pub work: u32,
    pub tr: bool,
    pub wanted: Vec<Arc<str>>,
    /// Reklam engelleyici açıksa
    pub ads: Option<crate::ads::Ads<'a>>,
    /// İnmiş simge dosyaları
    pub sprites: &'a HashMap<Arc<str>, Arc<Dom>>,
    /// CSS sayaçları ve kapsam bitince dönecek eski değerleri
    pub counts: HashMap<String, i32>,
    pub held: Vec<(String, Option<i32>)>,
}

#[derive(Default)]
struct Floats(Vec<(i8, f32, f32, f32, f32)>);
impl Floats {
    /// y..y+h aralığında kullanılabilir [sol, sağ]
    fn band(&self, y: f32, h: f32, mut l: f32, mut r: f32) -> (f32, f32) {
        for (s, x0, y0, x1, y1) in &self.0 {
            if *y0 < y + h.max(1.0) && *y1 > y {
                if *s < 0 { l = l.max(*x1) } else { r = r.min(*x0) }
            }
        }
        (l, r)
    }
    fn clear(&self, y: f32, which: u8) -> f32 {
        self.0.iter().filter(|f| which & if f.0 < 0 { 1 } else { 2 } != 0).fold(y, |a, f| a.max(f.4))
    }
    /// En yakın alt sınır; satır sığmadığında oradan devam edilir
    fn next(&self, y: f32) -> Option<f32> {
        self.0.iter().map(|f| f.4).filter(|b| *b > y + 0.01).min_by(f32::total_cmp)
    }
}

/// Resmin yükleneceği adres
fn img_src(d: &Dom, n: Id) -> Option<String> {
    // Tembel yüklenen resimler gerçek adresi başka öznitelikte taşır
    d.attr(n, "src").filter(|s| !s.trim().is_empty() && !(s.starts_with("data:") && s.len() < 200)).or_else(|| ["data-src", "data-original", "data-lazy-src"].iter().find_map(|a| d.attr(n, a))).map(String::from).or_else(|| {
        let set = d.attr(n, "srcset").or_else(|| d.attr(n, "data-srcset")).map(String::from).or_else(|| d.elem_kids(d.nodes[n].parent?).filter(|k| d.tag(*k) == "source").find_map(|k| d.attr(k, "srcset").map(String::from)))?;
        crate::css::commas(&set).first().and_then(|x| x.split_whitespace().next()).map(String::from)
    }).or_else(|| d.attr(n, "src").map(String::from))
}

fn join(a: f32, b: f32) -> f32 {
    if a >= 0.0 && b >= 0.0 { a.max(b) } else if a < 0.0 && b < 0.0 { a.min(b) } else { a + b }
}

struct Piece {
    k: P,
    x: f32,
    w: f32,
    /// taban çizgisinin üstü ve altı
    a: f32,
    d: f32,
    shift: f32,
}
enum P {
    Word(String, Arc<Style>, Id),
    Space(Arc<Style>, Id),
    Atom(usize),
    Open(Arc<Style>, Id),
    Close,
}

impl Layouter<'_> {
    fn px(&self, s: &Style, l: &Len, base: Option<f32>) -> Option<f32> {
        l.px(s.size, base, self.env).filter(|v| v.is_finite()).map(|v| v.clamp(-1e6, 1e6))
    }
    fn or0(&self, s: &Style, l: &Len, base: f32) -> f32 {
        self.px(s, l, Some(base)).unwrap_or(0.0)
    }
    /// [üst, sağ, alt, sol] dolgu + kenarlık
    fn edges(&self, s: &Style, cw: f32) -> [f32; 4] {
        std::array::from_fn(|i| self.or0(s, &s.p[i], cw).max(0.0) + s.border(i))
    }

    // ---- kutu ağacı ----

    pub fn tree(&mut self) -> Bx {
        // Kutu ağacı kurulurken belge değişmez
        let _steady = crate::css::Steady::new();
        let html = self.dom.nodes[0].kids.iter().copied().find(|k| self.dom.is_elem(*k)).unwrap_or(0);
        let mut base = Style::root();
        let (mut s, ..) = self.css.style(self.dom, html, &base);
        // Sayfa koyu görünümü desteklediğini söylüyorsa varsayılan renkler de koyu olur
        let meta = self.dom.elem_kids(html).flat_map(|h| self.dom.elem_kids(h)).filter(|k| self.dom.tag(*k) == "meta" && self.dom.attr(*k, "name") == Some("color-scheme")).find_map(|k| self.dom.attr(k, "content").map(|c| c.contains("light") as u8 | (c.contains("dark") as u8) << 1)).unwrap_or(0);
        let sc = if s.scheme > 0 { s.scheme } else { meta };
        if sc == 2 || sc == 3 && self.dark {
            self.dark_page = true;
            base.color = Rgba(232, 232, 236, 255);
            s = self.css.style(self.dom, html, &base).0;
        }
        self.env.rem = s.size;
        let mut s = s;
        if s.display == Display::Inline || s.display == Display::None {
            s.display = Display::Block;
        }
        let s = Arc::new(s);
        let kind = if s.display == Display::Flex { Kind::Flex } else if s.display == Display::Grid { Kind::Grid } else { Kind::Block };
        let mut b = Bx::new(Some(html), s.clone(), kind);
        let kids = self.children(html, &s, None, None, 0);
        self.fill(&mut b, kids);
        b
    }

    fn count(&mut self, s: &Style) {
        for (n, v, reset) in s.counts.iter().flat_map(|c| c.iter()) {
            if *reset { let old = self.counts.insert(n.clone(), *v); self.held.push((n.clone(), old)) } else { let c = self.counts.entry(n.clone()).or_insert(0); *c = c.saturating_add(*v) }
        }
    }
    fn children(&mut self, n: Id, s: &Arc<Style>, before: Option<Style>, after: Option<Style>, depth: u32) -> Vec<Node> {
        let mut out = vec![];
        if depth > 230 {
            return out;
        }
        let pseudo = |me: &mut Self, p: Style, out: &mut Vec<Node>| {
            me.count(&p);
            let t = p.content_str.clone().unwrap_or_default().to_string();
            let t = if t.contains('\u{1}') { t.split('\u{1}').enumerate().map(|(i, x)| if i % 2 == 0 { x.to_string() } else { 
                let mut p = x.split('\u{2}');
                let (n, k, sep) = (p.next().unwrap_or(""), p.next().unwrap_or("decimal"), p.next().unwrap_or(""));
                // counters(): dıştaki listelerin sayıları da yazılır
                let mut v: Vec<i32> = if sep.is_empty() { vec![] } else { me.held.iter().filter(|h| h.0 == n).filter_map(|h| h.1).collect() };
                v.push(me.counts.get(n).copied().unwrap_or(0));
                v.into_iter().map(|v| crate::style::counter(k, v)).collect::<Vec<_>>().join(sep)
            }).collect() } else { t };
            let p = Arc::new(p);
            let inner = if t.is_empty() { vec![] } else { vec![Node::Text(t, p.clone(), n)] };
            me.wrap(n, p, inner, out);
        };
        // Bu öğenin içinde sıfırlanan sayaçlar çıkışta eski değerine döner
        let held = self.held.len();
        if let Some(b) = before {
            pseudo(self, b, &mut out);
        }
        let (mut count, step) = numbering(self.dom, n);
        for k in self.dom.flat(n) {
            if self.budget == 0 {
                break;
            }
            self.budget -= 1;
            match &self.dom.nodes[k].data {
                Data::Text(t) => out.push(Node::Text(t.clone(), s.clone(), n)),
                Data::Elem { tag, .. } => {
                    let tag = tag.clone();
                    if tag == "br" {
                        out.push(Node::Br(s.clone()));
                        continue;
                    }
                    if tag == "wbr" {
                        out.push(Node::Text("\u{200b}".into(), s.clone(), n));
                        continue;
                    }
                    let (mut st, b, a) = self.css.style(self.dom, k, s);
                    if st.display == Display::None {
                        continue;
                    }
                    if self.ads.as_ref().is_some_and(|a| a.gone(self.dom, k, &|i| img_src(self.dom, i).map(|s| (self.key)(&s)))) {
                        continue;
                    }
                    self.count(&st);
                    // Alt çizgi satır içi torunlara da çizilir
                    if s.deco != 0 && st.float == 0 && !matches!(st.pos, Pos::Absolute | Pos::Fixed) && !matches!(st.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid) {
                        st.deco |= s.deco;
                        st.deco_color = st.deco_color.or(s.deco_color).or(Some(s.color));
                    }
                    if s.opacity < 1.0 {
                        st.opacity *= s.opacity;
                    }
                    let st = Arc::new(st);
                    if let Some(mut b) = self.special(k, &tag, &st) {
                        if b.k == Kind::Control && b.label.as_ref().is_some_and(|l| l.1) {
                            b.hint = self.css.hint(self.dom, k, &st);
                        }
                        // Yüklenemeyen resmin yerine açıklaması yazılır
                        if let (Kind::Image(i), Some((t, _)), Len::Auto) = (&b.k, &b.label, &st.w) {
                            if self.images.get(i).is_some_and(|n| n.w <= 0.0) {
                                if !t.is_empty() {
                                    out.push(Node::Text(t.clone(), st.clone(), k));
                                }
                                continue;
                            }
                        }
                        out.push(Node::Box(b));
                        continue;
                    }
                    let mut kids = self.children(k, &st, b, a, depth + 1);
                    if st.display == Display::Contents {
                        out.append(&mut kids);
                        continue;
                    }
                    let at = out.len();
                    self.wrap(k, st.clone(), kids, &mut out);
                    if st.display == Display::ListItem {
                        if let Some(v) = self.dom.attr(k, "value").and_then(|v| v.parse().ok()) {
                            count = v;
                        }
                        if &*st.list != "none" {
                            if let Some(Node::Box(b)) = out.get_mut(at) {
                                let m = marker(&st.list, count);
                                if st.list_inside {
                                    b.inl.insert(0, Inl::Text(m.unwrap_or("•".into()) + "\u{a0}", st.clone(), k));
                                } else {
                                    b.mark = Some((m, st.list.clone()));
                                }
                            }
                        }
                        count = count.saturating_add(step);
                    }
                }
                Data::Doc | Data::Comment(_) => {}
            }
        }
        if let Some(a) = after {
            pseudo(self, a, &mut out);
        }
        for (n, v) in self.held.split_off(held).into_iter().rev() {
            match v { Some(v) => self.counts.insert(n, v), None => self.counts.remove(&n) };
        }
        out
    }

    fn wrap(&mut self, n: Id, s: Arc<Style>, kids: Vec<Node>, out: &mut Vec<Node>) {
        let k = match s.display {
            Display::Inline => {
                // Satır içi öğe blok içeriyorsa blok gibi davranır (<a><div>…)
                if !kids.iter().any(|k| matches!(k, Node::Box(b) if b.flow() && blockish(&b.s))) {
                    out.push(Node::Inline(s, n, kids));
                    return;
                }
                Kind::Block
            }
            Display::Flex | Display::InlineFlex => Kind::Flex,
            Display::Grid | Display::InlineGrid => Kind::Grid,
            Display::Table => Kind::Table,
            Display::RowGroup => {
                // Satır grubu saydamdır; satırlar doğrudan tabloya girer
                out.extend(kids.into_iter().filter(|k| !matches!(k, Node::Text(t, ..) if t.trim().is_empty())));
                return;
            }
            Display::Row => Kind::Row,
            Display::Cell => Kind::Cell,
            _ => Kind::Block,
        };
        let mut b = Bx::new(Some(n), if s.display == Display::Inline { let mut t = (*s).clone(); t.display = Display::Block; Arc::new(t) } else { s }, k);
        if b.k == Kind::Cell {
            let g = |a: &str| self.dom.attr(n, a).and_then(|v| v.parse::<usize>().ok()).unwrap_or(1).clamp(1, 200);
            b.span = (g("colspan"), g("rowspan"));
        }
        self.fill(&mut b, kids);
        out.push(Node::Box(b));
    }

    /// İçeriği kutuya yerleştirir; satır içi ve blok karışıksa adsız bloklar açar.
    fn fill(&mut self, b: &mut Bx, kids: Vec<Node>) {
        let anon = |s: &Arc<Style>, d: Display| {
            let mut t = s.child();
            t.display = d;
            t.opacity = s.opacity;
            Arc::new(t)
        };
        let blank = |k: &Node| matches!(k, Node::Text(t, s, _) if t.trim_matches([' ', '\n', '\t', '\r', '\u{c}']).is_empty() && !matches!(s.white, White::Pre | White::PreWrap));
        // Tablosuz satır ve hücreler adsız bir tablonun içine girer
        let part = |k: &Node| matches!(k, Node::Box(x) if matches!(x.k, Kind::Row | Kind::Cell) && !x.out());
        let kids = if !matches!(b.k, Kind::Table | Kind::Row) && kids.iter().any(part) {
            let (mut l, mut run): (Vec<Node>, Vec<Node>) = (vec![], vec![]);
            // Yazının arasındaki hücre satırda kalır
            let inline = kids.iter().any(|k| !part(k) && !blank(k) && !matches!(k, Node::Box(x) if x.out() || blockish(&x.s)));
            for k in kids.into_iter().map(Some).chain([None]) {
                if k.as_ref().is_some_and(|k| part(k) || !run.is_empty() && blank(k)) { run.extend(k); continue }
                if !run.is_empty() {
                    let mut a = Bx::new(None, anon(&b.s, if inline { Display::InlineBlock } else { Display::Table }), Kind::Table);
                    self.fill(&mut a, std::mem::take(&mut run));
                    l.push(Node::Box(a));
                }
                l.extend(k);
            }
            l
        } else { kids };
        match b.k {
            Kind::Flex | Kind::Grid => {
                // Esnek kutuda yalnızca boşluktan oluşan yazı `pre` olsa da kutu açmaz
                let blank = |k: &Node| matches!(k, Node::Text(t, ..) if t.trim_matches([' ', '\n', '\t', '\r', '\u{c}']).is_empty());
                let mut run = vec![];
                let flush = |me: &mut Self, run: &mut Vec<Node>, b: &mut Bx| {
                    if run.iter().any(|k| !blank(k)) {
                        let mut a = Bx::new(None, anon(&b.s, Display::Block), Kind::Block);
                        me.fill(&mut a, std::mem::take(run));
                        b.kids.push(a);
                    }
                    run.clear();
                };
                for k in kids {
                    match k {
                        Node::Box(mut x) => {
                            flush(self, &mut run, b);
                            blockify(&mut x);
                            b.kids.push(x);
                        }
                        Node::Inline(s, n, kk) => {
                            flush(self, &mut run, b);
                            let mut t = (*s).clone();
                            t.display = Display::Block;
                            let mut a = Bx::new(Some(n), Arc::new(t), Kind::Block);
                            self.fill(&mut a, kk);
                            b.kids.push(a);
                        }
                        k => run.push(k),
                    }
                }
                flush(self, &mut run, b);
                b.kids.iter_mut().for_each(|k| k.fc = true);
            }
            Kind::Table | Kind::Row => {
                let want = if b.k == Kind::Table { Kind::Row } else { Kind::Cell };
                let disp = if b.k == Kind::Table { Display::Row } else { Display::Cell };
                let mut run: Vec<Node> = vec![];
                for k in kids {
                    match k {
                        Node::Box(x) if x.k == want || (want == Kind::Row && x.s.display == Display::Caption) || x.out() => {
                            if run.iter().any(|k| !blank(k)) {
                                let mut a = Bx::new(None, anon(&b.s, disp), want.clone());
                                self.fill(&mut a, std::mem::take(&mut run));
                                b.kids.push(a);
                            }
                            run.clear();
                            b.kids.push(x);
                        }
                        k => run.push(k),
                    }
                }
                if run.iter().any(|k| !blank(k)) {
                    let mut a = Bx::new(None, anon(&b.s, disp), want);
                    self.fill(&mut a, run);
                    b.kids.push(a);
                }
            }
            _ => {
                let has = |k: &Node| matches!(k, Node::Box(x) if x.flow() && blockish(&x.s));
                if !kids.iter().any(has) {
                    for k in kids {
                        flat(k, b);
                    }
                    return;
                }
                let mut run: Vec<Node> = vec![];
                let flush = |run: &mut Vec<Node>, b: &mut Bx| {
                    if run.iter().any(|k| !blank(k)) {
                        let mut a = Bx::new(None, anon(&b.s, Display::Block), Kind::Block);
                        run.drain(..).for_each(|k| flat(k, &mut a));
                        b.kids.push(a);
                    }
                    run.clear();
                };
                for k in kids {
                    match k {
                        // Float ve konumlanmış kutular bloklar arasında kendi başına durur
                        Node::Box(x) if blockish(&x.s) && (x.flow() || run.iter().all(blank)) => {
                            flush(&mut run, b);
                            b.kids.push(x);
                        }
                        k => run.push(k),
                    }
                }
                flush(&mut run, b);
            }
        }
    }

    /// Resim, form öğesi gibi kendi içeriğini kendisi çizen öğeler
    fn special(&mut self, n: Id, tag: &str, s: &Arc<Style>) -> Option<Bx> {
        let d = self.dom;
        let image = |me: &mut Self, src: &str| {
            let k = (me.key)(src);
            if !me.images.contains_key(&k) {
                me.wanted.push(k.clone());
            }
            Bx::new(Some(n), s.clone(), Kind::Image(k))
        };
        let control = |t: String, hint: bool| {
            let mut b = Bx::new(Some(n), s.clone(), Kind::Control);
            b.label = Some((t, hint));
            b
        };
        Some(match tag {
            "img" => {
                let src = img_src(d, n)?;
                let mut b = image(self, &src);
                b.label = d.attr(n, "alt").map(|a| (a.to_string(), true));
                b
            }
            "svg" => {
                let mut x = String::new();
                // Sayfanın CSS'i satır içi SVG'nin parçalarını da boyar
                let mut n_left = 400;
                self.svg_paint(n, s, &mut x, &mut n_left, 0);
                let mut defs = String::new();
                d.walk(n, &mut |d, u| {
                    if d.tag(u) == "use" {
                        let h = d.attr(u, "href").or_else(|| d.attr(u, "xlink:href")).unwrap_or("");
                        // Başka dosyadaki simge: <use href="/simgeler.svg#ara">
                        if let Some((file, id)) = h.split_once('#').filter(|f| !f.0.is_empty()) {
                            let k: Arc<str> = format!("{SPRITE}{}", (self.key)(file)).into();
                            match self.sprites.get(&k) {
                                Some(f) => {
                                    if let Some(t) = f.by_id(id).filter(|_| defs.len() < 200_000) { f.xml(t, &mut defs, 0) }
                                    x = x.replace(&format!("\"{}#", crate::page::html_escape(file)), "\"#");
                                }
                                None => self.wanted.push(k),
                            }
                        } else if let Some(id) = h.strip_prefix('#') {
                            if let Some(t) = d.by_id(id).filter(|_| defs.len() < 200_000) {
                                d.xml(t, &mut defs, 0);
                            }
                        }
                    }
                    true
                });
                if let (false, Some(i)) = (defs.is_empty(), x.find('>')) {
                    x.insert_str(i + 1, &format!("<defs>{defs}</defs>"));
                }
                let c = s.color;
                for w in ["currentColor", "currentcolor"] {
                    if x.contains(w) {
                        x = x.replace(w, &format!("#{:02x}{:02x}{:02x}", c.0, c.1, c.2));
                    }
                }
                image(self, &format!("svg:{x}"))
            }
            "video" => match [format!("film:{n}"), format!("durdu:{n}")].into_iter().find(|k| self.images.contains_key(k.as_str())).or_else(|| d.attr(n, "poster").map(String::from)) {
                Some(p) => image(self, &p),
                None => control("▶ Videoyu oynat".into(), true),
            },
            "canvas" => image(self, &format!("tuval:{n}")),
            "iframe" | "embed" | "object" => control(d.attr(n, "src").filter(|_| tag == "iframe").and_then(|u| u.split("//").nth(1)).and_then(|u| u.split('/').next()).map_or(String::new(), |h| format!("↗ {h} içeriğini aç")), true),
            "input" => {
                let ty = d.attr(n, "type").unwrap_or("text").to_ascii_lowercase();
                let v = self.values.get(&n).cloned().or_else(|| d.attr(n, "value").map(String::from));
                match ty.as_str() {
                    "submit" => control(v.unwrap_or("Gönder".into()), false),
                    "reset" => control(v.unwrap_or("Sıfırla".into()), false),
                    "button" => control(v.unwrap_or_default(), false),
                    "file" => control("Dosya seçilemez".into(), false),
                    "checkbox" | "radio" | "range" | "color" => control(String::new(), false),
                    "image" => image(self, &d.attr(n, "src").unwrap_or("").to_string()),
                    "password" if v.as_ref().is_some_and(|v| !v.is_empty()) => control("•".repeat(v.unwrap_or_default().chars().count()), false),
                    _ => match v.filter(|v| !v.is_empty()) {
                        Some(v) => control(v, false),
                        None => control(d.attr(n, "placeholder").unwrap_or("").into(), true),
                    },
                }
            }
            "textarea" => {
                let v = self.values.get(&n).cloned().unwrap_or_else(|| d.text(n));
                if v.is_empty() { control(d.attr(n, "placeholder").unwrap_or("").into(), true) } else { control(v, false) }
            }
            "select" => {
                let mut opts = vec![];
                d.walk(n, &mut |d, x| {
                    if d.tag(x) == "option" {
                        opts.push(x);
                    }
                    true
                });
                let sel = self.values.get(&n).cloned();
                let t = opts.iter().find(|o| match &sel { Some(v) => option_value(d, **o) == *v, None => d.attr(**o, "selected").is_some() }).or(opts.first()).map(|o| d.text(*o).split_whitespace().collect::<Vec<_>>().join(" ")).unwrap_or_default();
                control(t, false)
            }
            "progress" | "meter" => control(String::new(), false),
            _ => return None,
        })
    }

    fn svg_paint(&mut self, n: Id, s: &Style, out: &mut String, left: &mut u32, depth: usize) {
        let d = self.dom;
        let Data::Elem { tag, attrs } = &d.nodes[n].data else {
            return d.xml(n, out, depth);
        };
        if *left == 0 || depth > 40 || matches!(tag.as_str(), "style" | "script" | "foreignobject" | "foreignObject") {
            return;
        }
        *left -= 1;
        *out += &format!("<{tag}");
        if depth == 0 {
            if !attrs.iter().any(|a| a.0 == "xmlns") {
                *out += " xmlns=\"http://www.w3.org/2000/svg\"";
            }
            if attrs.iter().any(|a| a.1.contains("xlink")) || !attrs.iter().any(|a| a.0 == "xmlns:xlink") {
                *out += " xmlns:xlink=\"http://www.w3.org/1999/xlink\"";
            }
            *out += &format!(" font-family=\"{}\" font-size=\"{}\"", crate::page::html_escape(&s.family), s.size);
        }
        let css: Vec<(&str, &Arc<str>)> = ["fill", "stroke", "text-anchor"].into_iter().zip(&s.svg).filter_map(|(k, v)| Some((k, v.as_ref()?))).collect();
        for (k, v) in attrs {
            // Çizim alanı belirtilmemişse boyu sayfadaki yeri belirler
            let free = depth == 0 && matches!(k.as_str(), "width" | "height") && !attrs.iter().any(|a| a.0.eq_ignore_ascii_case("viewbox"));
            let skip = free || k.starts_with("on") || k == "xmlns:xlink" || k == "class" || depth == 0 && matches!(k.as_str(), "font-family" | "font-size") || css.iter().any(|c| c.0 == k);
            if !skip && k.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b':' | b'_')) {
                *out += &format!(" {k}=\"{}\"", crate::page::html_escape(v));
            }
        }
        for (k, v) in css {
            *out += &format!(" {k}=\"{}\"", crate::page::html_escape(v));
        }
        out.push('>');
        for k in &d.nodes[n].kids {
            match &d.nodes[*k].data {
                Data::Elem { .. } => {
                    let mut c = self.css.style(d, *k, s).0;
                    // Yalnızca bu öğeye yazılmış kurallar; üstten gelen zaten SVG içinde miras kalır
                    for i in 0..3 {
                        if c.svg[i] == s.svg[i] {
                            c.svg[i] = None;
                        }
                    }
                    self.svg_paint(*k, &c, out, left, depth + 1);
                }
                _ => d.xml(*k, out, depth + 1),
            }
        }
        *out += &format!("</{tag}>");
    }

    // ---- iç genişlikler ----

    /// (en dar, en geniş) kenar kutusu genişliği, kenar boşlukları dahil
    fn intrinsic(&mut self, b: &mut Bx) -> (f32, f32) {
        if let Some(s) = b.size {
            return s;
        }
        let s = b.s.clone();
        let e = self.edges(&s, 0.0);
        let pad = e[1] + e[3];
        let m = self.or0(&s, &s.m[1], 0.0) + self.or0(&s, &s.m[3], 0.0);
        let fixed = |me: &Self, l: &Len| me.px(&s, l, None).map(|v| if s.border_box { v.max(pad) } else { v + pad });
        let r = if let Some(w) = fixed(self, &s.w) {
            (w, w)
        } else {
            let (mut lo, mut hi) = self.content(b);
            lo += pad;
            hi += pad;
            if matches!(s.w, Len::Pct(_) | Len::Sum(_)) && matches!(b.k, Kind::Image(_) | Kind::Control) {
                lo = pad;
            }
            (lo, hi)
        };
        let lo = fixed(self, &s.minw).unwrap_or(0.0);
        let hi = fixed(self, &s.maxw).unwrap_or(f32::INFINITY);
        let r = (r.0.min(hi).max(lo) + m, r.1.min(hi).max(lo) + m);
        b.size = Some(r);
        r
    }

    fn content(&mut self, b: &mut Bx) -> (f32, f32) {
        match &b.k {
            Kind::Image(_) | Kind::Control => {
                let (w, _) = self.natural(b, None);
                return (w, w);
            }
            Kind::Flex if !b.s.column => {
                let gap = self.or0(&b.s, &b.s.gap.1, 0.0);
                let (mut lo, mut hi, mut n) = (0f32, 0f32, 0);
                for k in b.kids.iter_mut().filter(|k| !k.out()) {
                    let (mut a, mut c) = self.intrinsic(k);
                    if let Some(f) = k.s.basis.px(k.s.size, None, self.env).filter(|f| *f > 0.0) {
                        (a, c) = (a.min(f), c.max(f));
                    }
                    lo = if b.s.wrap { lo.max(a) } else { lo + a };
                    hi += c;
                    n += 1;
                }
                let g = gap * (n as f32 - 1.0).max(0.0);
                return (lo + if b.s.wrap { 0.0 } else { g }, hi + g);
            }
            Kind::Grid => {
                let n = b.s.cols.list.len().max(1);
                let gap = self.or0(&b.s, &b.s.gap.1, 0.0) * (n as f32 - 1.0);
                let fixed: f32 = b.s.cols.list.iter().filter_map(|t| match t { Track::Len(l) | Track::MinMax(l, _) => self.px(&b.s, l, None) }).sum();
                let (mut lo, mut hi) = (0f32, 0f32);
                for k in b.kids.iter_mut().filter(|k| !k.out()) {
                    let (a, c) = self.intrinsic(k);
                    if !k.s.scroll { lo = lo.max(a) }
                    hi = hi.max(c);
                }
                return ((lo + gap).max(fixed + gap), (hi * n as f32 + gap).max(fixed + gap));
            }
            Kind::Table => {
                let sp = if b.s.collapse { 0.0 } else { b.s.bspace };
                let (mut c, want) = self.columns(b);
                let n = c.len() as f32 + 1.0;
                // Yüzdeli sütun, içeriği o orana sığacak kadar geniş bir tablo ister
                let (mut full, mut part, mut rest) = (0f32, 0f32, 0f32);
                for (x, w) in c.iter().zip(&want) {
                    if let Some(Len::Pct(p)) = w { full = full.max(x.1 * 100.0 / p.max(0.5)); part += p } else { rest += x.1 }
                }
                if part > 0.0 {
                    if rest > 0.0 { full = full.max(rest * 100.0 / (100.0 - part).max(0.5)) }
                    let more = full.min(20_000.0) - c.iter().map(|x| x.1).sum::<f32>();
                    if let Some(x) = c.last_mut() { x.1 += more.max(0.0) }
                }
                return (c.iter().map(|x| x.0).sum::<f32>() + sp * n, c.iter().map(|x| x.1).sum::<f32>() + sp * n);
            }
            _ => {}
        }
        let (mut lo, mut hi) = (0f32, 0f32);
        if !b.inl.is_empty() {
            let (mut line, mut word) = (0f32, 0f32);
            let inl = std::mem::take(&mut b.inl);
            let mut sp = 0f32;
            for i in &inl {
                match i {
                    Inl::Text(t, s, _) => {
                        let f = self.sh.pick(&s.family, s.weight, s.italic);
                        let keep = matches!(s.white, White::Pre | White::PreWrap);
                        let brk = !matches!(s.white, White::Nowrap | White::Pre);
                        let mut cur = String::new();
                        let t = case(self.sh.sign(f, t).as_deref().unwrap_or(t), s.upper, self.tr);
                        for c in t.chars().chain(['\u{0}']) {
                            if c == '\n' && keep || c == '\n' && s.white == White::PreLine || matches!(c, ' ' | '\n' | '\t' | '\r' | '\0' | '\u{200b}') {
                                if !cur.is_empty() {
                                    let w = self.sh.width(f, s.size, s.spacing, &cur);
                                    line += sp + w;
                                    word += w + if brk { 0.0 } else { sp };
                                    sp = 0.0;
                                    cur.clear();
                                }
                                if c == '\0' {
                                    break;
                                }
                                if c == '\n' && (keep || s.white == White::PreLine) {
                                    hi = hi.max(line);
                                    lo = lo.max(word);
                                    (line, word, sp) = (0.0, 0.0, 0.0);
                                    continue;
                                }
                                if brk {
                                    lo = lo.max(word);
                                    word = 0.0;
                                }
                                if c != '\u{200b}' {
                                    let w = self.sh.glyph(f, ' ').adv * s.size + s.spacing;
                                    sp = if keep { sp + w } else if line > 0.0 { w } else { 0.0 };
                                }
                            } else {
                                cur.push(c);
                            }
                        }
                    }
                    Inl::Br(_) => {
                        hi = hi.max(line);
                        lo = lo.max(word);
                        (line, word, sp) = (0.0, 0.0, 0.0);
                    }
                    Inl::Atom(k) => {
                        let out = b.kids[*k].out();
                        let (a, c) = if out { (0.0, 0.0) } else { self.intrinsic(&mut b.kids[*k]) };
                        line += sp + c;
                        sp = 0.0;
                        lo = lo.max(word).max(a);
                        word = 0.0;
                    }
                    Inl::Open(s, _) => {
                        let e = self.edges(s, 0.0)[3] + self.or0(s, &s.m[3], 0.0);
                        line += e;
                        word += e;
                    }
                    Inl::Close => {}
                }
            }
            hi = hi.max(line);
            lo = lo.max(word);
            b.inl = inl;
        } else {
            let mut fl = 0f32;
            for k in b.kids.iter_mut().filter(|k| !k.out()) {
                let (a, c) = self.intrinsic(k);
                lo = lo.max(a);
                if k.s.float != 0 {
                    fl += c;
                    hi = hi.max(fl);
                } else {
                    hi = hi.max(c);
                }
            }
        }
        (lo.ceil(), hi.max(lo).ceil())
    }

    /// Resim ve form öğelerinin kendi içerik boyutu
    fn natural(&mut self, b: &Bx, cw: Option<f32>) -> (f32, f32) {
        let s = b.s.clone();
        let e = self.edges(&s, cw.unwrap_or(0.0));
        let (px, py) = (e[1] + e[3], e[0] + e[2]);
        let fix = |v: f32, p: f32| (if s.border_box { v - p } else { v }).max(0.0);
        let mut w = self.px(&s, &s.w, cw).map(|v| fix(v, px));
        let mut h = self.px(&s, &s.h, None).map(|v| fix(v, py));
        let (nw, nh) = match &b.k {
            Kind::Image(k) => match self.images.get(k) {
                Some(n) => (n.w, n.h),
                None => {
                    // Henüz gelmemiş resim: öznitelikteki oran korunur, sayfa sonradan zıplamaz
                    let g = |a: &str| b.node.and_then(|n| self.dom.attr(n, a)).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok());
                    match (g("width"), g("height")) {
                        (Some(a), Some(c)) => (a, c),
                        _ => match &b.label {
                            Some((t, _)) if !t.is_empty() => (self.width(&s, t).min(300.0), s.line_height()),
                            _ => (0.0, 0.0),
                        },
                    }
                }
            },
            _ => {
                let t = b.label.as_ref().map(|l| l.0.clone()).unwrap_or_default();
                let n = b.node.unwrap_or(0);
                // Metin kutusunun boyu içindekine bağlı değildir
                let box_ = self.dom.tag(n) == "input" && !matches!(self.dom.attr(n, "type").unwrap_or(""), "submit" | "button" | "reset" | "file" | "checkbox" | "radio");
                (if box_ { s.size * 11.0 } else { self.width(&s, &t) }, s.line_height())
            }
        };
        let ratio = s.aspect.or((nw > 0.0 && nh > 0.0 && matches!(b.k, Kind::Image(_))).then(|| nw / nh));
        if let Some(r) = ratio {
            match (w, h) {
                (Some(x), None) => h = Some(x / r),
                (None, Some(y)) => w = Some(y * r),
                _ => {}
            }
        }
        let (mut w, mut h2) = (w.unwrap_or(nw), h.unwrap_or(nh));
        let lim = |me: &Self, l: &Len, base: Option<f32>, p: f32| me.px(&s, l, base).map(|v| fix(v, p));
        if let Some(m) = lim(self, &s.maxw, cw, px).filter(|m| w > *m) {
            w = m;
            if let (Some(r), true) = (ratio, h.is_none() || matches!(s.h, Len::Auto)) {
                h2 = w / r;
            }
        }
        if let Some(m) = lim(self, &s.maxh, None, py).filter(|m| h2 > *m) {
            h2 = m;
            if let (Some(r), true) = (ratio, matches!(s.w, Len::Auto)) {
                w = h2 * r;
            }
        }
        (w.max(lim(self, &s.minw, cw, px).unwrap_or(0.0)), h2.max(lim(self, &s.minh, None, py).unwrap_or(0.0)))
    }
    fn width(&mut self, s: &Style, t: &str) -> f32 {
        let f = self.sh.pick(&s.family, s.weight, s.italic);
        self.sh.width(f, s.size, s.spacing, t)
    }

    // ---- yerleştirme ----

    fn mtop(&self, b: &Bx, cw: f32) -> f32 {
        let m = self.or0(&b.s, &b.s.m[0], cw);
        if self.edges(&b.s, cw)[0] == 0.0 && !b.root() && b.inl.is_empty() {
            if let Some(k) = b.kids.iter().find(|k| k.flow()) {
                return join(m, self.mtop(k, cw));
            }
        }
        m
    }
    fn mbot(&self, b: &Bx, cw: f32) -> f32 {
        let m = self.or0(&b.s, &b.s.m[2], cw);
        if self.edges(&b.s, cw)[2] == 0.0 && !b.root() && b.inl.is_empty() && matches!(b.s.h, Len::Auto) && matches!(b.s.minh, Len::Auto) {
            if let Some(k) = b.kids.iter().rev().find(|k| k.flow()) {
                return join(m, self.mbot(k, cw));
            }
        }
        m
    }

    pub fn page(&mut self, b: &mut Bx) -> f32 {
        let (vw, vh) = (self.env.vw, self.env.vh);
        let mut f = Floats::default();
        self.block(b, vw, Some(vh), None, None, &mut f, 0.0, 0.0);
        b.y = self.mtop(b, vw).max(0.0);
        self.place(b, (0.0, 0.0, vw, vh));
        extent(b, 0.0).max(b.y + b.h)
    }

    /// Kutuyu `cw` genişliğindeki alana yerleştirir. `fw`/`fh`: kenar kutusu için dayatılan boyut.
    #[allow(clippy::too_many_arguments)]
    fn block(&mut self, b: &mut Bx, cw: f32, ch: Option<f32>, fw: Option<f32>, fh: Option<f32>, fl: &mut Floats, ox: f32, oy: f32) {
        if self.work == 0 {
            return;
        }
        self.work -= 1;
        let root = b.root();
        let key = [cw, ch.unwrap_or(-1.0), fw.unwrap_or(-1.0), fh.unwrap_or(-1.0)];
        if root && b.seen == Some(key) {
            return;
        }
        b.seen = Some(key);
        let s = b.s.clone();
        let e = self.edges(&s, cw);
        let (px, py) = (e[1] + e[3], e[0] + e[2]);
        let side = |v: f32, p: f32| if s.border_box { v.max(p) } else { v + p };
        let (ml, mr) = (self.or0(&s, &s.m[3], cw), self.or0(&s, &s.m[1], cw));
        if matches!(b.k, Kind::Image(_) | Kind::Control) {
            let (w, h) = self.natural(b, Some(cw));
            b.w = fw.unwrap_or(w + px);
            b.h = fh.or_else(|| self.px(&s, &s.h, ch).map(|v| side(v, py))).unwrap_or_else(|| {
                // Genişlik dayatıldıysa resmin oranı korunur
                match &b.k { Kind::Image(_) if w > 0.0 && fw.is_some() && matches!(s.h, Len::Auto) => (b.w - px) * h / w + py, _ => h + py }
            });
            return;
        }
        let minw = self.px(&s, &s.minw, Some(cw)).map_or(px, |v| side(v, px));
        let maxw = self.px(&s, &s.maxw, Some(cw)).map_or(f32::INFINITY, |v| side(v, px));
        let mut w = match (fw, self.px(&s, &s.w, Some(cw))) {
            (Some(w), _) => w,
            (_, Some(w)) => side(w, px),
            _ if b.k == Kind::Table || matches!(s.w, Len::Fit | Len::MaxC | Len::MinC) || matches!(s.display, Display::InlineBlock | Display::InlineFlex | Display::InlineGrid) || s.float != 0 || b.out() => {
                let (lo, hi) = self.intrinsic(b);
                let m = ml + mr;
                match s.w { Len::MinC => lo - m, Len::MaxC => hi - m, _ => (hi - m).min((cw - m).max(lo - m)) }
            }
            _ => cw - ml - mr,
        };
        if fw.is_none() {
            w = w.min(maxw).max(minw);
        }
        b.w = w;
        let iw = (w - px).max(0.0);
        let minh = self.px(&s, &s.minh, ch).map_or(py, |v| side(v, py));
        let maxh = self.px(&s, &s.maxh, ch).filter(|_| s.clip || matches!(b.k, Kind::Image(_))).map_or(f32::INFINITY, |v| side(v, py));
        let fixed = fh.or_else(|| self.px(&s, &s.h, ch).map(|v| side(v, py))).or_else(|| s.aspect.map(|a| if s.border_box { w / a } else { iw / a + py })).map(|h| if fh.is_some() { h } else { h.min(maxh).max(minh) });
        let ih = fixed.map(|h| (h - py).max(0.0));
        b.frags.clear();
        b.base = None;
        let inner = match b.k {
            Kind::Flex => self.flex(b, iw, ih, (minh - py).max(0.0), &e),
            Kind::Grid => self.grid(b, iw, ih, &e),
            Kind::Table => self.table(b, iw, &e),
            _ if root => {
                let mut f = Floats::default();
                let h = self.flow(b, iw, ih, &mut f, 0.0, 0.0, &e, cw);
                h.max(f.clear(0.0, 3))
            }
            _ => self.flow(b, iw, ih, fl, ox + e[3], oy + e[0], &e, cw),
        };
        // aspect-ratio içerik daha uzunsa büyür
        b.h = match fixed {
            Some(h) if fh.is_none() && s.aspect.is_some() && matches!(s.h, Len::Auto) => h.max(inner + py),
            Some(h) => h,
            None => (inner + py).min(maxh).max(minh),
        };
        // Düğmenin içeriği dikeyde ortalanır
        let d = (b.h - inner - py) / 2.0;
        if d > 0.0 && matches!(b.k, Kind::Block) && b.node.is_some_and(|n| self.dom.tag(n) == "button") {
            b.sink(d);
            b.base = b.base.map(|(x, y)| (x + d, y + d));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn flow(&mut self, b: &mut Bx, iw: f32, ih: Option<f32>, fl: &mut Floats, ox: f32, oy: f32, e: &[f32; 4], cw: f32) -> f32 {
        if !b.inl.is_empty() {
            return self.lines(b, iw, ih, fl, ox, oy, e);
        }
        // İlk/son çocuğun boşluğu dışarı taşıyorsa burada sayılmaz
        let (open_t, open_b) = (e[0] == 0.0 && !b.root(), e[2] == 0.0 && !b.root() && matches!(b.s.h, Len::Auto) && matches!(b.s.minh, Len::Auto));
        let _ = cw;
        let (mut y, mut pend, mut first) = (0f32, 0f32, true);
        let mut kids = std::mem::take(&mut b.kids);
        let last = kids.iter().rposition(|k| k.flow());
        for (i, c) in kids.iter_mut().enumerate() {
            let s = c.s.clone();
            if c.out() {
                (c.x, c.y) = (e[3], e[0] + y + pend.max(0.0));
                continue;
            }
            if s.float != 0 {
                self.float(c, iw, ih, fl, ox, oy + y + pend.max(0.0), e, oy);
                continue;
            }
            let mt = if first && open_t { 0.0 } else { self.mtop(c, iw) };
            let mb = if Some(i) == last && open_b { 0.0 } else { self.mbot(c, iw) };
            let mut top = y + join(pend, mt);
            if first {
                top = y + pend + mt;
            }
            if s.clear != 0 {
                top = top.max(fl.clear(oy + top, s.clear) - oy);
            }
            let (mut x, mut avail) = (0f32, iw);
            if c.root() && !fl.0.is_empty() {
                // Kendi alanını kuran kutu float'ın yanına sığar, sığmazsa altına iner
                let need = self.intrinsic(c).0.min(iw);
                loop {
                    let (l, r) = fl.band(oy + top, 1.0, ox, ox + iw);
                    if r - l >= need - 0.5 {
                        (x, avail) = (l - ox, r - l);
                        break;
                    }
                    match fl.next(oy + top) {
                        Some(n) => top = n - oy,
                        None => break,
                    }
                }
            }
            let ml = self.or0(&s, &s.m[3], iw);
            self.block(c, avail, ih, None, None, fl, ox + x + ml, oy + top);
            let (al, ar) = (matches!(s.m[3], Len::Auto), matches!(s.m[1], Len::Auto));
            let mr = self.or0(&s, &s.m[1], iw);
            let free = avail - c.w - ml - mr;
            c.x = e[3] + x + ml + if al && ar { (free / 2.0).max(0.0) } else if al { free.max(0.0) } else if b.s.align == Align::Center && c.k == Kind::Table && self.dom.tag(b.node.unwrap_or(0)) == "center" { (free / 2.0).max(0.0) } else { 0.0 };
            c.y = e[0] + top;
            if b.base.is_none() {
                b.base = c.base.map(|x| (x.0 + c.y, x.1 + c.y));
            } else if let (Some(a), Some(l)) = (b.base.as_mut(), c.base) {
                a.1 = l.1 + c.y;
            }
            if c.h == 0.0 && c.k != Kind::Table && c.kids.is_empty() && c.inl.is_empty() {
                pend = join(pend, join(mt, mb));
            } else {
                y = top + c.h;
                pend = mb;
                first = false;
            }
        }
        b.kids = kids;
        (y + if open_b { 0.0 } else { pend }).max(0.0)
    }

    #[allow(clippy::too_many_arguments)]
    fn float(&mut self, c: &mut Bx, iw: f32, ih: Option<f32>, fl: &mut Floats, ox: f32, y: f32, e: &[f32; 4], oy: f32) {
        let s = c.s.clone();
        let m: [f32; 4] = std::array::from_fn(|i| self.or0(&s, &s.m[i], iw));
        self.block(c, iw, ih, None, None, &mut Floats::default(), 0.0, 0.0);
        let (w, h) = (c.w + m[1] + m[3], c.h + m[0] + m[2]);
        // Sonraki float öncekinden yukarı çıkamaz
        let mut y = fl.0.last().map_or(y, |f| y.max(f.2));
        if s.clear != 0 {
            y = fl.clear(y, s.clear);
        }
        let (l, r) = loop {
            let (l, r) = fl.band(y, h, ox, ox + iw);
            if r - l >= w - 0.5 {
                break (l, r);
            }
            match fl.next(y) {
                Some(n) => y = n,
                None => break (l, r),
            }
        };
        let x = if s.float < 0 { l } else { (r - w).max(l) };
        fl.0.push((s.float, x, y, x + w, y + h));
        c.x = e[3] + x - ox + m[3];
        c.y = e[0] + y - oy + m[0];
    }

    /// Satır içi içerik: kelimeleri satırlara böler, taban çizgisine oturtur.
    #[allow(clippy::too_many_arguments)]
    fn lines(&mut self, b: &mut Bx, iw: f32, ih: Option<f32>, fl: &mut Floats, ox: f32, oy: f32, e: &[f32; 4]) -> f32 {
        let inl = std::mem::take(&mut b.inl);
        let bs = b.s.clone();
        let mut st = Lines { y: 0.0, cur: vec![], x: 0.0, brk: None, open: vec![], first: true, count: 0, keep: vec![], wait: vec![] };
        let mut space = false; // önceki karakter boşluk mu (boşluklar birleşir)
        for i in &inl {
            match i {
                Inl::Text(t, s, n) => {
                    let f = self.sh.pick(&s.family, s.weight, s.italic);
                    let t = case(self.sh.sign(f, t).as_deref().unwrap_or(t), s.upper, self.tr);
                    let (a, d) = self.strut(s, f);
                    let shift = self.shift(s);
                    let keep = matches!(s.white, White::Pre | White::PreWrap);
                    let wrap = !matches!(s.white, White::Nowrap | White::Pre);
                    let sw = self.sh.glyph(f, ' ').adv * s.size + s.spacing;
                    let mut word = String::new();
                    let mut col = 0;
                    for c in t.chars().chain(['\u{0}']) {
                        let nl = c == '\n' && !matches!(s.white, White::Normal | White::Nowrap);
                        let ws = matches!(c, ' ' | '\n' | '\t' | '\r' | '\u{c}');
                        let cjk = matches!(c, '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}');
                        if ws || c == '\0' || c == '\u{200b}' || cjk {
                            if !word.is_empty() {
                                let w = self.sh.width(f, s.size, s.spacing, &word);
                                self.word(&mut st, b, Piece { k: P::Word(std::mem::take(&mut word), s.clone(), *n), x: 0.0, w, a, d, shift }, wrap, f, iw, fl, ox, oy, e);
                                space = false;
                            }
                            if c == '\0' {
                                break;
                            }
                        }
                        if nl {
                            self.finish(&mut st, b, iw, fl, ox, oy, e, true);
                            space = true;
                            col = 0;
                        } else if ws {
                            let n2 = if keep && c == '\t' { 8 - col % 8 } else { 1 };
                            col += n2;
                            if keep || !space {
                                if !keep && st.cur.iter().all(|p| matches!(p.k, P::Open(..) | P::Close)) {
                                    // satır başındaki boşluk
                                    if wrap { st.brk = Some(st.cur.len()) }
                                    space = true;
                                    continue;
                                }
                                for _ in 0..n2 {
                                    st.push(Piece { k: P::Space(s.clone(), *n), x: 0.0, w: sw, a, d, shift });
                                }
                            }
                            if wrap {
                                st.brk = Some(st.cur.len());
                            }
                            space = !keep;
                        } else if c == '\u{200b}' {
                            st.brk = Some(st.cur.len());
                        } else {
                            col += 1;
                            word.push(c);
                            if cjk || (matches!(c, '-' | '–' | '—') && word.chars().nth(1).is_some()) && wrap || s.breaks && word.len() >= 400 {
                                let w = self.sh.width(f, s.size, s.spacing, &word);
                                self.word(&mut st, b, Piece { k: P::Word(std::mem::take(&mut word), s.clone(), *n), x: 0.0, w, a, d, shift }, wrap, f, iw, fl, ox, oy, e);
                                st.brk = Some(st.cur.len());
                                space = false;
                            }
                        }
                    }
                }
                Inl::Br(s) => {
                    let f = self.sh.pick(&s.family, s.weight, s.italic);
                    let (a, d) = self.strut(s, f);
                    st.push(Piece { k: P::Word(String::new(), s.clone(), 0), x: 0.0, w: 0.0, a, d, shift: 0.0 });
                    self.finish(&mut st, b, iw, fl, ox, oy, e, true);
                    space = true;
                }
                Inl::Atom(k) => {
                    let mut c = std::mem::replace(&mut b.kids[*k], Bx::new(None, bs.clone(), Kind::Block));
                    let s = c.s.clone();
                    if c.out() {
                        let blk = blockish(&s) && !matches!(s.display, Display::Inline);
                        (c.x, c.y) = (e[3] + if blk { 0.0 } else { st.x }, e[0] + st.y);
                    } else if s.float != 0 {
                        // Satırda yer yoksa float, satır bittikten sonra bir alta yerleşir
                        let (l, r) = fl.band(oy + st.y, 1.0, ox, ox + iw);
                        if !st.wait.is_empty() || st.x > 0.0 && st.x + self.intrinsic(&mut c).1.min(iw) > r - l {
                            st.wait.push(*k);
                        } else {
                            self.float(&mut c, iw, ih, fl, ox, oy + st.y, e, oy);
                        }
                    } else {
                        self.block(&mut c, iw, ih, None, None, &mut Floats::default(), 0.0, 0.0);
                        let m: [f32; 4] = std::array::from_fn(|i| self.or0(&s, &s.m[i], iw));
                        let full = c.h + m[0] + m[2];
                        let base = match (&c.k, c.base) {
                            (Kind::Image(_), _) => full,
                            (Kind::Control, _) => {
                                let f = self.sh.pick(&s.family, s.weight, s.italic);
                                let fc = self.sh.face(f).clone();
                                m[0] + c.h / 2.0 + (fc.asc - fc.desc) * s.size / 2.0
                            }
                            (_, Some(l)) if !s.clip => m[0] + l.1,
                            _ => full,
                        };
                        let shift = self.shift(&s);
                        let w = c.w + m[1] + m[3];
                        b.kids[*k] = c;
                        if bs.white != White::Nowrap && !st.cur.is_empty() {
                            st.brk = Some(st.cur.len());
                        }
                        self.word(&mut st, b, Piece { k: P::Atom(*k), x: 0.0, w, a: base, d: full - base, shift }, true, 0, iw, fl, ox, oy, e);
                        if bs.white != White::Nowrap {
                            st.brk = Some(st.cur.len());
                        }
                        space = false;
                        continue;
                    }
                    b.kids[*k] = c;
                }
                Inl::Open(s, n) => {
                    let w = self.edges(s, iw)[3] + self.or0(s, &s.m[3], iw);
                    st.push(Piece { k: P::Open(s.clone(), *n), x: 0.0, w, a: 0.0, d: 0.0, shift: 0.0 });
                    st.open.push((s.clone(), *n));
                }
                Inl::Close => {
                    let w = st.open.pop().map_or(0.0, |(s, _)| self.edges(&s, iw)[1] + self.or0(&s, &s.m[1], iw));
                    st.push(Piece { k: P::Close, x: 0.0, w, a: 0.0, d: 0.0, shift: 0.0 });
                }
            }
        }
        st.open.clear();
        if st.cur.iter().any(|p| !matches!(p.k, P::Open(..) | P::Close | P::Space(..)) || p.w > 0.0 && matches!(p.k, P::Open(..))) {
            self.finish(&mut st, b, iw, fl, ox, oy, e, false);
        }
        for k in std::mem::take(&mut st.wait) {
            let mut c = std::mem::replace(&mut b.kids[k], Bx::new(None, bs.clone(), Kind::Block));
            self.float(&mut c, iw, ih, fl, ox, oy + st.y, e, oy);
            b.kids[k] = c;
        }
        b.inl = inl;
        st.y
    }

    /// Satırın bu yazı için taban çizgisinin üstü/altı (yarı aralık dahil)
    fn strut(&mut self, s: &Style, f: u16) -> (f32, f32) {
        let fc = self.sh.face(f).clone();
        let (a, d) = ((fc.asc * s.size).round(), (fc.desc * s.size).round());
        // Yazı tipinin satır aralığı satırın altına eklenir
        if s.lh == LineH::Normal { return (a, d + (fc.gap * s.size).round()) }
        let lh = s.line_height();
        let a = a + (lh - a - d) / 2.0;
        (a, lh - a)
    }
    fn shift(&self, s: &Style) -> f32 {
        match &s.valign {
            VAlign::Sub => -0.2 * s.size,
            VAlign::Super => 0.4 * s.size,
            VAlign::Shift(l) => self.px(s, l, Some(s.line_height())).unwrap_or(0.0),
            _ => 0.0,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn word(&mut self, st: &mut Lines, b: &mut Bx, mut p: Piece, wrap: bool, face: u16, iw: f32, fl: &mut Floats, ox: f32, oy: f32, e: &[f32; 4]) {
        for _ in 0..10_000 {
            let (l, r) = fl.band(oy + st.y, p.a + p.d, ox, ox + iw);
            let avail = (r - l) - if st.count == 0 { b.s.indent } else { 0.0 };
            if st.x + p.w <= avail + 0.1 || !wrap && st.brk.is_none() {
                break;
            }
            let any = st.cur.iter().any(|q| !matches!(q.k, P::Open(..) | P::Close));
            if let Some(i) = st.brk.filter(|_| any) {
                // Son kırılabilir yerden sonrası yeni satıra geçer
                let rest = st.cur.split_off(i.min(st.cur.len()));
                st.x = st.cur.iter().map(|q| q.w).sum();
                self.finish(st, b, iw, fl, ox, oy, e, false);
                for q in rest {
                    st.push(q);
                }
                st.brk = None;
                continue;
            }
            if avail < iw - 0.5 && !any {
                // Float'ın yanına sığmadı: altına in
                if let Some(n) = fl.next(oy + st.y) {
                    st.y = n - oy;
                    continue;
                }
            }
            // Tek başına bile sığmayan kelime
            if let P::Word(t, s, n) = &p.k {
                if s.breaks && t.chars().nth(1).is_some() && avail > s.size {
                    let (mut w, mut cut) = (st.x, 0);
                    for (i, c) in t.char_indices() {
                        let cwid = self.sh.glyph(face, c).adv * s.size + s.spacing;
                        if w + cwid > avail && i > 0 {
                            break;
                        }
                        w += cwid;
                        cut = i + c.len_utf8();
                    }
                    if cut < t.len() {
                        let (h, tl) = (t[..cut].to_string(), t[cut..].to_string());
                        let (s, n) = (s.clone(), *n);
                        let hw = self.sh.width(face, s.size, s.spacing, &h);
                        st.push(Piece { k: P::Word(h, s.clone(), n), x: 0.0, w: hw, a: p.a, d: p.d, shift: p.shift });
                        self.finish(st, b, iw, fl, ox, oy, e, false);
                        let tw = self.sh.width(face, s.size, s.spacing, &tl);
                        p = Piece { k: P::Word(tl, s, n), w: tw, ..p };
                        continue;
                    }
                }
            }
            break;
        }
        st.push(p);
    }

    #[allow(clippy::too_many_arguments)]
    fn finish(&mut self, st: &mut Lines, b: &mut Bx, iw: f32, fl: &mut Floats, ox: f32, oy: f32, e: &[f32; 4], forced: bool) {
        let mut cur = std::mem::take(&mut st.cur);
        let s = b.s.clone();
        // Satır sonundaki boşluk yer kaplamaz
        for p in cur.iter_mut().rev() {
            match &p.k {
                P::Space(s, _) if !matches!(s.white, White::Pre) => p.w = 0.0,
                P::Open(..) | P::Close => {}
                _ => break,
            }
        }
        let f = self.sh.pick(&s.family, s.weight, s.italic);
        let (mut a, mut d) = self.strut(&s, f);
        if !cur.iter().any(|p| matches!(p.k, P::Word(..) | P::Space(..))) && cur.iter().any(|p| matches!(p.k, P::Atom(_))) && self.dom.nodes.len() < 3 {
            (a, d) = (0.0, 0.0);
        }
        let mid = 0.25 * s.size;
        let mut tall = 0f32;
        for p in &mut cur {
            if let P::Atom(k) = p.k {
                let va = &b.kids[k].s.valign;
                let h = p.a + p.d;
                match va {
                    VAlign::Middle => (p.a, p.d) = (h / 2.0 + mid, h / 2.0 - mid),
                    VAlign::Top | VAlign::Bottom => {
                        tall = tall.max(h);
                        continue;
                    }
                    _ => {}
                }
            }
            if matches!(p.k, P::Word(..) | P::Atom(_)) {
                a = a.max(p.a + p.shift);
                d = d.max(p.d - p.shift);
            }
        }
        if a + d < tall {
            d = tall - a;
        }
        let h = a + d;
        let (l, r) = fl.band(oy + st.y, h, ox, ox + iw);
        let indent = if st.count == 0 { s.indent } else { 0.0 };
        let total: f32 = cur.iter().map(|p| p.w).sum();
        let avail = r - l - indent;
        if s.ellipsis && s.clip && total > avail + 0.5 {
            self.ellipsis(&mut cur, avail);
        }
        let _ = forced;
        let mut x = l - ox + e[3] + indent + match s.align { Align::Center => ((avail - total) / 2.0).max(0.0), Align::End => (avail - total).max(0.0), _ => 0.0 };
        let base = e[0] + st.y + a;
        let top = e[0] + st.y;
        let mut open: Vec<(f32, Arc<Style>, Id, bool, usize)> = st.carry(b);
        for o in &mut open {
            o.0 = x;
        }
        let marks = b.frags.len();
        let mut boxes = vec![];
        for p in cur {
            let w = p.w;
            match p.k {
                P::Word(t, s, n) if !t.is_empty() => {
                    // Aynı biçimdeki komşu kelimeleri tek parçada topla
                    if let Some(Frag::Text { x: x0, w: w0, text, s: s0, node, base: b0 }) = b.frags[marks..].last_mut() {
                        if Arc::ptr_eq(s0, &s) && *node == n && (*x0 + *w0 - x).abs() < 0.01 && *b0 == base - p.shift {
                            text.push_str(&t);
                            *w0 += w;
                            x += w;
                            continue;
                        }
                    }
                    b.frags.push(Frag::Text { x, base: base - p.shift, w, text: t, s, node: n });
                }
                P::Space(s, n) if w > 0.0 => {
                    if let Some(Frag::Text { x: x0, w: w0, text, s: s0, .. }) = b.frags[marks..].last_mut() {
                        if Arc::ptr_eq(s0, &s) && (*x0 + *w0 - x).abs() < 0.01 {
                            text.push(' ');
                            *w0 += w;
                            x += w;
                            continue;
                        }
                    }
                    if s.deco != 0 || s.white == White::Pre {
                        b.frags.push(Frag::Text { x, base, w, text: " ".into(), s, node: n });
                    }
                }
                P::Atom(k) => {
                    let c = &mut b.kids[k];
                    let m0 = self.or0(&c.s, &c.s.m[0], iw);
                    c.x = x + self.or0(&c.s, &c.s.m[3], iw);
                    c.y = m0 + match c.s.valign { VAlign::Top => top, VAlign::Bottom => top + h - (p.a + p.d), _ => base - p.shift - p.a };
                }
                P::Open(s, n) => {
                    let m = self.or0(&s, &s.m[3], iw);
                    open.push((x + m, s, n, true, 0));
                }
                P::Close => {
                    if let Some((x0, s, n, first, _)) = open.pop() {
                        let m = self.or0(&s, &s.m[1], iw);
                        boxes.push((x0, x + w - m, s, n, first, true));
                    }
                }
                _ => {}
            }
            x += w;
        }
        for (x0, s, n, first, _) in &open {
            boxes.push((*x0, x, s.clone(), *n, *first, false));
        }
        st.keep = open.into_iter().map(|o| (o.1, o.2)).collect();
        for (x0, x1, s, n, first, last) in boxes {
            let f = self.sh.pick(&s.family, s.weight, s.italic);
            let fc = self.sh.face(f).clone();
            let ed = self.edges(&s, iw);
            let (y0, y1) = (base - fc.asc * s.size - ed[0], base + fc.desc * s.size + ed[2]);
            b.frags.insert(marks, Frag::Box { x: x0, y: y0, w: x1 - x0, h: y1 - y0, s, node: n, first, last });
        }
        b.base = Some((b.base.map_or(base, |x| x.0), base));
        st.y += h;
        st.x = 0.0;
        st.brk = None;
        st.first = false;
        st.count += 1;
        for k in std::mem::take(&mut st.wait) {
            let mut c = std::mem::replace(&mut b.kids[k], Bx::new(None, s.clone(), Kind::Block));
            self.float(&mut c, iw, None, fl, ox, oy + st.y, e, oy);
            b.kids[k] = c;
        }
    }

    fn ellipsis(&mut self, cur: &mut Vec<Piece>, avail: f32) {
        let mut x = 0.0;
        for i in 0..cur.len() {
            let w = cur[i].w;
            if let P::Word(t, s, _) = &mut cur[i].k {
                let f = self.sh.pick(&s.family, s.weight, s.italic);
                let dots = self.sh.width(f, s.size, s.spacing, "…");
                if x + w + dots > avail {
                    let mut n = x;
                    let mut out = String::new();
                    for c in t.chars() {
                        let cw = self.sh.glyph(f, c).adv * s.size + s.spacing;
                        if n + cw + dots > avail {
                            break;
                        }
                        n += cw;
                        out.push(c);
                    }
                    *t = out + "…";
                    cur[i].w = n - x + dots;
                    cur.truncate(i + 1);
                    return;
                }
            }
            x += w;
        }
    }

    // ---- flex ----

    fn flex(&mut self, b: &mut Bx, iw: f32, ih: Option<f32>, minh: f32, e: &[f32; 4]) -> f32 {
        let s = b.s.clone();
        let col = s.column;
        let (rg, cg) = (self.or0(&s, &s.gap.0, ih.unwrap_or(0.0)), self.or0(&s, &s.gap.1, iw));
        let (gap, cgap) = if col { (rg, cg) } else { (cg, rg) };
        let main = if col { ih } else { Some(iw) };
        let mut kids = std::mem::take(&mut b.kids);
        kids.sort_by_key(|k| k.s.order);
        struct It { i: usize, base: f32, min: f32, max: f32, size: f32, m: [f32; 4], done: bool }
        let mut items: Vec<It> = vec![];
        let stretch = |k: &Bx| matches!(if k.s.selfa == Align::Auto { s.items } else { k.s.selfa }, Align::Stretch);
        for (i, k) in kids.iter_mut().enumerate() {
            if k.out() {
                (k.x, k.y) = (e[3], e[0]);
                continue;
            }
            let ks = k.s.clone();
            let m: [f32; 4] = std::array::from_fn(|i| self.or0(&ks, &ks.m[i], iw));
            let ke = self.edges(&ks, iw);
            let (pm, pc) = if col { (ke[0] + ke[2], ke[1] + ke[3]) } else { (ke[1] + ke[3], ke[0] + ke[2]) };
            let _ = pc;
            let side = |v: f32| if ks.border_box { v.max(pm) } else { v + pm };
            let (pw, lo, hi) = if col { (&ks.h, &ks.minh, &ks.maxh) } else { (&ks.w, &ks.minw, &ks.maxw) };
            let set = self.px(&ks, pw, main);
            let basis = match &ks.basis { Len::Auto => set, l => self.px(&ks, l, main) };
            let (base, auto_min) = if col {
                let fw = self.across(k, iw, stretch(k), &m);
                let fw = fw.map(|w| w.min(self.px(&ks, &ks.maxw, Some(iw)).map_or(f32::INFINITY, |v| if ks.border_box { v } else { v + ke[1] + ke[3] })));
                let natural = if basis.is_none() || matches!(lo, Len::Auto) { self.item(k, iw, None, fw, None); k.h } else { 0.0 };
                (basis.map_or(natural, side), if ks.scroll { 0.0 } else { natural.min(set.map_or(f32::INFINITY, side)) })
            } else {
                let (mi, ma) = self.intrinsic(k);
                let mm = m[1] + m[3];
                (basis.map_or(ma - mm, side), if ks.scroll { 0.0 } else { (mi - mm).min(set.map_or(f32::INFINITY, side)) })
            };
            let min = self.px(&ks, lo, main).map_or(auto_min, side).max(pm);
            let max = self.px(&ks, hi, main).map_or(f32::INFINITY, side).max(min);
            items.push(It { i, base, min, max, size: base.clamp(min, max), m, done: false });
        }
        let mm = |m: &[f32; 4]| if col { m[0] + m[2] } else { m[1] + m[3] };
        // Satırlara böl
        let mut lines: Vec<std::ops::Range<usize>> = vec![];
        let (mut a, mut x) = (0, 0.0);
        for (n, it) in items.iter().enumerate() {
            let w = it.size + mm(&it.m);
            if s.wrap && n > a && main.is_some_and(|mx| x + w > mx + 0.5) {
                lines.push(a..n);
                (a, x) = (n, 0.0);
            }
            x += w + gap;
        }
        if a < items.len() {
            lines.push(a..items.len());
        }
        let nl = lines.len();
        let mut cross = 0f32;
        let mut main_used = 0f32;
        let mut rows: Vec<(std::ops::Range<usize>, f32, f32)> = vec![];
        for r in lines {
            let l = &mut items[r.clone()];
            let gaps = gap * (l.len() as f32 - 1.0);
            let taken: f32 = l.iter().map(|i| mm(&i.m)).sum::<f32>() + gaps;
            let total = main.unwrap_or_else(|| (l.iter().map(|i| i.size).sum::<f32>() + taken).max(if col { minh } else { 0.0 }));
            let grow = l.iter().map(|i| i.base).sum::<f32>() + taken < total;
            for it in l.iter_mut() {
                it.size = it.base;
                let k = &kids[it.i].s;
                if (if grow { k.grow } else { k.shrink }) == 0.0 || grow && it.base > it.max || !grow && it.base < it.min {
                    it.size = it.base.clamp(it.min, it.max);
                    it.done = true;
                }
            }
            for _ in 0..l.len() + 1 {
                let used: f32 = l.iter().map(|i| if i.done { i.size } else { i.base }).sum::<f32>() + taken;
                let mut free = total - used;
                let sum: f32 = l.iter().filter(|i| !i.done).map(|i| { let k = &kids[i.i].s; if grow { k.grow } else { k.shrink * i.base } }).sum();
                if sum <= 0.0 {
                    break;
                }
                if grow && sum < 1.0 {
                    free *= sum;
                }
                let mut bad = 0f32;
                let mut hit = vec![];
                for (n, it) in l.iter_mut().enumerate().filter(|(_, i)| !i.done) {
                    let k = &kids[it.i].s;
                    let want = it.base + free * if grow { k.grow } else { k.shrink * it.base } / sum;
                    it.size = want.clamp(it.min, it.max);
                    bad += it.size - want;
                    if it.size != want {
                        hit.push((n, it.size > want));
                    }
                }
                if hit.is_empty() {
                    break;
                }
                for (n, up) in hit {
                    if bad == 0.0 || (bad > 0.0) == up {
                        l[n].done = true;
                    }
                }
            }
            let mut c = 0f32;
            let mut based = 0f32;
            for it in l.iter() {
                let k = &mut kids[it.i];
                let ks = k.s.clone();
                if col {
                    let fw = self.across(k, iw, stretch(k) && nl == 1, &it.m);
                    let fw = fw.map(|w| w.min(self.px(&ks, &ks.maxw, Some(iw)).map_or(f32::INFINITY, |v| if ks.border_box { v } else { v + self.edges(&ks, iw)[1] + self.edges(&ks, iw)[3] })));
                    // Yükseklik değişmediyse yeniden yerleştirme
                    let same = (k.h - it.size).abs() < 0.5 && matches!(ks.h, Len::Auto);
                    self.item(k, iw, ih, fw, if same { None } else { Some(it.size) });
                    c = c.max(k.w + it.m[1] + it.m[3]);
                } else {
                    self.item(k, iw, ih, Some(it.size), None);
                    c = c.max(k.h + it.m[0] + it.m[2]);
                    if ks.selfa == Align::Baseline || ks.selfa == Align::Auto && s.items == Align::Baseline {
                        based = based.max(k.base.map_or(k.h, |b| b.0) + it.m[0]);
                    }
                }
            }
            if nl == 1 {
                c = if col { iw } else { ih.unwrap_or(c.max(minh)) };
            }
            let used = l.iter().map(|i| i.size).sum::<f32>() + taken;
            main_used = main_used.max(used);
            let free = (total - used).max(0.0);
            let n = l.len() as f32;
            // Otomatik kenar boşlukları kalan yeri yutar
            let autos: usize = l.iter().map(|i| { let m = &kids[i.i].s.m; (if col { [&m[0], &m[2]] } else { [&m[3], &m[1]] }).iter().filter(|x| matches!(x, Len::Auto)).count() }).sum();
            let (mut p, between) = if autos > 0 { (0.0, 0.0) } else {
                let over = total - used;
                match s.justify {
                    Align::Center => (over / 2.0, 0.0),
                    Align::End => (over, 0.0),
                    Align::Between if n > 1.0 => (0.0, free / (n - 1.0)),
                    Align::Around => (free / n / 2.0, free / n),
                    Align::Evenly => (free / (n + 1.0), free / (n + 1.0)),
                    _ => (0.0, 0.0),
                }
            };
            if s.reverse && matches!(s.justify, Align::Auto | Align::Start) && autos == 0 {
                p = free;
            }
            let share = if autos > 0 { free / autos as f32 } else { 0.0 };
            let order: Vec<usize> = if s.reverse { (0..l.len()).rev().collect() } else { (0..l.len()).collect() };
            for n in order {
                let it = &l[n];
                let k = &mut kids[it.i];
                let ks = k.s.clone();
                let (a0, a1) = if col { (&ks.m[0], &ks.m[2]) } else { (&ks.m[3], &ks.m[1]) };
                p += if matches!(a0, Len::Auto) { share } else if col { it.m[0] } else { it.m[3] };
                let al = if ks.selfa == Align::Auto { s.items } else { ks.selfa };
                if !col && al == Align::Stretch && matches!(ks.h, Len::Auto) && (c - it.m[0] - it.m[2] - k.h).abs() > 0.5 && !matches!(k.k, Kind::Image(_)) && ks.aspect.is_none() {
                    // Uzun içerik de satırın boyuna iner: taşan bölüm alanın içinde kayar
                    let mh = self.px(&ks, &ks.maxh, ih).unwrap_or(f32::INFINITY);
                    let ml = self.px(&ks, &ks.minh, ih).unwrap_or(0.0);
                    self.item(k, iw, ih, Some(it.size), Some((c - it.m[0] - it.m[2]).min(mh).max(ml)));
                }
                let (cs, m0, m1) = if col { (k.w, it.m[3], it.m[1]) } else { (k.h, it.m[0], it.m[2]) };
                let (c0, c1) = if col { (&ks.m[3], &ks.m[1]) } else { (&ks.m[0], &ks.m[2]) };
                let room = c - cs - m0 - m1;
                let q = m0 + match (matches!(c0, Len::Auto), matches!(c1, Len::Auto)) {
                    (true, true) => room / 2.0,
                    (true, false) => room,
                    (false, true) => 0.0,
                    _ => match al { Align::Center => room / 2.0, Align::End => room, Align::Baseline if !col => based - k.base.map_or(k.h, |b| b.0) - m0, _ => 0.0 },
                };
                (k.x, k.y) = if col { (e[3] + cross + q, e[0] + p) } else { (e[3] + p, e[0] + cross + q) };
                p += it.size + if matches!(a1, Len::Auto) { share } else if col { it.m[2] } else { it.m[1] } + gap + between;
            }
            rows.push((r, cross, c));
            cross += c + cgap;
        }
        cross = (cross - cgap).max(0.0);
        // Çok satırlı flex'te kalan yükseklik satırlar arasına dağılır
        if let (Some(h), true, true) = (ih, !col, rows.len() > 1) {
            let free = h - cross;
            let n = rows.len() as f32;
            for (j, (r, ..)) in rows.iter().enumerate() {
                let j = j as f32;
                let d = match s.content { Align::Center => free / 2.0, Align::End => free, Align::Between => free.max(0.0) / (n - 1.0) * j, Align::Around => free / n * (j + 0.5), Align::Evenly => free / (n + 1.0) * (j + 1.0), _ => free.max(0.0) / n * j };
                for it in &items[r.clone()] {
                    kids[it.i].y += d;
                }
            }
        }
        b.base = kids.iter().filter(|k| !k.out()).find_map(|k| k.base.map(|x| (x.0 + k.y, x.1 + k.y)));
        b.kids = kids;
        if col { main_used } else { cross }
    }

    /// Sütun yönlü flex'te öğenin eni: gerilir ya da içeriği kadar olur
    fn across(&mut self, k: &mut Bx, iw: f32, stretch: bool, m: &[f32; 4]) -> Option<f32> {
        if !matches!(k.s.w, Len::Auto) || matches!(k.k, Kind::Image(_) | Kind::Control) {
            return None;
        }
        let (mm, room) = (m[1] + m[3], iw - m[1] - m[3]);
        if stretch && !matches!(k.s.m[1], Len::Auto) && !matches!(k.s.m[3], Len::Auto) {
            return Some(room);
        }
        let (lo, hi) = self.intrinsic(k);
        Some((hi - mm).min(room.max(lo - mm)))
    }
    fn item(&mut self, k: &mut Bx, cw: f32, ch: Option<f32>, fw: Option<f32>, fh: Option<f32>) {
        // Flex ve grid öğeleri float alanını paylaşmaz
        self.block(k, cw, ch, fw, fh, &mut Floats::default(), 0.0, 0.0);
    }

    // ---- grid ----

    fn grid(&mut self, b: &mut Bx, iw: f32, ih: Option<f32>, e: &[f32; 4]) -> f32 {
        let s = b.s.clone();
        let (rg, cg) = (self.or0(&s, &s.gap.0, ih.unwrap_or(0.0)), self.or0(&s, &s.gap.1, iw));
        let mut cols: Vec<Track> = s.cols.list.clone();
        if let Some(rep) = &s.cols.auto {
            let one: f32 = rep.iter().map(|t| match t { Track::Len(l) => self.px(&s, l, Some(iw)).unwrap_or(100.0), Track::MinMax(a, z) => self.px(&s, a, Some(iw)).or_else(|| self.px(&s, z, Some(iw))).unwrap_or(100.0) }.max(1.0)).sum::<f32>() + cg * rep.len() as f32;
            let mut n = ((iw + cg) / one).floor().clamp(1.0, 200.0) as usize;
            if s.cols.fit {
                n = n.min(b.kids.iter().filter(|k| !k.out()).count().max(1));
            }
            (0..n).for_each(|_| cols.extend(rep.iter().cloned()));
        }
        let areas = s.areas.clone();
        if let Some(a) = &areas {
            let n = a.iter().map(|r| r.len()).max().unwrap_or(0);
            while cols.len() < n {
                cols.push(s.auto_cols.clone().unwrap_or(Track::Len(Len::Auto)));
            }
        }
        if cols.is_empty() {
            cols.push(s.auto_cols.clone().unwrap_or(Track::Len(Len::Auto)));
        }
        let mut kids = std::mem::take(&mut b.kids);
        kids.sort_by_key(|k| k.s.order);
        // Yerleştir: (sütun, satır, sütun sayısı, satır sayısı)
        let explicit = cols.len();
        let find = |l: &(Line, Line), axis: usize, n: usize| -> (Option<usize>, usize) {
            if let (Some(name), Some(a)) = (&l.0.name, &areas) {
                let (mut lo, mut hi) = (usize::MAX, 0);
                for (r, row) in a.iter().enumerate() {
                    for (c, x) in row.iter().enumerate() {
                        if x == name {
                            let v = if axis == 0 { c } else { r };
                            (lo, hi) = (lo.min(v), hi.max(v));
                        }
                    }
                }
                if lo != usize::MAX {
                    return (Some(lo), hi - lo + 1);
                }
            }
            let at = |v: i32| if v > 0 { v - 1 } else { (n as i32 + 1 + v).max(0) };
            let a = l.0.at.filter(|x| *x != 0).map(at);
            let z = l.1.at.filter(|x| *x != 0).map(at);
            let sp = if l.0.at == Some(0) { l.0.span } else if l.1.at == Some(0) { l.1.span } else { 1 }.max(1);
            match (a, z) {
                (Some(a), Some(z)) => (Some(a.min(z) as usize), (a - z).unsigned_abs().max(1) as usize),
                (Some(a), None) => (Some(a as usize), sp as usize),
                (None, Some(z)) => (Some((z - sp).max(0) as usize), sp as usize),
                _ => (None, sp as usize),
            }
        };
        let nrows = s.rows.list.len().max(areas.as_ref().map_or(0, |a| a.len()));
        let mut used: std::collections::HashSet<(usize, usize)> = Default::default();
        let mut pos: Vec<Option<(usize, usize, usize, usize)>> = vec![None; kids.len()];
        let mut width = explicit;
        let wants: Vec<_> = kids.iter().map(|k| (find(&k.s.gc, 0, explicit), find(&k.s.gr, 1, nrows))).collect();
        for w in &wants {
            width = width.max(w.0 .0.map_or(0, |c| c + w.0 .1).min(500));
        }
        let mark = |used: &mut std::collections::HashSet<(usize, usize)>, p: (usize, usize, usize, usize)| (0..p.2).for_each(|x| (0..p.3).for_each(|y| { used.insert((p.0 + x, p.1 + y)); }));
        for (i, k) in kids.iter().enumerate() {
            if let ((Some(c), cs), (Some(r), rs), false) = (wants[i].0, wants[i].1, k.out()) {
                let p = (c.min(499), r.min(2000), cs.min(500), rs.min(500));
                mark(&mut used, p);
                pos[i] = Some(p);
            }
        }
        let (mut cx, mut cy) = (0, 0);
        for (i, k) in kids.iter().enumerate() {
            if k.out() || pos[i].is_some() {
                continue;
            }
            let ((c, cs), (r, rs)) = wants[i];
            let cs = cs.min(width);
            let free = |used: &std::collections::HashSet<(usize, usize)>, x: usize, y: usize| (0..cs).all(|a| (0..rs.min(500)).all(|b| !used.contains(&(x + a, y + b))));
            let p = if s.flow_col && c.is_none() {
                let lim = nrows.max(1);
                let (mut x, mut y) = (cx, r.unwrap_or(cy));
                while !free(&used, x, y) || y + rs > lim.max(rs) {
                    y += 1;
                    if y + rs > lim || r.is_some() { y = r.unwrap_or(0); x += 1 }
                    if x > 2000 { break }
                }
                (cx, cy) = (x, y);
                width = width.max(x + cs);
                (x, y)
            } else {
                let (mut x, mut y) = (c.unwrap_or(cx), r.unwrap_or(cy));
                if c.is_some_and(|c| c < cx) && r.is_none() { y += 1 }
                while !free(&used, x, y) || x + cs > width {
                    if c.is_some() { y += 1 } else { x += 1; if x + cs > width { x = 0; if r.is_some() { width += 1 } else { y += 1 } } }
                    if y > 20_000 || width > 600 { break }
                }
                if r.is_none() { (cx, cy) = (x, y) }
                (x, y)
            };
            let p = (p.0, p.1, cs.max(1), rs.clamp(1, 500));
            mark(&mut used, p);
            pos[i] = Some(p);
        }
        while cols.len() < width {
            cols.push(s.auto_cols.clone().unwrap_or(Track::Len(Len::Auto)));
        }
        // Sütun genişlikleri
        let mut sizes: Vec<(f32, f32)> = vec![(0.0, 0.0); cols.len()];
        for (i, k) in kids.iter_mut().enumerate() {
            if let Some((c, _, 1, _)) = pos[i] {
                let mut v = self.intrinsic(k);
                // En küçük genişliği belirtilmiş ya da kaydırılabilir öğe sütunu genişletmez
                if matches!(k.s.w, Len::Auto) && (k.s.scroll || !matches!(k.s.minw, Len::Auto)) {
                    v.0 = self.px(&k.s, &k.s.minw, None).unwrap_or(0.0);
                }
                sizes[c] = (sizes[c].0.max(v.0), sizes[c].1.max(v.1));
            }
        }
        let cw = self.tracks(&s, &cols, &sizes, Some(iw), cg, matches!(s.justify, Align::Auto | Align::Stretch));
        // Birden çok sütuna yayılan öğe, içerikle büyüyen sütunları genişletebilir (basitleştirilmiş: yok sayılır)
        let xs = offsets(&cw, cg);
        let nr = pos.iter().flatten().map(|p| p.1 + p.3).max().unwrap_or(0).max(nrows).min(20_000);
        let mut rows: Vec<Track> = s.rows.list.clone();
        while rows.len() < nr {
            rows.push(s.auto_rows.clone().unwrap_or(Track::Len(Len::Auto)));
        }
        let wide = |p: &(usize, usize, usize, usize)| xs[(p.0 + p.2).min(xs.len() - 1)] - xs[p.0.min(xs.len() - 1)] - cg;
        let mut hs = vec![(0f32, 0f32); rows.len()];
        let js = |k: &Bx| if k.s.justify_self == Align::Auto { s.justify_items } else { k.s.justify_self };
        let mut margins = vec![[0f32; 4]; kids.len()];
        for (i, k) in kids.iter_mut().enumerate() {
            if k.out() {
                (k.x, k.y) = (e[3], e[0]);
                continue;
            }
            let Some(p) = pos[i] else { continue };
            let w = wide(&p);
            let ks = k.s.clone();
            margins[i] = std::array::from_fn(|j| self.or0(&ks, &ks.m[j], w));
            let m = margins[i];
            let fill = js(k) == Align::Stretch && matches!(ks.w, Len::Auto) && !matches!(k.k, Kind::Image(_) | Kind::Control) && !(matches!(ks.m[1], Len::Auto) || matches!(ks.m[3], Len::Auto));
            let mx = self.px(&ks, &ks.maxw, Some(w)).unwrap_or(f32::INFINITY);
            let fw = if fill { Some((w - m[1] - m[3]).min(mx).max(0.0)) } else if matches!(ks.w, Len::Auto) && !matches!(k.k, Kind::Image(_) | Kind::Control) { let (lo, hi) = self.intrinsic(k); Some((hi - m[1] - m[3]).min((w - m[1] - m[3]).max(lo - m[1] - m[3])).min(mx)) } else { None };
            self.item(k, w, None, fw, None);
            let h = k.h + m[0] + m[2];
            if p.3 == 1 {
                // Kendi içinde kayan öğe, satırı içeriği kadar uzatmaz
                let least = if ks.scroll && matches!(ks.h, Len::Auto) { self.px(&ks, &ks.minh, None).unwrap_or(0.0) + m[0] + m[2] } else { h };
                hs[p.1].0 = hs[p.1].0.max(least);
                hs[p.1].1 = hs[p.1].1.max(h);
            }
        }
        for (i, k) in kids.iter().enumerate() {
            // Çok satırlı öğe: eksik yükseklik son satıra eklenir
            if let Some((_, r, _, n)) = pos[i].filter(|p| p.3 > 1) {
                let have: f32 = (r..r + n).map(|j| match &rows[j] { Track::Len(l) | Track::MinMax(l, _) => self.px(&s, l, ih).unwrap_or(hs[j].1) }).sum::<f32>() + rg * (n as f32 - 1.0);
                let need = k.h + margins[i][0] + margins[i][2] - have;
                if need > 0.0 {
                    let j = (r..r + n).rev().find(|j| matches!(&rows[*j], Track::Len(Len::Auto | Len::Fr(_)) | Track::MinMax(..))).unwrap_or(r + n - 1);
                    hs[j].0 += need;
                    hs[j].1 += need;
                }
            }
        }
        let rh = self.tracks(&s, &rows, &hs, ih, rg, matches!(s.content, Align::Stretch));
        let ys = offsets(&rh, rg);
        let tall = (ys.last().copied().unwrap_or(0.0) - rg).max(0.0);
        let wtot = (xs.last().copied().unwrap_or(0.0) - cg).max(0.0);
        let off = |a: Align, free: f32| match a { Align::Center => free / 2.0, Align::End => free, _ => 0.0 };
        let (gx, gy) = (off(s.justify, iw - wtot), off(s.content, ih.map_or(0.0, |h| h - tall)));
        for (i, k) in kids.iter_mut().enumerate() {
            let Some(p) = pos[i] else { continue };
            let (w, h) = (wide(&p), ys[p.1 + p.3] - ys[p.1] - rg);
            let ks = k.s.clone();
            let m = margins[i];
            let al = if ks.selfa == Align::Auto { s.items } else { ks.selfa };
            if al == Align::Stretch && matches!(ks.h, Len::Auto) && (h - m[0] - m[2] - k.h).abs() > 0.5 && !matches!(k.k, Kind::Image(_) | Kind::Control) && ks.aspect.is_none() {
                let kw = k.w;
                self.item(k, w, Some(h), Some(kw), Some(h - m[0] - m[2]));
            } else if matches!(ks.h, Len::Pct(_)) {
                let kw = k.w;
                self.item(k, w, Some(h), Some(kw), None);
            }
            let auto = |i: usize| matches!(ks.m[i], Len::Auto);
            let fx = w - k.w - m[1] - m[3];
            let fy = h - k.h - m[0] - m[2];
            k.x = e[3] + gx + xs[p.0] + m[3] + if auto(1) && auto(3) { fx / 2.0 } else if auto(3) { fx } else { off(js(k), fx) };
            k.y = e[0] + gy + ys[p.1] + m[0] + if auto(0) && auto(2) { fy / 2.0 } else if auto(0) { fy } else { off(al, fy) };
        }
        b.base = kids.iter().filter(|k| !k.out()).find_map(|k| k.base.map(|x| (x.0 + k.y, x.1 + k.y)));
        b.kids = kids;
        tall
    }

    fn tracks(&self, s: &Style, t: &[Track], size: &[(f32, f32)], total: Option<f32>, gap: f32, stretch: bool) -> Vec<f32> {
        let mut out = vec![0f32; t.len()];
        let mut fr: Vec<(usize, f32)> = vec![];
        let mut grow: Vec<(usize, f32)> = vec![];
        for (i, x) in t.iter().enumerate() {
            let (lo, hi) = match x { Track::Len(l) => (l, l), Track::MinMax(a, b) => (a, b) };
            let min = self.px(s, lo, total).unwrap_or(match lo { Len::MaxC => size[i].1, _ => size[i].0 });
            match hi {
                Len::Fr(f) => {
                    out[i] = if matches!(x, Track::MinMax(..)) { min } else { size[i].0 };
                    fr.push((i, *f));
                }
                Len::MinC => out[i] = min.max(size[i].0),
                h => match self.px(s, h, total) {
                    Some(m) => {
                        out[i] = min;
                        grow.push((i, m.max(min)));
                    }
                    None => {
                        out[i] = min;
                        grow.push((i, size[i].1.max(min)));
                    }
                },
            }
        }
        let gaps = gap * (t.len() as f32 - 1.0).max(0.0);
        let Some(total) = total else {
            for (i, m) in grow {
                out[i] = m;
            }
            for (i, _) in &fr {
                out[*i] = out[*i].max(size[*i].1);
            }
            return out;
        };
        // Önce içerikle büyüyen sütunlar en geniş hâllerine yaklaşır
        for _ in 0..4 {
            let free = total - gaps - out.iter().sum::<f32>();
            let open: Vec<_> = grow.iter().filter(|(i, m)| out[*i] < *m - 0.1).copied().collect();
            if free <= 0.1 || open.is_empty() {
                break;
            }
            let each = free / open.len() as f32;
            for (i, m) in open {
                out[i] = (out[i] + each).min(m);
            }
        }
        if fr.is_empty() {
            let free = total - gaps - out.iter().sum::<f32>();
            let autos: Vec<usize> = t.iter().enumerate().filter(|(_, x)| matches!(x, Track::Len(Len::Auto) | Track::MinMax(_, Len::Auto))).map(|x| x.0).collect();
            if stretch && free > 0.0 && !autos.is_empty() {
                autos.iter().for_each(|i| out[*i] += free / autos.len() as f32);
            }
            return out;
        }
        // fr: payından büyük içeriği olan sütun payın dışına alınır
        let mut live = fr.clone();
        loop {
            let fixed: f32 = out.iter().enumerate().filter(|(i, _)| !live.iter().any(|l| l.0 == *i)).map(|x| x.1).sum();
            let sum: f32 = live.iter().map(|l| l.1).sum::<f32>().max(1.0);
            let one = ((total - gaps - fixed) / sum).max(0.0);
            let n = live.len();
            live.retain(|(i, f)| one * f >= out[*i] - 0.01);
            if live.len() == n || live.is_empty() {
                live.iter().for_each(|(i, f)| out[*i] = one * f);
                return out;
            }
        }
    }

    // ---- tablo ----

    /// Hücre ızgarası ve sütunların (en dar, en geniş) genişliği; yanında istenen sabit/yüzde genişlik
    fn columns(&mut self, b: &mut Bx) -> (Vec<(f32, f32)>, Vec<Option<Len>>) {
        let mut cols: Vec<(f32, f32)> = vec![];
        let mut want: Vec<Option<Len>> = vec![];
        let mut wide = vec![];
        let mut busy: Vec<usize> = vec![];
        for r in b.kids.iter_mut().filter(|r| r.k == Kind::Row) {
            let mut c = 0;
            for k in r.kids.iter_mut().filter(|k| k.k == Kind::Cell && !k.out()) {
                while busy.get(c).is_some_and(|n| *n > 0) {
                    c += 1;
                }
                let n = k.span.0;
                if c + n > 1000 {
                    break;
                }
                if cols.len() < c + n {
                    cols.resize(c + n, (0.0, 0.0));
                    want.resize(c + n, None);
                    busy.resize(c + n, 0);
                }
                let saved = k.s.clone();
                if matches!(k.s.w, Len::Pct(_)) {
                    let mut t = (*k.s).clone();
                    t.w = Len::Auto;
                    k.s = Arc::new(t);
                }
                let (mut lo, hi) = self.intrinsic(k);
                if !matches!(saved.w, Len::Auto | Len::Pct(_)) {
                    // Belirtilen genişlik içeriğin altına inemez
                    lo = lo.min(self.content(k).0 + self.edges(&saved, 0.0)[1] + self.edges(&saved, 0.0)[3]);
                }
                k.s = saved;
                if n == 1 {
                    cols[c] = (cols[c].0.max(lo), cols[c].1.max(hi));
                    if !matches!(k.s.w, Len::Auto) {
                        want[c] = Some(k.s.w.clone());
                    }
                } else {
                    wide.push((c, n, lo, hi));
                }
                for x in &mut busy[c..c + n] {
                    *x = k.span.1;
                }
                c += n;
            }
            busy.iter_mut().for_each(|x| *x = x.saturating_sub(1));
        }
        for (c, n, lo, hi) in wide {
            let have = cols[c..c + n].iter().fold((0.0, 0.0), |a, x| (a.0 + x.0, a.1 + x.1));
            for x in &mut cols[c..c + n] {
                x.0 += (lo - have.0).max(0.0) / n as f32;
                x.1 = (x.1 + (hi - have.1).max(0.0) / n as f32).max(x.0);
            }
        }
        (cols, want)
    }

    fn table(&mut self, b: &mut Bx, iw: f32, e: &[f32; 4]) -> f32 {
        let s = b.s.clone();
        let sp = if s.collapse { 0.0 } else { s.bspace };
        let (cols, want) = self.columns(b);
        let n = cols.len();
        let room = (iw - sp * (n as f32 + 1.0)).max(0.0);
        let mut w: Vec<f32> = cols.iter().zip(&want).map(|(c, l)| match l { Some(Len::Pct(p)) => (room * p / 100.0).max(c.0), _ => c.1 }).collect();
        let sum: f32 = w.iter().sum();
        if sum > room {
            let lo: f32 = cols.iter().map(|c| c.0).sum();
            let k = if sum > lo { ((room - lo) / (sum - lo)).max(0.0) } else { 0.0 };
            for (x, c) in w.iter_mut().zip(&cols) {
                *x = c.0 + (*x - c.0) * k;
            }
        } else if sum > 0.0 {
            // Fazla yer genişliği belirtilmemiş sütunlara dağılır
            let open: Vec<usize> = (0..n).filter(|i| want[*i].is_none()).collect();
            let pick = if open.is_empty() { (0..n).collect() } else { open };
            let base: f32 = pick.iter().map(|i| w[*i].max(1.0)).sum();
            for i in pick {
                w[i] += (room - sum) * w[i].max(1.0) / base;
            }
        }
        let xs = offsets(&w, sp);
        let mut y = 0f32;
        let mut busy: Vec<(usize, f32)> = vec![(0, 0.0); n]; // (kalan satır, başlangıç y)
        let mut kids = std::mem::take(&mut b.kids);
        for c in kids.iter_mut().filter(|k| k.s.display == Display::Caption) {
            self.item(c, iw, None, Some(iw), None);
            (c.x, c.y) = (e[3], e[0] + y);
            y += c.h;
        }
        y += sp;
        let mut spans: Vec<(usize, usize, usize, f32)> = vec![];
        let ri: Vec<usize> = (0..kids.len()).filter(|i| kids[*i].k == Kind::Row).collect();
        let mut tops: Vec<(f32, f32)> = vec![];
        for (rn, i) in ri.iter().enumerate() {
            let r = &mut kids[*i];
            let mut c = 0;
            let mut h = self.px(&r.s, &r.s.h.clone(), None).unwrap_or(0.0);
            let mut cells = vec![];
            for (j, k) in r.kids.iter_mut().enumerate() {
                if k.k != Kind::Cell || k.out() {
                    continue;
                }
                while c < n && busy[c].0 > 0 {
                    c += 1;
                }
                if c >= n {
                    break;
                }
                let m = k.span.0.min(n - c);
                let cw = xs[c + m] - xs[c] - sp;
                let set = self.px(&k.s, &k.s.h.clone(), None).map(|v| if k.s.border_box { v } else { v + self.edges(&k.s, cw)[0] + self.edges(&k.s, cw)[2] });
                // Yükseklik hücrede alt sınırdır
                let mut st = (*k.s).clone();
                st.h = Len::Auto;
                let keep = std::mem::replace(&mut k.s, Arc::new(st));
                self.item(k, cw, None, Some(cw), None);
                k.s = keep;
                (k.x, k.y) = (xs[c] + sp, 0.0);
                if k.span.1 == 1 { h = h.max(k.h).max(set.unwrap_or(0.0)) } else { spans.push((*i, j, rn, k.h)) }
                busy[c..c + m].iter_mut().for_each(|x| *x = (k.span.1, y));
                cells.push(j);
                c += m;
            }
            busy.iter_mut().for_each(|x| x.0 = x.0.saturating_sub(1));
            (r.x, r.y, r.w, r.h) = (e[3], e[0] + y, iw, h);
            tops.push((y, h));
            y += h + sp;
        }
        for (i, j, rn, need) in spans {
            let span = kids[i].kids[j].span.1.min(ri.len() - rn);
            let last = rn + span - 1;
            let have = tops[last].0 + tops[last].1 - tops[rn].0;
            if need > have {
                let d = need - have;
                tops[last].1 += d;
                kids[ri[last]].h += d;
                for q in last + 1..ri.len() {
                    tops[q].0 += d;
                    kids[ri[q]].y += d;
                }
                y += d;
            }
        }
        // Hücreler satır yüksekliğini doldurur, içerik dikey hizalanır
        for (rn, i) in ri.iter().enumerate() {
            let base = kids[*i].kids.iter().filter(|k| k.k == Kind::Cell && k.s.valign == VAlign::Base).filter_map(|k| k.base.map(|b| b.0)).fold(0f32, f32::max);
            for k in kids[*i].kids.iter_mut().filter(|k| k.k == Kind::Cell && !k.out()) {
                let last = (rn + k.span.1 - 1).min(ri.len() - 1);
                let h = tops[last].0 + tops[last].1 - tops[rn].0;
                let d = (h - k.h).max(0.0);
                let d = match k.s.valign { VAlign::Middle => d / 2.0, VAlign::Bottom => d, VAlign::Base => k.base.map_or(0.0, |b| (base - b.0).clamp(0.0, d)), _ => 0.0 };
                k.h = h;
                if d > 0.0 {
                    k.sink(d);
                }
                k.seen = None;
            }
        }
        b.kids = kids;
        y
    }

    // ---- konumlandırma ----

    /// `cb`: bu kutunun köşesine göre, konumlanmış en yakın atanın alanı
    fn place(&mut self, b: &mut Bx, cb: (f32, f32, f32, f32)) {
        let s = b.s.clone();
        let mine = if s.pos != Pos::Static || s.shift.is_some() || b.node.is_some_and(|n| self.dom.tag(n) == "html") && cb.0 == 0.0 && b.x == 0.0 && s.pos != Pos::Static {
            (s.border(3), s.border(0), b.w - s.border(1) - s.border(3), b.h - s.border(0) - s.border(2))
        } else {
            cb
        };
        let flex = matches!(b.k, Kind::Flex | Kind::Grid);
        let e = self.edges(&s, cb.2);
        let (w0, h0) = (b.w - e[1] - e[3], b.h - e[0] - e[2]);
        let side = |a: Align| if a == Align::Auto { s.items } else { a };
        let free = |a: Align, room: f32| match a { Align::Center | Align::Around | Align::Evenly => room / 2.0, Align::End => room, _ => 0.0 };
        // Satır içi `position:relative`
        for f in &mut b.frags {
            let (Frag::Text { s, .. } | Frag::Box { s, .. }) = &*f;
            if s.pos != Pos::Relative { continue }
            let g = |i: usize, base: f32| s.inset[i].px(s.size, Some(base), self.env);
            let dx = g(3, mine.2).or_else(|| g(1, mine.2).map(|v| -v)).unwrap_or(0.0);
            let dy = g(0, mine.3).or_else(|| g(2, mine.3).map(|v| -v)).unwrap_or(0.0);
            match f { Frag::Text { x, base, .. } => { *x += dx; *base += dy } Frag::Box { x, y, .. } => { *x += dx; *y += dy } }
        }
        for k in &mut b.kids {
            let ks = k.s.clone();
            match ks.pos {
                Pos::Relative | Pos::Sticky => {
                    if ks.pos == Pos::Relative {
                        let g = |i: usize, base: f32| ks.inset[i].px(ks.size, Some(base), self.env);
                        k.x += g(3, mine.2).or_else(|| g(1, mine.2).map(|v| -v)).unwrap_or(0.0);
                        k.y += g(0, mine.3).or_else(|| g(2, mine.3).map(|v| -v)).unwrap_or(0.0);
                    }
                }
                Pos::Absolute | Pos::Fixed => {
                    let c = if ks.pos == Pos::Fixed { (0.0, 0.0, self.env.vw, self.env.vh) } else { mine };
                    let g = |i: usize| ks.inset[i].px(ks.size, Some(if i % 2 == 1 { c.2 } else { c.3 }), self.env);
                    let (t, r, bo, l) = (g(0), g(1), g(2), g(3));
                    let m: [f32; 4] = std::array::from_fn(|i| self.or0(&ks, &ks.m[i], c.2));
                    let rep = matches!(k.k, Kind::Image(_) | Kind::Control);
                    let fw = match (l, r) { (Some(l), Some(r)) if matches!(ks.w, Len::Auto) && !rep => { let mx = self.px(&ks, &ks.maxw, Some(c.2)).unwrap_or(f32::INFINITY); Some((c.2 - l - r - m[1] - m[3]).max(0.0).min(mx)) } _ => None };
                    let fh = match (t, bo) { (Some(t), Some(b)) if matches!(ks.h, Len::Auto) && !rep && !(ks.aspect.is_some() && !matches!(ks.w, Len::Auto)) => Some((c.3 - t - b - m[0] - m[2]).max(0.0)), _ => None };
                    self.item(k, c.2, Some(c.3), fw, fh);
                    let (ax, ay) = (matches!(ks.m[1], Len::Auto) && matches!(ks.m[3], Len::Auto), matches!(ks.m[0], Len::Auto) && matches!(ks.m[2], Len::Auto));
                    k.x = match (l, r) {
                        (Some(l), Some(r)) if ax => c.0 + l + (c.2 - l - r - k.w) / 2.0,
                        (Some(l), _) => c.0 + l + m[3],
                        (_, Some(r)) => c.0 + c.2 - r - k.w - m[1],
                        // Yeri verilmemiş öğe, esnek kutuda hizalamaya uyar
                        _ => k.x + m[3] + if flex { free(if s.column { side(ks.selfa) } else { s.justify }, w0 - k.w - m[1] - m[3]) } else { 0.0 },
                    };
                    k.y = match (t, bo) {
                        (Some(t), Some(b)) if ay => c.1 + t + (c.3 - t - b - k.h) / 2.0,
                        (Some(t), _) => c.1 + t + m[0],
                        (_, Some(b)) => c.1 + c.3 - b - k.h - m[2],
                        _ => k.y + m[0] + if flex { free(if s.column { s.justify } else { side(ks.selfa) }, h0 - k.h - m[0] - m[2]) } else { 0.0 },
                    };
                }
                Pos::Static => {}
            }
            let (x, y) = (k.x, k.y);
            self.place(k, (mine.0 - x, mine.1 - y, mine.2, mine.3));
        }
    }
}

struct Lines {
    y: f32,
    cur: Vec<Piece>,
    x: f32,
    brk: Option<usize>,
    open: Vec<(Arc<Style>, Id)>,
    first: bool,
    count: usize,
    keep: Vec<(Arc<Style>, Id)>,
    /// Sonraki satıra bırakılan float'lar
    wait: Vec<usize>,
}
impl Lines {
    fn push(&mut self, mut p: Piece) {
        p.x = self.x;
        self.x += p.w;
        self.cur.push(p);
    }
    /// Önceki satırdan devam eden satır içi kutular
    fn carry(&mut self, _: &Bx) -> Vec<(f32, Arc<Style>, Id, bool, usize)> {
        std::mem::take(&mut self.keep).into_iter().map(|(s, n)| (0.0, s, n, false, 0)).collect()
    }
}

pub enum Node {
    Text(String, Arc<Style>, Id),
    Br(Arc<Style>),
    Inline(Arc<Style>, Id, Vec<Node>),
    Box(Bx),
}
fn flat(n: Node, b: &mut Bx) {
    match n {
        Node::Text(t, s, n) => b.inl.push(Inl::Text(t, s, n)),
        Node::Br(s) => b.inl.push(Inl::Br(s)),
        Node::Inline(s, n, kids) => {
            b.inl.push(Inl::Open(s, n));
            kids.into_iter().for_each(|k| flat(k, b));
            b.inl.push(Inl::Close);
        }
        Node::Box(x) => {
            b.inl.push(Inl::Atom(b.kids.len()));
            b.kids.push(x);
        }
    }
}
pub fn option_value(d: &Dom, o: Id) -> String {
    d.attr(o, "value").map(String::from).unwrap_or_else(|| d.text(o).trim().to_string())
}
fn blockish(s: &Style) -> bool {
    !matches!(s.display, Display::Inline | Display::InlineBlock | Display::InlineFlex | Display::InlineGrid)
}
fn blockify(b: &mut Bx) {
    let d = match b.s.display {
        Display::Inline | Display::InlineBlock => Display::Block,
        Display::InlineFlex => Display::Flex,
        Display::InlineGrid => Display::Grid,
        d => d,
    };
    if d != b.s.display || b.s.float != 0 {
        let mut t = (*b.s).clone();
        (t.display, t.float) = (d, 0);
        b.s = Arc::new(t);
    }
}
fn offsets(v: &[f32], gap: f32) -> Vec<f32> {
    let mut out = vec![0.0];
    for x in v {
        out.push(out[out.len() - 1] + x + gap);
    }
    out
}
pub fn case(t: &str, k: u8, tr: bool) -> String {
    match k {
        // Türkçe sayfada i → İ
        1 if tr => t.replace('i', "İ").to_uppercase(),
        1 => t.to_uppercase(),
        // I → ı, İ → i
        2 if tr => t.replace('I', "ı").replace('İ', "i").to_lowercase(),
        2 => t.to_lowercase(),
        3 => {
            let up = |c: char| if tr && c == 'i' { 'İ' } else { c.to_uppercase().next().unwrap_or(c) };
            let mut p = ' ';
            t.chars().map(|c| { let r = if !p.is_alphanumeric() && !matches!(p, '\'' | '’') { up(c) } else { c }; p = c; r }).collect()
        }
        _ => t.into(),
    }
}
/// Listenin ilk numarası ve adımı (`<ol reversed>` geriye sayar)
fn numbering(d: &Dom, n: Id) -> (i32, i32) {
    let back = d.tag(n) == "ol" && d.attr(n, "reversed").is_some();
    let first = d.attr(n, "start").and_then(|s| s.trim().parse().ok());
    (first.unwrap_or_else(|| if back { d.elem_kids(n).filter(|k| d.tag(*k) == "li").count() as i32 } else { 1 }), if back { -1 } else { 1 })
}
/// Sayfanın en alt noktası (taşan içerik dahil)
fn extent(b: &Bx, y: f32) -> f32 {
    let y = y + b.y;
    let mut m = y + b.h;
    if b.s.pos == Pos::Fixed {
        return 0.0;
    }
    if !b.s.clip && !b.rolls() {
        for k in &b.kids {
            m = m.max(extent(k, y));
        }
    }
    m
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn list_numbers() {
        let of = |s: &str| {
            let d = crate::html::parse(s, false);
            numbering(&d, d.find("ol").unwrap())
        };
        assert_eq!(of("<ol><li>a<li>b</ol>"), (1, 1));
        assert_eq!(of("<ol start=5><li>a</ol>"), (5, 1));
        assert_eq!(of("<ol reversed><li>a<li>b<li>c<ol><li>x</ol></ol>"), (3, -1));
        assert_eq!(of("<ol reversed start=10><li>a</ol>"), (10, -1));
    }
    #[test]
    fn turkish_case() {
        assert_eq!(case("ışık istanbul", 1, true), "IŞIK İSTANBUL");
        assert_eq!(case("IŞIK İSTANBUL", 2, true), "ışık istanbul");
        assert_eq!(case("istanbul ılık iğde'nin izmir’in", 3, true), "İstanbul Ilık İğde'nin İzmir’in");
        assert_eq!((case("title", 1, false), case("TITLE", 2, false), case("in it", 3, false)), ("TITLE".into(), "title".into(), "In It".into()));
    }
}
