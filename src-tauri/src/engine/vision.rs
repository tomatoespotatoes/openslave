//! SmolVLM-500M-Instruct image understanding on the GPU through llama.cpp's
//! `libmtmd` (mtmd.dll, built from the same llama.cpp tree as llama.dll).
//!
//! The vision model is loaded like any GGUF (with the Vulkan backend, no mmap)
//! and the mmproj projector is handed to `mtmd_init_from_file`. Images (chat
//! attachments and screenshots returned by tools) are base64-decoded, wrapped
//! in a `mtmd_bitmap`, tokenized together with a prompt, evaluated through the
//! vision model with `mtmd_helper_eval_chunks`, and the model's generated
//! caption is returned as text for Dory2 to read.

use crate::engine::llama;
use std::ffi::{c_char, c_int, c_void, CString};
use std::path::Path;
use std::sync::OnceLock;

// --- raw mtmd C API (tools/mtmd/mtmd.h + mtmd-helper.h) ---------------------

#[repr(C)]
#[derive(Clone, Copy)]
struct MtmdContextParams {
    use_gpu: bool,
    device: *mut c_void,
    print_timings: bool,
    n_threads: c_int,
    image_marker: *const c_char,
    media_marker: *const c_char,
    flash_attn_type: i32,
    warmup: bool,
    image_min_tokens: c_int,
    image_max_tokens: c_int,
    cb_eval: *const c_void,
    cb_eval_user_data: *mut c_void,
    batch_max_tokens: i32,
    progress_callback: *const c_void,
    progress_callback_user_data: *mut c_void,
}

#[repr(C)]
struct MtmdInputText {
    text: *const c_char,
    text_len: usize,
    add_special: bool,
    parse_special: bool,
}

#[repr(C)]
struct MtmdHelperBitmapWrapper {
    bitmap: *mut c_void,
    video_ctx: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MtmdHelperInitOpt {
    // struct mtmd_helper_init_opt = { mtmd_helper_video_init_params video_params; bool audio_resample_sinc; }
    // (sizeof = 56 measured from the fork header)
    video_params: MtmdHelperVideoInitParams,
    audio_resample_sinc: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct MtmdHelperVideoInitParams {
    fps_target: f32,
    ffmpeg_bin_dir: *const c_char,
    timestamp_interval_ms: i64,
    no_soundtrack: bool,
    decoder: *const c_void,
    no_pixel_aspect: bool,
}

type FnParamsDefault = unsafe extern "C" fn() -> MtmdContextParams;
type FnInitFromFile = unsafe extern "C" fn(*const c_char, *const c_void, MtmdContextParams) -> *mut c_void;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnMarker = unsafe extern "C" fn() -> *const c_char;
type FnBitmapFromBuf = unsafe extern "C" fn(*const c_void, *const u8, usize, bool, MtmdHelperInitOpt) -> MtmdHelperBitmapWrapper;
type FnBitmapFree = unsafe extern "C" fn(*mut c_void);
type FnChunksInit = unsafe extern "C" fn() -> *mut c_void;
type FnChunksFree = unsafe extern "C" fn(*mut c_void);
type FnTokenize = unsafe extern "C" fn(*const c_void, *mut c_void, *const MtmdInputText, *const *mut c_void, usize) -> i32;
type FnEvalChunks = unsafe extern "C" fn(*mut c_void, *mut c_void, *const c_void, i32, i32, i32, bool, *mut i32) -> i32;

pub struct MtmdApi {
    _mtmd: libloading::Library,
    params_default: FnParamsDefault,
    init_from_file: FnInitFromFile,
    free: FnFree,
    marker: FnMarker,
    bitmap_from_buf: FnBitmapFromBuf,
    bitmap_free: FnBitmapFree,
    chunks_init: FnChunksInit,
    chunks_free: FnChunksFree,
    tokenize: FnTokenize,
    eval_chunks: FnEvalChunks,
    helper_opt_default: unsafe extern "C" fn() -> MtmdHelperInitOpt,
}

unsafe impl Send for MtmdApi {}
unsafe impl Sync for MtmdApi {}

static MTMD: OnceLock<Option<MtmdApi>> = OnceLock::new();

pub fn api() -> Option<&'static MtmdApi> {
    MTMD.get_or_init(load_mtmd).as_ref()
}

fn load_mtmd() -> Option<MtmdApi> {
    let dir = llama::engine_dir()?;
    let dll = dir.join("mtmd.dll");
    if !dll.exists() {
        return None;
    }
    unsafe {
        let lib = libloading::Library::new(&dll).ok()?;
        macro_rules! sym {
            ($name:literal, $ty:ty) => {{
                let s = lib.get::<$ty>(concat!($name, "\0").as_bytes()).ok()?;
                *s
            }};
        }
        Some(MtmdApi {
            params_default: sym!("mtmd_context_params_default", FnParamsDefault),
            init_from_file: sym!("mtmd_init_from_file", FnInitFromFile),
            free: sym!("mtmd_free", FnFree),
            marker: sym!("mtmd_default_marker", FnMarker),
            bitmap_from_buf: sym!("mtmd_helper_bitmap_init_from_buf", FnBitmapFromBuf),
            bitmap_free: sym!("mtmd_bitmap_free", FnBitmapFree),
            chunks_init: sym!("mtmd_input_chunks_init", FnChunksInit),
            chunks_free: sym!("mtmd_input_chunks_free", FnChunksFree),
            tokenize: sym!("mtmd_tokenize", FnTokenize),
            eval_chunks: sym!("mtmd_helper_eval_chunks", FnEvalChunks),
            helper_opt_default: sym!("mtmd_helper_init_opt_default", unsafe extern "C" fn() -> MtmdHelperInitOpt),
            _mtmd: lib,
        })
    }
}

// --- vision model wrapper ---------------------------------------------------

pub struct VisionModel {
    /// llama context for the SmolVLM text model (created by `llama::Context`).
    pub ctx: llama::Context,
    /// model pointer owned by `ctx` (kept for ownership clarity).
    pub model: *mut c_void,
    /// mtmd context wrapping the mmproj projector.
    pub mctx: *mut c_void,
}

unsafe impl Send for VisionModel {}
unsafe impl Sync for VisionModel {}

impl VisionModel {
    /// Load `vision.gguf` onto the GPU (no mmap) and attach `mmproj.gguf`
    /// through mtmd. Returns None if mtmd or the files are missing.
    pub fn load(vision_gguf: &Path, mmproj: &Path, n_ctx: u32, n_threads: u32, n_batch: u32, n_ubatch: u32) -> Option<VisionModel> {
        let a = api()?;
        if !vision_gguf.exists() || !mmproj.exists() {
            return None;
        }
        let model = llama::load_model(vision_gguf, -1, &[])?;
        let cfg = llama::GenConfig {
            n_ctx,
            n_batch,
            n_ubatch,
            flash_attn: true,
            kv_q8: false,
            kv_fp8: false,
            temperature: 0.0,
            top_p: 0.9,
            top_k: 1,
            min_p: 0.05,
            seed: 1,
            greedy: true,
        };
        let ctx = match llama::Context::new(model, &cfg) {
            Some(c) => c,
            None => {
                llama::free_model(model);
                return None;
            }
        };
        let mpath = CString::new(mmproj.to_string_lossy().as_bytes()).ok()?;
        let mut params = unsafe { (a.params_default)() };
        params.use_gpu = true;
        params.print_timings = false;
        params.n_threads = n_threads as c_int;
        params.flash_attn_type = 1;
        params.warmup = false;
        params.batch_max_tokens = 1024;
        let mctx = unsafe { (a.init_from_file)(mpath.as_ptr(), ctx.model, params) };
        if mctx.is_null() {
            return None;
        }
        Some(VisionModel { ctx, model, mctx })
    }

    pub fn free_ctx(&self) {
        if let Some(a) = api() {
            unsafe { (a.free)(self.mctx) };
        }
    }

    /// Look at one image (PNG/JPEG bytes) and return a short caption.
    pub fn caption(&self, image_bytes: &[u8], question: &str, max_tokens: usize) -> Option<String> {
        let a = api()?;
        let lapi = llama::api()?;
        unsafe {
            let opt = (a.helper_opt_default)();
            let wrap = (a.bitmap_from_buf)(self.mctx, image_bytes.as_ptr(), image_bytes.len(), false, opt);
            let bitmap = wrap.bitmap;
            if bitmap.is_null() {
                return None;
            }
            let marker = (a.marker)();
            let marker_s = if marker.is_null() { "<__media__>".to_string() } else { std::ffi::CStr::from_ptr(marker).to_string_lossy().to_string() };
            let prompt = format!("<|im_start|>User:{marker_s}Describe this image in detail for someone who cannot see it: read any visible text, identify UI elements, people, colors, and positions on screen. Be specific and concise.<end_of_utterance>\nAssistant:");
            let c_prompt = CString::new(prompt).ok()?;
            let text = MtmdInputText {
                text: c_prompt.as_ptr(),
                text_len: c_prompt.as_bytes().len(),
                add_special: true,
                parse_special: true,
            };
            let chunks = (a.chunks_init)();
            let bm = bitmap as *mut c_void;
            let mut bitmaps = [bm];
            let rc = (a.tokenize)(self.mctx, chunks, &text, bitmaps.as_mut_ptr(), 1);
            if rc != 0 {
                (a.chunks_free)(chunks);
                (a.bitmap_free)(bitmap);
                return None;
            }
            // Reset KV memory before evaluating this image.
            let lctx = self.ctx.ctx;
            let mem = (lapi.get_memory)(lctx);
            if !mem.is_null() {
                (lapi.memory_clear)(mem, true);
            }
            let mut new_past: i32 = 0;
            let n_batch = self.ctx.n_batch.max(512) as i32;
            let rc = (a.eval_chunks)(self.mctx, lctx, chunks, 0, 0, n_batch, true, &mut new_past);
            (a.chunks_free)(chunks);
            (a.bitmap_free)(bitmap);
            if rc != 0 {
                return None;
            }
            // Greedy decode the caption: logits come from the last eval, then
            // each generated token is fed back one at a time.
            let chain = unsafe {
                let c = (lapi.sampler_chain_init)((lapi.sampler_chain_default)());
                (lapi.sampler_chain_add)(c, (lapi.sampler_init_greedy)());
                c
            };
            let mut out = String::new();
            let mut past = new_past;
            let mut next = (lapi.sampler_sample)(chain, lctx, -1);
            let ext = if next >= 0 {
                (lapi.batch_ext_init)(lctx)
            } else {
                std::ptr::null_mut()
            };
            for _ in 0..max_tokens {
                if next < 0 || self.ctx.is_eog(next) || ext.is_null() {
                    break;
                }
                (lapi.sampler_accept)(chain, next);
                let piece = self.ctx.token_text(next);
                out.push_str(&piece);
                // Stop at the chat-template end markers.
                if out.contains("<end_of_utterance>") || out.contains("<|im_end|>") {
                    break;
                }
                (lapi.batch_ext_clear)(ext);
                let added = (lapi.batch_ext_add_token)(ext, 0, next);
                (lapi.batch_ext_set_pos)(ext, 0, &past);
                (lapi.batch_ext_set_output_logits)(ext, 0, true);
                if added < 0 || (lapi.process)(lctx, 1, ext) != 0 {
                    break;
                }
                past += 1;
                next = (lapi.sampler_sample)(chain, lctx, -1);
            }
            if !ext.is_null() {
                (lapi.batch_ext_free)(ext);
            }            (lapi.sampler_free)(chain);
            let cleaned = out
                .split("<end_of_utterance>")
                .next()
                .unwrap_or("")
                .split("<|im_end|>")
                .next()
                .unwrap_or("")
                .trim()
                .to_string();
            let _ = question;
            if cleaned.is_empty() {
                None
            } else {
                Some(cleaned)
            }
        }
    }
}
