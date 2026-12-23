/* SPDX-License-Identifier: GPL-3.0-only | Copyright (C) 2026 Ozispro */
// Sayfa betiklerinin gördüğü tarayıcı nesneleri. Belgenin kendisi Rust tarafında durur; buradaki
// nesneler yalnızca düğüm numarası taşır. N: Rust'ın sunduğu işlevler (yalnızca bu sayfanın belgesine dokunur).
((N, G) => {
  'use strict';
  // Boa `source` içinde zaten kaçışlı `/` imini ikinci kez kaçırıyor
  { const g = Object.getOwnPropertyDescriptor(RegExp.prototype, 'source').get, cache = new Map(); Object.defineProperty(RegExp.prototype, 'source', { configurable: true, get() { const s = g.call(this); if (!s.includes('\\\\/')) return s; let r = cache.get(s); if (r === undefined) { r = ''; const o = s.replaceAll('\\/', '/'); let c = false; for (let i = 0; i < o.length; i++) { const x = o[i]; if (x === '\\') { r += x + (o[++i] ?? ''); continue; } if (x === '[') c = true; else if (x === ']') c = false; r += x === '/' && !c ? '\\/' : x; } if (cache.size > 200) cache.clear(); cache.set(s, r); } return r; } }); }
  const custom = new Map(), roots = new Set(), W = new Map(), def = (o, k, get, set) => Object.defineProperty(o, k, { get, set: set || (() => {}), configurable: true, enumerable: true });
  const str = (v) => (v === null || v === undefined ? String(v) : String(v));
  const report = (e) => { try { const m = e instanceof Error ? `${e.name}: ${e.message}` : '', s = e && e.stack || ''; N.log('Hata: ' + (m && !s.includes(m) ? m + '\n' + s : s || String(e))); } catch {} };

  // Dev uzunluklar bütün programın belleğini tüketebilir; makul sınırın üstü hata verir
  const cap = (o, k, big) => { const f = o[k]; Object.defineProperty(o, k, { value: function (...a) { if (big(this, a) > 3e7) throw new RangeError('Çok uzun'); return Reflect.apply(f, this, a); }, writable: true, configurable: true }); };
  cap(String.prototype, 'repeat', (t, a) => Math.max(+a[0] || 0, String(t).length * (+a[0] || 0) / 8)); for (const k of ['padStart', 'padEnd']) cap(String.prototype, k, (t, a) => +a[0] || 0);
  for (const k of ['join', 'fill', 'concat', 'toString']) cap(Array.prototype, k, (t) => (t && +t.length) || 0); cap(Array, 'from', (t, a) => (a[0] && +a[0].length) || 0);

  // ---- olaylar ----
  const L = new WeakMap();
  const lis = (t) => { let m = L.get(t); if (!m) L.set(t, m = new Map()); return m; };
  // `addEventListener(…)` tek başına çağrılınca `this` yoktur: hedef penceredir
  class EventTarget {
    addEventListener(type, fn, o) {
      if (!fn) return;
      const c = typeof o === 'boolean' ? { capture: o } : o || {}, t = this ?? window, m = lis(t), l = m.get(type) || m.set(type, []).get(type);
      if (l.some((x) => x.fn === fn && x.capture === !!c.capture)) return;
      const x = { fn, capture: !!c.capture, once: !!c.once };
      l.push(x);
      if (c.signal) c.signal.addEventListener('abort', () => t.removeEventListener(type, fn, c));
      N.listen(t instanceof Node ? t.$ : -1, String(type));
    }
    removeEventListener(type, fn, o) {
      const cap = !!(typeof o === 'boolean' ? o : o && o.capture), m = L.get(this ?? window), l = m && m.get(type);
      if (l) { const i = l.findIndex((x) => x.fn === fn && x.capture === cap); if (i >= 0) l.splice(i, 1); }
    }
    dispatchEvent(ev) { return dispatch(this ?? window, ev); }
  }
  const edge = (e, a, b) => { const c = getComputedStyle(e); return (parseFloat(c[a]) || 0) + (parseFloat(c[b]) || 0); };
  // Belgenin kendisini kaydıran öğe
  const top1 = (e) => e === document.documentElement || e === document.body;
  // Olay yolu: yuvaya konan düğüm yuvadan, gölge kökü ev sahibinden geçer
  const parentOf = (t, ev, root) => { if (!(t instanceof Node)) return null; if (t === document) return window; if (t instanceof ShadowRoot) return ev && !ev.composed && t === root ? null : t.host; if (roots.size) { const s = wrap(N.slot(t.$)); if (s) return s; } return t.parentNode; };
  // Dışarıdaki dinleyici, gölge ağacının içindeki hedefi ev sahibi olarak görür
  const aim = (t, p) => { while (t instanceof Node) { const r = t.getRootNode(); if (!(r instanceof ShadowRoot)) return t; for (let x = p; x instanceof Node; x = x instanceof ShadowRoot ? x.host : x.parentNode) if (x === r) return t; t = r.host; } return t; };
  function call(t, ev, cap) {
    ev.currentTarget = t;
    const m = L.get(t), l = m && m.get(ev.type);
    if (l) for (const x of [...l]) {
      if (cap !== null && x.capture !== cap) continue;
      if (x.once) t.removeEventListener(ev.type, x.fn, x.capture);
      try { typeof x.fn === 'function' ? x.fn.call(t, ev) : x.fn.handleEvent(ev); } catch (e) { report(e); }
      if (ev.$now) return;
    }
    if (cap !== true) {
      const h = t['on' + ev.type];
      if (typeof h === 'function') try { const r = h.call(t, ev); if (r === false) ev.preventDefault(); } catch (e) { report(e); }
    }
  }
  function dispatch(t, ev) {
    ev.target = ev.target || t; ev.$stop = ev.$now = false;
    const path = [], root = roots.size && t instanceof Node ? t.getRootNode() : null;
    for (let p = parentOf(t, ev, root); p; p = parentOf(p, ev, root)) path.push(p);
    ev.$path = [t, ...path];
    if (root instanceof ShadowRoot) {
      const at = path.map((p) => aim(t, p));
      ev.eventPhase = 1; for (let i = path.length - 1; i >= 0; i--) { ev.target = at[i]; ev.eventPhase = at[i] === path[i] ? 2 : 1; call(path[i], ev, true); if (ev.$stop) return !ev.defaultPrevented; }
      ev.target = t; ev.eventPhase = 2; call(t, ev, null);
      for (let i = 0; i < path.length && !ev.$stop; i++) { ev.target = at[i]; if (at[i] === path[i]) ev.eventPhase = 2; else if (ev.bubbles) ev.eventPhase = 3; else continue; call(path[i], ev, false); }
      ev.eventPhase = 0; ev.currentTarget = null; ev.target = aim(t, document);
      return !ev.defaultPrevented;
    }
    ev.eventPhase = 1; for (const p of [...path].reverse()) { call(p, ev, true); if (ev.$stop) return !ev.defaultPrevented; }
    ev.eventPhase = 2; call(t, ev, null);
    if (ev.bubbles && !ev.$stop) { ev.eventPhase = 3; for (const p of path) { call(p, ev, false); if (ev.$stop) break; } }
    ev.eventPhase = 0; ev.currentTarget = null;
    return !ev.defaultPrevented;
  }
  class Event {
    constructor(type, o = {}) { this.type = String(type); this.bubbles = !!o.bubbles; this.cancelable = !!o.cancelable; this.composed = !!o.composed; this.defaultPrevented = false; this.target = this.currentTarget = this.srcElement = null; this.timeStamp = N.now(); this.isTrusted = false; this.eventPhase = 0; }
    preventDefault() { if (this.cancelable) this.defaultPrevented = true; }
    stopPropagation() { this.$stop = true; }
    stopImmediatePropagation() { this.$stop = this.$now = true; }
    composedPath() { return this.$path || []; }
    initEvent(t, b, c) { this.type = t; this.bubbles = !!b; this.cancelable = !!c; }
    get returnValue() { return !this.defaultPrevented; } set returnValue(v) { if (!v) this.preventDefault(); }
    set cancelBubble(v) { if (v) this.$stop = true; }
  }
  const evc = (name, base, d) => ({ [name]: class extends base { constructor(t, o = {}) { super(t, o); for (const k in d) this[k] = k in o ? o[k] : d[k]; } } })[name];
  const CustomEvent = evc('CustomEvent', Event, { detail: null }); CustomEvent.prototype.initCustomEvent = function (t, b, c, d) { this.initEvent(t, b, c); this.detail = d; };
  const UIEvent = evc('UIEvent', Event, { view: null, detail: 0, composed: true });
  const mods = { ctrlKey: false, shiftKey: false, altKey: false, metaKey: false };
  const MouseEvent = evc('MouseEvent', UIEvent, { ...mods, clientX: 0, clientY: 0, pageX: 0, pageY: 0, screenX: 0, screenY: 0, offsetX: 0, offsetY: 0, x: 0, y: 0, button: 0, buttons: 0, which: 1, relatedTarget: null, movementX: 0, movementY: 0 });
  const PointerEvent = evc('PointerEvent', MouseEvent, { pointerId: 1, pointerType: 'mouse', isPrimary: true, width: 1, height: 1, pressure: 0 });
  const WheelEvent = evc('WheelEvent', MouseEvent, { deltaX: 0, deltaY: 0, deltaMode: 0 });
  const KeyboardEvent = evc('KeyboardEvent', UIEvent, { ...mods, key: '', code: '', keyCode: 0, which: 0, charCode: 0, repeat: false, location: 0, isComposing: false }); KeyboardEvent.prototype.getModifierState = () => false;
  const FocusEvent = evc('FocusEvent', UIEvent, { relatedTarget: null }), InputEvent = evc('InputEvent', UIEvent, { data: null, inputType: '' }), SubmitEvent = evc('SubmitEvent', Event, { submitter: null });
  const MessageEvent = evc('MessageEvent', Event, { data: null, origin: '', source: null, ports: [] }), ErrorEvent = evc('ErrorEvent', Event, { message: '', error: null }), ProgressEvent = evc('ProgressEvent', Event, { lengthComputable: false, loaded: 0, total: 0 });
  const HashChangeEvent = evc('HashChangeEvent', Event, { oldURL: '', newURL: '' }), PopStateEvent = evc('PopStateEvent', Event, { state: null }), AnimationEvent = evc('AnimationEvent', Event, { animationName: '' }), TransitionEvent = evc('TransitionEvent', Event, { propertyName: '' }), StorageEvent = evc('StorageEvent', Event, { key: null }), TouchEvent = evc('TouchEvent', UIEvent, { touches: [], changedTouches: [] });

  // ---- düğümler ----
  const wrap = (i) => {
    if (!(i >= 0) || i === null || i === undefined) return null;
    let n = W.get(i); if (n) return n;
    const k = N.kind(i);
    if (k === 9) return document;
    if (k === 12) return new ShadowRoot(KEY, i);
    if (k === 3) n = new Text(KEY, i); else if (k === 8) n = new Comment(KEY, i);
    else { const t = N.tag(i), up = custom.get(t); n = up ? upgrade(up, i) : new (TAGS[t] || (N.svg(i) ? SVGElement : HTMLElement))(KEY, i); }
    W.set(i, n); return n;
  };
  const list = (a) => { const l = a.map(wrap); l.item = (i) => l[i] || null; Object.defineProperty(l, 'item', { enumerable: false }); l.namedItem = (n) => l.find((e) => e.id === n || e.getAttribute('name') === n) || null; Object.defineProperty(l, 'namedItem', { enumerable: false }); return l; };
  const shadeOf = (i) => { const s = N.shade(i, false); return s >= 0 && s !== null ? s : null; };
  let sides = false;
  // childNodes hep aynı ve güncel nesnedir: `while (l.length)` döngüleri ve DOMPurify'ın kimlik denetimi buna dayanır
  const relist = (n) => { const l = n.$cn, k = N.kids(n.$); let i = 0; if (l.length === k.length) while (i < k.length && l[i].$ === k[i]) i++; if (i < k.length || l.length !== k.length) { l.length = 0; for (const x of k) l.push(wrap(x)); } return l; };
  const KEY = Symbol('k'); let pending = -1;
  const obs = new Set(); let noted = [];
  const note = (r) => { if (obs.size) { if (!noted.length) queueMicrotask(flush); noted.push(r); } };
  const flush = () => { const l = noted; noted = []; for (const o of [...obs]) { const m = l.filter((r) => o.$t.some(([n, c]) => (r.target === n || c.subtree && n.contains(r.target)) && (r.type === 'childList' ? c.childList : r.type === 'attributes' ? c.attributes || c.attributeFilter || c.attributeOldValue : c.characterData))); if (m.length) try { o.$f.call(o, m, o); } catch (e) { report(e); } } };
  const toNode = (x) => (x instanceof Node ? x : document.createTextNode(str(x)));
  class Node extends EventTarget {
    constructor(k, i) { super(); if (k !== KEY) { if (pending < 0) throw new TypeError('Illegal constructor'); i = pending; pending = -1; W.set(i, this); } Object.defineProperty(this, '$', { value: i }); }
    // DOMPurify gibi kitaplıklar okuyucuları doğrudan Node.prototype'tan alıp başka düğümlere uygular
    get nodeType() { return this instanceof Element ? 1 : this.nodeType; } get nodeName() { return this.nodeName; } get ownerDocument() { if (sides) { const r = this.getRootNode(); if (r instanceof SideDocument) return r; } return document; }
    get parentNode() { return wrap(N.up(this.$)); }
    get parentElement() { const p = this.parentNode; return p instanceof Element ? p : null; }
    get childNodes() { if (!this.$cn) Object.defineProperty(this, '$cn', { value: list([]) }); return relist(this); }
    get firstChild() { return wrap(N.kids(this.$)[0]); } get lastChild() { const k = N.kids(this.$); return wrap(k[k.length - 1]); }
    get nextSibling() { return wrap(N.side(this.$, 1)); } get previousSibling() { return wrap(N.side(this.$, -1)); }
    get isConnected() { return N.live(this.$); }
    get textContent() { return N.get(this.$); } set textContent(v) { if (this instanceof CharacterData) { this.data = v; return; } N.fill(this.$, v === null || v === undefined ? '' : String(v)); if (this.$cn) relist(this); if (this.$sheet) this.$sheet.$r = null; if (roots.size) slots(this); note({ type: 'childList', target: this, addedNodes: [], removedNodes: [] }); }
    get nodeValue() { return this instanceof CharacterData ? this.data : null; } set nodeValue(v) { if (this instanceof CharacterData) this.data = v; }
    get baseURI() { return location.href; }
    hasChildNodes() { return N.kids(this.$).length > 0; }
    contains(o) { for (; o; o = o.parentNode) if (o === this) return true; return false; }
    getRootNode(o) { let n = this, p; while ((p = n.parentNode)) n = p; return o && o.composed && n instanceof ShadowRoot ? n.host.getRootNode(o) : n; }
    insertBefore(n, b) {
      if (!(n instanceof Node)) throw new TypeError('Node bekleniyordu');
      if (n.contains(this)) throw new DOMException('Döngü', 'HierarchyRequestError');
      const add = n instanceof DocumentFragment ? [...n.childNodes] : [n];
      const last = !b && this.$cn && this.$cn.length;
      const from = n.parentNode;
      for (const x of add) { if (!N.put(this.$, x.$, b ? b.$ : -1)) throw new RangeError('Belge çok büyük'); }
      if (from && from.$cn) relist(from); if (this.$cn) { if (!b && from === null && this.$cn.length === last) for (const x of add) this.$cn.push(x); else relist(this); }
      for (const x of add) born(x);
      if (this.$sheet) this.$sheet.$r = null; if (roots.size) slots(this);
      note({ type: 'childList', target: this, addedNodes: [...add], removedNodes: [], nextSibling: b || null, previousSibling: null });
      return n;
    }
    appendChild(n) { return this.insertBefore(n, null); }
    removeChild(n) { if (!n || n.parentNode !== this) throw new DOMException('Alt öğe değil', 'NotFoundError'); N.off(n.$); if (this.$cn) { const i = this.$cn.indexOf(n); if (i >= 0) this.$cn.splice(i, 1); } gone(n); if (this.$sheet) this.$sheet.$r = null; if (roots.size) slots(this); note({ type: 'childList', target: this, addedNodes: [], removedNodes: [n] }); return n; }
    replaceChild(n, o) { this.insertBefore(n, o); this.removeChild(o); return o; }
    cloneNode(deep) { return wrap(N.copy(this.$, !!deep)); }
    normalize() {} isSameNode(o) { return o === this; } isEqualNode(o) { return !!o && N.outer(this.$) === N.outer(o.$); }
    compareDocumentPosition(o) { if (o === this) return 0; if (this.contains(o)) return 20; if (o.contains(this)) return 10; return N.before(this.$, o.$) ? 4 : 2; }
    before(...a) { const p = this.parentNode; a.forEach((x) => p && p.insertBefore(toNode(x), this)); }
    after(...a) { const p = this.parentNode, n = this.nextSibling; a.forEach((x) => p && p.insertBefore(toNode(x), n)); }
    replaceWith(...a) { this.before(...a); this.remove(); }
    remove() { const p = this.parentNode; if (p) p.removeChild(this); }
  }
  Object.entries({ ELEMENT_NODE: 1, ATTRIBUTE_NODE: 2, TEXT_NODE: 3, COMMENT_NODE: 8, DOCUMENT_NODE: 9, DOCUMENT_FRAGMENT_NODE: 11, DOCUMENT_POSITION_FOLLOWING: 4, DOCUMENT_POSITION_PRECEDING: 2, DOCUMENT_POSITION_CONTAINS: 8, DOCUMENT_POSITION_CONTAINED_BY: 16 }).forEach(([k, v]) => { Node[k] = Node.prototype[k] = v; });
  // Belgeye giren betikler çalıştırılır, özel öğeler uyandırılır
  const born = (x) => { if (!(x instanceof Element) || !N.live(x.$)) return; N.scripts(x.$); wake(x); };
  const wake = (x) => { if (custom.size || roots.size) for (const e of [x, ...list(N.all(x.$, '*'))]) { if (e.connectedCallback && !e.$on) { e.$on = true; try { e.connectedCallback(); } catch (r) { report(r); } } const s = roots.size ? shadeOf(e.$) : null; if (s !== null) for (const c of wrap(s).children) wake(c); } };
  const gone = (x) => { if (custom.size && x instanceof Element) for (const e of [x, ...list(N.all(x.$, '*'))]) if (e.$on) { e.$on = false; try { e.disconnectedCallback && e.disconnectedCallback(); } catch (r) { report(r); } if (e.$sr) for (const c of e.$sr.children) gone(c); } };
  class CharacterData extends Node {
    get data() { return N.get(this.$); } set data(v) { N.say(this.$, str(v)); note({ type: 'characterData', target: this }); }
    get nodeValue() { return this.data; } set nodeValue(v) { this.data = v; } get textContent() { return this.data; } set textContent(v) { this.data = v; } get length() { return this.data.length; }
    appendData(s) { this.data += s; } get wholeText() { return this.data; }
    splitText(i) { const d = this.data, t = document.createTextNode(d.slice(i)); this.data = d.slice(0, i); this.parentNode && this.parentNode.insertBefore(t, this.nextSibling); return t; }
  }
  class Text extends CharacterData { constructor(k, i) { super(KEY, k === KEY ? i : N.text(k === undefined ? '' : str(k))); if (k !== KEY) W.set(this.$, this); } get nodeType() { return 3; } get nodeName() { return '#text'; } }
  class Comment extends CharacterData { constructor(k, i) { super(KEY, k === KEY ? i : N.remark(k === undefined ? '' : str(k))); if (k !== KEY) W.set(this.$, this); } get nodeType() { return 8; } get nodeName() { return '#comment'; } }

  const sel = (n, s, f) => { const r = f(n.$, String(s)); if (r === null) throw new DOMException(`'${s}' geçerli bir seçici değil`, 'SyntaxError'); return r; };
  const parentMix = {
    querySelector(s) { return wrap(sel(this, s, N.find)); }, querySelectorAll(s) { return list(sel(this, s, N.all)); },
    getElementsByTagName(t) { return list(N.all(this.$, t === '*' ? '*' : String(t).toLowerCase())); },
    getElementsByClassName(c) { return list(N.all(this.$, String(c).trim().split(/\s+/).map((x) => '.' + CSS.escape(x)).join(''))); },
    append(...a) { a.forEach((x) => this.appendChild(toNode(x))); }, prepend(...a) { const f = this.firstChild; a.forEach((x) => this.insertBefore(toNode(x), f)); }, replaceChildren(...a) { this.textContent = ''; this.append(...a); },
  };
  const parentGet = { children() { return list(N.kids(this.$).filter((i) => N.kind(i) === 1)); }, firstElementChild() { return this.children[0] || null; }, lastElementChild() { const c = this.children; return c[c.length - 1] || null; }, childElementCount() { return this.children.length; } };
  const mix = (C) => { Object.assign(C.prototype, parentMix); for (const k in parentGet) def(C.prototype, k, parentGet[k]); };

  class DOMTokenList {
    constructor(e, a) { Object.defineProperty(this, 'e', { value: e }); Object.defineProperty(this, 'a', { value: a }); }
    get l() { return [...new Set((N.attr(this.e.$, this.a) || '').split(/\s+/).filter(Boolean))]; }
    w(l) { this.e.setAttribute(this.a, l.join(' ')); }
    contains(c) { return this.l.includes(String(c)); } add(...c) { const l = this.l, n = c.map(String).filter((x) => !l.includes(x)); if (n.length) this.w([...l, ...n]); } remove(...c) { const l = this.l; if (c.some((x) => l.includes(String(x)))) this.w(l.filter((x) => !c.map(String).includes(x))); }
    toggle(c, f) { const h = this.contains(c); if (f === undefined ? h : !f) { this.remove(c); return false; } this.add(c); return true; }
    replace(a, b) { if (!this.contains(a)) return false; this.w(this.l.map((x) => (x === a ? b : x))); return true; }
    item(i) { return this.l[i] ?? null; } get length() { return this.l.length; } get value() { return this.l.join(' '); } set value(v) { this.e.setAttribute(this.a, v); } toString() { return this.value; } supports() { return false; }
    forEach(f, t) { this.l.forEach(f, t); } [Symbol.iterator]() { return this.l[Symbol.iterator](); } entries() { return this.l.entries(); } keys() { return this.l.keys(); } values() { return this.l.values(); }
  }
  const dash = (k) => (k.startsWith('--') ? k : k === 'cssFloat' ? 'float' : k.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase()).replace(/^(webkit|moz|ms)-/, '-$1-'));
  const styleEntry = (m, cur) => { const i = cur.indexOf(':'); if (i > 0) { const k = cur.slice(0, i).trim(); m.set(k.startsWith('--') ? k : k.toLowerCase(), cur.slice(i + 1).trim()); } };
  const parseStyle = (s) => {
    const m = new Map();
    if (!s) return m;
    // Tırnak ve ayraç yoksa (çoğu satır içi stil) harf harf gezmeye gerek yok
    if (!/["'()]/.test(s)) { for (const p of s.split(';')) styleEntry(m, p); return m; }
    let d = 0, q = '', cur = ''; for (const c of s + ';') { if (q) { if (c === q) q = ''; } else if (c === '"' || c === "'") q = c; else if (c === '(') d++; else if (c === ')') d--; else if (c === ';' && d <= 0) { styleEntry(m, cur); cur = ''; continue; } cur += c; } return m;
  };
  const styleOf = (e) => {
    const rd = () => parseStyle(N.attr(e.$, 'style') || ''), wr = (m) => e.setAttribute('style', [...m].map(([k, v]) => `${k}: ${v}`).join('; ') + (m.size ? ';' : ''));
    const api = {
      setProperty(k, v, p) { const m = rd(); if (v === '' || v === null || v === undefined) m.delete(dash(k)); else m.set(dash(k), String(v) + (p ? ' !important' : '')); wr(m); }, getPropertyValue(k) { return (rd().get(dash(k)) || '').replace(/\s*!important$/, ''); }, removeProperty(k) { const o = this.getPropertyValue(k); this.setProperty(k, ''); return o; }, getPropertyPriority(k) { return /!important$/.test(rd().get(dash(k)) || '') ? 'important' : ''; }, item(i) { return [...rd().keys()][i] || ''; },
    };
    return new Proxy(api, { get: (t, k) => (typeof k !== 'string' ? undefined : k in t ? t[k] : k === 'cssText' ? N.attr(e.$, 'style') || '' : k === 'length' ? rd().size : /^\d+$/.test(k) ? t.item(+k) : t.getPropertyValue(k)), set: (t, k, v) => { if (k === 'cssText') e.setAttribute('style', v); else t.setProperty(k, v); return true; }, has: () => true });
  };
  const EVS = 'click dblclick mousedown mouseup mousemove mouseover mouseout mouseenter mouseleave keydown keyup keypress input change submit reset focus blur load error scroll resize touchstart touchend touchmove wheel contextmenu pointerdown pointerup pointermove toggle select animationend transitionend DOMContentLoaded hashchange popstate message beforeunload unload pageshow pagehide readystatechange play pause ended'.split(' ');
  const handlers = (P) => EVS.forEach((t) => { const k = Symbol(t); def(P, 'on' + t, function () { if (this[k] === undefined && this instanceof Element) { const s = N.attr(this.$, 'on' + t); this[k] = s ? inline(s, this) : null; } return this[k] || null; }, function (f) { this[k] = typeof f === 'function' ? f : null; if (f) N.listen(this instanceof Node ? this.$ : -1, t); }); });
  const inline = (s) => { if (!N.inlineOk()) return null; try { return new Function('event', s); } catch (e) { report(e); return null; } };
  class DOMRect { constructor(x = 0, y = 0, w = 0, h = 0) { this.x = this.left = x; this.y = this.top = y; this.width = w; this.height = h; this.right = x + w; this.bottom = y + h; } toJSON() { return { ...this }; } }
  const box = (e) => (dirty.size && settle(), N.rect(e.$)) || [0, 0, 0, 0];

  class Attr { constructor(e, n) { Object.defineProperties(this, { ownerElement: { value: e }, name: { value: n, enumerable: true }, $v: { value: e ? N.attr(e.$, n) ?? '' : '', writable: true } }); } get value() { return this.ownerElement ? N.attr(this.ownerElement.$, this.name) ?? this.$v : this.$v; } set value(v) { this.$v = String(v); if (this.ownerElement) this.ownerElement.setAttribute(this.name, v); } get localName() { return this.name.split(':').pop(); } get prefix() { const i = this.name.indexOf(':'); return i > 0 ? this.name.slice(0, i) : null; } get nodeName() { return this.name; } get nodeValue() { return this.value; } get textContent() { return this.value; } get nodeType() { return 2; } get namespaceURI() { return /^xlink:/.test(this.name) ? 'http://www.w3.org/1999/xlink' : null; } get specified() { return true; } }
  class NamedNodeMap { constructor() { Object.defineProperty(this, 'length', { value: 0, writable: true }); } item(i) { return this[i] || null; } getNamedItem(n) { for (const a of this) if (a.name === n) return a; return null; } removeNamedItem(n) { const a = this.getNamedItem(n); if (a) a.ownerElement.removeAttribute(n); return a; } setNamedItem(a) { this[0] && this[0].ownerElement.setAttribute(a.name, a.value); } *[Symbol.iterator]() { for (let i = 0; i < this.length; i++) yield this[i]; } }
  class Element extends Node {
    get tagName() { const t = N.tag(this.$); return N.svg(this.$) ? t : t.toUpperCase(); } get nodeName() { return this.tagName; } get localName() { return N.tag(this.$); } get namespaceURI() { return N.svg(this.$) ? 'http://www.w3.org/2000/svg' : 'http://www.w3.org/1999/xhtml'; }
    getAttribute(k) { return N.attr(this.$, String(k).toLowerCase()) ?? N.attr(this.$, String(k)); }
    setAttribute(k, v) { k = this instanceof SVGElement ? String(k) : String(k).toLowerCase(); v = str(v); const o = N.attr(this.$, k); N.set(this.$, k, v); if (k === 'src' && this instanceof HTMLImageElement) N.watch(this.$); if (k.startsWith('on') && EVS.includes(k.slice(2))) this[k] = inline(v); if (this.attributeChangedCallback && this.constructor.$o?.includes(k)) try { this.attributeChangedCallback(k, o, v, null); } catch (e) { report(e); } note({ type: 'attributes', target: this, attributeName: k, oldValue: o, addedNodes: [], removedNodes: [] }); }
    removeAttribute(k) { k = String(k).toLowerCase(); const o = N.attr(this.$, k); if (o === null) return; N.del(this.$, k); if (this.attributeChangedCallback && this.constructor.$o?.includes(k)) try { this.attributeChangedCallback(k, o, null, null); } catch (e) { report(e); } note({ type: 'attributes', target: this, attributeName: k, oldValue: o, addedNodes: [], removedNodes: [] }); }
    hasAttribute(k) { return this.getAttribute(k) !== null; } hasAttributes() { return N.names(this.$).length > 0; } getAttributeNames() { return N.names(this.$); }
    toggleAttribute(k, f) { const h = this.hasAttribute(k); if (f === undefined ? h : !f) { this.removeAttribute(k); return false; } this.setAttribute(k, ''); return true; }
    getAttributeNS(_, k) { return this.getAttribute(k); } setAttributeNS(_, k, v) { this.setAttribute(k, v); } removeAttributeNS(_, k) { this.removeAttribute(k); } hasAttributeNS(_, k) { return this.hasAttribute(k); }
    getAttributeNode(k) { return this.hasAttribute(k) ? new Attr(this, String(k).toLowerCase()) : null; } setAttributeNode(a) { const o = this.getAttributeNode(a.name); this.setAttribute(a.name, a.value); return o; } removeAttributeNode(a) { this.removeAttribute(a.name); return a; }
    get attributes() { let m = this.$at; if (!m) Object.defineProperty(this, '$at', { value: m = new NamedNodeMap(), writable: false }); const l = N.names(this.$); for (const k of Object.keys(m)) if (!l.includes(m[k].name) || /^\d+$/.test(k) && m[k].name !== l[k]) delete m[k]; l.forEach((n, i) => { if (!(i in m)) m[i] = new Attr(this, n); if (!(n in m)) Object.defineProperty(m, n, { value: m[i], configurable: true, enumerable: true }); }); m.length = l.length; return m; }
    get id() { return this.getAttribute('id') || ''; } set id(v) { this.setAttribute('id', v); }
    get className() { return this.getAttribute('class') || ''; } set className(v) { this.setAttribute('class', v); }
    get classList() { return this.$c ||= new DOMTokenList(this, 'class'); } set classList(v) { this.className = v; }
    get innerHTML() { return N.inner(this.$); } set innerHTML(v) { if (!N.html(this.$, v === null ? '' : str(v))) throw new RangeError('Belge çok büyük'); if (this.$cn) relist(this); if (custom.size) for (const e of this.children) born(e); if (roots.size) slots(this); note({ type: 'childList', target: this, addedNodes: [...this.childNodes], removedNodes: [] }); }
    get outerHTML() { return N.outer(this.$); } set outerHTML(v) { const t = document.createElement('div'); t.innerHTML = v; this.replaceWith(...t.childNodes); }
    insertAdjacentHTML(p, h) { const t = document.createElement('div'); t.innerHTML = h; this.insertAdjacent(p, [...t.childNodes]); }
    insertAdjacentElement(p, e) { this.insertAdjacent(p, [e]); return e; } insertAdjacentText(p, s) { this.insertAdjacent(p, [document.createTextNode(s)]); }
    insertAdjacent(p, l) { p = String(p).toLowerCase(); if (p === 'beforebegin') this.before(...l); else if (p === 'afterbegin') this.prepend(...l); else if (p === 'beforeend') this.append(...l); else this.after(...l); }
    matches(s) { return sel(this, s, N.is); } webkitMatchesSelector(s) { return this.matches(s); } msMatchesSelector(s) { return this.matches(s); }
    closest(s) { for (let e = this; e instanceof Element; e = e.parentNode) if (e.matches(s)) return e; return null; }
    get nextElementSibling() { let n = this; while ((n = n.nextSibling)) if (n instanceof Element) return n; return null; } get previousElementSibling() { let n = this; while ((n = n.previousSibling)) if (n instanceof Element) return n; return null; }
    getBoundingClientRect() { const [x, y, w, h] = box(this); return new DOMRect(x - scrollX, y - scrollY, w, h); } getClientRects() { const r = this.getBoundingClientRect(); return r.width || r.height ? [r] : []; }
    get clientWidth() { if (this === document.documentElement) return innerWidth; const w = box(this)[2]; return w ? Math.round(Math.max(0, w - edge(this, 'borderLeftWidth', 'borderRightWidth'))) : 0; } get clientHeight() { if (this === document.documentElement) return innerHeight; const h = box(this)[3]; return h ? Math.round(Math.max(0, h - edge(this, 'borderTopWidth', 'borderBottomWidth'))) : 0; } get clientTop() { return 0; } get clientLeft() { return 0; }
    get scrollWidth() { const r = top1(this) ? null : N.roll(this.$); return r ? Math.round(r[4] + r[2]) : this.clientWidth; } get scrollHeight() { if (top1(this)) return Math.max(innerHeight, Math.round(N.scroll()[1])); const r = N.roll(this.$); return r ? Math.round(r[5] + r[3]) : this.clientHeight; }
    get scrollTop() { return top1(this) ? scrollY : (N.roll(this.$) || [0, 0])[1]; } set scrollTop(v) { this.scrollTo(this.scrollLeft, v); } get scrollLeft() { return top1(this) ? 0 : (N.roll(this.$) || [0])[0]; } set scrollLeft(v) { this.scrollTo(v, this.scrollTop); }
    scrollTo(x, y) { if (typeof x === 'object' && x) { y = x.top ?? this.scrollTop; x = x.left ?? this.scrollLeft; } if (top1(this)) N.scrollTo(+y || 0); else N.rollTo(this.$, +x || 0, +y || 0); } scroll(x, y) { this.scrollTo(x, y); }
    scrollBy(x, y) { if (typeof x === 'object' && x) { y = x.top; x = x.left; } this.scrollTo(this.scrollLeft + (+x || 0), this.scrollTop + (+y || 0)); }
    scrollIntoView(o) {
      const how = o === false ? 'end' : (o && o.block) || 'start', put = (r, lo, hi) => (how === 'center' ? (r.top + r.bottom - lo - hi) / 2 : how === 'end' ? r.bottom - hi : how === 'nearest' ? (r.top < lo ? r.top - lo : r.bottom > hi ? r.bottom - hi : 0) : r.top - lo);
      for (let p = parentOf(this); p instanceof Node; p = parentOf(p)) {
        if (!(p instanceof Element) || top1(p) || !N.roll(p.$)) continue;
        const r = this.getBoundingClientRect(), q = p.getBoundingClientRect();
        p.scrollTo(p.scrollLeft + (r.left < q.left ? r.left - q.left : r.right > q.right ? Math.min(r.right - q.right, r.left - q.left) : 0), p.scrollTop + put(r, q.top, q.bottom));
      }
      const r = this.getBoundingClientRect(), d = put(r, 0, innerHeight);
      if (d) N.scrollTo(Math.max(0, scrollY + d));
    }
    attachShadow(o = {}) { const old = shadeOf(this.$); if (old !== null && this.$sr) throw new DOMException('Gölge kökü zaten var', 'NotSupportedError'); const s = wrap(N.shade(this.$, true)); if (!s) throw new RangeError('Belge çok büyük'); if (old !== null) s.textContent = ''; s.mode = o.mode || 'open'; s.delegatesFocus = !!o.delegatesFocus; return s; }
    get shadowRoot() { if (!this.$sr) { const s = shadeOf(this.$); if (s === null) return null; wrap(s); } return this.$sr.mode === 'closed' ? null : this.$sr; } get assignedSlot() { return wrap(N.slot(this.$)); } get slot() { return this.getAttribute('slot') || ''; } set slot(v) { this.setAttribute('slot', v); }
    animate() { const a = { finished: Promise.resolve(), play() {}, pause() {}, cancel() {}, finish() {}, addEventListener() {}, removeEventListener() {} }; setTimeout(() => { a.onfinish && a.onfinish(); }, 0); return a; } getAnimations() { return []; }
    setPointerCapture() {} releasePointerCapture() {} hasPointerCapture() { return false; } requestFullscreen() { return Promise.reject(new TypeError('Tam ekran yok')); }
  }
  mix(Element); handlers(Element.prototype);
  const refl = (C, o) => { for (const [k, a] of Object.entries(o)) { const [n, t] = Array.isArray(a) ? a : [a || k.toLowerCase(), 's']; def(C.prototype, k, t === 'b' ? function () { return this.hasAttribute(n); } : t === 'n' ? function () { return parseInt(this.getAttribute(n), 10) || 0; } : t === 'u' ? function () { const v = this.getAttribute(n); if (v === null) return ''; const u = N.parse(v, document.baseURI); return u ? u[0] : v; } : function () { return this.getAttribute(n) || ''; }, t === 'b' ? function (v) { v ? this.setAttribute(n, '') : this.removeAttribute(n); } : function (v) { this.setAttribute(n, v); }); } };
  class SVGElement extends Element { get style() { return this.$s ||= styleOf(this); } get dataset() { return data(this); } get className() { return { baseVal: this.getAttribute('class') || '', animVal: this.getAttribute('class') || '' }; } getBBox() { const [x, y, width, height] = box(this); return { x, y, width, height }; } createSVGRect() { return new DOMRect(0, 0, 0, 0); } createSVGPoint() { return { x: 0, y: 0, matrixTransform() { return this; } }; } focus() {} blur() {} }
  const data = (e) => new Proxy({}, { get: (_, k) => (typeof k === 'string' ? N.attr(e.$, 'data-' + dash(k)) ?? undefined : undefined), set: (_, k, v) => { e.setAttribute('data-' + dash(k), v); return true; }, has: (_, k) => N.attr(e.$, 'data-' + dash(String(k))) !== null, deleteProperty: (_, k) => { e.removeAttribute('data-' + dash(k)); return true; }, ownKeys: () => N.names(e.$).filter((n) => n.startsWith('data-')).map((n) => n.slice(5).replace(/-([a-z])/g, (_, c) => c.toUpperCase())), getOwnPropertyDescriptor: (_, k) => ({ enumerable: true, configurable: true, value: N.attr(e.$, 'data-' + dash(String(k))) ?? undefined }) });
  class HTMLElement extends Element {
    get style() { return this.$s ||= styleOf(this); } set style(v) { this.setAttribute('style', v); }
    get dataset() { return this.$d ||= data(this); }
    get innerText() { return N.get(this.$); } set innerText(v) { this.textContent = v; } get outerText() { return this.innerText; }
    get offsetWidth() { return Math.round(box(this)[2]); } get offsetHeight() { return Math.round(box(this)[3]); } get offsetTop() { return Math.round(box(this)[1] - (this.offsetParent ? box(this.offsetParent)[1] : 0)); } get offsetLeft() { return Math.round(box(this)[0] - (this.offsetParent ? box(this.offsetParent)[0] : 0)); } get offsetParent() { return this === document.body || !N.rect(this.$) ? null : document.body; }
    click() { const e = new MouseEvent('click', { bubbles: true, cancelable: true }); if (dispatch(this, e)) N.act(this.$); }
    focus() { if (document.activeElement === this) return; const o = document.activeElement; document.$a = this; if (o && o !== document.body) dispatch(o, new FocusEvent('blur')); N.focus(this.$); dispatch(this, new FocusEvent('focus')); dispatch(this, new FocusEvent('focusin', { bubbles: true })); } blur() { if (document.activeElement !== this) return; document.$a = null; N.focus(-1); dispatch(this, new FocusEvent('blur')); dispatch(this, new FocusEvent('focusout', { bubbles: true })); }
    get isContentEditable() { return false; } get contentEditable() { return 'inherit'; } get draggable() { return false; } attachInternals() { return { setFormValue() {}, setValidity() {} }; } showPopover() { this.setAttribute('open', ''); } hidePopover() { this.removeAttribute('open'); }
  }
  refl(HTMLElement, { title: '', lang: '', dir: '', hidden: ['hidden', 'b'], tabIndex: ['tabindex', 'n'], accessKey: '', role: '' });
  const el = (name, base = HTMLElement, o) => { const C = { [name]: class extends base {} }[name]; if (o) refl(C, o); return C; };
  const HTMLAnchorElement = el('HTMLAnchorElement', HTMLElement, { href: ['href', 'u'], target: '', rel: '', download: '', type: '' });
  ['protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin'].forEach((k) => def(HTMLAnchorElement.prototype, k, function () { try { return new URL(this.href)[k]; } catch { return ''; } }, function (v) { try { const u = new URL(this.href); u[k] = v; this.href = u.href; } catch {} })); HTMLAnchorElement.prototype.toString = function () { return this.href; };
  const valued = { value: null };
  class Field extends HTMLElement {
    get value() { return N.val(this.$); } set value(v) { N.setval(this.$, v === null || v === undefined ? '' : String(v)); }
    get form() { return this.closest('form'); } get labels() { return this.id ? document.querySelectorAll(`label[for="${CSS.escape(this.id)}"]`) : []; }
    get defaultValue() { return this.getAttribute('value') || ''; } set defaultValue(v) { this.setAttribute('value', v); }
    checkValidity() { return !(this.required && !this.value); } reportValidity() { return this.checkValidity(); } setCustomValidity() {} get validity() { const v = this.checkValidity(); return { valid: v, valueMissing: !v }; } get validationMessage() { return ''; } get willValidate() { return true; }
    select() {} setSelectionRange() {} get selectionStart() { return this.value.length; } set selectionStart(v) {} get selectionEnd() { return this.value.length; } set selectionEnd(v) {}
  }
  refl(Field, { name: '', disabled: ['disabled', 'b'], required: ['required', 'b'], readOnly: ['readonly', 'b'], placeholder: '', autocomplete: '', autofocus: ['autofocus', 'b'], min: '', max: '', step: '', pattern: '', maxLength: ['maxlength', 'n'], multiple: ['multiple', 'b'] });
  const HTMLInputElement = el('HTMLInputElement', Field, { accept: '', src: ['src', 'u'], alt: '', size: ['size', 'n'] }); def(HTMLInputElement.prototype, 'type', function () { return (this.getAttribute('type') || 'text').toLowerCase(); }, function (v) { this.setAttribute('type', v); }); def(HTMLInputElement.prototype, 'checked', function () { return N.on(this.$); }, function (v) { N.seton(this.$, !!v); }); def(HTMLInputElement.prototype, 'defaultChecked', function () { return this.hasAttribute('checked'); }, function (v) { v ? this.setAttribute('checked', '') : this.removeAttribute('checked'); }); def(HTMLInputElement.prototype, 'files', () => []); def(HTMLInputElement.prototype, 'valueAsNumber', function () { return parseFloat(this.value); }, function (v) { this.value = v; });
  const HTMLTextAreaElement = el('HTMLTextAreaElement', Field, { rows: ['rows', 'n'], cols: ['cols', 'n'] }), HTMLButtonElement = el('HTMLButtonElement', Field); def(HTMLButtonElement.prototype, 'type', function () { return (this.getAttribute('type') || 'submit').toLowerCase(); }, function (v) { this.setAttribute('type', v); });
  class HTMLSelectElement extends Field { get options() { const o = this.querySelectorAll('option'); o.selectedIndex = this.selectedIndex; return o; } get selectedIndex() { const v = this.value; return [...this.querySelectorAll('option')].findIndex((o) => o.value === v); } set selectedIndex(i) { const o = this.querySelectorAll('option')[i]; if (o) this.value = o.value; } get selectedOptions() { const o = this.options[this.selectedIndex]; return o ? [o] : []; } get length() { return this.options.length; } get type() { return 'select-one'; } add(o, b) { this.insertBefore(o, b instanceof Node ? b : null); } item(i) { return this.options[i] || null; } }
  class HTMLOptionElement extends HTMLElement { get value() { return this.getAttribute('value') ?? this.textContent.trim(); } set value(v) { this.setAttribute('value', v); } get text() { return this.textContent.trim(); } set text(v) { this.textContent = v; } get selected() { const s = this.closest('select'); return !!s && s.value === this.value; } set selected(v) { const s = this.closest('select'); if (v && s) s.value = this.value; else if (v) this.setAttribute('selected', ''); } get index() { const s = this.closest('select'); return s ? [...s.options].indexOf(this) : 0; } get label() { return this.getAttribute('label') || this.text; } } refl(HTMLOptionElement, { disabled: ['disabled', 'b'], defaultSelected: ['selected', 'b'] });
  class HTMLFormElement extends HTMLElement { get elements() { const l = this.querySelectorAll('input,select,textarea,button'); for (const e of l) { const n = e.name || e.id; if (n && !(n in l)) l[n] = e; } return l; } get length() { return this.elements.length; } submit() { N.submit(this.$, -1); } requestSubmit(b) { if (dispatch(this, new SubmitEvent('submit', { bubbles: true, cancelable: true, submitter: b || null }))) N.submit(this.$, b ? b.$ : -1); } reset() { for (const e of this.elements) { if (e.type === 'checkbox' || e.type === 'radio') e.checked = e.defaultChecked; else if (e.type !== 'submit') e.value = e.defaultValue || ''; } dispatch(this, new Event('reset', { bubbles: true })); } checkValidity() { return [...this.elements].every((e) => e.checkValidity()); } reportValidity() { return this.checkValidity(); } } refl(HTMLFormElement, { action: ['action', 'u'], method: '', name: '', target: '', enctype: '', noValidate: ['novalidate', 'b'] });
  const HTMLImageElement = el('HTMLImageElement', HTMLElement, { src: ['src', 'u'], srcset: '', sizes: '', alt: '', loading: '', decoding: '', crossOrigin: '', useMap: '', referrerPolicy: '' }); def(HTMLImageElement.prototype, 'currentSrc', function () { return this.src; });
  { const d = Object.getOwnPropertyDescriptor(HTMLImageElement.prototype, 'src'); def(HTMLImageElement.prototype, 'src', d.get, function (v) { d.set.call(this, v); }); const nat = (i) => (e) => { const v = N.natural(e.$); return v ? Math.round(v[i]) : 0; }, nw = nat(0), nh = nat(1); def(HTMLImageElement.prototype, 'naturalWidth', function () { return nw(this); }); def(HTMLImageElement.prototype, 'naturalHeight', function () { return nh(this); }); def(HTMLImageElement.prototype, 'complete', function () { const v = N.natural(this.$); return !v || !!v[2]; }); def(HTMLImageElement.prototype, 'width', function () { return Math.round(box(this)[2]) || parseInt(this.getAttribute('width'), 10) || nw(this); }, function (v) { this.setAttribute('width', v); }); def(HTMLImageElement.prototype, 'height', function () { return Math.round(box(this)[3]) || parseInt(this.getAttribute('height'), 10) || nh(this); }, function (v) { this.setAttribute('height', v); }); HTMLImageElement.prototype.decode = function () { return new Promise((ok, no) => { if (this.complete) return this.naturalWidth || !this.src ? ok() : no(new DOMException('Resim açılamadı', 'EncodingError')); this.addEventListener('load', () => ok(), { once: true }); this.addEventListener('error', () => no(new DOMException('Resim açılamadı', 'EncodingError')), { once: true }); }); }; }
  const HTMLScriptElement = el('HTMLScriptElement', HTMLElement, { src: ['src', 'u'], type: '', async: ['async', 'b'], defer: ['defer', 'b'], noModule: ['nomodule', 'b'], charset: '', crossOrigin: '', integrity: '' }); def(HTMLScriptElement.prototype, 'text', function () { return this.textContent; }, function (v) { this.textContent = v; }); HTMLScriptElement.supports = (t) => ['classic', 'module', 'importmap'].includes(t);
  const HTMLLinkElement = el('HTMLLinkElement', HTMLElement, { href: ['href', 'u'], rel: '', type: '', media: '', as: '', crossOrigin: '' }), HTMLStyleElement = el('HTMLStyleElement', HTMLElement, { media: '', type: '' }); const sheetOf = function () { return this.isConnected ? this.$sheet ||= new CSSStyleSheet({}, this) : null; }; def(HTMLStyleElement.prototype, 'sheet', sheetOf); def(HTMLLinkElement.prototype, 'sheet', sheetOf); def(HTMLStyleElement.prototype, 'styleSheet', () => undefined);
  const HTMLIFrameElement = el('HTMLIFrameElement', HTMLElement, { src: ['src', 'u'], name: '', width: '', height: '', allow: '' }); def(HTMLIFrameElement.prototype, 'contentWindow', () => null); def(HTMLIFrameElement.prototype, 'contentDocument', () => null);
  class HTMLMediaElement extends HTMLElement { play() { const quiet = this.muted || this.hasAttribute('muted'); if (N.film(this.$, true, quiet)) { if (this.$p !== false) { this.$p = false; dispatch(this, new Event('play')); } return Promise.resolve(); } if (!quiet && !this.autoplay) N.need('Video ve ses'); return Promise.reject(new DOMException('Video desteklenmiyor', 'NotSupportedError')); } pause() { if (this.$p === false) { this.$p = true; N.film(this.$, false, false); dispatch(this, new Event('pause')); } } load() {} canPlayType(t) { return /^\s*video\/mp4\s*(;\s*codecs\s*=\s*"?\s*(avc1|mp4a)[\w.]*(\s*,\s*(avc1|mp4a)[\w.]*)*"?)?\s*$/i.test(String(t)) ? 'maybe' : ''; } get paused() { return this.$p !== false; } get duration() { return NaN; } get readyState() { return 0; } addTextTrack() { return {}; } } HTMLMediaElement.prototype.currentTime = 0; HTMLMediaElement.prototype.volume = 1; HTMLMediaElement.prototype.muted = false; refl(HTMLMediaElement, { src: ['src', 'u'], autoplay: ['autoplay', 'b'], loop: ['loop', 'b'], controls: ['controls', 'b'], preload: '' });
  // ---- canvas (2B): komutlar birikir, iş bitince toplu olarak çizilir ----
  const inv = ([a, b, c, d, e, f]) => { const k = a * d - b * c; return k ? [d / k, -b / k, -c / k, a / k, (c * f - d * e) / k, (b * e - a * f) / k] : [0, 0, 0, 0, 0, 0]; };
  const mul = (p, q) => [p[0] * q[0] + p[2] * q[1], p[1] * q[0] + p[3] * q[1], p[0] * q[2] + p[2] * q[3], p[1] * q[2] + p[3] * q[3], p[0] * q[4] + p[2] * q[5] + p[4], p[1] * q[4] + p[3] * q[5] + p[5]];
  class DOMMatrix { constructor(m) { const v = Array.isArray(m) ? m : typeof m === 'string' ? (m.match(/^matrix\(([^)]*)\)/)?.[1].split(',').map(Number) ?? []) : []; [this.a, this.b, this.c, this.d, this.e, this.f] = v.length === 16 ? [v[0], v[1], v[4], v[5], v[12], v[13]] : v.length === 6 ? v : [1, 0, 0, 1, 0, 0]; } get $m() { return [this.a, this.b, this.c, this.d, this.e, this.f]; } get m11() { return this.a; } get m12() { return this.b; } get m21() { return this.c; } get m22() { return this.d; } get m41() { return this.e; } get m42() { return this.f; } get is2D() { return true; } get isIdentity() { return String(this.$m) === '1,0,0,1,0,0'; } multiply(o) { return new DOMMatrix(mul(this.$m, o.$m)); } translate(x = 0, y = 0) { return new DOMMatrix(mul(this.$m, [1, 0, 0, 1, x, y])); } scale(x = 1, y = x) { return new DOMMatrix(mul(this.$m, [x, 0, 0, y, 0, 0])); } rotate(r = 0) { r *= Math.PI / 180; const c = Math.cos(r), s = Math.sin(r); return new DOMMatrix(mul(this.$m, [c, s, -s, c, 0, 0])); } inverse() { return new DOMMatrix(inv(this.$m)); } transformPoint(p = {}) { const x = p.x || 0, y = p.y || 0; return { x: this.a * x + this.c * y + this.e, y: this.b * x + this.d * y + this.f, z: 0, w: 1 }; } toString() { return `matrix(${this.$m.join(', ')})`; } static fromMatrix(o) { return new DOMMatrix([o.a ?? 1, o.b ?? 0, o.c ?? 0, o.d ?? 1, o.e ?? 0, o.f ?? 0]); } }
  // Yol: noktalar eklendikleri andaki dönüşümle saklanır
  class Path2D {
    constructor(p) { this.$p = p instanceof Path2D ? [...p.$p] : []; this.$m = [1, 0, 0, 1, 0, 0]; if (typeof p === 'string') svgPath(this, p); }
    $a(op, ...c) { const m = this.$m, p = this.$p; for (const v of c) if (!isFinite(v)) return; p.push(op); for (let i = 0; i < c.length; i += 2) p.push(m[0] * c[i] + m[2] * c[i + 1] + m[4], m[1] * c[i] + m[3] * c[i + 1] + m[5]); if (c.length) { this.$x = c[c.length - 2]; this.$y = c[c.length - 1]; } }
    $s(x, y) { if (!this.$p.length) this.$a(0, x, y); }
    moveTo(x, y) { this.$a(0, +x, +y); } lineTo(x, y) { this.$p.length ? this.$a(1, +x, +y) : this.$a(0, +x, +y); } quadraticCurveTo(a, b, x, y) { this.$s(a, b); this.$a(2, +a, +b, +x, +y); } bezierCurveTo(a, b, c, d, x, y) { this.$s(a, b); this.$a(3, +a, +b, +c, +d, +x, +y); } closePath() { if (this.$p.length) this.$p.push(4); }
    rect(x, y, w, h) { x = +x; y = +y; w = +w; h = +h; this.$a(0, x, y); this.$a(1, x + w, y); this.$a(1, x + w, y + h); this.$a(1, x, y + h); this.$p.push(4); this.$a(0, x, y); }
    roundRect(x, y, w, h, r = 0) { r = (Array.isArray(r) ? r : [r]).map((v) => (typeof v === 'object' ? v.x : +v) || 0); let [a, b = a, c = a, d = b] = r; const k = Math.min(1, Math.abs(w) / Math.max(a + b, c + d, 1e-9), Math.abs(h) / Math.max(a + d, b + c, 1e-9)); a *= k; b *= k; c *= k; d *= k; this.$a(0, x + a, y); this.$a(1, x + w - b, y); this.$a(2, x + w, y, x + w, y + b); this.$a(1, x + w, y + h - c); this.$a(2, x + w, y + h, x + w - c, y + h); this.$a(1, x + d, y + h); this.$a(2, x, y + h, x, y + h - d); this.$a(1, x, y + a); this.$a(2, x, y, x + a, y); this.$p.push(4); this.$a(0, x, y); }
    arc(x, y, r, s, e, ccw) { this.ellipse(x, y, r, r, 0, s, e, ccw); }
    ellipse(x, y, rx, ry, rot, s, e, ccw) {
      if (rx < 0 || ry < 0) throw new DOMException('Yarıçap eksi olamaz', 'IndexSizeError'); const T = Math.PI * 2; let d = e - s; if (ccw ? d <= -T : d >= T) d = ccw ? -T : T; else { d %= T; if (ccw ? d > 0 : d < 0) d += ccw ? -T : T; }
      const c = Math.cos(rot), q = Math.sin(rot), at = (u, v) => [x + rx * u * c - ry * v * q, y + rx * u * q + ry * v * c], n = Math.max(1, Math.ceil(Math.abs(d) / (Math.PI / 2) - 1e-9)), st = d / n, k = 4 / 3 * Math.tan(st / 4); this.lineTo(...at(Math.cos(s), Math.sin(s)));
      for (let i = 0, a = s; i < n; i++, a += st) { const b = a + st, C = Math.cos(a), S = Math.sin(a), D = Math.cos(b), E = Math.sin(b); this.$a(3, ...at(C - k * S, S + k * C), ...at(D + k * E, E - k * D), ...at(D, E)); }
    }
    arcTo(a, b, c, d, r) { const x = this.$x ?? a, y = this.$y ?? b; this.$s(a, b); let ux = x - a, uy = y - b, vx = c - a, vy = d - b; const ul = Math.hypot(ux, uy), vl = Math.hypot(vx, vy), k = ux * vy - uy * vx; if (!ul || !vl || !r || Math.abs(k) < 1e-9) return this.lineTo(a, b); ux /= ul; uy /= ul; vx /= vl; vy /= vl; const h = Math.acos(Math.max(-1, Math.min(1, ux * vx + uy * vy))) / 2, t = r / Math.tan(h), g = r / Math.sin(h), bl = Math.hypot(ux + vx, uy + vy), cx = a + (ux + vx) / bl * g, cy = b + (uy + vy) / bl * g; this.arc(cx, cy, r, Math.atan2(b + uy * t - cy, a + ux * t - cx), Math.atan2(b + vy * t - cy, a + vx * t - cx), k > 0); }
    addPath(p, m) { if (!m) this.$p.push(...p.$p); else { const q = p.$p, M = [m.a ?? 1, m.b ?? 0, m.c ?? 0, m.d ?? 1, m.e ?? 0, m.f ?? 0]; for (let i = 0; i < q.length;) { const o = q[i++]; this.$p.push(o); for (let n = [1, 1, 2, 3, 0][o]; n--; i += 2) this.$p.push(M[0] * q[i] + M[2] * q[i + 1] + M[4], M[1] * q[i] + M[3] * q[i + 1] + M[5]); } } }
  }
  const svgPath = (P, s) => {
    const t = s.match(/[a-zA-Z]|[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/gi) || []; let i = 0, c = '', x = 0, y = 0, sx = 0, sy = 0, px = 0, py = 0, pc = ''; const num = () => +t[i++];
    const arc = (rx, ry, rot, big, sw, X, Y) => { rx = Math.abs(rx); ry = Math.abs(ry); if (!rx || !ry || x === X && y === Y) return P.lineTo(X, Y); const f = rot * Math.PI / 180, C = Math.cos(f), S = Math.sin(f), dx = (x - X) / 2, dy = (y - Y) / 2, a = C * dx + S * dy, b = C * dy - S * dx, l = a * a / (rx * rx) + b * b / (ry * ry); if (l > 1) { rx *= Math.sqrt(l); ry *= Math.sqrt(l); } let q = Math.sqrt(Math.max(0, (rx * rx * ry * ry - rx * rx * b * b - ry * ry * a * a) / (rx * rx * b * b + ry * ry * a * a))); if (!!big === !!sw) q = -q; const u = q * rx * b / ry, v = -q * ry * a / rx; P.ellipse(C * u - S * v + (x + X) / 2, S * u + C * v + (y + Y) / 2, rx, ry, f, Math.atan2((b - v) / ry, (a - u) / rx), Math.atan2((-b - v) / ry, (-a - u) / rx), !sw); };
    while (i < t.length) {
      if (/[a-z]/i.test(t[i])) c = t[i++]; const r = c === c.toLowerCase(), o = c.toUpperCase(), X = () => num() + (r ? x : 0), Y = () => num() + (r ? y : 0);
      if (o === 'M') { x = X(); y = Y(); P.moveTo(x, y); sx = x; sy = y; c = r ? 'l' : 'L'; } else if (o === 'L') { x = X(); y = Y(); P.lineTo(x, y); } else if (o === 'H') { x = X(); P.lineTo(x, y); } else if (o === 'V') { y = Y(); P.lineTo(x, y); } else if (o === 'Z') { P.closePath(); x = sx; y = sy; }
      else if (o === 'C' || o === 'S') { let a, b; if (o === 'C') { a = X(); b = Y(); } else { a = /[CS]/.test(pc) ? 2 * x - px : x; b = /[CS]/.test(pc) ? 2 * y - py : y; } px = X(); py = Y(); const e = X(), f = Y(); P.bezierCurveTo(a, b, px, py, e, f); x = e; y = f; }
      else if (o === 'Q' || o === 'T') { if (o === 'Q') { px = X(); py = Y(); } else { px = /[QT]/.test(pc) ? 2 * x - px : x; py = /[QT]/.test(pc) ? 2 * y - py : y; } const e = X(), f = Y(); P.quadraticCurveTo(px, py, e, f); x = e; y = f; }
      else if (o === 'A') { const a = num(), b = num(), k = num(); let g = t[i++], h; if (g.length > 1) { h = g[1]; const z = g.slice(2); g = g[0]; if (z) t[--i] = z; } else { h = t[i++]; if (h.length > 1) { t[--i] = h.slice(1); h = h[0]; } } const e = X(), f = Y(); arc(a, b, k, +g, +h, e, f); x = e; y = f; } else break; pc = o;
    }
  };
  class CanvasGradient { constructor(k, v) { this.k = k; this.v = v; this.s = []; } addColorStop(o, c) { if (!(o >= 0 && o <= 1)) throw new DOMException('Durak 0 ile 1 arasında olmalı', 'IndexSizeError'); this.s.push([+o, String(c)]); } }
  class CanvasPattern { constructor(i, r) { this.i = i; this.r = r; this.m = [1, 0, 0, 1, 0, 0]; } setTransform(m) { this.m = [m.a, m.b, m.c, m.d, m.e, m.f]; } }
  class ImageData { constructor(a, b, c) { if (typeof a === 'number') { this.width = a; this.height = b; this.data = new Uint8ClampedArray(a * b * 4); } else { this.data = a; this.width = b; this.height = c ?? a.length / 4 / b; } this.colorSpace = 'srgb'; } }
  const BASE = { fillStyle: '#000000', strokeStyle: '#000000', globalAlpha: 1, globalCompositeOperation: 'source-over', lineWidth: 1, lineCap: 'butt', lineJoin: 'miter', miterLimit: 10, lineDashOffset: 0, font: '10px sans-serif', textAlign: 'start', textBaseline: 'alphabetic', direction: 'inherit', imageSmoothingEnabled: true, imageSmoothingQuality: 'low', shadowBlur: 0, shadowColor: 'rgba(0, 0, 0, 0)', shadowOffsetX: 0, shadowOffsetY: 0, filter: 'none', letterSpacing: '0px', fontKerning: 'auto' };
  const boards = new Set(); let due = false;
  const paintAll = () => { due = false; for (const c of boards) c.$f(); boards.clear(); };
  class CanvasRenderingContext2D extends Path2D {
    constructor(c) { super(); this.canvas = c; this.$q = []; this.$r(); }
    $r() { Object.assign(this, BASE); this.$d = []; this.$st = []; this.$k = []; this.$m = [1, 0, 0, 1, 0, 0]; this.$p = []; this.$q.length = 0; }
    $o(...c) { this.$q.push(c); if (this.$q.length > 4000) this.$f(); else { boards.add(this); if (!due) { due = true; queueMicrotask(paintAll); } } }
    $f() { if (this.$q.length) { const q = JSON.stringify(this.$q); this.$q = []; N.draw(this.canvas.$, q); } }
    $c(s) { return s instanceof CanvasGradient ? [s.k, s.v, this.$m, s.s] : s instanceof CanvasPattern ? ['p', s.i.$, s.r, mul(this.$m, s.m)] : String(s); }
    $w() { const m = this.$m, k = Math.sqrt(Math.abs(m[0] * m[3] - m[1] * m[2])) || 1; return [this.lineWidth * k, this.lineCap, this.lineJoin, this.miterLimit, this.$d.map((v) => v * k), this.lineDashOffset * k]; }
    // Gölge: bulanıklık yerine kaydırılmış, yarı saydam bir kopya
    $sh(f) { const c = this.shadowColor; if (!this.shadowOffsetX && !this.shadowOffsetY || /rgba\(0, 0, 0, 0\)|transparent/.test(c)) return; const m = this.$m; this.$m = mul([1, 0, 0, 1, this.shadowOffsetX, this.shadowOffsetY], m); f(String(c), this.globalAlpha * (this.shadowBlur ? 0.5 : 1)); this.$m = m; }
    getContextAttributes() { return { alpha: true, desynchronized: false }; } isContextLost() { return false; } reset() { this.$r(); N.resize(this.canvas.$); }
    save() { const s = {}; for (const k in BASE) s[k] = this[k]; this.$st.push([s, this.$m, this.$d, this.$k]); } restore() { const s = this.$st.pop(); if (!s) return; Object.assign(this, s[0]); this.$m = s[1]; this.$d = s[2]; if (this.$k !== s[3]) { this.$k = s[3]; this.$o('k', this.$k); } }
    scale(x, y) { this.$m = mul(this.$m, [+x, 0, 0, +y, 0, 0]); } translate(x, y) { this.$m = mul(this.$m, [1, 0, 0, 1, +x, +y]); } rotate(r) { const c = Math.cos(r), s = Math.sin(r); this.$m = mul(this.$m, [c, s, -s, c, 0, 0]); } transform(...m) { this.$m = mul(this.$m, m.map(Number)); } setTransform(...m) { this.$m = m.length > 1 ? m.map(Number) : m[0] ? DOMMatrix.fromMatrix(m[0]).$m : [1, 0, 0, 1, 0, 0]; } resetTransform() { this.$m = [1, 0, 0, 1, 0, 0]; } getTransform() { return new DOMMatrix([...this.$m]); }
    beginPath() { this.$p = []; this.$x = this.$y = undefined; }
    $path(p) { if (!(p instanceof Path2D)) return this.$p; const q = new Path2D(); q.addPath(p, DOMMatrix.fromMatrix(new DOMMatrix(this.$m))); return q.$p; }
    fill(p, r) { if (typeof p === 'string') { r = p; p = null; } const v = this.$path(p); if (v.length) this.$o('f', [...v], this.$c(this.fillStyle), this.globalAlpha, this.globalCompositeOperation, r || ''); }
    stroke(p) { const v = this.$path(p); if (v.length) this.$o('s', [...v], this.$c(this.strokeStyle), this.globalAlpha, this.globalCompositeOperation, ...this.$w()); }
    clip(p, r) { if (typeof p === 'string') { r = p; p = null; } this.$k = [...this.$k, [[...this.$path(p)], r || '']]; this.$o('k', this.$k); }
    $b(x, y, w, h) { const q = new Path2D(); q.$m = this.$m; q.rect(x, y, w, h); return q.$p; }
    fillRect(x, y, w, h) { this.$sh((c, a) => this.$o('f', this.$b(x, y, w, h), c, a, this.globalCompositeOperation, '')); this.$o('f', this.$b(x, y, w, h), this.$c(this.fillStyle), this.globalAlpha, this.globalCompositeOperation, ''); } strokeRect(x, y, w, h) { this.$o('s', this.$b(x, y, w, h), this.$c(this.strokeStyle), this.globalAlpha, this.globalCompositeOperation, ...this.$w()); } clearRect(x, y, w, h) { this.$o('c', this.$b(x, y, w, h)); }
    fillText(t, x, y, w) { const f = (c, a) => this.$o('t', str(t), this.font, +x, +y, this.$m, c, a, this.globalCompositeOperation, this.textAlign, this.textBaseline, +w || 0, null); this.$sh(f); f(this.$c(this.fillStyle), this.globalAlpha); }
    strokeText(t, x, y, w) { this.$o('t', str(t), this.font, +x, +y, this.$m, this.$c(this.strokeStyle), this.globalAlpha, this.globalCompositeOperation, this.textAlign, this.textBaseline, +w || 0, this.$w()); }
    measureText(t) { const [w, a, d] = N.measure(this.font, str(t)), k = { center: w / 2, right: w, end: w }[this.textAlign] || 0; return { width: w, actualBoundingBoxLeft: k, actualBoundingBoxRight: w - k, actualBoundingBoxAscent: a * 0.8, actualBoundingBoxDescent: d * 0.8, fontBoundingBoxAscent: a, fontBoundingBoxDescent: d, emHeightAscent: a, emHeightDescent: d }; }
    setLineDash(l) { l = [...l].map(Number); if (l.some((v) => !(v >= 0))) return; this.$d = l.length % 2 ? [...l, ...l] : l; } getLineDash() { return [...this.$d]; }
    createLinearGradient(...v) { return new CanvasGradient('l', v.map(Number)); } createRadialGradient(...v) { return new CanvasGradient('r', v.map(Number)); } createConicGradient() { return new CanvasGradient('l', [0, 0, 1, 0]); } createPattern(i, r) { return i && i.$ !== undefined ? new CanvasPattern(i, r || 'repeat') : null; }
    drawImage(i, ...a) { if (!i || i.$ === undefined) return; const c = CTX.get(i); if (c) c.$f(); a = a.map(Number); let s = null, d; if (a.length >= 8) { s = a.slice(0, 4); d = a.slice(4, 8); } else { const w = i instanceof HTMLCanvasElement ? i.width : i.naturalWidth, h = i instanceof HTMLCanvasElement ? i.height : i.naturalHeight; d = [a[0], a[1], a[2] ?? w, a[3] ?? h]; } this.$o('i', i.$, s, d, this.$m, this.globalAlpha, this.globalCompositeOperation, !!this.imageSmoothingEnabled); if (i instanceof HTMLCanvasElement) this.$f(); }
    createImageData(w, h) { return typeof w === 'object' ? new ImageData(w.width, w.height) : new ImageData(Math.abs(w | 0), Math.abs(h | 0)); }
    getImageData(x, y, w, h) { this.$f(); w |= 0; h |= 0; const b = N.pixels(this.canvas.$, x | 0, y | 0, w, h); if (b === null) throw new DOMException('Çizim alanında başka siteden resim var', 'SecurityError'); return new ImageData(new Uint8ClampedArray(b), w, h); }
    putImageData(d, x, y) { this.$f(); const v = d.data, b = v.byteLength === v.buffer.byteLength ? v.buffer : v.slice().buffer; N.paste(this.canvas.$, b, d.width, x | 0, y | 0); }
    isPointInPath(...a) { const r = a[0] instanceof Path2D ? this.$path(a.shift()) : this.$p, [x, y] = a; let hit = false, sx = 0, sy = 0, px = 0, py = 0; const e = (X, Y) => { if ((py > y) !== (Y > y) && x < (X - px) * (y - py) / (Y - py) + px) hit = !hit; px = X; py = Y; }; for (let i = 0; i < r.length;) { const o = r[i++]; if (o === 0) { e(sx, sy); sx = px = r[i++]; sy = py = r[i++]; } else if (o === 4) e(sx, sy); else { const n = [0, 1, 2, 3][o], c = r.slice(i, i + n * 2); i += n * 2; const q = [px, py, ...c]; for (let s = 1; s <= (n > 1 ? 12 : 1); s++) { const t = s / (n > 1 ? 12 : 1), u = 1 - t; n === 1 ? e(q[2], q[3]) : n === 2 ? e(u * u * q[0] + 2 * u * t * q[2] + t * t * q[4], u * u * q[1] + 2 * u * t * q[3] + t * t * q[5]) : e(u * u * u * q[0] + 3 * u * u * t * q[2] + 3 * u * t * t * q[4] + t * t * t * q[6], u * u * u * q[1] + 3 * u * u * t * q[3] + 3 * u * t * t * q[5] + t * t * t * q[7]); } } } e(sx, sy); return hit; } isPointInStroke() { return false; } drawFocusIfNeeded() {}
  }
  const CTX = new WeakMap();
  class HTMLCanvasElement extends HTMLElement {
    getContext(t) { t = String(t); if (t === '2d') { let c = CTX.get(this); if (!c) CTX.set(this, c = new CanvasRenderingContext2D(this)); return c; } if (/webgl|webgpu/.test(t)) N.solid(this.$); return null; }
    toDataURL() { CTX.get(this)?.$f(); const u = N.snap(this.$); if (u === null) throw new DOMException('Çizim alanında başka siteden resim var', 'SecurityError'); return u; }
    toBlob(f) { const u = this.toDataURL(); setTimeout(() => f(new Blob([atob(u.split(',')[1])], { type: 'image/png' })), 0); } captureStream() { return {}; } transferControlToOffscreen() { return this; }
    setAttribute(k, v) { super.setAttribute(k, v); if (k === 'width' || k === 'height') { CTX.get(this)?.$r(); N.resize(this.$); } }
  }
  [['width', 300], ['height', 150]].forEach(([k, d]) => def(HTMLCanvasElement.prototype, k, function () { const v = parseInt(this.getAttribute(k), 10); return v >= 0 ? v : d; }, function (v) { this.setAttribute(k, Math.max(0, v | 0)); }));
  const OffscreenCanvas = function (w, h) { const c = document.createElement('canvas'); c.width = w; c.height = h; c.convertToBlob = () => new Promise((r) => c.toBlob(r)); return c; };
  class HTMLTemplateElement extends HTMLElement { get content() { if (!this.$t) { this.$t = document.createDocumentFragment(); N.kids(this.$).forEach((i) => N.put(this.$t.$, i, -1)); } return this.$t; } set innerHTML(v) { this.$t = document.createDocumentFragment(); N.html(this.$t.$, str(v)); } get innerHTML() { return N.inner(this.content.$); } cloneNode(d) { const t = document.createElement('template'); if (d) t.content.appendChild(this.content.cloneNode(true)); return t; } }
  const HTMLDetailsElement = el('HTMLDetailsElement', HTMLElement, { open: ['open', 'b'] });
  class HTMLDialogElement extends HTMLElement { show() { this.setAttribute('open', ''); } showModal() { this.show(); } close(v) { this.returnValue = v; this.removeAttribute('open'); dispatch(this, new Event('close')); } } refl(HTMLDialogElement, { open: ['open', 'b'] });
  const HTMLLabelElement = el('HTMLLabelElement', HTMLElement, { htmlFor: 'for' }), HTMLMetaElement = el('HTMLMetaElement', HTMLElement, { name: '', content: '', httpEquiv: 'http-equiv' });
  class HTMLTableElement extends HTMLElement { get rows() { return this.querySelectorAll('tr'); } get tBodies() { return this.querySelectorAll('tbody'); } insertRow(i = -1) { const b = this.querySelector('tbody') || this, r = document.createElement('tr'); b.insertBefore(r, i < 0 ? null : b.children[i] || null); return r; } }
  class HTMLTableRowElement extends HTMLElement { get cells() { return this.querySelectorAll('td,th'); } insertCell(i = -1) { const c = document.createElement('td'); this.insertBefore(c, i < 0 ? null : this.children[i] || null); return c; } get rowIndex() { return [...this.closest('table').rows].indexOf(this); } }
  const simple = {}; 'HTMLDivElement HTMLSpanElement HTMLParagraphElement HTMLHeadingElement HTMLUListElement HTMLOListElement HTMLLIElement HTMLBodyElement HTMLHtmlElement HTMLHeadElement HTMLTableCellElement HTMLTableSectionElement HTMLPreElement HTMLHRElement HTMLBRElement HTMLFieldSetElement HTMLLegendElement HTMLUnknownElement HTMLPictureElement HTMLSourceElement HTMLQuoteElement HTMLTimeElement HTMLProgressElement HTMLObjectElement HTMLEmbedElement HTMLOutputElement HTMLDataListElement HTMLTitleElement HTMLBaseElement HTMLAreaElement HTMLMapElement'.split(' ').forEach((n) => { simple[n] = el(n); });
  const deepSlots = (s, l) => l.flatMap((n) => (n instanceof HTMLSlotElement && n.getRootNode() instanceof ShadowRoot ? n.assignedNodes({ flatten: true }) : [n]));
  class HTMLSlotElement extends HTMLElement { get name() { return this.getAttribute('name') || ''; } set name(v) { this.setAttribute('name', v); } assignedNodes(o) { let l = list(N.assigned(this.$)); if (o && o.flatten) l = deepSlots(this, l.length ? l : [...this.childNodes]); return [...l]; } assignedElements(o) { return this.assignedNodes(o).filter((n) => n instanceof Element); } assign() {} } simple.HTMLSlotElement = HTMLSlotElement;
  const HTMLVideoElement = el('HTMLVideoElement', HTMLMediaElement, { poster: ['poster', 'u'] }), HTMLAudioElement = el('HTMLAudioElement', HTMLMediaElement);
  const TAGS = { __proto__: null, a: HTMLAnchorElement, area: simple.HTMLAreaElement, input: HTMLInputElement, textarea: HTMLTextAreaElement, button: HTMLButtonElement, select: HTMLSelectElement, option: HTMLOptionElement, form: HTMLFormElement, img: HTMLImageElement, script: HTMLScriptElement, link: HTMLLinkElement, style: HTMLStyleElement, iframe: HTMLIFrameElement, video: HTMLVideoElement, audio: HTMLAudioElement, canvas: HTMLCanvasElement, template: HTMLTemplateElement, details: HTMLDetailsElement, dialog: HTMLDialogElement, label: HTMLLabelElement, meta: HTMLMetaElement, table: HTMLTableElement, tr: HTMLTableRowElement, div: simple.HTMLDivElement, span: simple.HTMLSpanElement, p: simple.HTMLParagraphElement, ul: simple.HTMLUListElement, ol: simple.HTMLOListElement, li: simple.HTMLLIElement, body: simple.HTMLBodyElement, html: simple.HTMLHtmlElement, head: simple.HTMLHeadElement, td: simple.HTMLTableCellElement, th: simple.HTMLTableCellElement, pre: simple.HTMLPreElement, h1: simple.HTMLHeadingElement, h2: simple.HTMLHeadingElement, h3: simple.HTMLHeadingElement, h4: simple.HTMLHeadingElement, h5: simple.HTMLHeadingElement, h6: simple.HTMLHeadingElement, slot: simple.HTMLSlotElement, source: simple.HTMLSourceElement };
  class DocumentFragment extends Node { constructor(k, i) { super(KEY, k === KEY ? i : N.frag()); W.set(this.$, this); } get nodeType() { return 11; } get nodeName() { return '#document-fragment'; } get parentNode() { return null; } get innerHTML() { return N.inner(this.$); } set innerHTML(v) { N.html(this.$, str(v)); if (this.$cn) relist(this); } getElementById(i) { return this.querySelector('#' + CSS.escape(i)); } cloneNode(d) { return new DocumentFragment(KEY, N.copy(this.$, !!d)); } }
  mix(DocumentFragment);
  const TextNode = Text; def(TextNode.prototype, 'assignedSlot', function () { return wrap(N.slot(this.$)); });

  // ---- gölge ağaçları ve biçim sayfaları ----
  class ShadowRoot extends DocumentFragment {
    constructor(k, i) { super(k, i); this.mode = 'open'; this.host.$sr = this; roots.add(this); }
    get host() { return wrap(N.up(this.$)); } get innerHTML() { return N.inner(this.$); } set innerHTML(v) { if (!N.html(this.$, v === null ? '' : str(v))) throw new RangeError('Belge çok büyük'); if (this.$cn) relist(this); if (this.isConnected) for (const c of this.children) wake(c); slots(this); note({ type: 'childList', target: this, addedNodes: [...this.childNodes], removedNodes: [] }); }
    get activeElement() { let a = document.$a; while (a) { const r = a.getRootNode(); if (r === this) return a; a = r instanceof ShadowRoot ? r.host : null; } return null; } elementFromPoint(x, y) { return wrap(N.at(x, y)); } elementsFromPoint(x, y) { const e = this.elementFromPoint(x, y); return e ? [e] : []; } getSelection() { return window.getSelection(); } get styleSheets() { return [...this.querySelectorAll('style,link[rel~=stylesheet]')].map((e) => e.sheet).filter(Boolean); }
    cloneNode() { throw new DOMException('Gölge kökü kopyalanamaz', 'NotSupportedError'); }
  }
  // Yuvaların içeriği değişince `slotchange` olayı
  let slotted = null;
  const slots = (n) => { if (slotted) { slotted.add(n); return; } slotted = new Set([n]); queueMicrotask(() => { const l = slotted; slotted = null; const seen = new Set(); for (const n of l) { const r = n.$sr || n.getRootNode(); if (!(r instanceof ShadowRoot) || seen.has(r)) continue; seen.add(r); for (const s of r.querySelectorAll('slot')) { const k = N.assigned(s.$).join(); if (k !== (s.$k || '')) { s.$k = k; dispatch(s, new Event('slotchange', { bubbles: true })); } } } }); };
  const splitRules = (t) => { const o = []; let d = 0, a = 0, q = ''; for (let i = 0; i < t.length; i++) { const c = t[i]; if (q) { if (c === '\\') i++; else if (c === q) q = ''; } else if (c === '"' || c === "'") q = c; else if (c === '/' && t[i + 1] === '*') { const e = t.indexOf('*/', i + 2); i = e < 0 ? t.length : e + 1; } else if (c === '{') d++; else if (c === '}' && --d <= 0 || c === ';' && !d) { d = 0; const r = t.slice(a, i + 1).trim(); if (r) o.push(r); a = i + 1; } } return o; };
  class CSSRule { constructor(t, s) { this.cssText = t; this.parentStyleSheet = s; this.parentRule = null; } get $b() { return this.cssText.slice(this.cssText.indexOf('{') + 1, this.cssText.lastIndexOf('}')); } get $h() { return this.cssText.slice(0, this.cssText.indexOf('{')).replace(/\/\*[^]*?\*\//g, '').trim(); } get type() { return /^@media/.test(this.cssText) ? 4 : /^@font-face/.test(this.cssText) ? 5 : /^@(-webkit-)?keyframes/.test(this.cssText) ? 7 : /^@import/.test(this.cssText) ? 3 : /^@supports/.test(this.cssText) ? 12 : 1; } }
  class CSSStyleRule extends CSSRule { get selectorText() { return this.$h; } get style() { const l = {}; for (const x of this.$b.split(/;(?![^(]*\))/)) { const i = x.indexOf(':'); if (i > 0) l[x.slice(0, i).trim()] = x.slice(i + 1).trim(); } const o = { cssText: this.$b.trim(), getPropertyValue: (k) => l[k] || '', setProperty: (k, v) => { l[k] = v; const t = this.$h + '{' + Object.entries(l).map((e) => e.join(':')).join(';') + '}'; const s = this.parentStyleSheet; this.cssText = t; s && s.$dirty(); }, removeProperty(k) { this.setProperty(k, ''); return ''; }, length: Object.keys(l).length, item: (i) => Object.keys(l)[i] || '' }; return new Proxy(o, { get: (t, k) => (k in t || typeof k !== 'string' ? t[k] : /^\d+$/.test(k) ? Object.keys(l)[k] : l[k.replace(/[A-Z]/g, (c) => '-' + c.toLowerCase())] || ''), set: (t, k, v) => { t.setProperty(String(k).replace(/[A-Z]/g, (c) => '-' + c.toLowerCase()), String(v)); return true; } }); } }
  class CSSMediaRule extends CSSRule { get conditionText() { return this.$h.replace(/^@[\w-]+\s*/, ''); } get media() { return { mediaText: this.conditionText, length: 1 }; } get cssRules() { return splitRules(this.$b).map((t) => ruleOf(t, null)); } get name() { return this.conditionText; } }
  const ruleOf = (t, s) => new (t[0] === '@' ? CSSMediaRule : CSSStyleRule)(t, s);
  let sheetNo = 0; const dirty = new Set();
  // Betik ölçü sormadan ya da sayfa çizilmeden önce değişen kurallar motora geçer
  const settle = () => { for (const s of dirty) s.$push(); dirty.clear(); };
  class CSSStyleSheet {
    constructor(o = {}, e = null) { Object.defineProperty(this, '$e', { value: e }); Object.defineProperty(this, '$l', { value: null, writable: true }); Object.defineProperty(this, '$i', { value: e ? 0 : ++sheetNo }); this.disabled = false; this.type = 'text/css'; this.title = ''; this.media = { mediaText: e ? e.getAttribute('media') || '' : String(o.media || ''), length: 0 }; this.ownerRule = this.parentStyleSheet = null; if (!e) { this.$r = []; N.sheet(this.$i, ''); } }
    get $r() { return this.$l ||= typeof this.$t === 'string' ? splitRules(this.$t).map((t) => ruleOf(t, this)) : null; } set $r(v) { this.$l = v; this.$t = null; }
    get ownerNode() { return this.$e; } get href() { return this.$e && this.$e.href || null; }
    get cssRules() { if (!this.$r) { const e = this.$e; if (e instanceof HTMLLinkElement) { if (N.parse(e.href, location.href)?.[8] !== location.origin) throw new DOMException('Başka sitenin biçim sayfası okunamaz', 'SecurityError'); this.$r = []; } else this.$r = splitRules(N.get(e.$)).map((t) => ruleOf(t, this)); this.$r.item = (i) => this.$r[i] || null; } return this.$r; } get rules() { return this.cssRules; }
    $dirty() { if (!dirty.size) queueMicrotask(settle); dirty.add(this); }
    $push() { const t = (this.$r || []).map((r) => r.cssText).join('\n'); if (!this.$e) N.sheet(this.$i, t); else if (this.$e instanceof HTMLStyleElement) N.fill(this.$e.$, t); }
    insertRule(r, i = 0) { r = String(r).trim(); const l = this.cssRules; if (i > l.length) throw new DOMException('Sıra sınır dışında', 'IndexSizeError'); if (!r) throw new DOMException('Kural okunamadı', 'SyntaxError'); if (r[0] !== '@' && !r.endsWith('}')) r += '}'; l.splice(i, 0, ruleOf(r, this)); this.$dirty(); return i; } addRule(s, b, i) { this.insertRule(`${s}{${b}}`, i ?? this.cssRules.length); return -1; }
    deleteRule(i) { if (i >= this.cssRules.length) throw new DOMException('Sıra sınır dışında', 'IndexSizeError'); this.cssRules.splice(i, 1); this.$dirty(); } removeRule(i = 0) { this.deleteRule(i); }
    replaceSync(t) { if (this.$e) throw new DOMException('Yalnızca betikle kurulan sayfa değiştirilir', 'NotAllowedError'); this.$l = null; Object.defineProperty(this, '$t', { value: String(t), writable: true, configurable: true }); dirty.delete(this); N.sheet(this.$i, this.$t); } replace(t) { try { this.replaceSync(t); return Promise.resolve(this); } catch (e) { return Promise.reject(e); } }
  }
  const adopt = (C) => def(C.prototype, 'adoptedStyleSheets', function () { return this.$ad || (this.adoptedStyleSheets = [], this.$ad); }, function (v) { const l = [...v], put = () => N.adopt(this.$, l.map((s) => s.$i).join()); if (l.some((s) => !(s instanceof CSSStyleSheet) || s.$e)) throw new TypeError('CSSStyleSheet bekleniyordu'); for (const k of ['push', 'splice', 'unshift', 'pop', 'shift']) Object.defineProperty(l, k, { value: (...a) => { const r = Array.prototype[k].apply(l, a); put(); return r; } }); if (this.$ad || l.length) put(); this.$ad = l; }); adopt(ShadowRoot);

  // ---- belge ----
  class TreeWalker {
    constructor(r, w = 0xffffffff, f = null) { this.root = this.currentNode = r; this.whatToShow = w >>> 0; this.filter = f; }
    $f(n) { if (!(this.whatToShow >>> (n.nodeType - 1) & 1)) return 3; const f = this.filter; return f ? (typeof f === 'function' ? f(n) : f.acceptNode(n)) : 1; }
    nextNode() { let n = this.currentNode, r = 1; for (;;) { let c = r === 2 ? null : n.firstChild; while (!c && n && n !== this.root) { c = n.nextSibling; if (!c) n = n.parentNode; } if (!c || !n) return null; n = c; r = this.$f(n); if (r === 1) return this.currentNode = n; } }
    previousNode() { let n = this.currentNode; while (n && n !== this.root) { let s = n.previousSibling; if (s) { let r = this.$f(s); while (r !== 2 && s.lastChild) { s = s.lastChild; r = this.$f(s); } n = s; if (r === 1) return this.currentNode = n; continue; } n = n.parentNode; if (!n) return null; if (this.$f(n) === 1) return this.currentNode = n; } return null; }
    parentNode() { let n = this.currentNode; while (n && n !== this.root) { n = n.parentNode; if (n && this.$f(n) === 1) return this.currentNode = n; } return null; }
    $c(a, b) { let n = this.currentNode[a]; while (n) { const r = this.$f(n); if (r === 1) return this.currentNode = n; if (r === 3 && n[a]) { n = n[a]; continue; } while (n && !n[b]) { n = n.parentNode; if (!n || n === this.root || n === this.currentNode) return null; } n = n && n[b]; } return null; }
    firstChild() { return this.$c('firstChild', 'nextSibling'); } lastChild() { return this.$c('lastChild', 'previousSibling'); }
    $s(b) { let n = this.currentNode; if (n === this.root) return null; while ((n = n[b])) if (this.$f(n) === 1) return this.currentNode = n; return null; } nextSibling() { return this.$s('nextSibling'); } previousSibling() { return this.$s('previousSibling'); }
  }
  class NodeIterator { constructor(...a) { this.$w = new TreeWalker(...a); this.root = a[0]; this.referenceNode = a[0]; this.$new = true; } nextNode() { if (this.$new) { this.$new = false; if (this.$w.$f(this.root) === 1) return this.root; } const n = this.$w.nextNode(); if (n) this.referenceNode = n; return n; } previousNode() { const n = this.$w.previousNode(); if (n) this.referenceNode = n; return n; } detach() {} }
  class Document extends Node {
    get nodeType() { return 9; } get nodeName() { return '#document'; } get documentElement() { return this.querySelector('html'); } get head() { return this.querySelector('head'); } get body() { return this.querySelector('body'); } set body(v) {} get scrollingElement() { return this.documentElement; } get parentNode() { return null; } get ownerDocument() { return null; }
    get title() { return (this.querySelector('title')?.textContent || '').trim(); } set title(v) { let t = this.querySelector('title'); if (!t && this.head) this.head.appendChild(t = this.createElement('title')); if (t) t.textContent = v; N.title(str(v)); }
    createElement(t) { t = String(t).toLowerCase(); if (!/^[a-z][^\s/>]*$/i.test(t)) throw new DOMException('Geçersiz öğe adı', 'InvalidCharacterError'); return wrap(N.make(t, false)); } createElementNS(ns, t) { return wrap(N.make(String(t), String(ns).endsWith('svg'))); }
    createTextNode(s) { return new Text(str(s)); } createComment(s) { return new Comment(s); } createDocumentFragment() { return new DocumentFragment(); } createEvent(t) { return new (({ customevent: CustomEvent, mouseevent: MouseEvent, mouseevents: MouseEvent, uievents: UIEvent, keyboardevent: KeyboardEvent })[String(t).toLowerCase()] || Event)(''); } createAttribute(n) { return new Attr(null, String(n)); }
    createRange() { return new Range(); } createTreeWalker(r, w, f) { return new TreeWalker(r, w, f); } createNodeIterator(...a) { return new NodeIterator(...a); }
    importNode(n, d) { return n.cloneNode(d); } adoptNode(n) { n.remove && n.remove(); return n; }
    getElementById(i) { return wrap(N.byid(String(i))); } getElementsByName(n) { return this.querySelectorAll(`[name="${String(n).replace(/["\\]/g, '\\$&')}"]`); }
    get cookie() { return N.cookie(); } set cookie(v) { N.setcookie(String(v)); } get URL() { return N.url(); } get documentURI() { return N.url(); } get baseURI() { return N.base(); } get domain() { return location.hostname; } set domain(v) {} get referrer() { return ''; } get location() { return location; } set location(v) { location.href = v; }
    get readyState() { return state; } get hidden() { return false; } get visibilityState() { return 'visible'; } get characterSet() { return 'UTF-8'; } get charset() { return 'UTF-8'; } get compatMode() { return 'CSS1Compat'; } get contentType() { return 'text/html'; } get defaultView() { return window; } get doctype() { return { name: 'html', nodeType: 10 }; } get implementation() { return { createHTMLDocument: (t) => { const d = side('', false); if (t !== undefined) d.title = t; return d; }, createDocument: (ns, q) => side(q ? `<${q}></${q}>` : '', true), createDocumentType: (n) => ({ name: n, nodeType: 10 }), hasFeature: () => true }; }
    get activeElement() { return this.$a && this.$a.isConnected ? (roots.size ? aim(this.$a, this) : this.$a) : this.body; } hasFocus() { return true; } get currentScript() { return cur; } get styleSheets() { const l = [...this.querySelectorAll('style,link[rel~=stylesheet]')].map((e) => e.sheet).filter(Boolean); l.item = (i) => l[i] || null; return l; } get fonts() { return { ready: Promise.resolve(), load: () => Promise.resolve([]), check: () => true, addEventListener() {}, forEach() {} }; }
    get forms() { return this.querySelectorAll('form'); } get images() { return this.querySelectorAll('img'); } get links() { return this.querySelectorAll('a[href]'); } get scripts() { return this.querySelectorAll('script'); } get all() { return this.querySelectorAll('*'); }
    write(...a) { const h = a.join(''), at = cur || this.body?.lastChild; const t = this.createElement('div'); t.innerHTML = h; const l = [...t.childNodes]; if (cur && cur.isConnected) cur.after(...l); else if (this.body) this.body.append(...l); } writeln(...a) { this.write(...a, '\n'); } open() { return this; } close() {}
    execCommand() { return false; } queryCommandSupported() { return false; } elementFromPoint(x, y) { const e = wrap(N.at(x, y)); return e && roots.size ? aim(e, this) : e; } elementsFromPoint(x, y) { const e = this.elementFromPoint(x, y); return e ? [e] : []; } getSelection() { return window.getSelection(); } exitFullscreen() { return Promise.resolve(); } startViewTransition(f) { f && f(); return { ready: Promise.resolve(), finished: Promise.resolve(), updateCallbackDone: Promise.resolve() }; }
  }
  // Sayfada görünmeyen ikinci belge (DOMParser, createHTMLDocument)
  class SideDocument extends DocumentFragment { }
  for (const k of ['createElement', 'createElementNS', 'createTextNode', 'createComment', 'createDocumentFragment', 'createEvent', 'createAttribute', 'createRange', 'createTreeWalker', 'createNodeIterator', 'importNode', 'adoptNode', 'getElementsByName', 'write', 'writeln', 'open', 'close', 'hasFocus', 'execCommand']) SideDocument.prototype[k] = Document.prototype[k];
  Object.defineProperties(SideDocument.prototype, { nodeType: { get: () => 9 }, nodeName: { get: () => '#document' }, readyState: { get: () => 'complete' }, defaultView: { get: () => null }, cookie: { get: () => '', set() {} }, implementation: { get: () => document.implementation }, ownerDocument: { get: () => null }, location: { get: () => null }, URL: { get: () => location.href }, styleSheets: { get: () => [] }, contentType: { get() { return this.$x ? 'application/xml' : 'text/html'; } }, characterSet: { get: () => 'UTF-8' } });
  for (const k of ['title', 'forms', 'images', 'links', 'scripts', 'all']) Object.defineProperty(SideDocument.prototype, k, Object.getOwnPropertyDescriptor(Document.prototype, k));
  for (const k of ['head', 'body']) def(SideDocument.prototype, k, function () { return this.querySelector(k); }); def(SideDocument.prototype, 'documentElement', function () { return this.firstElementChild; });
  def(SideDocument.prototype, 'title', function () { return (this.querySelector('title')?.textContent || '').trim(); }, function (v) { let t = this.querySelector('title'); if (!t && this.head) this.head.append(t = document.createElement('title')); if (t) t.textContent = str(v); });
  const side = (s, xml) => { sides = true;
    const d = new SideDocument(); if (xml) { d.$x = true; d.innerHTML = s.replace(/^\s*<\?xml[^>]*\?>/, '').trim(); return d; }
    const h = document.createElement('html'), a = document.createElement('head'), b = document.createElement('body'); d.append(h); h.append(a, b); b.innerHTML = s;
    for (let n = b.firstChild; n; n = b.firstChild) { if (n.nodeType === 3 ? n.data.trim() : n.nodeType === 1 && !/^(TITLE|META|LINK|BASE|STYLE|SCRIPT|TEMPLATE)$/.test(n.tagName)) break; if (n.nodeType === 3 && !/<head|<title|<meta/i.test(s)) break; a.append(n); }
    return d;
  };
  adopt(Document); mix(Document); handlers(Document.prototype);
  let state = 'loading', cur = null;
  const document = new Document(KEY, 0); W.set(0, document);
  class Range { setStart() {} setEnd() {} selectNode(n) { this.n = n; } selectNodeContents(n) { this.n = n; } collapse() {} cloneRange() { return this; } getBoundingClientRect() { return this.n && this.n.getBoundingClientRect ? this.n.getBoundingClientRect() : new DOMRect(); } getClientRects() { return []; } createContextualFragment(h) { const f = document.createDocumentFragment(); f.innerHTML = h; return f; } deleteContents() { if (this.n) this.n.textContent = ''; } toString() { return ''; } detach() {} insertNode(n) { this.n && this.n.appendChild(n); } get commonAncestorContainer() { return this.n || document.body; } }

  // ---- adres ----
  class URLSearchParams {
    constructor(i = '') { this.$p = []; if (typeof i === 'string') i.replace(/^\?/, '').split('&').filter(Boolean).forEach((x) => { const k = x.indexOf('='); this.$p.push([dec(k < 0 ? x : x.slice(0, k)), dec(k < 0 ? '' : x.slice(k + 1))]); }); else if (i && i[Symbol.iterator]) for (const [k, v] of i) this.$p.push([String(k), String(v)]); else for (const k in i) this.$p.push([k, String(i[k])]); }
    $w() { this.$u && this.$u(this.toString()); } get(k) { const x = this.$p.find((p) => p[0] === String(k)); return x ? x[1] : null; } getAll(k) { return this.$p.filter((p) => p[0] === String(k)).map((p) => p[1]); } has(k) { return this.$p.some((p) => p[0] === String(k)); }
    set(k, v) { const i = this.$p.findIndex((p) => p[0] === String(k)); if (i < 0) this.$p.push([String(k), String(v)]); else { this.$p[i][1] = String(v); this.$p = this.$p.filter((p, j) => j <= i || p[0] !== String(k)); } this.$w(); } append(k, v) { this.$p.push([String(k), String(v)]); this.$w(); } delete(k) { this.$p = this.$p.filter((p) => p[0] !== String(k)); this.$w(); } sort() { this.$p.sort((a, b) => (a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : 0)); this.$w(); }
    toString() { return this.$p.map(([k, v]) => enc(k) + '=' + enc(v)).join('&'); } forEach(f, t) { this.$p.forEach(([k, v]) => f.call(t, v, k, this)); } entries() { return this.$p.map((p) => [...p])[Symbol.iterator](); } keys() { return this.$p.map((p) => p[0])[Symbol.iterator](); } values() { return this.$p.map((p) => p[1])[Symbol.iterator](); } [Symbol.iterator]() { return this.entries(); } get size() { return this.$p.length; }
  }
  const dec = (s) => { try { return decodeURIComponent(s.replace(/\+/g, ' ')); } catch { return s; } }, enc = (s) => encodeURIComponent(s).replace(/%20/g, '+').replace(/[!'()~]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase());
  const PARTS = ['href', 'protocol', 'host', 'hostname', 'port', 'pathname', 'search', 'hash', 'origin'];
  class URL {
    constructor(u, b) { const p = N.parse(str(u), b === undefined ? '' : str(b)); if (!p) throw new TypeError(`Geçersiz adres: ${u}`); this.$v = p; }
    get searchParams() { if (!this.$q) { this.$q = new URLSearchParams(this.search); this.$q.$u = (s) => { this.$v = N.parse(this.$v[0].replace(/[?#].*$/, '') + (s ? '?' + s : '') + this.hash, '') || this.$v; }; } return this.$q; }
    get username() { return ''; } get password() { return ''; } toString() { return this.$v[0]; } toJSON() { return this.$v[0]; }
    static canParse(u, b) { return !!N.parse(str(u), b === undefined ? '' : str(b)); } static parse(u, b) { try { return new URL(u, b); } catch { return null; } } static createObjectURL() { return 'blob:kizil'; } static revokeObjectURL() {}
  }
  const setPart = (v, k, x) => { const [, pr, , hn, po, pa, se, ha] = v, o = { protocol: pr, hostname: hn, port: po, pathname: pa, search: se, hash: ha }; x = String(x); if (k === 'href') return N.parse(x, ''); if (k === 'host') { const [a, b] = x.split(':'); o.hostname = a; o.port = b || ''; } else o[k] = x; if (o.search && o.search[0] !== '?') o.search = '?' + o.search; if (o.hash && o.hash[0] !== '#') o.hash = '#' + o.hash; if (!o.protocol.endsWith(':')) o.protocol += ':'; return N.parse(`${o.protocol}//${o.hostname}${o.port ? ':' + o.port : ''}${o.pathname[0] === '/' ? '' : '/'}${o.pathname}${o.search}${o.hash}`, ''); };
  PARTS.forEach((k, i) => def(URL.prototype, k, function () { return this.$v[i]; }, i === 8 ? undefined : function (x) { this.$v = setPart(this.$v, k, x) || this.$v; this.$q = null; }));
  const location = { assign(u) { this.href = u; }, replace(u) { N.go(str(u), true); }, reload() { N.go(N.url(), true); }, toString() { return N.url(); }, ancestorOrigins: [] };
  PARTS.forEach((k, i) => def(location, k, () => (N.parse(N.url(), '') || [])[i] ?? '', i === 8 ? undefined : (x) => { if (k === 'href') return N.go(str(x), false); const v = setPart(N.parse(N.url(), ''), k, x); if (v) N.go(v[0], false); }));
  let hstate = null; const states = new Map(), history = { get state() { return hstate; }, get length() { return 1; }, scrollRestoration: 'auto', pushState(s, _, u) { states.set(N.url(), hstate); hstate = s; states.set(u === undefined || u === null ? N.url() : new URL(String(u), document.baseURI).href, s); if (u !== undefined && u !== null) { if (!N.push(str(u), false)) throw new DOMException('Başka sitenin adresi yazılamaz', 'SecurityError'); } }, replaceState(s, _, u) { hstate = s; states.set(u === undefined || u === null ? N.url() : new URL(String(u), document.baseURI).href, s); if (u !== undefined && u !== null && !N.push(str(u), true)) throw new DOMException('Başka sitenin adresi yazılamaz', 'SecurityError'); }, back() { N.back(-1); }, forward() { N.back(1); }, go(n) { n ? N.back(n | 0) : location.reload(); } };

  // ---- zaman ----
  let tn = 0; const T = new Map();
  const timer = (f, ms, rep, a) => { const i = ++tn; T.set(i, { f: typeof f === 'function' ? f : () => (0, eval)(String(f)), a, rep }); N.timer(i, Math.max(rep ? 10 : 0, +ms || 0), rep); return i; };
  const setTimeout = (f, ms, ...a) => timer(f, ms, false, a), setInterval = (f, ms, ...a) => timer(f, ms, true, a), clear = (i) => { if (T.delete(i)) N.untimer(i); };
  const raf = (f) => timer(() => f(N.now()), 16, false, []);
  const queueMicrotask = (f) => { Promise.resolve().then(f).catch(report); };

  // ---- ağ ----
  class Headers { constructor(i) { this.$h = new Map(); if (i) (i instanceof Headers ? [...i] : Array.isArray(i) ? i : Object.entries(i)).forEach(([k, v]) => this.append(k, v)); } get(k) { return this.$h.get(String(k).toLowerCase()) ?? null; } set(k, v) { k = String(k); v = String(v).trim(); if (!/^[\w!#$%&'*+.^`|~-]+$/.test(k) || /[\0\r\n]/.test(v)) throw new TypeError('Başlık geçersiz'); this.$h.set(k.toLowerCase(), v); } append(k, v) { const o = this.get(k); this.set(k, o === null ? v : o + ', ' + v); } has(k) { return this.$h.has(String(k).toLowerCase()); } delete(k) { this.$h.delete(String(k).toLowerCase()); } forEach(f, t) { this.$h.forEach((v, k) => f.call(t, v, k, this)); } entries() { return this.$h.entries(); } keys() { return this.$h.keys(); } values() { return this.$h.values(); } [Symbol.iterator]() { return this.$h.entries(); } }
  class FormData { constructor(f) { this.$p = []; if (f) for (const e of f.elements) { if (!e.name || e.disabled || e.type === 'submit' || e.type === 'button' || e.type === 'file') continue; if ((e.type === 'checkbox' || e.type === 'radio') && !e.checked) continue; this.$p.push([e.name, e.type === 'checkbox' || e.type === 'radio' ? e.getAttribute('value') ?? 'on' : e.value]); } } append(k, v) { this.$p.push([String(k), String(v)]); } set(k, v) { this.delete(k); this.append(k, v); } get(k) { const x = this.$p.find((p) => p[0] === k); return x ? x[1] : null; } getAll(k) { return this.$p.filter((p) => p[0] === k).map((p) => p[1]); } has(k) { return this.$p.some((p) => p[0] === k); } delete(k) { this.$p = this.$p.filter((p) => p[0] !== k); } entries() { return this.$p[Symbol.iterator](); } forEach(f) { this.$p.forEach(([k, v]) => f(v, k, this)); } [Symbol.iterator]() { return this.entries(); } keys() { return this.$p.map((p) => p[0])[Symbol.iterator](); } values() { return this.$p.map((p) => p[1])[Symbol.iterator](); } }
  class Blob {
    constructor(p = [], o = {}) {
      const all = [...p].map((x) => (x instanceof Blob ? x.$b : x instanceof ArrayBuffer ? new Uint8Array(x) : ArrayBuffer.isView(x) ? new Uint8Array(x.buffer, x.byteOffset, x.byteLength) : new TextEncoder().encode(String(x))));
      const b = all.length === 1 ? all[0].slice() : new Uint8Array(all.reduce((n, x) => n + x.length, 0)); if (all.length > 1) { let i = 0; for (const x of all) { b.set(x, i); i += x.length; } }
      Object.defineProperty(this, '$b', { value: b }); this.type = String(o.type || '').toLowerCase(); this.size = b.length;
    }
    get $t() { return new TextDecoder().decode(this.$b); } text() { return Promise.resolve(this.$t); } arrayBuffer() { return Promise.resolve(this.$b.slice().buffer); } bytes() { return Promise.resolve(this.$b.slice()); } slice(a, b, t) { return new Blob([this.$b.slice(a, b)], { type: t || '' }); }
  }
  class File extends Blob { constructor(p, n, o = {}) { super(p, o); this.name = String(n); this.lastModified = o.lastModified ?? Date.now(); this.webkitRelativePath = ''; } }
  class FileReader extends EventTarget {
    constructor() { super(); this.readyState = 0; this.result = this.error = null; }
    $read(f) { this.readyState = 1; setTimeout(() => { this.result = f(); this.readyState = 2; dispatch(this, new ProgressEvent('load')); dispatch(this, new ProgressEvent('loadend')); }, 0); }
    readAsText(b) { this.$read(() => b.$t); } readAsArrayBuffer(b) { this.$read(() => b.$b.slice().buffer); } readAsDataURL(b) { this.$read(() => { let s = ''; for (const x of b.$b) s += String.fromCharCode(x); return `data:${b.type || 'application/octet-stream'};base64,${btoa(s)}`; }); } abort() {}
  }
  Object.assign(FileReader, { EMPTY: 0, LOADING: 1, DONE: 2 });
  let fn = 0; const F = new Map();
  const net = (method, url, headers, body, done) => { const i = ++fn; F.set(i, done); let ct = headers.get('content-type'); if (body instanceof URLSearchParams || body instanceof FormData) { ct ||= 'application/x-www-form-urlencoded'; body = new URLSearchParams([...body]).toString(); } else if (body instanceof Blob) body = body.$t; else if (body !== null && body !== undefined) { body = String(body); ct ||= 'text/plain;charset=UTF-8'; } const h = []; headers.forEach((v, k) => { if (k !== 'content-type') h.push(k + ': ' + v); }); N.fetch(i, String(method).toUpperCase(), String(url), h.join('\n'), ct || '', body === null || body === undefined ? null : body); return i; };
  class Request { constructor(u, o = {}) { const r = u instanceof Request ? u : null; this.url = r ? r.url : new URL(String(u), document.baseURI).href; this.method = (o.method || r?.method || 'GET').toUpperCase(); this.headers = new Headers(o.headers || r?.headers); this.body = o.body ?? r?.body ?? null; this.signal = o.signal || r?.signal || null; this.credentials = 'same-origin'; } clone() { return new Request(this); } }
  class Response { constructor(b = '', o = {}) { this.$b = b === null ? '' : String(b); this.status = o.status ?? 200; this.statusText = o.statusText || ''; this.headers = new Headers(o.headers); this.ok = this.status >= 200 && this.status < 300; this.url = o.url || ''; this.redirected = false; this.type = 'basic'; this.bodyUsed = false; this.body = null; } text() { this.bodyUsed = true; return Promise.resolve(this.$b); } json() { return this.text().then((t) => JSON.parse(t)); } blob() { return this.text().then((t) => new Blob([t], { type: this.headers.get('content-type') || '' })); } arrayBuffer() { return this.text().then((t) => new TextEncoder().encode(t).buffer); } clone() { return new Response(this.$b, this); } static json(v) { return new Response(JSON.stringify(v), { headers: { 'content-type': 'application/json' } }); } static error() { return new Response('', { status: 0 }); } }
  const heads = (s) => s.split('\n').filter(Boolean).map((l) => { const i = l.indexOf(': '); return [l.slice(0, i), l.slice(i + 2)]; });
  const fetch = (u, o) => new Promise((ok, no) => { const r = new Request(u, o); if (r.signal?.aborted) return no(new DOMException('İptal', 'AbortError')); r.signal?.addEventListener('abort', () => no(new DOMException('İptal', 'AbortError'))); net(r.method, r.url, r.headers, r.body, (st, url, h, b) => (st ? ok(new Response(b, { status: st, headers: heads(h), url })) : no(new TypeError('Ağ hatası: ' + b)))); });
  class XMLHttpRequest extends EventTarget {
    constructor() { super(); this.readyState = 0; this.status = 0; this.statusText = this.responseText = this.responseURL = ''; this.responseType = ''; this.timeout = 0; this.withCredentials = false; this.upload = new EventTarget(); this.$h = new Headers(); }
    open(m, u) { this.$m = m; this.$u = new URL(str(u), document.baseURI).href; this.$s(1); } setRequestHeader(k, v) { this.$h.append(k, v); } getResponseHeader(k) { return this.$r?.get(k) ?? null; } getAllResponseHeaders() { return this.$r ? [...this.$r].map(([k, v]) => `${k}: ${v}`).join('\r\n') : ''; } overrideMimeType() {} abort() { this.$x = true; }
    $s(n) { this.readyState = n; dispatch(this, new Event('readystatechange')); }
    send(b) { net(this.$m, this.$u, this.$h, b, (st, url, h, t) => { if (this.$x) return; this.status = st; this.$r = new Headers(heads(h)); if (st) { this.responseText = t; this.responseURL = url; } this.$s(2); this.$s(3); this.$s(4); const p = { loaded: t.length, total: t.length }; dispatch(this, new ProgressEvent(st ? 'load' : 'error', p)); dispatch(this, new ProgressEvent('loadend', p)); }); }
    get response() { if (this.responseType === 'json') { try { return JSON.parse(this.responseText); } catch { return null; } } return this.responseText; } get responseXML() { return null; }
  }
  EVS.concat('loadend', 'loadstart', 'progress', 'timeout', 'abort').forEach((t) => { if (!('on' + t in XMLHttpRequest.prototype)) XMLHttpRequest.prototype['on' + t] = null; });

  // ---- çeşitli ----
  class DOMException extends Error { constructor(m, n = 'Error') { super(m); Object.defineProperty(this, 'name', { value: n }); this.code = 0; } }
  const storage = (w) => { const l = N.seed(w), m = new Map(); for (let i = 0; i < l.length; i += 2) m.set(l[i], l[i + 1]); return new Proxy({ getItem: (k) => m.get(String(k)) ?? null, setItem: (k, v) => { k = String(k); v = String(v); if (m.size > 2000 || v.length > 2e6) throw new DOMException('Yer kalmadı', 'QuotaExceededError'); m.set(k, v); N.keep(w, k, v); }, removeItem: (k) => { m.delete(String(k)); N.keep(w, String(k), null); }, clear: () => { m.clear(); N.keep(w, '', null); }, key: (i) => [...m.keys()][i] ?? null }, { get: (t, k) => (k === 'length' ? m.size : k in t ? t[k] : m.get(k)), set: (t, k, v) => { t.setItem(k, v); return true; }, deleteProperty: (t, k) => { t.removeItem(k); return true; }, has: (t, k) => k in t || m.has(k), ownKeys: () => [...m.keys()], getOwnPropertyDescriptor: (t, k) => (m.has(k) ? { enumerable: true, configurable: true, value: m.get(k) } : undefined) }); };
  class MutationObserver { constructor(f) { this.$f = f; this.$t = []; } observe(n, c) { this.$t.push([n, c || {}]); obs.add(this); } disconnect() { this.$t = []; obs.delete(this); } takeRecords() { return []; } }
  // Görünürlük gözcüsü: kaydırınca, boyut değişince ve belge yenilenince ölçer
  const eyes = new Set(); let looking = false;
  const looks = () => { if (looking || !eyes.size) return; looking = true; setTimeout(() => { looking = false; for (const e of [...eyes]) e.$look(); }, 30); };
  class IntersectionObserver {
    constructor(f, o = {}) { o = o || {}; this.$f = f; this.root = o.root || null; this.rootMargin = o.rootMargin || '0px'; const t = [].concat(o.threshold ?? 0); this.thresholds = t.length ? t.map(Number).sort((a, b) => a - b) : [0]; this.$t = new Map(); const m = String(this.rootMargin).trim().split(/\s+/), p = (i) => m[i] ?? m[i - 2] ?? m[0]; this.$m = [p(0), p(1), p(2), p(3) ?? p(1)]; }
    observe(e) { if (!(e instanceof Element) || this.$t.has(e)) return; this.$t.set(e, -1); eyes.add(this); N.listen(-1, 'scroll'); N.listen(-1, '$bak'); looks(); }
    unobserve(e) { this.$t.delete(e); if (!this.$t.size) eyes.delete(this); } disconnect() { this.$t.clear(); eyes.delete(this); } takeRecords() { return []; }
    $look() {
      const el = this.root instanceof Element ? this.root : null, b = el ? el.getBoundingClientRect() : new DOMRect(0, 0, innerWidth, innerHeight), g = (i, n) => { const v = parseFloat(this.$m[i]) || 0; return String(this.$m[i]).endsWith('%') ? (v * n) / 100 : v; };
      const R = new DOMRect(b.left - g(3, b.width), b.top - g(0, b.height), b.width + g(3, b.width) + g(1, b.width), b.height + g(0, b.height) + g(2, b.height)), out = [];
      for (const [e, was] of this.$t) {
        const r = e.getBoundingClientRect(), shown = e.isConnected && (r.width > 0 || r.height > 0 || !!N.rect(e.$));
        let x0 = Math.max(r.left, R.left), y0 = Math.max(r.top, R.top), x1 = Math.min(r.right, R.right), y1 = Math.min(r.bottom, R.bottom);
        for (let p = e.parentElement; p && p !== el && !top1(p); p = p.parentElement) if (N.roll(p.$)) { const q = p.getBoundingClientRect(); y0 = Math.max(y0, q.top - g(0, b.height)); y1 = Math.min(y1, q.bottom + g(2, b.height)); x0 = Math.max(x0, q.left - g(3, b.width)); x1 = Math.min(x1, q.right + g(1, b.width)); }
        const on = shown && x1 >= x0 && y1 >= y0, a = r.width * r.height, k = on ? (a ? Math.min(1, ((x1 - x0) * (y1 - y0)) / a) : 1) : 0;
        const now = on ? 1 + this.thresholds.filter((t) => t > 0 && k >= t - 0.001).length : 0;
        if (now === was) continue;
        this.$t.set(e, now);
        out.push({ target: e, isIntersecting: on && (k > 0 || !a) && (this.thresholds[0] === 0 || now > 1), intersectionRatio: k, boundingClientRect: r, intersectionRect: on ? new DOMRect(x0, y0, x1 - x0, y1 - y0) : new DOMRect(0, 0, 0, 0), rootBounds: R, time: N.now() });
      }
      if (out.length) try { this.$f.call(this, out, this); } catch (x) { report(x); }
    }
  }
  class ResizeObserver {
    constructor(f) { this.$f = f; this.$t = new Map(); }
    observe(e) { if (!(e instanceof Element) || this.$t.has(e)) return; this.$t.set(e, ''); eyes.add(this); N.listen(-1, '$bak'); looks(); }
    unobserve(e) { this.$t.delete(e); if (!this.$t.size) eyes.delete(this); } disconnect() { this.$t.clear(); eyes.delete(this); }
    $look() {
      const out = [];
      for (const [e, was] of this.$t) {
        const r = e.getBoundingClientRect(), k = r.width + 'x' + r.height;
        if (k === was || (was === '' && !e.isConnected)) continue;
        this.$t.set(e, k);
        const c = getComputedStyle(e), n = (p) => parseFloat(c[p]) || 0, l = n('paddingLeft'), t = n('paddingTop'), w = Math.max(0, r.width - l - n('paddingRight') - n('borderLeftWidth') - n('borderRightWidth')), h = Math.max(0, r.height - t - n('paddingBottom') - n('borderTopWidth') - n('borderBottomWidth'));
        out.push({ target: e, contentRect: new DOMRect(l, t, w, h), contentBoxSize: [{ inlineSize: w, blockSize: h }], borderBoxSize: [{ inlineSize: r.width, blockSize: r.height }], devicePixelContentBoxSize: [{ inlineSize: w * devicePixelRatio, blockSize: h * devicePixelRatio }] });
      }
      if (out.length) try { this.$f.call(this, out, this); } catch (x) { report(x); }
    }
  }
  class PerformanceObserver { observe() {} disconnect() {} static get supportedEntryTypes() { return []; } }
  class AbortSignal extends EventTarget { constructor() { super(); this.aborted = false; this.reason = undefined; } throwIfAborted() { if (this.aborted) throw this.reason; } static timeout(ms) { const c = new AbortController(); setTimeout(() => c.abort(), ms); return c.signal; } static abort() { const c = new AbortController(); c.abort(); return c.signal; } }
  class AbortController { constructor() { this.signal = new AbortSignal(); } abort(r) { if (this.signal.aborted) return; this.signal.aborted = true; this.signal.reason = r ?? new DOMException('İptal', 'AbortError'); dispatch(this.signal, new Event('abort')); } }
  const waits = new Map();
  const upgrade = (C, i) => { pending = i; let e; try { e = new C(); } catch (x) { report(x); pending = -1; e = new HTMLElement(KEY, i); } W.set(i, e); (C.$o || []).forEach((a) => { const v = N.attr(i, a); if (v !== null && e.attributeChangedCallback) try { e.attributeChangedCallback(a, null, v, null); } catch (x) { report(x); } }); return e; };
  const customElements = { define(n, C) { if (custom.has(n)) throw new DOMException('Zaten tanımlı', 'NotSupportedError'); custom.set(n, C); C.$n = n; C.$o = [...(C.observedAttributes || [])].map((x) => String(x).toLowerCase()); for (const i of [...(N.all(0, n) || []), ...[...roots].filter((r) => r.isConnected).flatMap((r) => N.all(r.$, n) || [])]) { W.delete(i); const e = wrap(i); born(e); } waits.get(n)?.forEach((f) => f(C)); }, get: (n) => custom.get(n), whenDefined: (n) => new Promise((r) => (custom.has(n) ? r(custom.get(n)) : waits.set(n, [...(waits.get(n) || []), r]))), upgrade() {}, getName: (C) => C.$n || null };
  const B = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  const btoa = (s) => { s = String(s); let o = ''; for (let i = 0; i < s.length; i += 3) { const [a, b, c] = [s.charCodeAt(i), s.charCodeAt(i + 1), s.charCodeAt(i + 2)]; if (a > 255 || b > 255 || c > 255) throw new DOMException('Latin1 dışı', 'InvalidCharacterError'); o += B[a >> 2] + B[(a & 3) << 4 | b >> 4] + (i + 1 < s.length ? B[(b & 15) << 2 | c >> 6] : '=') + (i + 2 < s.length ? B[c & 63] : '='); } return o; };
  const atob = (s) => { s = String(s).replace(/[\s=]/g, ''); let o = '', a = 0, n = 0; for (const c of s) { const v = B.indexOf(c); if (v < 0) throw new DOMException('Bozuk base64', 'InvalidCharacterError'); a = (a << 6 | v) & 0xffffff; n += 6; if (n >= 8) { n -= 8; o += String.fromCharCode(a >> n & 255); } } return o; };
  class TextEncoder { get encoding() { return 'utf-8'; } encode(s = '') { const u = unescape(encodeURIComponent(String(s))), a = new Uint8Array(u.length); for (let i = 0; i < u.length; i++) a[i] = u.charCodeAt(i); return a; } }
  class TextDecoder { get encoding() { return 'utf-8'; } decode(b) { if (!b) return ''; const a = b instanceof ArrayBuffer ? new Uint8Array(b) : new Uint8Array(b.buffer, b.byteOffset, b.byteLength); let s = ''; for (const x of a) s += String.fromCharCode(x); try { return decodeURIComponent(escape(s)); } catch { return s; } } }
  const media = (q) => { const m = { media: q, matches: N.media(String(q)), onchange: null, addListener() {}, removeListener() {}, addEventListener() {}, removeEventListener() {}, dispatchEvent: () => true }; return m; };
  const computed = (e) => new Proxy({ getPropertyValue: (k) => (dirty.size && settle(), N.look(e.$, dash(String(k)))) ?? '', getPropertyPriority: () => '', item: () => '', length: 0 }, { get: (t, k) => (k in t ? t[k] : typeof k === 'string' ? (dirty.size && settle(), N.look(e.$, dash(k))) ?? '' : undefined) });
  const console = {}; ['log', 'info', 'warn', 'error', 'debug', 'trace', 'table', 'dir', 'group', 'groupCollapsed', 'groupEnd', 'time', 'timeEnd', 'timeLog', 'assert', 'count', 'clear'].forEach((k) => { console[k] = (...a) => { try { N.log(a.map((x) => (typeof x === 'object' && x ? (x instanceof Error ? String(x) : '[nesne]') : String(x))).join(' ')); } catch {} }; });
  const navigator = { userAgent: N.agent(), appName: 'Netscape', appVersion: '5.0', appCodeName: 'Mozilla', product: 'Gecko', platform: 'Win32', vendor: '', language: 'tr-TR', languages: ['tr-TR', 'tr', 'en'], onLine: true, cookieEnabled: true, hardwareConcurrency: 4, maxTouchPoints: 0, doNotTrack: '1', globalPrivacyControl: true, plugins: [], mimeTypes: [], webdriver: false, javaEnabled: () => false, sendBeacon: () => true, vibrate: () => false, clipboard: { writeText: (s) => { N.copyText(str(s)); return Promise.resolve(); }, readText: () => Promise.reject(new DOMException('İzin yok', 'NotAllowedError')) }, permissions: { query: () => Promise.resolve({ state: 'denied', addEventListener() {} }) }, geolocation: { getCurrentPosition: (_, e) => e && e({ code: 1, message: 'İzin yok' }), watchPosition: () => 0, clearWatch() {} } };
  const CSS = { escape: (s) => String(s).replace(/[^\w\u0080-\uffff-]/g, '\\$&').replace(/^(-?)(\d)/, (_, a, d) => `${a}\\3${d} `), supports: (...a) => N.supports(a.length > 1 ? `(${a[0]}:${a[1]})` : a[0]) };
  const perf = { now: () => N.now(), timeOrigin: Date.now(), mark() {}, measure() {}, getEntriesByType: () => [], getEntriesByName: () => [], getEntries: () => [], clearMarks() {}, clearMeasures() {}, timing: { navigationStart: Date.now() }, navigation: { type: 0 } };
  const crypto = { getRandomValues(a) { const r = N.rand(a.byteLength), v = new Uint8Array(a.buffer, a.byteOffset, a.byteLength); for (let i = 0; i < v.length; i++) v[i] = r[i]; return a; }, randomUUID() { const h = [...N.rand(16)]; h[6] = h[6] & 15 | 64; h[8] = h[8] & 63 | 128; const s = h.map((x) => x.toString(16).padStart(2, '0')).join(''); return `${s.slice(0, 8)}-${s.slice(8, 12)}-${s.slice(12, 16)}-${s.slice(16, 20)}-${s.slice(20)}`; } };
  const Image = function (w, h) { const i = document.createElement('img'); if (w) i.width = w; if (h) i.height = h; return i; }; Image.prototype = HTMLImageElement.prototype;
  const Option = function (t = '', v, d, s) { const o = document.createElement('option'); o.textContent = t; if (v !== undefined) o.value = v; if (s) o.selected = true; return o; };
  class DOMParser { parseFromString(s, t) { return side(String(s), /xml/.test(t)); } }
  const Window = function () {}; // id'si olan öğelere adıyla da erişilir: <button id=b> → b
  Object.setPrototypeOf(Window.prototype, new Proxy(EventTarget.prototype, { get: (t, k, r) => (k in t || typeof k !== 'string' ? Reflect.get(t, k, r) : wrap(N.byid(k)) ?? undefined), has: (t, k) => k in t || typeof k === 'string' && N.byid(k) >= 0 })); Object.setPrototypeOf(G, Window.prototype); const window = G; handlers(Window.prototype);
  const add = { window: G, self: G, top: G, parent: G, frames: G, document, location, history, navigator, console, performance: perf, crypto, customElements, CSS, localStorage: storage(false), sessionStorage: storage(true), screen: { get width() { return N.size()[0]; }, get height() { return N.size()[1]; }, get availWidth() { return N.size()[0]; }, get availHeight() { return N.size()[1]; }, colorDepth: 24, pixelDepth: 24, orientation: { type: 'landscape-primary', angle: 0, addEventListener() {} } }, setTimeout, setInterval, clearTimeout: clear, clearInterval: clear, requestAnimationFrame: raf, cancelAnimationFrame: clear, requestIdleCallback: (f) => setTimeout(() => f({ didTimeout: false, timeRemaining: () => 10 }), 1), cancelIdleCallback: clear, queueMicrotask, fetch, atob, btoa, matchMedia: media, getComputedStyle: computed, getSelection: () => ({ toString: () => '', rangeCount: 0, isCollapsed: true, removeAllRanges() {}, addRange() {}, getRangeAt: () => new Range(), anchorNode: null, focusNode: null, type: 'None' }), alert: (s) => N.toast(str(s ?? '')), confirm: () => false, prompt: () => null, print() {}, open: (u) => { if (u) N.pop(String(new URL(String(u), document.baseURI))); return null; }, close() {}, stop() {}, focus() {}, blur() {}, postMessage(d) { setTimeout(() => dispatch(G, new MessageEvent('message', { data: d, origin: location.origin, source: G })), 0); }, scrollTo: (x, y) => N.scrollTo(typeof x === 'object' && x ? +x.top || 0 : +y || 0), scrollBy: (x, y) => N.scrollTo(N.scroll()[0] + (typeof x === 'object' && x ? +x.top || 0 : +y || 0)), structuredClone: (v) => (v === undefined ? v : JSON.parse(JSON.stringify(v))), reportError: report, origin: location.origin, isSecureContext: location.protocol === 'https:', name: '', closed: false, opener: null, frameElement: null, length: 0, status: '', NodeFilter: { SHOW_ALL: 0xffffffff, SHOW_ELEMENT: 1, SHOW_TEXT: 4, SHOW_COMMENT: 128, FILTER_ACCEPT: 1, FILTER_REJECT: 2, FILTER_SKIP: 3 },
    Window, EventTarget, Event, CustomEvent, UIEvent, MouseEvent, PointerEvent, WheelEvent, KeyboardEvent, FocusEvent, InputEvent, SubmitEvent, MessageEvent, ErrorEvent, ProgressEvent, HashChangeEvent, PopStateEvent, AnimationEvent, TransitionEvent, StorageEvent, TouchEvent, Node, Element, SVGElement, HTMLElement, CharacterData, Text, Comment, Document, HTMLDocument: Document, DocumentFragment, Attr, NamedNodeMap, TreeWalker, NodeIterator, ShadowRoot, CSSStyleSheet, StyleSheet: CSSStyleSheet, CSSRule, CSSStyleRule, CSSMediaRule, File, FileList: class FileList {}, FileReader, DOMTokenList, DOMRect, DOMException, DOMParser, Range, NodeList: Array, HTMLCollection: Array, XMLHttpRequest, Headers, Request, Response, FormData, Blob, URL, URLSearchParams, MutationObserver, IntersectionObserver, ResizeObserver, PerformanceObserver, AbortController, AbortSignal, TextEncoder, TextDecoder, Image, Option, HTMLAnchorElement, HTMLInputElement, HTMLTextAreaElement, HTMLButtonElement, HTMLSelectElement, HTMLOptionElement, HTMLFormElement, HTMLImageElement, HTMLScriptElement, HTMLLinkElement, HTMLStyleElement, HTMLIFrameElement, HTMLMediaElement, CanvasRenderingContext2D, CanvasGradient, CanvasPattern, Path2D, ImageData, OffscreenCanvas, DOMMatrix, DOMMatrixReadOnly: DOMMatrix, HTMLVideoElement, HTMLAudioElement, HTMLCanvasElement, HTMLTemplateElement, HTMLDetailsElement, HTMLDialogElement, HTMLLabelElement, HTMLMetaElement, HTMLTableElement, HTMLTableRowElement, ...simple };
  for (const k in add) Object.defineProperty(G, k, { value: add[k], writable: true, configurable: true, enumerable: false });
  Object.defineProperty(G, 'location', { get: () => location, set: (v) => { location.href = v; }, configurable: false });
  def(G, 'innerWidth', () => N.size()[0], () => {}); def(G, 'innerHeight', () => N.size()[1], () => {}); def(G, 'outerWidth', () => N.size()[0]); def(G, 'outerHeight', () => N.size()[1]); def(G, 'devicePixelRatio', () => N.size()[2]); ['scrollY', 'pageYOffset'].forEach((k) => def(G, k, () => N.scroll()[0])); ['scrollX', 'pageXOffset', 'screenX', 'screenY', 'screenLeft', 'screenTop'].forEach((k) => def(G, k, () => 0));
  const scrollX = 0; let sy; def(globalThis, '$sy', () => 0); delete globalThis.$sy;

  // ---- yerel biçimler (küçük bir Intl): Türkçe ve İngilizce sayı ve tarih yazımı ----
  const loc = (l) => { const s = String((Array.isArray(l) ? l[0] : l) || 'tr-TR'); return { tag: s, tr: !/^en/i.test(s) }; };
  const MON = { tr: 'Ocak Şubat Mart Nisan Mayıs Haziran Temmuz Ağustos Eylül Ekim Kasım Aralık'.split(' '), en: 'January February March April May June July August September October November December'.split(' ') }, DAY = { tr: 'Pazar Pazartesi Salı Çarşamba Perşembe Cuma Cumartesi'.split(' '), en: 'Sunday Monday Tuesday Wednesday Thursday Friday Saturday'.split(' ') }, DS = 'Paz Pzt Sal Çar Per Cum Cmt'.split(' ');
  class NumberFormat {
    constructor(l, o = {}) { this.l = loc(l); this.o = o || {}; } resolvedOptions() { return { locale: this.l.tag, numberingSystem: 'latn', ...this.o }; }
    format(v) { const o = this.o, tr = this.l.tr; v = Number(v); if (!isFinite(v)) return isNaN(v) ? 'NaN' : v < 0 ? '-∞' : '∞'; let suf = ''; if (o.style === 'percent') v *= 100; if (o.notation === 'compact') { const u = tr ? [[1e9, ' Mr'], [1e6, ' Mn'], [1e3, ' B']] : [[1e9, 'B'], [1e6, 'M'], [1e3, 'K']]; for (const [k, s] of u) if (Math.abs(v) >= k) { v /= k; suf = s; break; } }
      const cur = o.style === 'currency', min = o.minimumFractionDigits ?? (cur ? 2 : 0), max = Math.max(min, o.maximumFractionDigits ?? (cur ? 2 : o.style === 'percent' ? 0 : suf ? 1 : 3)); let [a, b = ''] = Math.abs(v).toFixed(Math.min(max, 20)).split('.'); while (b.length > min && b.endsWith('0')) b = b.slice(0, -1); a = a.padStart(o.minimumIntegerDigits || 1, '0'); if (o.useGrouping !== false && !suf) a = a.replace(/\B(?=(\d{3})+(?!\d))/g, tr ? '.' : ','); let s = a + (b ? (tr ? ',' : '.') + b : '') + suf; const neg = v < 0 && /[1-9]/.test(s) ? '-' : ''; if (cur) { const c = { TRY: '₺', USD: '$', EUR: '€', GBP: '£' }[o.currency] || o.currency + ' '; s = c + s; } if (o.style === 'percent') s = tr ? '%' + s : s + '%'; return neg + s; }
    formatToParts(v) { return [{ type: 'literal', value: this.format(v) }]; } static supportedLocalesOf(l) { return [].concat(l || []); }
  }
  class DateTimeFormat {
    constructor(l, o) { this.l = loc(l); this.o = { ...(o || {}) }; const k = this.o; if (k.dateStyle) Object.assign(k, k.dateStyle === 'short' ? { day: '2-digit', month: '2-digit', year: 'numeric' } : { day: 'numeric', month: k.dateStyle === 'medium' ? 'short' : 'long', year: 'numeric' }, k.dateStyle === 'full' ? { weekday: 'long' } : {}); if (k.timeStyle) Object.assign(k, { hour: '2-digit', minute: '2-digit' }, k.timeStyle === 'short' ? {} : { second: '2-digit' }); if (!['weekday', 'year', 'month', 'day', 'hour', 'minute', 'second'].some((x) => k[x])) Object.assign(k, { day: '2-digit', month: '2-digit', year: 'numeric' }); } resolvedOptions() { return { locale: this.l.tag, timeZone: 'Europe/Istanbul', calendar: 'gregory', numberingSystem: 'latn', ...this.o }; }
    format(d) { d = d === undefined ? new Date() : new Date(d); if (isNaN(d)) throw new RangeError('Invalid time value'); if (this.o.timeZone === 'UTC') d = new Date(d.getTime() + d.getTimezoneOffset() * 60000); const o = this.o, tr = this.l.tr, L = tr ? 'tr' : 'en', p = (n, t) => (t === '2-digit' ? String(n).padStart(2, '0') : String(n)); const w = o.weekday && (o.weekday === 'long' ? DAY[L][d.getDay()] : tr ? DS[d.getDay()] : DAY.en[d.getDay()].slice(0, 3)), y = o.year && (o.year === '2-digit' ? String(d.getFullYear()).slice(2) : String(d.getFullYear())), g = o.day && p(d.getDate(), o.day), word = o.month === 'long' || o.month === 'short', m = o.month && (word ? (o.month === 'long' ? MON[L][d.getMonth()] : MON[L][d.getMonth()].slice(0, 3)) : p(d.getMonth() + 1, o.month));
      let s = word ? (tr ? [g, m, y, w].filter(Boolean).join(' ') : [w, [m, g].filter(Boolean).join(' '), y].filter(Boolean).join(', ')) : [tr ? [g, m, y].filter(Boolean).join('.') : [m, g, y].filter(Boolean).join('/'), w].filter(Boolean).join(' '); if (o.hour || o.minute || o.second) { const h12 = o.hour12 ?? !tr; let h = d.getHours(); const ap = h < 12 ? ' AM' : ' PM'; if (h12) h = h % 12 || 12; const q = [o.hour && (h12 ? String(h) : String(h).padStart(2, '0')), o.minute && String(d.getMinutes()).padStart(2, '0'), o.second && String(d.getSeconds()).padStart(2, '0')].filter(Boolean).join(':') + (h12 && o.hour ? ap : ''); s = s ? s + (tr ? ' ' : ', ') + q : q; } return s; }
    formatToParts(d) { return [{ type: 'literal', value: this.format(d) }]; } static supportedLocalesOf(l) { return [].concat(l || []); }
  }
  // Sıralamada aynı yazı defalarca karşılaştırılır: sadeleşmiş hali bir kez hesaplanır
  const folded = new Map();
  const fold = (s) => { s = String(s); let r = folded.get(s); if (r === undefined) { r = s.toLowerCase(); if (/[^\x00-\x7f]/.test(r)) r = r.normalize('NFD').replace(/[\u0300-\u036f]/g, ''); if (folded.size >= 20000) folded.clear(); folded.set(s, r); } return r; };
  const compare = (a, b, o) => { if (o && o.numeric && !isNaN(a) && !isNaN(b)) return a - b; const x = fold(a), y = fold(b); return x < y ? -1 : x > y ? 1 : 0; };
  class Collator { constructor(l, o = {}) { this.o = o; this.compare = (a, b) => compare(a, b, this.o); } resolvedOptions() { return { locale: 'tr-TR', ...this.o }; } }
  class PluralRules { constructor(l) { this.l = l; } select(n) { return n === 1 ? 'one' : 'other'; } }
  class RelativeTimeFormat { constructor(l) { this.l = loc(l); } format(v, u) { const n = Math.abs(v); u = String(u).replace(/s$/, ''); return this.l.tr ? `${n} ${{ second: 'saniye', minute: 'dakika', hour: 'saat', day: 'gün', week: 'hafta', month: 'ay', quarter: 'çeyrek', year: 'yıl' }[u] || u} ${v < 0 ? 'önce' : 'sonra'}` : v < 0 ? `${n} ${u}${n === 1 ? '' : 's'} ago` : `in ${n} ${u}${n === 1 ? '' : 's'}`; } }
  class ListFormat { constructor(l, o = {}) { this.l = loc(l); this.o = o; } format(a) { a = [...a]; return a.length < 2 ? a.join('') : a.slice(0, -1).join(', ') + (this.l.tr ? (this.o.type === 'disjunction' ? ' veya ' : ' ve ') : this.o.type === 'disjunction' ? ' or ' : ' and ') + a[a.length - 1]; } }
  if (typeof G.Intl === 'undefined') {
    Object.defineProperty(G, 'Intl', { value: { NumberFormat, DateTimeFormat, Collator, PluralRules, RelativeTimeFormat, ListFormat, getCanonicalLocales: (l) => [].concat(l || []) }, writable: true, configurable: true });
    const put = (o, k, f) => Object.defineProperty(o, k, { value: f, writable: true, configurable: true });
    put(Number.prototype, 'toLocaleString', function (l, o) { return new NumberFormat(l, o).format(this); });
    put(Date.prototype, 'toLocaleDateString', function (l, o) { return new DateTimeFormat(l, o).format(this); });
    put(Date.prototype, 'toLocaleTimeString', function (l, o) { return new DateTimeFormat(l, o || { hour: '2-digit', minute: '2-digit', second: '2-digit' }).format(this); });
    put(Date.prototype, 'toLocaleString', function (l, o) { return new DateTimeFormat(l, o || { day: '2-digit', month: '2-digit', year: 'numeric', hour: '2-digit', minute: '2-digit', second: '2-digit' }).format(this); });
    put(String.prototype, 'localeCompare', function (b, l, o) { return compare(String(this), String(b), o); });
  }

  // ---- modüller: import() ve import.meta.resolve ----
  let im = 0; const I = new Map();
  Object.defineProperty(G, '$kizilAl', { value: (b, s) => new Promise((ok, no) => { I.set(++im, [ok, no]); N.bring(im, b, String(s)); }) });
  Object.defineProperty(G, '$kizilCoz', { value: (at) => (s) => { const u = N.locate(String(s), at); if (u === null) throw new TypeError(`Modül adresi çözülemedi: ${s}`); return u; } });

  // ---- Rust'ın çağırdığı kapılar ----
  const mouse = (t, o) => new (/^pointer/.test(t) ? PointerEvent : MouseEvent)(t, { bubbles: true, cancelable: true, view: G, ...o });
  return (op, a, b, c, d) => {
    if (op === 'brought') { const p = I.get(a); I.delete(a); if (!p) return; if (b) b.then(() => p[0](c), p[1]); else p[1](c instanceof Error ? c : new TypeError(String(c))); return; }
    if (op === 'await') { a.then(null, report); return; }
    if (op === 'timer') { const t = T.get(a); if (!t) return; if (!t.rep) T.delete(a); try { t.f.apply(G, t.a); } catch (e) { report(e); } return; }
    if (op === 'script') { cur = a < 0 ? null : wrap(a); return; }
    if (op === 'loaded') { const e = wrap(a); if (e) dispatch(e, new Event(b)); return; }
    if (op === 'ready') { state = 'interactive'; dispatch(document, new Event('readystatechange')); dispatch(document, new Event('DOMContentLoaded', { bubbles: true })); return; }
    if (op === 'load') { state = 'complete'; dispatch(document, new Event('readystatechange')); dispatch(G, new Event('load')); dispatch(G, new Event('pageshow')); return; }
    if (op === 'fetch') { const f = F.get(a); F.delete(a); if (f) try { f(b, c[0], c[1], d); } catch (e) { report(e); } return; }
    if (op === 'mouse') { const e = wrap(a), o = { clientX: b[0], clientY: b[1], x: b[0], y: b[1], pageX: b[0], pageY: b[1] + N.scroll()[0], button: b[2], ctrlKey: !!b[3] }; if (!e) return true; let ok = true; for (const t of c) { const v = mouse(t, o); v.isTrusted = true; ok = dispatch(e, v); } return ok; }
    if (op === 'hover') { const o = a < 0 ? null : wrap(a), e = b < 0 ? null : wrap(b); if (o) { dispatch(o, mouse('mouseout', { relatedTarget: e })); for (let x = o; x instanceof Element && !(e && x.contains(e)); x = x.parentNode) call(x, Object.assign(new MouseEvent('mouseleave'), { target: x }), null); } if (e) { dispatch(e, mouse('mouseover', { relatedTarget: o })); for (let x = e; x instanceof Element && !(o && x.contains(o)); x = x.parentNode) call(x, Object.assign(new MouseEvent('mouseenter'), { target: x }), null); } return; }
    if (op === 'key') { const e = document.$a && document.$a.isConnected ? document.$a : document.body; if (!e) return true; const v = new KeyboardEvent(b, { bubbles: true, cancelable: true, key: c, code: c.length === 1 ? 'Key' + c.toUpperCase() : c, keyCode: d, which: d }); v.isTrusted = true; return dispatch(e, v); }
    if (op === 'input') { const e = wrap(a); if (e) { const v = new (b === 'input' ? InputEvent : Event)(b, { bubbles: true }); if (b === 'click') v.composed = true; v.isTrusted = true; dispatch(e, v); } return; }
    if (op === 'focus') { const o = document.$a, e = a < 0 ? null : wrap(a); if (o === e) return; document.$a = e; if (o) { dispatch(o, new FocusEvent('blur')); dispatch(o, new FocusEvent('focusout', { bubbles: true })); } if (e) { dispatch(e, new FocusEvent('focus')); dispatch(e, new FocusEvent('focusin', { bubbles: true })); } return; }
    if (op === 'submit') return dispatch(wrap(a), new SubmitEvent('submit', { bubbles: true, cancelable: true, submitter: b < 0 ? null : wrap(b) }));
    if (a === '$bak') return looks();
    if (op === 'win') { const v = new Event(a); dispatch(a === 'scroll' ? document : G, a === 'scroll' ? new Event('scroll', { bubbles: true }) : v); looks(); return; }
    if (op === 'roll') { dispatch(wrap(a), new Event('scroll')); looks(); return; }
    if (op === 'hash') { dispatch(G, new HashChangeEvent('hashchange', { oldURL: a, newURL: b })); return; }
    if (op === 'pop') { hstate = states.get(N.url()) ?? null; dispatch(G, new PopStateEvent('popstate', { state: hstate })); return; }
  };
})
