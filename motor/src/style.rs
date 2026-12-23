// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Hangi öğe nasıl görünecek: kuralların öncelik sırası, miras ve hesaplanmış değerler.
use crate::{
    css::*,
    dom::{Data, Dom, Id},
};
use std::{collections::HashMap, sync::Arc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Display { None, Block, Inline, InlineBlock, Flex, InlineFlex, Grid, InlineGrid, ListItem, Table, RowGroup, Row, Cell, Caption, Contents, FlowRoot }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pos { Static, Relative, Absolute, Fixed, Sticky }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align { Start, Center, End, Stretch, Between, Around, Evenly, Baseline, Auto }
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum White { Normal, Nowrap, Pre, PreWrap, PreLine }
#[derive(Debug, Clone, PartialEq)]
pub enum VAlign { Base, Top, Middle, Bottom, Sub, Super, Shift(Len) }
#[derive(Debug, Clone, PartialEq)]
pub enum LineH { Normal, Num(f32), Px(f32) }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Grad {
    pub angle: f32, pub stops: Vec<(Rgba, Option<Len>)>, pub radial: bool, pub conic: bool, pub repeat: bool,
    /// Dairesel geçişin ortası
    pub at: (Len, Len),
    pub circle: bool,
    /// closest-side, closest-corner, farthest-side, farthest-corner
    pub reach: u8,
    /// Açıkça verilen yarıçap(lar)
    pub ray: Option<(Len, Len)>,
}
const HALF: (Len, Len) = (Len::Pct(50.0), Len::Pct(50.0));
#[derive(Debug, Clone, PartialEq)]
pub enum BgSize { Auto, Cover, Contain, Fixed(Len, Len) }
#[derive(Debug, Clone, PartialEq)]
pub struct Shadow { pub x: f32, pub y: f32, pub blur: f32, pub spread: f32, pub color: Rgba, pub inset: bool }
#[derive(Debug, Clone, PartialEq)]
pub enum Track { Len(Len), MinMax(Len, Len) }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Tracks { pub list: Vec<Track>, /// repeat(auto-fill|auto-fit, …)
    pub auto: Option<Vec<Track>>, pub fit: bool }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Line { pub at: Option<i32>, pub span: i32, pub name: Option<String> }

#[derive(Debug, Clone)]
pub struct Style {
    // miras alınanlar
    pub color: Rgba,
    pub size: f32,
    pub family: Arc<str>,
    pub weight: u16,
    pub italic: bool,
    pub lh: LineH,
    pub align: Align,
    pub white: White,
    pub spacing: f32,
    pub upper: u8,
    pub list: Arc<str>,
    pub list_inside: bool,
    pub visible: bool,
    pub indent: f32,
    pub collapse: bool,
    pub bspace: f32,
    pub glow: Option<Arc<Vec<Shadow>>>,
    pub breaks: bool,
    pub vars: Arc<HashMap<Arc<str>, Arc<str>>>,
    // alınmayanlar
    pub display: Display,
    pub pos: Pos,
    pub float: i8,
    pub clear: u8,
    pub w: Len, pub h: Len, pub minw: Len, pub minh: Len, pub maxw: Len, pub maxh: Len,
    pub aspect: Option<f32>,
    pub m: [Len; 4],
    pub p: [Len; 4],
    pub bw: [f32; 4],
    pub bs: [bool; 4],
    /// 0 düz, 1 kesikli, 2 noktalı, 3 çift
    pub bk: [u8; 4],
    pub bc: [Option<Rgba>; 4],
    pub radius: [Len; 4],
    pub inset: [Len; 4],
    pub border_box: bool,
    pub bg: Rgba,
    pub bg_img: Option<Arc<str>>,
    /// Zemindeki geçişler, alttan üste; ikinci alan resmin üstünde mi
    pub grads: Option<Arc<Vec<(Arc<Grad>, bool)>>>,
    pub bg_size: BgSize,
    pub bg_pos: (Len, Len),
    pub bg_rep: (bool, bool),
    /// mask-image: (adres, boy, yer). Simge yazı tipleri yerine kullanılan tek renkli simgeler
    pub mask: Option<Arc<(Arc<str>, BgSize, (Len, Len))>>,
    /// Dış ve iç gölgeler; ilk yazılan en üsttedir
    pub shadow: Vec<Arc<Shadow>>,
    pub inner: Vec<Arc<Shadow>>,
    pub opacity: f32,
    pub clip: bool,
    /// overflow görünür değil
    pub scroll: bool,
    /// Yatay kaydırılan bir kutunun içinde: satırlar kesilmek yerine kırılır
    pub soft: bool,
    pub z: Option<i32>,
    pub valign: VAlign,
    pub deco: u8,
    pub deco_color: Option<Rgba>,
    pub shift: Option<(Len, Len)>,
    /// Döndürme, büyütme ve eğme (2x2)
    pub turn: Option<[f32; 4]>,
    pub turn_at: Option<Arc<(Len, Len)>>,
    /// Canlandırma: (adlar, sonda kalır mı, sonsuz mu)
    pub anim: (Option<Arc<str>>, bool, bool),
    pub ellipsis: bool,
    pub column: bool,
    pub reverse: bool,
    pub wrap: bool,
    pub grow: f32, pub shrink: f32, pub basis: Len,
    pub order: i32,
    pub justify: Align, pub items: Align, pub content: Align, pub selfa: Align, pub justify_items: Align, pub justify_self: Align,
    pub gap: (Len, Len),
    pub cols: Arc<Tracks>, pub rows: Arc<Tracks>, pub auto_rows: Option<Track>, pub auto_cols: Option<Track>,
    pub areas: Option<Arc<Vec<Vec<String>>>>,
    pub gc: (Line, Line), pub gr: (Line, Line),
    pub flow_col: bool,
    pub content_str: Option<Arc<str>>,
    pub fit: u8,
    pub multicol: u8,
    pub link: bool,
    /// color-scheme: 1 açık, 2 koyu destekli
    pub scheme: u8,
    /// SVG: dolgu, çizgi, yazı hizası
    pub svg: [Option<Arc<str>>; 3],
}

impl Style {
    pub fn root() -> Self {
        Style {
            color: BLACK, size: 16.0, family: "serif".into(), weight: 400, italic: false, lh: LineH::Normal, align: Align::Start, white: White::Normal, spacing: 0.0, upper: 0, list: "disc".into(), list_inside: false,
            visible: true, indent: 0.0, collapse: false, bspace: 0.0, glow: None, breaks: false, vars: Arc::default(),
            display: Display::Inline, pos: Pos::Static, float: 0, clear: 0, w: Len::Auto, h: Len::Auto, minw: Len::Auto, minh: Len::Auto, maxw: Len::Auto, maxh: Len::Auto, aspect: None,
            m: [ZERO; 4], p: [ZERO; 4], bw: [3.0; 4], bs: [false; 4], bk: [0; 4], bc: [None; 4], radius: [ZERO; 4], inset: [const { Len::Auto }; 4], border_box: false,
            bg: CLEAR, bg_img: None, grads: None, bg_size: BgSize::Auto, bg_pos: (ZERO, ZERO), bg_rep: (true, true), mask: None, shadow: vec![], inner: vec![], opacity: 1.0, clip: false, scroll: false, soft: false, z: None, valign: VAlign::Base, deco: 0, deco_color: None,
            shift: None, turn: None, turn_at: None, anim: (None, false, false), ellipsis: false, column: false, reverse: false, wrap: false, grow: 0.0, shrink: 1.0, basis: Len::Auto, order: 0,
            justify: Align::Auto, items: Align::Stretch, content: Align::Stretch, selfa: Align::Auto, justify_items: Align::Stretch, justify_self: Align::Auto, gap: (ZERO, ZERO),
            cols: Arc::default(), rows: Arc::default(), auto_rows: None, auto_cols: None, areas: None, gc: Default::default(), gr: Default::default(), flow_col: false, content_str: None, fit: 0, multicol: 0, link: false, scheme: 0, svg: [None, None, None],
        }
    }
    pub fn child(&self) -> Self {
        let r = Style::root();
        Style {
            color: self.color, size: self.size, family: self.family.clone(), weight: self.weight, italic: self.italic, lh: self.lh.clone(), align: self.align, white: self.white, spacing: self.spacing, upper: self.upper,
            list: self.list.clone(), list_inside: self.list_inside, visible: self.visible, indent: self.indent, collapse: self.collapse, bspace: self.bspace, glow: self.glow.clone(), breaks: self.breaks, vars: self.vars.clone(), link: self.link, svg: self.svg.clone(), soft: self.soft,
            ..r
        }
    }
    pub fn line_height(&self) -> f32 {
        match self.lh {
            LineH::Normal => self.size * 1.2,
            LineH::Num(n) => self.size * n,
            LineH::Px(p) => p,
        }
    }
    pub fn border(&self, i: usize) -> f32 {
        if self.bs[i] { self.bw[i] } else { 0.0 }
    }
}

pub struct Cascade {
    pub dark: bool,
    /// Betikler çalışıyor: <noscript> gizlenir
    pub scripts: bool,
    rules: Vec<(u8, u32, Rule)>,
    by_id: HashMap<String, Vec<u32>>,
    by_class: HashMap<String, Vec<u32>>,
    by_tag: HashMap<String, Vec<u32>>,
    any: Vec<u32>,
    ends: HashMap<String, Arc<Vec<Decl>>>,
    pub env: Env,
}

fn align(v: &str) -> Option<Align> {
    let v = v.trim_start_matches("safe ").trim_start_matches("unsafe ").trim_start_matches("first ");
    Some(match v {
        "center" | "-webkit-center" => Align::Center,
        "flex-start" | "start" | "left" | "self-start" => Align::Start,
        "flex-end" | "end" | "right" | "self-end" | "-webkit-right" => Align::End,
        "stretch" => Align::Stretch,
        "space-between" => Align::Between,
        "space-around" => Align::Around,
        "space-evenly" => Align::Evenly,
        "baseline" => Align::Baseline,
        "normal" | "auto" => Align::Auto,
        "justify" => Align::Start,
        _ => return None,
    })
}
/// 1-4 değerli kısa yazımı [üst, sağ, alt, sol] yapar.
fn four<T: Clone>(v: Vec<T>) -> Option<[T; 4]> {
    let g = |i: usize| v[i].clone();
    Some(match v.len() {
        1 => [g(0), g(0), g(0), g(0)],
        2 => [g(0), g(1), g(0), g(1)],
        3 => [g(0), g(1), g(2), g(1)],
        4 => [g(0), g(1), g(2), g(3)],
        _ => return None,
    })
}
fn is_style(w: &str) -> bool {
    matches!(w, "solid" | "dashed" | "dotted" | "double" | "groove" | "ridge" | "inset" | "outset")
}
fn line_kind(w: &str) -> u8 {
    match w { "dashed" => 1, "dotted" => 2, "double" => 3, _ => 0 }
}
fn track(s: &str) -> Option<Track> {
    if let Some(("minmax", a)) = func(s) {
        let v = commas(a);
        return Some(Track::MinMax(len(v.first()?)?, len(v.get(1)?)?));
    }
    if let Some(("fit-content", _)) = func(s) {
        return Some(Track::Len(Len::Auto));
    }
    len(s).map(Track::Len)
}
fn tracks(s: &str) -> Option<Tracks> {
    let mut t = Tracks::default();
    if s == "none" {
        return Some(t);
    }
    for w in words(s) {
        if w.starts_with('[') {
            continue;
        }
        if let Some(("repeat", a)) = func(w) {
            let (n, r) = a.split_once(',')?;
            let r: Vec<Track> = words(r).into_iter().filter(|w| !w.starts_with('[')).map(track).collect::<Option<_>>()?;
            match n.trim() {
                "auto-fill" | "auto-fit" => {
                    t.fit = n.trim() == "auto-fit";
                    t.auto = Some(r);
                }
                n => (0..n.parse::<usize>().ok()?.min(200)).for_each(|_| t.list.extend(r.iter().cloned())),
            }
        } else {
            t.list.push(track(w)?);
        }
    }
    t.list.truncate(500);
    Some(t)
}
fn line(s: &str) -> Line {
    let mut l = Line { at: None, span: 1, name: None };
    let w = words(s);
    if w.first() == Some(&"span") {
        l.span = w.get(1).and_then(|n| n.parse().ok()).unwrap_or(1).clamp(1, 500);
        l.at = Some(0);
    } else if let Some(n) = w.first().and_then(|n| n.parse::<i32>().ok()) {
        l.at = Some(n.clamp(-500, 500));
        l.span = 0;
    } else if let Some(n) = w.first().filter(|n| **n != "auto") {
        l.name = Some(n.trim_end_matches("-start").trim_end_matches("-end").into());
    }
    l
}
/// Açı, derece olarak
fn angle(s: &str) -> Option<f32> {
    [("deg", 1.0), ("grad", 0.9), ("rad", 180.0 / std::f32::consts::PI), ("turn", 360.0)].into_iter().find_map(|(u, k)| Some(s.strip_suffix(u)?.parse::<f32>().ok()? * k))
}
/// Yer bildirimi: `center`, `left 20%`, `top right`
fn spot(w: &[&str]) -> (Len, Len) {
    let (mut x, mut y) = (None, None);
    for w in w {
        match *w {
            "left" => x = Some(ZERO), "right" => x = Some(Len::Pct(100.0)), "top" => y = Some(ZERO), "bottom" => y = Some(Len::Pct(100.0)),
            w => { let l = if w == "center" { Some(Len::Pct(50.0)) } else { len(w) }; if x.is_none() { x = l } else if y.is_none() { y = l } }
        }
    }
    (x.unwrap_or(Len::Pct(50.0)), y.unwrap_or(Len::Pct(50.0)))
}
/// `transform` işlevlerini sırayla çarpar: (kayma, 2x2 dönüşüm). Üç boyutlu olanların düzlemdeki karşılığı alınır.
fn transform(v: &str) -> (Option<(Len, Len)>, Option<[f32; 4]>) {
    let (mut shift, mut m): (Option<(Len, Len)>, [f32; 4]) = (None, [1.0, 0.0, 0.0, 1.0]);
    // [a b c d]: x' = a·x + c·y, y' = b·x + d·y
    let mul = |p: [f32; 4], q: [f32; 4]| [p[0] * q[0] + p[2] * q[1], p[1] * q[0] + p[3] * q[1], p[0] * q[2] + p[2] * q[3], p[1] * q[2] + p[3] * q[3]];
    for f in words(v) {
        let Some((n, a)) = func(f) else { continue };
        let a = commas(a);
        let l = |i: usize| a.get(i).and_then(|x| len(x)).unwrap_or(ZERO);
        let num = |i: usize| a.get(i).and_then(|x| { let x = x.trim(); x.strip_suffix('%').map_or_else(|| x.parse().ok(), |p| p.parse::<f32>().ok().map(|p| p / 100.0)) });
        let ang = |i: usize| a.get(i).and_then(|x| angle(x.trim())).unwrap_or(0.0).to_radians();
        let mut go = |x: Len, y: Len| {
            let mix = |p: f32, q: f32| match (p, q) { (1.0, 0.0) => x.clone(), (0.0, 1.0) => y.clone(), _ => Len::Sum(vec![Len::Mul(p, Box::new(x.clone())), Len::Mul(q, Box::new(y.clone()))]) };
            let (dx, dy) = (mix(m[0], m[2]), mix(m[1], m[3]));
            shift = Some(match shift.take() { Some((a, b)) => (Len::Sum(vec![a, dx]), Len::Sum(vec![b, dy])), None => (dx, dy) });
        };
        match n.trim().to_ascii_lowercase().as_str() {
            "translate" | "translate3d" => go(l(0), l(1)),
            "translatex" => go(l(0), ZERO),
            "translatey" => go(ZERO, l(0)),
            "scale" | "scale3d" => { let x = num(0).unwrap_or(1.0); m = mul(m, [x, 0.0, 0.0, num(1).unwrap_or(x)]) }
            "scalex" => m = mul(m, [num(0).unwrap_or(1.0), 0.0, 0.0, 1.0]),
            "scaley" => m = mul(m, [1.0, 0.0, 0.0, num(0).unwrap_or(1.0)]),
            "rotate" | "rotatez" => { let (s, c) = ang(0).sin_cos(); m = mul(m, [c, s, -s, c]) }
            "rotatex" => m = mul(m, [1.0, 0.0, 0.0, ang(0).cos()]),
            "rotatey" => m = mul(m, [ang(0).cos(), 0.0, 0.0, 1.0]),
            "skew" => m = mul(m, [1.0, ang(1).tan(), ang(0).tan(), 1.0]),
            "skewx" => m = mul(m, [1.0, 0.0, ang(0).tan(), 1.0]),
            "skewy" => m = mul(m, [1.0, ang(0).tan(), 0.0, 1.0]),
            "matrix" => {
                go(Len::Px(num(4).unwrap_or(0.0)), Len::Px(num(5).unwrap_or(0.0)));
                m = mul(m, [num(0).unwrap_or(1.0), num(1).unwrap_or(0.0), num(2).unwrap_or(0.0), num(3).unwrap_or(1.0)]);
            }
            _ => {}
        }
    }
    let same = m.iter().zip([1.0, 0.0, 0.0, 1.0]).all(|(a, b)| (a - b).abs() < 1e-4);
    (shift, (!same && m.iter().all(|v| v.is_finite())).then_some(m))
}
fn gradient(s: &str) -> Option<Grad> {
    let (f, a) = func(s)?;
    let radial = f.contains("radial");
    let conic = f.contains("conic");
    if !(radial || conic || f.contains("linear")) {
        return None;
    }
    let p = commas(a);
    let mut g = Grad { angle: if conic { 0.0 } else { 180.0 }, stops: vec![], radial, conic, repeat: f.contains("repeating"), at: HALF, circle: false, reach: 3, ray: None };
    for (i, x) in p.iter().enumerate() {
        let w = words(x);
        if i == 0 && (radial || conic) {
            if let Some(k) = w.iter().position(|x| *x == "at") { g.at = spot(&w[k + 1..]) }
        }
        if i == 0 && radial && w.first().is_some_and(|c| color(c).is_none()) {
            let w: Vec<_> = w.iter().take_while(|x| **x != "at").collect();
            g.circle = w.iter().any(|x| **x == "circle");
            g.reach = w.iter().find_map(|x| ["closest-side", "closest-corner", "farthest-side", "farthest-corner"].iter().position(|y| y == *x)).unwrap_or(3) as u8;
            let l: Vec<Len> = w.iter().filter_map(|x| len(x)).collect();
            if let Some(a) = l.first() { g.ray = Some((a.clone(), l.get(1).unwrap_or(a).clone())); g.circle |= l.len() == 1 }
            continue;
        }
        if i == 0 && conic && matches!(w.first(), Some(&("from" | "at"))) {
            g.angle = w.iter().position(|x| *x == "from").and_then(|i| angle(w.get(i + 1)?)).unwrap_or(0.0);
            continue;
        }
        if i == 0 {
            if let Some(d) = w.first().and_then(|x| angle(x)) {
                g.angle = d;
                continue;
            }
            if let Some(t) = x.strip_prefix("to ") {
                let h = |k: &str| t.contains(k);
                g.angle = match (h("top"), h("right"), h("bottom"), h("left")) {
                    (true, true, ..) => 45.0,
                    (_, true, true, _) => 135.0,
                    (_, _, true, true) => 225.0,
                    (true, _, _, true) => 315.0,
                    (true, ..) => 0.0,
                    (_, true, ..) => 90.0,
                    (_, _, _, true) => 270.0,
                    _ => 180.0,
                };
                continue;
            }
        }
        if let Some(c) = w.first().and_then(|c| color(c)) {
            // Bir renk iki konum alabilir: `red 0 25%`
            let at: Vec<Len> = w.iter().skip(1).filter_map(|l| if conic { angle(l).map(|a| Len::Pct(a / 3.6)).or_else(|| len(l)) } else { len(l) }).take(2).collect();
            if at.is_empty() {
                g.stops.push((c, None));
            }
            g.stops.extend(at.into_iter().map(|l| (c, Some(l))));
        }
    }
    (g.stops.len() > 1).then_some(g)
}
fn counter(kind: &str, n: i32) -> String {
    let abc = |base: u8| {
        let (mut n, mut s) = (n, String::new());
        while n > 0 {
            s.insert(0, (base + ((n - 1) % 26) as u8) as char);
            n = (n - 1) / 26;
        }
        s
    };
    match kind {
        "lower-alpha" | "lower-latin" => abc(b'a'),
        "upper-alpha" | "upper-latin" => abc(b'A'),
        "lower-roman" | "upper-roman" => {
            let (mut n, mut s) = (n.clamp(0, 3999), String::new());
            for (v, r) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
                while n >= v {
                    s.push_str(r);
                    n -= v;
                }
            }
            if kind == "upper-roman" { s.to_uppercase() } else { s }
        }
        "decimal-leading-zero" => format!("{n:02}"),
        _ => n.to_string(),
    }
}
/// Liste işareti yazısı; daire ve kare için None (çizilir).
pub fn marker(kind: &str, n: i32) -> Option<String> {
    match kind {
        "disc" | "circle" | "square" => None,
        k if k.starts_with(['"', '\'']) => Some(unquote(k)),
        k => Some(counter(k, n) + "."),
    }
}
fn unquote(s: &str) -> String {
    let s = s.trim();
    let Some(q) = s.chars().next().filter(|c| matches!(c, '"' | '\'')) else { return String::new() };
    let body = s[1..].strip_suffix(q).unwrap_or(&s[1..]);
    let mut out = String::new();
    let mut it = body.chars().peekable();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let mut h = String::new();
        while h.len() < 6 && it.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
            h.push(it.next().unwrap());
        }
        if h.is_empty() {
            out.extend(it.next().filter(|c| *c != '\n'));
        } else {
            out.extend(u32::from_str_radix(&h, 16).ok().and_then(char::from_u32));
            it.next_if(|c| *c == ' ');
        }
    }
    out
}

impl Cascade {
    pub fn new(sheets: &[(u8, &Sheet)], env: Env) -> Self {
        let mut c = Self { rules: vec![], by_id: HashMap::new(), by_class: HashMap::new(), by_tag: HashMap::new(), any: vec![], env, dark: false, scripts: false, ends: HashMap::new() };
        for (origin, s) in sheets {
            c.ends.extend(s.ends.iter().map(|(k, v)| (k.clone(), v.clone())));
            for r in &s.rules {
                let i = c.rules.len() as u32;
                let k = &r.sel.parts[0].0;
                if let Some(id) = &k.id {
                    c.by_id.entry(id.clone()).or_default().push(i);
                } else if let Some(cl) = k.classes.first() {
                    c.by_class.entry(cl.clone()).or_default().push(i);
                } else if let Some(t) = &k.tag {
                    c.by_tag.entry(t.clone()).or_default().push(i);
                } else {
                    c.any.push(i);
                }
                c.rules.push((*origin, i, r.clone()));
            }
        }
        c
    }

    fn matched(&self, d: &Dom, n: Id) -> Vec<&(u8, u32, Rule)> {
        let mut v: Vec<u32> = self.any.clone();
        if let Some(l) = d.attr(n, "id").and_then(|i| self.by_id.get(i)) {
            v.extend(l);
        }
        for c in d.attr(n, "class").unwrap_or("").split_ascii_whitespace() {
            if let Some(l) = self.by_class.get(c) {
                v.extend(l);
            }
        }
        if let Some(l) = self.by_tag.get(d.tag(n)) {
            v.extend(l);
        }
        v.sort_unstable();
        v.dedup();
        let mut m: Vec<_> = v.into_iter().map(|i| &self.rules[i as usize]).filter(|r| r.2.sel.matches(d, n)).collect();
        m.sort_by_key(|r| (r.0, r.2.sel.spec, r.1));
        m
    }

    /// (öğenin stili, ::before, ::after)
    pub fn style(&self, d: &Dom, n: Id, parent: &Style) -> (Style, Option<Style>, Option<Style>) {
        let m = self.matched(d, n);
        let mut s = parent.child();
        s.link |= d.tag(n) == "a" && d.attr(n, "href").is_some();
        let inline = d.attr(n, "style").map(declarations).unwrap_or_default();
        let hints = hints(d, n);
        self.apply(&mut s, parent, &m, El::None, &hints, &inline);
        if self.scripts && d.tag(n) == "noscript" { s.display = Display::None }
        let pseudo = |el: El| {
            m.iter().any(|r| r.2.sel.el == el).then(|| {
                let mut p = s.child();
                self.apply(&mut p, &s, &m, el, &[], &[]);
                p
            }).filter(|p| p.content_str.is_some() && p.display != Display::None)
        };
        let (b, a) = (pseudo(El::Before), pseudo(El::After));
        (s, b, a)
    }

    /// `::placeholder` rengi
    pub fn hint(&self, d: &Dom, n: Id, s: &Style) -> Option<Rgba> {
        let m = self.matched(d, n);
        m.iter().any(|r| r.2.sel.el == El::Placeholder).then(|| { let mut p = s.child(); self.apply(&mut p, s, &m, El::Placeholder, &[], &[]); let c = p.color; Rgba(c.0, c.1, c.2, (c.3 as f32 * p.opacity) as u8) })
    }
    fn apply(&self, s: &mut Style, parent: &Style, m: &[&(u8, u32, Rule)], el: El, hints: &[Decl], inline: &[Decl]) {
        let ua = m.iter().filter(|r| r.0 == 0 && r.2.sel.el == el).flat_map(|r| r.2.decls.iter());
        let author = m.iter().filter(|r| r.0 > 0 && r.2.sel.el == el).flat_map(|r| r.2.decls.iter());
        let all: Vec<&Decl> = ua.chain(hints).chain(author).chain(inline).collect();
        // Önce değişkenler: sırası ne olursa olsun bütün bildirimler onları görür
        let mine: Vec<&&Decl> = all.iter().filter(|x| x.0.starts_with("--")).collect();
        if !mine.is_empty() {
            let mut v = (*s.vars).clone();
            for imp in [false, true] {
                for (k, val, _) in mine.iter().filter(|x| x.2 == imp) {
                    if v.len() < 5000 {
                        // Kendini içeren tanım üstteki değeri kullanır
                        v.insert(k.clone(), val.clone());
                    }
                }
            }
            s.vars = Arc::new(v);
        }
        let run = |s: &mut Style, only: Option<&str>, imp: bool, fixed: Option<f32>| {
            for (k, v, i) in &all {
                if *i != imp || k.starts_with("--") || only.is_none() && &**k == "font-size" || only.is_some_and(|o| o != &**k && !(o == "font-size" && &**k == "font")) {
                    continue;
                }
                if v.contains("var(") {
                    if let Some(v) = vars(v, &s.vars.clone(), 0) {
                        self.set(s, parent, k, v.trim());
                    }
                } else {
                    self.set(s, parent, k, v);
                }
                // İkinci geçişte boy artık bellidir; "font" kısaltması onu bozamaz
                if let (None, Some(z)) = (only, fixed) {
                    s.size = z;
                }
            }
        };
        // em birimleri yazı boyuna bağlı olduğundan boy en önce kesinleşir
        for imp in [false, true] {
            run(s, Some("font-size"), imp, None);
        }
        let size = s.size;
        for imp in [false, true] {
            run(s, None, imp, Some(size));
        }
        s.size = size;
        // Biten canlandırma son karesinde kalır; "belirerek gelen" bölümler böylece görünür
        if let (Some(names), true, false) = &s.anim.clone() {
            for d in names.split(',').filter_map(|n| self.ends.get(n.trim())).flat_map(|f| f.iter()) {
                match vars(&d.1, &s.vars.clone(), 0) { Some(v) => self.set(s, parent, &d.0, v.trim()), None => continue }
            }
        }
        if s.soft && s.white == White::Pre {
            s.white = White::PreWrap;
            s.breaks = true;
        }
        if s.float != 0 || matches!(s.pos, Pos::Absolute | Pos::Fixed) {
            s.display = match s.display {
                Display::Inline | Display::InlineBlock | Display::Row | Display::RowGroup | Display::Cell | Display::Caption => Display::Block,
                Display::InlineFlex => Display::Flex,
                Display::InlineGrid => Display::Grid,
                x => x,
            };
            if s.pos != Pos::Static && s.pos != Pos::Relative && s.pos != Pos::Sticky {
                s.float = 0;
            }
        }
    }

    fn set(&self, s: &mut Style, parent: &Style, k: &str, v0: &str) {
        let low;
        let picked;
        let v0 = if v0.contains("light-dark(") {
            // light-dark(açık, koyu): görünüme uyan değer yerine konur
            let mut t = v0.to_string();
            for _ in 0..8 {
                let Some(i) = t.find("light-dark(") else { break };
                let mut d = 0;
                let Some(e) = t[i..].char_indices().find(|(_, c)| { d += match c { '(' => 1, ')' => -1, _ => 0 }; *c == ')' && d == 0 }).map(|x| i + x.0) else { break };
                let p = commas(&t[i + 11..e]);
                let r = p.get(self.dark as usize).or(p.first()).unwrap_or(&"").to_string();
                t.replace_range(i..=e, &r);
            }
            picked = t;
            picked.as_str()
        } else { v0 };
        let v = if v0.bytes().any(|b| b.is_ascii_uppercase()) && !v0.contains(['"', '\'', '(']) { low = v0.to_ascii_lowercase(); low.as_str() } else { v0 };
        let e = self.env;
        let em = s.size;
        // Küçültülmüş CSS'te bitişik yazılan "a b""c d"1fr parçalarını ayır
        let spaced;
        let (v0, v) = if k.starts_with("grid-template") && v0.contains('"') {
            let mut q = false;
            spaced = v0.chars().fold(String::new(), |mut o, c| { if c == '"' { if !q { o.push(' ') } o.push(c); if q { o.push(' ') } q = !q } else { o.push(c) } o });
            (spaced.trim(), spaced.trim())
        } else { (v0, v) };
        let px = |x: &str| len(x).and_then(|l| l.px(em, None, e));
        if matches!(v, "inherit" | "initial" | "unset" | "revert" | "revert-layer") {
            let r = Style::root();
            let inh = matches!(k, "color" | "font-size" | "font-family" | "font-weight" | "font-style" | "line-height" | "text-align" | "white-space" | "letter-spacing" | "text-transform" | "list-style" | "list-style-type" | "visibility" | "font" | "text-indent" | "border-collapse" | "text-shadow");
            if v.starts_with("revert") {
                return;
            }
            let from = if v == "inherit" || (v == "unset" && inh) { parent } else { &r };
            macro_rules! cp { ($($n:literal => $($f:ident),+;)*) => { match k { $($n => { $(s.$f = from.$f.clone();)+ })* _ => {} } } }
            cp! {
                "color" => color; "font-size" => size; "font-family" => family; "font-weight" => weight; "font-style" => italic; "line-height" => lh; "text-align" => align; "white-space" => white;
                "letter-spacing" => spacing; "text-transform" => upper; "list-style" => list; "list-style-type" => list; "visibility" => visible; "font" => size, family, weight, italic, lh;
                "background" => bg, bg_img, grads; "background-color" => bg; "background-image" => bg_img, grads; "display" => display; "position" => pos; "width" => w; "height" => h; "min-width" => minw; "min-height" => minh;
                "max-width" => maxw; "max-height" => maxh; "margin" => m; "padding" => p; "border" => bs, bk, bw, bc; "border-radius" => radius; "border-color" => bc; "text-decoration" => deco; "float" => float; "overflow" => clip;
                "vertical-align" => valign; "opacity" => opacity; "box-shadow" => shadow, inner; "text-shadow" => glow; "z-index" => z; "text-indent" => indent; "border-collapse" => collapse; "box-sizing" => border_box; "transform" => shift, turn; "animation" => anim;
                "flex-wrap" => wrap; "flex-direction" => column, reverse; "justify-content" => justify; "align-items" => items; "align-content" => content; "align-self" => selfa; "gap" => gap; "flex-grow" => grow; "flex-shrink" => shrink; "flex-basis" => basis; "order" => order;
                "background-size" => bg_size; "background-position" => bg_pos; "background-repeat" => bg_rep; "object-fit" => fit; "aspect-ratio" => aspect; "grid-template-columns" => cols; "grid-template-rows" => rows; "text-overflow" => ellipsis; "border-width" => bw; "border-style" => bs, bk;
            }
            let at = |p: &str, t: &str| k.strip_prefix(p).and_then(|x| x.strip_suffix(t)).and_then(|x| ["top", "right", "bottom", "left"].iter().position(|y| *y == x));
            if let Some(i) = at("margin-", "") { s.m[i] = from.m[i].clone() }
            if let Some(i) = at("padding-", "") { s.p[i] = from.p[i].clone() }
            if let Some(i) = at("", "") { s.inset[i] = from.inset[i].clone() }
            if let Some(i) = at("border-", "-width") { s.bw[i] = from.bw[i] }
            if let Some(i) = at("border-", "-color") { s.bc[i] = from.bc[i] }
            if k == "all" {
                let (d, vars) = (s.display, s.vars.clone());
                *s = parent.child();
                s.display = d;
                s.vars = vars;
            }
            return;
        }
        let side = |x: &str| ["top", "right", "bottom", "left"].iter().position(|y| *y == x);
        macro_rules! l { ($f:expr) => { if let Some(x) = len(v) { $f = x } } }
        match k {
            "color" => if v == "currentcolor" { s.color = parent.color } else if let Some(c) = color(v) { s.color = c },
            "font-size" => {
                let r = parent.size;
                let n = match v {
                    "xx-small" => 9.0, "x-small" => 10.0, "small" => 13.0, "medium" => 16.0, "large" => 18.0, "x-large" => 24.0, "xx-large" => 32.0, "xxx-large" => 48.0,
                    "smaller" => r / 1.2, "larger" => r * 1.2,
                    _ => match len(v).and_then(|l| l.px(r, Some(r), e)) { Some(x) => x, None => return },
                };
                s.size = n.clamp(0.0, 400.0);
            }
            "font-family" => s.family = v0.into(),
            "font-weight" => s.weight = match v { "normal" => 400, "bold" => 700, "bolder" => (parent.weight + 300).min(900), "lighter" => 300, n => match n.parse::<f32>() { Ok(n) => n.clamp(1.0, 1000.0) as u16, _ => return } },
            "font-style" => s.italic = v.starts_with("italic") || v.starts_with("oblique"),
            "font" => {
                let w = words(v0);
                let Some(i) = w.iter().position(|x| x.starts_with(|c: char| c.is_ascii_digit() || c == '.') && !x.chars().all(|c| c.is_ascii_digit()) || x.starts_with("calc") || matches!(*x, "small" | "medium" | "large" | "x-large" | "smaller" | "larger")) else { return };
                (s.weight, s.italic, s.lh) = (400, false, LineH::Normal);
                for x in &w[..i] {
                    match *x { "italic" | "oblique" => s.italic = true, "bold" => s.weight = 700, "bolder" => s.weight = 700, n => if let Ok(n) = n.parse() { s.weight = n } }
                }
                let (a, b) = w[i].split_once('/').unwrap_or((w[i], ""));
                self.set(s, parent, "font-size", a);
                let mut j = i + 1;
                let mut lh = b.to_string();
                if lh.is_empty() && w.get(j) == Some(&"/") {
                    lh = w.get(j + 1).unwrap_or(&"").to_string();
                    j += 2;
                }
                if !lh.is_empty() {
                    self.set(s, parent, "line-height", &lh);
                }
                if j < w.len() {
                    s.family = w[j..].join(" ").into();
                }
            }
            "line-height" => s.lh = match v.parse::<f32>() { Ok(n) => LineH::Num(n.max(0.0)), _ if v == "normal" => LineH::Normal, _ => match len(v).and_then(|l| l.px(em, Some(em), e)) { Some(p) => LineH::Px(p.max(0.0)), None => return } },
            "text-align" if v == "justify" => s.align = Align::Between,
            "text-align" => if let Some(a) = align(v) { s.align = a },
            "white-space" | "white-space-collapse" | "text-wrap" | "text-wrap-mode" => s.white = match v { "nowrap" => White::Nowrap, "pre" => White::Pre, "pre-wrap" | "break-spaces" | "preserve" => White::PreWrap, "pre-line" => White::PreLine, "normal" | "wrap" | "balance" | "pretty" | "collapse" => White::Normal, _ => return },
            "overflow-wrap" | "word-wrap" | "word-break" => s.breaks = matches!(v, "break-word" | "anywhere" | "break-all"),
            "letter-spacing" => s.spacing = if v == "normal" { 0.0 } else { px(v).unwrap_or(0.0) },
            "text-transform" => s.upper = match v { "uppercase" => 1, "lowercase" => 2, "capitalize" => 3, _ => 0 },
            "text-indent" => s.indent = len(v).and_then(|l| l.px(em, Some(0.0), e)).unwrap_or(0.0),
            "list-style-type" => s.list = v0.into(),
            "list-style-position" => s.list_inside = v == "inside",
            "list-style" => for w in words(v0) {
                match w { "inside" => s.list_inside = true, "outside" => s.list_inside = false, w if w.starts_with("url(") => {} w => s.list = w.into() }
            },
            "visibility" => s.visible = v == "visible",
            "border-collapse" => s.collapse = v == "collapse",
            "text-shadow" => {
                let l: Vec<Shadow> = commas(v).into_iter().filter_map(|x| {
                    let w = words(x);
                    let n: Vec<f32> = w.iter().filter_map(|x| px(x)).collect();
                    let c = w.iter().find_map(|x| color(x)).unwrap_or(s.color);
                    (n.len() >= 2).then(|| Shadow { x: n[0], y: n[1], blur: n.get(2).copied().unwrap_or(0.0).clamp(0.0, 60.0), spread: 0.0, color: c, inset: false })
                }).take(8).collect();
                s.glow = (!l.is_empty()).then(|| Arc::new(l));
            }
            "border-spacing" => s.bspace = words(v).first().and_then(|x| px(x)).unwrap_or(0.0),
            "display" => s.display = match v {
                "none" => Display::None, "block" | "flow" | "-webkit-box" => Display::Block, "inline" => Display::Inline, "inline-block" => Display::InlineBlock, "flex" | "-webkit-flex" | "block flex" => Display::Flex,
                "inline-flex" => Display::InlineFlex, "grid" => Display::Grid, "inline-grid" => Display::InlineGrid, "list-item" => Display::ListItem, "table" => Display::Table, "inline-table" => Display::InlineBlock,
                "table-row-group" | "table-header-group" | "table-footer-group" => Display::RowGroup, "table-row" => Display::Row, "table-cell" => Display::Cell, "table-caption" => Display::Caption, "contents" => Display::Contents, "flow-root" => Display::FlowRoot,
                "ruby" => Display::Inline, "table-column" | "table-column-group" => Display::None,
                _ => return,
            },
            "position" => s.pos = match v { "static" => Pos::Static, "relative" => Pos::Relative, "absolute" => Pos::Absolute, "fixed" => Pos::Fixed, "sticky" | "-webkit-sticky" => Pos::Sticky, _ => return },
            "float" => s.float = match v { "left" | "inline-start" => -1, "right" | "inline-end" => 1, _ => 0 },
            "clear" => s.clear = match v { "left" => 1, "right" => 2, "both" => 3, _ => 0 },
            "width" | "inline-size" => l!(s.w),
            "height" | "block-size" => l!(s.h),
            "min-width" | "min-inline-size" => l!(s.minw),
            "min-height" | "min-block-size" => l!(s.minh),
            "max-width" | "max-inline-size" => l!(s.maxw),
            "max-height" | "max-block-size" => l!(s.maxh),
            "aspect-ratio" => s.aspect = { let p: Vec<f32> = v.split('/').filter_map(|x| x.trim().trim_start_matches("auto").trim().parse().ok()).collect(); match p[..] { [a, b] if a > 0.0 && b > 0.0 => Some(a / b), [a] if a > 0.0 => Some(a), _ => None } },
            "margin" => if let Some(x) = words(v).into_iter().map(len).collect::<Option<Vec<_>>>().and_then(four) { s.m = x },
            "padding" => if let Some(x) = words(v).into_iter().map(len).collect::<Option<Vec<_>>>().and_then(four) { s.p = x },
            "inset" => if let Some(x) = words(v).into_iter().map(len).collect::<Option<Vec<_>>>().and_then(four) { s.inset = x },
            "margin-inline" | "margin-block" | "padding-inline" | "padding-block" | "inset-inline" | "inset-block" => {
                let x: Vec<_> = words(v).into_iter().filter_map(len).collect();
                if let Some(a) = x.first() {
                    let b = x.get(1).unwrap_or(a).clone();
                    let t = if k.starts_with('m') { &mut s.m } else if k.starts_with('p') { &mut s.p } else { &mut s.inset };
                    let (i, j) = if k.ends_with("inline") { (3, 1) } else { (0, 2) };
                    (t[i], t[j]) = (a.clone(), b);
                }
            }
            "margin-inline-start" => l!(s.m[3]), "margin-inline-end" => l!(s.m[1]), "margin-block-start" => l!(s.m[0]), "margin-block-end" => l!(s.m[2]),
            "padding-inline-start" => l!(s.p[3]), "padding-inline-end" => l!(s.p[1]), "padding-block-start" => l!(s.p[0]), "padding-block-end" => l!(s.p[2]),
            "top" => l!(s.inset[0]), "right" => l!(s.inset[1]), "bottom" => l!(s.inset[2]), "left" => l!(s.inset[3]),
            "border" | "border-top" | "border-right" | "border-bottom" | "border-left" | "border-block" | "border-inline" | "border-inline-start" | "border-inline-end" | "border-block-start" | "border-block-end" => {
                let which: &[usize] = match k { "border" => &[0, 1, 2, 3], "border-top" | "border-block-start" => &[0], "border-right" | "border-inline-end" => &[1], "border-bottom" | "border-block-end" => &[2], "border-left" | "border-inline-start" => &[3], "border-block" => &[0, 2], _ => &[1, 3] };
                let (mut w, mut st, mut kd, mut c) = (3.0, false, 0, None);
                for x in words(v) {
                    if is_style(x) { (st, kd) = (true, line_kind(x)) } else if matches!(x, "none" | "hidden") { st = false } else if let Some(y) = color(x) { c = Some(y) } else if let Some(y) = px(x) { w = y }
                }
                for i in which {
                    (s.bw[*i], s.bs[*i], s.bk[*i], s.bc[*i]) = (w.max(0.0), st, kd, c);
                }
            }
            "border-width" => if let Some(x) = words(v).into_iter().map(px).collect::<Option<Vec<_>>>().and_then(four) { s.bw = x },
            "border-style" => if let Some(x) = four(words(v).into_iter().map(is_style).collect()) { s.bs = x; s.bk = four(words(v).into_iter().map(line_kind).collect()).unwrap_or_default() },
            "border-color" => if let Some(x) = four(words(v).into_iter().map(color).collect()) { s.bc = x },
            "border-radius" => if let Some(x) = words(v.split('/').next().unwrap_or("")).into_iter().map(len).collect::<Option<Vec<_>>>().and_then(four) { s.radius = x },
            "border-top-left-radius" => l!(s.radius[0]), "border-top-right-radius" => l!(s.radius[1]), "border-bottom-right-radius" => l!(s.radius[2]), "border-bottom-left-radius" => l!(s.radius[3]),
            _ if k.starts_with("border-") && k.matches('-').count() == 2 => {
                let mut p = k.split('-').skip(1);
                if let (Some(i), Some(w)) = (p.next().and_then(side), p.next()) {
                    match w { "width" => if let Some(x) = px(v) { s.bw[i] = x.max(0.0) }, "style" => (s.bs[i], s.bk[i]) = (is_style(v), line_kind(v)), "color" => s.bc[i] = color(v), _ => {} }
                }
            }
            _ if k.starts_with("margin-") => if let Some(i) = side(&k[7..]) { l!(s.m[i]) },
            _ if k.starts_with("padding-") => if let Some(i) = side(&k[8..]) { l!(s.p[i]) },
            "box-sizing" | "-moz-box-sizing" | "-webkit-box-sizing" => s.border_box = v == "border-box",
            "background-color" => if v == "currentcolor" { s.bg = s.color } else if let Some(c) = color(v) { s.bg = c },
            "background" | "background-image" => {
                let full = k == "background";
                if full {
                    (s.bg, s.bg_size, s.bg_pos, s.bg_rep) = (CLEAR, BgSize::Auto, (ZERO, ZERO), (true, true));
                }
                (s.bg_img, s.grads) = (None, None);
                let mut layers = vec![];
                for lay in commas(v0).into_iter().rev() {
                    let (mut pos, mut size, mut dim) = (vec![], false, vec![]);
                    for w in split(&lay.replace('/', " / ").replace(" /  / ", "//").replace(": /  / ", "://"), char::is_whitespace) {
                        let lw = w.to_ascii_lowercase();
                        if lw.starts_with("url(") {
                            let u = url_of(&lay[lay.to_ascii_lowercase().find("url(").unwrap_or(0)..].split_inclusive(')').next().map(|x| x.to_string()).unwrap_or_default());
                            s.bg_img = Some(u.into());
                            layers.iter_mut().for_each(|l: &mut (Arc<Grad>, bool)| l.1 = false);
                        } else if lw.contains("gradient(") {
                            if layers.len() < 16 { layers.extend(gradient(&lw).map(|g| (Arc::new(g), s.bg_img.is_some()))) }
                        } else if lw == "/" {
                            size = true;
                        } else if size && dim.len() < 2 && (len(&lw).is_some() || matches!(lw.as_str(), "auto" | "cover" | "contain")) {
                            dim.push(lw);
                        } else if matches!(lw.as_str(), "no-repeat" | "repeat" | "repeat-x" | "repeat-y") {
                            self.set(s, parent, "background-repeat", &lw);
                        } else if let Some(c) = color(&lw) {
                            s.bg = c;
                        } else if len(&lw).is_some() && lw != "none" || matches!(lw.as_str(), "center" | "top" | "left" | "right" | "bottom") {
                            pos.push(lw);
                        }
                    }
                    if !pos.is_empty() {
                        self.set(s, parent, "background-position", &pos.join(" "));
                    }
                    if !dim.is_empty() {
                        self.set(s, parent, "background-size", &dim.join(" "));
                    }
                }
                if !layers.is_empty() { s.grads = Some(Arc::new(layers)) }
            }
            "mask" | "mask-image" | "mask-size" | "mask-position" | "-webkit-mask" | "-webkit-mask-image" | "-webkit-mask-size" | "-webkit-mask-position" => {
                // Zeminle aynı söz dizimi: geçici bir stile yazdırılıp oradan alınır
                let mut x = Style::root();
                x.size = s.size;
                if let Some(m) = &s.mask { (x.bg_img, x.bg_size, x.bg_pos) = ((!m.0.is_empty()).then(|| m.0.clone()), m.1.clone(), m.2.clone()) }
                let k = k.trim_start_matches("-webkit-").replace("mask", "background");
                self.set(&mut x, parent, &k, v0);
                s.mask = Some(Arc::new((x.bg_img.unwrap_or_default(), x.bg_size, x.bg_pos)));
            }
            "background-repeat" => s.bg_rep = match words(v).first().copied().unwrap_or("") { "no-repeat" => (false, false), "repeat-x" => (true, false), "repeat-y" => (false, true), _ => (true, true) },
            "background-size" => s.bg_size = match commas(v).first().copied().unwrap_or("") { "cover" => BgSize::Cover, "contain" => BgSize::Contain, x => { let w = words(x); match w.first().and_then(|a| len(a)) { Some(a) => BgSize::Fixed(a, w.get(1).and_then(|b| len(b)).unwrap_or(Len::Auto)), None => return } } },
            "background-position" if { let w = words(commas(v).first().copied().unwrap_or("")); w.len() >= 3 } => {
                // "right 12px center": kenardan uzaklık
                let w = words(commas(v)[0]);
                let mut it = w.iter().peekable();
                while let Some(k) = it.next() {
                    let off = it.peek().and_then(|x| len(x));
                    let far = Len::Sum(vec![Len::Pct(100.0), Len::Mul(-1.0, Box::new(off.clone().unwrap_or(ZERO)))]);
                    match *k {
                        "left" => s.bg_pos.0 = off.clone().unwrap_or(ZERO),
                        "right" => s.bg_pos.0 = far,
                        "top" => s.bg_pos.1 = off.clone().unwrap_or(ZERO),
                        "bottom" => s.bg_pos.1 = far,
                        "center" => { if w[0] == "left" || w[0] == "right" { s.bg_pos.1 = Len::Pct(50.0) } else { s.bg_pos.0 = Len::Pct(50.0) } continue }
                        _ => continue,
                    }
                    if off.is_some() { it.next(); }
                }
            }
            "background-position" => {
                let (mut x, mut y) = (None, None);
                for w in words(commas(v).first().unwrap_or(&"")) {
                    match w {
                        "left" => x = Some(ZERO), "right" => x = Some(Len::Pct(100.0)), "top" => y = Some(ZERO), "bottom" => y = Some(Len::Pct(100.0)),
                        w => { let l = if w == "center" { Some(Len::Pct(50.0)) } else { len(w) }; if x.is_none() { x = l } else if y.is_none() { y = l } }
                    }
                }
                s.bg_pos = (x.unwrap_or(Len::Pct(50.0)), y.unwrap_or(Len::Pct(50.0)));
            }
            "box-shadow" => {
                let one = |inset: bool| commas(v).into_iter().filter(|x| x.contains("inset") == inset).take(8).filter_map(|x| {
                    let w = words(x);
                    let n: Vec<f32> = w.iter().filter_map(|x| px(x)).collect();
                    let c = w.iter().find_map(|x| color(x)).unwrap_or(s.color);
                    (n.len() >= 2 && c.3 > 0).then(|| Arc::new(Shadow { x: n[0], y: n[1], blur: n.get(2).copied().unwrap_or(0.0).clamp(0.0, 80.0), spread: n.get(3).copied().unwrap_or(0.0), color: c, inset }))
                }).collect();
                (s.shadow, s.inner) = (one(false), one(true));
            }
            "opacity" => s.opacity = v.strip_suffix('%').map_or_else(|| v.parse().ok(), |p| p.parse::<f32>().ok().map(|p| p / 100.0)).unwrap_or(1.0f32).clamp(0.0, 1.0),
            "overflow" | "overflow-x" | "overflow-y" if { s.scroll = !matches!(v, "visible" | "unset"); if k != "overflow-y" && v.split(' ').any(|x| matches!(x, "auto" | "scroll")) { s.soft = true } false } => {}
            "overflow" | "overflow-x" | "overflow-y" => if matches!(v, "hidden" | "clip") { s.clip = true } else if k == "overflow" { s.clip = v.split(' ').any(|x| x == "hidden") },
            "clip" => if v0.contains("rect(0") || v0.contains("rect(1px") { s.clip = true },
            "z-index" => s.z = v.parse().ok(),
            "vertical-align" => s.valign = match v { "baseline" => VAlign::Base, "top" | "text-top" => VAlign::Top, "middle" => VAlign::Middle, "bottom" | "text-bottom" => VAlign::Bottom, "sub" => VAlign::Sub, "super" => VAlign::Super, _ => match len(v) { Some(l) => VAlign::Shift(l), None => return } },
            "text-decoration" | "text-decoration-line" => {
                (s.deco, s.deco_color) = (0, None);
                for w in words(v) {
                    match w { "underline" => s.deco |= 1, "line-through" => s.deco |= 2, "overline" => s.deco |= 4, w => if let Some(c) = color(w) { s.deco_color = Some(c) } }
                }
            }
            "text-decoration-color" => s.deco_color = color(v),
            "text-overflow" => s.ellipsis = v == "ellipsis",
            "translate" => {
                let w: Vec<_> = words(v).into_iter().filter_map(len).collect();
                s.shift = w.first().map(|a| (a.clone(), w.get(1).cloned().unwrap_or(ZERO)));
            }
            "transform" | "-webkit-transform" => (s.shift, s.turn) = transform(v0),
            "rotate" | "scale" => (_, s.turn) = transform(&format!("{k}({})", words(v).join(","))),
            "transform-origin" | "-webkit-transform-origin" => s.turn_at = Some(Arc::new(spot(&words(v)))),
            "animation" | "-webkit-animation" => {
                let all = commas(v0);
                let has = |n: &[&str]| all.iter().any(|a| words(a).iter().any(|w| n.contains(w)));
                let names: Vec<&str> = all.iter().flat_map(|a| words(a)).filter(|w| self.ends.contains_key(*w)).collect();
                s.anim = ((!names.is_empty()).then(|| names.join(",").into()), has(&["forwards", "both"]), has(&["infinite"]));
            }
            "animation-name" | "-webkit-animation-name" => s.anim.0 = (v0 != "none").then(|| v0.into()),
            "animation-fill-mode" | "-webkit-animation-fill-mode" => s.anim.1 = v.contains("forwards") || v.contains("both"),
            "animation-iteration-count" => s.anim.2 = v.contains("infinite"),
            "flex-direction" => (s.column, s.reverse) = (v.starts_with("column"), v.ends_with("reverse")),
            "flex-wrap" => s.wrap = v.starts_with("wrap"),
            "flex-flow" => for w in words(v) { self.set(s, parent, if w.contains("wrap") { "flex-wrap" } else { "flex-direction" }, w) },
            "flex" => {
                if v == "none" { (s.grow, s.shrink, s.basis) = (0.0, 0.0, Len::Auto); return }
                if v == "auto" { (s.grow, s.shrink, s.basis) = (1.0, 1.0, Len::Auto); return }
                let (mut n, mut b) = (vec![], None);
                for w in words(v) {
                    match w.parse::<f32>() { Ok(x) if n.len() < 2 => n.push(x), _ => b = len(w).or(if w == "content" { Some(Len::Auto) } else { None }) }
                }
                (s.grow, s.shrink, s.basis) = (n.first().copied().unwrap_or(1.0).max(0.0), n.get(1).copied().unwrap_or(1.0).max(0.0), b.unwrap_or(ZERO));
            }
            "flex-grow" => s.grow = v.parse::<f32>().unwrap_or(0.0).max(0.0),
            "flex-shrink" => s.shrink = v.parse::<f32>().unwrap_or(1.0).max(0.0),
            "flex-basis" => l!(s.basis),
            "order" => s.order = v.parse().unwrap_or(0),
            "justify-content" => if let Some(a) = align(v) { s.justify = a },
            "align-items" => if let Some(a) = align(v) { s.items = if a == Align::Auto { Align::Stretch } else { a } },
            "align-content" => if let Some(a) = align(v) { s.content = if a == Align::Auto { Align::Stretch } else { a } },
            "align-self" => if let Some(a) = align(v) { s.selfa = a },
            "justify-items" => if let Some(a) = align(v) { s.justify_items = if a == Align::Auto { Align::Stretch } else { a } },
            "justify-self" => if let Some(a) = align(v) { s.justify_self = a },
            "place-items" => { let w = words(v); if let Some(a) = w.first().and_then(|x| align(x)) { s.items = a; s.justify_items = w.get(1).and_then(|x| align(x)).unwrap_or(a) } }
            "place-content" => { let w = words(v); if let Some(a) = w.first().and_then(|x| align(x)) { s.content = a; s.justify = w.get(1).and_then(|x| align(x)).unwrap_or(a) } }
            "gap" | "grid-gap" => { let w: Vec<_> = words(v).into_iter().filter_map(len).collect(); if let Some(a) = w.first() { s.gap = (a.clone(), w.get(1).unwrap_or(a).clone()) } }
            "row-gap" | "grid-row-gap" => l!(s.gap.0),
            "column-gap" | "grid-column-gap" => l!(s.gap.1),
            "grid-template-columns" => if let Some(t) = tracks(v) { s.cols = Arc::new(t) },
            "grid-template-rows" => if let Some(t) = tracks(v) { s.rows = Arc::new(t) },
            "grid-auto-rows" => s.auto_rows = words(v).first().and_then(|x| track(x)),
            "grid-auto-columns" => s.auto_cols = words(v).first().and_then(|x| track(x)),
            "grid-auto-flow" => s.flow_col = v.starts_with("column"),
            "grid-template-areas" => s.areas = areas(v0),
            "grid-template" => {
                if let Some(a) = areas(v0) {
                    s.areas = Some(a);
                    // "a b" 40px "c d" 1fr / 1fr 2fr
                    let (rows, cols) = split(v0, |c| c == '/').split_first().map(|(a, b)| (a.to_string(), b.join(""))).unwrap_or_default();
                    let mut t = vec![];
                    for w in words(&rows) {
                        if w.starts_with(['"', '\'']) { t.push(Track::Len(Len::Auto)) } else if let (Some(x), Some(l)) = (track(w), t.last_mut()) { *l = x }
                    }
                    s.rows = Arc::new(Tracks { list: t, ..Default::default() });
                    if let Some(t) = tracks(&cols) { s.cols = Arc::new(t) }
                } else if let [r, c] = split(v, |c| c == '/')[..] {
                    if let (Some(r), Some(c)) = (tracks(r), tracks(c)) { (s.rows, s.cols) = (Arc::new(r), Arc::new(c)) }
                }
            }
            "grid-area" => {
                let p: Vec<Line> = v0.split('/').map(|x| line(x.trim())).collect();
                let g = |i: usize, j: usize| p.get(i).or_else(|| p.get(j).filter(|l| l.name.is_some())).cloned().unwrap_or(Line { at: None, span: 1, name: None });
                (s.gr.0, s.gc.0, s.gr.1, s.gc.1) = (g(0, 0), g(1, 0), g(2, 0), g(3, 1));
                if p.len() == 1 { s.gc.1 = g(9, 0) }
            }
            "grid-column" | "grid-row" => {
                let p: Vec<Line> = v0.split('/').map(|x| line(x.trim())).collect();
                let a = p[0].clone();
                let b = p.get(1).cloned().unwrap_or(if a.name.is_some() { a.clone() } else { Line { at: None, span: 1, name: None } });
                if k == "grid-column" { s.gc = (a, b) } else { s.gr = (a, b) }
            }
            "grid-column-start" => s.gc.0 = line(v0), "grid-column-end" => s.gc.1 = line(v0), "grid-row-start" => s.gr.0 = line(v0), "grid-row-end" => s.gr.1 = line(v0),
            "content" => {
                let mut t = String::new();
                let mut any = false;
                for w in words(v0) {
                    if w.starts_with(['"', '\'']) { t += &unquote(w); any = true } else if w.starts_with("url(") { any = true } else if w == "open-quote" { t.push('“'); any = true } else if w == "close-quote" { t.push('”'); any = true }
                }
                s.content_str = any.then(|| t.into());
            }
            "fill" => s.svg[0] = Some(v0.into()), "stroke" => s.svg[1] = Some(v0.into()), "text-anchor" => s.svg[2] = Some(v0.into()),
            "color-scheme" => s.scheme = v.contains("light") as u8 | (v.contains("dark") as u8) << 1,
            "object-fit" => s.fit = match v { "contain" => 1, "cover" => 2, "none" => 3, "scale-down" => 1, _ => 0 },
            "column-count" | "columns" => s.multicol = words(v).iter().find_map(|x| x.parse().ok()).unwrap_or(0),
            _ => {}
        }
    }
}

fn areas(v: &str) -> Option<Arc<Vec<Vec<String>>>> {
    let r: Vec<Vec<String>> = words(v).into_iter().filter(|w| w.starts_with(['"', '\''])).map(|w| w.trim_matches(['"', '\'']).split_ascii_whitespace().map(String::from).collect()).collect();
    (!r.is_empty()).then(|| Arc::new(r))
}

/// HTML'in eski görünüm öznitelikleri (`width=`, `bgcolor=` …)
fn hints(d: &Dom, n: Id) -> Vec<Decl> {
    let Data::Elem { tag, attrs } = &d.nodes[n].data else { return vec![] };
    let mut out: Vec<Decl> = vec![];
    let mut put = |k: &str, v: String| out.push((k.into(), v.into(), false));
    let size = |v: &str| { let v = v.trim(); if v.ends_with('%') || len(v).is_some_and(|l| matches!(l, Len::U(..))) { v.to_string() } else { format!("{}px", v.trim_end_matches("px").split(|c: char| !(c.is_ascii_digit() || c == '.')).next().unwrap_or("")) } };
    let t = tag.as_str();
    let cellish = matches!(t, "td" | "th");
    if cellish {
        if let Some(tb) = d.up(n, |d, x| d.tag(x) == "table") {
            if let Some(p) = d.attr(tb, "cellpadding") {
                put("padding", size(p));
            }
            if d.attr(tb, "border").is_some_and(|b| b != "0") {
                put("border", "1px solid gray".into());
            }
        }
    }
    for (k, v) in attrs {
        match k.as_str() {
            "width" if matches!(t, "table" | "td" | "th" | "img" | "video" | "canvas" | "iframe" | "hr" | "svg" | "embed" | "object" | "col") => put("width", size(v)),
            "height" if matches!(t, "table" | "td" | "th" | "tr" | "img" | "video" | "canvas" | "iframe" | "svg" | "embed" | "object") => put("height", size(v)),
            "bgcolor" => put("background-color", if v.starts_with('#') || color(v).is_some() { v.clone() } else { format!("#{v}") }),
            "background" if t == "body" || t == "table" || cellish => put("background-image", format!("url(\"{}\")", v.replace('"', ""))),
            "text" if t == "body" => put("color", v.clone()),
            "color" if t == "font" => put("color", if v.starts_with('#') || color(v).is_some() { v.clone() } else { format!("#{v}") }),
            "face" if t == "font" => put("font-family", v.clone()),
            "size" if t == "font" => put("font-size", match v.trim() { "1" => "10px", "2" => "13px", "3" => "16px", "4" => "18px", "5" => "24px", "6" => "32px", "7" => "48px", "+1" => "larger", "-1" => "smaller", _ => "medium" }.into()),
            "align" => match (t, v.to_ascii_lowercase().as_str()) {
                ("img" | "table" | "iframe", x @ ("left" | "right")) => put("float", x.into()),
                ("table" | "hr", "center") => { put("margin-left", "auto".into()); put("margin-right", "auto".into()) }
                ("img", x) => put("vertical-align", x.into()),
                ("table" | "hr", _) => {}
                (_, x) => put("text-align", x.into()),
            },
            "valign" => put("vertical-align", v.to_ascii_lowercase()),
            "nowrap" if cellish => put("white-space", "nowrap".into()),
            "cellspacing" if t == "table" => put("border-spacing", size(v)),
            "border" if t == "table" && v != "0" => put("border", format!("{} solid gray", size(if v.is_empty() { "1" } else { v }))),
            "border" if t == "img" => put("border", format!("{} solid", size(v))),
            "hspace" => { put("margin-left", size(v)); put("margin-right", size(v)) }
            "vspace" => { put("margin-top", size(v)); put("margin-bottom", size(v)) }
            "type" if matches!(t, "ol" | "li") => put("list-style-type", match v.as_str() { "a" => "lower-alpha", "A" => "upper-alpha", "i" => "lower-roman", "I" => "upper-roman", _ => "decimal" }.into()),
            "cols" if t == "textarea" => put("width", format!("{}ch", v.parse::<f32>().unwrap_or(20.0) * 1.2 + 2.0)),
            "rows" if t == "textarea" => put("height", format!("{}em", v.parse::<f32>().unwrap_or(2.0) * 1.2 + 0.6)),
            "size" if t == "input" => put("width", format!("{}ch", v.parse::<f32>().unwrap_or(20.0).clamp(1.0, 300.0) * 1.1 + 1.5)),
            _ => {}
        }
    }
    out
}

/// getComputedStyle: betiklerin en çok sorduğu özellikler
pub fn text(s: &Style, k: &str, size: Option<(f32, f32)>, env: Env) -> Option<String> {
    let px = |v: f32| { let v = (v * 1000.0).round() / 1000.0; format!("{v}px") };
    let col = |c: Rgba| if c.3 == 255 { format!("rgb({}, {}, {})", c.0, c.1, c.2) } else { format!("rgba({}, {}, {}, {})", c.0, c.1, c.2, (c.3 as f32 / 2.55).round() / 100.0) };
    let base = size.map(|z| z.0);
    let len = |l: &Len, auto: &str| l.px(s.size, base, env).map_or(auto.to_string(), px);
    let al = |a: Align| match a { Align::Center => "center", Align::End => "flex-end", Align::Stretch => "stretch", Align::Between => "space-between", Align::Around => "space-around", Align::Evenly => "space-evenly", Align::Baseline => "baseline", Align::Start => "flex-start", Align::Auto => "normal" };
    if k.starts_with("--") { return Some(s.vars.get(k).map_or(String::new(), |v| v.trim().to_string())) }
    let side = |p: &str| ["top", "right", "bottom", "left"].iter().position(|x| p == *x);
    if let Some(i) = k.strip_prefix("margin-").and_then(side) { return Some(len(&s.m[i], "0px")) }
    if let Some(i) = k.strip_prefix("padding-").and_then(side) { return Some(len(&s.p[i], "0px")) }
    if let Some(i) = k.strip_prefix("border-").and_then(|k| k.strip_suffix("-width")).and_then(side) { return Some(px(s.border(i))) }
    if let Some(i) = k.strip_prefix("border-").and_then(|k| k.strip_suffix("-color")).and_then(side) { return Some(col(s.bc[i].unwrap_or(s.color))) }
    if let Some(i) = side(k) { return Some(len(&s.inset[i], "auto")) }
    Some(match k {
        "display" => match s.display { Display::None => "none", Display::Block => "block", Display::Inline => "inline", Display::InlineBlock => "inline-block", Display::Flex => "flex", Display::InlineFlex => "inline-flex", Display::Grid => "grid", Display::InlineGrid => "inline-grid", Display::ListItem => "list-item", Display::Table => "table", Display::RowGroup => "table-row-group", Display::Row => "table-row", Display::Cell => "table-cell", Display::Caption => "table-caption", Display::Contents => "contents", Display::FlowRoot => "flow-root" }.into(),
        "position" => match s.pos { Pos::Static => "static", Pos::Relative => "relative", Pos::Absolute => "absolute", Pos::Fixed => "fixed", Pos::Sticky => "sticky" }.into(),
        "visibility" => if s.visible { "visible" } else { "hidden" }.into(),
        "opacity" => format!("{}", (s.opacity * 1000.0).round() / 1000.0),
        "color" => col(s.color),
        "background-color" => col(s.bg),
        "background-image" => s.bg_img.as_ref().map_or("none".into(), |u| format!("url(\"{u}\")")),
        "font-size" => px(s.size),
        "font-family" => s.family.to_string(),
        "font-weight" => s.weight.to_string(),
        "font-style" => if s.italic { "italic" } else { "normal" }.into(),
        "line-height" => if matches!(s.lh, LineH::Normal) { "normal".into() } else { px(s.line_height()) },
        "text-align" => match s.align { Align::Center => "center", Align::End => "right", Align::Between => "justify", _ => "start" }.into(),
        "width" | "height" | "inline-size" | "block-size" => {
            let i = matches!(k, "height" | "block-size") as usize;
            match size {
                Some(z) if s.display != Display::Inline => {
                    let e = |a: usize, b: usize| s.border(a) + s.border(b) + [a, b].iter().map(|x| s.p[*x].px(s.size, base, env).unwrap_or(0.0)).sum::<f32>();
                    px(([z.0, z.1][i] - if s.border_box { 0.0 } else if i == 0 { e(1, 3) } else { e(0, 2) }).max(0.0))
                }
                _ => len(if i == 0 { &s.w } else { &s.h }, "auto"),
            }
        }
        "min-width" => len(&s.minw, "0px"), "min-height" => len(&s.minh, "0px"), "max-width" => len(&s.maxw, "none"), "max-height" => len(&s.maxh, "none"),
        "z-index" => s.z.map_or("auto".into(), |z| z.to_string()),
        "float" | "css-float" => match s.float { 0 => "none", x if x < 0 => "left", _ => "right" }.into(),
        "overflow" | "overflow-x" | "overflow-y" => if s.scroll { "auto" } else if s.clip { "hidden" } else { "visible" }.into(),
        "box-sizing" => if s.border_box { "border-box" } else { "content-box" }.into(),
        "flex-direction" => if s.column { "column" } else { "row" }.into(),
        "justify-content" => al(s.justify).into(), "align-items" => al(s.items).into(),
        "gap" | "column-gap" => len(&s.gap.1, "normal"), "row-gap" => len(&s.gap.0, "normal"),
        "content" => s.content_str.as_ref().map_or("none".into(), |c| format!("\"{c}\"")),
        "transform" if s.shift.is_none() && s.turn.is_none() => "none".into(),
        "transform" => {
            let (m, (x, y)) = (s.turn.unwrap_or([1.0, 0.0, 0.0, 1.0]), s.shift.clone().unwrap_or((ZERO, ZERO)));
            format!("matrix({}, {}, {}, {}, {}, {})", m[0], m[1], m[2], m[3], x.px(s.size, base, env).unwrap_or(0.0), y.px(s.size, size.map(|z| z.1), env).unwrap_or(0.0))
        }
        "transition-duration" | "transition-delay" | "animation-duration" | "animation-delay" => "0s".into(),
        "animation-name" | "filter" | "clip-path" | "will-change" => "none".into(),
        "pointer-events" | "cursor" => "auto".into(),
        "direction" => "ltr".into(),
        _ => return None,
    })
}

pub fn ua() -> Sheet {
    let mut s = Sheet::default();
    sheet(include_str!("../assets/ua.css"), Media { w: 1000.0, h: 700.0, dark: false }, &mut s);
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    fn of(html: &str, css: &str, id: &str) -> Style {
        let d = crate::html::parse(html, false);
        let env = Env { rem: 16.0, vw: 1000.0, vh: 700.0 };
        let mut a = Sheet::default();
        sheet(css, Media { w: 1000.0, h: 700.0, dark: false }, &mut a);
        let c = Cascade::new(&[(0, &ua()), (1, &a)], env);
        fn go(c: &Cascade, d: &Dom, n: Id, p: &Style, id: &str) -> Option<Style> {
            let s = if d.is_elem(n) { c.style(d, n, p).0 } else { p.clone() };
            if d.attr(n, "id") == Some(id) { return Some(s) }
            d.nodes[n].kids.iter().find_map(|k| go(c, d, *k, &s, id))
        }
        go(&c, &d, 0, &Style::root(), id).unwrap()
    }
    #[test]
    fn gradient_angles() {
        for (s, a) in [("45deg", 45.0), ("0.25turn", 90.0), ("200grad", 180.0), ("3.14159265rad", 180.0), ("90deg in oklab", 90.0), ("to left", 270.0)] {
            let g = gradient(&format!("linear-gradient({s}, red, blue)")).unwrap();
            assert!((g.angle - a).abs() < 0.01 && g.stops.len() == 2, "{s}: {}", g.angle);
        }
    }
    #[test]
    fn gradient_stops() {
        let g = gradient("repeating-linear-gradient(45deg, red 0 10px, blue 10px 20px)").unwrap();
        assert_eq!((g.repeat, g.stops.len(), g.stops[1].1.clone()), (true, 4, Some(Len::Px(10.0))));
        let g = gradient("conic-gradient(from 90deg at 50% 50%, red 0 90deg, blue 50%)").unwrap();
        assert_eq!((g.conic, g.angle, g.stops.len(), g.stops[1].1.clone()), (true, 90.0, 3, Some(Len::Pct(25.0))));
        assert_eq!(gradient("linear-gradient(red, blue)").unwrap().stops[0].1, None);
    }
    #[test]
    fn transforms() {
        let e = Env { rem: 16.0, vw: 0.0, vh: 0.0 };
        let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3);
        assert!(near(transform("rotate(90deg)").1.unwrap(), [0.0, 1.0, -1.0, 0.0]));
        assert!(near(transform("scale(2, 50%) rotate(0)").1.unwrap(), [2.0, 0.0, 0.0, 0.5]));
        assert_eq!(transform("translateX(-50%)"), (Some((Len::Pct(-50.0), ZERO)), None));
        // Önce büyütülürse kayma da büyür
        let (s, m) = transform("scale(2) translate(10px, 5px)");
        let s = s.unwrap();
        assert!(near(m.unwrap(), [2.0, 0.0, 0.0, 2.0]) && s.0.px(16.0, None, e) == Some(20.0) && s.1.px(16.0, None, e) == Some(10.0));
        assert_eq!((transform("none"), transform("rotate(360deg)").1), ((None, None), None));
        assert_eq!(of("<p id=x>", "p{transform:rotate(9deg);transform:inherit}", "x").turn, None);
    }
    #[test]
    fn layers() {
        let s = of("<p id=x>", "p{background:linear-gradient(red,blue),url(a.png),linear-gradient(blue,red);box-shadow:0 1px red,0 2px blue,inset 0 0 3px red;text-align:justify}", "x");
        assert_eq!(s.grads.unwrap().iter().map(|g| g.1).collect::<Vec<_>>(), [false, true]);
        assert_eq!((s.bg_img.as_deref(), s.shadow.len(), s.inner.len(), s.align), (Some("a.png"), 2, 1, Align::Between));
        let g = gradient("radial-gradient(circle at top right, red, blue 70%)").unwrap();
        assert_eq!((g.at, g.circle, g.reach, g.stops.len()), ((Len::Pct(100.0), ZERO), true, 3, 2));
        assert_eq!(gradient("radial-gradient(red, blue)").unwrap().stops.len(), 2);
    }
    #[test]
    fn last_frames() {
        let k = "@keyframes in{from{opacity:0}to{opacity:1;transform:none}} p{opacity:0;transform:scale(2);";
        let op = |r: &str| { let s = of("<p id=x>", &format!("{k}{r}}}"), "x"); (s.opacity, s.turn.is_none()) };
        assert_eq!(op("animation:in 1s ease forwards"), (1.0, true));
        assert_eq!(op("animation-name:in;animation-fill-mode:both"), (1.0, true));
        assert_eq!(op("animation:in 1s"), (0.0, false));
        assert_eq!(op("animation:in 1s infinite both"), (0.0, false));
    }
    #[test]
    fn quotes() {
        let d = crate::html::parse("<q>a</q>", false);
        let c = Cascade::new(&[(0, &ua())], Env { rem: 16.0, vw: 1000.0, vh: 700.0 });
        let (_, b, a) = c.style(&d, d.find("q").unwrap(), &Style::root());
        assert_eq!((b.unwrap().content_str.as_deref(), a.unwrap().content_str.as_deref()), (Some("“"), Some("”")));
    }
    #[test]
    fn border_kinds() {
        let s = of("<div id=x>", "div{border:2px dashed red;border-left:4px double;border-bottom-style:dotted}", "x");
        assert_eq!((s.bk, s.bs), ([1, 1, 2, 3], [true; 4]));
        assert_eq!(of("<div id=x>", "div{border-style:dotted solid}", "x").bk, [2, 0, 2, 0]);
        assert_eq!(of("<div id=x>", "div{border:1px dashed;border:1px solid}", "x").bk, [0; 4]);
    }
    #[test]
    fn cascade() {
        let s = of("<div class=a style='color:blue'><p id=x class=b>", ".b{color:red!important;margin:1px 2px} p.b{color:green;margin-left:3em;font-size:2em} #x{color:black} div p{padding:var(--k,4px)}", "x");
        assert_eq!((s.color, s.size, s.m[3].clone(), s.m[1].clone(), s.p[0].clone()), (Rgba(255, 0, 0, 255), 32.0, Len::U(3.0, Unit::Em), Len::Px(2.0), Len::Px(4.0)));
        let s = of("<h1 id=x>", "html{font-size:10px} h1{border:solid red;font:italic bold 2em/1.5 'Segoe UI',sans-serif;background:#eee url( a.png ) no-repeat center/cover}", "x");
        assert_eq!((s.size, s.weight, s.italic, s.lh, s.bs[0], s.bw[0], s.bg, s.bg_size.clone(), s.bg_rep), (20.0, 700, true, LineH::Num(1.5), true, 3.0, Rgba(238, 238, 238, 255), BgSize::Cover, (false, false)));
        assert_eq!(s.bg_img.as_deref(), Some("a.png"));
        let s = of("<div id=x>", ":root{--c:#123456;--p:calc(var(--q)*2);--q:5px} div{color:var(--c);width:var(--p);display:grid;grid-template-columns:repeat(2,1fr) minmax(0,3fr);flex:1;grid-area:2/1/3/span 2}", "x");
        assert_eq!((s.color, s.cols.list.len(), s.grow, s.basis.clone()), (Rgba(0x12, 0x34, 0x56, 255), 3, 1.0, ZERO));
        assert_eq!(s.w.px(16.0, None, Env { rem: 16.0, vw: 0.0, vh: 0.0 }), Some(10.0));
        assert_eq!((s.gr.0.at, s.gc.1.span), (Some(2), 2));
        assert_eq!(of("<div style='background:url(https://a.com/b.png?x=1) 10px 0'><b id=x>", "", "x").weight, 700);
        assert_eq!(of("<div id=x style='background:url(https://a.com/b.png?x=1) 10px 0'>", "", "x").bg_img.as_deref(), Some("https://a.com/b.png?x=1"));
        assert_eq!(marker("lower-roman", 14).as_deref(), Some("xiv."));
        assert_eq!(of("<a href=x><span id=x>", "a{color:red} span{color:inherit;background:linear-gradient(to right,red,blue 80%)}", "x").grads.as_ref().unwrap()[0].0.stops.len(), 2);
    }
}
