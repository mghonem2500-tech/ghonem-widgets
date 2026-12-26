#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use sysinfo::{Disks, Networks, System};
use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};

mod tools;

const OWNER: &str = "mghonem2500-tech";
const REPO: &str = "ghonem-widgets";

/* ============================ الودجات ============================ */

fn widget_size(id: &str) -> (f64, f64) {
    match id {
        "clock" => (250.0, 300.0),
        "disk" => (320.0, 200.0),
        "net" => (300.0, 176.0),
        "calendar" => (300.0, 312.0),
        "slideshow" => (330.0, 240.0),
        "clean" => (312.0, 236.0),
        "ramclean" => (292.0, 196.0),
        _ => (288.0, 162.0),
    }
}

fn scale_for(size: &str) -> f64 {
    match size {
        "small" => 0.85,
        "large" => 1.18,
        _ => 1.0,
    }
}

fn widget_size_in(id: &str, layout: &Layout) -> (f64, f64) {
    let (w, h) = widget_size(id);
    let s = scale_for(layout.sizes.get(id).map(|x| x.as_str()).unwrap_or("medium"));
    ((w * s).round(), (h * s).round())
}

fn default_order() -> Vec<String> {
    [
        "clock", "cpu", "gpu", "ram", "disk", "net", "temp", "calendar", "slideshow", "clean",
        "ramclean",
    ]
        .iter()
        .map(|s| s.to_string())
        .collect()
}

fn is_widget(id: &str) -> bool {
    default_order().iter().any(|x| x == id)
}

/* ============================ التخطيط ============================ */

#[derive(Clone, Serialize, Deserialize)]
struct Layout {
    order: Vec<String>,
    visible: HashMap<String, bool>,
    #[serde(default)]
    positions: HashMap<String, [f64; 2]>,
    #[serde(default = "one")]
    opacity: f64,
    #[serde(default = "yes")]
    effects: bool,
    #[serde(default = "yes", rename = "autoUpdate")]
    auto_update: bool,
    #[serde(default = "skin_default", rename = "clockSkin")]
    clock_skin: String,
    #[serde(default)]
    sizes: HashMap<String, String>,
    #[serde(default, rename = "slideshowDir")]
    slideshow_dir: String,
    #[serde(default)]
    autostart: bool,
}

fn skin_default() -> String {
    "gold".to_string()
}

fn default_pictures_dir() -> String {
    std::env::var_os("USERPROFILE")
        .map(|p| {
            std::path::PathBuf::from(p)
                .join("Pictures")
                .to_string_lossy()
                .to_string()
        })
        .unwrap_or_default()
}

fn one() -> f64 {
    1.0
}
fn yes() -> bool {
    true
}

impl Default for Layout {
    fn default() -> Self {
        let mut visible = HashMap::new();
        for id in default_order() {
            visible.insert(id, true);
        }
        Layout {
            order: default_order(),
            visible,
            positions: HashMap::new(),
            opacity: 1.0,
            effects: true,
            auto_update: true,
            clock_skin: skin_default(),
            sizes: HashMap::new(),
            slideshow_dir: default_pictures_dir(),
            autostart: false,
        }
    }
}

/* ============================ الحالة ============================ */

struct AppState {
    layout: Mutex<Layout>,
    sampler: Mutex<Sampler>,
    last_save: Mutex<Instant>,
    config_path: PathBuf,
}

impl AppState {
    fn save(&self) {
        let l = self.layout.lock().unwrap().clone();
        if let Ok(txt) = serde_json::to_string_pretty(&l) {
            let _ = std::fs::write(&self.config_path, txt);
        }
    }
}

/* ============================ قراءة موارد الجهاز ============================ */

#[cfg(windows)]
mod pdh {
    use std::ffi::c_void;

    pub type HQuery = isize;
    pub type HCounter = isize;

    #[repr(C)]
    pub struct FmtValue {
        pub status: u32,
        pub _pad: u32,
        pub double_value: f64,
    }

    #[repr(C)]
    pub struct FmtItem {
        pub name: *mut u16,
        pub value: FmtValue,
    }

    pub const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
    pub const PDH_MORE_DATA: u32 = 0x8000_07D2;

    #[link(name = "pdh")]
    extern "system" {
        pub fn PdhOpenQueryW(src: *const u16, user: usize, q: *mut HQuery) -> u32;
        pub fn PdhCloseQuery(q: HQuery) -> u32;
        pub fn PdhAddEnglishCounterW(q: HQuery, path: *const u16, user: usize, c: *mut HCounter) -> u32;
        pub fn PdhCollectQueryData(q: HQuery) -> u32;
        pub fn PdhGetFormattedCounterArrayW(
            c: HCounter,
            fmt: u32,
            size: *mut u32,
            count: *mut u32,
            buf: *mut c_void,
        ) -> u32;
    }

    pub struct Query {
        q: HQuery,
        c: HCounter,
        ok: bool,
    }

    impl Query {
        pub fn open(path: &str) -> Query {
            unsafe {
                let mut q: HQuery = 0;
                if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                    return Query { q: 0, c: 0, ok: false };
                }
                let wide: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
                let mut c: HCounter = 0;
                if PdhAddEnglishCounterW(q, wide.as_ptr(), 0, &mut c) != 0 {
                    PdhCloseQuery(q);
                    return Query { q: 0, c: 0, ok: false };
                }
                let _ = PdhCollectQueryData(q);
                Query { q, c, ok: true }
            }
        }

        /// يرجع (المجموع، الأقصى) لكل النسخ المطابقة للمسار
        pub fn read(&mut self) -> Option<(f64, f64)> {
            if !self.ok {
                return None;
            }
            unsafe {
                if PdhCollectQueryData(self.q) != 0 {
                    return None;
                }
                let mut size: u32 = 0;
                let mut count: u32 = 0;
                let rc = PdhGetFormattedCounterArrayW(
                    self.c,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    std::ptr::null_mut(),
                );
                if rc != PDH_MORE_DATA || size == 0 || count == 0 {
                    return None;
                }
                let mut buf: Vec<u8> = vec![0u8; size as usize];
                let rc2 = PdhGetFormattedCounterArrayW(
                    self.c,
                    PDH_FMT_DOUBLE,
                    &mut size,
                    &mut count,
                    buf.as_mut_ptr() as *mut c_void,
                );
                if rc2 != 0 || count == 0 {
                    return None;
                }
                let items = std::slice::from_raw_parts(buf.as_ptr() as *const FmtItem, count as usize);
                let mut sum = 0.0f64;
                let mut max = f64::MIN;
                for it in items {
                    if it.value.status == 0 || it.value.status == 1 {
                        let v = it.value.double_value;
                        if v.is_finite() {
                            sum += v;
                            if v > max {
                                max = v;
                            }
                        }
                    }
                }
                if max == f64::MIN {
                    return None;
                }
                Some((sum, max))
            }
        }
    }

    impl Drop for Query {
        fn drop(&mut self) {
            if self.ok {
                unsafe {
                    PdhCloseQuery(self.q);
                }
            }
        }
    }
}

#[cfg(not(windows))]
mod pdh {
    pub struct Query {
        ok: bool,
    }
    impl Query {
        pub fn open(_path: &str) -> Query {
            Query { ok: false }
        }
        pub fn read(&mut self) -> Option<(f64, f64)> {
            None
        }
    }
}

struct Sampler {
    sys: System,
    disks: Disks,
    nets: Networks,
    last_net: Option<(Instant, u64, u64)>,
    last_disks: Instant,
    gpu: pdh::Query,
    temp: pdh::Query,
    cpu_hist: Vec<f64>,
    gpu_hist: Vec<f64>,
    net_hist: Vec<f64>,
    cached: Option<(Instant, serde_json::Value)>,
}

impl Sampler {
    fn new() -> Sampler {
        let mut sys = System::new_all();
        sys.refresh_cpu_usage();
        Sampler {
            sys,
            disks: Disks::new_with_refreshed_list(),
            nets: Networks::new_with_refreshed_list(),
            last_net: None,
            last_disks: Instant::now(),
            gpu: pdh::Query::open("\\GPU Engine(*)\\Utilization Percentage"),
            temp: pdh::Query::open("\\Thermal Zone Information(*)\\Temperature"),
            cpu_hist: Vec::new(),
            gpu_hist: Vec::new(),
            net_hist: Vec::new(),
            cached: None,
        }
    }

    fn sample(&mut self) -> serde_json::Value {
        if let Some((t, v)) = &self.cached {
            if t.elapsed() < Duration::from_millis(700) {
                return v.clone();
            }
        }

        self.sys.refresh_cpu_usage();
        self.sys.refresh_memory();

        let cpu = self.sys.global_cpu_usage() as f64;
        let cores = self.sys.cpus().len();
        let cpu_name = self
            .sys
            .cpus()
            .first()
            .map(|c| c.brand().trim().to_string())
            .unwrap_or_default();

        if self.last_disks.elapsed() > Duration::from_secs(15) {
            self.disks = Disks::new_with_refreshed_list();
            self.last_disks = Instant::now();
        }

        let mut disks = Vec::new();
        for d in self.disks.list() {
            let total = d.total_space();
            if total == 0 {
                continue;
            }
            let used = total.saturating_sub(d.available_space());
            let mp = d.mount_point().to_string_lossy().to_string();
            let name = {
                let n = d.name().to_string_lossy().to_string();
                if n.trim().is_empty() {
                    mp.trim_end_matches('\\').to_string()
                } else {
                    n
                }
            };
            disks.push(serde_json::json!({
                "name": name,
                "used": used as f64,
                "total": total as f64
            }));
        }

        self.nets.refresh(true);
        let mut rx: u64 = 0;
        let mut tx: u64 = 0;
        for (_name, data) in self.nets.iter() {
            rx += data.received();
            tx += data.transmitted();
        }
        let now = Instant::now();
        let (down, up) = match self.last_net {
            Some((t, prx, ptx)) => {
                let dt = now.duration_since(t).as_secs_f64().max(0.2);
                (
                    (rx.saturating_sub(prx)) as f64 / dt,
                    (tx.saturating_sub(ptx)) as f64 / dt,
                )
            }
            None => (0.0, 0.0),
        };
        self.last_net = Some((now, rx, tx));

        let gpu = self.gpu.read();
        let temp = self.temp.read();

        self.cpu_hist.push(cpu);
        if self.cpu_hist.len() > 60 {
            self.cpu_hist.remove(0);
        }
        self.gpu_hist.push(gpu.map(|g| g.0.min(100.0)).unwrap_or(0.0));
        if self.gpu_hist.len() > 60 {
            self.gpu_hist.remove(0);
        }
        self.net_hist.push(down);
        if self.net_hist.len() > 60 {
            self.net_hist.remove(0);
        }

        let temp_c = temp.map(|(_, max)| (max / 10.0 - 273.15).max(-20.0));

        let value = serde_json::json!({
            "cpu": { "usage": cpu, "cores": cores, "threads": cores, "name": cpu_name },
            "gpu": {
                "usage": gpu.map(|g| g.0.min(100.0)).unwrap_or(0.0),
                "name": gpu_name(),
                "available": gpu.is_some()
            },
            "ram": { "used": self.sys.used_memory() as f64, "total": self.sys.total_memory() as f64 },
            "disks": disks,
            "net": { "down": down, "up": up },
            "temp": { "available": temp_c.is_some(), "value": temp_c.unwrap_or(0.0) },
            "cpuHistory": self.cpu_hist,
            "gpuHistory": self.gpu_hist,
            "netHistory": self.net_hist
        });

        self.cached = Some((Instant::now(), value.clone()));
        value
    }
}

fn gpu_name() -> String {
    #[cfg(windows)]
    {
        if let Some(n) = registry_gpu_name() {
            return n;
        }
    }
    "كارت الشاشة".to_string()
}

#[cfg(windows)]
fn registry_gpu_name() -> Option<String> {
    // قراءة اسم الكارت من مفتاح النظام دون أي مكتبات إضافية
    let out = std::process::Command::new("reg")
        .args([
            "query",
            "HKLM\\SYSTEM\\CurrentControlSet\\Control\\Class\\{4d36e968-e325-11ce-bfc1-08002be10318}",
            "/v",
            "DriverDesc",
        ])
        .output()
        .ok()?;
    let txt = String::from_utf8_lossy(&out.stdout);
    for line in txt.lines() {
        if let Some(idx) = line.find("DriverDesc") {
            let rest = &line[idx + "DriverDesc".len()..];
            let name = rest.trim().trim_start_matches("REG_SZ").trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
    }
    None
}

/* ============================ الأوامر ============================ */

#[tauri::command]
fn get_stats(state: State<AppState>) -> serde_json::Value {
    state.sampler.lock().unwrap().sample()
}

#[tauri::command]
fn get_layout(state: State<AppState>) -> Layout {
    state.layout.lock().unwrap().clone()
}

#[tauri::command]
fn save_layout(app: AppHandle, state: State<AppState>, layout: Layout) {
    {
        let mut cur = state.layout.lock().unwrap();
        let mut next = layout;
        // نحافظ على المواضع المسجلة فعليًا من النوافذ
        for (k, v) in cur.positions.clone() {
            next.positions.entry(k).or_insert(v);
        }
        if next.order.is_empty() {
            next.order = default_order();
        }
        *cur = next;
    }
    state.save();
    apply_sizes(&app, &state);
    let _ = app.emit("layout-changed", serde_json::json!({}));
}

#[tauri::command]
fn set_widget_visible(app: AppHandle, state: State<AppState>, id: String, visible: bool) {
    if !is_widget(&id) {
        return;
    }
    {
        let mut l = state.layout.lock().unwrap();
        l.visible.insert(id.clone(), visible);
    }
    state.save();
    if visible {
        let pos = {
            let l = state.layout.lock().unwrap();
            l.positions.get(&id).copied()
        };
        let pos = pos.unwrap_or_else(|| next_free_slot(&app, &id));
        let _ = spawn_widget(&app, &id, pos);
    } else if let Some(w) = app.get_webview_window(&format!("w-{}", id)) {
        let _ = w.close();
    }
}

#[tauri::command]
fn open_panel(app: AppHandle) {
    let _ = open_panel_window(&app);
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    state_save(&app);
    app.exit(0);
}

fn state_save(app: &AppHandle) {
    if let Some(st) = app.try_state::<AppState>() {
        st.save();
    }
}

#[tauri::command]
fn app_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
fn open_repo() {
    let url = format!("https://github.com/{}/{}/releases", OWNER, REPO);
    open_url(&url);
}

fn open_url(url: &str) {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn();
    }
    #[cfg(not(windows))]
    {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

/* ============================ التحديث الذاتي ============================ */

fn parse_version(v: &str) -> (u64, u64, u64) {
    let clean = v.trim().trim_start_matches('v');
    let mut it = clean.split('.').map(|p| {
        p.chars()
            .take_while(|c| c.is_ascii_digit())
            .collect::<String>()
            .parse::<u64>()
            .unwrap_or(0)
    });
    (
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
        it.next().unwrap_or(0),
    )
}

fn latest_release() -> Result<(String, Option<String>), String> {
    let url = format!("https://api.github.com/repos/{}/{}/releases/latest", OWNER, REPO);
    let resp = ureq::get(&url)
        .set("User-Agent", "GhonemWidgets")
        .timeout(Duration::from_secs(15))
        .call()
        .map_err(|e| format!("{}", e))?;
    let body = resp.into_string().map_err(|e| format!("{}", e))?;
    let v: serde_json::Value = serde_json::from_str(&body).map_err(|e| format!("{}", e))?;
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .to_string();
    let mut exe = None;
    if let Some(arr) = v.get("assets").and_then(|a| a.as_array()) {
        for a in arr {
            let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
            if name.to_lowercase().ends_with(".exe") {
                exe = a
                    .get("browser_download_url")
                    .and_then(|x| x.as_str())
                    .map(|s| s.to_string());
                break;
            }
        }
    }
    if tag.is_empty() {
        return Err("لم يُعثر على إصدار منشور".into());
    }
    Ok((tag, exe))
}

#[tauri::command]
fn check_updates(app: AppHandle) -> serde_json::Value {
    let current = app.package_info().version.to_string();
    match latest_release() {
        Ok((tag, asset)) => {
            let (a, b) = (parse_version(&tag), parse_version(&current));
            if b >= a {
                serde_json::json!({ "state": "uptodate", "version": current })
            } else {
                serde_json::json!({
                    "state": "available",
                    "version": tag,
                    "url": asset.unwrap_or_default()
                })
            }
        }
        Err(e) => serde_json::json!({ "state": "error", "message": e }),
    }
}

#[tauri::command]
fn install_update(app: AppHandle, url: String) -> serde_json::Value {
    if url.is_empty() {
        return serde_json::json!({ "state": "error", "message": "لا يوجد ملف تحديث في الإصدار" });
    }
    match download_and_swap(&app, &url) {
        Ok(_) => serde_json::json!({ "state": "installed" }),
        Err(e) => serde_json::json!({ "state": "error", "message": e }),
    }
}

fn download_and_swap(app: &AppHandle, url: &str) -> Result<(), String> {
    let current_exe = std::env::current_exe().map_err(|e| format!("{}", e))?;
    let tmp = std::env::temp_dir().join("ghonem-widgets-update.exe");
    let resp = ureq::get(url)
        .set("User-Agent", "GhonemWidgets")
        .timeout(Duration::from_secs(180))
        .call()
        .map_err(|e| format!("{}", e))?;
    let mut reader = resp.into_reader();
    let mut file = std::fs::File::create(&tmp).map_err(|e| format!("{}", e))?;
    std::io::copy(&mut reader, &mut file).map_err(|e| format!("{}", e))?;
    drop(file);
    let head = std::fs::read(&tmp).map_err(|e| format!("{}", e))?;
    if head.len() < 100_000 || &head[0..2] != b"MZ" {
        return Err("الملف المنزَّل غير صالح".into());
    }
    let bat = std::env::temp_dir().join("ghonem-widgets-update.bat");
    let script = format!(
        "@echo off\r\ntimeout /t 2 /nobreak >nul\r\ncopy /y \"{}\" \"{}\" >nul\r\nstart \"\" \"{}\"\r\ndel \"%~f0\"\r\n",
        tmp.display(),
        current_exe.display(),
        current_exe.display()
    );
    std::fs::write(&bat, script).map_err(|e| format!("{}", e))?;
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("cmd")
            .arg("/C")
            .arg(bat.as_os_str())
            .creation_flags(0x0800_0000)
            .spawn()
            .map_err(|e| format!("{}", e))?;
    }
    state_save(app);
    app.exit(0);
    Ok(())
}


/* ============================ أدوات التنظيف والذاكرة ============================ */

#[tauri::command]
fn scan_temp() -> serde_json::Value {
    let r = tools::scan();
    serde_json::json!({
        "total": r.total,
        "items": r.items,
        "skipped": r.skipped,
        "nonce": r.nonce
    })
}

#[tauri::command]
fn clean_temp(nonce: String) -> serde_json::Value {
    match tools::clean(&nonce) {
        Ok(r) => serde_json::json!({
            "ok": true,
            "freed": r.freed,
            "files": r.files,
            "items": r.items,
            "skipped": r.skipped
        }),
        Err(e) => serde_json::json!({
            "ok": false,
            "error": e,
            "freed": 0,
            "files": 0,
            "items": [],
            "skipped": []
        }),
    }
}

#[tauri::command]
fn trim_ram(state: State<AppState>) -> serde_json::Value {
    let (freed, procs) = tools::trim_working_sets();
    {
        let mut sp = state.sampler.lock().unwrap();
        let _ = sp.sample();
    }
    serde_json::json!({ "freed": freed, "processes": procs })
}

#[tauri::command]
fn get_autostart() -> bool {
    tools::autostart_enabled()
}

#[tauri::command]
fn set_autostart(on: bool) -> bool {
    tools::set_autostart(on)
}

#[tauri::command]
fn list_slideshow(state: State<AppState>) -> Vec<String> {
    let dir = state.layout.lock().unwrap().slideshow_dir.clone();
    tools::list_images(&dir, 200)
}

#[tauri::command]
fn pick_folder() -> Option<String> {
    rfd::FileDialog::new()
        .pick_folder()
        .map(|p| p.to_string_lossy().to_string())
}

fn apply_sizes(app: &AppHandle, state: &AppState) {
    let l = state.layout.lock().unwrap().clone();
    for id in default_order() {
        if let Some(w) = app.get_webview_window(&format!("w-{}", id)) {
            let (ww, hh) = widget_size_in(&id, &l);
            let _ = w.set_size(tauri::LogicalSize::new(ww, hh));
        }
    }
}

/* ============================ النوافذ ============================ */

fn spawn_widget(app: &AppHandle, id: &str, pos: [f64; 2]) -> tauri::Result<()> {
    let label = format!("w-{}", id);
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.show();
        return Ok(());
    }
    let (w, h) = {
        let st = app.state::<AppState>();
        let l = st.layout.lock().unwrap().clone();
        widget_size_in(id, &l)
    };
    WebviewWindowBuilder::new(
        app,
        &label,
        WebviewUrl::App(format!("index.html?w={}", id).into()),
    )
    .title("Medo Widgets")
    .inner_size(w, h)
    .position(pos[0], pos[1])
    .decorations(false)
    .transparent(true)
    .always_on_top(true)
    .skip_taskbar(true)
    .resizable(false)
    .maximizable(false)
    .minimizable(false)
    .focused(false)
    .build()?;
    Ok(())
}

fn open_panel_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.show();
        let _ = w.set_focus();
        return Ok(());
    }
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html?panel=1".into()))
        .title("Medo Widgets")
        .inner_size(460.0, 700.0)
        .decorations(false)
        .transparent(true)
        .always_on_top(true)
        .resizable(false)
        .center()
        .build()?;
    Ok(())
}

/// يوزّع الودجات من أعلى يمين الشاشة نزولًا، وينتقل لعمود جديد عند نهاية الشاشة
fn next_free_slot(app: &AppHandle, id: &str) -> [f64; 2] {
    let state = app.state::<AppState>();
    let layout = state.layout.lock().unwrap().clone();
    let (mut right, mut top, mut bottom) = (1920.0f64, 0.0f64, 1040.0f64);
    if let Ok(Some(mon)) = app.primary_monitor() {
        let size = mon.size();
        let pos = mon.position();
        right = pos.x as f64 + size.width as f64;
        top = pos.y as f64;
        bottom = pos.y as f64 + size.height as f64 - 56.0;
    }
    let margin = 16.0;
    let gap = 10.0;
    let mut x = right - margin;
    let mut y = top + 24.0;
    for wid in layout.order.iter() {
        if layout.visible.get(wid).copied().unwrap_or(true) == false {
            continue;
        }
        if let Some(p) = layout.positions.get(wid) {
            let (_, h) = widget_size_in(wid, &layout);
            if wid == id {
                return *p;
            }
            if p[1] + h > y {
                y = p[1] + h + gap;
            }
            continue;
        }
        let (w, h) = widget_size_in(wid, &layout);
        if y + h > bottom {
            x -= w + gap;
            y = top + 24.0;
        }
        if wid == id {
            return [x - w, y];
        }
        y += h + gap;
    }
    let (w, _) = widget_size_in(id, &layout);
    [x - w, y]
}

/* ============================ التشغيل ============================ */

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            get_stats,
            get_layout,
            save_layout,
            set_widget_visible,
            open_panel,
            quit_app,
            app_version,
            check_updates,
            install_update,
            open_repo,
            scan_temp,
            clean_temp,
            trim_ram,
            get_autostart,
            set_autostart,
            list_slideshow,
            pick_folder
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let config_dir = app
                .path()
                .app_config_dir()
                .unwrap_or_else(|_| std::env::temp_dir());
            let _ = std::fs::create_dir_all(&config_dir);
            let config_path = config_dir.join("layout.json");
            let layout = std::fs::read_to_string(&config_path)
                .ok()
                .and_then(|t| serde_json::from_str::<Layout>(&t).ok())
                .unwrap_or_default();
            let visible_ids: Vec<String> = layout
                .order
                .iter()
                .filter(|id| layout.visible.get(*id).copied().unwrap_or(true))
                .cloned()
                .collect();
            let positions = layout.positions.clone();

            app.manage(AppState {
                layout: Mutex::new(layout),
                sampler: Mutex::new(Sampler::new()),
                last_save: Mutex::new(Instant::now()),
                config_path,
            });

            for id in visible_ids {
                let pos = positions
                    .get(&id)
                    .copied()
                    .unwrap_or_else(|| next_free_slot(&handle, &id));
                let _ = spawn_widget(&handle, &id, pos);
            }
            let _ = open_panel_window(&handle);

            // أيقونة بجانب الساعة
            let show_i = MenuItem::with_id(app, "show", "لوحة التحكم", true, None::<&str>)?;
            let hide_i = MenuItem::with_id(app, "hide", "إخفاء كل الودجات", true, None::<&str>)?;
            let quit_i = MenuItem::with_id(app, "quit", "إنهاء البرنامج", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show_i, &hide_i, &quit_i])?;
            let mut tb = TrayIconBuilder::with_id("main")
                .menu(&menu)
                .tooltip("Medo Widgets")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "show" => {
                        let _ = open_panel_window(app);
                    }
                    "hide" => {
                        for id in default_order() {
                            if let Some(w) = app.get_webview_window(&format!("w-{}", id)) {
                                let _ = w.hide();
                            }
                        }
                    }
                    "quit" => {
                        state_save(app);
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let _ = open_panel_window(tray.app_handle());
                    }
                });
            if let Some(icon) = app.default_window_icon() {
                tb = tb.icon(icon.clone());
            }
            let _ = tb.build(app);

            Ok(())
        })
        .on_window_event(|window, event| {
            let label = window.label().to_string();
            match event {
                tauri::WindowEvent::CloseRequested { api, .. } => {
                    if label == "main" {
                        api.prevent_close();
                        let _ = window.hide();
                    } else if let Some(id) = label.strip_prefix("w-") {
                        let app = window.app_handle();
                        if let Some(st) = app.try_state::<AppState>() {
                            st.layout
                                .lock()
                                .unwrap()
                                .visible
                                .insert(id.to_string(), false);
                            st.save();
                        }
                    }
                }
                tauri::WindowEvent::Moved(pos) => {
                    if let Some(id) = label.strip_prefix("w-") {
                        let app = window.app_handle();
                        if let Some(st) = app.try_state::<AppState>() {
                            {
                                let mut l = st.layout.lock().unwrap();
                                l.positions
                                    .insert(id.to_string(), [pos.x as f64, pos.y as f64]);
                            }
                            let mut last = st.last_save.lock().unwrap();
                            if last.elapsed() > Duration::from_millis(500) {
                                *last = Instant::now();
                                st.save();
                            }
                        }
                    }
                }
                _ => {}
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
