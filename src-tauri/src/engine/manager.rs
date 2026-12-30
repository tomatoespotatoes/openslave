//! Lifecycle manager for the built-in Default engine: model files, download,
//! VRAM gate, GPU selection, loading the two models onto the GPU and running
//! Dory2 (4x passes) with SmolVLM vision captions for images.

use crate::engine::chat::{render_prompt, split_thinking, BuiltMessage, LOOP_COUNT};
use crate::engine::gpu::{self, GpuInfo};
use crate::engine::llama::{self, Context, GenConfig};
use crate::engine::{download_files, ModelPaths, REQUIRED_VRAM_MB};
use crate::state::AppState;
use serde::Serialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex as StdMutex};
use std::time::{Duration, Instant};

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    pub state: String, // unavailable | download | downloading | loading | ready | error
    pub detail: String,
    pub gpu: Option<GpuInfo>,
    pub ram_mb: u64,
    pub required_vram_mb: u64,
    pub model_dir: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub loops: u32,
    pub ctx: u32,
    pub loaded: bool,
    pub error: Option<String>,
    pub chat_tps: Option<f64>,
    pub downloaded: bool,
    pub missing: Vec<String>,
}

#[derive(Clone)]
pub struct EngineManager {
    pub inner: Arc<Inner>,
}

pub struct Inner {
    pub status: StdMutex<EngineStatus>,
    pub models: StdMutex<Option<Arc<Loaded>>>,
    pub cancel: AtomicBool,
    pub downloading: AtomicBool,
    pub load_started: AtomicBool,
    pub data_dir: PathBuf,
}

pub struct Loaded {
    pub dory_model: *mut std::ffi::c_void,
    pub dory: Context,
    pub vision: Option<crate::engine::vision::VisionModel>,
    pub gpu: GpuInfo,
}

unsafe impl Send for Loaded {}
unsafe impl Sync for Loaded {}

impl EngineManager {
    pub fn new(data_dir: PathBuf) -> Self {
        let gpu = gpu::detect();
        let md = models_dir(data_dir.clone());
        let paths = ModelPaths::new(&md);
        let total = download_files::DORY_SIZE + download_files::VISION_SIZE + download_files::MMPROJ_SIZE;
        let has_gpu = gpu.as_ref().map(|g| g.vram_mb >= REQUIRED_VRAM_MB).unwrap_or(false);
        let engine_ok = llama::engine_available();
        let missing: Vec<String> = paths.missing().iter().map(|s| s.to_string()).collect();
        let (state, detail) = if !has_gpu {
            (
                "unavailable".to_string(),
                "Default needs a GPU with 16 GB of VRAM. Pick a custom model instead.".to_string(),
            )
        } else if !engine_ok {
            (
                "unavailable".to_string(),
                "The bundled inference engine (engine/llama.dll) is missing from this build.".to_string(),
            )
        } else if missing.is_empty() {
            ("ready".to_string(), "Models found - ready to load.".to_string())
        } else {
            (
                "download".to_string(),
                format!("{} of 3 model files missing - download them to enable Default.", missing.len()),
            )
        };
        let downloaded = missing.is_empty();
        let status = EngineStatus {
            state,
            detail,
            gpu,
            ram_mb: gpu::system_ram_mb(),
            required_vram_mb: REQUIRED_VRAM_MB,
            model_dir: md.to_string_lossy().to_string(),
            downloaded_bytes: 0,
            total_bytes: total,
            loops: crate::engine::DEFAULT_LOOPS,
            ctx: crate::engine::DEFAULT_CTX,
            loaded: false,
            error: None,
            chat_tps: None,
            downloaded,
            missing,
        };
        let mgr = Self {
            inner: Arc::new(Inner {
                status: StdMutex::new(status),
                models: StdMutex::new(None),
                cancel: AtomicBool::new(false),
                downloading: AtomicBool::new(false),
                load_started: AtomicBool::new(false),
                data_dir,
            }),
        };
        mgr.refresh();
        mgr
    }

    pub fn status(&self) -> EngineStatus {
        self.inner.status.lock().unwrap().clone()
    }

    pub fn is_ready(&self) -> bool {
        self.inner.models.lock().map(|m| m.is_some()).unwrap_or(false)
    }

    /// Snapshot of the currently loaded models (cheap Arc clone).
    pub fn loaded(&self) -> Option<Arc<Loaded>> {
        self.inner.models.lock().ok().and_then(|m| m.clone())
    }

    pub fn set_status<F: FnOnce(&mut EngineStatus)>(&self, f: F) {
        let mut s = self.inner.status.lock().unwrap();
        f(&mut s);
    }

    pub fn paths(&self) -> ModelPaths {
        ModelPaths::new(&models_dir(self.inner.data_dir.clone()))
    }

    /// Refresh file-presence status from disk.
    pub fn refresh(&self) {
        let paths = self.paths();
        let mut downloaded = 0u64;
        for p in [&paths.dory, &paths.vision, &paths.mmproj] {
            if let Ok(m) = std::fs::metadata(p) {
                downloaded += m.len();
            }
        }
        let missing: Vec<String> = paths.missing().iter().map(|s| s.to_string()).collect();
        let has_gpu = self.status().gpu.as_ref().map(|g| g.vram_mb >= REQUIRED_VRAM_MB).unwrap_or(false);
        let engine_ok = llama::engine_available();
        let ready = self.is_ready();
        self.set_status(|s| {
            s.downloaded_bytes = downloaded;
            s.downloaded = missing.is_empty();
            s.missing = missing.clone();
            s.loaded = ready;
            if matches!(s.state.as_str(), "downloading" | "loading") {
                return;
            }
            if !has_gpu {
                s.state = "unavailable".into();
                s.detail = "Default needs a GPU with 16 GB of VRAM. Pick a custom model instead.".into();
            } else if !engine_ok {
                s.state = "unavailable".into();
                s.detail = "The bundled inference engine (engine/llama.dll) is missing from this build.".into();
            } else if missing.is_empty() {
                s.state = "ready".into();
            } else {
                s.state = "download".into();
                s.detail = format!("{} of 3 model files missing - download them to enable Default.", missing.len());
            }
        });
    }

    /// Download the three model files with progress reporting.
    pub async fn download(&self, state: AppState) -> Result<(), String> {
        if self.inner.downloading.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        self.inner.cancel.store(false, Ordering::SeqCst);
        let result = self.download_inner(state.clone()).await;
        self.inner.downloading.store(false, Ordering::SeqCst);
        match &result {
            Ok(()) => {
                self.refresh();
                self.set_status(|s| {
                    s.state = "ready".into();
                    s.detail = "Models downloaded. Loading both models into VRAM…".into();
                    s.error = None;
                    s.missing.clear();
                    s.downloaded = true;
                });
            }
            Err(e) => {
                self.set_status(|s| {
                    s.state = "download".into();
                    s.error = Some(e.clone());
                    s.detail = e.clone();
                });
            }
        }
        state.emit("engine", serde_json::json!(self.status()));
        result
    }

    async fn download_inner(&self, state: AppState) -> Result<(), String> {
        let dir = models_dir(self.inner.data_dir.clone());
        std::fs::create_dir_all(&dir).map_err(|e| format!("create model dir: {e}"))?;
        // Smallest files first so the vision model is usable sooner.
        let files: [(&str, &str, u64); 3] = [
            (download_files::MMPROJ_NAME, download_files::MMPROJ_URL, download_files::MMPROJ_SIZE),
            (download_files::VISION_NAME, download_files::VISION_URL, download_files::VISION_SIZE),
            (download_files::DORY_NAME, download_files::DORY_URL, download_files::DORY_SIZE),
        ];
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(20))
            .build()
            .map_err(|e| e.to_string())?;
        self.set_status(|s| {
            s.state = "downloading".into();
            s.error = None;
            s.detail = "Contacting Hugging Face…".into();
        });
        state.emit("engine", serde_json::json!(self.status()));
        for (name, url, size) in files {
            let path = dir.join(name);
            if let Ok(m) = std::fs::metadata(&path) {
                if m.len() == size {
                    continue;
                }
            }
            let mut have = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
            if have > size {
                let _ = std::fs::remove_file(&path);
                have = 0;
            }
            let mut req = client.get(url);
            if have > 0 {
                req = req.header("Range", format!("bytes={have}-"));
            }
            let resp = req.send().await.map_err(|e| format!("download {name}: {e}"))?;
            let status = resp.status();
            if !status.is_success() && status.as_u16() != 206 {
                return Err(format!("download {name}: HTTP {status}"));
            }
            if status.as_u16() != 206 {
                have = 0;
            }
            use futures_util::StreamExt;
            use std::io::Write;
            let mut file = std::fs::OpenOptions::new()
                .create(true)
                .write(true)
                .append(have > 0)
                .truncate(false)
                .open(&path)
                .map_err(|e| format!("open {name}: {e}"))?;
            let mut stream = resp.bytes_stream();
            let mut last_emit = Instant::now();
            let mut written = have;
            while let Some(chunk) = stream.next().await {
                if self.inner.cancel.load(Ordering::SeqCst) {
                    return Err("Download cancelled".into());
                }
                let chunk = chunk.map_err(|e| format!("stream {name}: {e}"))?;
                file.write_all(&chunk).map_err(|e| format!("write {name}: {e}"))?;
                written += chunk.len() as u64;
                if last_emit.elapsed() > Duration::from_millis(300) {
                    self.update_progress(&dir, name, written, size, &state);
                    last_emit = Instant::now();
                }
            }
            file.flush().ok();
            self.update_progress(&dir, name, written, size, &state);
        }
        Ok(())
    }

    fn update_progress(&self, dir: &std::path::Path, current: &str, written: u64, size: u64, state: &AppState) {
        let mut done = 0u64;
        for n in [download_files::DORY_NAME, download_files::VISION_NAME, download_files::MMPROJ_NAME] {
            if n == current {
                done += written.min(size);
            } else if let Ok(m) = std::fs::metadata(dir.join(n)) {
                done += m.len();
            }
        }
        self.set_status(|s| {
            s.downloaded_bytes = done;
            s.state = "downloading".into();
            s.detail = format!(
                "Downloading {} - {:.0}%",
                current,
                100.0 * done as f64 / s.total_bytes.max(1) as f64
            );
        });
        let snap = self.status();
        state.emit("engine", serde_json::json!(snap));
    }

    pub fn cancel_download(&self) {
        self.inner.cancel.store(true, Ordering::SeqCst);
    }

    /// Load both models onto the GPU (blocking - call from a worker thread).
    pub fn load_sync(&self, state: &AppState) -> Result<(), String> {
        if self.is_ready() {
            return Ok(());
        }
        let paths = self.paths();
        let missing = paths.missing();
        if !missing.is_empty() {
            return Err(format!("Model files missing: {}", missing.join(", ")));
        }
        let gpu = gpu::detect().ok_or_else(|| "No Vulkan GPU found. The Default engine needs a 16 GB VRAM GPU.".to_string())?;
        if gpu.vram_mb < REQUIRED_VRAM_MB {
            return Err(format!(
                "Default needs 16 GB of VRAM (found {} with {:.1} GB). Pick a custom model instead.",
                gpu.name,
                gpu.vram_mb as f64 / 1024.0
            ));
        }
        if !llama::engine_available() {
            return Err("Bundled inference engine not found (engine/llama.dll)".into());
        }
        self.set_status(|s| {
            s.state = "loading".into();
            s.detail = "Loading Dory2.0-4B (FP8 KV, up to 4 loops, 256k context) into VRAM…".into();
            s.gpu = Some(gpu.clone());
        });
        state.emit("engine", serde_json::json!(self.status()));

        let tuned = gpu.tuned;
        let ov: [(&str, &str); 2] = [("dory2.num_loops", "4"), ("dory2.recurrent_kv_cache_mode", "last_loop")];
        let dory_model = llama::load_model(&paths.dory, -1, &ov)
            .ok_or_else(|| "Failed to load Dory2.0-4B onto the GPU (out of VRAM?).".to_string())?;
        let cfg = GenConfig {
            n_ctx: crate::engine::DEFAULT_CTX,
            n_batch: if tuned { 2048 } else { 512 },
            n_ubatch: if tuned { 512 } else { 256 },
            flash_attn: true,
            // FP8 E4M3 KV cache on both paths: half the f16 footprint and the
            // native FP8 flash-attention path on RDNA4. The non-tuned path keeps
            // f16 instead: FP8/q8 KV + Vulkan flash attention can garble Dory2
            // on GPUs without the FP8 kernels.
            kv_q8: false,
            kv_fp8: tuned,
            temperature: 0.7,
            top_p: 0.9,
            top_k: 40,
            min_p: 0.05,
            seed: 20261229,
            greedy: false,
        };
        let dory = match Context::new(dory_model, &cfg) {
            Some(c) => c,
            None => {
                llama::free_model(dory_model);
                return Err("Failed to create Dory2 context - 256k KV cache did not fit in VRAM.".into());
            }
        };

        self.set_status(|s| {
            s.detail = "Loading SmolVLM-500M Q8_0 vision model + projector into VRAM…".into();
        });
        state.emit("engine", serde_json::json!(self.status()));
        let vision = crate::engine::vision::VisionModel::load(&paths.vision, &paths.mmproj, 4096, 4, 1024, 512);

        let loaded = Arc::new(Loaded { dory_model, dory, vision, gpu });
        *self.inner.models.lock().unwrap() = Some(loaded);
        self.set_status(|s| {
            s.state = "ready".into();
            s.loaded = true;
            s.detail = "Both models live in VRAM - only the app stays in RAM.".into();
            s.error = None;
        });
        state.emit("engine", serde_json::json!(self.status()));
        Ok(())
    }

    /// Generate with Dory2. Passes 0..passes-2 are silent internal refinements;
    /// the final pass streams through `on_delta`. `loops` is chosen per request
    /// (1 for small talk, up to LOOP_COUNT for complex requests).
    /// Blocks - call from a worker thread.
    pub fn generate_sync(
        &self,
        messages: &[BuiltMessage],
        system: &str,
        max_tokens: usize,
        loops: usize,
        on_delta: &mut dyn FnMut(&str),
        should_stop: &dyn Fn() -> bool,
    ) -> Result<(String, f64), String> {
        let Some(loaded) = self.loaded() else {
            return Err("Default engine is not loaded yet.".into());
        };
        let start = Instant::now();
        let mut final_text = String::new();
        let mut prev: Option<String> = None;
        // Dynamic loop count: 1 pass for small talk / greetings, up to LOOP_COUNT
        // refinement passes for complex requests. Never zero.
        let passes = loops.clamp(1, LOOP_COUNT);
        for pass in 0..passes {
            if should_stop() {
                break;
            }
            let mut msgs = messages.to_vec();
            if pass > 0 {
                if let Some(p) = &prev {
                    let prev_text = p.trim();
                    if prev_text.is_empty() {
                        // Nothing came out of the previous pass; a re-check has
                        // nothing to work with, so this pass is the final one.
                        msgs = messages.to_vec();
                    } else {
                        msgs.push(BuiltMessage::Assistant {
                            text: prev_text.to_string(),
                            tool_call: None,
                        });
                        msgs.push(BuiltMessage::User {
                            text: "Rewrite your last answer. Fix any mistakes, keep it short and natural, and reply with the final answer only.".into(),
                            images: vec![],
                        });
                    }
                }
            }
            let prompt = render_prompt(system, &msgs, true);
            let tuned = loaded.gpu.tuned;
            let ctx = &loaded.dory;
            let cfg = GenConfig {
                n_ctx: crate::engine::DEFAULT_CTX,
                n_batch: if tuned { 2048 } else { 512 },
                n_ubatch: if tuned { 512 } else { 256 },
                flash_attn: true,
                kv_q8: false,
                kv_fp8: tuned,
                temperature: 0.7,
                top_p: 0.9,
                top_k: 40,
                min_p: 0.05,
                seed: 20261229u32.wrapping_add(pass as u32),
                greedy: false,
            };
            let is_last = pass + 1 == passes;
            // Intermediate refinement passes get a tighter budget: they only
            // draft the answer, the final pass carries the full max_tokens.
            let limit = if is_last { max_tokens } else { max_tokens.min(384) };
            let raw = if is_last {
                ctx.generate(&prompt, limit, &cfg, &mut |d: &str, _raw: &str| on_delta(d), should_stop)
            } else {
                ctx.generate(&prompt, limit, &cfg, &mut |_d: &str, _raw: &str| {}, should_stop)
            };
            // The prompt opens the think block, so the answer is the text after
            // the last closing tag. If a draft somehow slipped an unclosed
            // think block, keep only the text after the final tag.
            let answer = crate::engine::chat::streaming_answer(&raw, true);
            if std::env::var("OPENSLAVE_DEBUG_RAW").is_ok() {
                let path = models_dir(self.inner.data_dir.clone()).join("last_raw.txt");
                let _ = std::fs::write(path, format!("=== pass {} ===\n{}\n=== split ===\n{}\n", pass, raw, answer));
            }
            prev = Some(answer.clone());
            if is_last {
                final_text = answer;
            }
        }
        let elapsed = start.elapsed().as_secs_f64().max(0.001);
        let tps = (final_text.split_whitespace().count() as f64 * 1.3) / elapsed;
        self.set_status(|s| s.chat_tps = Some(tps));
        Ok((final_text, tps))
    }

    /// Unload both models, releasing VRAM.
    pub fn unload(&self) {
        let taken = self.inner.models.lock().unwrap().take();
        if let Some(l) = taken {
            match Arc::try_unwrap(l) {
                Ok(Loaded { dory_model, dory, vision, .. }) => {
                    if let Some(v) = &vision {
                        v.free_ctx();
                    }
                    drop(vision);
                    drop(dory);
                    unsafe {
                        if !dory_model.is_null() {
                            llama::free_model(dory_model);
                        }
                    }
                }
                Err(_still_in_use) => {}
            }
        }
        self.set_status(|s| {
            s.loaded = false;
            if s.state == "ready" {
                s.detail = "Unloaded".into();
            }
        });
    }
}

pub fn models_dir(data_dir: PathBuf) -> PathBuf {
    data_dir.join("models")
}
