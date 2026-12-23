// SPDX-License-Identifier: GPL-3.0-only
// Copyright (C) 2026 Ozispro
//! JavaScript. Dili Boa (Rust ile yazılmış açık kaynak yorumlayıcı) çalıştırır; sayfanın gördüğü belge, olay,
//! zamanlayıcı ve ağ nesneleri bizim: `assets/dom.js` ile buradaki yerel işlevler.
//! Betik yalnızca kendi sekmesinin belgesine dokunabilir. Her iş süre, komut ve bellek sınırıyla çalışır.
use super::*;
use boa_engine::{
    context::HostHooks,
    error::{EngineError, RuntimeLimitError},
    builtins::promise::PromiseState,
    job::{Job as Micro, JobExecutor},
    js_string,
    module::{Module, ModuleLoader, ModuleRequest, Referrer},
    native_function::{NativeFunction, NativeFunctionPointer},
    object::{builtins::JsArray, FunctionObjectBuilder},
    Context, JsError, JsObject, JsResult, JsString, JsValue, Script, Source,
};
use std::{future::Future, rc::Weak};

const PRELUDE: &str = include_str!("../assets/dom.js");
/// Bir sayfanın ömrü boyunca çalıştırabileceği komut sayısı ve tek işin en uzun süresi
const FUEL: usize = 4_000_000_000;
const LONGEST: Duration = Duration::from_secs(10);
/// Sayfanın betikle büyütebileceği bellek
const MEMORY: usize = 700 << 20;

/// Çalıştırılacak iş. Sayfa bunları sıraya koyar, işçi döngüsü sayfa kilitli değilken çalıştırır.
pub enum Job {
    Boot,
    Script(Id, String),
    /// Modülün çizgesi hazırlansın: (öğe, adres, satır içi kaynak)
    Graph(Id, String, Option<String>),
    /// Bir modül dosyası geldi: (istenen adres, yanıtın adresi ve içeriği, JSON mu)
    Module(String, Option<(String, String)>, bool),
    /// Hazır modül çalıştırılsın
    Run(Id),
    /// import() çağrısı: (söz, adres)
    Bring(u32, Option<String>),
    Loaded(Id, bool),
    /// Sayfanın içindeki alan kaydı
    Roll(Id),
    Ready,
    Load,
    Timer(u32),
    Fetch(u32, u16, String, String, String),
    Click { at: Option<Id>, hit: Option<Id>, x: f32, y: f32, new: bool },
    Key(Key),
    Text(String),
    Input(Id, &'static str),
    Focus(Option<Id>),
    Submit(Id, Option<Id>),
    Hover(Option<Id>, Option<Id>),
    Win(&'static str),
    Hash(String, String),
    Pop,
    Code(String),
}

thread_local! {
    static HERE: RefCell<Weak<RefCell<Page>>> = const { RefCell::new(Weak::new()) };
}

/// Sayfa kodunun yakalayamayacağı durdurma hatası
fn stop() -> JsError {
    JsError::from(EngineError::RuntimeLimit(RuntimeLimitError::LoopIteration))
}
fn page<R>(f: impl FnOnce(&mut Page) -> R) -> JsResult<R> {
    let r = HERE.with(|h| h.borrow().upgrade()).ok_or_else(stop)?;
    let mut p = r.try_borrow_mut().map_err(|_| stop())?;
    if Instant::now() > p.until || crate::MEM.allocated() > p.mem0 + MEMORY {
        return Err(stop());
    }
    Ok(f(&mut p))
}
fn id(a: &[JsValue], i: usize) -> Id {
    a.get(i).and_then(|v| v.as_number()).filter(|n| *n >= 0.0).map_or(usize::MAX, |n| n as usize)
}
fn num(a: &[JsValue], i: usize) -> f64 {
    a.get(i).and_then(|v| v.as_number()).filter(|n| n.is_finite()).unwrap_or(0.0)
}
fn yes(a: &[JsValue], i: usize) -> bool {
    a.get(i).is_some_and(|v| v.to_boolean())
}
fn text(a: &[JsValue], i: usize, c: &mut Context) -> JsResult<String> {
    match a.get(i) {
        Some(v) => Ok(match v.as_string() { Some(s) => s.to_std_string_lossy(), None => v.to_string(c)?.to_std_string_lossy() }),
        None => Ok(String::new()),
    }
}
fn s(v: &str) -> JsValue {
    JsString::from(v).into()
}
fn n(v: Option<Id>) -> JsValue {
    v.map_or(JsValue::from(-1), |v| JsValue::from(v as f64))
}
fn opt(v: Option<String>) -> JsValue {
    v.map_or(JsValue::null(), |v| s(&v))
}
fn list(v: impl IntoIterator<Item = JsValue>, c: &mut Context) -> JsResult<JsValue> {
    Ok(JsArray::from_iter(v, c).into())
}

/// Aşırı iç içe kaynak, çözümleyicinin yığınını taşırabilir; böyle betik hiç okunmaz.
fn deep(src: &str) -> bool {
    let (mut d, mut most, mut run, mut longest) = (0i32, 0i32, 0u32, 0u32);
    let mut last = 0u8;
    for b in src.bytes() {
        match b {
            b'(' | b'[' | b'{' => { d += 1; most = most.max(d) }
            b')' | b']' | b'}' => d = (d - 1).max(0),
            b';' => run = 0,
            b'!' | b'~' | b'?' | b'=' | b'+' | b'-' | b'*' => { run += 1; longest = longest.max(run) }
            b'e' if last == b's' => run += 1,
            _ => {}
        }
        last = b;
    }
    most > 2500 || longest > 60_000
}

#[derive(Default)]
struct Queue(RefCell<VecDeque<Micro>>);
impl JobExecutor for Queue {
    fn enqueue_job(self: Rc<Self>, job: Micro, _: &mut Context) {
        self.0.borrow_mut().push_back(job);
    }
    fn run_jobs(self: Rc<Self>, c: &mut Context) -> JsResult<()> {
        for k in 0u32.. {
            let Some(j) = self.0.borrow_mut().pop_front() else { return Ok(()) };
            if k % 64 == 63 { page(|_| ())? }
            let r = match j {
                Micro::PromiseJob(p) => p.call(c).map(drop),
                Micro::GenericJob(g) => g.call(c).map(drop),
                // Modül istekleri: yükleyicimiz hiç beklemediği için tek adımda biter
                Micro::AsyncJob(a) => {
                    let cell = RefCell::new(&mut *c);
                    let mut f = std::pin::pin!(a.call(&cell));
                    match f.as_mut().poll(&mut std::task::Context::from_waker(std::task::Waker::noop())) { std::task::Poll::Ready(r) => r.map(drop), std::task::Poll::Pending => Ok(()) }
                }
                _ => Ok(()),
            };
            if let Err(e) = r {
                if e.as_engine().is_some() { return Err(e) }
            }
        }
        Ok(())
    }
}

/// Modüller. Dosyalar ağdan sayfanın kendi sırasıyla gelir; yükleyici yalnızca gelmiş olanları verir,
/// eksikleri not eder. Eksikler gelince çizge yeniden denenir.
#[derive(Default)]
struct Mods {
    /// adres → modül; None: alınamadı ya da okunamadı
    map: RefCell<HashMap<String, Option<Module>>>,
    missing: RefCell<Vec<String>>,
}
fn place(p: Option<&std::path::Path>) -> String {
    p.map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
impl ModuleLoader for Mods {
    fn load_imported_module(self: Rc<Self>, by: Referrer, q: ModuleRequest, _: &RefCell<&mut Context>) -> impl Future<Output = JsResult<Module>> {
        let name = q.specifier().to_std_string_lossy();
        let r = page(|p| p.locate(&name, &place(by.path()))).and_then(|u| {
            let bad = |t: &str| boa_engine::JsNativeError::typ().with_message(format!("modül {t}: {name}"));
            let u = u.ok_or_else(|| bad("adresi çözülemedi"))?;
            match self.map.borrow().get(&u) {
                Some(Some(m)) => Ok(m.clone()),
                Some(None) => Err(bad("alınamadı").into()),
                None => { self.missing.borrow_mut().push(u); Err(bad("bekleniyor").into()) }
            }
        });
        async { r }
    }
    fn init_import_meta(self: Rc<Self>, meta: &JsObject, m: &Module, c: &mut Context) {
        let at = place(m.path());
        let _ = meta.create_data_property(js_string!("url"), s(&at), c);
        let f = c.global_object().get(js_string!("$kizilCoz"), c).ok().and_then(|f| f.as_callable()).and_then(|f| f.call(&JsValue::undefined(), &[s(&at)], c).ok());
        if let Some(f) = f { let _ = meta.create_data_property(js_string!("resolve"), f, c); }
    }
}
/// Boa, düzenli ifade sınıfında yan yana duran `\udbff\udc00-\udfff` yazımını tek harf sanıp "aralık ters" der
/// (lodash gibi çok yaygın kitaplıklarda geçer). İki parçanın yeri değişince anlam aynı kalır.
fn halves(src: &str) -> Option<String> {
    let b = src.as_bytes();
    let unit = |i: usize, set: &[u8]| b.get(i..i + 6).is_some_and(|u| u[0] == b'\\' && u[1] == b'u' && u[2].to_ascii_lowercase() == b'd' && set.contains(&u[3].to_ascii_lowercase()) && u[4..].iter().all(u8::is_ascii_hexdigit));
    let (hi, lo) = (|i| unit(i, b"89ab"), |i| unit(i, b"cdef"));
    let (mut o, mut from) = (String::new(), 0);
    for (i, _) in src.match_indices("\\u") {
        if i < from || !hi(i) || !lo(i + 6) || b.get(i + 12) != Some(&b'-') || !lo(i + 13) { continue }
        let at = if i >= from + 7 && b[i - 1] == b'-' && hi(i - 7) { i - 7 } else { i };
        o.push_str(&src[from..at]);
        o.push_str(&src[i + 6..i + 19]);
        o.push_str(&src[at..i + 6]);
        from = i + 19;
    }
    (from > 0).then(|| o + &src[from..])
}
/// import() çağrılarını kendi yükleyicimize bağlar. Eklenen metinde tırnak yoktur; bir dizgenin ya da açıklamanın
/// içine denk gelse de kodu bozmaz.
fn bridge(src: &str, base: usize) -> std::borrow::Cow<'_, str> {
    if let Some(s) = halves(src) { return bridge(&s, base).into_owned().into() }
    let b = src.as_bytes();
    let (mut o, mut from) = (String::new(), 0);
    for (i, _) in src.match_indices("import") {
        let k = i + 6 + b[i + 6..].iter().take_while(|c| c.is_ascii_whitespace()).count();
        let before = if i == 0 { b' ' } else { b[i - 1] };
        // "...import(x)" yayma işlecidir, "a.import(x)" ise bir yöntem
        let dot = before == b'.' && !src[..i].ends_with("...");
        if b.get(k) != Some(&b'(') || dot || before.is_ascii_alphanumeric() || matches!(before, b'_' | b'$' | b'#') || before >= 128 { continue }
        o.push_str(&src[from..i]);
        o.push_str(&format!("$kizilAl({base},"));
        from = k + 1;
    }
    if from == 0 { return src.into() }
    o.push_str(&src[from..]);
    o.into()
}
fn source(src: &str) -> Source<'static, boa_engine::parser::source::UTF8Input<&[u8]>> {
    Source::from_bytes(src)
}

/// Çizgesi beklenen modülün sahibi
#[derive(Clone, Copy)]
enum Who { Tag(Id), Call(u32) }
struct Wait { who: Who, url: String, module: Option<Module> }

struct Hooks;
impl HostHooks for Hooks {
    fn ensure_can_compile_strings(&self, _: boa_engine::realm::Realm, params: &[JsString], body: &JsString, _: bool, _: &mut Context) -> JsResult<()> {
        if deep(&body.to_std_string_lossy()) || params.iter().any(|p| deep(&p.to_std_string_lossy())) { Err(stop()) } else { Ok(()) }
    }
    fn max_buffer_size(&self, _: &mut Context) -> u64 {
        128 << 20
    }
    fn local_timezone_offset_seconds(&self, _: i64) -> i32 {
        // Türkiye saati; gerçek saat dilimi parmak izi olmasın diye sabittir
        3 * 3600
    }
}

/// Betik motoru artık kullanılamaz
struct Dead;
type Done<T> = Result<T, Dead>;

pub struct Js {
    c: Context,
    gate: JsObject,
    mods: Rc<Mods>,
    waits: Vec<Wait>,
    ready: HashMap<Id, Module>,
}

impl Js {
    fn new() -> Result<Self, String> {
        let mods = Rc::new(Mods::default());
        let mut c = Context::builder().module_loader(mods.clone()).job_executor(Rc::new(Queue::default())).host_hooks(Rc::new(Hooks)).instructions_remaining(FUEL).build().map_err(|e| e.to_string())?;
        let l = c.runtime_limits_mut();
        l.set_loop_iteration_limit(40_000_000);
        l.set_recursion_limit(1200);
        l.set_stack_size_limit(200_000);
        let o = JsObject::with_object_proto(c.intrinsics());
        for (name, f) in NATIVE {
            let f = FunctionObjectBuilder::new(c.realm(), NativeFunction::from_fn_ptr(*f)).name(js_string!(*name)).build();
            o.create_data_property_or_throw(js_string!(*name), f, &mut c).map_err(|e| e.to_string())?;
        }
        let f = c.eval(Source::from_bytes(PRELUDE)).map_err(|e| e.to_string())?;
        let g = c.global_object().into();
        let gate = f.as_callable().ok_or("giriş")?.call(&JsValue::undefined(), &[o.into(), g], &mut c).map_err(|e| e.to_string())?;
        Ok(Self { gate: gate.as_object().ok_or("kapı")?.clone(), c, mods, waits: vec![], ready: HashMap::new() })
    }
    fn end<T>(&mut self, r: JsResult<T>) -> Done<Option<T>> {
        let r = match r {
            Ok(v) => Some(v),
            Err(e) if e.as_engine().is_some() => return Err(Dead),
            Err(e) => { let _ = page(|p| p.complain(&e.to_string())); None }
        };
        self.c.run_jobs().map_err(|_| Dead)?;
        Ok(r)
    }
    fn gate(&mut self, a: &[JsValue]) -> Done<Option<JsValue>> {
        let r = self.gate.call(&JsValue::undefined(), a, &mut self.c);
        self.end(r)
    }
    /// Dinleyiciler engellemediyse true
    fn ask(&mut self, a: &[JsValue]) -> Done<bool> {
        Ok(self.gate(a)?.is_none_or(|v| v.as_boolean() != Some(false)))
    }
    /// `at`: betiğin adresi; göreli import() çağrıları buna göre çözülür
    fn eval(&mut self, src: &str, at: &str) -> Done<()> {
        if deep(src) {
            let _ = page(|p| p.complain("betik aşırı iç içe"));
            return Ok(());
        }
        let own = page(|p| p.base_no(at)).map_err(|_| Dead)?;
        let new = bridge(src, own);
        let mut r = Script::parse(source(&new), None, &mut self.c);
        if r.is_err() && matches!(new, std::borrow::Cow::Owned(_)) { r = Script::parse(source(src), None, &mut self.c) }
        let r = match r {
            Err(e) => Err(e),
            Ok(x) => {
                // Belirli aralıklarla durup süreyi ve belleği denetler
                let mut f = std::pin::pin!(x.evaluate_async_with_budget(&mut self.c, 400_000));
                let mut w = std::task::Context::from_waker(std::task::Waker::noop());
                loop {
                    match f.as_mut().poll(&mut w) {
                        std::task::Poll::Ready(r) => break r.map(drop),
                        std::task::Poll::Pending => if page(|_| ()).is_err() { return Err(Dead) },
                    }
                }
            }
        };
        self.end(r).map(drop)
    }

    /// Modülü okur ve listeye koyar
    fn admit(&mut self, key: String, at: &str, src: &str, json: bool) -> Option<Module> {
        let r = if deep(src) { None } else if json { Some(Module::parse_json(JsString::from(src), &mut self.c)) } else {
            let own = page(|p| p.base_no(at)).ok()?;
            // Boa, dosyanın sonundaki noktalı virgülsüz "export {…}" bildirimini okuyamıyor
            let src = &format!("{src}\n;");
            let new = bridge(src, own);
            let path = std::path::Path::new(at);
            let mut r = Module::parse(source(&new).with_path(path), None, &mut self.c);
            if r.is_err() && matches!(new, std::borrow::Cow::Owned(_)) { r = Module::parse(source(src).with_path(path), None, &mut self.c) }
            Some(r)
        };
        let m = match r {
            Some(Ok(m)) => Some(m),
            Some(Err(e)) => { let _ = page(|p| p.complain(&format!("{at}: {e}"))); None }
            None => { let _ = page(|p| p.complain("modül aşırı iç içe")); None }
        };
        if !key.is_empty() { self.mods.map.borrow_mut().insert(key, m.clone()); }
        m
    }
    /// Bekleyen çizgeleri dener: eksik dosyalar istenir, tamamlananlar çalışma sırasına girer
    fn advance(&mut self) -> Done<()> {
        let mut keep = vec![];
        for mut w in std::mem::take(&mut self.waits) {
            if w.module.is_none() {
                match self.mods.map.borrow().get(&w.url) {
                    Some(m) => w.module = m.clone(),
                    None => { page(|p| p.bring(&w.url)).map_err(|_| Dead)?; keep.push(w); continue }
                }
            }
            let Some(m) = w.module.clone() else { self.settled(w.who, Err("modül alınamadı".into()))?; continue };
            self.mods.missing.borrow_mut().clear();
            let r = m.load(&mut self.c);
            self.c.run_jobs().map_err(|_| Dead)?;
            let lost = std::mem::take(&mut *self.mods.missing.borrow_mut());
            match r.state() {
                PromiseState::Fulfilled(_) => self.settled(w.who, Ok(m))?,
                _ if !lost.is_empty() => { page(|p| lost.iter().for_each(|u| p.bring(u))).map_err(|_| Dead)?; keep.push(w) }
                PromiseState::Rejected(e) => { let t = e.display().to_string(); self.settled(w.who, Err(t))? }
                PromiseState::Pending => keep.push(w),
            }
        }
        self.waits.append(&mut keep);
        Ok(())
    }
    /// Çizge tamamlandı ya da kurulamadı
    fn settled(&mut self, who: Who, r: Result<Module, String>) -> Done<()> {
        match (who, r) {
            (Who::Tag(n), Ok(m)) => { self.ready.insert(n, m); page(|p| p.graphed(n, true)).map_err(|_| Dead) }
            (Who::Tag(n), Err(e)) => page(|p| { p.complain(&e); p.graphed(n, false) }).map_err(|_| Dead),
            (Who::Call(i), Ok(m)) => {
                let a = match self.start(&m) { Ok(p) => [JsValue::from(p), m.namespace(&mut self.c).into()], Err(e) if e.as_engine().is_some() => return Err(Dead), Err(e) => [JsValue::undefined(), e.into_opaque(&mut self.c).map_err(|_| Dead)?] };
                let [a, b] = a;
                self.gate(&[s("brought"), JsValue::from(i), a, b]).map(drop)
            }
            (Who::Call(i), Err(e)) => self.gate(&[s("brought"), JsValue::from(i), JsValue::undefined(), s(&e)]).map(drop),
        }
    }
    fn start(&mut self, m: &Module) -> JsResult<boa_engine::object::builtins::JsPromise> {
        m.link(&mut self.c)?;
        m.evaluate(&mut self.c)
    }

    fn job(&mut self, me: &Rc<RefCell<Page>>, j: Job) -> Done<()> {
        let e = |t: &str| JsValue::from(JsString::from(t));
        match j {
            Job::Boot => {}
            Job::Script(id, src) => {
                self.gate(&[e("script"), n(Some(id))])?;
                let at = page(|p| p.script_at(id)).map_err(|_| Dead)?;
                self.eval(&src, &at)?;
                self.gate(&[e("script"), n(None)])?;
            }
            Job::Code(src) => self.eval(&src, "")?,
            Job::Graph(id, url, src) => {
                let module = match src { Some(t) => match self.admit(String::new(), &url, &t, false) { Some(m) => Some(m), None => return self.settled(Who::Tag(id), Err("modül okunamadı".into())) }, None => None };
                self.waits.push(Wait { who: Who::Tag(id), url, module });
                self.advance()?;
            }
            Job::Module(url, got, json) => {
                match got { Some((at, t)) => drop(self.admit(url, &at, &t, json)), None => drop(self.mods.map.borrow_mut().insert(url, None)) }
                // Art arda gelen dosyalar bitince tek seferde denenir
                if !me.borrow().jobs.iter().any(|j| matches!(j, Job::Module(..))) { self.advance()? }
            }
            Job::Run(id) => if let Some(m) = self.ready.remove(&id) {
                let r = self.start(&m);
                if let Some(p) = self.end(r)? { self.gate(&[e("await"), p.into()])?; }
            },
            Job::Bring(i, url) => match url {
                Some(url) => { self.waits.push(Wait { who: Who::Call(i), url, module: None }); self.advance()? }
                None => self.settled(Who::Call(i), Err("modül adresi çözülemedi".into()))?,
            },
            Job::Loaded(id, ok) => drop(self.gate(&[e("loaded"), n(Some(id)), e(if ok { "load" } else { "error" })])?),
            Job::Ready => drop(self.gate(&[e("ready")])?),
            Job::Load => {
                self.gate(&[e("load")])?;
                let mut p = me.borrow_mut();
                p.judge = Some(Instant::now() + Duration::from_millis(900));
            }
            Job::Timer(i) => drop(self.gate(&[e("timer"), JsValue::from(i)])?),
            Job::Fetch(i, st, url, head, body) => {
                let l = list([s(&url), s(&head)], &mut self.c).map_err(|_| Dead)?;
                self.gate(&[e("fetch"), JsValue::from(i), JsValue::from(st), l, s(&body)])?;
            }
            Job::Click { at, hit, x, y, new } => {
                let (hit, old, sy) = { let mut p = me.borrow_mut(); p.gesture = Instant::now(); let hit = at.map_or(hit, |a| p.dom.as_ref().and_then(|d| paint::target(d, a))); (hit, hit.and_then(|h| p.toggle(h)), p.y) };
                let Some(t) = at.or(hit) else { return Ok(()) };
                let pos = list([JsValue::from(x as f64), JsValue::from((y - sy) as f64), JsValue::from(if new { 1 } else { 0 }), JsValue::from(new)], &mut self.c).map_err(|_| Dead)?;
                let l = list(["pointerdown", "mousedown", "pointerup", "mouseup", "click"].map(e), &mut self.c).map_err(|_| Dead)?;
                let ok = self.ask(&[e("mouse"), n(Some(t)), pos, l])?;
                let mut p = me.borrow_mut();
                match (old, hit) {
                    (Some(o), Some(h)) => if ok { p.jobs.push_back(Job::Input(h, "input")); p.jobs.push_back(Job::Input(h, "change")) } else { p.values.extend(o); p.soon(0) },
                    (_, Some(h)) if ok => p.click(h, x, new),
                    (_, None) => p.leave(),
                    _ => {}
                }
            }
            Job::Key(k) => {
                let (name, code) = match k { Key::Back => ("Backspace", 8), Key::Del => ("Delete", 46), Key::Left => ("ArrowLeft", 37), Key::Right => ("ArrowRight", 39), Key::Up => ("ArrowUp", 38), Key::Down => ("ArrowDown", 40), Key::Home => ("Home", 36), Key::End => ("End", 35), Key::Enter => ("Enter", 13), Key::Tab | Key::BackTab => ("Tab", 9), Key::Esc => ("Escape", 27) };
                let v = |t: &str| [e("key"), JsValue::from(0), e(t), e(name), JsValue::from(code)];
                if self.ask(&v("keydown"))? { me.borrow_mut().edited(|p| p.key(k)) }
                self.gate(&v("keyup"))?;
            }
            Job::Text(t) => {
                let one = t.chars().count() == 1;
                let code = t.chars().next().map_or(0, |c| c.to_ascii_uppercase() as u32);
                let v = |k: &str| [e("key"), JsValue::from(0), e(k), s(&t), JsValue::from(code)];
                if !one || self.ask(&v("keydown"))? && self.ask(&v("keypress"))? { me.borrow_mut().edited(|p| p.type_in(&t)) }
                if one { self.gate(&v("keyup"))?; }
            }
            Job::Input(i, k) => drop(self.gate(&[e("input"), n(Some(i)), e(k)])?),
            Job::Focus(i) => drop(self.gate(&[e("focus"), n(i)])?),
            Job::Submit(f, by) => if self.ask(&[e("submit"), n(Some(f)), n(by)])? { me.borrow_mut().send_form(by, f) },
            Job::Hover(a, b) => drop(self.gate(&[e("hover"), n(a), n(b)])?),
            Job::Roll(i) => drop(self.gate(&[e("roll"), n(Some(i))])?),
            Job::Win(t) => drop(self.gate(&[e("win"), e(t)])?),
            Job::Hash(a, b) => drop(self.gate(&[e("hash"), s(&a), s(&b)])?),
            Job::Pop => drop(self.gate(&[e("pop")])?),
        }
        Ok(())
    }
}

/// Bir işi çalıştırır. Betik motorundaki bir çökme ya da takılma sayfayı düşürmez, yalnızca betiği kapatır.
pub fn step(me: &Rc<RefCell<Page>>, js: &mut Option<Js>, j: Job) {
    {
        let mut p = me.borrow_mut();
        if !p.scripting { return }
        p.until = Instant::now() + LONGEST;
        p.forced = 0;
    }
    let boot = matches!(j, Job::Boot);
    if boot {
        HERE.with(|h| *h.borrow_mut() = Rc::downgrade(me));
        let _ = catch_unwind(AssertUnwindSafe(|| *js = None));
        match catch_unwind(Js::new) {
            Ok(Ok(x)) => { *js = Some(x); return }
            Ok(Err(e)) => crate::store::log(&format!("betik motoru: {e}")),
            Err(_) => {}
        }
        me.borrow_mut().give_up();
        return;
    }
    let Some(x) = js.as_mut() else { return };
    match catch_unwind(AssertUnwindSafe(|| x.job(me, j))) {
        Ok(Ok(())) => return,
        Ok(Err(Dead)) => { let _ = catch_unwind(AssertUnwindSafe(|| *js = None)); }
        // Yarım kalmış motor bırakılırken yeniden çökebilir; belleği feda edilir
        Err(_) => std::mem::forget(js.take()),
    }
    me.borrow_mut().give_up();
}

// ---- yerel işlevler ----

macro_rules! ok { ($e:expr) => { Ok(JsValue::from($e)) }; }

const NATIVE: &[(&str, NativeFunctionPointer)] = &[
    ("kind", |_, a, _| { let i = id(a, 0); ok!(page(|p| { p.kept.insert(i); match p.d().nodes.get(i).map(|x| &x.data) { Some(Data::Doc) => 9, Some(Data::Text(_)) => 3, Some(Data::Elem { tag, .. }) if tag == FRAG => 11, Some(Data::Elem { tag, .. }) if tag == SHADE => 12, Some(Data::Comment(_)) => 8, _ => 1 } })?) }),
    ("tag", |_, a, _| { let i = id(a, 0); Ok(s(&page(|p| p.has(i).then(|| p.d().tag(i).to_string()).unwrap_or_default())?)) }),
    ("svg", |_, a, _| { let i = id(a, 0); ok!(page(|p| p.has(i) && p.d().up(i, |d, x| d.tag(x) == "svg").is_some() || p.has(i) && matches!(p.d().tag(i), "path" | "g" | "circle" | "rect" | "line" | "polyline" | "polygon" | "ellipse" | "use" | "defs" | "tspan" | "linearGradient" | "stop"))?) }),
    ("up", |_, a, _| { let i = id(a, 0); Ok(n(page(|p| p.d().nodes.get(i).and_then(|x| x.parent).filter(|x| p.d().tag(*x) != FRAG || p.kept.contains(x)))?)) }),
    ("kids", |_, a, c| { let i = id(a, 0); let l = page(|p| p.d().nodes.get(i).map(|x| x.kids.clone()).unwrap_or_default())?; list(l.into_iter().map(|k| n(Some(k))), c) }),
    ("side", |_, a, _| { let (i, d) = (id(a, 0), num(a, 1)); Ok(n(page(|p| { let u = p.d().nodes.get(i)?.parent?; let k = &p.d().nodes[u].kids; let at = k.iter().position(|x| *x == i)?; if d > 0.0 { k.get(at + 1) } else { at.checked_sub(1).and_then(|x| k.get(x)) }.copied() })?)) }),
    ("live", |_, a, _| { let i = id(a, 0); ok!(page(|p| p.has(i) && p.d().live(i))?) }),
    ("before", |_, a, _| { let (x, y) = (id(a, 0), id(a, 1)); ok!(page(|p| p.has(x) && p.has(y) && p.d().path(x) < p.d().path(y))?) }),
    ("get", |_, a, _| { let i = id(a, 0); Ok(s(&page(|p| if !p.has(i) { String::new() } else if let Data::Comment(t) = &p.d().nodes[i].data { t.clone() } else { p.d().text(i) })?)) }),
    ("say", |_, a, c| { let (i, t) = (id(a, 0), text(a, 1, c)?); page(|p| { if !p.has(i) { return } let st = p.d().nodes[i].parent.is_some_and(|u| p.d().tag(u) == "style"); if let Data::Text(x) | Data::Comment(x) = &mut p.dm().nodes[i].data { *x = t } p.touch(st) })?; ok!(true) }),
    ("fill", |_, a, c| { let (i, t) = (id(a, 0), text(a, 1, c)?); page(|p| if p.has(i) { p.empty(i); if !t.is_empty() { let x = p.dm().make(Data::Text(t)); p.dm().insert(i, x, None); } let st = p.d().tag(i) == "style"; p.touch(st); if p.d().tag(i) == "title" { p.retitle() } })?; ok!(true) }),
    ("text", |_, a, c| { let t = text(a, 0, c)?; new_node(Data::Text(t)) }),
    ("remark", |_, a, c| { let t = text(a, 0, c)?; new_node(Data::Comment(t)) }),
    ("make", |_, a, c| { let t = text(a, 0, c)?; new_node(Data::Elem { tag: t.chars().take(80).collect(), attrs: vec![] }) }),
    ("shade", |_, a, _| { let (i, make) = (id(a, 0), yes(a, 1)); Ok(n(page(|p| { if !p.has(i) || !p.d().is_elem(i) { return None } if make && !p.d().full() { let s = p.dm().attach(i); p.touch(true); return Some(s) } p.d().shades.get(&i).copied() })?)) }),
    ("slot", |_, a, _| { let i = id(a, 0); Ok(n(page(|p| if p.has(i) && !p.d().shades.is_empty() { p.d().slot_of(i) } else { None })?)) }),
    ("assigned", |_, a, c| { let i = id(a, 0); let l = page(|p| if p.has(i) { p.d().assigned(i) } else { vec![] })?; list(l.into_iter().map(|k| n(Some(k))), c) }),
    ("sheet", |_, a, c| { let (i, t) = (num(a, 0) as u32, text(a, 1, c)?); page(|p| { if p.made.len() < 20_000 || p.made.contains_key(&i) { p.made.insert(i, format!("s{t}").into()); } if p.adopted.values().any(|l| l.contains(&i)) { p.touch(true) } })?; ok!(true) }),
    ("adopt", |_, a, c| { let (i, t) = (id(a, 0), text(a, 1, c)?); page(|p| if p.has(i) { p.adopted.insert(i, t.split(',').filter_map(|x| x.parse().ok()).collect()); p.touch(true) })?; ok!(true) }),
    ("frag", |_, _, _| new_node(Data::Elem { tag: FRAG.into(), attrs: vec![] })),
    ("put", |_, a, _| { let (u, i, b) = (id(a, 0), id(a, 1), id(a, 2)); ok!(page(|p| { if !p.has(u) || !p.has(i) || !p.d().fits(u, i) { return false } let was = p.styled(i); p.dm().insert(u, i, (b != usize::MAX).then_some(b)); let st = was || p.styled(i) || p.d().tag(u) == "style"; p.ids = None; p.touch(st); true })?) }),
    ("off", |_, a, _| { let i = id(a, 0); page(|p| if p.has(i) { let st = p.styled(i); p.dm().detach(i); p.ids = None; p.touch(st) })?; ok!(true) }),
    ("copy", |_, a, _| { let (i, d) = (id(a, 0), yes(a, 1)); Ok(n(page(|p| if p.has(i) { p.dm().copy(i, d) } else { None })?)) }),
    ("html", |_, a, c| { let (i, t) = (id(a, 0), text(a, 1, c)?); ok!(page(|p| { if !p.has(i) || p.d().full() { return false } let mut st = p.styled(i); p.empty(i); html::parse_into(p.dm(), i, &t); if t.contains("<style") || t.contains("<link") { st = true } if t.contains("<script") { let mut l = vec![]; p.d().walk(i, &mut |d, x| { if d.tag(x) == "script" { l.push(x) } true }); p.ran.extend(l) } p.ids = None; p.touch(st); true })?) }),
    ("inner", |_, a, _| { let i = id(a, 0); Ok(s(&page(|p| { let mut o = String::new(); if p.has(i) { for k in &p.d().nodes[i].kids { html::write(p.d(), *k, &mut o, 0) } } o })?)) }),
    ("outer", |_, a, _| { let i = id(a, 0); Ok(s(&page(|p| { let mut o = String::new(); if p.has(i) { html::write(p.d(), i, &mut o, 0) } o })?)) }),
    ("attr", |_, a, c| { let (i, k) = (id(a, 0), text(a, 1, c)?); Ok(opt(page(|p| p.has(i).then(|| p.d().attr(i, &k).map(String::from)).flatten())?)) }),
    ("set", |_, a, c| { let (i, k, v) = (id(a, 0), text(a, 1, c)?, text(a, 2, c)?); page(|p| if p.has(i) { if p.d().attr(i, &k) == Some(&v) { return } p.dm().set_attr(i, &k, Some(&v)); if k == "id" { p.ids = None } let st = matches!(p.d().tag(i), "link" | "style") && p.d().live(i); if p.d().tag(i) == "input" && matches!(k.as_str(), "value" | "checked") { p.values.remove(&i); } p.touch(st) })?; ok!(true) }),
    ("del", |_, a, c| { let (i, k) = (id(a, 0), text(a, 1, c)?); page(|p| if p.has(i) { p.dm().set_attr(i, &k, None); if k == "id" { p.ids = None } let st = matches!(p.d().tag(i), "link" | "style"); p.touch(st) })?; ok!(true) }),
    ("names", |_, a, c| { let i = id(a, 0); let l = page(|p| match p.d().nodes.get(i).map(|x| &x.data) { Some(Data::Elem { attrs, .. }) => attrs.iter().map(|x| s(&x.0)).collect(), _ => vec![] })?; list(l, c) }),
    ("byid", |_, a, c| { let k = text(a, 0, c)?; Ok(n(page(|p| p.byid(&k))?)) }),
    ("find", |_, a, c| { let (i, q) = (id(a, 0), text(a, 1, c)?); page(|p| p.query(i, &q, true)).map(|l| l.map_or(JsValue::null(), |l| n(l.first().copied()))) }),
    ("all", |_, a, c| { let (i, q) = (id(a, 0), text(a, 1, c)?); match page(|p| p.query(i, &q, false))? { Some(l) => list(l.into_iter().map(|x| n(Some(x))), c), None => Ok(JsValue::null()) } }),
    ("is", |_, a, c| { let (i, q) = (id(a, 0), text(a, 1, c)?); page(|p| p.selector(&q).map(|l| p.has(i) && p.d().is_elem(i) && l.iter().any(|x| x.matches(p.d(), i)))).map(|r| r.map_or(JsValue::null(), JsValue::from)) }),
    ("rect", |_, a, c| { let i = id(a, 0); match page(|p| p.rect(i))? { Some(r) => list(r.map(|v| JsValue::from(v as f64)), c), None => Ok(JsValue::null()) } }),
    ("at", |_, a, _| { let (x, y) = (num(a, 0) as f32, num(a, 1) as f32); Ok(n(page(|p| { p.fresh(); let y = y + p.y; p.under(x, y) })?)) }),
    ("look", |_, a, c| { let (i, k) = (id(a, 0), text(a, 1, c)?); Ok(opt(page(|p| p.look(i, &k))?)) }),
    ("val", |_, a, _| { let i = id(a, 0); Ok(s(&page(|p| if p.has(i) { p.current(i) } else { String::new() })?)) }),
    ("setval", |_, a, c| { let (i, v) = (id(a, 0), text(a, 1, c)?); page(|p| if p.has(i) { if let Some(f) = p.focus.as_mut().filter(|f| f.0 == i) { f.1 = v.chars().count() } p.values.insert(i, v); p.touch(false) })?; ok!(true) }),
    ("on", |_, a, _| { let i = id(a, 0); ok!(page(|p| p.has(i) && p.checked(i))?) }),
    ("seton", |_, a, _| { let (i, v) = (id(a, 0), yes(a, 1)); page(|p| if p.has(i) && matches!(p.kind(i).as_str(), "checkbox" | "radio") { if v && p.kind(i) == "radio" { p.toggle(i); } p.values.insert(i, if v { "1" } else { "0" }.into()); p.touch(false) })?; ok!(true) }),
    ("focus", |_, a, _| { let i = id(a, 0); page(|p| { let f = (p.has(i) && p.editable(i)).then(|| (i, p.current(i).chars().count())); if f != p.focus { p.focus = f; p.typed = false; p.soon(0) } })?; ok!(true) }),
    ("act", |_, a, _| { let i = id(a, 0); page(|p| if let Some(t) = p.has(i).then(|| paint::target(p.d(), i)).flatten() { if p.toggle(t).is_some() { p.jobs.push_back(Job::Input(t, "input")); p.jobs.push_back(Job::Input(t, "change")) } else { p.click(t, 0.0, false) } })?; ok!(true) }),
    ("submit", |_, a, _| { let (f, b) = (id(a, 0), id(a, 1)); page(|p| if p.has(f) { let b = p.has(b).then_some(b); p.send_form(b, f) })?; ok!(true) }),
    ("listen", |_, a, c| { let (i, t) = (id(a, 0), text(a, 1, c)?); page(|p| { if matches!(t.as_str(), "load" | "error") && p.has(i) && p.tag(i) == "img" && p.picture(i).is_some_and(|k| !p.sizes.contains_key(&k)) { p.watch(i) } if p.types.len() < 400 && p.types.insert(t) { p.soon(30) } })?; ok!(true) }),
    ("scripts", |_, a, c| {
        let i = id(a, 0);
        let l = page(|p| p.inserted(i))?;
        for (at, src) in l {
            if deep(&src) { continue }
            let own = page(|p| p.base_no(""))?;
            let new = bridge(&src, own);
            let mut r = Script::parse(source(&new), None, c);
            if r.is_err() && matches!(new, std::borrow::Cow::Owned(_)) { r = Script::parse(source(&src), None, c) }
            let r = r.and_then(|x| x.evaluate(c));
            if let Err(e) = r { if e.as_engine().is_some() { return Err(e) } page(|p| p.complain(&e.to_string()))?; }
            let _ = at;
        }
        ok!(true)
    }),
    ("bring", |_, a, c| { let (i, b, t) = (num(a, 0) as u32, num(a, 1) as usize, text(a, 2, c)?); page(|p| { let at = p.bases.get(b).cloned().unwrap_or_default(); let u = p.locate(&t, &at); p.jobs.push_back(Job::Bring(i, u)) })?; ok!(true) }),
    ("locate", |_, a, c| { let (t, at) = (text(a, 0, c)?, text(a, 1, c)?); Ok(opt(page(|p| p.locate(&t, &at))?)) }),
    ("draw", |_, a, c| { let (i, t) = (id(a, 0), text(a, 1, c)?); page(|p| p.draw(i, &t))?; ok!(true) }),
    ("resize", |_, a, _| { let i = id(a, 0); page(|p| { p.boards.remove(&i); p.pics.retain(|k, _| *k.0 != *format!("tuval:{i}")); })?; ok!(true) }),
    ("measure", |_, a, c| { let (f, t) = (text(a, 0, c)?, text(a, 1, c)?); let v = page(|p| crate::canvas::measure(&mut p.sh, &f, &t))?; list(v.map(|v| JsValue::from(v as f64)), c) }),
    ("pixels", |_, a, c| {
        let (i, x, y, w, h) = (id(a, 0), num(a, 1) as i32, num(a, 2) as i32, num(a, 3).clamp(1.0, 16384.0) as u32, num(a, 4).clamp(1.0, 16384.0) as u32);
        if w as usize * h as usize > crate::canvas::MOST { return Ok(JsValue::null()) }
        let Some(v) = page(|p| p.board(i).filter(|b| !b.taint).map(|b| b.read(x, y, w, h)))? else { return Ok(JsValue::null()) };
        let v = boa_engine::object::builtins::AlignedVec::from_iter(64, v);
        Ok(boa_engine::object::builtins::JsArrayBuffer::from_byte_block(v, c)?.into())
    }),
    ("paste", |_, a, c| {
        let (i, w, x, y) = (id(a, 0), num(a, 2) as u32, num(a, 3) as i32, num(a, 4) as i32);
        let Some(b) = a.get(1).and_then(|v| v.as_object()).and_then(|o| boa_engine::object::builtins::JsArrayBuffer::from_object(o.clone()).ok()) else { return ok!(false) };
        let d = b.to_vec().unwrap_or_default();
        page(|p| { if let Some(b) = p.board(i) { b.write(&d, w, x, y) } if p.frame.is_none() { p.frame = Some(Instant::now() + Duration::from_millis(15)) } })?;
        let _ = c;
        ok!(true)
    }),
    ("snap", |_, a, _| { let i = id(a, 0); Ok(opt(page(|p| p.board(i).filter(|b| !b.taint).and_then(|b| b.png()))?)) }),
    ("solid", |_, a, _| { let i = id(a, 0); page(|p| p.solid.insert(i))?; ok!(true) }),
    ("watch", |_, a, _| { let i = id(a, 0); page(|p| if p.has(i) { p.watch(i) })?; ok!(true) }),
    ("natural", |_, a, c| { let i = id(a, 0); match page(|p| p.has(i).then(|| p.picture(i)).flatten().map(|k| p.sizes.get(&k).map_or([0.0, 0.0, 0.0], |s| [s.w, s.h, 1.0])))? { Some(v) => list(v.map(|v| JsValue::from(v as f64)), c), None => Ok(JsValue::null()) } }),
    ("url", |_, _, _| Ok(s(&page(|p| p.addr.to_string())?))),
    ("base", |_, _, _| Ok(s(&page(|p| p.url.to_string())?))),
    ("parse", |_, a, c| {
        let (u, b) = (text(a, 0, c)?, text(a, 1, c)?);
        let r = if b.is_empty() { Url::parse(u.trim()) } else { Url::parse(b.trim()).and_then(|b| b.join(u.trim())) };
        let Ok(u) = r else { return Ok(JsValue::null()) };
        let q = |c: char, v: Option<&str>| v.filter(|v| !v.is_empty()).map_or(String::new(), |v| format!("{c}{v}"));
        let port = u.port().map_or(String::new(), |p| p.to_string());
        let host = u.host_str().unwrap_or("").to_string();
        let l = [u.to_string(), format!("{}:", u.scheme()), if port.is_empty() { host.clone() } else { format!("{host}:{port}") }, host, port, u.path().into(), q('?', u.query()), q('#', u.fragment()), u.origin().ascii_serialization()];
        list(l.iter().map(|x| s(x)), c)
    }),
    ("go", |_, a, c| { let (u, r) = (text(a, 0, c)?, yes(a, 1)); page(|p| p.navigate(&u, r))?; ok!(true) }),
    ("push", |_, a, c| { let (u, r) = (text(a, 0, c)?, yes(a, 1)); ok!(page(|p| p.push(&u, r))?) }),
    ("back", |_, a, _| { let d = num(a, 0) as i32; page(|p| (p.out)(Ev::Hop(d)))?; ok!(true) }),
    ("pop", |_, a, c| { let u = text(a, 0, c)?; page(|p| if p.touched() { if let Ok(u) = Url::parse(&u) { p.gesture = Instant::now() - Duration::from_secs(60); p.follow(u.as_str(), true) } })?; ok!(true) }),
    ("cookie", |_, _, _| Ok(s(&page(|p| p.ctx.net.jar.lock().map(|j| j.script(&p.addr)).unwrap_or_default())?))),
    ("setcookie", |_, a, c| { let t = text(a, 0, c)?; page(|p| if let Ok(mut j) = p.ctx.net.jar.lock() { j.from_script(&p.addr, &t) })?; ok!(true) }),
    ("title", |_, _, _| { page(|p| p.retitle())?; ok!(true) }),
    ("toast", |_, a, c| { let t = text(a, 0, c)?; page(|p| if p.says < 5 { p.says += 1; (p.out)(Ev::Say(format!("Sayfa diyor ki: {}", t.chars().take(160).collect::<String>()))) })?; ok!(true) }),
    ("copyText", |_, a, c| { let t = text(a, 0, c)?; page(|p| if p.touched() { (p.out)(Ev::Copy(t.chars().take(100_000).collect())) })?; ok!(true) }),
    ("film", |_, a, _| { let (i, on, muted) = (id(a, 0), yes(a, 1), yes(a, 2)); ok!(page(|p| p.play(i, on, muted))?) }),
    ("need", |_, a, c| { let t = text(a, 0, c)?; page(|p| if p.touched() { p.needs(&t) })?; ok!(true) }),
    ("inlineOk", |_, _, _| ok!(page(|p| p.csp.inline(""))?)),
    ("size", |_, _, c| { let v = page(|p| [p.vw, p.vh, p.k])?; list(v.map(|v| JsValue::from(v as f64)), c) }),
    ("scroll", |_, _, c| { let v = page(|p| { let h = p.last.as_ref().map_or(p.vh, |l| l.1.h); [p.y, h] })?; list(v.map(|v| JsValue::from(v as f64)), c) }),
    ("roll", |_, a, c| { let i = id(a, 0); match page(|p| { p.rect(i); let r = p.rolls.get(&i).copied().unwrap_or_default(); p.areas.get(&i).map(|a| [r.0.min(a.max.0), r.1.min(a.max.1), a.max.0, a.max.1, a.r.w, a.r.h]) })? { Some(v) => list(v.map(|v| JsValue::from(v as f64)), c), None => Ok(JsValue::null()) } }),
    ("rollTo", |_, a, _| { let (i, x, y) = (id(a, 0), num(a, 1) as f32, num(a, 2) as f32); page(|p| { p.fresh(); if let Some((mx, my)) = p.areas.get(&i).map(|a| a.max) { let (x, y) = (x.clamp(0.0, mx), y.clamp(0.0, my)); let o = p.rolls.get(&i).copied().unwrap_or_default(); if (x - o.0).abs() + (y - o.1).abs() > 0.4 { p.rolls.insert(i, (x, y, o.2 + 1)); p.rolled(i) } } })?; ok!(true) }),
    ("scrollTo", |_, a, _| { let y = num(a, 0).max(0.0) as f32; page(|p| if (p.y - y).abs() > 0.5 { p.y = y; (p.out)(Ev::Scroll(y + 8.0)) })?; ok!(true) }),
    ("media", |_, a, c| { let q = text(a, 0, c)?; ok!(page(|p| css::media(&q, p.media()))?) }),
    ("supports", |_, a, c| ok!(css::supports(&text(a, 0, c)?))),
    ("agent", |_, _, _| Ok(s(net::UA))),
    ("now", |_, _, _| ok!(page(|p| (p.born.elapsed().as_secs_f64() * 10_000.0).round() / 10.0)?)),
    ("rand", |_, a, c| { let mut b = vec![0u8; (num(a, 0) as usize).min(65536)]; ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).map_err(|_| stop())?; list(b.into_iter().map(|v| JsValue::from(v as i32)), c) }),
    ("timer", |_, a, _| { let (i, ms, rep) = (num(a, 0) as u32, num(a, 1).clamp(0.0, 2e9) as u64, yes(a, 2)); page(|p| if p.timers.len() < 5000 { let d = Duration::from_millis(ms.max(1)); p.timers.push((Instant::now() + d, i, rep.then_some(d))) })?; ok!(true) }),
    ("untimer", |_, a, _| { let i = num(a, 0) as u32; page(|p| p.timers.retain(|t| t.1 != i))?; ok!(true) }),
    ("fetch", |_, a, c| { let (i, m, u, h, t) = (num(a, 0) as u32, text(a, 1, c)?, text(a, 2, c)?, text(a, 3, c)?, text(a, 4, c)?); let b = if a.get(5).is_none_or(|v| v.is_null_or_undefined()) { None } else { Some(text(a, 5, c)?) }; page(|p| p.fetch(i, m, u, h, t, b))?; ok!(true) }),
    ("seed", |_, a, c| { let k = yes(a, 0); let l: Vec<(String, String)> = page(|p| p.shelf(k, |m| m.iter().map(|(k, v)| (k.clone(), v.clone())).collect()))?; let l: Vec<JsValue> = l.into_iter().flat_map(|(k, v)| [s(&k), s(&v)]).collect(); list(l, c) }),
    ("keep", |_, a, c| { let (k, n, d) = (yes(a, 0), text(a, 1, c)?, a.get(2).is_none_or(|v| v.is_null())); let v = text(a, 2, c)?; page(|p| p.shelf(k, |m| { if n.is_empty() && d { m.clear() } else if d { m.remove(&n); } else if m.values().map(|v| v.len()).sum::<usize>() < 5_000_000 { m.insert(n, v); } }))?; ok!(true) }),
    ("log", |_, a, c| { let t = text(a, 0, c)?; page(|p| if t.starts_with("Hata") { p.complain(&t) } else if cfg!(feature = "cek") { eprintln!("konsol: {t}") })?; ok!(true) }),
];

pub const FRAG: &str = "#parça";

fn new_node(d: Data) -> JsResult<JsValue> {
    let r = page(|p| (!p.d().full()).then(|| { let i = p.dm().make(d); p.kept.insert(i); i }))?;
    r.map(|i| n(Some(i))).ok_or_else(|| boa_engine::JsNativeError::range().with_message("Belge çok büyük").into())
}
