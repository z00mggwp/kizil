// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! Ağ: şifreli DNS, HTTP/1.1, TLS ve güvenlik kuralları. Bütün bağlantılar buradan geçer.
use std::{
    collections::{HashMap, HashSet},
    io::{self, Read},
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
        Arc, Mutex, RwLock,
    },
    time::{Duration, Instant},
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    net::TcpStream,
    time::timeout,
};
use tokio_rustls::{client::TlsStream, rustls, TlsConnector};
use url::Url;

type R<T> = io::Result<T>;
fn err(m: impl Into<String>) -> io::Error {
    io::Error::other(m.into())
}

// ---- DNS ----

#[derive(Clone, Debug, PartialEq)]
pub struct Server {
    host: String,
    path: String,
    ips: Vec<IpAddr>,
}
/// Kimlikten ya da https:// adresinden sunucu üretir. "system" ve geçersiz değerler None.
pub fn server(id: &str) -> Option<Server> {
    let s = |h: &str, a: [u8; 4], b: [u8; 4]| Some(Server { host: h.into(), path: "/dns-query".into(), ips: vec![a.into(), b.into()] });
    match id {
        "cloudflare" | "auto" => s("cloudflare-dns.com", [1, 1, 1, 1], [1, 0, 0, 1]),
        "guard" => s("security.cloudflare-dns.com", [1, 1, 1, 2], [1, 0, 0, 2]),
        "google" => s("dns.google", [8, 8, 8, 8], [8, 8, 4, 4]),
        "quad9" => s("dns.quad9.net", [9, 9, 9, 9], [149, 112, 112, 112]),
        "adguard" => s("dns.adguard-dns.com", [94, 140, 14, 14], [94, 140, 15, 15]),
        _ => {
            let r = id.strip_prefix("https://")?;
            let (host, path) = r.split_once('/').map_or((r, "dns-query"), |x| x);
            let ok = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic());
            (ok(host) && ok(path) && !host.contains(':')).then(|| Server { host: host.into(), path: format!("/{path}"), ips: vec![] })
        }
    }
}

fn query(name: &str, kind: u16) -> R<Vec<u8>> {
    let mut q = vec![0, 0, 1, 0, 0, 1, 0, 0, 0, 0, 0, 1];
    for l in name.trim_end_matches('.').split('.') {
        if l.is_empty() || l.len() > 63 {
            return Err(err("geçersiz ad"));
        }
        q.push(l.len() as u8);
        q.extend(l.as_bytes());
    }
    q.push(0);
    q.extend(kind.to_be_bytes());
    q.extend([0, 1]);
    if q.len() > 271 {
        return Err(err("ad çok uzun"));
    }
    // Dolgu: her sorgu aynı boya yuvarlanır, uzunluğundan hangi site olduğu anlaşılmaz (RFC 8467)
    let pad = (128 - (q.len() + 15) % 128) % 128;
    q.extend([0, 0, 41, 4, 208, 0, 0, 0, 0]);
    q.extend((pad as u16 + 4).to_be_bytes());
    q.extend([0, 12]);
    q.extend((pad as u16).to_be_bytes());
    q.resize(q.len() + pad, 0);
    Ok(q)
}

/// (adresler, en kısa TTL). Ad yoksa boş liste; sunucu hatası Err.
fn parse(b: &[u8]) -> R<(Vec<IpAddr>, u32)> {
    let bad = || err("bozuk DNS yanıtı");
    let u16at = |i: usize| b.get(i..i + 2).map(|x| u16::from_be_bytes([x[0], x[1]])).ok_or_else(bad);
    let skip = |mut i: usize| -> R<usize> {
        loop {
            match *b.get(i).ok_or_else(bad)? {
                0 => return Ok(i + 1),
                n if n & 0xC0 == 0xC0 => return Ok(i + 2),
                n => i += n as usize + 1,
            }
        }
    };
    if b.len() < 12 || b[2] & 0x80 == 0 {
        return Err(bad());
    }
    match b[3] & 15 {
        0 | 3 => {}
        c => return Err(err(format!("DNS hatası {c}"))),
    }
    let mut i = 12;
    for _ in 0..u16at(4)? {
        i = skip(i)? + 4;
    }
    let (mut out, mut ttl) = (vec![], 300);
    for _ in 0..u16at(6)? {
        i = skip(i)?;
        let (k, n) = (u16at(i)?, u16at(i + 8)? as usize);
        let t = (u16at(i + 4)? as u32) << 16 | u16at(i + 6)? as u32;
        let d = b.get(i + 10..i + 10 + n).ok_or_else(bad)?;
        match (k, n) {
            (1, 4) => out.push(IpAddr::V4(Ipv4Addr::new(d[0], d[1], d[2], d[3]))),
            (28, 16) => out.push(IpAddr::V6(Ipv6Addr::from(<[u8; 16]>::try_from(d).map_err(|_| bad())?))),
            _ => {}
        }
        ttl = ttl.min(t);
        i += 10 + n;
    }
    Ok((out, ttl))
}

/// Yerel ağ, bu bilgisayar ya da ayrılmış adres mi?
pub fn private(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(a) => {
            let o = a.octets();
            a.is_private() || a.is_loopback() || a.is_link_local() || a.is_unspecified() || a.is_broadcast() || o[0] == 0 || (o[0] == 100 && o[1] & 0xC0 == 64)
        }
        IpAddr::V6(a) => a.to_ipv4_mapped().map_or(a.is_loopback() || a.is_unspecified() || a.segments()[0] & 0xfe00 == 0xfc00 || a.segments()[0] & 0xffc0 == 0xfe80, |v| private(&IpAddr::V4(v))),
    }
}
fn local_name(n: &str) -> bool {
    !n.contains('.') || [".local", ".lan", ".home", ".internal", ".localhost", ".home.arpa"].iter().any(|s| n.ends_with(s))
}

async fn system(name: &str) -> R<Vec<IpAddr>> {
    tokio::net::lookup_host((name, 0)).await.map(|l| l.map(|a| a.ip()).collect()).map_err(|_| err(format!("{name} bulunamadı. Adresi doğru yazdığından ve internete bağlı olduğundan emin ol.")))
}

/// Adresleri 250 ms arayla dener, ilk bağlananı kullanır.
async fn race(ips: Vec<IpAddr>, port: u16) -> Option<TcpStream> {
    let mut set = tokio::task::JoinSet::new();
    for (n, ip) in ips.into_iter().take(4).enumerate() {
        set.spawn(async move {
            tokio::time::sleep(Duration::from_millis(250 * n as u64)).await;
            timeout(Duration::from_secs(8), TcpStream::connect(SocketAddr::new(ip, port))).await.ok()?.ok()
        });
    }
    while let Some(r) = set.join_next().await {
        if let Ok(Some(s)) = r {
            let _ = s.set_nodelay(true);
            return Some(s);
        }
    }
    None
}

/// Yalnızca geliştirme derlemesinde: VEKIL=ip:kapı verilirse bağlantılar o HTTP vekilinden geçer. Yayınlanan programda yoktur.
#[cfg(feature = "cek")]
async fn test_tunnel(host: &str, port: u16) -> Option<TcpStream> {
    let at = std::env::var("VEKIL").ok()?;
    if local_name(host) || host.parse::<IpAddr>().is_ok() { return None }
    let mut s = TcpStream::connect(at).await.ok()?;
    s.write_all(format!("CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n").as_bytes()).await.ok()?;
    let mut b = vec![];
    while !b.ends_with(b"\r\n\r\n") && b.len() < 8192 { b.push(s.read_u8().await.ok()?) }
    b.starts_with(b"HTTP/1.1 200").then_some(s)
}

// ---- engelleyici ----

/// Engelleyicinin durdurduğu isteğin hata yazısı
pub const BLOCKED: &str = "engellendi";

#[derive(Default)]
pub struct Block {
    hosts: HashSet<Box<str>>,
    allow: HashSet<Box<str>>,
    pats: Vec<Box<str>>,
}
fn under<'a>(set: &HashSet<Box<str>>, mut h: &'a str) -> Option<&'a str> {
    loop {
        if set.contains(h) {
            return Some(h);
        }
        h = h.split_once('.')?.1;
    }
}
/// `||site^`, `|baş`, `*`, `^` kurallı reklam kalıbı
pub fn pattern(p: &str, url: &str, host_at: usize) -> bool {
    fn at(p: &[u8], u: &[u8]) -> bool {
        let (mut i, mut j, mut star) = (0, 0, None);
        loop {
            if i == p.len() {
                return true;
            }
            if p[i] == b'*' {
                star = Some((i + 1, j));
                i += 1;
                continue;
            }
            if p[i] == b'|' && i + 1 == p.len() {
                if j == u.len() {
                    return true;
                }
            } else if j < u.len() && (p[i] == u[j] || p[i] == b'^' && !(u[j].is_ascii_alphanumeric() || matches!(u[j], b'_' | b'-' | b'.' | b'%'))) {
                i += 1;
                j += 1;
                continue;
            } else if j == u.len() && p[i] == b'^' && i + 1 == p.len() {
                return true;
            }
            match star {
                Some((pi, uj)) if uj < u.len() => {
                    star = Some((pi, uj + 1));
                    (i, j) = (pi, uj + 1);
                }
                _ => return false,
            }
        }
    }
    let u = url.as_bytes();
    if let Some(r) = p.strip_prefix("||") {
        let end = url[host_at..].find('/').map_or(url.len(), |i| i + host_at);
        return at(r.as_bytes(), &u[host_at..]) || (host_at..end).any(|i| u[i] == b'.' && at(r.as_bytes(), &u[i + 1..]));
    }
    match p.strip_prefix('|') {
        Some(r) => at(r.as_bytes(), u),
        None => {
            let first = p.as_bytes()[0];
            (0..u.len()).any(|i| (first == u[i] || matches!(first, b'*' | b'^')) && at(p.as_bytes(), &u[i..]))
        }
    }
}
impl Block {
    pub fn load() -> Self {
        let mut s = String::new();
        let _ = flate2::read::GzDecoder::new(&include_bytes!("../assets/engel.gz")[..]).read_to_string(&mut s);
        let mut p = s.splitn(3, "\n@\n");
        let mut set = || p.next().unwrap_or("").lines().filter(|l| !l.is_empty()).map(Box::from).collect::<Vec<Box<str>>>();
        let (h, a, pats) = (set(), set(), set());
        Self { hosts: h.into_iter().collect(), allow: a.into_iter().collect(), pats }
    }
    /// Yalnızca sunucu adına bakar (Linux'ta sistem motorunun bağlantıları için)
    pub fn server(&self, h: &str) -> bool {
        under(&self.allow, h).is_none() && under(&self.hosts, h).is_some()
    }
    /// Sayfa içi istek engellensin mi? `top`: sayfanın adresi
    pub fn hit(&self, u: &Url, top: &Url) -> bool {
        let Some(h) = u.host_str() else { return false };
        if site(h) == top.host_str().map(site).unwrap_or_default() || under(&self.allow, h).is_some() {
            return false;
        }
        if under(&self.hosts, h).is_some() {
            return true;
        }
        let s = u.as_str().to_ascii_lowercase();
        let at = s.find("://").map_or(0, |i| i + 3);
        self.pats.iter().any(|p| pattern(p, &s, at))
    }
}

/// Kayıtlı alan adı (`a.b.ornek.com.tr` → `ornek.com.tr`)
pub fn site(h: &str) -> String {
    if h.parse::<IpAddr>().is_ok() || h.starts_with('[') {
        return h.into();
    }
    psl::domain_str(h).unwrap_or(h).to_string()
}

// ---- çerezler ----

#[derive(Clone, Debug)]
struct Cookie {
    name: String,
    value: String,
    domain: String,
    exact: bool,
    path: String,
    secure: bool,
    /// Betikler bu çerezi göremez
    hidden: bool,
    /// 0 yok/None, 1 Lax, 2 Strict
    same: u8,
    end: Option<Instant>,
}
/// Çerezler yalnızca bellektedir; tarayıcı kapanınca silinir.
#[derive(Default)]
pub struct Jar(HashMap<String, Vec<Cookie>>);
impl Jar {
    pub fn set(&mut self, u: &Url, line: &str) {
        let Some(host) = u.host_str().map(|h| h.to_ascii_lowercase()) else { return };
        let mut it = line.split(';');
        let Some((n, v)) = it.next().and_then(|p| p.split_once('=')) else { return };
        let (n, v) = (n.trim(), v.trim());
        if n.is_empty() || line.len() > 4096 || line.bytes().any(|b| b < 32 && b != b'\t') {
            return;
        }
        let dir = u.path().rsplit_once('/').map_or("/", |x| if x.0.is_empty() { "/" } else { x.0 });
        let mut c = Cookie { name: n.into(), value: v.into(), domain: host.clone(), exact: true, path: dir.into(), secure: false, hidden: false, same: 1, end: None };
        for a in it {
            let (k, v) = a.split_once('=').unwrap_or((a, ""));
            let v = v.trim();
            match k.trim().to_ascii_lowercase().as_str() {
                "domain" => {
                    let d = v.trim_start_matches('.').to_ascii_lowercase();
                    if d.is_empty() {
                        continue;
                    }
                    // Başka sitenin ya da ".com.tr" gibi ortak uzantının çerezi yazılamaz
                    if !(host == d || host.ends_with(&format!(".{d}"))) || psl::domain_str(&d).is_none() && host != d {
                        return;
                    }
                    (c.domain, c.exact) = (d, false);
                }
                "path" if v.starts_with('/') => c.path = v.into(),
                "secure" => c.secure = true,
                "httponly" => c.hidden = true,
                "samesite" => c.same = match v.to_ascii_lowercase().as_str() { "none" => 0, "strict" => 2, _ => 1 },
                "max-age" => {
                    if let Ok(s) = v.parse::<i64>() {
                        c.end = Some(Instant::now() + Duration::from_secs(s.clamp(0, 34_560_000) as u64));
                    }
                }
                // Geçmiş tarih silme demektir
                "expires" if c.end.is_none() && v.split([' ', '-']).any(|y| y.parse::<u32>().is_ok_and(|y| (1970..2020).contains(&y))) => c.end = Some(Instant::now()),
                _ => {}
            }
        }
        let tls = u.scheme() == "https";
        if c.secure && !tls || c.same == 0 && !c.secure || n.starts_with("__Secure-") && !c.secure || n.starts_with("__Host-") && !(c.secure && c.exact && c.path == "/") {
            return;
        }
        let v = self.0.entry(site(&host)).or_default();
        // Şifresiz bağlantı güvenli çerezin üstüne yazamaz
        if !tls && v.iter().any(|o| o.name == c.name && o.secure) {
            return;
        }
        v.retain(|o| !(o.name == c.name && o.domain == c.domain && o.path == c.path) && o.end.is_none_or(|e| e > Instant::now()));
        if c.end.is_none_or(|e| e > Instant::now()) && v.len() < 150 {
            v.push(c);
        }
    }
    /// document.cookie: HttpOnly çerezler görünmez
    pub fn script(&self, u: &Url) -> String {
        self.list(u, false, false, true)
    }
    pub fn from_script(&mut self, u: &Url, line: &str) {
        let n = line.split(['=', ';']).next().unwrap_or("").trim();
        let own = u.host_str().is_some_and(|h| self.0.get(&site(h)).into_iter().flatten().any(|c| c.hidden && c.name == n));
        // Betik HttpOnly çerezin üstüne yazamaz, böyle bir çerez de oluşturamaz
        if !own && !line.split(';').skip(1).any(|a| a.trim().eq_ignore_ascii_case("httponly")) { self.set(u, line) }
    }
    /// `cross`: isteği başka bir site mi başlattı, `post`: gövdeli mi
    pub fn get(&self, u: &Url, cross: bool, post: bool) -> String {
        self.list(u, cross, post, false)
    }
    fn list(&self, u: &Url, cross: bool, post: bool, script: bool) -> String {
        let Some(host) = u.host_str() else { return String::new() };
        let now = Instant::now();
        let mut v: Vec<&Cookie> = self.0.get(&site(host)).into_iter().flatten().filter(|c| {
            (host == c.domain || !c.exact && host.ends_with(&format!(".{}", c.domain)))
                && (u.path() == c.path || u.path().starts_with(&c.path) && (c.path.ends_with('/') || u.path().as_bytes().get(c.path.len()) == Some(&b'/')))
                && (!c.secure || u.scheme() == "https")
                && c.end.is_none_or(|e| e > now)
                && !(script && c.hidden)
                && !(cross && (c.same == 2 || c.same == 1 && post))
        }).collect();
        v.sort_by_key(|c| std::cmp::Reverse(c.path.len()));
        v.iter().map(|c| format!("{}={}", c.name, c.value)).collect::<Vec<_>>().join("; ")
    }
    pub fn clear(&mut self) {
        self.0.clear();
    }
    pub fn count(&self) -> usize {
        self.0.values().map(|v| v.len()).sum()
    }
}

// ---- istemci ----

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}
type Stream = Box<dyn Io>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Page,
    Style,
    Image,
    /// Video dosyası
    Media,
    Script,
    /// Betiğin kendi isteği (fetch, XMLHttpRequest)
    Fetch,
}
/// Betik isteğinin ayrıntıları
#[derive(Clone, Debug, Default)]
pub struct Extra {
    pub method: String,
    pub heads: Vec<(String, String)>,
    pub ctype: String,
}
#[derive(Clone, Debug)]
pub struct Req {
    pub url: Url,
    pub kind: Kind,
    /// Form gövdesi (POST)
    pub body: Option<Vec<u8>>,
    /// İsteği başlatan sayfa
    pub from: Option<Url>,
    pub extra: Option<Box<Extra>>,
}
impl Req {
    pub fn new(url: Url, kind: Kind, from: Option<Url>) -> Self {
        Self { url, kind, body: None, from, extra: None }
    }
}
#[derive(Debug)]
pub struct Resp {
    pub url: Url,
    pub status: u16,
    pub head: HashMap<String, String>,
    pub body: Vec<u8>,
    /// Gövde indirilmedi: gösterilemeyen dosya
    pub file: Option<(String, u64)>,
}
impl Resp {
    pub fn mime(&self) -> String {
        self.head.get("content-type").map(|c| c.split(';').next().unwrap_or("").trim().to_ascii_lowercase()).unwrap_or_default()
    }
}

pub struct Net {
    server: RwLock<Option<Server>>,
    cache: Mutex<HashMap<String, (Vec<IpAddr>, Instant)>>,
    down: Mutex<Option<Instant>>,
    tls: TlsConnector,
    idle: Mutex<Vec<(String, Instant, Stream)>>,
    pub jar: Mutex<Jar>,
    hsts: Mutex<HashSet<String>>,
    /// https desteklemediği görülen siteler
    plain: Mutex<HashSet<String>>,
    /// Gizli sekmelerin ağı aynı listeyi kullanır
    pub block: Arc<RwLock<Block>>,
    pub adblock: AtomicBool,
    pub https_only: AtomicBool,
    pub blocked: AtomicU64,
    /// Aktarıcı reklam sunucularına bağlanmasın (eklenti çalışmayan görünümler için)
    strict: bool,
    limit: tokio::sync::Semaphore,
}

pub const UA: &str = concat!("Mozilla/5.0 (compatible) KizilFire/", env!("CARGO_PKG_VERSION"), " Kizil/", env!("CARGO_PKG_VERSION"));

fn limits(k: Kind) -> usize {
    match k { Kind::Page => 16 << 20, Kind::Style => 6 << 20, Kind::Image => 24 << 20, Kind::Script => 4 << 20, Kind::Fetch => 12 << 20, Kind::Media => crate::media::LARGEST }
}

impl Net {
    pub fn new(dns: &str) -> Arc<Self> {
        #[allow(unused_mut)]
        let mut roots = rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() };
        #[cfg(feature = "cek")]
        if let Some(l) = std::env::var_os("KOK").and_then(|p| <rustls::pki_types::CertificateDer as rustls::pki_types::pem::PemObject>::pem_file_iter(p).ok()) {
            l.flatten().for_each(|c| drop(roots.add(c)));
        }
        Self::with_roots(dns, roots)
    }
    /// Gizli sekmelerin ağı: çerezi, bağlantısı ve belleği ayrıdır, yalnızca reklam listesi ortaktır
    pub fn quiet(&self, dns: &str) -> Arc<Self> {
        Self::make(dns, rustls::RootCertStore { roots: webpki_roots::TLS_SERVER_ROOTS.to_vec() }, self.block.clone(), true)
    }
    /// Gizli sekmeler kapandı: gezinmeden kalan her şey silinir
    pub fn forget(&self) {
        self.jar.lock().unwrap().clear();
        self.cache.lock().unwrap().clear();
        self.idle.lock().unwrap().clear();
        self.hsts.lock().unwrap().clear();
        self.plain.lock().unwrap().clear();
    }
    pub(crate) fn with_roots(dns: &str, roots: rustls::RootCertStore) -> Arc<Self> {
        Self::make(dns, roots, Arc::default(), cfg!(target_os = "linux"))
    }
    fn make(dns: &str, roots: rustls::RootCertStore, block: Arc<RwLock<Block>>, strict: bool) -> Arc<Self> {
        // Sertifika doğrulaması her zaman açıktır; kapatan bir ayar yoktur
        #[allow(deprecated)]
        let crypto = Arc::new(rustls::crypto::ring::default_provider());
        let mut cfg = rustls::ClientConfig::builder_with_provider(crypto).with_safe_default_protocol_versions().expect("tls").with_root_certificates(roots).with_no_client_auth();
        cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
        Arc::new(Self {
            server: RwLock::new(server(dns)),
            cache: Mutex::default(),
            down: Mutex::default(),
            tls: TlsConnector::from(Arc::new(cfg)),
            idle: Mutex::default(),
            jar: Mutex::default(),
            hsts: Mutex::default(),
            plain: Mutex::default(),
            block,
            adblock: AtomicBool::new(true),
            https_only: AtomicBool::new(false),
            blocked: AtomicU64::new(0),
            strict,
            limit: tokio::sync::Semaphore::new(24),
        })
    }
    pub fn set_dns(&self, id: &str) {
        *self.server.write().unwrap() = server(id);
        self.cache.lock().unwrap().clear();
        *self.down.lock().unwrap() = None;
    }
    pub fn dns_name(&self) -> String {
        self.server.read().unwrap().as_ref().map_or("sistem (şifresiz)".into(), |s| s.host.clone())
    }

    async fn secure_tls(&self, host: &str, s: TcpStream) -> R<TlsStream<TcpStream>> {
        let name = rustls::pki_types::ServerName::try_from(host.trim_matches(['[', ']']).to_string()).map_err(|_| err("adres geçersiz"))?;
        timeout(Duration::from_secs(10), self.tls.connect(name, s)).await.map_err(|_| err("güvenli bağlantı zaman aşımına uğradı"))?
    }

    /// Şifreli DNS sorgusu (DoH), sayfalarla aynı HTTP kodunu kullanır.
    async fn doh(&self, sv: &Server, name: &str, kind: u16) -> R<(Vec<IpAddr>, u32)> {
        let q = query(name, kind)?;
        let work = async {
            let key = format!("dns {}", sv.host);
            let mut head = format!("POST {} HTTP/1.1\r\nHost: {}\r\nAccept: application/dns-message\r\nContent-Type: application/dns-message\r\nContent-Length: {}\r\n\r\n", sv.path, sv.host, q.len()).into_bytes();
            head.extend(&q);
            if let Some(mut s) = self.reuse(&key) {
                if let Ok((h, b, keep)) = exchange(&mut s, &head, false, 65535, &|_, _| false).await {
                    if h.0 == 200 {
                        if keep { self.keep(key, s) }
                        return parse(&b);
                    }
                }
            }
            let ips = if sv.ips.is_empty() { system(&sv.host).await? } else { sv.ips.clone() };
            let s = race(ips, 443).await.ok_or_else(|| err("DNS sunucusuna ulaşılamadı"))?;
            let mut s: Stream = Box::new(self.secure_tls(&sv.host, s).await?);
            let (h, b, keep) = exchange(&mut s, &head, false, 65535, &|_, _| false).await?;
            if h.0 != 200 {
                return Err(err("DNS sunucusu isteği reddetti"));
            }
            if keep { self.keep(key, s) }
            parse(&b)
        };
        timeout(Duration::from_secs(4), work).await.map_err(|_| err("DNS yanıt vermedi"))?
    }

    async fn resolve(&self, name: &str) -> R<Vec<IpAddr>> {
        if let Ok(ip) = name.trim_matches(['[', ']']).parse::<IpAddr>() {
            return Ok(vec![ip]);
        }
        let name = name.to_ascii_lowercase();
        let sv = self.server.read().unwrap().clone();
        let Some(sv) = sv.filter(|_| !local_name(&name)) else { return system(&name).await };
        if let Some((v, t)) = self.cache.lock().unwrap().get(&name) {
            if *t > Instant::now() {
                return Ok(v.clone());
            }
        }
        let down = self.down.lock().unwrap().is_some_and(|t| t > Instant::now());
        let r = if down { Err(err("")) } else {
            match self.doh(&sv, &name, 1).await {
                Ok(a) if a.0.is_empty() => self.doh(&sv, &name, 28).await,
                r => r,
            }
        };
        let (mut v, ttl) = match r {
            Ok(r) => r,
            // Şifreli DNS'e ulaşılamıyorsa internetsiz bırakma
            Err(_) => {
                *self.down.lock().unwrap() = Some(Instant::now() + Duration::from_secs(60));
                (system(&name).await?, 30)
            }
        };
        // İnternetteki bir ad yerel ağdaki cihazı gösteriyorsa saldırı olabilir (DNS rebinding)
        if v.iter().any(private) {
            v.retain(|i| !private(i));
            if v.is_empty() {
                return Err(err("Bu ad yerel ağınızdaki bir cihaza yönlendiriyor; güvenlik için engellendi."));
            }
        }
        let mut c = self.cache.lock().unwrap();
        if c.len() > 4000 {
            c.clear();
        }
        c.insert(name, (v.clone(), Instant::now() + Duration::from_secs(ttl.clamp(30, 3600) as u64)));
        Ok(v)
    }

    fn reuse(&self, key: &str) -> Option<Stream> {
        let mut v = self.idle.lock().unwrap();
        v.retain(|c| c.1.elapsed() < Duration::from_secs(40));
        v.iter().rposition(|c| c.0 == key).map(|i| v.swap_remove(i).2)
    }
    fn keep(&self, key: String, s: Stream) {
        let mut v = self.idle.lock().unwrap();
        if v.len() >= 40 {
            v.remove(0);
        }
        v.push((key, Instant::now(), s));
    }

    async fn once(&self, r: &Req, u: &Url, body: Option<&[u8]>) -> R<Resp> {
        let tls = u.scheme() == "https";
        let host = u.host_str().ok_or_else(|| err("Adres geçersiz."))?;
        let port = u.port_or_known_default().unwrap_or(80);
        let cross = r.from.as_ref().is_some_and(|f| f.host_str().map(site) != Some(site(host)));
        let same = r.from.as_ref().is_some_and(|f| f.origin() == u.origin());
        let sub = r.kind != Kind::Page;
        let hostport = if u.port().is_some() { format!("{host}:{port}") } else { host.to_string() };
        let ex = r.extra.as_deref();
        let method = match ex { Some(e) if !(e.method == "POST" && body.is_none() && r.body.is_some()) => e.method.as_str(), None if body.is_some() => "POST", _ => "GET" };
        let fetch = r.kind == Kind::Fetch;
        let own_accept = ex.and_then(|e| e.heads.iter().find(|h| h.0.eq_ignore_ascii_case("accept"))).map(|h| h.1.clone());
        let mut h = format!("{method} {} HTTP/1.1\r\nHost: {hostport}\r\nUser-Agent: {UA}\r\nAccept: {}\r\nAccept-Language: tr-TR,tr;q=0.9,en;q=0.7\r\nAccept-Encoding: gzip, br\r\nSec-GPC: 1\r\n", &u[url::Position::BeforePath..url::Position::AfterQuery],
            match r.kind { Kind::Page => "text/html,application/xhtml+xml,image/*;q=0.8,*/*;q=0.5", Kind::Style => "text/css,*/*;q=0.1", Kind::Image => "image/webp,image/png,image/svg+xml,image/*;q=0.8,*/*;q=0.5", Kind::Script => "*/*", Kind::Media => "video/mp4,video/*;q=0.9,*/*;q=0.5", Kind::Fetch => own_accept.as_deref().unwrap_or("*/*") });
        if r.kind == Kind::Page {
            h += "Upgrade-Insecure-Requests: 1\r\n";
        }
        // Başka siteye yalnızca kök adres gider; https'ten http'ye hiçbir şey gitmez
        if let Some(f) = r.from.as_ref().filter(|f| f.scheme().starts_with("http") && (tls || f.scheme() == "http")) {
            h += &format!("Referer: {}\r\n", if same { f[..url::Position::AfterPath].to_string() } else { format!("{}/", f.origin().ascii_serialization()) });
        }
        // Üçüncü taraf istekler çerez gönderemez
        // Başka kaynağa giden betik istekleri de kimlik bilgisi taşımaz
        if !(sub && cross || fetch && !same) {
            let c = self.jar.lock().unwrap().get(u, cross, body.is_some());
            if !c.is_empty() {
                h += &format!("Cookie: {c}\r\n");
            }
        }
        let origin = r.from.as_ref().map_or("null".into(), |f| f.origin().ascii_serialization());
        if let Some(b) = body {
            h += &format!("Content-Type: {}\r\nContent-Length: {}\r\n", ex.map(|e| e.ctype.as_str()).filter(|c| !c.is_empty()).unwrap_or("application/x-www-form-urlencoded"), b.len());
        } else if !matches!(method, "GET" | "HEAD" | "OPTIONS") {
            h += "Content-Length: 0\r\n";
        }
        if body.is_some() || fetch && (!same || method != "GET") {
            h += &format!("Origin: {origin}\r\n");
        }
        for (k, v) in ex.into_iter().flat_map(|e| &e.heads).filter(|h| !h.0.eq_ignore_ascii_case("accept")) {
            h += &format!("{k}: {v}\r\n");
        }
        h += "\r\n";
        let mut msg = h.into_bytes();
        msg.extend(body.unwrap_or(&[]));

        let key = format!("{} {host} {port}", u.scheme());
        let page = r.kind == Kind::Page;
        let stop = |st: u16, h: &HashMap<String, String>| page && (200..300).contains(&st) && as_file(h);
        let mut got = None;
        if body.is_none() && matches!(method, "GET" | "HEAD" | "OPTIONS") {
            if let Some(mut s) = self.reuse(&key) {
                if let Ok(Ok(x)) = timeout(Duration::from_secs(20), exchange(&mut s, &msg, method == "HEAD", limits(r.kind), &stop)).await {
                    got = Some((x, s));
                }
            }
        }
        if got.is_none() {
            #[cfg(feature = "cek")]
            let tunnel = test_tunnel(host, port).await;
            #[cfg(not(feature = "cek"))]
            let tunnel: Option<TcpStream> = None;
            let ips = if tunnel.is_some() { vec![IpAddr::from([1, 1, 1, 1])] } else { self.resolve(host).await? };
            // İnternetteki bir sayfa yerel ağdaki cihazlara istek gönderemez
            let from_public = r.from.as_ref().is_some_and(|f| !is_local(f));
            if (sub || body.is_some()) && from_public && ips.iter().any(private) {
                return Err(err("Sayfa yerel ağdaki bir cihaza bağlanmak istedi; engellendi."));
            }
            if ips.is_empty() {
                return Err(err(format!("{host} bulunamadı. Adresi doğru yazdığından emin ol.")));
            }
            let s = match tunnel { Some(s) => s, None => race(ips, port).await.ok_or_else(|| err(format!("{host} adresine bağlanılamadı.")))? };
            let mut s: Stream = if tls { Box::new(self.secure_tls(host, s).await.map_err(tls_error)?) } else { Box::new(s) };
            let x = timeout(Duration::from_secs(60), exchange(&mut s, &msg, method == "HEAD", limits(r.kind), &stop)).await.map_err(|_| err("Site yanıt vermedi."))??;
            got = Some((x, s));
        }
        let Some((((status, head, cookies), body, keep), s)) = got else { return Err(err("Bağlantı kurulamadı.")) };
        if keep {
            self.keep(key, s);
        }
        if !(sub && cross || fetch && !same) {
            let mut j = self.jar.lock().unwrap();
            cookies.iter().take(60).for_each(|c| j.set(u, c));
        }
        if tls && head.get("strict-transport-security").is_some_and(|v| !v.replace(' ', "").contains("max-age=0")) {
            self.hsts.lock().unwrap().insert(host.to_string());
        }
        let file = stop(status, &head).then(|| (file_name(&head, u), head.get("content-length").and_then(|n| n.parse().ok()).unwrap_or(0)));
        Ok(Resp { url: u.clone(), status, head, body, file })
    }

    fn upgrade(&self, u: &Url) -> Url {
        let mut v = u.clone();
        if u.scheme() == "http" && !is_local(u) && u.port().is_none() {
            let _ = v.set_scheme("https");
        }
        v
    }

    pub async fn get(&self, r: Req) -> Result<Resp, String> {
        self.run(r).await.map_err(|e| { let s = e.to_string(); if s.is_empty() { "Bağlantı kurulamadı.".into() } else { s } })
    }
    async fn run(&self, r: Req) -> R<Resp> {
        let _permit = self.limit.acquire().await;
        let mut u = r.url.clone();
        let mut body = r.body.clone();
        let top = r.from.clone();
        for _ in 0..12 {
            if !matches!(u.scheme(), "http" | "https") {
                return Err(err("Bu adres türü açılamaz."));
            }
            let _ = u.set_username("");
            let _ = u.set_password(None);
            if let (Kind::Style | Kind::Image | Kind::Script | Kind::Fetch | Kind::Media, Some(t)) = (r.kind, &top) {
                if self.adblock.load(Relaxed) && self.block.read().unwrap().hit(&u, t) {
                    self.blocked.fetch_add(1, Relaxed);
                    return Err(err(BLOCKED));
                }
            }
            let host = u.host_str().unwrap_or("").to_string();
            let sub = r.kind != Kind::Page;
            // Güvenli sayfanın içinde şifresiz istek yapılmaz
            let must = self.hsts.lock().unwrap().contains(&host) || sub && top.as_ref().is_some_and(|t| t.scheme() == "https") || self.https_only.load(Relaxed);
            let known = self.plain.lock().unwrap().contains(&host);
            let up = if must || !known { self.upgrade(&u) } else { u.clone() };
            let raised = up != u;
            let wait = if raised && !must { 6 } else { 90 };
            let got = timeout(Duration::from_secs(wait), self.once(&r, &up, body.as_deref())).await.unwrap_or_else(|_| Err(err("Site yanıt vermedi.")));
            let resp = match got {
                Ok(x) => x,
                Err(_) if raised && !must => {
                    self.plain.lock().unwrap().insert(host);
                    self.once(&r, &u, body.as_deref()).await?
                }
                Err(e) if raised && self.https_only.load(Relaxed) => return Err(err(format!("Bu site güvenli bağlantıyı desteklemiyor ve \"yalnızca HTTPS\" açık. ({e})"))),
                Err(e) => return Err(e),
            };
            u = resp.url.clone();
            // Başka kaynağın yanıtını betik ancak o site izin verirse okuyabilir (CORS)
            if r.kind == Kind::Fetch && r.extra.as_ref().is_none_or(|e| e.method != "OPTIONS") {
                if let Some(t) = r.from.as_ref().filter(|t| t.origin() != u.origin()) {
                    let ok = resp.head.get("access-control-allow-origin").is_some_and(|v| v.trim() == "*" || v.trim() == t.origin().ascii_serialization());
                    if !ok { return Err(err("Site bu isteğe izin vermiyor (CORS).")) }
                }
            }
            if !matches!(resp.status, 301 | 302 | 303 | 307 | 308) {
                return Ok(resp);
            }
            let Some(next) = resp.head.get("location").and_then(|l| u.join(l).ok()) else { return Ok(resp) };
            // https → aynı adresin http'si: site şifreli sürüm sunmuyor
            if u.scheme() == "https" && next.scheme() == "http" && next.host_str() == u.host_str() && next.path() == u.path() && next.query() == u.query() && !must {
                self.plain.lock().unwrap().insert(next.host_str().unwrap_or("").to_string());
            }
            if !is_local(&u) && is_local(&next) {
                return Err(err("Site yerel ağınızdaki bir adrese yönlendirmek istedi; engellendi."));
            }
            if matches!(resp.status, 301..=303) {
                body = None;
            }
            u = next;
        }
        Err(err("Site sürekli başka adrese yönlendiriyor."))
    }

    /// Betik isteği: başlıklar denetlenir, gerekiyorsa önce karşı siteden izin istenir
    pub async fn fetch(&self, mut r: Req) -> Result<Resp, String> {
        let Some(e) = r.extra.as_mut() else { return Err("istek hatalı".into()) };
        let token = |s: &str| !s.is_empty() && s.len() < 100 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b));
        if !token(&e.method) || matches!(e.method.as_str(), "CONNECT" | "TRACE" | "TRACK") { return Err("yöntem geçersiz".into()) }
        // Tarayıcının kendi başlıkları betikle değiştirilemez; satır sonu içeren değer isteği bölebilir
        const OWN: [&str; 20] = ["accept-charset", "accept-encoding", "connection", "content-length", "content-type", "cookie", "cookie2", "date", "dnt", "expect", "host", "keep-alive", "origin", "referer", "te", "trailer", "transfer-encoding", "upgrade", "via", "user-agent"];
        e.heads.retain(|(k, v)| { let l = k.to_ascii_lowercase(); token(k) && !OWN.contains(&l.as_str()) && !l.starts_with("sec-") && !l.starts_with("proxy-") && !l.starts_with("access-control-") && v.len() < 8192 && v.bytes().all(|b| b >= 32 && b != 127) });
        e.ctype.retain(|c| c >= ' ' && c != '\u{7f}');
        if e.ctype.len() > 300 { e.ctype.clear() }
        let cross = r.from.as_ref().is_some_and(|f| f.origin() != r.url.origin());
        if cross {
            let plain = |c: &str| matches!(c.split(';').next().unwrap_or("").trim().to_ascii_lowercase().as_str(), "" | "application/x-www-form-urlencoded" | "multipart/form-data" | "text/plain");
            let mut names: Vec<String> = e.heads.iter().map(|h| h.0.to_ascii_lowercase()).filter(|h| !matches!(h.as_str(), "accept" | "accept-language" | "content-language" | "range")).collect();
            if r.body.is_some() && !plain(&e.ctype) { names.push("content-type".into()) }
            names.sort();
            if !matches!(e.method.as_str(), "GET" | "HEAD" | "POST") || !names.is_empty() {
                let mut heads = vec![("Access-Control-Request-Method".to_string(), e.method.clone())];
                if !names.is_empty() { heads.push(("Access-Control-Request-Headers".into(), names.join(","))) }
                let ask = Req { url: r.url.clone(), kind: Kind::Fetch, body: None, from: r.from.clone(), extra: Some(Box::new(Extra { method: "OPTIONS".into(), heads, ctype: String::new() })) };
                let a = self.get(ask).await?;
                let has = |h: &str, v: &str| a.head.get(h).is_some_and(|l| l.split(',').any(|x| x.trim() == "*" || x.trim().eq_ignore_ascii_case(v)));
                let origin = r.from.as_ref().map(|f| f.origin().ascii_serialization()).unwrap_or_default();
                let fine = (200..300).contains(&a.status) && has("access-control-allow-origin", &origin) && (matches!(e.method.as_str(), "GET" | "HEAD" | "POST") || has("access-control-allow-methods", &e.method)) && names.iter().all(|n| has("access-control-allow-headers", n));
                if !fine { return Err("Site bu isteğe izin vermiyor (CORS).".into()) }
            }
        }
        if matches!(e.method.as_str(), "GET" | "HEAD") { r.body = None }
        self.get(r).await
    }

    /// Sistem motorunun bağlantıları için şifreli DNS aktarıcısı (yalnızca bu bilgisayardan erişilen SOCKS5).
    /// Kapı numarası sabit kalır; Kızıl'ın başka bir penceresi zaten açıksa onunki kullanılır.
    pub fn relay(self: &Arc<Self>, rt: &tokio::runtime::Handle, prefer: u16) -> io::Result<u16> {
        let bind = |p| std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, p));
        let mut first = bind(prefer);
        let mut port = prefer;
        if first.is_err() && (prefer == 0 || !speaks_socks(prefer)) {
            first = bind(0);
            port = first.as_ref().map_err(|e| io::Error::from(e.kind()))?.local_addr()?.port();
        } else if let Ok(l) = &first {
            port = l.local_addr()?.port();
        }
        let me = self.clone();
        rt.spawn(async move {
            let mut l = first.ok();
            loop {
                let Some(x) = l.take().or_else(|| std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, port)).ok()) else {
                    // Öteki pencere kapanırsa görevi bu pencere devralır
                    tokio::time::sleep(Duration::from_millis(700)).await;
                    continue;
                };
                if x.set_nonblocking(true).is_err() { return }
                let Ok(x) = tokio::net::TcpListener::from_std(x) else { return };
                loop {
                    match x.accept().await {
                        Ok((c, _)) => { let me = me.clone(); tokio::spawn(async move { let _ = me.socks(c).await; }); }
                        Err(_) => tokio::time::sleep(Duration::from_millis(50)).await,
                    }
                }
            }
        });
        Ok(port)
    }
    async fn socks(&self, mut c: TcpStream) -> R<()> {
        let _ = c.set_nodelay(true);
        let mut h = [0; 2];
        c.read_exact(&mut h).await?;
        if h[0] != 5 { return Err(err("SOCKS5 değil")) }
        c.read_exact(&mut vec![0; h[1] as usize]).await?;
        c.write_all(&[5, 0]).await?;
        let mut h = [0; 4];
        c.read_exact(&mut h).await?;
        if h[1] != 1 { return c.write_all(&[5, 7, 0, 1, 0, 0, 0, 0, 0, 0]).await }
        let ips = match h[3] {
            1 => Ok(vec![IpAddr::from(c.read_u32().await?.to_be_bytes())]),
            4 => Ok(vec![IpAddr::from(c.read_u128().await?.to_be_bytes())]),
            _ => { let mut b = vec![0; c.read_u8().await? as usize]; c.read_exact(&mut b).await?;
                let n = String::from_utf8_lossy(&b).to_ascii_lowercase();
                // Windows'ta kuralları eklenti uygular; WebKitGTK'de eklenti olmadığı için reklam sunucularına burada bağlanılmaz
                if self.strict && self.adblock.load(Relaxed) && self.block.read().is_ok_and(|b| b.server(&n)) {
                    self.blocked.fetch_add(1, Relaxed);
                    c.read_u16().await?;
                    return c.write_all(&[5, 2, 0, 1, 0, 0, 0, 0, 0, 0]).await;
                }
                self.resolve(&n).await
            }
        };
        let port = c.read_u16().await?;
        let s = match ips { Ok(v) if !v.is_empty() => race(v, port).await, _ => { return c.write_all(&[5, 4, 0, 1, 0, 0, 0, 0, 0, 0]).await } };
        let Some(mut s) = s else { return c.write_all(&[5, 5, 0, 1, 0, 0, 0, 0, 0, 0]).await };
        let _ = s.set_nodelay(true);
        c.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).await?;
        tokio::io::copy_bidirectional(&mut c, &mut s).await.map(drop)
    }

    /// Onaylanan dosyayı diske indirir. İlerleme `f(indirilen, toplam)` ile bildirilir; false dönerse durur.
    pub async fn save(&self, r: Req, path: &std::path::Path, f: impl Fn(u64, u64) -> bool) -> Result<u64, String> {
        let work = async {
            let mut u = r.url.clone();
            for _ in 0..12 {
                let up = if self.plain.lock().unwrap().contains(u.host_str().unwrap_or("")) { u.clone() } else { self.upgrade(&u) };
                let u2 = up;
                let host = u2.host_str().ok_or_else(|| err("Adres geçersiz."))?.to_string();
                let port = u2.port_or_known_default().unwrap_or(443);
                let s = race(self.resolve(&host).await?, port).await.ok_or_else(|| err("bağlanılamadı"))?;
                let mut s: Stream = if u2.scheme() == "https" { Box::new(self.secure_tls(&host, s).await.map_err(tls_error)?) } else { Box::new(s) };
                let c = self.jar.lock().unwrap().get(&u2, false, false);
                let hp = if u2.port().is_some() { format!("{host}:{port}") } else { host.clone() };
                let mut m = format!("GET {} HTTP/1.1\r\nHost: {hp}\r\nUser-Agent: {UA}\r\nAccept: */*\r\nAccept-Encoding: identity\r\nConnection: close\r\n", &u2[url::Position::BeforePath..url::Position::AfterQuery]);
                if !c.is_empty() {
                    m += &format!("Cookie: {c}\r\n");
                }
                m += "\r\n";
                s.write_all(m.as_bytes()).await?;
                s.flush().await?;
                let mut buf = vec![];
                let (st, h, _) = header(&mut s, &mut buf).await?;
                if matches!(st, 301 | 302 | 303 | 307 | 308) {
                    u = u2.join(h.get("location").ok_or_else(|| err("yanıt hatalı"))?).map_err(|_| err("yanıt hatalı"))?;
                    continue;
                }
                if st != 200 {
                    return Err(err(format!("Sunucu {st} yanıtı verdi.")));
                }
                let total: u64 = h.get("content-length").and_then(|n| n.parse().ok()).unwrap_or(0);
                let chunked = h.get("transfer-encoding").is_some_and(|t| t.contains("chunked"));
                let mut out = std::io::BufWriter::new(std::fs::File::create(path)?);
                let mut n = 0u64;
                let mut b = Body::new(buf, if chunked { Mode::Chunk } else if total > 0 { Mode::Len(total) } else { Mode::Close });
                while let Some(d) = b.next(&mut s).await? {
                    io::Write::write_all(&mut out, &d)?;
                    n += d.len() as u64;
                    if !f(n, total) {
                        return Err(err("durduruldu"));
                    }
                }
                io::Write::flush(&mut out)?;
                return Ok(n);
            }
            Err(err("çok fazla yönlendirme"))
        };
        work.await.map_err(|e: io::Error| e.to_string())
    }
}

fn speaks_socks(p: u16) -> bool {
    use std::io::{Read, Write};
    let go = || -> io::Result<bool> {
        let mut c = std::net::TcpStream::connect_timeout(&(std::net::Ipv4Addr::LOCALHOST, p).into(), Duration::from_millis(400))?;
        c.set_read_timeout(Some(Duration::from_millis(600)))?;
        c.write_all(&[5, 1, 0])?;
        let mut b = [9; 2];
        c.read_exact(&mut b)?;
        Ok(b == [5, 0])
    };
    go().unwrap_or(false)
}
pub fn is_local(u: &Url) -> bool {
    match u.host() {
        Some(url::Host::Ipv4(a)) => private(&a.into()),
        Some(url::Host::Ipv6(a)) => private(&a.into()),
        Some(url::Host::Domain(d)) => local_name(d),
        None => false,
    }
}

fn tls_error(e: io::Error) -> io::Error {
    let s = e.to_string();
    let m = if s.contains("Expired") || s.contains("expired") { "Sitenin güvenlik sertifikasının süresi dolmuş." } else if s.contains("NotValidForName") || s.contains("not valid for name") { "Sertifika bu siteye ait değil; bağlantı araya girilmiş olabilir." } else if s.contains("UnknownIssuer") { "Sertifikayı tanınan bir kurum vermemiş; bağlantı güvenli değil." } else if s.contains("ertificate") { "Sitenin güvenlik sertifikası geçersiz." } else { return err(format!("Güvenli bağlantı kurulamadı. ({s})")) };
    err(m)
}

/// Sayfa olarak gösterilemeyen yanıt indirme sayılır
fn as_file(h: &HashMap<String, String>) -> bool {
    if h.get("content-disposition").is_some_and(|d| d.trim().to_ascii_lowercase().starts_with("attachment")) {
        return true;
    }
    let t = h.get("content-type").map(|c| c.split(';').next().unwrap_or("").trim().to_ascii_lowercase()).unwrap_or_default();
    !(t.is_empty() || t.starts_with("text/") || t.starts_with("image/") || t.contains("html") || t.contains("xml") || t.contains("json") || t.contains("javascript"))
}

/// Güvenli dosya adı: klasör ayırıcı, denetim karakteri, Windows'un ayırdığı adlar ve sondaki nokta temizlenir
pub fn file_name(h: &HashMap<String, String>, u: &Url) -> String {
    let d = h.get("content-disposition").map(String::as_str).unwrap_or("");
    let pick = |k: &str| d.split(';').find_map(|p| p.trim().strip_prefix(k).map(|v| v.trim().trim_matches('"').to_string()));
    let n = pick("filename*=").and_then(|v| v.rsplit_once("''").map(|x| x.1.to_string())).map(|v| unpercent(&v)).or_else(|| pick("filename=")).unwrap_or_else(|| unpercent(u.path_segments().and_then(|mut s| s.next_back()).unwrap_or("")));
    clean_name(&n)
}
pub fn unpercent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut o, mut i) = (vec![], 0);
    while i < b.len() {
        match (b[i], s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(v)) => { o.push(v); i += 3 }
            (c, _) => { o.push(c); i += 1 }
        }
    }
    String::from_utf8_lossy(&o).into_owned()
}
pub fn clean_name(n: &str) -> String {
    // Yön değiştiren görünmez karakterler "fotoexe.jpg" gibi aldatmalara yol açar
    let n: String = n.chars().map(|c| if c.is_control() || "/\\:*?\"<>|".contains(c) || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}') { '_' } else { c }).collect();
    let n: String = n.trim().trim_matches('.').trim().chars().take(120).collect();
    let stem = n.split('.').next().unwrap_or("").to_ascii_uppercase();
    let bad = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || stem.len() == 4 && (stem.starts_with("COM") || stem.starts_with("LPT")) && stem.as_bytes()[3].is_ascii_digit();
    if n.is_empty() { "indirilen".into() } else if bad { format!("_{n}") } else { n }
}

type Head = (u16, HashMap<String, String>, Vec<String>);

async fn header(s: &mut Stream, buf: &mut Vec<u8>) -> R<Head> {
    loop {
        let mut from = 0;
        let end = loop {
            if let Some(i) = buf[from..].windows(4).position(|w| w == b"\r\n\r\n") {
                break from + i + 4;
            }
            from = buf.len().saturating_sub(3);
            if buf.len() > 128 << 10 {
                return Err(err("Site hatalı yanıt verdi."));
            }
            if s.read_buf(buf).await? == 0 {
                return Err(err("Site bağlantıyı kapattı."));
            }
        };
        let text: String = buf[..end].iter().map(|b| *b as char).collect();
        buf.drain(..end);
        let mut l = text.split("\r\n");
        let first = l.next().unwrap_or("");
        let st: u16 = first.strip_prefix("HTTP/1.").and_then(|r| r.get(2..5)).and_then(|c| c.parse().ok()).ok_or_else(|| err("Site hatalı yanıt verdi."))?;
        let (mut h, mut c) = (HashMap::new(), vec![]);
        for x in l {
            let Some((k, v)) = x.split_once(':') else { continue };
            // Başlık metni UTF-8 olabilir (dosya adı, adres)
            let raw: Vec<u8> = v.trim().chars().map(|c| c as u8).collect();
            let v = String::from_utf8(raw).unwrap_or_else(|_| v.trim().into());
            let k = k.trim().to_ascii_lowercase();
            if k == "set-cookie" { c.push(v) } else { h.entry(k).or_insert(v); }
        }
        if !(100..200).contains(&st) {
            return Ok((st, h, c));
        }
    }
}

enum Mode { Len(u64), Chunk, Close }
struct Body { buf: Vec<u8>, mode: Mode, left: u64, started: bool, clean: bool }
impl Body {
    fn new(buf: Vec<u8>, mode: Mode) -> Self {
        Self { buf, left: if let Mode::Len(n) = mode { n } else { 0 }, mode, started: false, clean: false }
    }
    async fn more(&mut self, s: &mut Stream) -> R<bool> {
        self.buf.reserve(16 << 10);
        Ok(s.read_buf(&mut self.buf).await? > 0)
    }
    async fn line(&mut self, s: &mut Stream) -> R<String> {
        loop {
            if let Some(i) = self.buf.windows(2).position(|w| w == b"\r\n") {
                let l = String::from_utf8_lossy(&self.buf[..i]).into_owned();
                self.buf.drain(..i + 2);
                return Ok(l);
            }
            if self.buf.len() > 8192 || !self.more(s).await? {
                return Err(err("Yanıt yarıda kesildi."));
            }
        }
    }
    async fn next(&mut self, s: &mut Stream) -> R<Option<Vec<u8>>> {
        match self.mode {
            Mode::Close => {
                if !self.buf.is_empty() {
                    return Ok(Some(std::mem::take(&mut self.buf)));
                }
                match self.more(s).await {
                    Ok(true) => Ok(Some(std::mem::take(&mut self.buf))),
                    Ok(false) => Ok(None),
                    Err(e) if e.kind() == io::ErrorKind::UnexpectedEof => Ok(None),
                    Err(e) => Err(e),
                }
            }
            Mode::Chunk if self.left == 0 => {
                if self.started {
                    self.line(s).await?;
                }
                self.started = true;
                let l = self.line(s).await?;
                self.left = u64::from_str_radix(l.split(';').next().unwrap_or("").trim(), 16).map_err(|_| err("Site hatalı yanıt verdi."))?;
                if self.left == 0 {
                    while !self.line(s).await?.is_empty() {}
                    self.clean = self.buf.is_empty();
                    return Ok(None);
                }
                self.take(s).await
            }
            _ if self.left == 0 => {
                self.clean = self.buf.is_empty();
                Ok(None)
            }
            _ => self.take(s).await,
        }
    }
    async fn take(&mut self, s: &mut Stream) -> R<Option<Vec<u8>>> {
        if self.buf.is_empty() && !self.more(s).await? {
            return Err(err("Yanıt yarıda kesildi."));
        }
        let n = (self.buf.len() as u64).min(self.left) as usize;
        self.left -= n as u64;
        Ok(Some(self.buf.drain(..n).collect()))
    }
}

/// İsteği gönderir, yanıtı okur. (başlık, gövde, bağlantı yeniden kullanılabilir mi)
async fn exchange(s: &mut Stream, msg: &[u8], no_body: bool, max: usize, stop: &(dyn Fn(u16, &HashMap<String, String>) -> bool + Sync)) -> R<(Head, Vec<u8>, bool)> {
    s.write_all(msg).await?;
    s.flush().await?;
    let mut buf = Vec::with_capacity(8192);
    let head = header(s, &mut buf).await?;
    let (st, h, _) = &head;
    if stop(*st, h) {
        return Ok((head, vec![], false));
    }
    let chunk = h.get("transfer-encoding").is_some_and(|t| t.to_ascii_lowercase().contains("chunked"));
    let len: Option<u64> = h.get("content-length").and_then(|n| n.trim().parse().ok());
    let mode = if no_body || matches!(st, 204 | 304) { Mode::Len(0) } else if chunk { Mode::Chunk } else if let Some(n) = len { Mode::Len(n) } else { Mode::Close };
    let mut b = Body::new(buf, mode);
    let mut raw = vec![];
    while let Some(d) = b.next(s).await? {
        raw.extend(d);
        if raw.len() > max {
            return Err(err("Sayfa izin verilenden büyük."));
        }
    }
    let keep = b.clean && !h.get("connection").is_some_and(|c| c.to_ascii_lowercase().contains("close"));
    let enc = h.get("content-encoding").map(|e| e.trim().to_ascii_lowercase()).unwrap_or_default();
    Ok((head, unpack(raw, &enc, max)?, keep))
}

/// Sıkıştırılmış gövdeyi açar. Açılmış boyut da sınırlıdır ("zip bombası").
pub fn unpack(raw: Vec<u8>, enc: &str, max: usize) -> R<Vec<u8>> {
    let mut out = vec![];
    let lim = max as u64 + 1;
    let r = match enc {
        "gzip" | "x-gzip" => flate2::read::MultiGzDecoder::new(&raw[..]).take(lim).read_to_end(&mut out),
        "deflate" => flate2::read::ZlibDecoder::new(&raw[..]).take(lim).read_to_end(&mut out),
        "br" => brotli_decompressor::Decompressor::new(&raw[..], 8192).take(lim).read_to_end(&mut out),
        _ => return Ok(raw),
    };
    if out.len() > max {
        return Err(err("Sayfa izin verilenden büyük."));
    }
    // Sonu kesik ama açılabilen gövdeyi göster
    if r.is_err() && out.is_empty() && !raw.is_empty() {
        return Err(err("Site hatalı yanıt verdi."));
    }
    Ok(out)
}

const TRACK: [&str; 18] = ["fbclid", "gclid", "gbraid", "wbraid", "dclid", "msclkid", "yclid", "twclid", "ttclid", "igshid", "igsh", "mc_eid", "_openstat", "srsltid", "mkt_tok", "vero_id", "oly_enc_id", "wickedid"];
/// Bilinen takip parametrelerini adresten çıkarır
pub fn clean(u: &mut Url) {
    let Some(q) = u.query() else { return };
    let k: Vec<&str> = q.split('&').filter(|p| { let k = p.split('=').next().unwrap_or("").to_ascii_lowercase(); !k.starts_with("utm_") && !TRACK.contains(&k.as_str()) }).collect();
    if k.len() != q.split('&').count() {
        let k = k.join("&");
        u.set_query((!k.is_empty()).then_some(&k));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    fn u(s: &str) -> Url { Url::parse(s).unwrap() }

    #[test]
    fn cookies() {
        let mut j = Jar::default();
        let s = u("https://www.ornek.com.tr/a/b");
        j.set(&s, "a=1; Domain=ornek.com.tr; Path=/");
        j.set(&s, "b=2");
        j.set(&s, "kotu=1; Domain=com.tr");
        j.set(&s, "kotu=1; Domain=baska.com");
        j.set(&s, "__Host-x=1; Domain=ornek.com.tr; Secure; Path=/");
        j.set(&s, "n=1; SameSite=None");
        assert_eq!(j.get(&s, false, false), "b=2; a=1");
        assert_eq!(j.get(&u("https://m.ornek.com.tr/"), false, false), "a=1");
        assert_eq!(j.get(&u("https://baska.com/"), false, false), "");
        assert_eq!(j.get(&s, true, true), "", "başka siteden gelen form çerez taşımaz");
        j.set(&s, "g=1; Secure; Path=/; SameSite=Strict");
        assert_eq!(j.get(&u("http://www.ornek.com.tr/"), false, false), "a=1");
        assert_eq!(j.get(&u("https://www.ornek.com.tr/"), true, false), "a=1");
        j.set(&u("http://www.ornek.com.tr/"), "g=calinti; Path=/");
        assert!(j.get(&s, false, false).contains("g=1"));
        j.set(&s, "a=; Domain=ornek.com.tr; Path=/; Max-Age=0");
        assert!(!j.get(&s, false, false).contains("a="));
    }

    #[test]
    fn quiet_is_apart() {
        let n = Net::new("system");
        let q = n.quiet("system");
        let u = Url::parse("https://a.com/").unwrap();
        n.jar.lock().unwrap().set(&u, "asil=1");
        q.jar.lock().unwrap().set(&u, "gizli=1");
        assert_eq!((n.jar.lock().unwrap().get(&u, false, false), q.jar.lock().unwrap().get(&u, false, false)), ("asil=1".into(), "gizli=1".into()));
        q.forget();
        assert_eq!((n.jar.lock().unwrap().count(), q.jar.lock().unwrap().count()), (1, 0));
        // Reklam listesi ortak, bellekte bir kez durur
        *n.block.write().unwrap() = Block::load();
        let ad = Url::parse("https://doubleclick.net/x").unwrap();
        assert!(q.block.read().unwrap().hit(&ad, &u));
    }
    #[test]
    fn blocker() {
        let b = Block::load();
        assert!(b.hosts.len() > 50_000 && b.pats.len() > 5000);
        let t = u("https://haber.com/");
        for (a, w) in [("https://ad.doubleclick.net/x.gif", true), ("https://cdn.taboola.com/a.png", true), ("https://img.haber.com/a.png", false), ("https://upload.wikimedia.org/a.png", false), ("https://www.google-analytics.com/collect?x", true), ("https://cdn.jsdelivr.net/npm/bootstrap/a.css", false), ("https://i.imgur.com/abc.png", false)] {
            assert_eq!(b.hit(&u(a), &t), w, "{a}");
        }
        for (p, a, w) in [("||x.com^", "https://a.x.com/b", true), ("||x.com^", "https://ax.com/b", false), ("/ad*.gif|", "https://a.b/ads/1.gif", true), ("/ad*.gif|", "https://a.b/ads/1.gifv", false), ("|https://q", "https://q.com", true), ("^utm=", "https://q.com/?utm=1", true)] {
            assert_eq!(pattern(p, a, 8), w, "{p}");
        }
    }

    #[test]
    fn names() {
        let h = |d: &str| HashMap::from([("content-disposition".to_string(), d.to_string())]);
        let x = u("https://a.com/dir/dosya%20ad%C4%B1.zip?x=1");
        assert_eq!(file_name(&HashMap::new(), &x), "dosya adı.zip");
        assert_eq!(file_name(&h("attachment; filename=\"../../Windows/a.exe\""), &x), "_.._Windows_a.exe");
        assert_eq!(file_name(&h("attachment; filename*=UTF-8''%C3%A7ay.pdf"), &x), "çay.pdf");
        assert_eq!(clean_name("con.txt"), "_con.txt");
        assert_eq!(clean_name("foto\u{202e}gpj.exe"), "foto_gpj.exe");
        assert_eq!(clean_name("..."), "indirilen");
        let mut t = u("https://a.com/?utm_source=x&id=3&fbclid=9");
        clean(&mut t);
        assert_eq!(t.as_str(), "https://a.com/?id=3");
        let big = { let mut e = flate2::write::GzEncoder::new(vec![], flate2::Compression::best()); e.write_all(&vec![0; 9 << 20]).unwrap(); e.finish().unwrap() };
        assert!(unpack(big, "gzip", 1 << 20).is_err());
        for (a, p) in [("http://192.168.1.1/", true), ("http://localhost:3/", true), ("http://[::1]/", true), ("http://0.0.0.0/", true), ("http://2130706433/", true), ("https://ornek.com/", false)] {
            assert_eq!(is_local(&u(a)), p, "{a}");
        }
    }

    fn serve(f: impl Fn(&str) -> Vec<u8> + Send + Sync + 'static) -> u16 {
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        let f = Arc::new(f);
        std::thread::spawn(move || for s in l.incoming() {
            let (mut s, f) = (s.unwrap(), f.clone());
            std::thread::spawn(move || {
                let mut b = vec![];
                let mut one = [0u8; 1];
                while s.read(&mut one).unwrap_or(0) == 1 {
                    b.push(one[0]);
                    if b.ends_with(b"\r\n\r\n") {
                        let r = f(&String::from_utf8_lossy(&b));
                        if s.write_all(&r).is_err() { return }
                        b.clear();
                    }
                }
            });
        });
        p
    }

    #[test]
    fn http() {
        let p = serve(|r| {
            let path = r.split(' ').nth(1).unwrap();
            let ok = |h: &str, b: &str| format!("HTTP/1.1 200 OK\r\n{h}Content-Length: {}\r\n\r\n{b}", b.len()).into_bytes();
            match path {
                "/c" => b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nSet-Cookie: k=1; Path=/\r\n\r\n3\r\nabc\r\n2;x\r\nde\r\n0\r\n\r\n".to_vec(),
                "/r" => b"HTTP/1.1 302 x\r\nLocation: /cookie\r\nContent-Length: 0\r\n\r\n".to_vec(),
                "/loop" => b"HTTP/1.1 302 x\r\nLocation: /loop\r\nContent-Length: 0\r\n\r\n".to_vec(),
                "/cookie" => ok("", r.lines().find(|l| l.starts_with("Cookie")).unwrap_or("yok")),
                "/zip" => ok("Content-Type: application/zip\r\n", "PK"),
                "/cut" => b"HTTP/1.1 200 OK\r\nContent-Length: 50\r\nConnection: close\r\n\r\nabc".to_vec(),
                "/bad" => b"selam\r\n\r\n".to_vec(),
                "/js" => b"HTTP/1.1 302 x\r\nLocation: file:///etc/passwd\r\nContent-Length: 0\r\n\r\n".to_vec(),
                _ => ok("", "x"),
            }
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let n = Net::new("system");
        let get = |path: &str, kind, from: Option<&str>| rt.block_on(n.get(Req { url: u(&format!("http://127.0.0.1:{p}{path}")), kind, body: None, from: from.map(u), extra: None }));
        assert_eq!(get("/c", Kind::Page, None).unwrap().body, b"abcde");
        assert_eq!(get("/r", Kind::Page, None).unwrap().body, b"Cookie: k=1");
        assert!(get("/loop", Kind::Page, None).is_err());
        assert!(get("/js", Kind::Page, None).unwrap_err().contains("açılamaz"));
        assert_eq!(get("/zip", Kind::Page, None).unwrap().file, Some(("zip".into(), 2)));
        assert!(get("/bad", Kind::Page, None).is_err());
        assert!(get("/x", Kind::Image, Some("https://ornek.com/")).unwrap_err().contains("yerel"), "genel sayfa modeme ulaşamaz");
        assert!(rt.block_on(n.get(Req { url: u("file:///etc/passwd"), kind: Kind::Page, body: None, from: None, extra: None })).is_err());
    }

    /// Geçersiz sertifika hiçbir koşulda kabul edilmez; geçerli olan çalışır.
    #[test]
    fn certificates() {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".to_string()]).unwrap();
        let cert = ck.cert.der().clone();
        let key = rustls::pki_types::PrivateKeyDer::Pkcs8(ck.signing_key.serialize_der().into());
        let cfg = Arc::new(rustls::ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_safe_default_protocol_versions().unwrap().with_no_client_auth().with_single_cert(vec![cert.clone()], key).unwrap());
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let p = l.local_addr().unwrap().port();
        std::thread::spawn(move || for s in l.incoming() {
            let mut t = rustls::StreamOwned::new(rustls::ServerConnection::new(cfg.clone()).unwrap(), s.unwrap());
            let mut b = [0; 4096];
            if t.read(&mut b).is_ok() {
                let _ = t.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok");
            }
        });
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        let req = |h: &str| Req { url: u(&format!("https://{h}:{p}/")), kind: Kind::Page, body: None, from: None, extra: None };
        assert!(rt.block_on(Net::new("system").get(req("localhost"))).unwrap_err().contains("ertifika"));
        let mut roots = rustls::RootCertStore::empty();
        roots.add(cert).unwrap();
        let n = Net::with_roots("system", roots);
        assert_eq!(rt.block_on(n.get(req("localhost"))).unwrap().body, b"ok");
        assert!(rt.block_on(n.get(req("127.0.0.1"))).unwrap_err().contains("ait değil"));
    }
}
