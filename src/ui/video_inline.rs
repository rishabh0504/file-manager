//! Video decoding for the in-app player via **ffmpeg** (video only, muted).
//! Supports pause (pipe backpressure) and seek (restart ffmpeg at an offset),
//! and reports playback position / duration so the UI can show a scrub bar.
use eframe::egui::ColorImage;
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Fixed output frame rate; playback position is derived from emitted frames.
const OUTPUT_FPS: f64 = 30.0;
const MAX_EDGE: u32 = 720;

pub struct InlineVideoDecoder {
    latest: Arc<Mutex<Option<ColorImage>>>,
    stop: Arc<AtomicBool>,
    paused: Arc<AtomicBool>,
    frames: Arc<AtomicU64>,
    width: u32,
    height: u32,
    duration: f64,
    start_offset: f64,
    child: std::process::Child,
    join: Option<JoinHandle<()>>,
}

/// `resolve_bin_uncached`, memoised: every probe used to spawn `<bin> -version` again.
fn resolve_bin(name: &str) -> Option<String> {
    static CACHE: std::sync::Mutex<Vec<(String, Option<String>)>> = std::sync::Mutex::new(Vec::new());
    let Ok(mut cache) = CACHE.lock() else {
        return resolve_bin_uncached(name);
    };
    if let Some((_, found)) = cache.iter().find(|(n, _)| n == name) {
        return found.clone();
    }
    let found = resolve_bin_uncached(name);
    cache.push((name.to_string(), found.clone()));
    found
}

fn resolve_bin_uncached(name: &str) -> Option<String> {
    let on_path = Command::new(name)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false);
    if on_path {
        return Some(name.to_string());
    }
    for dir in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/local/bin", "/usr/bin"] {
        let p = format!("{dir}/{name}");
        if Path::new(&p).exists() {
            return Some(p);
        }
    }
    None
}

fn probe_dims(path: &str) -> (u32, u32) {
    let probe = || -> Option<(u32, u32)> {
        let ffprobe = resolve_bin("ffprobe")?;
        let out = Command::new(ffprobe)
            .args([
                "-v", "error", "-select_streams", "v:0",
                "-show_entries", "stream=width,height",
                "-of", "csv=s=x:p=0", path,
            ])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout);
        let (w, h) = text.lines().next()?.trim().split_once('x')?;
        Some((w.trim().parse().ok()?, h.trim().parse().ok()?))
    };
    let (sw, sh) = probe().filter(|(w, h)| *w > 0 && *h > 0).unwrap_or((640, 360));
    let scale = (MAX_EDGE as f32 / sw.max(sh) as f32).min(1.0);
    let mut w = ((sw as f32 * scale).round() as u32).max(2);
    let mut h = ((sh as f32 * scale).round() as u32).max(2);
    w &= !1;
    h &= !1;
    (w.max(2), h.max(2))
}

fn probe_duration(path: &str) -> f64 {
    let probe = || -> Option<f64> {
        let ffprobe = resolve_bin("ffprobe")?;
        let out = Command::new(ffprobe)
            .args([
                "-v", "error", "-show_entries", "format=duration",
                "-of", "default=noprint_wrappers=1:nokey=1", path,
            ])
            .stderr(Stdio::null())
            .output()
            .ok()?;
        String::from_utf8_lossy(&out.stdout).trim().parse().ok()
    };
    probe().unwrap_or(0.0)
}

impl InlineVideoDecoder {
    pub fn spawn_at(path: &Path, offset: f64) -> Result<Self, String> {
        let ffmpeg = resolve_bin("ffmpeg").ok_or_else(|| {
            "ffmpeg not found. Install it (e.g. `brew install ffmpeg`) or use “Open in default app”."
                .to_string()
        })?;
        let path_str = path.to_string_lossy().to_string();
        let (out_w, out_h) = probe_dims(&path_str);
        let duration = probe_duration(&path_str);
        let frame_bytes = (out_w * out_h * 3) as usize;
        let vf = format!("scale={out_w}:{out_h}:flags=bilinear");

        let mut cmd = Command::new(&ffmpeg);
        cmd.arg("-hide_banner").arg("-loglevel").arg("error");
        if offset > 0.05 {
            cmd.arg("-ss").arg(format!("{offset:.3}"));
        }
        cmd.args(["-an", "-i", &path_str, "-vf", &vf, "-r", "30", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"]);
        let mut child = cmd
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Could not start ffmpeg: {e}"))?;

        let stdout = child.stdout.take().ok_or_else(|| "ffmpeg: no stdout".to_string())?;

        let latest = Arc::new(Mutex::new(None::<ColorImage>));
        let stop = Arc::new(AtomicBool::new(false));
        let paused = Arc::new(AtomicBool::new(false));
        let frames = Arc::new(AtomicU64::new(0));
        let (l2, s2, p2, f2) = (
            Arc::clone(&latest),
            Arc::clone(&stop),
            Arc::clone(&paused),
            Arc::clone(&frames),
        );

        let join = std::thread::spawn(move || {
            let mut stdout = stdout;
            let mut buf = vec![0u8; frame_bytes];
            loop {
                if s2.load(Ordering::Relaxed) {
                    break;
                }
                if p2.load(Ordering::Relaxed) {
                    // Don't read: ffmpeg blocks on a full pipe → playback pauses.
                    std::thread::sleep(std::time::Duration::from_millis(20));
                    continue;
                }
                match stdout.read_exact(&mut buf) {
                    Ok(()) => {
                        let img = ColorImage::from_rgb([out_w as usize, out_h as usize], &buf);
                        if let Ok(mut g) = l2.lock() {
                            *g = Some(img);
                        }
                        f2.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(_) => break,
                }
            }
        });

        Ok(Self {
            latest,
            stop,
            paused,
            frames,
            width: out_w,
            height: out_h,
            duration,
            start_offset: offset,
            child,
            join: Some(join),
        })
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.width, self.height)
    }

    pub fn duration(&self) -> f64 {
        self.duration
    }

    /// Estimated playback position in seconds.
    pub fn position(&self) -> f64 {
        self.start_offset + self.frames.load(Ordering::Relaxed) as f64 / OUTPUT_FPS
    }

    pub fn is_paused(&self) -> bool {
        self.paused.load(Ordering::Relaxed)
    }

    pub fn toggle_pause(&self) {
        self.paused.fetch_xor(true, Ordering::Relaxed);
    }

    /// Take the most recently decoded frame (if any).
    pub fn pop_frame(&self) -> Option<ColorImage> {
        self.latest.lock().ok()?.take()
    }

    #[allow(dead_code)]
    pub fn seek_to(&mut self, path: &Path, offset: f64) -> Result<Self, String> {
        Self::spawn_at(path, offset)
    }
}

impl Drop for InlineVideoDecoder {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        self.paused.store(false, Ordering::SeqCst); // unblock the reader so it can exit
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(j) = self.join.take() {
            let _ = j.join();
        }
    }
}

/// Save the full-resolution frame at `secs` as a PNG next to the video.
/// Never overwrites: adds `_2`, `_3`… when the name is taken. Returns the saved path.
pub fn save_screenshot(video: &Path, secs: f64, rotation: u32) -> Result<std::path::PathBuf, String> {
    let ffmpeg = resolve_bin("ffmpeg").ok_or_else(|| "ffmpeg not found (`brew install ffmpeg`)".to_string())?;
    let dir = video.parent().ok_or_else(|| "video has no parent folder".to_string())?;
    let stem = video.file_stem().unwrap_or_default().to_string_lossy();
    let secs = secs.max(0.0);
    let total_ms = (secs * 1000.0).round() as u64;
    let stamp = format!(
        "{:02}-{:02}-{:02}.{:03}",
        total_ms / 3_600_000,
        (total_ms / 60_000) % 60,
        (total_ms / 1000) % 60,
        total_ms % 1000
    );
    let mut out = dir.join(format!("{stem}_{stamp}.png"));
    let mut n = 2;
    while out.exists() {
        out = dir.join(format!("{stem}_{stamp}_{n}.png"));
        n += 1;
    }
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error", "-ss", &format!("{secs:.3}"), "-i"])
        .arg(video)
        .args(["-frames:v", "1"]);
    match rotation % 360 {
        90 => { cmd.args(["-vf", "transpose=1"]); }
        180 => { cmd.args(["-vf", "hflip,vflip"]); }
        270 => { cmd.args(["-vf", "transpose=2"]); }
        _ => {}
    }
    let status = cmd
        .arg(&out)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("Could not start ffmpeg: {e}"))?;
    if !status.status.success() || !out.exists() {
        let _ = std::fs::remove_file(&out);
        return Err(format!("ffmpeg failed: {}", String::from_utf8_lossy(&status.stderr).trim()));
    }
    Ok(out)
}

impl crate::app::SortwiseApp {
    /// Start the inline decoder for `path` at `offset` seconds. Probing and spawning ffmpeg run
    /// on a worker, and so does stopping the previous decoder (its Drop waits for ffmpeg to exit).
    pub(crate) fn start_inline_video(&mut self, path: std::path::PathBuf, offset: f64) {
        self.inline_video_seq += 1;
        let seq = self.inline_video_seq;
        let old = self.inline_video.take();
        self.spawn_job(
            move || {
                drop(old);
                InlineVideoDecoder::spawn_at(&path, offset)
            },
            move |app, result| match result {
                Ok(dec) if app.inline_video_seq == seq => {
                    let (w, h) = dec.dimensions();
                    app.inline_video = Some(dec);
                    app.preview_subtitle =
                        Some(format!("Inline video {w}×{h} (muted, ~30 fps). Stop ends playback."));
                }
                // A newer request superseded this one: stop its decoder off the UI thread.
                Ok(dec) => {
                    std::thread::spawn(move || drop(dec));
                }
                Err(e) if app.inline_video_seq == seq => {
                    app.preview_scroll_text = Some(format!(
                        "{e}\n\nTip: install ffmpeg and ensure it is on PATH, or use “Open in default app”."
                    ));
                    app.preview_subtitle = Some("Inline video unavailable.".into());
                }
                Err(_) => {}
            },
        );
    }
}
