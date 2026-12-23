// SPDX-License-Identifier: GPL-3.0-only
//! MP4 oynatıcı: kutuları `re_mp4` ayırır, H.264 görüntüyü OpenH264, AAC sesi `symphonia` çözer,
//! ses `cpal` ile çalınır. Her oynayan video kendi iş parçacığındadır; sayfaya yalnızca hazır kareler gider.
use openh264::{decoder::{Decoder, DecoderConfig, Flush}, formats::YUVSource};
use std::{
    collections::VecDeque,
    sync::{atomic::{AtomicBool, AtomicU64, Ordering, Ordering::Relaxed}, mpsc, Arc, Mutex},
    time::{Duration, Instant},
};
use symphonia::core::{audio::SampleBuffer, codecs::{CodecParameters, DecoderOptions, CODEC_TYPE_AAC}, formats::Packet};

/// İndirilecek en büyük video
pub const LARGEST: usize = 200 << 20;
/// En büyük görüntü alanı (4K)
const PIXELS: u32 = 3840 * 2160;

#[derive(Clone, Copy)]
struct Sample { at: usize, len: usize, time: f64 }

struct Sound { samples: Vec<Sample>, config: [u8; 2], rate: u32, channels: usize }

pub struct Movie {
    data: Vec<u8>,
    video: Vec<Sample>,
    /// Her karenin gösterim zamanı, sıralı (B kareleri dosyada gösterim sırasıyla durmaz)
    shown: Vec<f64>,
    /// Çözücüye ilk verilen SPS ve PPS (Annex B)
    header: Vec<u8>,
    nal: usize,
    sound: Option<Sound>,
    pub w: u32,
    pub h: u32,
    pub secs: f64,
}

pub fn open(data: Vec<u8>) -> Result<Movie, String> {
    let mp4 = re_mp4::Mp4::read_bytes(&data).map_err(|e| format!("MP4 okunamadı: {e}"))?;
    let (mut video, mut sound) = (None, None);
    for t in mp4.tracks().values() {
        let list = || -> Option<Vec<Sample>> {
            t.samples.iter().map(|s| {
                let (at, len) = (usize::try_from(s.offset).ok()?, usize::try_from(s.size).ok()?);
                (at.checked_add(len)? <= data.len()).then(|| Sample { at, len, time: s.composition_timestamp as f64 / s.timescale.max(1) as f64 })
            }).collect()
        };
        match &t.trak(&mp4).mdia.minf.stbl.stsd.contents {
            re_mp4::StsdBoxContent::Avc1(b) if video.is_none() => {
                let c = &b.avcc.contents;
                let mut header = vec![];
                for n in c.sequence_parameter_sets.iter().chain(&c.picture_parameter_sets) {
                    header.extend([0, 0, 0, 1]);
                    header.extend(&n.bytes);
                }
                let size = (b.width as u32, b.height as u32);
                video = Some((list().ok_or("video örnekleri dosyanın dışında")?, header, (c.length_size_minus_one & 3) as usize + 1, size));
            }
            re_mp4::StsdBoxContent::Mp4a(a) if sound.is_none() => {
                let Some(e) = &a.esds else { continue };
                let d = &e.es_desc.dec_config.dec_specific;
                const RATES: [u32; 13] = [96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350];
                let (Some(&rate), true, Some(samples)) = (RATES.get(d.freq_index as usize), (1..=2).contains(&d.chan_conf), list()) else { continue };
                // Yalnızca AAC-LC çözülür; HE-AAC'nin temel katmanı da LC'dir
                sound = Some(Sound { samples, config: [(2 << 3) | (d.freq_index >> 1), ((d.freq_index & 1) << 7) | (d.chan_conf << 3)], rate, channels: d.chan_conf as usize });
            }
            _ => {}
        }
    }
    let (video, header, nal, (w, h)) = video.ok_or("H.264 görüntü yok")?;
    if video.is_empty() || w == 0 || h == 0 || w.saturating_mul(h) > PIXELS {
        return Err("video boyutu desteklenmiyor".into());
    }
    let mut shown: Vec<f64> = video.iter().map(|s| s.time).collect();
    shown.sort_by(f64::total_cmp);
    let secs = shown.last().copied().unwrap_or(0.0);
    Ok(Movie { data, video, shown, header, nal, sound, w, h, secs })
}

type Frame = (f64, Vec<u8>, u32, u32);

/// Görüntü çözücü. Her çözmeden sonra boşaltma kapalıdır: B karelerini OpenH264 kendisi gösterim
/// sırasına koyar, zamanlar da sırayla verilir.
struct Pictures { d: Decoder, next: usize, out: usize, ready: VecDeque<Frame>, flushed: bool }

impl Pictures {
    fn new() -> Result<Self, String> {
        let d = Decoder::with_api_config(openh264::OpenH264API::from_source(), DecoderConfig::new().flush_after_decode(Flush::NoFlush)).map_err(|e| e.to_string())?;
        Ok(Self { d, next: 0, out: 0, ready: VecDeque::new(), flushed: false })
    }
    fn keep(shown: &[f64], out: &mut usize, ready: &mut VecDeque<Frame>, y: &impl YUVSource, rgba: impl FnOnce(&mut [u8])) {
        let (w, h) = y.dimensions();
        if w == 0 || h == 0 || w * h > PIXELS as usize {
            return;
        }
        let mut p = vec![0; w * h * 4];
        rgba(&mut p);
        let time = shown.get(*out).or(shown.last()).copied().unwrap_or(0.0);
        *out += 1;
        ready.push_back((time, p, w as u32, h as u32));
    }
    /// Bir sonraki kare; dosya bittiyse None
    fn next(&mut self, m: &Movie) -> Option<Frame> {
        while self.ready.is_empty() {
            let Some(s) = m.video.get(self.next) else {
                if std::mem::replace(&mut self.flushed, true) { return None }
                for y in self.d.flush_remaining().ok()? {
                    Self::keep(&m.shown, &mut self.out, &mut self.ready, &y, |p| y.write_rgba8(p));
                }
                continue;
            };
            let mut unit = if self.next == 0 { m.header.clone() } else { vec![] };
            self.next += 1;
            let mut b = &m.data[s.at..s.at + s.len];
            while b.len() > m.nal {
                let n = b[..m.nal].iter().fold(0usize, |n, x| n << 8 | *x as usize).min(b.len() - m.nal);
                unit.extend([0, 0, 0, 1]);
                unit.extend(&b[m.nal..m.nal + n]);
                b = &b[m.nal + n..];
            }
            // Bozuk kare atlanır, oynatma sürer
            if let Ok(Some(y)) = self.d.decode(&unit) {
                Self::keep(&m.shown, &mut self.out, &mut self.ready, &y, |p| y.write_rgba8(p));
            }
        }
        self.ready.pop_front()
    }
}

/// Ses çıkışı. Çalınan örnek sayısı aynı zamanda videonun saatidir.
struct Speaker {
    queue: Arc<Mutex<VecDeque<f32>>>,
    played: Arc<AtomicU64>,
    stream: cpal::Stream,
    rate: u32,
    channels: usize,
    d: Box<dyn symphonia::core::codecs::Decoder>,
    next: usize,
}

impl Speaker {
    fn new(s: &Sound) -> Option<Self> {
        use cpal::traits::{DeviceTrait, HostTrait};
        let device = cpal::default_host().default_output_device()?;
        let config = device.default_output_config().ok()?;
        let (rate, channels) = (config.sample_rate().0, config.channels() as usize);
        if rate == 0 || channels == 0 { return None }
        let queue = Arc::new(Mutex::new(VecDeque::<f32>::new()));
        let played = Arc::new(AtomicU64::new(0));
        macro_rules! out {
            ($t:ty) => {{
                let (q, n) = (queue.clone(), played.clone());
                device.build_output_stream(&config.config(), move |out: &mut [$t], _: &_| {
                    let mut q = q.lock().unwrap_or_else(|e| e.into_inner());
                    let mut got = 0;
                    for x in out.iter_mut() {
                        *x = cpal::Sample::from_sample(q.pop_front().inspect(|_| got += 1).unwrap_or(0.0));
                    }
                    n.fetch_add(got / channels as u64, Relaxed);
                }, |_| {}, None).ok()?
            }};
        }
        let stream = match config.sample_format() {
            cpal::SampleFormat::F32 => out!(f32),
            cpal::SampleFormat::I16 => out!(i16),
            cpal::SampleFormat::U16 => out!(u16),
            _ => return None,
        };
        let mut p = CodecParameters::new();
        p.for_codec(CODEC_TYPE_AAC).with_sample_rate(s.rate).with_extra_data(Box::new(s.config));
        let d = symphonia::default::get_codecs().make(&p, &DecoderOptions::default()).ok()?;
        Some(Self { queue, played, stream, rate, channels, d, next: 0 })
    }
    /// Kuyrukta yarım saniyelik ses hazır tutulur
    fn fill(&mut self, m: &Movie, s: &Sound) {
        while self.queue.lock().unwrap_or_else(|e| e.into_inner()).len() < self.rate as usize * self.channels / 2 {
            let Some(x) = s.samples.get(self.next) else { return };
            self.next += 1;
            let packet = Packet::new_from_slice(0, 0, 1024, &m.data[x.at..x.at + x.len]);
            let Ok(a) = self.d.decode(&packet) else { continue };
            let mut b = SampleBuffer::<f32>::new(a.capacity() as u64, *a.spec());
            b.copy_interleaved_ref(a);
            let pcm = convert(b.samples(), s.channels, s.rate, self.channels, self.rate);
            self.queue.lock().unwrap_or_else(|e| e.into_inner()).extend(pcm);
        }
    }
    fn time(&self) -> f64 {
        self.played.load(Relaxed) as f64 / self.rate as f64
    }
}

/// Kanal sayısını ve örnekleme hızını aygıtınkine çevirir (doğrusal ara değer)
fn convert(x: &[f32], from_ch: usize, from: u32, to_ch: usize, to: u32) -> Vec<f32> {
    let frames = x.len() / from_ch.max(1);
    if frames == 0 { return vec![] }
    let n = (frames as u64 * to as u64 / from.max(1) as u64) as usize;
    let mut o = Vec::with_capacity(n * to_ch);
    for i in 0..n {
        let p = i as f64 * from as f64 / to as f64;
        let (a, f) = (p as usize, p.fract() as f32);
        let b = (a + 1).min(frames - 1);
        for c in 0..to_ch {
            let c = c.min(from_ch - 1);
            o.push(x[a * from_ch + c] * (1.0 - f) + x[b * from_ch + c] * f);
        }
    }
    o
}

pub enum Ctl { Play, Pause }

/// Son hazır kare; sayfa alana kadar yenisi üstüne yazılır, kuyruk birikmez
pub type Slot = Arc<Mutex<Option<(Vec<u8>, u32, u32)>>>;

pub struct Player {
    ctl: mpsc::Sender<Ctl>,
    pub slot: Slot,
    /// Video sona erdi
    pub ended: Arc<AtomicBool>,
    pub playing: bool,
    pub movie: Arc<Movie>,
    /// Ekranda duran kare
    pub frame: Option<(Vec<u8>, u32, u32)>,
}

impl Player {
    /// `ring`: yuvada yeni kare var. false dönerse oynatıcı kapanır.
    pub fn new(movie: Arc<Movie>, muted: bool, ring: impl Fn() -> bool + Send + 'static) -> Self {
        let (ctl, rx) = mpsc::channel();
        let slot = Slot::default();
        let ended = Arc::new(AtomicBool::new(false));
        let (m, out, end) = (movie.clone(), slot.clone(), ended.clone());
        drop(std::thread::Builder::new().name("video".into()).spawn(move || run(&m, muted, &rx, &out, &end, &ring)));
        Self { ctl, slot, ended, playing: false, movie, frame: None }
    }
    pub fn set(&mut self, play: bool) {
        self.playing = play;
        let _ = self.ctl.send(if play { Ctl::Play } else { Ctl::Pause });
    }
}

fn run(m: &Movie, muted: bool, rx: &mpsc::Receiver<Ctl>, slot: &Slot, ended: &AtomicBool, ring: &impl Fn() -> bool) {
    use cpal::traits::StreamTrait;
    let show = |p: Vec<u8>, w, h| {
        let empty = slot.lock().unwrap_or_else(|e| e.into_inner()).replace((p, w, h)).is_none();
        !empty || ring()
    };
    let Ok(mut pictures) = Pictures::new() else { return };
    // İlk kare hemen gösterilir
    let mut held = pictures.next(m);
    if let Some((_, p, w, h)) = &held {
        if !show(p.clone(), *w, *h) { return }
    }
    let mut speaker = m.sound.as_ref().filter(|_| !muted).and_then(Speaker::new);
    let (mut playing, mut base, mut since) = (false, 0.0, Instant::now());
    loop {
        // Ses yoksa ya da bittiyse saat bilgisayarınkidir
        let now = base + if playing { since.elapsed().as_secs_f64() } else { 0.0 };
        let now = match (&speaker, &m.sound) {
            (Some(s), Some(a)) if s.next < a.samples.len() => s.time(),
            _ => now,
        };
        let wait = match (&held, playing) {
            (Some((t, ..)), true) => Duration::from_secs_f64((t - now).clamp(0.0, 0.02)),
            _ => Duration::from_secs(3600),
        };
        match rx.recv_timeout(wait) {
            Ok(Ctl::Play) if !playing => {
                // Sona gelmişse baştan
                if held.is_none() {
                    let Ok(p) = Pictures::new() else { return };
                    pictures = p;
                    held = pictures.next(m);
                    base = 0.0;
                    speaker = m.sound.as_ref().filter(|_| !muted).and_then(Speaker::new);
                }
                playing = true;
                since = Instant::now();
                if let (Some(s), Some(a)) = (&mut speaker, &m.sound) {
                    s.fill(m, a);
                    if s.stream.play().is_err() { speaker = None }
                }
            }
            Ok(Ctl::Pause) if playing => {
                playing = false;
                base = now;
                if let Some(s) = &speaker { let _ = s.stream.pause(); }
            }
            Ok(_) | Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        if !playing { continue }
        if let (Some(s), Some(a)) = (&mut speaker, &m.sound) { s.fill(m, a) }
        // Zamanı gelen kare gösterilir; geride kalındıysa aradakiler atlanır
        let now = match (&speaker, &m.sound) {
            (Some(s), Some(a)) if s.next < a.samples.len() => s.time(),
            _ => base + since.elapsed().as_secs_f64(),
        };
        let mut due = None;
        while held.as_ref().is_some_and(|f| f.0 <= now) {
            due = held.take();
            held = pictures.next(m);
        }
        if let Some((_, p, w, h)) = due {
            if !show(p, w, h) { return }
        }
        if held.is_none() {
            (playing, base) = (false, m.secs);
            ended.store(true, Ordering::Release);
            if !ring() { return }
        }
    }
}

/// Kareyi ekrandaki boyuna getirir
pub fn scale(p: &[u8], w: u32, h: u32, to_w: u32, to_h: u32) -> Vec<[u8; 4]> {
    let mut o = Vec::with_capacity(to_w as usize * to_h as usize);
    if p.len() < w as usize * h as usize * 4 || w == 0 || h == 0 { return o }
    let xs: Vec<usize> = (0..to_w).map(|x| ((x as u64 * w as u64 / to_w as u64) as usize) * 4).collect();
    for y in 0..to_h {
        let row = &p[(y as u64 * h as u64 / to_h as u64) as usize * w as usize * 4..];
        o.extend(xs.iter().map(|x| [row[*x], row[x + 1], row[x + 2], row[x + 3]]));
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plays_a_file() {
        let m = open(include_bytes!("../assets/deneme.mp4").to_vec()).unwrap();
        assert_eq!((m.w, m.h), (128, 72));
        assert!(m.sound.is_some() && (0.9..1.1).contains(&m.secs));
        // Bütün kareler çıkar ve gösterim sırasıyla parlaklık artar (B kareleri yerli yerinde)
        let mut d = Pictures::new().unwrap();
        let (mut n, mut last) = (0, -1i32);
        while let Some((t, p, w, h)) = d.next(&m) {
            assert_eq!(p.len(), (w * h * 4) as usize);
            assert!((t - n as f64 / 25.0).abs() < 0.001, "kare {n}: zaman {t}");
            let v = p[0] as i32;
            assert!(v > last || n == 0, "kare {n}: {v} <= {last}");
            (n, last) = (n + 1, v);
        }
        assert_eq!(n, 25);
        assert!(open(b"bozuk".to_vec()).is_err());
        assert_eq!(scale(&[1, 2, 3, 4], 1, 1, 2, 2), vec![[1, 2, 3, 4]; 4]);
    }
}
