// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Sitelerin kendi yazı tipleri: WOFF2, WOFF ve düz TTF/OTF dosyalarını okunabilir hale getirir.
//! Dosyalar internetten geldiği için her okuma sınır denetimlidir; bozuk dosya `None` verir.
use std::io::Read;

/// Açılmış yazı tipinin en büyük boyu
const MAX: usize = 32 << 20;

#[derive(Clone, Copy)]
struct In<'a>(&'a [u8]);
impl<'a> In<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = (self.0.get(..n)?, self.0.get(n..)?);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_be_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> Option<i16> {
        self.u16().map(|v| v as i16)
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
    }
    /// Değişken uzunluklu sayı (UIntBase128)
    fn base128(&mut self) -> Option<usize> {
        let mut v = 0u32;
        for i in 0..5 {
            let b = self.u8()?;
            if i == 0 && b == 0x80 || v & 0xfe00_0000 != 0 {
                return None;
            }
            v = v << 7 | (b & 0x7f) as u32;
            if b & 0x80 == 0 {
                return Some(v as usize);
            }
        }
        None
    }
    /// 255UInt16
    fn short(&mut self) -> Option<u16> {
        match self.u8()? {
            253 => self.u16(),
            255 => Some(253 + self.u8()? as u16),
            254 => Some(506 + self.u8()? as u16),
            b => Some(b as u16),
        }
    }
}

type Table = ([u8; 4], Vec<u8>);

fn inflate(r: impl Read, max: usize) -> Option<Vec<u8>> {
    let mut o = vec![];
    r.take(max as u64 + 1).read_to_end(&mut o).ok()?;
    (o.len() <= max).then_some(o)
}

/// Tabloları tek bir TTF/OTF dosyasında birleştirir
fn join(flavor: u32, mut t: Vec<Table>) -> Vec<u8> {
    t.sort_by_key(|t| t.0);
    let mut o = flavor.to_be_bytes().to_vec();
    o.extend((t.len() as u16).to_be_bytes());
    o.extend([0; 6]);
    let mut at = 12 + 16 * t.len();
    for (tag, d) in &t {
        o.extend(tag);
        o.extend([0; 4]);
        o.extend((at as u32).to_be_bytes());
        o.extend((d.len() as u32).to_be_bytes());
        at += d.len().next_multiple_of(4);
    }
    for (_, d) in t {
        o.extend(d);
        o.resize(o.len().next_multiple_of(4), 0);
    }
    o
}

/// Dosyanın türünü ilk baytlarından anlar
pub fn sfnt(d: &[u8]) -> Option<Vec<u8>> {
    match d.get(..4)? {
        b"wOF2" => woff2(d),
        b"wOFF" => woff1(d),
        [0, 1, 0, 0] | b"OTTO" | b"true" => (d.len() <= MAX).then(|| d.to_vec()),
        _ => None,
    }
}

fn woff1(d: &[u8]) -> Option<Vec<u8>> {
    let mut r = In(d);
    r.take(4)?;
    let flavor = r.u32()?;
    r.take(4)?;
    let n = r.u16()?;
    r.take(30)?;
    let (mut t, mut all) = (vec![], 0);
    for _ in 0..n {
        let tag = r.take(4)?.try_into().ok()?;
        let (at, len, full) = (r.u32()? as usize, r.u32()? as usize, r.u32()? as usize);
        r.take(4)?;
        all += full;
        if all > MAX {
            return None;
        }
        let raw = d.get(at..at.checked_add(len)?)?;
        let v = if len < full { inflate(flate2::read::ZlibDecoder::new(raw), full)? } else { raw.to_vec() };
        if v.len() != full {
            return None;
        }
        t.push((tag, v));
    }
    Some(join(flavor, t))
}

const TAGS: &[u8; 252] = b"cmapheadhheahmtxmaxpnameOS/2postcvt fpgmglyflocaprepCFF VORGEBDTEBLCgasphdmxkernLTSHPCLTVDMXvheavmtxBASEGDEFGPOSGSUBEBSCJSTFMATHCBDTCBLCCOLRCPALSVG sbixacntavarbdatblocbslncvarfdscfeatfmtxfvargvarhstyjustlcarmortmorxopbdproptrakZapfSilfGlatGlocFeatSill";

fn woff2(d: &[u8]) -> Option<Vec<u8>> {
    let mut r = In(d);
    r.take(4)?;
    let flavor = r.u32()?;
    r.take(4)?;
    let n = r.u16()?;
    r.take(6)?;
    let packed = r.u32()? as usize;
    r.take(24)?;
    // Tek dosyada birden çok yazı tipi (koleksiyon) web'de kullanılmaz
    if &flavor.to_be_bytes() == b"ttcf" || n > 200 {
        return None;
    }
    let (mut dir, mut all) = (vec![], 0usize);
    for _ in 0..n {
        let f = r.u8()?;
        let i = (f & 63) as usize;
        let tag: [u8; 4] = if i == 63 { r.take(4)? } else { &TAGS[i * 4..i * 4 + 4] }.try_into().ok()?;
        let full = r.base128()?;
        // glyf ve loca için 3, ötekiler için 0 "dönüştürülmemiş" demektir
        let changed = if matches!(&tag, b"glyf" | b"loca") { f >> 6 != 3 } else { f >> 6 != 0 };
        let len = if changed { r.base128()? } else { full };
        all = all.checked_add(len)?;
        dir.push((tag, len, changed));
    }
    if all > MAX {
        return None;
    }
    let body = inflate(brotli_decompressor::Decompressor::new(r.take(packed)?, 8192), all)?;
    let mut b = In(&body);
    let (mut t, mut hmtx, mut glyf) = (Vec::<Table>::new(), None, None);
    for (tag, len, changed) in dir {
        let d = b.take(len)?;
        match (&tag, changed) {
            (b"glyf", true) => glyf = Some(d),
            (b"loca", true) => {}
            (b"hmtx", true) => hmtx = Some(d),
            (_, true) => return None,
            _ => t.push((tag, d.to_vec())),
        }
    }
    let mut mins = vec![];
    if let Some(g) = glyf {
        let (glyf, loca, m) = glyphs(g)?;
        mins = m;
        *t.iter_mut().find(|t| &t.0 == b"head")?.1.get_mut(51)? = 1;
        t.retain(|t| !matches!(&t.0, b"glyf" | b"loca"));
        t.push((*b"glyf", glyf));
        t.push((*b"loca", loca));
    }
    if let Some(h) = hmtx {
        let long = t.iter().find(|t| &t.0 == b"hhea").and_then(|t| In(t.1.get(34..)?).u16())? as usize;
        t.push((*b"hmtx", metrics(h, long, &mins)?));
    }
    Some(join(flavor, t))
}

/// Sol boşluk çoğu harfte çizimin sol kenarına eşittir; dosyada yer almadıysa oradan alınır
fn metrics(d: &[u8], long: usize, mins: &[i16]) -> Option<Vec<u8>> {
    let mut r = In(d);
    let f = r.u8()?;
    let mut adv = In(r.take(long * 2)?);
    if long > mins.len() {
        return None;
    }
    let mut o = Vec::with_capacity(mins.len() * 4);
    for (i, m) in mins.iter().enumerate() {
        if i < long {
            o.extend(adv.take(2)?);
        }
        let own = f & if i < long { 1 } else { 2 } == 0;
        o.extend(if own { r.i16()? } else { *m }.to_be_bytes());
    }
    Some(o)
}

/// Dönüştürülmüş harf tablosunu geri kurar: (glyf, loca, harflerin sol kenarı)
fn glyphs(d: &[u8]) -> Option<(Vec<u8>, Vec<u8>, Vec<i16>)> {
    let mut r = In(d);
    r.take(2)?;
    let opt = r.u16()?;
    let n = r.u16()? as usize;
    r.take(2)?;
    let mut size = [0usize; 7];
    for s in &mut size {
        *s = r.u32()? as usize;
    }
    let mut part = |i: usize| r.take(size[i]).map(In);
    let (mut kinds, mut counts, mut flags, mut coords, mut comps, mut boxes, mut code) = (part(0)?, part(1)?, part(2)?, part(3)?, part(4)?, part(5)?, part(6)?);
    let bits = boxes.take(n.div_ceil(32) * 4)?;
    let over = if opt & 1 != 0 { r.take(n.div_ceil(8))? } else { &[] };
    let bit = |b: &[u8], i: usize| b.get(i / 8).is_some_and(|b| b & 0x80 >> (i % 8) != 0);
    let (mut o, mut loca, mut mins) = (Vec::<u8>::new(), Vec::with_capacity(n * 4 + 4), Vec::with_capacity(n));
    for i in 0..n {
        loca.extend((o.len() as u32).to_be_bytes());
        let kind = kinds.i16()?;
        let mut own = if bit(bits, i) { Some([boxes.i16()?, boxes.i16()?, boxes.i16()?, boxes.i16()?]) } else { None };
        match kind {
            0 => {
                if own.is_some() { return None }
                mins.push(0);
                continue;
            }
            1.. => {
                let (mut ends, mut m) = (vec![], 0usize);
                for _ in 0..kind {
                    m += counts.short()? as usize;
                    ends.extend((m.checked_sub(1)? as u16).to_be_bytes());
                }
                if m > 65_535 { return None }
                let fl = flags.take(m)?;
                let (mut x, mut y) = (0i32, 0i32);
                let (mut xs, mut ys) = (Vec::with_capacity(m * 2), Vec::with_capacity(m * 2));
                let mut lim = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
                for f in fl {
                    let (dx, dy) = step(f & 0x7f, &mut coords)?;
                    (x, y) = (x + dx, y + dy);
                    if x.abs().max(y.abs()) > 32_767 { return None }
                    lim = [lim[0].min(x), lim[1].min(y), lim[2].max(x), lim[3].max(y)];
                    xs.extend((dx as i16).to_be_bytes());
                    ys.extend((dy as i16).to_be_bytes());
                }
                let b = *own.get_or_insert(lim.map(|v| v as i16));
                let ins = coords.short()?;
                o.extend(kind.to_be_bytes());
                b.iter().for_each(|v| o.extend(v.to_be_bytes()));
                o.extend(ends);
                o.extend(ins.to_be_bytes());
                o.extend(code.take(ins as usize)?);
                o.extend(fl.iter().enumerate().map(|(k, f)| (f >> 7 ^ 1) | if k == 0 && bit(over, i) { 0x40 } else { 0 }));
                o.extend(xs);
                o.extend(ys);
                mins.push(b[0]);
            }
            _ => {
                let b = own?;
                o.extend((-1i16).to_be_bytes());
                b.iter().for_each(|v| o.extend(v.to_be_bytes()));
                let mut ins = false;
                loop {
                    let f = In(comps.0).u16()?;
                    let more = match f { f if f & 8 != 0 => 2, f if f & 0x40 != 0 => 4, f if f & 0x80 != 0 => 8, _ => 0 };
                    o.extend(comps.take(4 + if f & 1 != 0 { 4 } else { 2 } + more)?);
                    ins |= f & 0x100 != 0;
                    if f & 0x20 == 0 { break }
                }
                if ins {
                    let k = coords.short()?;
                    o.extend(k.to_be_bytes());
                    o.extend(code.take(k as usize)?);
                }
                mins.push(b[0]);
            }
        }
        o.resize(o.len().next_multiple_of(4), 0);
        if o.len() > MAX { return None }
    }
    loca.extend((o.len() as u32).to_be_bytes());
    Some((o, loca, mins))
}

/// Sıkıştırılmış nokta adımı (WOFF2 belirtimi, 5.2)
fn step(f: u8, r: &mut In) -> Option<(i32, i32)> {
    let sign = |f: i32, v: i32| if f & 1 != 0 { v } else { -v };
    let f = f as i32;
    let mut b = || r.u8().map(|v| v as i32);
    Some(match f {
        0..=9 => (0, sign(f, ((f & 14) << 7) + b()?)),
        10..=19 => (sign(f, (((f - 10) & 14) << 7) + b()?), 0),
        20..=83 => {
            let (k, v) = (f - 20, b()?);
            (sign(f, 1 + (k & 0x30) + (v >> 4)), sign(f >> 1, 1 + ((k & 0x0c) << 2) + (v & 15)))
        }
        84..=119 => {
            let (k, x, y) = (f - 84, b()?, b()?);
            (sign(f, 1 + ((k / 12) << 8) + x), sign(f >> 1, 1 + (((k % 12) >> 2) << 8) + y))
        }
        120..=123 => {
            let (x, m, y) = (b()?, b()?, b()?);
            (sign(f, (x << 4) + (m >> 4)), sign(f >> 1, ((m & 15) << 8) + y))
        }
        _ => {
            let (x, x2, y, y2) = (b()?, b()?, b()?, b()?);
            (sign(f, (x << 8) + x2), sign(f >> 1, (y << 8) + y2))
        }
    })
}

/// Bütün harfler çizilebiliyor mu? İç içe parçalarla işlemciyi kilitleyen dosyalar burada zaman aşımına uğrar,
/// böylece pencereyi çizen iş parçacığına hiç ulaşmaz.
pub fn sound(d: &[u8]) -> bool {
    struct Count(usize);
    impl ttf_parser::OutlineBuilder for Count {
        fn move_to(&mut self, _: f32, _: f32) { self.0 += 1 }
        fn line_to(&mut self, _: f32, _: f32) { self.0 += 1 }
        fn quad_to(&mut self, _: f32, _: f32, _: f32, _: f32) { self.0 += 1 }
        fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) { self.0 += 1 }
        fn close(&mut self) {}
    }
    let Ok(f) = ttf_parser::Face::parse(d, 0) else { return false };
    (0..f.number_of_glyphs()).all(|g| {
        let mut c = Count(0);
        f.outline_glyph(ttf_parser::GlyphId(g), &mut c);
        c.0 < 60_000
    }) && f.number_of_glyphs() > 0
}

#[cfg(test)]
pub mod tests {
    use super::*;

    fn be(v: &[i32]) -> Vec<u8> {
        v.iter().flat_map(|v| (*v as i16).to_be_bytes()).collect()
    }
    /// Sıkıştırmasız brotli bloğu
    fn stored(d: &[u8]) -> Vec<u8> {
        let v = (d.len() as u32 - 1) << 4 | 1 << 20;
        let mut o = v.to_le_bytes()[..3].to_vec();
        o.extend(d);
        o.push(3);
        o
    }
    /// Üç harflik yazı tipi: boş, `a` = 1000 birimlik dolu kare, `b` = iki kare yan yana. Genişlikler 1000 ve 2000.
    pub fn sample() -> Vec<u8> {
        let mut head = vec![0u8; 54];
        head[..4].copy_from_slice(&[0, 1, 0, 0]);
        head[12..16].copy_from_slice(&0x5f0f_3cf5u32.to_be_bytes());
        head[18..20].copy_from_slice(&1000u16.to_be_bytes());
        let mut hhea = vec![0u8; 36];
        hhea[..4].copy_from_slice(&[0, 1, 0, 0]);
        hhea[4..8].copy_from_slice(&be(&[800, -200]));
        hhea[34..36].copy_from_slice(&be(&[3]));
        let maxp = be(&[0, 0x5000, 3]);
        let cmap = be(&[0, 1, 3, 1, 0, 12, 6, 14, 0, 97, 2, 1, 2]);
        // Yalnızca genişlikler; sol boşluklar çizimden gelir
        let mut hmtx = vec![3];
        hmtx.extend(be(&[500, 1000, 2000]));
        let point = |x: i32, y: i32| { let f = 124 | (x >= 0) as u8 | ((y >= 0) as u8) << 1; (f, [(x.abs() >> 8) as u8, x.abs() as u8, (y.abs() >> 8) as u8, y.abs() as u8]) };
        let p = [point(0, 0), point(0, 800), point(1000, 0), point(0, -800)];
        let flags: Vec<u8> = p.iter().map(|p| p.0).collect();
        let mut coords: Vec<u8> = p.iter().flat_map(|p| p.1).collect();
        coords.push(0);
        let comp = be(&[0x0023, 1, 0, 0, 0x0003, 1, 1000, 0]);
        let mut boxes = vec![0x20, 0, 0, 0];
        boxes.extend(be(&[0, 0, 2000, 800]));
        let parts = [be(&[0, 1, -1]), vec![4], flags, coords, comp, boxes, vec![]];
        let mut glyf = be(&[0, 0, 3, 1]);
        parts.iter().for_each(|p| glyf.extend((p.len() as u32).to_be_bytes()));
        parts.iter().for_each(|p| glyf.extend(p));
        // (etiket sırası, dönüşüm, veri)
        let t: [(u8, u8, &[u8]); 7] = [(0, 0, &cmap), (1, 0, &head), (2, 0, &hhea), (3, 1, &hmtx), (4, 0, &maxp), (10, 0, &glyf), (11, 0, &[])];
        let (mut dir, mut body) = (vec![], vec![]);
        for (i, k, d) in t {
            dir.push(i | k << 6);
            let len = [0x80 | (d.len() >> 7) as u8, d.len() as u8 & 0x7f];
            let len = if d.len() < 128 { &len[1..] } else { &len[..] };
            dir.extend(len);
            if k == 1 || i >= 10 { dir.extend(len) }
            body.extend(d);
        }
        let z = stored(&body);
        let mut o = b"wOF2\0\x01\0\0\0\0\0\0".to_vec();
        o.extend(be(&[7, 0, 0, 0]));
        o.extend((z.len() as u32).to_be_bytes());
        o.extend([0; 24]);
        o.extend(dir);
        o.extend(z);
        o
    }

    #[test]
    fn woff2_round() {
        assert_eq!(TAGS.len(), 63 * 4);
        let d = sfnt(&sample()).expect("açılmadı");
        assert!(sound(&d));
        let f = ttf_parser::Face::parse(&d, 0).unwrap();
        let (a, b) = (f.glyph_index('a').unwrap(), f.glyph_index('b').unwrap());
        assert_eq!((a.0, b.0, f.glyph_hor_advance(a), f.glyph_hor_advance(b)), (1, 2, Some(1000), Some(2000)));
        assert_eq!((f.glyph_hor_side_bearing(a), f.units_per_em(), f.ascender()), (Some(0), 1000, 800));
        let r = f.glyph_bounding_box(a).unwrap();
        assert_eq!((r.x_min, r.y_min, r.x_max, r.y_max), (0, 0, 1000, 800));
        assert_eq!(f.glyph_bounding_box(b).unwrap().x_max, 2000);
    }
    #[test]
    fn woff1_round() {
        use std::io::Write;
        let ttf = sfnt(&sample()).unwrap();
        let mut r = In(&ttf[4..]);
        let n = r.u16().unwrap();
        r.take(6).unwrap();
        let (mut dir, mut data): (Vec<u8>, Vec<u8>) = (vec![], vec![]);
        for _ in 0..n {
            dir.extend(r.take(4).unwrap());
            r.take(4).unwrap();
            let (at, len) = (r.u32().unwrap() as usize, r.u32().unwrap() as usize);
            let raw = &ttf[at..at + len];
            let mut z = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
            z.write_all(raw).unwrap();
            let z = z.finish().unwrap();
            let z = if z.len() < len { &z[..] } else { raw };
            for v in [44 + 20 * n as usize + data.len(), z.len(), len, 0] { dir.extend((v as u32).to_be_bytes()) }
            data.extend(z);
        }
        let mut o = b"wOFF\0\x01\0\0\0\0\0\0".to_vec();
        o.extend(n.to_be_bytes());
        o.extend([0; 30]);
        o.extend(dir);
        o.extend(data);
        assert_eq!(sfnt(&o).unwrap(), ttf);
    }
    #[test]
    fn broken_files() {
        let s = sample();
        // Yarım dosya, bozulmuş her bayt: çökmeden ya açılır ya da reddedilir
        for i in 0..s.len() {
            drop(sfnt(&s[..i]).map(|d| sound(&d)));
            for v in [0, 0x7f, 0xff, s[i] ^ 1, s[i] ^ 0x80] {
                let mut t = s.clone();
                t[i] = v;
                drop(sfnt(&t).map(|d| sound(&d)));
            }
        }
        assert!(sfnt(b"").is_none() && sfnt(b"<html>").is_none());
    }
}
