// أدوات النظام: تنظيف الملفات المؤقتة، تحرير الذاكرة، البدء مع ويندوز
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

#[derive(Serialize, Clone)]
pub struct CleanItem {
    pub label: String,
    pub path: String,
    pub size: u64,
}

#[derive(Serialize, Clone)]
pub struct CleanReport {
    pub total: u64,
    pub items: Vec<CleanItem>,
    pub skipped: Vec<String>,
    pub nonce: String,
}

#[derive(Serialize, Clone)]
pub struct CleanResult {
    pub freed: u64,
    pub files: u64,
    pub items: Vec<CleanItem>,
    pub skipped: Vec<String>,
}

/// أسماء ملفات لا تُلمس أبدًا مهما كان مسارها
const FORBIDDEN: [&str; 8] = [
    "Cookies",
    "Login Data",
    "History",
    "Web Data",
    "Bookmarks",
    "Login Data For Account",
    "Cookies-journal",
    "Local State",
];

/// بوابة التنظيف: آخر فحص ناجح (الرمز + الحجم الذي رآه المستخدم)
static GATE: Mutex<Option<(String, u64)>> = Mutex::new(None);
static COUNTER: AtomicU64 = AtomicU64::new(1);

const MAX_SKIPPED: usize = 50;

fn new_nonce() -> String {
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    let t = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    format!("{:016x}{:016x}", t, n ^ 0x9e37_79b9_7f4a_7c15)
}

fn note_skipped(out: &mut Vec<String>, p: &Path) {
    if out.len() < MAX_SKIPPED {
        out.push(p.to_string_lossy().to_string());
    }
}

/// جذور مسموح بها فقط: مجلدات مؤقتة أو مخابئ معروفة
fn allowed_roots() -> Vec<(String, PathBuf)> {
    let mut out: Vec<(String, PathBuf)> = Vec::new();
    let mut push = |label: &str, p: Option<PathBuf>| {
        if let Some(p) = p {
            if p.is_dir() {
                out.push((label.to_string(), p));
            }
        }
    };
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);

    push("ملفات المستخدم المؤقتة", env("TEMP"));
    push("مؤقت النظام للمستخدم", env("LOCALAPPDATA").map(|p| p.join("Temp")));
    push("مؤقت ويندوز", env("SystemRoot").map(|p| p.join("Temp")));
    push("مخبأ إنترنت ويندوز", env("LOCALAPPDATA").map(|p| p.join("Microsoft").join("Windows").join("INetCache")));
    push("تقارير الأعطال", env("LOCALAPPDATA").map(|p| p.join("CrashDumps")));
    push("مخبأ تحديث ويندوز", env("SystemRoot").map(|p| p.join("SoftwareDistribution").join("Download")));

    if let Some(la) = env("LOCALAPPDATA") {
        for (browser, base) in [
            ("كروم", la.join("Google").join("Chrome").join("User Data")),
            ("إيدج", la.join("Microsoft").join("Edge").join("User Data")),
        ] {
            if base.is_dir() {
                if let Ok(rd) = std::fs::read_dir(&base) {
                    for e in rd.flatten() {
                        let name = e.file_name().to_string_lossy().to_string();
                        if name == "Default" || name.starts_with("Profile ") {
                            for cache in ["Cache", "Code Cache", "GPUCache"] {
                                let p = e.path().join(cache);
                                if p.is_dir() {
                                    out.push((format!("مخبأ {} — {}", browser, cache), p));
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // إزالة التكرار: نفس المجلد لا يُحسب ولا يُنظَّف مرتين
    let mut seen: Vec<String> = Vec::new();
    let mut uniq: Vec<(String, PathBuf)> = Vec::new();
    for (label, p) in out {
        let key = std::fs::canonicalize(&p)
            .map(|c| c.to_string_lossy().to_string())
            .unwrap_or_else(|_| p.to_string_lossy().to_string())
            .to_lowercase();
        if seen.iter().any(|s| *s == key) {
            continue;
        }
        seen.push(key);
        uniq.push((label, p));
    }
    uniq
}

fn is_forbidden(path: &Path) -> bool {
    match path.file_name() {
        Some(n) => {
            let name = n.to_string_lossy();
            FORBIDDEN.iter().any(|f| name.eq_ignore_ascii_case(f))
        }
        None => true,
    }
}

/// نقطة إعادة تحليل: رابط أو junction أو mount point — لا يُتبع أبدًا
fn is_reparse_point(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        match std::fs::symlink_metadata(path) {
            Ok(m) => m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0,
            Err(_) => true,
        }
    }
    #[cfg(not(windows))]
    {
        std::fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(true)
    }
}

fn dir_size(path: &Path, budget: &mut u64, skipped: &mut Vec<String>) -> u64 {
    if *budget == 0 {
        return 0;
    }
    let mut total = 0u64;
    let rd = match std::fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => return 0,
    };
    for e in rd.flatten() {
        let p = e.path();
        if is_forbidden(&p) {
            continue;
        }
        if is_reparse_point(&p) {
            note_skipped(skipped, &p);
            continue;
        }
        match e.metadata() {
            Ok(m) => {
                if m.is_dir() {
                    total += dir_size(&p, budget, skipped);
                } else if m.is_file() {
                    total += m.len();
                    *budget = budget.saturating_sub(1);
                }
            }
            Err(_) => {}
        }
    }
    total
}

fn clear_dir(path: &Path, freed: &mut u64, files: &mut u64, budget: &mut u64, skipped: &mut Vec<String>) {
    if *budget == 0 {
        return;
    }
    let rd = match std::fs::read_dir(path) {
        Ok(r) => r,
        Err(_) => return,
    };
    for e in rd.flatten() {
        let p = e.path();
        if is_forbidden(&p) {
            continue;
        }
        if is_reparse_point(&p) {
            note_skipped(skipped, &p);
            continue;
        }
        match e.metadata() {
            Ok(m) => {
                if m.is_dir() {
                    clear_dir(&p, freed, files, budget, skipped);
                    let _ = std::fs::remove_dir(&p);
                } else if m.is_file() {
                    let len = m.len();
                    if std::fs::remove_file(&p).is_ok() {
                        *freed += len;
                        *files += 1;
                        *budget = budget.saturating_sub(1);
                    }
                }
            }
            Err(_) => {}
        }
    }
}

/// يفحص ويصدر رمزًا واحدًا صالحًا لتنظيف واحد فقط
pub fn scan() -> CleanReport {
    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut total = 0u64;
    for (label, path) in allowed_roots() {
        let mut budget = 60_000u64;
        let size = dir_size(&path, &mut budget, &mut skipped);
        if size > 0 {
            total += size;
            items.push(CleanItem {
                label,
                path: path.to_string_lossy().to_string(),
                size,
            });
        }
    }
    let nonce = new_nonce();
    *GATE.lock().unwrap() = Some((nonce.clone(), total));
    CleanReport {
        total,
        items,
        skipped,
        nonce,
    }
}

/// لا ينظّف إلا برمز فحص مطابق، ولا يُستخدم الرمز مرتين
pub fn clean(nonce: &str) -> Result<CleanResult, String> {
    {
        let mut g = GATE.lock().unwrap();
        let (stored, total) = match g.as_ref() {
            Some((n, t)) => (n.clone(), *t),
            None => return Err("لم يُجرَ فحص قبل التنظيف. أعد الفحص أولًا.".into()),
        };
        if nonce.trim().is_empty() || stored != nonce.trim() {
            return Err("رمز الفحص غير مطابق. أعد الفحص ثم أكّد.".into());
        }
        if total == 0 {
            return Err("الفحص لم يجد ملفات مؤقتة تستحق التنظيف.".into());
        }
        *g = None; // يُستهلك الرمز: لا إعادة استخدام ولا إعادة تشغيل
    }

    let mut items = Vec::new();
    let mut skipped = Vec::new();
    let mut freed_total = 0u64;
    let mut files_total = 0u64;
    for (label, path) in allowed_roots() {
        let mut freed = 0u64;
        let mut files = 0u64;
        let mut budget = 60_000u64;
        clear_dir(&path, &mut freed, &mut files, &mut budget, &mut skipped);
        if freed > 0 {
            freed_total += freed;
            files_total += files;
            items.push(CleanItem {
                label,
                path: path.to_string_lossy().to_string(),
                size: freed,
            });
        }
    }
    Ok(CleanResult {
        freed: freed_total,
        files: files_total,
        items,
        skipped,
    })
}

/* ---------------- تحرير الذاكرة (تصغير مجموعات العمل فقط) ---------------- */

#[cfg(windows)]
mod win {
    #[link(name = "kernel32")]
    extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> isize;
        pub fn CloseHandle(h: isize) -> i32;
    }
    #[link(name = "psapi")]
    extern "system" {
        pub fn EmptyWorkingSet(h: isize) -> i32;
    }
    pub const PROCESS_SET_QUOTA: u32 = 0x0100;
    pub const PROCESS_QUERY_INFORMATION: u32 = 0x0400;
}

pub fn trim_working_sets() -> (u64, u64) {
    #[cfg(windows)]
    {
        use sysinfo::System;
        let before = {
            let mut s = System::new();
            s.refresh_memory();
            s.used_memory()
        };
        let mut trimmed = 0u64;
        let mut sys = System::new();
        sys.refresh_processes(sysinfo::ProcessesToUpdate::All, true);
        for (_pid, proc_) in sys.processes() {
            let pid = proc_.pid().as_u32();
            unsafe {
                let h = win::OpenProcess(
                    win::PROCESS_SET_QUOTA | win::PROCESS_QUERY_INFORMATION,
                    0,
                    pid,
                );
                if h != 0 {
                    if win::EmptyWorkingSet(h) != 0 {
                        trimmed += 1;
                    }
                    win::CloseHandle(h);
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(400));
        let after = {
            let mut s = System::new();
            s.refresh_memory();
            s.used_memory()
        };
        let freed = before.saturating_sub(after);
        (freed, trimmed)
    }
    #[cfg(not(windows))]
    {
        (0, 0)
    }
}

/* ---------------- البدء مع ويندوز ---------------- */

const RUN_KEY: &str = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_NAME: &str = "MedoWidgets";

pub fn autostart_enabled() -> bool {
    #[cfg(windows)]
    {
        let out = std::process::Command::new("reg")
            .args(["query", RUN_KEY, "/v", RUN_NAME])
            .output();
        match out {
            Ok(o) => o.status.success(),
            Err(_) => false,
        }
    }
    #[cfg(not(windows))]
    {
        false
    }
}

pub fn set_autostart(enabled: bool) -> bool {
    #[cfg(windows)]
    {
        if enabled {
            let exe = match std::env::current_exe() {
                Ok(p) => p,
                Err(_) => return false,
            };
            let val = format!("\"{}\"", exe.to_string_lossy());
            let out = std::process::Command::new("reg")
                .args([
                    "add", RUN_KEY, "/v", RUN_NAME, "/t", "REG_SZ", "/d", &val, "/f",
                ])
                .output();
            out.map(|o| o.status.success()).unwrap_or(false)
        } else {
            let out = std::process::Command::new("reg")
                .args(["delete", RUN_KEY, "/v", RUN_NAME, "/f"])
                .output();
            out.map(|o| o.status.success() || true).unwrap_or(true)
        }
    }
    #[cfg(not(windows))]
    {
        let _ = enabled;
        false
    }
}

/* ---------------- مجلد صور العرض ---------------- */

pub fn list_images(dir: &str, limit: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    if dir.trim().is_empty() {
        return out;
    }
    let base = Path::new(dir);
    if !base.is_dir() {
        return out;
    }
    let mut stack = vec![base.to_path_buf()];
    while let Some(d) = stack.pop() {
        if out.len() >= limit {
            break;
        }
        let rd = match std::fs::read_dir(&d) {
            Ok(r) => r,
            Err(_) => continue,
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                if stack.len() < 40 {
                    stack.push(p);
                }
                continue;
            }
            let ext = p
                .extension()
                .map(|x| x.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if ["jpg", "jpeg", "png", "webp", "bmp", "gif"].contains(&ext.as_str()) {
                if let Ok(m) = e.metadata() {
                    if m.len() < 25 * 1024 * 1024 {
                        out.push(p.to_string_lossy().to_string());
                    }
                }
            }
            if out.len() >= limit {
                break;
            }
        }
    }
    out.sort();
    out
}
