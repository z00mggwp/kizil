// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Kızıl: kendi tarayıcı motorumuz ve gerektiğinde işletim sisteminin motoru, aynı pencerede.
//! HTML, CSS, belge, yerleşim, çizim ve ağ katmanı Rust ile yazıldı; JavaScript dilini Boa yorumlar.
#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]
mod ads;
mod canvas;
mod css;
mod dom;
mod html;
mod import;
mod intro;
mod layout;
mod media;
mod net;
mod own;
mod page;
mod paint;
mod store;
mod style;
mod text;
mod ui;
mod vault;
mod update;
mod web;

/// Toplam bellek sayacı: betiklerin bilgisayarı doldurmasını önler. Üst sınıra gelinirse program kapanır, sekmeler sonraki açılışta geri gelir.
#[global_allocator]
pub static MEM: cap::Cap<std::alloc::System> = cap::Cap::new(std::alloc::System, if cfg!(target_pointer_width = "64") { 4 << 30 } else { 1 << 30 });

pub const VERSION: &str = concat!("Kizil V.", env!("CARGO_PKG_VERSION"));
/// KızılFire'ın kendi sürümü; programın sürümünden bağımsızdır, motor değişince elle yükseltilir
pub const ENGINE: &str = "2.3.3";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "cek")]
    if args.first().is_some_and(|a| a == "--cek") {
        return shot(&args[1..]);
    }
    // Beklenmeyen hatalar kayıt dosyasına yazılır; ekrana ya da internete bir şey gitmez
    std::panic::set_hook(Box::new(|i| store::log(&i.to_string())));
    let first = args.into_iter().next();
    if store::pass(first.as_deref().unwrap_or_default()) { return }
    web::prepare();
    ui::run(first);
}

/// Pencere açmadan sayfanın görüntüsünü alır (Chrome ile karşılaştırma testleri için).
#[cfg(feature = "cek")]
fn shot(a: &[String]) {
    use std::{sync::{mpsc, Arc}, time::{Duration, Instant}};
    let (w, h): (f32, f32) = (a[2].parse().unwrap(), a[3].parse().unwrap());
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let ctx = Arc::new(page::Ctx { net: net::Net::new("system"), fonts: text::Fonts::load(), rt: rt.handle().clone(), js: std::sync::atomic::AtomicBool::new(std::env::var_os("BETIKSIZ").is_none()), shelf: Default::default() });
    let (tx, rx) = mpsc::channel();
    let p = page::start(ctx.clone(), false, move |e| drop(tx.send(e)));
    let t = Instant::now();
    p.send(page::Cmd::Size(w, h, 1.0)).unwrap();
    p.send(page::Cmd::Go(net::Req { url: url::Url::parse(&a[0]).unwrap(), kind: net::Kind::Page, body: None, from: None, extra: None })).unwrap();
    let (mut last, mut done) = (None, None);
    // TIKLA="x,y;x,y": sayfa oturduktan sonra sırayla tıklar; "=metin" yazar
    let mut todo: std::collections::VecDeque<String> = std::env::var("TIKLA").unwrap_or_default().split(';').filter(|s| !s.is_empty()).map(String::from).collect();
    let calm_ms: u64 = std::env::var("BEKLE").ok().and_then(|b| b.parse().ok()).unwrap_or(1600);
    let mut end = Instant::now() + Duration::from_secs(25);
    loop {
        let calm = done.is_some() && Instant::now() > end;
        match if calm { Err(mpsc::RecvTimeoutError::Timeout) } else { rx.recv_timeout(Duration::from_millis(if done.is_some() { calm_ms } else { 20_000 })) } {
            Ok(page::Ev::Scene(s)) => { eprintln!("sahne {:?} öğe {} resim {} boy {} odak {:?} canlı {}", t.elapsed(), s.list.items.len(), s.pics.len(), s.h, s.focus, s.live); last = Some(s) }
            Ok(page::Ev::Progress(p)) if p >= 1.0 => { done = Some(()); end = Instant::now() + Duration::from_millis(calm_ms.max(4000)) }
            Ok(page::Ev::Title(t)) => eprintln!("başlık {t}"),
            Ok(page::Ev::Error(_, e)) => { eprintln!("hata {e}"); return }
            Ok(page::Ev::Need(e, must)) => eprintln!("{}: {e}", if must { "TAM MOTOR" } else { "öneri" }),
            Ok(page::Ev::Say(e)) => eprintln!("ileti: {e}"),
            Ok(page::Ev::Moved(u, n)) => eprintln!("adres {u} yeni={n}"),
            Ok(page::Ev::Open(r, n)) => { eprintln!("aç {} yeni={n} gövde={:?}", r.url, r.body.as_ref().map(|b| String::from_utf8_lossy(b).into_owned())); if !n { p.send(page::Cmd::Go(r)).unwrap() } }
            Ok(page::Ev::Crash) => { eprintln!("ÇÖKTÜ"); return }
            Ok(_) => {}
            Err(_) => match (todo.pop_front(), &last) {
                (Some(c), Some(s)) => {
                    end = Instant::now() + Duration::from_secs(3);
                    if let Some(x) = c.strip_prefix('=') { x.chars().for_each(|c| p.send(page::Cmd::Text(c.into())).unwrap()) } else if let Some(x) = c.strip_prefix('~') {
                        // ~x,y,uzaklık: noktanın altındaki alanı kaydırır
                        let v: Vec<f32> = x.split(',').map(|v| v.parse().unwrap()).collect();
                        let a = s.list.areas.iter().rev().find(|a| a.vis.has(v[0], v[1]) && a.max.1 > 0.0);
                        eprintln!("kaydır {:?}", a.map(|a| (a.node, a.at, a.max)));
                        if let Some(a) = a { p.send(page::Cmd::Roll(a.node, a.at.0, a.at.1 + v[2])).unwrap() }
                    } else if c == "!" { p.send(page::Cmd::Key(page::Key::Enter)).unwrap() } else {
                        let (x, y) = c.split_once(',').map(|(a, b)| (a.parse::<f32>().unwrap(), b.parse::<f32>().unwrap())).unwrap();
                        let node = s.list.hits.iter().rev().find(|h| h.0.has(x, y)).map(|h| h.1);
                        eprintln!("tık {x},{y} → {node:?}");
                        p.send(page::Cmd::Click { node, x, y, new: false }).unwrap();
                    }
                }
                _ => break,
            },
        }
    }
    let peak = std::fs::read_to_string("/proc/self/status").ok().and_then(|s| s.lines().find_map(|l| l.strip_prefix("VmHWM:")?.trim().strip_suffix(" kB")?.trim().parse::<u64>().ok()));
    eprintln!("bellek {} MB, en çok {} MB", MEM.allocated() >> 20, peak.unwrap_or(0) >> 10);
    let Some(s) = last else { eprintln!("sahne yok"); return };
    let mut c = paint::Canvas::new(w as usize, h as usize);
    let mut sh = text::Shaper::new(ctx.fonts.clone());
    c.rect(paint::R::new(0.0, 0.0, w, h), s.back, [0.0; 4]);
    let t = Instant::now();
    c.draw(&s.list.items, &mut sh, &s.pics, 1.0, 0.0, 0.0);
    c.draw(&s.list.fixed, &mut sh, &s.pics, 1.0, 0.0, 0.0);
    eprint!("çizim ilk {:?}", t.elapsed());
    let t = Instant::now();
    for i in 0..20 {
        c.rect(paint::R::new(0.0, 0.0, w, h), s.back, [0.0; 4]);
        c.draw(&s.list.items, &mut sh, &s.pics, 1.0, 0.0, -20.0 * i as f32);
        c.draw(&s.list.fixed, &mut sh, &s.pics, 1.0, 0.0, 0.0);
    }
    eprintln!(" kaydırırken kare başına {:?}", t.elapsed() / 20);
    c.rect(paint::R::new(0.0, 0.0, w, h), s.back, [0.0; 4]);
    c.draw(&s.list.items, &mut sh, &s.pics, 1.0, 0.0, 0.0);
    c.draw(&s.list.fixed, &mut sh, &s.pics, 1.0, 0.0, 0.0);
    image::RgbImage::from_fn(w as u32, h as u32, |x, y| { let p = c.px[y as usize * c.w + x as usize]; image::Rgb([(p >> 16) as u8, (p >> 8) as u8, p as u8]) }).save(&a[1]).unwrap();
}
