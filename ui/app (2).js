'use strict';
/* ============================================================
   ودجات النظام — منطق الواجهة
   يعمل داخل Tauri (عبر window.__TAURI__) أو في المتصفح (بيانات تجريبية)
   ============================================================ */

const T = window.__TAURI__;
const HAS_TAURI = !!(T && T.core && typeof T.core.invoke === 'function');
const P = new URLSearchParams(location.search);
const WID = P.get('w');
const IS_PANEL = P.get('panel') === '1';
const FORCE_DEMO = P.get('demo') === '1';
const DEMO = !HAS_TAURI || FORCE_DEMO;

/* ---------------- تعريف الودجات ---------------- */
const DEFS = {
  clock: { name: 'الساعة والتاريخ', w: 300, h: 152 },
  cpu:   { name: 'المعالج',         w: 288, h: 162 },
  gpu:   { name: 'كارت الشاشة',      w: 288, h: 162 },
  ram:   { name: 'الذاكرة',          w: 288, h: 162 },
  disk:  { name: 'الأقراص',          w: 320, h: 200 },
  net:   { name: 'الشبكة',           w: 300, h: 176 },
  temp:  { name: 'حرارة المعالج',    w: 288, h: 162 }
};
const ORDER_DEFAULT = ['clock', 'cpu', 'gpu', 'ram', 'disk', 'net', 'temp'];

const ICONS = {
  clock: '<circle cx="12" cy="12" r="8.4"/><path d="M12 7.6v4.6l3 1.9"/>',
  cpu:   '<rect x="6.5" y="6.5" width="11" height="11" rx="2.2"/><rect x="10" y="10" width="4" height="4" rx="1"/><path d="M9.5 3.2v3M14.5 3.2v3M9.5 17.8v3M14.5 17.8v3M3.2 9.5h3M3.2 14.5h3M17.8 9.5h3M17.8 14.5h3"/>',
  gpu:   '<rect x="3" y="7" width="18" height="10" rx="2.2"/><circle cx="9" cy="12" r="2.6"/><path d="M14.5 10h3.5M14.5 12.6h3.5M14.5 15.2h2.4"/>',
  ram:   '<rect x="2.6" y="7.4" width="18.8" height="9.2" rx="1.8"/><path d="M6.6 16.6v2.2M11 16.6v2.2M15.4 16.6v2.2M7 10.4v3.2M11 10.4v3.2M15 10.4v3.2"/>',
  disk:  '<ellipse cx="12" cy="7.2" rx="7.4" ry="3"/><path d="M4.6 7.2v9.6c0 1.7 3.3 3 7.4 3s7.4-1.3 7.4-3V7.2"/><path d="M4.6 12c0 1.7 3.3 3 7.4 3s7.4-1.3 7.4-3"/>',
  net:   '<path d="M3.4 14.6a12.4 12.4 0 0 1 17.2 0M6.6 17.6a7.8 7.8 0 0 1 10.8 0"/><circle cx="12" cy="20" r="1.1"/>',
  temp:  '<path d="M14 14.3V5.4a2 2 0 1 0-4 0v8.9a4 4 0 1 0 4 0z"/><path d="M12 9v6"/>'
};
function icon(id, size) {
  const s = size || 14;
  return '<svg width="' + s + '" height="' + s + '" viewBox="0 0 24 24" fill="none" stroke="currentColor" ' +
    'stroke-width="1.6" stroke-linecap="round" stroke-linejoin="round">' + (ICONS[id] || '') + '</svg>';
}

/* ---------------- التخطيط ---------------- */
function defaultLayout() {
  return {
    order: ORDER_DEFAULT.slice(),
    visible: { clock: true, cpu: true, gpu: true, ram: true, disk: true, net: true, temp: true },
    opacity: 1, effects: true, autoUpdate: true
  };
}
function readLocal() {
  try { const l = JSON.parse(localStorage.getItem('layout') || 'null'); if (l && l.order) return l; } catch (e) { }
  return null;
}

const api = {
  async getLayout() {
    if (HAS_TAURI) { try { const l = await T.core.invoke('get_layout'); if (l && l.order) return l; } catch (e) { } }
    return readLocal() || defaultLayout();
  },
  async saveLayout(l) {
    try { localStorage.setItem('layout', JSON.stringify(l)); } catch (e) { }
    if (HAS_TAURI) { try { await T.core.invoke('save_layout', { layout: l }); } catch (e) { } }
  },
  async stats() {
    if (!DEMO) { try { return await T.core.invoke('get_stats'); } catch (e) { console.error(e); } }
    return demoStats();
  },
  async setVisible(id, v) { if (HAS_TAURI) { try { await T.core.invoke('set_widget_visible', { id: id, visible: v }); } catch (e) { } } },
  async startDrag() { if (HAS_TAURI) { try { await T.window.getCurrentWindow().startDragging(); } catch (e) { } } },
  async hideSelf() { if (HAS_TAURI) { try { await T.window.getCurrentWindow().hide(); } catch (e) { } } },
  async openPanel() { if (HAS_TAURI) { try { await T.core.invoke('open_panel'); } catch (e) { } } },
  async quit() { if (HAS_TAURI) { try { await T.core.invoke('quit_app'); } catch (e) { } } },
  async version() { if (HAS_TAURI) { try { return await T.core.invoke('app_version'); } catch (e) { } } return '1.0.1'; },
  async checkUpdates() {
    if (HAS_TAURI) { try { return await T.core.invoke('check_updates'); } catch (e) { return { state: 'error', message: String(e) }; } }
    return { state: 'demo' };
  },
  async installUpdate() { if (HAS_TAURI) { try { return await T.core.invoke('install_update'); } catch (e) { return { state: 'error', message: String(e) }; } } return { state: 'demo' }; },
  async openRepo() { if (HAS_TAURI) { try { await T.core.invoke('open_repo'); } catch (e) { } } }
};

/* ---------------- بيانات تجريبية (للمعاينة فقط) ---------------- */
const demo = { t: 0, cpu: [], gpu: [], net: [], ram: [], seeded: false };
function seedDemo() {
  if (demo.seeded) return;
  demo.seeded = true;
  for (let i = 0; i < 42; i++) {
    demo.t += 1; const t = demo.t;
    demo.cpu.push(Math.max(4, Math.min(96, 26 + 15 * Math.sin(t / 6.5) + 7 * Math.sin(t / 2.1) + Math.random() * 7)));
    demo.gpu.push(Math.max(0, Math.min(99, 14 + 26 * Math.max(0, Math.sin(t / 8.5 + 1)) + Math.random() * 8)));
    demo.net.push(1.9e6 + 1.5e6 * Math.sin(t / 5) + Math.random() * 4.5e5);
  }
}
function demoStats() {
  seedDemo();
  demo.t += 1;
  const t = demo.t;
  const cpu = Math.max(2, Math.min(97, 21 + 13 * Math.sin(t / 6.5) + 7 * Math.sin(t / 2.1) + Math.random() * 5));
  const gpu = Math.max(0, Math.min(99, 12 + 26 * Math.max(0, Math.sin(t / 8.5 + 1)) + Math.random() * 6));
  const netDown = 1.9e6 + 1.4e6 * Math.sin(t / 5) + Math.random() * 4e5;
  const netUp = 2.6e5 + 1.7e5 * Math.sin(t / 7 + 2) + Math.random() * 8e4;
  const ramUsed = 9.1 + 0.7 * Math.sin(t / 11);
  demo.cpu.push(cpu); if (demo.cpu.length > 60) demo.cpu.shift();
  demo.gpu.push(gpu); if (demo.gpu.length > 60) demo.gpu.shift();
  demo.net.push(netDown); if (demo.net.length > 60) demo.net.shift();
  return {
    cpu: { usage: cpu, cores: 12, threads: 24, name: 'AMD Ryzen 9 7900X' },
    gpu: { usage: gpu, name: 'NVIDIA GeForce RTX 4070', available: true },
    ram: { used: ramUsed * 1024 * 1024 * 1024, total: 15.9 * 1024 * 1024 * 1024 },
    disks: [
      { name: 'C:', used: 168.4e9, total: 476.9e9 },
      { name: 'D:', used: 620.1e9, total: 931.5e9 }
    ],
    net: { down: netDown, up: netUp },
    temp: { available: true, value: 47 + 4 * Math.sin(t / 9) },
    cpuHistory: demo.cpu.slice(), gpuHistory: demo.gpu.slice(), netHistory: demo.net.slice()
  };
}

/* ---------------- أدوات رسم ---------------- */
const RING_R = 38, RING_C = 2 * Math.PI * RING_R;
function ringSVG(id, pct) {
  const off = RING_C * (1 - Math.max(0, Math.min(100, pct)) / 100);
  return '<svg class="gauge" viewBox="0 0 100 100">' +
    '<defs><linearGradient id="g-' + id + '" x1="0" y1="0" x2="1" y2="1">' +
    '<stop offset="0" stop-color="#f3dfae"/><stop offset="1" stop-color="#c9a15c"/></linearGradient></defs>' +
    '<circle class="track" cx="50" cy="50" r="' + RING_R + '"/>' +
    '<circle class="val" id="' + id + '-ring" cx="50" cy="50" r="' + RING_R + '" stroke="url(#g-' + id + ')" ' +
    'stroke-dasharray="' + RING_C.toFixed(1) + '" stroke-dashoffset="' + RING_C.toFixed(1) + '" transform="rotate(-90 50 50)"/>' +
    '<text class="gaugeTxt" x="50" y="50" text-anchor="middle" dominant-baseline="central" id="' + id + '-ring-txt">0</text>' +
    '<text class="gaugeSub" x="50" y="66" text-anchor="middle" id="' + id + '-ring-sub">%</text>' +
    '</svg>';
}
function setRing(root, id, pct, label) {
  const c = root.querySelector('#' + id + '-ring');
  if (!c) return;
  const off = RING_C * (1 - Math.max(0, Math.min(100, pct)) / 100);
  c.setAttribute('stroke-dashoffset', off.toFixed(1));
  const t = root.querySelector('#' + id + '-ring-txt');
  if (t) t.textContent = label != null ? label : Math.round(pct);
}
function sparkSVG(id) {
  return '<svg class="spark" id="' + id + '-spark" viewBox="0 0 120 32" preserveAspectRatio="none">' +
    '<defs><linearGradient id="gs-' + id + '" x1="0" y1="0" x2="1" y2="0">' +
    '<stop offset="0" stop-color="#c9a15c"/><stop offset="1" stop-color="#f3dfae"/></linearGradient>' +
    '<linearGradient id="ga-' + id + '" x1="0" y1="0" x2="0" y2="1">' +
    '<stop offset="0" stop-color="rgba(216,184,119,.30)"/><stop offset="1" stop-color="rgba(216,184,119,0)"/></linearGradient></defs>' +
    '<path class="area" id="' + id + '-area" d=""/>' +
    '<path class="line" id="' + id + '-line" d="" stroke="url(#gs-' + id + ')"/></svg>';
}
function setSpark(root, id, vals, max) {
  const line = root.querySelector('#' + id + '-line');
  const area = root.querySelector('#' + id + '-area');
  if (!line || !vals || vals.length < 2) return;
  const W = 120, H = 32, m = Math.max(1, max || Math.max.apply(null, vals));
  const step = W / (vals.length - 1);
  let d = '';
  for (let i = 0; i < vals.length; i++) {
    const x = (i * step).toFixed(1);
    const y = (H - 3 - (Math.min(vals[i], m) / m) * (H - 8)).toFixed(1);
    d += (i ? 'L' : 'M') + x + ',' + y;
  }
  line.setAttribute('d', d);
  if (area) area.setAttribute('d', d + 'L' + W + ',' + H + 'L0,' + H + 'Z');
}

/* ---------------- التنسيق ---------------- */
const nf1 = new Intl.NumberFormat('en-US', { minimumFractionDigits: 1, maximumFractionDigits: 1 });
const nf0 = new Intl.NumberFormat('en-US', { maximumFractionDigits: 0 });
function gb(bytes) { return nf1.format(bytes / 1073741824); }
function gb0(bytes) { return nf0.format(bytes / 1073741824); }
function speed(bps) {
  if (bps >= 1048576) return nf1.format(bps / 1048576) + ' م.ب/ث';
  if (bps >= 1024) return nf0.format(bps / 1024) + ' ك.ب/ث';
  return nf0.format(bps) + ' ب/ث';
}

/* ---------------- بناء الودجات ---------------- */
function head(name, badge) {
  return '<div class="head"><span class="dot"></span><span class="name">' + name + '</span>' +
    (badge ? '<span class="badge">' + badge + '</span>' : '') +
    '<div class="tools">' +
    '<div class="tool" data-act="panel" title="لوحة التحكم">&#8942;</div>' +
    '<div class="tool" data-act="hide" title="إخفاء الودجة">&#10005;</div>' +
    '</div></div>';
}

const BUILD = {
  clock: function () {
    return '<div class="card clock"><div class="sheen"></div>' + head('الساعة والتاريخ', '') +
      '<div class="clock-time" id="ct">--:--:--</div>' +
      '<div class="clock-date" id="cd">—</div>' +
      '<div class="clock-hijri" id="ch">—</div>' +
      '<div class="clock-sec"><i id="cs"></i></div></div>';
  },
  cpu: function () {
    return '<div class="card"><div class="sheen"></div>' + head('المعالج', '<span id="cpu-badge">—</span>') +
      '<div class="metric">' + ringSVG('cpu', 0) +
      '<div class="side"><div class="sub" id="cpu-name">—</div>' + sparkSVG('cpu') + '</div></div></div>';
  },
  gpu: function () {
    return '<div class="card"><div class="sheen"></div>' + head('كارت الشاشة', '') +
      '<div class="metric">' + ringSVG('gpu', 0) +
      '<div class="side"><div class="sub" id="gpu-name">—</div>' + sparkSVG('gpu') + '</div></div></div>';
  },
  ram: function () {
    return '<div class="card"><div class="sheen"></div>' + head('الذاكرة', '') +
      '<div class="metric">' + ringSVG('ram', 0) +
      '<div class="side"><div class="sub" id="ram-used">—</div>' +
      '<div class="bar"><i id="ram-bar"></i></div>' +
      '<div class="sub" id="ram-total">—</div></div></div></div>';
  },
  disk: function () {
    return '<div class="card"><div class="sheen"></div>' + head('الأقراص', '') +
      '<div class="disk-list" id="disk-list"></div></div>';
  },
  net: function () {
    return '<div class="card"><div class="sheen"></div>' + head('الشبكة', '') +
      '<div class="net-row"><span class="arrow">&#8595;</span><span class="nl">تنزيل</span>' +
      '<span class="nv" id="net-down">—</span></div>' +
      '<div class="net-row"><span class="arrow">&#8593;</span><span class="nl">رفع</span>' +
      '<span class="nv" id="net-up">—</span></div>' +
      sparkSVG('net') + '</div>';
  },
  temp: function () {
    return '<div class="card"><div class="sheen"></div>' + head('حرارة المعالج', '') +
      '<div class="metric">' + ringSVG('temp', 0) +
      '<div class="side"><div class="sub" id="temp-state">—</div>' +
      '<div class="sub" id="temp-note">—</div></div></div></div>';
  }
};

const UPDATE = {
  clock: function (root) {
    const now = new Date();
    const p2 = function (n) { return String(n).padStart(2, '0'); };
    const ct = root.querySelector('#ct');
    if (ct) ct.textContent = p2(now.getHours()) + ':' + p2(now.getMinutes()) + ':' + p2(now.getSeconds());
    const cd = root.querySelector('#cd');
    if (cd) {
      try {
        cd.textContent = new Intl.DateTimeFormat('ar-EG-u-nu-latn', {
          weekday: 'long', day: 'numeric', month: 'long', year: 'numeric'
        }).format(now);
      } catch (e) { cd.textContent = now.toDateString(); }
    }
    const ch = root.querySelector('#ch');
    if (ch) {
      try {
        ch.textContent = new Intl.DateTimeFormat('ar-EG-u-ca-islamic-umalqura-nu-latn', {
          day: 'numeric', month: 'long', year: 'numeric'
        }).format(now) + ' هـ';
      } catch (e) { ch.textContent = ''; }
    }
    const cs = root.querySelector('#cs');
    if (cs) cs.style.width = ((now.getSeconds() / 60) * 100).toFixed(2) + '%';
  },
  cpu: function (root, d) {
    setRing(root, 'cpu', d.cpu.usage);
    const n = root.querySelector('#cpu-name');
    if (n) n.textContent = d.cpu.name || 'المعالج';
    const b = root.querySelector('#cpu-badge');
    if (b) b.textContent = (d.cpu.threads || d.cpu.cores || 0) + ' مسار';
    setSpark(root, 'cpu', d.cpuHistory || [], 100);
  },
  gpu: function (root, d) {
    if (!d.gpu || d.gpu.available === false) {
      setRing(root, 'gpu', 0, '—');
      const n = root.querySelector('#gpu-name');
      if (n) n.textContent = 'غير متاح على هذا الجهاز';
      return;
    }
    setRing(root, 'gpu', d.gpu.usage);
    const n = root.querySelector('#gpu-name');
    if (n) n.textContent = d.gpu.name || 'كارت الشاشة';
    setSpark(root, 'gpu', d.gpuHistory || [], 100);
  },
  ram: function (root, d) {
    const pct = d.ram.total ? (d.ram.used / d.ram.total) * 100 : 0;
    setRing(root, 'ram', pct);
    const u = root.querySelector('#ram-used');
    if (u) u.textContent = 'المستخدم ' + gb(d.ram.used) + ' جيجابايت';
    const t = root.querySelector('#ram-total');
    if (t) t.textContent = 'الإجمالي ' + gb(d.ram.total) + ' جيجابايت';
    const b = root.querySelector('#ram-bar');
    if (b) b.style.width = pct.toFixed(1) + '%';
  },
  disk: function (root, d) {
    const list = root.querySelector('#disk-list');
    if (!list) return;
    const disks = (d.disks || []).slice(0, 3);
    if (!disks.length) { list.innerHTML = '<div class="na">لا توجد أقراص متاحة</div>'; return; }
    const sig = disks.map(function (x) { return x.name; }).join('|');
    if (list.dataset.sig !== sig) {
      list.dataset.sig = sig;
      list.innerHTML = disks.map(function (x, i) {
        return '<div class="disk-row"><div class="disk-top"><span class="dn">' + x.name +
          '</span><span class="dv" id="dk' + i + '-t">—</span></div>' +
          '<div class="bar"><i id="dk' + i + '-b"></i></div></div>';
      }).join('');
    }
    disks.forEach(function (x, i) {
      const pct = x.total ? (x.used / x.total) * 100 : 0;
      const t = list.querySelector('#dk' + i + '-t');
      if (t) t.textContent = gb0(x.used) + ' من ' + gb0(x.total) + ' جيجابايت';
      const b = list.querySelector('#dk' + i + '-b');
      if (b) b.style.width = pct.toFixed(1) + '%';
    });
  },
  net: function (root, d) {
    const dn = root.querySelector('#net-down');
    if (dn) dn.textContent = speed(d.net.down || 0);
    const up = root.querySelector('#net-up');
    if (up) up.textContent = speed(d.net.up || 0);
    const hist = d.netHistory || [];
    setSpark(root, 'net', hist, Math.max(1, Math.max.apply(null, hist.concat([1]))));
  },
  temp: function (root, d) {
    if (!d.temp || d.temp.available === false) {
      setRing(root, 'temp', 0, '—');
      const s = root.querySelector('#temp-state');
      if (s) s.textContent = 'غير متاح';
      const n = root.querySelector('#temp-note');
      if (n) n.textContent = 'هذه اللوحة لا توفّر حساس حرارة مقروءًا';
      return;
    }
    setRing(root, 'temp', d.temp.value, Math.round(d.temp.value));
    const sub = root.querySelector('#temp-ring-sub');
    if (sub) sub.textContent = '°';
    const s = root.querySelector('#temp-state');
    if (s) s.textContent = d.temp.value < 55 ? 'الحرارة طبيعية' : (d.temp.value < 75 ? 'الحرارة مرتفعة قليلًا' : 'الحرارة مرتفعة');
    const n = root.querySelector('#temp-note');
    if (n) n.textContent = 'درجة حرارة المعالج';
  }
};

/* ---------------- تشغيل ودجة ---------------- */
async function bootWidget(id) {
  const def = DEFS[id];
  const root = document.getElementById('root');
  if (!def) { root.innerHTML = '<div class="na">ودجة غير معروفة</div>'; return; }
  root.innerHTML = BUILD[id]();
  const card = root.querySelector('.card');

  const L = await api.getLayout();
  applyLook(card, L);
  if (HAS_TAURI) {
    try { T.event.listen('layout-changed', async function () { applyLook(card, await api.getLayout()); }); } catch (e) { }
  }

  root.addEventListener('mousedown', function (e) {
    if (e.button !== 0) return;
    if (e.target.closest('.tool')) return;
    api.startDrag();
  });
  root.addEventListener('contextmenu', function (e) { e.preventDefault(); api.openPanel(); });
  root.addEventListener('click', function (e) {
    const t = e.target.closest('.tool');
    if (!t) return;
    e.stopPropagation();
    if (t.dataset.act === 'panel') api.openPanel();
    if (t.dataset.act === 'hide') { api.setVisible(id, false); api.hideSelf(); }
  });

  if (id === 'clock') {
    const tickClock = function () { UPDATE.clock(root); };
    tickClock();
    setInterval(tickClock, 250);
    return;
  }
  const loop = async function () {
    let d = null;
    try { d = await api.stats(); } catch (e) { }
    if (d && UPDATE[id]) { try { UPDATE[id](root, d); } catch (e) { console.error(e); } }
  };
  loop();
  setInterval(loop, 1000);
}

function applyLook(card, L) {
  const op = typeof L.opacity === 'number' ? L.opacity : 1;
  if (card) {
    card.style.background = 'linear-gradient(158deg, rgba(27,29,36,' + (0.90 * op).toFixed(3) +
      '), rgba(12,13,17,' + (0.95 * op).toFixed(3) + '))';
  }
  if (L.effects === false) document.body.classList.add('no-fx');
}

/* ---------------- لوحة التحكم ---------------- */
let PL = null;
async function bootPanel() {
  document.body.classList.add('panel-body');
  PL = await api.getLayout();
  if (!PL.order || !PL.order.length) PL = defaultLayout();
  const ver = await api.version();
  renderPanel(ver);
  const headEl = document.querySelector('.p-head');
  if (headEl) headEl.addEventListener('mousedown', function (e) {
    if (e.target.closest('.p-x')) return;
    api.startDrag();
  });
}

function rowsHTML() {
  return PL.order.map(function (id) {
    const d = DEFS[id]; if (!d) return '';
    const on = PL.visible[id] !== false;
    return '<div class="row' + (on ? '' : ' off') + '">' +
      '<div class="ico">' + icon(id, 13) + '</div>' +
      '<div class="nm">' + d.name + '</div>' +
      '<div class="sz" dir="ltr">' + d.w + '×' + d.h + '</div>' +
      '<div class="arr"><button data-move="' + id + '" data-dir="-1" title="تحريك للأعلى">&#9650;</button>' +
      '<button data-move="' + id + '" data-dir="1" title="تحريك للأسفل">&#9660;</button></div>' +
      '<div class="sw' + (on ? ' on' : '') + '" data-toggle="' + id + '"></div>' +
      '</div>';
  }).join('');
}

function chipsHTML() {
  const hidden = PL.order.filter(function (id) { return PL.visible[id] === false; });
  if (!hidden.length) return '';
  return hidden.map(function (id) {
    return '<div class="chip" data-add="' + id + '"><span class="pl">+</span>' + DEFS[id].name + '</div>';
  }).join('');
}

function renderPanel(ver) {
  const root = document.getElementById('root');
  root.innerHTML =
    '<div class="panel">' +
    '<div class="p-head">' +
    '<div class="p-logo">' + icon('cpu', 16) + '</div>' +
    '<div><div class="p-title">Medo Widgets</div><div class="p-sub">تحكّم كامل فيما يظهر على سطح المكتب</div></div>' +
    '<div class="p-x" id="p-close" title="إخفاء اللوحة">&#10005;</div>' +
    '</div>' +
    '<div class="p-body">' +
    '<div class="sect"><div class="sect-h">الودجات</div>' + rowsHTML() +
    (chipsHTML() ? '<div class="chips" style="margin-top:9px">' + chipsHTML() + '</div>' : '') + '</div>' +
    '<div class="sect"><div class="sect-h">المظهر</div>' +
    '<div class="ctrl" style="flex-direction:column;align-items:stretch">' +
    '<div style="display:flex;align-items:center;gap:8px"><span class="lbl">شفافية الخلفية</span>' +
    '<span class="val" id="op-val">' + Math.round((1 - (PL.opacity == null ? 1 : PL.opacity)) * 100) + '%</span>' +
    '<span class="lbl" style="margin-inline-start:auto">تأثيرات الحركة</span>' +
    '<div class="sw' + (PL.effects === false ? '' : ' on') + '" id="fx"></div></div>' +
    '<input type="range" id="op" min="0" max="70" step="5" value="' +
    Math.round((1 - (PL.opacity == null ? 1 : PL.opacity)) * 100) + '">' +
    '</div>' +
    '</div>' +
    '<div class="sect"><div class="sect-h">التحديثات</div>' +
    '<div class="ctrl"><span class="lbl">التحديث التلقائي</span>' +
    '<div class="sw' + (PL.autoUpdate === false ? '' : ' on') + '" id="au"></div></div>' +
    '<button class="btn" id="chk">التحقق من وجود تحديث</button>' +
    '<div class="stat" id="upd-stat">الإصدار الحالي ' + ver + '</div>' +
    '</div>' +
    '</div>' +
    '<div class="p-foot"><span class="ver">الإصدار ' + ver + '</span>' +
    '<button class="link" id="repo">صفحة الإصدارات</button>' +
    '<div class="foot-btns"><button id="hideall">إخفاء الكل</button><button id="quit">إنهاء</button></div>' +
    '</div>' +
    '</div>';
  bindPanel();
}

function bindPanel() {
  const root = document.getElementById('root');
  root.querySelector('#p-close').addEventListener('click', function () { api.hideSelf(); });
  bindRows();
  bindChips();

  const op = root.querySelector('#op');
  if (op) op.addEventListener('input', function () {
    const v = parseInt(op.value, 10);
    root.querySelector('#op-val').textContent = v + '%';
    PL.opacity = 1 - v / 100;
    api.saveLayout(PL);
  });

  const fx = root.querySelector('#fx');
  if (fx) fx.addEventListener('click', async function () {
    const on = !fx.classList.contains('on');
    fx.classList.toggle('on', on);
    PL.effects = on;
    await api.saveLayout(PL);
  });

  const au = root.querySelector('#au');
  if (au) au.addEventListener('click', async function () {
    const on = !au.classList.contains('on');
    au.classList.toggle('on', on);
    PL.autoUpdate = on;
    await api.saveLayout(PL);
  });

  const chk = root.querySelector('#chk');
  if (chk) chk.addEventListener('click', async function () {
    const st = root.querySelector('#upd-stat');
    st.className = 'stat';
    st.textContent = 'جارٍ التحقق من الإصدارات…';
    const r = await api.checkUpdates();
    if (r && r.state === 'uptodate') { st.className = 'stat ok'; st.textContent = 'أنت على أحدث إصدار.'; }
    else if (r && r.state === 'available') {
      st.className = 'stat ok';
      st.textContent = 'يتوفّر إصدار ' + r.version + '. جارٍ التنزيل…';
      const i = await api.installUpdate();
      if (i && i.state === 'error') { st.className = 'stat err'; st.textContent = 'تعذّر التثبيت: ' + i.message; }
      else if (i && i.state === 'installed') { st.textContent = 'تم التثبيت. سيعمل الإصدار الجديد بعد إعادة التشغيل.'; }
    }
    else if (r && r.state === 'demo') { st.className = 'stat'; st.textContent = 'وضع المعاينة: التحقق يعمل داخل البرنامج فقط.'; }
    else { st.className = 'stat err'; st.textContent = 'تعذّر التحقق: ' + ((r && r.message) || 'خطأ غير معروف'); }
  });

  const repo = root.querySelector('#repo');
  if (repo) repo.addEventListener('click', function () { api.openRepo(); });

  const hideall = root.querySelector('#hideall');
  if (hideall) hideall.addEventListener('click', async function () {
    for (const id of PL.order) { PL.visible[id] = false; await api.setVisible(id, false); }
    await api.saveLayout(PL);
    const verTxt = (root.querySelector('.p-foot .ver') || {}).textContent || 'الإصدار 1.0.0';
    renderPanel(verTxt.replace('الإصدار ', ''));
  });

  const quit = root.querySelector('#quit');
  if (quit) quit.addEventListener('click', function () { api.quit(); });
}

function rebindList() {
  const sect = document.querySelectorAll('.sect')[0];
  const box = document.querySelector('.p-body');
  const y = box ? box.scrollTop : 0;
  if (sect) sect.innerHTML = '<div class="sect-h">الودجات</div>' + rowsHTML();
  bindRows();
  if (box) box.scrollTop = y;
}

function bindRows() {
  document.querySelectorAll('[data-toggle]').forEach(function (el) {
    el.addEventListener('click', async function () {
      const id = el.dataset.toggle;
      const on = !el.classList.contains('on');
      el.classList.toggle('on', on);
      PL.visible[id] = on;
      const row = el.closest('.row');
      if (row) row.classList.toggle('off', !on);
      refreshChips();
      await api.setVisible(id, on);
      await api.saveLayout(PL);
    });
  });
  document.querySelectorAll('[data-move]').forEach(function (el) {
    el.addEventListener('click', async function () {
      const id = el.dataset.move, dir = parseInt(el.dataset.dir, 10);
      const i = PL.order.indexOf(id), j = i + dir;
      if (i < 0 || j < 0 || j >= PL.order.length) return;
      PL.order.splice(i, 1); PL.order.splice(j, 0, id);
      await api.saveLayout(PL);
      rebindList();
    });
  });
}

function bindChips() {
  document.querySelectorAll('[data-add]').forEach(function (el) {
    el.addEventListener('click', async function () {
      PL.visible[el.dataset.add] = true;
      await api.setVisible(el.dataset.add, true);
      await api.saveLayout(PL);
      rebindList();
      refreshChips();
    });
  });
}

function refreshChips() {
  const box = document.querySelector('.chips');
  const html = chipsHTML();
  if (box) {
    if (html) { box.innerHTML = html; box.style.display = ''; bindChips(); }
    else { box.innerHTML = ''; box.style.display = 'none'; }
    return;
  }
  if (html) {
    const sect = document.querySelectorAll('.sect')[0];
    if (sect) {
      const d = document.createElement('div');
      d.className = 'chips'; d.style.marginTop = '9px'; d.innerHTML = html;
      sect.appendChild(d); bindChips();
    }
  }
}

/* ---------------- الإقلاع ---------------- */
function boot() {
  if (IS_PANEL) { bootPanel(); return; }
  if (WID) { bootWidget(WID); return; }
  document.getElementById('root').innerHTML = '<div class="na">لا توجد ودجة محددة.</div>';
}
if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', boot);
else boot();
