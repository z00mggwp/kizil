// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! CSS okuyucu: kurallar, seçiciler, ortam sorguları ve değerler.
use crate::dom::{Dom, Id};
use std::{collections::HashMap, sync::Arc};

// ---- değerler ----

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub u8);
pub const CLEAR: Rgba = Rgba(0, 0, 0, 0);
pub const BLACK: Rgba = Rgba(0, 0, 0, 255);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Unit { Em, Rem, Vw, Vh, Vmin, Vmax, Ch }

#[derive(Debug, Clone, PartialEq, Default)]
pub enum Len {
    #[default]
    Auto,
    Px(f32),
    Pct(f32),
    U(f32, Unit),
    Sum(Vec<Len>),
    Mul(f32, Box<Len>),
    Min(Vec<Len>),
    Max(Vec<Len>),
    MinC,
    MaxC,
    Fit,
    Fr(f32),
}
pub const ZERO: Len = Len::Px(0.0);

/// Uzunlukları piksele çevirmek için gereken ortam
#[derive(Clone, Copy, Debug)]
pub struct Env { pub rem: f32, pub vw: f32, pub vh: f32 }

impl Len {
    /// None: auto ya da yüzdenin dayanağı belli değil
    pub fn px(&self, em: f32, base: Option<f32>, e: Env) -> Option<f32> {
        let f = |l: &Len| l.px(em, base, e);
        Some(match self {
            Len::Px(v) => *v,
            Len::Pct(p) => base? * p / 100.0,
            Len::U(v, u) => v * match u {
                Unit::Em => em,
                Unit::Rem => e.rem,
                Unit::Ch => em * 0.5,
                Unit::Vw => e.vw / 100.0,
                Unit::Vh => e.vh / 100.0,
                Unit::Vmin => e.vw.min(e.vh) / 100.0,
                Unit::Vmax => e.vw.max(e.vh) / 100.0,
            },
            Len::Sum(v) => v.iter().map(f).sum::<Option<f32>>()?,
            Len::Mul(k, l) => k * f(l)?,
            Len::Min(v) => v.iter().map(f).collect::<Option<Vec<_>>>()?.into_iter().fold(f32::INFINITY, f32::min),
            Len::Max(v) => v.iter().map(f).collect::<Option<Vec<_>>>()?.into_iter().fold(f32::NEG_INFINITY, f32::max),
            _ => return None,
        })
    }
}

/// Üst düzey boşluk/virgülden böler; parantez ve tırnak içine girmez.
pub fn split(s: &str, sep: impl Fn(char) -> bool) -> Vec<&str> {
    let (mut out, mut depth, mut q, mut start) = (vec![], 0i32, None, 0);
    for (i, c) in s.char_indices() {
        match (q, c) {
            (Some(x), c) if c == x => q = None,
            (Some(_), _) => {}
            (None, '"' | '\'') => q = Some(c),
            (None, '(' | '[') => depth += 1,
            (None, ')' | ']') => depth -= 1,
            (None, c) if depth <= 0 && sep(c) => {
                out.push(s[start..i].trim());
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    out.push(s[start..].trim());
    out.retain(|x| !x.is_empty());
    out
}
pub fn words(s: &str) -> Vec<&str> {
    split(s, char::is_whitespace)
}
pub fn commas(s: &str) -> Vec<&str> {
    split(s, |c| c == ',')
}
/// `ad(içerik)` → (ad, içerik)
pub fn func(s: &str) -> Option<(&str, &str)> {
    let i = s.find('(')?;
    Some((&s[..i], s[i + 1..].strip_suffix(')')?))
}

pub fn len(s: &str) -> Option<Len> {
    let s = s.trim();
    let low = s.to_ascii_lowercase();
    match low.as_str() {
        "auto" | "none" => return Some(Len::Auto),
        "0" => return Some(ZERO),
        "min-content" => return Some(Len::MinC),
        "max-content" => return Some(Len::MaxC),
        "fit-content" => return Some(Len::Fit),
        "thin" => return Some(Len::Px(1.0)),
        "medium" => return Some(Len::Px(3.0)),
        "thick" => return Some(Len::Px(5.0)),
        _ => {}
    }
    if let Some((f, a)) = func(&low) {
        let all = || commas(a).into_iter().map(|x| calc(x, 0).map(|v| v.0)).collect::<Option<Vec<_>>>();
        return match f {
            "calc" | "-webkit-calc" => calc(a, 0).map(|v| v.0),
            "min" => Some(Len::Min(all()?)),
            "max" => Some(Len::Max(all()?)),
            "clamp" => {
                let v = all()?;
                (v.len() == 3).then(|| Len::Max(vec![v[0].clone(), Len::Min(vec![v[1].clone(), v[2].clone()])]))
            }
            "fit-content" => Some(Len::Fit),
            "env" => Some(ZERO),
            _ => None,
        };
    }
    let i = low.find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | '+')))?;
    // "1e3px" gibi yazımlar nadirdir, desteklenmez
    let v: f32 = low[..i].parse().ok().filter(|v: &f32| v.is_finite())?;
    Some(match &low[i..] {
        "px" => Len::Px(v),
        "%" => Len::Pct(v),
        "em" => Len::U(v, Unit::Em),
        "rem" => Len::U(v, Unit::Rem),
        "vw" | "svw" | "dvw" | "lvw" | "vi" => Len::U(v, Unit::Vw),
        "vh" | "svh" | "dvh" | "lvh" | "vb" => Len::U(v, Unit::Vh),
        "vmin" => Len::U(v, Unit::Vmin),
        "vmax" => Len::U(v, Unit::Vmax),
        "ch" | "ex" | "ic" => Len::U(v, Unit::Ch),
        "lh" | "rlh" => Len::U(v * 1.4, Unit::Em),
        "pt" => Len::Px(v * 4.0 / 3.0),
        "pc" => Len::Px(v * 16.0),
        "in" => Len::Px(v * 96.0),
        "cm" => Len::Px(v * 37.795),
        "mm" => Len::Px(v * 3.7795),
        "fr" => Len::Fr(v),
        _ => return None,
    })
}

/// (uzunluk, birimsiz mi). Birimsiz sayı Px içinde taşınır.
fn calc(s: &str, depth: u32) -> Option<(Len, bool)> {
    if depth > 24 {
        return None;
    }
    let s = s.trim();
    // + ve - iki yanında boşluk ister; en sağdakinden böl
    let (mut d, mut add, mut mul) = (0, None, None);
    let b = s.as_bytes();
    for i in 0..b.len() {
        match b[i] {
            b'(' => d += 1,
            b')' => d -= 1,
            b'+' | b'-' if d == 0 && i > 0 && b[i - 1] == b' ' && b.get(i + 1) == Some(&b' ') => add = Some(i),
            b'*' | b'/' if d == 0 => mul = Some(i),
            _ => {}
        }
    }
    if let Some(i) = add {
        let (l, r) = (calc(&s[..i], depth + 1)?, calc(&s[i + 1..], depth + 1)?);
        let k = if b[i] == b'-' { -1.0 } else { 1.0 };
        return Some(match (l, r) {
            ((Len::Px(x), n), (Len::Px(y), m)) if n == m => (Len::Px(x + k * y), n),
            (l, r) => (Len::Sum(vec![l.0, if k < 0.0 { Len::Mul(-1.0, Box::new(r.0)) } else { r.0 }]), false),
        });
    }
    if let Some(i) = mul {
        let (l, r) = (calc(&s[..i], depth + 1)?, calc(&s[i + 1..], depth + 1)?);
        let (k, x, n) = match (l, r, b[i]) {
            ((Len::Px(a), true), (Len::Px(c), true), b'/') if c != 0.0 => return Some((Len::Px(a / c), true)),
            (x, (Len::Px(k), true), b'/') if k != 0.0 => (1.0 / k, x.0, x.1),
            (x, (Len::Px(k), true), b'*') => (k, x.0, x.1),
            ((Len::Px(k), true), x, b'*') => (k, x.0, x.1),
            _ => return None,
        };
        return Some((if let Len::Px(v) = x { Len::Px(v * k) } else { Len::Mul(k, Box::new(x)) }, n));
    }
    if let Some(x) = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        return calc(x, depth + 1);
    }
    if let Ok(v) = s.parse::<f32>() {
        return Some((Len::Px(v), true));
    }
    len(s).map(|l| (l, false))
}

fn to_lab(c: Rgba) -> [f32; 3] {
    let l = |v: u8| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } };
    let (r, g, b) = (l(c.0), l(c.1), l(c.2));
    let x = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let y = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let z = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [0.210_454_26 * x + 0.793_617_8 * y - 0.004_072_047 * z, 1.977_998_5 * x - 2.428_592_2 * y + 0.450_593_7 * z, 0.025_904_037 * x + 0.782_771_77 * y - 0.808_675_77 * z]
}
fn from_lab([l, a, b]: [f32; 3], al: u8) -> Rgba {
    let (x, y, z) = (l + 0.396_337_78 * a + 0.215_803_76 * b, l - 0.105_561_346 * a - 0.063_854_17 * b, l - 0.089_484_18 * a - 1.291_485_5 * b);
    let (x, y, z) = (x * x * x, y * y * y, z * z * z);
    let g = |v: f32| ((if v <= 0.003_130_8 { 12.92 * v } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }).clamp(0.0, 1.0) * 255.0).round() as u8;
    Rgba(g(4.076_741_7 * x - 3.307_711_6 * y + 0.230_969_94 * z), g(-1.268_438 * x + 2.609_757_4 * y - 0.341_319_4 * z), g(-0.004_196_086_3 * x - 0.703_418_6 * y + 1.707_614_7 * z), al)
}
/// color-mix(in uzay, renk1 %, renk2 %)
fn blend(a: &str) -> Option<Rgba> {
    let v = commas(a);
    let [space, x, y] = v[..] else { return None };
    let part = |s: &str| -> Option<(Rgba, Option<f32>)> {
        let w = words(s);
        let p = w.iter().find_map(|w| w.strip_suffix('%')?.parse::<f32>().ok());
        Some((w.iter().find_map(|w| color(w))?, p.map(|p| (p / 100.0).clamp(0.0, 1.0))))
    };
    let ((c1, p1), (c2, p2)) = (part(x)?, part(y)?);
    let (p, q) = match (p1, p2) { (Some(a), Some(b)) => (a, b), (Some(a), None) => (a, 1.0 - a), (None, Some(b)) => (1.0 - b, b), _ => (0.5, 0.5) };
    let sum = p + q;
    if sum <= 0.0 {
        return None;
    }
    let (p, q, less) = (p / sum, q / sum, sum.min(1.0));
    let (a1, a2) = (c1.3 as f32 / 255.0 * p, c2.3 as f32 / 255.0 * q);
    let al = a1 + a2;
    if al <= 0.0 {
        return Some(CLEAR);
    }
    let out = (al * less * 255.0).round() as u8;
    // Saydamlık payı kadar ağırlık: saydam renkle karışım rengi kirletmez
    if space.contains("ok") {
        let (l, m) = (to_lab(c1), to_lab(c2));
        return Some(from_lab(std::array::from_fn(|i| (l[i] * a1 + m[i] * a2) / al), out));
    }
    let g = |x: u8, y: u8| ((x as f32 * a1 + y as f32 * a2) / al).round() as u8;
    Some(Rgba(g(c1.0, c2.0), g(c1.1, c2.1), g(c1.2, c2.2), out))
}
pub fn color(s: &str) -> Option<Rgba> {
    let s = s.trim().to_ascii_lowercase();
    if let Some(h) = s.strip_prefix('#') {
        if !h.is_ascii() {
            return None;
        }
        let d: Vec<u8> = h.chars().map(|c| c.to_digit(16).map(|d| d as u8)).collect::<Option<_>>()?;
        return Some(match d.len() {
            3 | 4 => Rgba(d[0] * 17, d[1] * 17, d[2] * 17, d.get(3).map_or(255, |a| a * 17)),
            6 | 8 => Rgba(d[0] * 16 + d[1], d[2] * 16 + d[3], d[4] * 16 + d[5], if d.len() == 8 { d[6] * 16 + d[7] } else { 255 }),
            _ => return None,
        });
    }
    if let Some((f, a)) = func(&s) {
        if f == "color-mix" {
            return blend(a);
        }
        if f == "light-dark" {
            return color(commas(a).first()?);
        }
        // Göreli renk: "from <renk> l c h / .5"
        let rel;
        let a = match a.strip_prefix("from ") {
            Some(r) if f.starts_with("ok") || f.starts_with("rgb") => {
                let w = words(r);
                let c = color(w.first()?)?;
                let l = to_lab(c);
                let v = |t: &str| match (t, f) {
                    ("l", _) => l[0], ("a", "oklab") => l[1], ("b", "oklab") => l[2], ("c", _) => l[1].hypot(l[2]), ("h", _) => l[2].atan2(l[1]).to_degrees(),
                    ("r", _) => c.0 as f32, ("g", _) => c.1 as f32, ("b", _) => c.2 as f32, ("alpha", _) => c.3 as f32 / 255.0, _ => f32::NAN,
                };
                rel = w[1..].iter().map(|t| { let x = v(t); if x.is_nan() { t.to_string() } else { x.to_string() } }).collect::<Vec<_>>().join(" ");
                rel.as_str()
            }
            _ => a,
        };
        let a = a.replace(['/', ','], " ");
        let p = words(&a);
        let num = |i: usize, full: f32| -> Option<f32> {
            let x = p.get(i)?;
            match x.strip_suffix('%') {
                Some(v) => v.parse::<f32>().ok().map(|v| v / 100.0 * full),
                None if *x == "none" => Some(0.0),
                None => x.trim_end_matches("deg").parse().ok(),
            }
        };
        let al = if p.len() > 3 { (num(3, 1.0)? * 255.0).round() as u8 } else { 255 };
        return match f {
            "rgb" | "rgba" => Some(Rgba(num(0, 255.0)?.round() as u8, num(1, 255.0)?.round() as u8, num(2, 255.0)?.round() as u8, al)),
            "hsl" | "hsla" => {
                let (h, s, l) = (num(0, 360.0)?.rem_euclid(360.0) / 30.0, num(1, 1.0)?, num(2, 1.0)?);
                let (s, l) = (if s > 1.0 { s / 100.0 } else { s }, if l > 1.0 { l / 100.0 } else { l });
                let a = s * l.min(1.0 - l);
                let c = |n: f32| {
                    let k = (n + h) % 12.0;
                    ((l - a * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)) * 255.0).round() as u8
                };
                Some(Rgba(c(0.0), c(8.0), c(4.0), al))
            }
            "oklch" | "oklab" => {
                let l = num(0, 1.0)?;
                let (a, b) = if f == "oklab" { (num(1, 0.4)?, num(2, 0.4)?) } else { let (c, h) = (num(1, 0.4)?, num(2, 360.0)?.to_radians()); (c * h.cos(), c * h.sin()) };
                Some(from_lab([l, a, b], al))
            }
            _ => None,
        };
    }
    if s == "transparent" {
        return Some(CLEAR);
    }
    const N: &str = "black 000000 silver c0c0c0 gray 808080 grey 808080 white ffffff maroon 800000 red ff0000 purple 800080 fuchsia ff00ff magenta ff00ff green 008000 lime 00ff00 olive 808000 yellow ffff00 navy 000080 blue 0000ff teal 008080 aqua 00ffff cyan 00ffff orange ffa500 aliceblue f0f8ff antiquewhite faebd7 aquamarine 7fffd4 azure f0ffff beige f5f5dc bisque ffe4c4 blanchedalmond ffebcd blueviolet 8a2be2 brown a52a2a burlywood deb887 cadetblue 5f9ea0 chartreuse 7fff00 chocolate d2691e coral ff7f50 cornflowerblue 6495ed cornsilk fff8dc crimson dc143c darkblue 00008b darkcyan 008b8b darkgoldenrod b8860b darkgray a9a9a9 darkgrey a9a9a9 darkgreen 006400 darkkhaki bdb76b darkmagenta 8b008b darkolivegreen 556b2f darkorange ff8c00 darkorchid 9932cc darkred 8b0000 darksalmon e9967a darkseagreen 8fbc8f darkslateblue 483d8b darkslategray 2f4f4f darkslategrey 2f4f4f darkturquoise 00ced1 darkviolet 9400d3 deeppink ff1493 deepskyblue 00bfff dimgray 696969 dimgrey 696969 dodgerblue 1e90ff firebrick b22222 floralwhite fffaf0 forestgreen 228b22 gainsboro dcdcdc ghostwhite f8f8ff gold ffd700 goldenrod daa520 greenyellow adff2f honeydew f0fff0 hotpink ff69b4 indianred cd5c5c indigo 4b0082 ivory fffff0 khaki f0e68c lavender e6e6fa lavenderblush fff0f5 lawngreen 7cfc00 lemonchiffon fffacd lightblue add8e6 lightcoral f08080 lightcyan e0ffff lightgray d3d3d3 lightgrey d3d3d3 lightgreen 90ee90 lightpink ffb6c1 lightsalmon ffa07a lightseagreen 20b2aa lightskyblue 87cefa lightslategray 778899 lightsteelblue b0c4de lightyellow ffffe0 limegreen 32cd32 linen faf0e6 mediumblue 0000cd mediumpurple 9370db mediumseagreen 3cb371 mediumslateblue 7b68ee mediumvioletred c71585 midnightblue 191970 mintcream f5fffa mistyrose ffe4e1 moccasin ffe4b5 navajowhite ffdead oldlace fdf5e6 olivedrab 6b8e23 orangered ff4500 orchid da70d6 palegoldenrod eee8aa palegreen 98fb98 paleturquoise afeeee palevioletred db7093 papayawhip ffefd5 peachpuff ffdab9 peru cd853f pink ffc0cb plum dda0dd powderblue b0e0e6 rebeccapurple 663399 rosybrown bc8f8f royalblue 4169e1 saddlebrown 8b4513 salmon fa8072 sandybrown f4a460 seagreen 2e8b57 seashell fff5ee sienna a0522d skyblue 87ceeb slateblue 6a5acd slategray 708090 slategrey 708090 snow fffafa springgreen 00ff7f steelblue 4682b4 tan d2b48c thistle d8bfd8 tomato ff6347 turquoise 40e0d0 violet ee82ee wheat f5deb3 whitesmoke f5f5f5 yellowgreen 9acd32 canvas ffffff canvastext 000000 buttonface efefef buttontext 000000 linktext 0000ee field ffffff fieldtext 000000 graytext 808080";
    let mut it = N.split(' ');
    while let (Some(n), Some(h)) = (it.next(), it.next()) {
        if n == s {
            return color(&format!("#{h}"));
        }
    }
    None
}

// ---- seçiciler ----

#[derive(Debug, Clone, PartialEq)]
pub enum Pseudo {
    First, Last, Only, FirstT, LastT, OnlyT, Root, Link, Empty, Checked, Disabled, Enabled, Never, Always, Required, Optional, Editable, ReadOnly,
    Lang(Vec<String>),
    Nth(i32, i32), NthLast(i32, i32), NthT(i32, i32), NthLastT(i32, i32),
    Not(Vec<Selector>), Is(Vec<Selector>), Has(Vec<Selector>),
}
#[derive(Debug, Clone, PartialEq)]
pub struct Attr { name: String, op: char, val: String, nocase: bool }
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Compound { pub tag: Option<String>, pub id: Option<String>, pub classes: Vec<String>, attrs: Vec<Attr>, pseudos: Vec<Pseudo> }
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum El { None, Before, After, Marker, Placeholder }
#[derive(Debug, Clone, PartialEq)]
pub struct Selector {
    /// Sağdan sola; bağlaç bir sonrakiyle (soldakiyle) ilişkiyi verir
    pub parts: Vec<(Compound, char)>,
    pub spec: u32,
    pub el: El,
}

fn ident(s: &str) -> usize {
    let mut it = s.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if c == '\\' {
            // Onaltılık kaçış ("\32 xl" = "2xl") ardındaki boşluğu da içerir
            let mut n = 0;
            while n < 6 && it.next_if(|x| x.1.is_ascii_hexdigit()).is_some() {
                n += 1;
            }
            if n == 0 { it.next(); } else { it.next_if(|x| x.1.is_whitespace()); }
        } else if !(c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii()) {
            return i;
        }
    }
    s.len()
}
fn unesc(s: &str) -> String {
    if !s.contains('\\') {
        return s.into();
    }
    let mut out = String::new();
    let mut it = s.chars().peekable();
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
            out.extend(it.next());
        } else {
            out.push(u32::from_str_radix(&h, 16).ok().and_then(char::from_u32).unwrap_or('\u{FFFD}'));
            it.next_if(|c| c.is_whitespace());
        }
    }
    out
}
fn nth(s: &str) -> Option<(i32, i32)> {
    let s = s.split(" of ").next()?.replace(' ', "").to_ascii_lowercase();
    match s.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    match s.split_once('n') {
        Some((a, b)) => Some((match a { "" | "+" => 1, "-" => -1, a => a.parse().ok()? }, if b.is_empty() { 0 } else { b.parse().ok()? })),
        None => Some((0, s.parse().ok()?)),
    }
}

pub fn selectors(s: &str, depth: u32) -> Option<Vec<Selector>> {
    let l = commas(s);
    if l.is_empty() || depth > 6 {
        return None;
    }
    l.into_iter().map(|x| selector(x, depth)).collect()
}

fn selector(s: &str, depth: u32) -> Option<Selector> {
    let mut parts: Vec<(Compound, char)> = vec![];
    let (mut c, mut any, mut spec, mut el) = (Compound::default(), false, 0u32, El::None);
    let mut r = s.trim();
    let mut comb = ' ';
    while !r.is_empty() {
        let ch = r.chars().next()?;
        if ch.is_whitespace() || matches!(ch, '>' | '+' | '~') {
            let t = r.trim_start();
            let k = t.chars().next()?;
            let (k, rest) = if matches!(k, '>' | '+' | '~') { (k, t[1..].trim_start()) } else { (' ', t) };
            if any {
                parts.push((std::mem::take(&mut c), comb));
            } else if !parts.is_empty() || depth == 0 {
                return None;
            }
            any = false;
            comb = k;
            r = rest;
            continue;
        }
        any = true;
        match ch {
            '*' => r = &r[1..],
            '#' | '.' => {
                let n = ident(&r[1..]);
                if n == 0 {
                    return None;
                }
                let v = unesc(&r[1..1 + n]);
                if ch == '#' {
                    c.id = Some(v);
                    spec += 1 << 16;
                } else {
                    c.classes.push(v);
                    spec += 1 << 8;
                }
                r = &r[1 + n..];
            }
            '[' => {
                let e = split(r, |c| c == '\0').first().and_then(|_| {
                    let mut q = None;
                    r.char_indices().find(|(_, c)| match q { Some(x) => { if *c == x { q = None } false } None => { if matches!(c, '"' | '\'') { q = Some(*c) } *c == ']' } }).map(|x| x.0)
                })?;
                let body = r[1..e].trim();
                r = &r[e + 1..];
                let i = body.find('=');
                let (name, op, val) = match i {
                    None => (body, 'e', ""),
                    Some(i) => {
                        let p = body[..i].chars().last().filter(|c| "~|^$*".contains(*c));
                        (&body[..i - p.map_or(0, |_| 1)], p.unwrap_or('='), body[i + 1..].trim())
                    }
                };
                let (val, nocase) = val.strip_suffix(" i").map_or((val, false), |v| (v.trim(), true));
                let val = val.strip_suffix(" s").unwrap_or(val).trim();
                let val = val.strip_prefix(['"', '\'']).and_then(|v| v.strip_suffix(['"', '\''])).unwrap_or(val);
                c.attrs.push(Attr { name: name.trim().to_ascii_lowercase(), op, val: unesc(val), nocase });
                spec += 1 << 8;
            }
            ':' => {
                let two = r.starts_with("::");
                let r2 = &r[1 + two as usize..];
                let n = ident(r2);
                let name = r2[..n].to_ascii_lowercase();
                r = &r2[n..];
                let mut arg = "";
                if r.starts_with('(') {
                    let mut d = 0;
                    let e = r.char_indices().find(|(_, c)| { d += match c { '(' => 1, ')' => -1, _ => 0 }; d == 0 })?.0;
                    arg = r[1..e].trim();
                    r = &r[e + 1..];
                }
                let sub = |spec: &mut u32| -> Option<Vec<Selector>> {
                    // Tanımadığımız parçalar listeyi bozmasın
                    let v: Vec<_> = commas(arg).into_iter().filter_map(|x| selector(x, depth + 1)).collect();
                    *spec += v.iter().map(|s| s.spec).max().unwrap_or(0);
                    (depth < 6).then_some(v)
                };
                let p = match name.as_str() {
                    "before" => { el = El::Before; continue }
                    "after" => { el = El::After; continue }
                    "marker" => { el = El::Marker; continue }
                    "placeholder" => { el = El::Placeholder; continue }
                    // Geçerli ama çizmediğimiz sözde öğeler listeyi bozmaz, yalnızca eşleşmez
                    n if two && (n.starts_with("-webkit-") || matches!(n, "selection" | "backdrop" | "file-selector-button" | "first-line" | "first-letter" | "cue" | "part" | "slotted" | "details-content" | "highlight" | "target-text" | "spelling-error" | "grammar-error" | "view-transition" | "scroll-marker" | "scroll-button" | "checkmark" | "picker-icon")) => Pseudo::Never,
                    _ if two => return None,
                    "first-child" => Pseudo::First,
                    "last-child" => Pseudo::Last,
                    "only-child" => Pseudo::Only,
                    "first-of-type" => Pseudo::FirstT,
                    "last-of-type" => Pseudo::LastT,
                    "only-of-type" => Pseudo::OnlyT,
                    "root" | "scope" => Pseudo::Root,
                    "link" | "any-link" => Pseudo::Link,
                    "empty" => Pseudo::Empty,
                    "checked" => Pseudo::Checked,
                    "disabled" => Pseudo::Disabled,
                    "enabled" => Pseudo::Enabled,
                    "defined" => Pseudo::Always,
                    "required" => Pseudo::Required,
                    "optional" => Pseudo::Optional,
                    "read-write" => Pseudo::Editable,
                    "read-only" => Pseudo::ReadOnly,
                    "lang" if !arg.is_empty() => Pseudo::Lang(commas(arg).into_iter().map(|x| x.trim_matches(['"', '\'']).to_ascii_lowercase()).collect()),
                    "nth-child" => { let (a, b) = nth(arg)?; Pseudo::Nth(a, b) }
                    "nth-last-child" => { let (a, b) = nth(arg)?; Pseudo::NthLast(a, b) }
                    "nth-of-type" => { let (a, b) = nth(arg)?; Pseudo::NthT(a, b) }
                    "nth-last-of-type" => { let (a, b) = nth(arg)?; Pseudo::NthLastT(a, b) }
                    "not" => Pseudo::Not(sub(&mut spec)?),
                    "is" | "matches" | "-webkit-any" => Pseudo::Is(sub(&mut spec)?),
                    "where" => Pseudo::Is(sub(&mut 0)?),
                    "has" => Pseudo::Has(sub(&mut spec)?),
                    "hover" | "host" | "host-context" | "local-link" | "past" | "future" | "playing" | "paused" | "buffering" | "stalled" | "seeking" | "muted" | "picture-in-picture" | "user-valid" | "state" | "has-slotted" | "blank" | "active-view-transition" | "focus" | "active" | "visited" | "focus-within" | "focus-visible" | "target" | "invalid" | "valid" | "indeterminate" | "fullscreen" | "popover-open" | "modal" | "user-invalid" | "autofill" | "-webkit-autofill" | "placeholder-shown" | "target-within" | "default" | "in-range" | "out-of-range" | "dir" | "current" => Pseudo::Never,
                    _ => return None,
                };
                if !matches!(p, Pseudo::Not(_) | Pseudo::Is(_) | Pseudo::Has(_)) {
                    spec += 1 << 8;
                }
                c.pseudos.push(p);
            }
            '&' => r = &r[1..],
            _ => {
                let n = ident(r);
                if n == 0 || c.tag.is_some() {
                    return None;
                }
                c.tag = Some(unesc(&r[..n]).to_ascii_lowercase());
                spec += 1;
                r = r[n..].strip_prefix('|').unwrap_or(&r[n..]);
            }
        }
    }
    if !any {
        return None;
    }
    parts.push((c, comb));
    parts.reverse();
    Some(Selector { parts, spec: spec + (el != El::None) as u32, el })
}

fn index(d: &Dom, n: Id, same: bool, last: bool) -> i32 {
    let Some(p) = d.nodes[n].parent else { return 1 };
    let ok = |k: &Id| !same || d.tag(*k) == d.tag(n);
    let c = if last { d.elem_kids(p).rev().filter(ok).position(|k| k == n) } else { d.elem_kids(p).filter(ok).position(|k| k == n) };
    c.map_or(1, |x| x as i32 + 1)
}

fn field(d: &Dom, n: Id) -> bool {
    matches!(d.tag(n), "input" | "select" | "textarea")
}
fn control(d: &Dom, n: Id) -> bool {
    field(d, n) || d.tag(n) == "button"
}
/// Kendisi ya da içinde bulunduğu `<fieldset disabled>` kapalı; ilk `<legend>` içindekiler açık kalır
fn disabled(d: &Dom, n: Id) -> bool {
    if d.attr(n, "disabled").is_some() {
        return true;
    }
    let up = |f: &dyn Fn(&Dom, Id) -> bool| d.nodes[n].parent.and_then(|p| d.up(p, |d, x| f(d, x)));
    let Some(set) = up(&|d, x| d.tag(x) == "fieldset" && d.attr(x, "disabled").is_some()).filter(|_| control(d, n)) else { return false };
    let legend = d.elem_kids(set).find(|k| d.tag(*k) == "legend");
    legend.is_none() || up(&|_, x| Some(x) == legend).is_none()
}
/// İçine yazı yazılabilen alan
fn editable(d: &Dom, n: Id) -> bool {
    let kind = d.attr(n, "type").unwrap_or("").to_ascii_lowercase();
    (d.tag(n) == "textarea" || d.tag(n) == "input" && !matches!(kind.as_str(), "checkbox" | "radio" | "file" | "hidden" | "range" | "color" | "submit" | "button" | "reset" | "image"))
        && d.attr(n, "readonly").is_none()
        && !disabled(d, n)
}

impl Compound {
    fn matches(&self, d: &Dom, n: Id) -> bool {
        if self.tag.as_ref().is_some_and(|t| t != d.tag(n) && !d.tag(n).eq_ignore_ascii_case(t)) || self.id.as_ref().is_some_and(|i| d.attr(n, "id") != Some(i)) {
            return false;
        }
        if !self.classes.is_empty() {
            let Some(c) = d.attr(n, "class") else { return false };
            if !self.classes.iter().all(|x| c.split_ascii_whitespace().any(|y| x == y)) {
                return false;
            }
        }
        let at = |a: &Attr| {
            let Some(v) = d.attr(n, &a.name) else { return false };
            let (lv, lw);
            let (v, w) = if a.nocase { (lv, lw) = (v.to_lowercase(), a.val.to_lowercase()); (lv.as_str(), lw.as_str()) } else { (v, a.val.as_str()) };
            match a.op {
                'e' => true,
                '=' => v == w,
                '~' => v.split_ascii_whitespace().any(|x| x == w),
                '|' => v == w || v.strip_prefix(w).is_some_and(|r| r.starts_with('-')),
                '^' => !w.is_empty() && v.starts_with(w),
                '$' => !w.is_empty() && v.ends_with(w),
                _ => !w.is_empty() && v.contains(w),
            }
        };
        let hit = |i: i32, a: i32, b: i32| if a == 0 { i == b } else { (i - b) % a == 0 && (i - b) / a >= 0 };
        self.attrs.iter().all(at)
            && self.pseudos.iter().all(|p| match p {
                Pseudo::First => index(d, n, false, false) == 1,
                Pseudo::Last => index(d, n, false, true) == 1,
                Pseudo::Only => index(d, n, false, false) == 1 && index(d, n, false, true) == 1,
                Pseudo::FirstT => index(d, n, true, false) == 1,
                Pseudo::LastT => index(d, n, true, true) == 1,
                Pseudo::OnlyT => index(d, n, true, false) == 1 && index(d, n, true, true) == 1,
                Pseudo::Nth(a, b) => hit(index(d, n, false, false), *a, *b),
                Pseudo::NthLast(a, b) => hit(index(d, n, false, true), *a, *b),
                Pseudo::NthT(a, b) => hit(index(d, n, true, false), *a, *b),
                Pseudo::NthLastT(a, b) => hit(index(d, n, true, true), *a, *b),
                Pseudo::Root => d.tag(n) == "html",
                Pseudo::Link => matches!(d.tag(n), "a" | "area") && d.attr(n, "href").is_some(),
                Pseudo::Empty => d.nodes[n].kids.is_empty(),
                Pseudo::Checked => d.attr(n, "checked").is_some() || d.attr(n, "selected").is_some(),
                Pseudo::Disabled => disabled(d, n),
                Pseudo::Enabled => control(d, n) && !disabled(d, n),
                Pseudo::Required => field(d, n) && d.attr(n, "required").is_some(),
                Pseudo::Optional => field(d, n) && d.attr(n, "required").is_none(),
                Pseudo::Editable => editable(d, n),
                Pseudo::ReadOnly => !editable(d, n),
                // En yakın `lang`; `tr`, `tr-TR` ile de eşleşir
                Pseudo::Lang(l) => d.up(n, |d, x| d.attr(x, "lang").is_some()).and_then(|x| d.attr(x, "lang")).is_some_and(|v| {
                    let v = v.trim().to_ascii_lowercase();
                    l.iter().any(|w| !w.is_empty() && v.strip_prefix(w.as_str()).is_some_and(|r| r.is_empty() || r.starts_with('-')))
                }),
                Pseudo::Never => false,
                Pseudo::Always => true,
                Pseudo::Not(l) => !l.iter().any(|s| s.matches(d, n)),
                Pseudo::Is(l) => l.iter().any(|s| s.matches(d, n)),
                Pseudo::Has(l) => {
                    let (mut found, mut left) = (false, 400);
                    let mut look = |at: Id| d.walk(at, &mut |d, x| {
                        left -= 1;
                        found |= x != n && d.is_elem(x) && l.iter().any(|s| s.matches_from(d, x, n));
                        !found && left > 0
                    });
                    look(n);
                    // `:has(+ p)` ve `:has(~ p)` sonraki kardeşlere bakar
                    if l.iter().any(|s| matches!(s.parts.last(), Some((_, '+' | '~')))) {
                        if let Some(p) = d.nodes[n].parent {
                            d.elem_kids(p).skip_while(|k| *k != n).skip(1).for_each(look);
                        }
                    }
                    found
                }
            })
    }
}

impl Selector {
    pub fn matches(&self, d: &Dom, n: Id) -> bool {
        self.parts[0].0.matches(d, n) && self.rest(d, n, 0, None)
    }
    /// `:has()` içi: en soldaki parça `from` öğesine baştaki bağlaçla (`>`, `+`, `~` ya da boşluk) bağlı olmalı
    fn matches_from(&self, d: &Dom, n: Id, from: Id) -> bool {
        self.parts[0].0.matches(d, n) && self.rest(d, n, 0, Some(from))
    }
    fn rest(&self, d: &Dom, n: Id, i: usize, from: Option<Id>) -> bool {
        let prev = |n: Id| -> Option<Id> {
            let p = d.nodes[n].parent?;
            let mut last = None;
            for k in d.elem_kids(p) {
                if k == n {
                    return last;
                }
                last = Some(k);
            }
            None
        };
        let Some((next, _)) = self.parts.get(i + 1) else {
            let Some(from) = from else { return true };
            return match self.parts[i].1 {
                '>' => d.nodes[n].parent == Some(from),
                '+' => prev(n) == Some(from),
                '~' => n != from && d.nodes[n].parent.is_some_and(|p| d.elem_kids(p).skip_while(|k| *k != from).any(|k| k == n)),
                _ => d.nodes[n].parent.and_then(|p| d.up(p, |_, x| x == from)).is_some(),
            };
        };
        match self.parts[i].1 {
            '>' => d.nodes[n].parent.is_some_and(|p| d.is_elem(p) && next.matches(d, p) && self.rest(d, p, i + 1, from)),
            '+' => prev(n).is_some_and(|p| next.matches(d, p) && self.rest(d, p, i + 1, from)),
            '~' => {
                let mut p = prev(n);
                while let Some(x) = p {
                    if next.matches(d, x) && self.rest(d, x, i + 1, from) {
                        return true;
                    }
                    p = prev(x);
                }
                false
            }
            _ => {
                let mut p = d.nodes[n].parent;
                while let Some(x) = p.filter(|x| d.is_elem(*x)) {
                    if next.matches(d, x) && self.rest(d, x, i + 1, from) {
                        return true;
                    }
                    p = d.nodes[x].parent;
                }
                false
            }
        }
    }
}

// ---- stil sayfası ----

pub type Decl = (Arc<str>, Arc<str>, bool);

#[derive(Debug, Clone)]
pub struct Rule {
    pub sel: Selector,
    pub decls: Arc<Vec<Decl>>,
}

#[derive(Default, Debug)]
pub struct Sheet {
    pub rules: Vec<Rule>,
    pub imports: Vec<String>,
    pub fonts: Vec<FontFace>,
    /// Canlandırmaların bittiği görünüm: ad → son kare
    pub ends: HashMap<String, Arc<Vec<Decl>>>,
}

pub type Ranges = Arc<Vec<(u32, u32)>>;
/// `@font-face`: sitenin kendi yazı tipi
#[derive(Debug, Clone, PartialEq)]
pub struct FontFace {
    pub family: String,
    pub weight: (u16, u16),
    pub italic: bool,
    pub range: Ranges,
    /// (sistemde aranacak mı, ad ya da adres)
    pub src: Vec<(bool, String)>,
}

fn font_face(body: &str) -> Option<FontFace> {
    let mut f = FontFace { family: String::new(), weight: (400, 400), italic: false, range: Arc::new(vec![]), src: vec![] };
    for (k, v, _) in declarations(body) {
        let low = v.to_ascii_lowercase();
        match &*k {
            "font-family" => f.family = unesc(v.trim().trim_matches(['"', '\''])).to_lowercase(),
            "font-style" => f.italic = low.starts_with("italic") || low.starts_with("oblique"),
            "font-weight" => {
                let w: Vec<u16> = low.split_whitespace().filter_map(|w| match w { "normal" => Some(400), "bold" => Some(700), w => w.parse::<f32>().ok().map(|w| w.clamp(1.0, 1000.0) as u16) }).collect();
                if let Some(a) = w.first() { f.weight = (*a.min(w.last()?), *a.max(w.last()?)) }
            }
            "unicode-range" => f.range = Arc::new(low.split(',').filter_map(|r| {
                let r = r.trim().strip_prefix("u+")?;
                let (a, b) = r.split_once('-').unwrap_or((r, r));
                let hex = |s: &str, q: &str| u32::from_str_radix(&s.replace('?', q), 16).ok();
                Some((hex(a, "0")?, hex(b, "f")?))
            }).take(500).collect()),
            // Eski tarayıcılar için tek adresli ikinci bir `src` yazılır; sonuncusu geçerlidir
            "src" => f.src = commas(&v).into_iter().filter_map(|s| {
                let l = s.trim_start().to_ascii_lowercase();
                if l.contains("embedded-opentype") || l.contains("format(\"svg") || l.contains("format('svg") || l.contains("format(svg") { return None }
                let r = &s.trim_start()[s.trim_start().find('(')? + 1..];
                let r = r.trim_start();
                let u = match r.chars().next()? { q @ ('"' | '\'') => r[1..].split(q).next()?, _ => r.split(')').next()?.trim_end() };
                (l.starts_with("url(") || l.starts_with("local(")).then(|| (l.starts_with("local("), unesc(u)))
            }).take(12).collect(),
            _ => {}
        }
    }
    (!f.family.is_empty() && !f.src.is_empty()).then_some(f)
}

/// `@keyframes` içinden son karenin bildirimleri
fn last_frame(body: &str) -> Option<Arc<Vec<Decl>>> {
    let (mut r, mut end) = (body, vec![]);
    while let Some(e) = scan(r, b"{") {
        let n = block(&r[e + 1..]);
        if r[..e].split(',').any(|k| matches!(k.trim().to_ascii_lowercase().as_str(), "to" | "100%")) {
            end.extend(declarations(&r[e + 1..e + 1 + n]).into_iter().filter(|d| !d.0.starts_with("animation")).map(|d| (d.0, d.1, false)));
        }
        r = &r[(e + n + 2).min(r.len())..];
    }
    (!end.is_empty()).then(|| Arc::new(end))
}

#[derive(Clone, Copy, Debug)]
pub struct Media { pub w: f32, pub h: f32, pub dark: bool }

pub fn media(q: &str, m: Media) -> bool {
    let q = q.trim().to_ascii_lowercase();
    q.is_empty() || commas(&q).iter().any(|x| clause(x, m, 0))
}
fn clause(q: &str, m: Media, depth: u32) -> bool {
    let q = q.trim();
    if depth > 8 {
        return false;
    }
    if let Some(r) = q.strip_prefix("not ") {
        return !clause(r, m, depth + 1);
    }
    let q = q.strip_prefix("only ").unwrap_or(q);
    let w = words(q);
    if w.contains(&"or") {
        return q.split(" or ").any(|x| clause(x, m, depth + 1));
    }
    if w.len() > 1 {
        return split(&q.replace(" and ", " \u{1} "), |c| c == '\u{1}').iter().all(|x| clause(x, m, depth + 1));
    }
    let Some(f) = q.strip_prefix('(').and_then(|x| x.strip_suffix(')')) else { return matches!(q, "all" | "screen") };
    let f = f.trim();
    if f.starts_with('(') || f.starts_with("not ") {
        return clause(f, m, depth + 1);
    }
    let e = Env { rem: 16.0, vw: m.w, vh: m.h };
    let px = |s: &str| len(s).and_then(|l| l.px(16.0, None, e));
    let feat = |s: &str| match s.trim() { "width" | "device-width" => Some(m.w), "height" | "device-height" => Some(m.h), _ => None };
    if f.contains(['<', '>']) {
        // (400px <= width < 800px)
        let mut ok = true;
        let t: Vec<&str> = f.split(['<', '>']).map(|x| x.trim_start_matches('=').trim()).collect();
        let ops: Vec<(char, bool)> = f.char_indices().filter(|x| matches!(x.1, '<' | '>')).map(|(i, c)| (c, f[i + 1..].starts_with('='))).collect();
        for (i, (c, eq)) in ops.iter().enumerate() {
            let v = |s: &str| feat(s).or_else(|| px(s));
            let (Some(a), Some(b)) = (v(t[i]), v(t[i + 1])) else { return false };
            ok &= if a == b { *eq } else if *c == '<' { a < b } else { a > b };
        }
        return ok;
    }
    let (k, v) = f.split_once(':').map_or((f, ""), |(a, b)| (a.trim(), b.trim()));
    let ratio = || { let (a, b) = v.split_once('/').unwrap_or((v, "1")); Some(a.trim().parse::<f32>().ok()? / b.trim().parse::<f32>().ok()?) };
    let dots = || [("dppx", 1.0), ("dpi", 1.0 / 96.0), ("dpcm", 2.54 / 96.0), ("x", 1.0), ("", 1.0)].into_iter().find_map(|(u, k)| Some(v.strip_suffix(u)?.trim().parse::<f32>().ok()? * k));
    let num = |f: fn(f32, f32) -> bool, x: f32| px(v).is_some_and(|p| f(x, p));
    match k {
        "min-width" | "min-device-width" => num(|a, b| a >= b, m.w),
        "max-width" | "max-device-width" => num(|a, b| a <= b, m.w),
        "min-height" => num(|a, b| a >= b, m.h),
        "max-height" => num(|a, b| a <= b, m.h),
        "width" => v.is_empty() || num(|a, b| a == b, m.w),
        "height" => v.is_empty() || num(|a, b| a == b, m.h),
        "min-aspect-ratio" => ratio().is_some_and(|x| m.w / m.h >= x),
        "max-aspect-ratio" => ratio().is_some_and(|x| m.w / m.h <= x),
        "aspect-ratio" => ratio().is_some_and(|x| (m.w / m.h - x).abs() < 0.001),
        "prefers-contrast" | "prefers-reduced-transparency" | "prefers-reduced-data" => v == "no-preference",
        "forced-colors" | "inverted-colors" => v == "none",
        "display-mode" => v == "browser",
        "orientation" => (v == "landscape") == (m.w >= m.h),
        "prefers-color-scheme" => (v == "dark") == m.dark,
        "prefers-reduced-motion" => v != "no-preference",
        "hover" | "any-hover" => v != "none",
        "pointer" | "any-pointer" => v == "fine",
        "color" | "min-color" | "grid" => k != "grid",
        "-webkit-min-device-pixel-ratio" | "min-resolution" => dots().is_some_and(|x| x <= 1.0),
        "-webkit-max-device-pixel-ratio" | "max-resolution" => dots().is_some_and(|x| x >= 1.0),
        "scripting" => v != "none",
        _ => false,
    }
}

pub fn supports(q: &str) -> bool {
    let q = q.trim();
    if let Some(r) = q.strip_prefix("not ") {
        return !supports(r);
    }
    if q.contains(" or ") {
        return q.split(" or ").any(supports);
    }
    !["selector(", "backdrop-filter", "subgrid", "container-type", "animation-timeline", "position:sticky", "-moz-appearance", "text-box"].iter().any(|x| q.contains(x))
}

pub fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut r = s;
    while let Some(i) = r.find("/*") {
        out.push_str(&r[..i]);
        r = r[i + 2..].find("*/").map_or("", |e| &r[i + 2 + e + 2..]);
    }
    out + r
}

/// `{`, `;` ya da `}` konumunu bulur; tırnak ve parantezleri atlar.
fn scan(s: &str, stop: &[u8]) -> Option<usize> {
    let (b, mut i, mut d) = (s.as_bytes(), 0, 0);
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q && b[i] != b'\n' {
                    i += 1 + (b[i] == b'\\') as usize;
                }
            }
            b'(' => d += 1,
            b')' => d -= 1,
            c if d <= 0 && stop.contains(&c) => return Some(i),
            _ => {}
        }
        i += 1;
    }
    None
}
fn block(s: &str) -> usize {
    // `{`'den sonraki eşleşen `}` konumu
    let (mut i, mut d) = (0, 1);
    while let Some(x) = scan(&s[i..], b"{}") {
        i += x;
        d += if s.as_bytes()[i] == b'{' { 1 } else { -1 };
        if d == 0 {
            return i;
        }
        i += 1;
    }
    s.len()
}

pub fn declarations(s: &str) -> Vec<Decl> {
    let mut out = vec![];
    let mut r = s;
    while !r.trim().is_empty() {
        let e = scan(r, b";{").unwrap_or(r.len());
        if r.as_bytes().get(e) == Some(&b'{') {
            // iç içe kural: burada atlanır, `sheet` ayrıca işler
            r = &r[(e + 1 + block(&r[e + 1..]) + 1).min(r.len())..];
            continue;
        }
        if let Some((k, v)) = r[..e].split_once(':') {
            let k = k.trim();
            let (v, imp) = match v.rfind('!') {
                Some(i) if v[i + 1..].trim().eq_ignore_ascii_case("important") => (v[..i].trim(), true),
                _ => (v.trim(), false),
            };
            let k = if k.starts_with("--") { k.to_string() } else { k.to_ascii_lowercase() };
            if !v.is_empty() && k.len() < 80 && v.len() < if k == "src" { 6 << 20 } else { 60_000 } {
                out.push((k.into(), v.into(), imp));
            }
        }
        r = &r[(e + 1).min(r.len())..];
    }
    out
}

pub const MAX_RULES: usize = 60_000;

pub fn sheet(src: &str, m: Media, out: &mut Sheet) {
    let s = strip_comments(src);
    inner(&s, m, out, None, 0);
}

fn inner(s: &str, m: Media, out: &mut Sheet, parent: Option<&str>, depth: u32) {
    let mut r = s;
    if depth > 12 {
        return;
    }
    while out.rules.len() < MAX_RULES {
        r = r.trim_start_matches(|c: char| c.is_whitespace() || c == ';' || c == '}').trim_start_matches("<!--").trim_start_matches("-->").trim_start();
        let Some(e) = scan(r, b"{;") else { return };
        let head = r[..e].trim();
        if r.as_bytes()[e] == b';' {
            if let Some(i) = head.strip_prefix("@import") {
                let w = words(i);
                let u = w.first().map(|u| url_of(u)).unwrap_or_default();
                let cond = w[1..].iter().filter(|x| !x.starts_with("layer") && !x.starts_with("supports")).copied().collect::<Vec<_>>().join(" ");
                if !u.is_empty() && out.imports.len() < 30 && media(&cond, m) {
                    out.imports.push(u);
                }
            }
            r = &r[e + 1..];
            continue;
        }
        let b = &r[e + 1..];
        let n = block(b);
        let body = &b[..n];
        r = &b[(n + 1).min(b.len())..];
        if let Some(at) = head.strip_prefix('@') {
            let i = ident(at);
            let (name, q) = (at[..i].to_ascii_lowercase(), at[i..].trim());
            let go = match name.as_str() {
                "media" => media(q, m),
                "supports" => supports(q),
                // Kapsayıcı sorgusu pencere genişliğine göre yanıtlanır (yaklaşık)
                "container" => q.find('(').is_some_and(|i| !q.contains("style(") && media(&q[i..], m)),
                "layer" | "scope" => true,
                "font-face" => {
                    if out.fonts.len() < 1000 { out.fonts.extend(font_face(body)) }
                    false
                }
                "keyframes" | "-webkit-keyframes" => {
                    if let Some(f) = last_frame(body).filter(|_| out.ends.len() < 2000) { out.ends.insert(q.trim_matches(['"', '\'']).to_string(), f); }
                    false
                }
                _ => false,
            };
            if go {
                match parent {
                    Some(p) => nested(p, body, m, out, depth),
                    None => inner(body, m, out, None, depth + 1),
                }
            }
            continue;
        }
        let full = match parent {
            Some(p) if head.contains('&') => head.replace('&', &format!(":is({p})")),
            Some(p) => commas(head).iter().map(|h| format!(":is({p}) {h}")).collect::<Vec<_>>().join(","),
            None => head.to_string(),
        };
        nested(&full, body, m, out, depth);
    }
}
fn nested(sel: &str, body: &str, m: Media, out: &mut Sheet, depth: u32) {
    let d = declarations(body);
    if !d.is_empty() {
        if let Some(l) = selectors(sel, 0) {
            let d = Arc::new(d);
            out.rules.extend(l.into_iter().map(|sel| Rule { sel, decls: d.clone() }));
        }
    }
    if body.contains('{') {
        inner_nested(body, m, out, sel, depth + 1);
    }
}
fn inner_nested(body: &str, m: Media, out: &mut Sheet, p: &str, depth: u32) {
    // Yalnızca iç içe blokları ayıkla
    let mut r = body;
    let mut only = String::new();
    while let Some(e) = scan(r, b"{;") {
        if r.as_bytes()[e] == b';' {
            r = &r[e + 1..];
            continue;
        }
        let n = block(&r[e + 1..]);
        only.push_str(&r[..(e + 1 + n + 1).min(r.len())]);
        r = &r[(e + 1 + n + 1).min(r.len())..];
    }
    inner(&only, m, out, Some(p), depth);
}

pub fn url_of(s: &str) -> String {
    let s = s.trim();
    let s = if s.len() > 4 && s[..4].eq_ignore_ascii_case("url(") { s[4..].trim_end_matches(')').trim() } else { s };
    unesc(s.trim_matches(['"', '\'']))
}

/// `var(--x, yedek)` yerine değeri koyar. Uzunluk sınırı, katlanarak büyüyen tanımları durdurur.
pub fn vars(v: &str, get: &HashMap<Arc<str>, Arc<str>>, depth: u32) -> Option<String> {
    let Some(i) = v.find("var(") else { return Some(v.into()) };
    if depth > 16 {
        return None;
    }
    let r = &v[i + 4..];
    let mut d = 1;
    let e = r.char_indices().find(|(_, c)| { d += match c { '(' => 1, ')' => -1, _ => 0 }; d == 0 })?.0;
    let (name, alt) = r[..e].split_once(',').map_or((r[..e].trim(), None), |(a, b)| (a.trim(), Some(b)));
    // "initial" değeri değişkenin hiç tanımlanmamış sayılması demektir
    let val = match get.get(name).filter(|x| x.trim() != "initial") {
        Some(x) => vars(x, get, depth + 1).or_else(|| vars(alt?, get, depth + 1))?,
        None => vars(alt?, get, depth + 1)?,
    };
    let out = format!("{}{}{}", &v[..i], val.trim(), &r[e + 1..]);
    if out.len() > 40_000 { None } else { vars(&out, get, depth + 1) }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn font_faces() {
        let mut s = Sheet::default();
        sheet("@font-face{font-family:'My Font';font-weight:100 900;font-style:italic;src:url(old.eot);src:local('My Font'),url(a.eot?#iefix)format('embedded-opentype'),url(\"b.woff2\")format('woff2'),url(data:font/woff2;base64,AA,BB);unicode-range:U+0-FF,U+131,U+4??} p{color:red} @font-face{font-family:x}", M, &mut s);
        assert_eq!((s.fonts.len(), s.rules.len()), (1, 1));
        let f = &s.fonts[0];
        assert_eq!((f.family.as_str(), f.weight, f.italic), ("my font", (100, 900), true));
        assert_eq!(*f.range, [(0, 0xff), (0x131, 0x131), (0x400, 0x4ff)]);
        assert_eq!(f.src, [(true, "My Font".to_string()), (false, "b.woff2".into()), (false, "data:font/woff2;base64,AA,BB".into())]);
    }
    const M: Media = Media { w: 1000.0, h: 700.0, dark: false };
    fn px(s: &str) -> Option<f32> {
        len(s)?.px(10.0, Some(200.0), Env { rem: 16.0, vw: 1000.0, vh: 700.0 })
    }
    #[test]
    fn values() {
        for (s, v) in [("12px", 12.0), ("50%", 100.0), ("2em", 20.0), ("calc(100% - 2 * 1.5rem)", 152.0), ("calc((10px + 2em)*2)", 60.0), ("min(50%, 3em)", 30.0), ("clamp(1rem, 10vw, 40px)", 40.0), ("calc(100%/4 - 5px)", 45.0), ("-.5em", -5.0)] {
            assert_eq!(px(s), Some(v), "{s}");
        }
        assert_eq!((px("auto"), px("12"), len("foo")), (None, None, None));
        for (s, c) in [("#f00", Rgba(255, 0, 0, 255)), ("#11223344", Rgba(17, 34, 51, 68)), ("rgb(1 2 3 / 50%)", Rgba(1, 2, 3, 128)), ("rgba(1,2,3,.5)", Rgba(1, 2, 3, 128)), ("hsl(120, 100%, 50%)", Rgba(0, 255, 0, 255)), ("RebeccaPurple", Rgba(102, 51, 153, 255))] {
            assert_eq!(color(s), Some(c), "{s}");
        }
        assert!(color("#ğüş").is_none());
    }
    #[test]
    fn modern_colors() {
        assert_eq!(color("color-mix(in srgb, red 50%, blue)"), Some(Rgba(128, 0, 128, 255)));
        assert_eq!(color("color-mix(in oklab, red 40%, transparent)"), Some(Rgba(255, 0, 0, 102)));
        assert_eq!(color("oklch(from #ff0000 l c h / 0.5)"), Some(Rgba(255, 0, 0, 128)));
        assert_eq!(color("oklch(62.8% 0.2577 29.23)"), Some(Rgba(255, 0, 0, 255)));
        assert_eq!(color("color-mix(in srgb, red)"), None);
    }
    #[test]
    fn select() {
        let d = crate::html::parse("<div id=a class='x y'><p>1</p><p class=k title='Merhaba Dünya'>2</p><ul><li>a<li>b<li>c</ul></div><p>z</p>", false);
        let count = |s: &str| {
            let l = selectors(s, 0).unwrap_or_else(|| panic!("{s}"));
            (0..d.nodes.len()).filter(|n| d.is_elem(*n) && l.iter().any(|x| x.matches(&d, *n))).count()
        };
        for (s, n) in [("p", 3), ("div p", 2), ("div > p.k", 1), ("#a.x.y li:nth-child(odd)", 2), ("p + p", 1), ("p ~ ul", 1), ("li:not(:first-child)", 2), ("[title*='Dünya']", 1), ("[title^=mer i]", 1), (":is(.k, li:last-child)", 2), ("p, li", 6), ("div:has(li)", 1), ("li:hover", 0), ("div:has(> li)", 0), ("ul:has(> li)", 1), ("p:has(+ p)", 1), ("p:has(+ ul)", 1), ("p:has(~ ul)", 2), ("ul:has(+ p)", 0), ("ul:has(div li)", 0), ("div:has(ul > li)", 1), ("*:root", 1), ("li:nth-last-child(-n+2)", 2)] {
            assert_eq!(count(s), n, "{s}");
        }
        assert!(selectors("a:bilinmeyen", 0).is_none() && selectors("> a", 0).is_none() && selectors("a >", 0).is_none());
        assert_eq!(selectors("#a .b c", 0).unwrap()[0].spec, 0x10101);
        assert_eq!(selectors(".\\32 xl\\:a", 0).unwrap()[0].parts[0].0.classes[0], "2xl:a");
        assert!(selectors(":root,:host", 0).is_some() && selectors("a::-webkit-x,b", 0).is_some());
        assert_eq!(selectors(".sm\\:flex", 0).unwrap()[0].parts[0].0.classes[0], "sm:flex");
    }
    #[test]
    fn select_forms_and_language() {
        let d = crate::html::parse("<html lang=tr-TR><body><p>a</p><p lang=en>b <i>c</i></p><p lang=trx>d</p><input required><input readonly><input type=checkbox><textarea></textarea><select required></select>", false);
        for (s, n) in [("p:lang(tr)", 1), ("p:lang('EN')", 1), ("i:lang(en)", 1), ("p:lang(tr, en)", 2), ("p:lang(de)", 0), (":required", 2), ("input:optional", 2), ("input:read-only", 2), (":read-write", 2), ("p:read-only", 3)] {
            let l = selectors(s, 0).unwrap_or_else(|| panic!("{s}"));
            assert_eq!((0..d.nodes.len()).filter(|n| d.is_elem(*n) && l.iter().any(|x| x.matches(&d, *n))).count(), n, "{s}");
        }
    }
    #[test]
    fn select_disabled() {
        let d = crate::html::parse("<fieldset disabled><legend><input></legend><input><p><button>a</button></p></fieldset><input><input disabled>", false);
        for (s, n) in [("input:disabled", 2), ("button:disabled", 1), ("input:enabled", 2), ("legend input:enabled", 1), ("fieldset:disabled", 1), ("p:disabled", 0), ("input:read-write", 2)] {
            let l = selectors(s, 0).unwrap();
            assert_eq!((0..d.nodes.len()).filter(|n| d.is_elem(*n) && l.iter().any(|x| x.matches(&d, *n))).count(), n, "{s}");
        }
    }
    #[test]
    fn sheets() {
        let mut s = Sheet::default();
        sheet("@charset 'x'; @import url(a.css) screen; /* } */ a{color:red;background:url('x;y}')} @media (min-width:900px) and (max-width: 1100px){b{x:1}} @media print{c{x:1}} @media (width < 500px){d{x:1}} .k{color:blue; &:first-child{x:1} .z{y:2} @media screen{w:3}} @font-face{x:y} e{--A:1px !important}", M, &mut s);
        assert_eq!(s.imports, ["a.css"]);
        assert_eq!(s.rules.len(), 7, "{:#?}", s.rules);
        assert_eq!(&*s.rules[0].decls[1].1, "url('x;y}')");
        assert!(s.rules[6].decls[0].2 && &*s.rules[6].decls[0].0 == "--A");
        for (q, r) in [("screen", true), ("print", false), ("not print", true), ("(prefers-color-scheme: dark)", false), ("(400px <= width <= 1000px)", true), ("print, (min-width:1px)", true), ("(min-aspect-ratio: 4/3)", true), ("(max-aspect-ratio: 1/1)", false), ("(min-resolution: 2dppx)", false), ("(min-resolution: 192dpi)", false), ("(min-resolution: 96dpi)", true), ("(max-resolution: 1.5x)", true), ("(forced-colors: active)", false), ("(prefers-contrast: no-preference)", true), ("(display-mode: standalone)", false), ("only screen and (max-width:999px)", false)] {
            assert_eq!(media(q, M), r, "{q}");
        }
        let v: HashMap<Arc<str>, Arc<str>> = [("--a", "1px"), ("--b", "var(--a) var(--yok, 2px)"), ("--d", "var(--d)")].map(|(a, b)| (a.into(), b.into())).into();
        assert_eq!(vars("x var(--b) y", &v, 0).as_deref(), Some("x 1px 2px y"));
        assert!(vars("var(--d)", &v, 0).is_none() && vars("var(--yok)", &v, 0).is_none());
        for x in ["a{", "}", "{", "a{b", "@media{", "a{b:'", "@import", "&", "a{&{&{&{"] {
            sheet(x, M, &mut Sheet::default());
        }
    }
}
