// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Yazı tipleri: bulma, yedek yazı tipi seçimi, genişlik ölçümü ve harf çizimi.
use crate::css::Ranges;
use ab_glyph::{Font, FontVec, GlyphId, VariableFont};
/// Küçük anahtarlar için hızlı karma; dışarıdan gelen veriyle anahtar üretilmediğinden güvenlidir
#[derive(Default, Clone, Copy)]
pub struct Fast(u64);
impl std::hash::Hasher for Fast {
    fn finish(&self) -> u64 {
        self.0 ^ self.0 >> 32
    }
    fn write(&mut self, b: &[u8]) {
        b.iter().for_each(|b| self.write_u64(*b as u64));
    }
    fn write_u64(&mut self, v: u64) {
        self.0 = (self.0.rotate_left(5) ^ v).wrapping_mul(0x517c_c1b7_2722_0a95);
    }
    fn write_u32(&mut self, v: u32) {
        self.write_u64(v as u64);
    }
    fn write_u16(&mut self, v: u16) {
        self.write_u64(v as u64);
    }
    fn write_u8(&mut self, v: u8) {
        self.write_u64(v as u64);
    }
}
type Build = std::hash::BuildHasherDefault<Fast>;

use std::{
    collections::HashMap,
    sync::{Arc, Mutex, RwLock, Weak},
};

pub struct Face {
    font: Arc<FontVec>,
    /// Koleksiyon dosyasındaki sırası
    at: u32,
    units: f32,
    pub asc: f32,
    pub desc: f32,
    /// Kalın kesimi olmayan yazı tipinde harfler bir piksel kalınlaştırılır
    pub fake: bool,
    /// Harf aralığı düzeltmesi yapan GPOS tabloları
    kern: Vec<u16>,
    /// Harf yerine simge çizen yazı tipi: "home" sözcüğü ev resmi olur
    icons: bool,
    /// Sitenin yazı tipi: (harf aralığı, sırası, kendisi). Boş değilse bu yüz yalnızca bir listedir.
    chain: Vec<(Ranges, u16, Arc<Face>)>,
    /// Sayfa kapanınca bellekten silinir
    web: bool,
}

impl Face {
    fn new(data: Vec<u8>, at: u32, weight: u16, own: u16, web: bool) -> Option<Self> {
        let (mut kern, mut icons) = (vec![], false);
        if let Ok(f) = ttf_parser::Face::parse(&data, at) {
            if let Some(t) = f.tables().gpos {
                kern = t.features.into_iter().filter(|f| f.tag == ttf_parser::Tag::from_bytes(b"kern")).flat_map(|f| f.lookup_indices.into_iter()).collect();
                kern.sort_unstable();
                kern.dedup();
            }
            icons = web && f.tables().gsub.is_some() && ['a', 'e', 'o'].iter().all(|c| f.glyph_index(*c).is_some_and(|g| f.glyph_bounding_box(g).is_none()));
        }
        let mut f = FontVec::try_from_vec_and_index(data, at).ok()?;
        // Tek dosyada bütün kalınlıkları taşıyan (değişken) yazı tipleri
        let var = f.set_variation(b"wght", weight as f32);
        let units = f.units_per_em().filter(|u| *u > 0.0)?;
        let (mut a, mut d) = (f.ascent_unscaled() / units, -f.descent_unscaled() / units);
        if !(a + d).is_finite() || a + d <= 0.1 || a + d > 4.0 {
            (a, d) = (0.93, 0.25);
        }
        Some(Face { font: Arc::new(f), at, units, asc: a, desc: d, fake: weight >= 600 && own < 600 && !var, kern, icons, chain: vec![], web })
    }
    /// İki harf yan yana gelince eklenecek boşluk (em)
    fn pair(&self, a: u16, b: u16) -> f32 {
        use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
        if self.kern.is_empty() {
            return self.font.kern_unscaled(GlyphId(a), GlyphId(b)) / self.units;
        }
        let Ok(f) = ttf_parser::Face::parse(self.font.as_slice(), self.at) else { return 0.0 };
        let Some(t) = f.tables().gpos else { return 0.0 };
        let (a, b) = (ttf_parser::GlyphId(a), ttf_parser::GlyphId(b));
        for l in self.kern.iter().filter_map(|i| t.lookups.get(*i)) {
            for s in l.subtables.into_iter::<PositioningSubtable>() {
                let PositioningSubtable::Pair(p) = s else { continue };
                let v = match p {
                    PairAdjustment::Format1 { coverage, sets } => coverage.get(a).and_then(|i| sets.get(i)).and_then(|s| s.get(b)),
                    PairAdjustment::Format2 { coverage, classes, matrix } => coverage.get(a).and_then(|_| matrix.get((classes.0.get(a), classes.1.get(b)))),
                };
                if let Some((v, _)) = v { return v.x_advance as f32 / self.units }
            }
        }
        0.0
    }
    /// Simge yazı tipinde sözcüğün karşılığı olan harf
    fn icon(&self, w: &str) -> Option<char> {
        use ttf_parser::gsub::SubstitutionSubtable;
        let f = ttf_parser::Face::parse(self.font.as_slice(), self.at).ok()?;
        let g: Vec<_> = w.chars().map(|c| f.glyph_index(c)).collect::<Option<_>>()?;
        let t = f.tables().gsub?;
        for l in t.lookups.into_iter() {
            for s in l.subtables.into_iter::<SubstitutionSubtable>() {
                let SubstitutionSubtable::Ligature(s) = s else { continue };
                let Some(set) = s.coverage.get(g[0]).and_then(|i| s.ligature_sets.get(i)) else { continue };
                let Some(hit) = set.into_iter().find(|l| l.components.into_iter().eq(g[1..].iter().copied())) else { continue };
                // Aynı çizimin özel alandaki kendi harfi
                return ('\u{e000}'..='\u{f8ff}').chain('\u{f0000}'..='\u{f2fff}').find(|c| f.glyph_index(*c) == Some(hit.glyph));
            }
        }
        None
    }
}

enum Slot {
    Own(Arc<Face>),
    /// Sitenin yazı tipi; onu kullanan sayfa kapanınca boşalır
    Web(Weak<Face>),
}

pub struct Fonts {
    pub db: Arc<fontdb::Database>,
    faces: RwLock<Vec<Slot>>,
    byid: Mutex<HashMap<(fontdb::ID, u16), u16>>,
    names: Mutex<HashMap<(Arc<str>, u16, bool), u16>>,
    /// İçerik özeti → sıra. Aynı içerik hep aynı sırayı alır; önbellekteki harfler bu yüzden karışmaz.
    web: Mutex<HashMap<String, u16>>,
}

const SANS: [&str; 5] = ["Arial", "Helvetica Neue", "Liberation Sans", "Noto Sans", "DejaVu Sans"];
const UI: [&str; 6] = ["Segoe UI", "SF Pro Text", "Helvetica Neue", "Inter", "Noto Sans", "DejaVu Sans"];
const SERIF: [&str; 5] = ["Times New Roman", "Georgia", "Liberation Serif", "Noto Serif", "DejaVu Serif"];
const MONO: [&str; 5] = ["Consolas", "Cascadia Mono", "Menlo", "Liberation Mono", "DejaVu Sans Mono"];
const REST: [&str; 14] = [
    "Segoe UI", "Segoe UI Symbol", "Segoe UI Emoji", "Arial", "Microsoft YaHei", "Yu Gothic", "Malgun Gothic", "Nirmala UI", "Leelawadee UI", "DejaVu Sans", "Noto Sans CJK SC", "Droid Sans Fallback", "Noto Sans Symbols2", "Symbola",
];

impl Fonts {
    pub fn load() -> Arc<Self> {
        let mut db = fontdb::Database::new();
        db.load_system_fonts();
        Arc::new(Self { db: Arc::new(db), faces: RwLock::default(), byid: Mutex::default(), names: Mutex::default(), web: Mutex::default() })
    }
    pub fn face(&self, i: u16) -> Arc<Face> {
        let v = self.faces.read().unwrap();
        let own = || v.iter().find_map(|s| if let Slot::Own(f) = s { Some(f.clone()) } else { None });
        match &v[i as usize] {
            Slot::Own(f) => f.clone(),
            Slot::Web(w) => w.upgrade().or_else(own).expect("yazı tipi yok"),
        }
    }
    /// Sayfayla birlikte yaşayacak bir yüz ekler ya da var olanı bulur
    fn adopt(&self, key: String, make: impl FnOnce() -> Option<Face>) -> Option<(u16, Arc<Face>)> {
        let mut w = self.web.lock().unwrap();
        let old = w.get(&key).copied();
        if let Some(i) = old {
            if let Slot::Web(f) = &self.faces.read().unwrap()[i as usize] {
                if let Some(f) = f.upgrade() { return Some((i, f)) }
            }
        }
        let f = Arc::new(make()?);
        let mut v = self.faces.write().unwrap();
        // Yedeği olmayan sistemde boşalan sıra okunamazdı
        let s = if v.iter().any(|s| matches!(s, Slot::Own(_))) { Slot::Web(Arc::downgrade(&f)) } else { Slot::Own(f.clone()) };
        let i = match old {
            Some(i) => { v[i as usize] = s; i }
            None if v.len() < 60_000 => { v.push(s); (v.len() - 1) as u16 }
            None => return None,
        };
        w.insert(key, i);
        Some((i, f))
    }
    /// Sistemdeki bir yazı tipinin dosyası (`local()`)
    pub fn local(&self, name: &str) -> Option<Vec<u8>> {
        let id = self.db.faces().find(|f| f.index == 0 && (f.post_script_name.eq_ignore_ascii_case(name) || f.families.iter().any(|n| n.0.eq_ignore_ascii_case(name)) && f.weight.0 == 400 && f.style == fontdb::Style::Normal))?.id;
        self.db.with_face_data(id, |d, _| d.to_vec())
    }
    fn open(&self, id: fontdb::ID, weight: u16) -> Option<u16> {
        if let Some(i) = self.byid.lock().unwrap().get(&(id, weight)) {
            return Some(*i);
        }
        let own = self.db.face(id).map_or(400, |f| f.weight.0);
        let f = self.db.with_face_data(id, |d, i| Face::new(d.to_vec(), i, weight, own, false))??;
        let mut v = self.faces.write().unwrap();
        v.push(Slot::Own(Arc::new(f)));
        let i = (v.len() - 1) as u16;
        self.byid.lock().unwrap().insert((id, weight), i);
        Some(i)
    }
    fn query(&self, name: &str, weight: u16, italic: bool) -> Option<u16> {
        let q = fontdb::Query {
            families: &[fontdb::Family::Name(name)],
            weight: fontdb::Weight(weight),
            stretch: fontdb::Stretch::Normal,
            style: if italic { fontdb::Style::Italic } else { fontdb::Style::Normal },
        };
        self.open(self.db.query(&q)?, weight)
    }
    /// `c` harfini içeren ilk yedek yazı tipi. Yalnızca bulunan dosya belleğe alınır.
    fn cover(&self, c: char, weight: u16) -> Option<u16> {
        let has = |id| self.db.with_face_data(id, |d, i| ttf_parser::Face::parse(d, i).is_ok_and(|f| f.glyph_index(c).is_some_and(|g| f.glyph_bounding_box(g).is_some()))).unwrap_or(false);
        let named = REST.iter().filter_map(|n| self.db.query(&fontdb::Query { families: &[fontdb::Family::Name(n)], weight: fontdb::Weight(weight), ..Default::default() }));
        let id = named.into_iter().find(|id| has(*id)).or_else(|| self.db.faces().map(|f| f.id).find(|id| has(*id)))?;
        self.open(id, weight)
    }
    /// Tek bir ailenin sistemdeki karşılığı
    fn named(&self, f: &str, weight: u16, italic: bool) -> Option<u16> {
        let f = f.trim().trim_matches(['"', '\'']);
        let list: &[&str] = match f.to_ascii_lowercase().as_str() {
            "sans-serif" | "ui-sans-serif" => &SANS,
            "system-ui" => &UI,
            "arial" => &["Arial", "Liberation Sans"],
            "times new roman" => &["Times New Roman", "Liberation Serif"],
            "courier new" => &["Courier New", "Liberation Mono"],
            "serif" | "ui-serif" | "times" => &SERIF,
            "monospace" | "ui-monospace" | "courier" => &MONO,
            "helvetica" => &["Helvetica", "Arial", "Liberation Sans"],
            _ => return self.query(f, weight, italic),
        };
        list.iter().find_map(|n| self.query(n, weight, italic))
    }
    pub fn pick(&self, family: &Arc<str>, weight: u16, italic: bool) -> Option<u16> {
        let key = (family.clone(), weight, italic);
        if let Some(i) = self.names.lock().unwrap().get(&key) {
            return Some(*i);
        }
        let mut hit = None;
        for f in crate::css::commas(family).into_iter().chain(["sans-serif"]) {
            hit = self.named(f, weight, italic);
            if hit.is_some() {
                break;
            }
        }
        // Hiçbiri yoksa sistemdeki ilk okunabilir yazı tipi
        let hit = hit.or_else(|| self.db.faces().map(|f| f.id).collect::<Vec<_>>().into_iter().find_map(|id| self.open(id, weight)))?;
        self.names.lock().unwrap().insert(key, hit);
        Some(hit)
    }
}

#[derive(Clone, Copy)]
pub struct Glyph {
    pub face: u16,
    pub id: u16,
    pub adv: f32,
}
pub struct Bitmap {
    pub x: i32,
    pub y: i32,
    pub w: usize,
    pub h: usize,
    pub a: Vec<u8>,
}

/// Her iş parçacığının kendi önbelleği vardır; ölçüm sırasında kilit beklenmez.
pub struct Shaper {
    pub fonts: Arc<Fonts>,
    glyphs: HashMap<(u16, char), Glyph, Build>,
    faces: HashMap<u16, Arc<Face>>,
    picks: HashMap<(Arc<str>, u16, bool), u16>,
    bitmaps: HashMap<(u16, u16, u32, u8), Arc<Bitmap>, Build>,
    pairs: HashMap<(u16, u16, u16), f32, Build>,
    icons: HashMap<(u16, String), Option<char>>,
    /// Sayfanın bildirdiği yazı tipleri
    pub web: Vec<Web>,
    /// Sayfa açık kaldıkça yaşayan yüzler
    pub keep: HashMap<u16, Arc<Face>>,
}

/// Sayfanın `@font-face` bildirimi ve durumu
pub struct Web {
    pub face: crate::css::FontFace,
    pub key: u64,
    /// Bu sayfada bir yazı bunu istedi
    pub asked: bool,
    /// İndirme başladı ya da bitti
    pub sent: bool,
    /// (içerik özeti, dosya, değişken kalınlık mı)
    pub data: Option<(String, Arc<Vec<u8>>, bool)>,
}
impl Web {
    pub fn has(&self, c: char) -> bool {
        within(&self.face.range, c)
    }
}
fn within(r: &Ranges, c: char) -> bool {
    r.is_empty() || r.iter().any(|(a, b)| (*a..=*b).contains(&(c as u32)))
}

impl Shaper {
    pub fn new(fonts: Arc<Fonts>) -> Self {
        Self { fonts, glyphs: HashMap::default(), faces: HashMap::new(), picks: HashMap::new(), bitmaps: HashMap::default(), pairs: HashMap::default(), icons: HashMap::new(), web: vec![], keep: HashMap::new() }
    }
    /// Yazı tipi geldi ya da liste değişti: seçimler yenilenir
    pub fn renew(&mut self) {
        self.picks.clear();
        self.keep.clear();
    }
    pub fn face(&mut self, i: u16) -> Arc<Face> {
        if let Some(f) = self.faces.get(&i) {
            return f.clone();
        }
        let f = self.fonts.face(i);
        // Sitenin yazı tipi burada tutulsaydı sayfa kapanınca silinemezdi
        if !f.web { self.faces.insert(i, f.clone()); }
        f
    }
    /// Sitenin kendi yazı tiplerinden seçim. Harfler sırayla listede aranır; en sonda sistem yazı tipi vardır.
    fn mix(&mut self, family: &Arc<str>, weight: u16, italic: bool) -> Option<u16> {
        if self.web.is_empty() {
            return None;
        }
        let mut chain: Vec<(Ranges, u16, Arc<Face>)> = vec![];
        let (mut any, mut key) = (false, String::new());
        for f in crate::css::commas(family) {
            let name = f.trim().trim_matches(['"', '\'']).to_lowercase();
            // Kalınlık uzaklığı: önce istenen yöndeki en yakın (CSS Fonts 4, 5.2)
            let far = |w: &Web| {
                let (a, b) = w.face.weight;
                let d = if weight < a { (a - weight) as u32 } else if weight > b { (weight - b) as u32 } else { 0 };
                let wrong = d > 0 && if weight > 500 { weight > b } else if weight < 400 { weight < a } else { !(weight < a && a <= 500) && weight < a };
                (w.face.italic != italic, wrong, d)
            };
            let Some(best) = self.web.iter().filter(|w| w.face.family == name).map(far).min() else {
                if let Some(i) = self.fonts.named(f, weight, italic) {
                    chain.push((Ranges::default(), i, self.fonts.face(i)));
                    break;
                }
                continue;
            };
            let fonts = self.fonts.clone();
            for w in self.web.iter_mut().filter(|w| w.face.family == name) {
                if far(w) != best { continue }
                w.asked = true;
                let Some((sum, data, var)) = &w.data else { continue };
                let (a, b) = w.face.weight;
                let (wt, own) = (if *var { weight.clamp(a, b) } else { weight }, b);
                let bold = !*var && wt >= 600 && own < 600;
                let part = format!("{sum}/{}", if *var { wt } else { bold as u16 });
                if let Some((i, f)) = fonts.adopt(part.clone(), || Face::new((**data).clone(), 0, wt, own, true)) {
                    key += &format!("{part}{:?},", w.face.range);
                    chain.push((w.face.range.clone(), i, f));
                    any = true;
                }
            }
        }
        if !any {
            return None;
        }
        let last = self.fonts.pick(family, weight, italic)?;
        if chain.last().is_none_or(|c| c.2.web) { chain.push((Ranges::default(), last, self.fonts.face(last))) }
        // Sistem yazı tiplerinin sırası bu çalışmada değişmez
        key += &chain.iter().map(|c| c.1.to_string()).collect::<Vec<_>>().join("+");
        // Satır ölçüleri boşluk harfini içeren ilk yazı tipinden gelir
        let main = chain.iter().find(|c| within(&c.0, ' ')).unwrap_or(&chain[0]).2.clone();
        let (i, f) = self.fonts.adopt(key, || Some(Face { font: main.font.clone(), at: main.at, units: main.units, asc: main.asc, desc: main.desc, fake: main.fake, kern: vec![], icons: chain[0].2.icons, chain, web: true }))?;
        self.keep.insert(i, f);
        Some(i)
    }
    /// Simge yazı tiplerinde sözcükleri simgeye çevirir
    pub fn iconic(&mut self, face: u16, t: String) -> String {
        let f = self.face(face);
        if !f.icons { return t }
        let Some((_, i, f)) = f.chain.first() else { return t };
        let mut o = String::new();
        for w in t.split_inclusive(char::is_whitespace) {
            let k = w.trim_end();
            let c = if k.len() < 2 || k.len() > 60 { None } else { *self.icons.entry((*i, k.to_string())).or_insert_with(|| f.icon(k)) };
            match c { Some(c) => { o.push(c); o += &w[k.len()..] } None => o += w }
        }
        o
    }
    /// Yazarken bir sonraki harfin önüne eklenecek düzeltme (em) ve harfin kendisi
    pub fn step(&mut self, last: &mut Option<Glyph>, face: u16, c: char) -> (f32, Glyph) {
        let g = self.glyph(face, c);
        let k = match *last {
            Some(p) if p.face == g.face && p.id != 0 && g.id != 0 && c != ' ' => match self.pairs.get(&(g.face, p.id, g.id)) {
                Some(k) => *k,
                None => {
                    if self.pairs.len() > 40_000 { self.pairs.clear() }
                    let k = self.face(g.face).pair(p.id, g.id);
                    let k = if k.abs() < 1.0 { k } else { 0.0 };
                    self.pairs.insert((g.face, p.id, g.id), k);
                    k
                }
            },
            _ => 0.0,
        };
        *last = (c != ' ').then_some(g);
        (k, g)
    }
    pub fn pick(&mut self, family: &Arc<str>, weight: u16, italic: bool) -> u16 {
        let key = (family.clone(), weight, italic);
        if let Some(i) = self.picks.get(&key) {
            return *i;
        }
        let i = self.mix(family, weight, italic).or_else(|| self.fonts.pick(family, weight, italic)).unwrap_or(0);
        self.picks.insert(key, i);
        i
    }
    pub fn glyph(&mut self, face: u16, c: char) -> Glyph {
        if let Some(g) = self.glyphs.get(&(face, c)) {
            return *g;
        }
        let silent = matches!(c, '\u{200b}'..='\u{200f}' | '\u{ad}' | '\u{fe00}'..='\u{fe0f}' | '\u{2060}' | '\u{feff}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') || c.is_control();
        let look = if c == '\u{a0}' || c == '\u{202f}' { ' ' } else { c };
        let mut g = Glyph { face, id: 0, adv: 0.0 };
        if !silent {
            let mut take = |i: u16, me: &mut Self| {
                let f = me.face(i);
                let id = f.font.glyph_id(look);
                let ok = id.0 != 0;
                g = Glyph { face: i, id: id.0, adv: f.font.h_advance_unscaled(id) / f.units };
                ok
            };
            let f = self.face(face);
            let found = if f.chain.is_empty() { take(face, self) } else { f.chain.iter().any(|(r, i, _)| within(r, look) && take(*i, self)) };
            if !found {
                match self.fonts.cover(look, 400) {
                    Some(i) => drop(take(i, self)),
                    None => drop(take(f.chain.last().map_or(face, |c| c.1), self)),
                }
            }
        }
        self.glyphs.insert((face, c), g);
        g
    }
    pub fn width(&mut self, face: u16, size: f32, spacing: f32, s: &str) -> f32 {
        let mut last = None;
        s.chars().map(|c| { let (k, g) = self.step(&mut last, face, c); (k + g.adv) * size + spacing }).sum()
    }
    pub fn bitmap(&mut self, g: Glyph, px: f32, sub: u8) -> Arc<Bitmap> {
        let key = (g.face, g.id, (px * 8.0) as u32, sub);
        if let Some(b) = self.bitmaps.get(&key) {
            return b.clone();
        }
        if self.bitmaps.len() > 6000 {
            self.bitmaps.clear();
        }
        let f = self.face(g.face);
        // ab_glyph ölçeği satır yüksekliğine göredir; em boyuna çevir
        let scale = px * f.font.height_unscaled() / f.units;
        let gl = GlyphId(g.id).with_scale_and_position(scale, ab_glyph::point(sub as f32 / 4.0, 0.0));
        let mut b = Bitmap { x: 0, y: 0, w: 0, h: 0, a: vec![] };
        if let Some(o) = f.font.outline_glyph(gl) {
            let r = o.px_bounds();
            // Bozuk bir dosyadaki dev harf bellek tüketmesin
            if r.width() > 4000.0 || r.height() > 4000.0 {
                let b = Arc::new(b);
                self.bitmaps.insert(key, b.clone());
                return b;
            }
            let (w, h) = (r.width().ceil().min(1200.0) as usize, r.height().ceil().min(1200.0) as usize);
            b = Bitmap { x: r.min.x as i32, y: r.min.y as i32, w, h, a: vec![0; w * h] };
            o.draw(|x, y, c| {
                let i = y as usize * w + x as usize;
                if (x as usize) < w && i < b.a.len() {
                    b.a[i] = (c.clamp(0.0, 1.0) * 255.0) as u8;
                }
            });
        }
        if f.fake && b.w > 0 {
            // Sahte kalın: harfi bir piksel sağa kaydırıp üst üste bindir
            let w = b.w + 1;
            let mut a = vec![0u8; w * b.h];
            for y in 0..b.h {
                for x in 0..w {
                    let at = |x: usize| if x < b.w { b.a[y * b.w + x] } else { 0 };
                    a[y * w + x] = at(x).max(if x > 0 { at(x - 1) } else { 0 });
                }
            }
            (b.w, b.a) = (w, a);
        }
        let b = Arc::new(b);
        self.bitmaps.insert(key, b.clone());
        b
    }
}
