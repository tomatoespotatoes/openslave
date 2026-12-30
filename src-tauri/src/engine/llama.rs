//! Safe-ish wrapper around the bundled llama.cpp C API (`llama.dll`,
//! `ggml.dll`, `ggml-base.dll` + backend DLLs) for the Default engine.
//!
//! The DLLs are shipped in the app's `engine/` directory (build with
//! `scripts/build-engine.ps1`). They are loaded at runtime from that directory
//! so the Tauri binary itself stays small and the engine can be updated
//! independently. All inference runs on the Vulkan backend (with cooperative
//! matrix kernels where the GPU supports them) and all weights are placed in
//! VRAM (`n_gpu_layers = -1`); host RAM only holds the app + DLL pages.

use crate::engine::{DEFAULT_CTX, DEFAULT_LOOPS};
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const GGML_TYPE_F16: i32 = 1;
pub const GGML_TYPE_Q8_0: i32 = 8;
/// FP8 E4M3 (1 byte per value, per-tensor scale). Matches `GGML_TYPE_F8_E4M3`
/// in the bundled engine fork.
pub const GGML_TYPE_F8_E4M3: i32 = 43;
pub const LLAMA_FLASH_ATTN_TYPE_ENABLED: i32 = 1;

/// `enum llama_load_mode`: -1 auto, 0 none (no mmap, no mlock, no direct I/O),
/// 1 mmap, 2 mlock, 3 mmap+mlock, 4 direct io. "none" puts the weights
/// straight onto the Vulkan device and keeps no model bytes in normal RAM.
pub const LLAMA_LOAD_MODE_NONE: i32 = 0;

#[repr(C)]
#[derive(Clone, Copy)]
struct KvUnion {
    val_i64: i64,
    val_f64: f64,
    val_bool: bool,
    val_str: [c_char; 128],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KvOverride {
    tag: i32, // 0=bool,1=int,2=float,3=str
    key: [c_char; 128],
    u: KvUnion,
}

impl Default for KvUnion {
    fn default() -> Self {
        Self { val_i64: 0, val_f64: 0.0, val_bool: false, val_str: [0; 128] }
    }
}

impl Default for KvOverride {
    fn default() -> Self {
        Self { tag: 0, key: [0; 128], u: KvUnion::default() }
    }
}

// `enum llama_model_kv_override_type` in llama.h:
// 0 = INT, 1 = FLOAT, 2 = BOOL, 3 = STR
fn kv_int(key: &str, v: i64) -> KvOverride {
    let mut o = KvOverride { tag: 0, ..Default::default() };
    put(&mut o.key, key);
    o.u.val_i64 = v;
    o
}

fn kv_str(key: &str, v: &str) -> KvOverride {
    let mut o = KvOverride { tag: 3, ..Default::default() };
    put(&mut o.key, key);
    put(&mut o.u.val_str, v);
    o
}

fn kv_bool(key: &str, v: bool) -> KvOverride {
    let mut o = KvOverride { tag: 2, ..Default::default() };
    put(&mut o.key, key);
    o.u.val_bool = v;
    o
}

fn kv_float(key: &str, v: f64) -> KvOverride {
    let mut o = KvOverride { tag: 1, ..Default::default() };
    put(&mut o.key, key);
    o.u.val_f64 = v;
    o
}

fn put(dst: &mut [c_char; 128], s: &str) {
    let b = s.as_bytes();
    let n = b.len().min(127);
    for (i, c) in b.iter().take(n).enumerate() {
        dst[i] = *c as c_char;
    }
    dst[n] = 0;
}
#[repr(C)]
#[derive(Clone, Copy)]
struct TensorBuftOverride {
    pattern: *const c_char,
    buft: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ModelParams {
    devices: *mut c_void,
    tensor_buft_overrides: *const TensorBuftOverride,
    n_gpu_layers: i32,
    split_mode: i32,
    load_mode: i32,
    lazy_mode: i32,
    main_gpu: i32,
    tensor_split: *const f32,
    progress_callback: *const c_void,
    progress_callback_user_data: *mut c_void,
    kv_overrides: *const KvOverride,
    vocab_only: bool,
    check_tensors: bool,
    use_extra_bufts: bool,
    no_host: bool,
    no_alloc: bool,
    load_mtp: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct ContextParams {
    n_ctx: u32,
    n_batch: u32,
    n_ubatch: u32,
    n_seq_max: u32,
    n_rs_seq: u32,
    n_outputs_max: u32,
    n_outputs_max_per_seq: u32,
    n_threads: i32,
    n_threads_batch: i32,
    ctx_type: i32,
    rope_scaling_type: i32,
    pooling_type: i32,
    attention_type: i32,
    flash_attn_type: i32,
    rope_freq_base: f32,
    rope_freq_scale: f32,
    yarn_ext_factor: f32,
    yarn_attn_factor: f32,
    yarn_beta_fast: f32,
    yarn_beta_slow: f32,
    yarn_orig_ctx: u32,
    cb_eval: *const c_void,
    cb_eval_user_data: *mut c_void,
    type_k: i32,
    type_v: i32,
    type_act: i32,
    moe_cache_size: usize,
    moe_cache_cpu_share: f32,
    moe_cache_host_size: usize,
    kv_offload_dir: *const c_char,
    abort_callback: *const c_void,
    abort_callback_user_data: *mut c_void,
    embeddings: bool,
    offload_kqv: bool,
    no_perf: bool,
    op_offload: bool,
    swa_full: bool,
    kv_unified: bool,
    samplers: *const c_void,
    n_samplers: usize,
    ctx_other: *mut c_void,
}

#[repr(C)]
struct TokenData {
    id: i32,
    logit: f32,
}

#[repr(C)]
pub(crate) struct SamplerChainParams {
    no_perf: bool,
}

// ---------------------------------------------------------------------------
// Dynamic binding
// ---------------------------------------------------------------------------
type FnBackendInit = unsafe extern "C" fn();
type FnBackendFree = unsafe extern "C" fn();
type FnLoadAllFromPath = unsafe extern "C" fn(*const c_char);
type FnModelDefaultParams = unsafe extern "C" fn() -> ModelParams;
type FnLoadModel = unsafe extern "C" fn(*const c_char, ModelParams) -> *mut c_void;
type FnFreeModel = unsafe extern "C" fn(*mut c_void);
type FnCtxDefaultParams = unsafe extern "C" fn() -> ContextParams;
type FnNewContext = unsafe extern "C" fn(*mut c_void, ContextParams) -> *mut c_void;
type FnFree = unsafe extern "C" fn(*mut c_void);
type FnGetCtxModel = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnGetCtxVocab = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnTokenize = unsafe extern "C" fn(*const c_void, *const c_char, i32, *mut i32, i32, bool, bool) -> i32;
type FnTokenToPiece = unsafe extern "C" fn(*const c_void, i32, *mut c_char, i32, i32, bool) -> i32;
type FnVocabIsEog = unsafe extern "C" fn(*const c_void, i32) -> bool;
type FnVocabBos = unsafe extern "C" fn(*const c_void) -> i32;
type FnBatchGetOne = unsafe extern "C" fn(*mut i32, i32) -> Batch;
type FnBatchFree = unsafe extern "C" fn(Batch);
type FnDecode = unsafe extern "C" fn(*mut c_void, Batch) -> i32;
type FnGetLogits = unsafe extern "C" fn(*mut c_void, i32) -> *mut f32;
type FnNVocab = unsafe extern "C" fn(*const c_void) -> i32;
type FnSamplerChainDefault = unsafe extern "C" fn() -> SamplerChainParams;
type FnSamplerChainInit = unsafe extern "C" fn(SamplerChainParams) -> *mut c_void;
type FnSamplerInitTopK = unsafe extern "C" fn(i32) -> *mut c_void;
type FnSamplerInitTopP = unsafe extern "C" fn(f32, usize) -> *mut c_void;
type FnSamplerInitMinP = unsafe extern "C" fn(f32, usize) -> *mut c_void;
type FnSamplerInitTemp = unsafe extern "C" fn(f32) -> *mut c_void;
type FnSamplerInitDist = unsafe extern "C" fn(u32) -> *mut c_void;
type FnSamplerInitGreedy = unsafe extern "C" fn() -> *mut c_void;
type FnSamplerChainAdd = unsafe extern "C" fn(*mut c_void, *mut c_void);
type FnSamplerFree = unsafe extern "C" fn(*mut c_void);
type FnSamplerAccept = unsafe extern "C" fn(*mut c_void, i32);
type FnSamplerSample = unsafe extern "C" fn(*mut c_void, *mut c_void, i32) -> i32;
type FnSamplerReset = unsafe extern "C" fn(*mut c_void);
type FnBatchExtInit = unsafe extern "C" fn(*mut c_void) -> *mut c_void;
type FnBatchExtFree = unsafe extern "C" fn(*mut c_void);
type FnBatchExtClear = unsafe extern "C" fn(*mut c_void);
type FnBatchExtAddToken = unsafe extern "C" fn(*mut c_void, i32, i32) -> i32;
type FnBatchExtSetPos = unsafe extern "C" fn(*mut c_void, i32, *const i32) -> bool;
type FnBatchExtSetOutputLogits = unsafe extern "C" fn(*mut c_void, i32, bool) -> bool;
type FnProcess = unsafe extern "C" fn(*mut c_void, i32, *mut c_void) -> i32;
type FnMemoryClear = unsafe extern "C" fn(*mut c_void, bool);
type FnModelNLayer = unsafe extern "C" fn(*const c_void) -> i32;
type FnGetMemory = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Batch {
    n_tokens: i32,
    token: *mut i32,
    embd: *mut f32,
    pos: *mut i32,
    n_seq_id: *mut i32,
    seq_id: *mut *mut i32,
    logits: *mut i8,
}

pub struct Api {
    _llama: libloading::Library,
    _ggml: libloading::Library,
    _base: libloading::Library,
    backend_init: FnBackendInit,
    backend_free: FnBackendFree,
    load_all_from_path: FnLoadAllFromPath,
    model_default: FnModelDefaultParams,
    load_model: FnLoadModel,
    free_model: FnFreeModel,
    ctx_default: FnCtxDefaultParams,
    new_context: FnNewContext,
    free: FnFree,
    get_ctx_model: FnGetCtxModel,
    get_ctx_vocab: FnGetCtxVocab,
    tokenize: FnTokenize,
    token_to_piece: FnTokenToPiece,
    vocab_is_eog: FnVocabIsEog,
    vocab_bos: FnVocabBos,
    pub(crate) batch_get_one: FnBatchGetOne,
    pub(crate) batch_free: FnBatchFree,
    pub(crate) decode: FnDecode,
    get_logits: FnGetLogits,
    n_vocab: FnNVocab,
    pub(crate) sampler_chain_default: FnSamplerChainDefault,
    pub(crate) sampler_chain_init: FnSamplerChainInit,
    sampler_init_top_k: FnSamplerInitTopK,
    sampler_init_top_p: FnSamplerInitTopP,
    sampler_init_min_p: FnSamplerInitMinP,
    sampler_init_temp: FnSamplerInitTemp,
    sampler_init_dist: FnSamplerInitDist,
    pub(crate) sampler_init_greedy: FnSamplerInitGreedy,
    pub(crate) sampler_chain_add: FnSamplerChainAdd,
    pub(crate) sampler_free: FnSamplerFree,
    pub(crate) sampler_accept: FnSamplerAccept,
    pub(crate) sampler_sample: FnSamplerSample,
    sampler_reset: FnSamplerReset,
    pub(crate) memory_clear: FnMemoryClear,
    pub(crate) get_memory: FnGetMemory,
    #[allow(dead_code)]
    model_n_layer: FnModelNLayer,
    pub(crate) batch_ext_init: FnBatchExtInit,
    pub(crate) batch_ext_free: FnBatchExtFree,
    pub(crate) batch_ext_clear: FnBatchExtClear,
    pub(crate) batch_ext_add_token: FnBatchExtAddToken,
    pub(crate) batch_ext_set_pos: FnBatchExtSetPos,
    pub(crate) batch_ext_set_output_logits: FnBatchExtSetOutputLogits,
    pub(crate) process: FnProcess,
}

unsafe impl Send for Api {}
unsafe impl Sync for Api {}

static API: OnceLock<Option<Api>> = OnceLock::new();

/// The engine directory: next to the exe in production builds, or the
/// `qa/llama_test/vulkan` folder during development when set via env.
pub fn engine_dir() -> Option<PathBuf> {
    if let Ok(p) = std::env::var("OPENSLAVE_ENGINE_DIR") {
        let p = PathBuf::from(p);
        if p.exists() {
            return Some(p);
        }
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for c in [dir.join("engine"), dir.join("resources").join("engine"), dir.to_path_buf()] {
                if c.join("llama.dll").exists() {
                    return Some(c);
                }
            }
        }
    }
    for name in ["dory", "vulkan"] {
        let dev = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").join("qa").join("llama_test").join(name);
        if dev.join("llama.dll").exists() {
            return Some(dev);
        }
    }
    None
}

pub fn api() -> Option<&'static Api> {
    API.get_or_init(load_api).as_ref()
}

fn load_api() -> Option<Api> {
    let dir = engine_dir()?;
    let dir = dir.canonicalize().unwrap_or(dir);
    // Make the engine directory searchable for the backend DLLs it loads itself.
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let w: Vec<u16> = dir.as_os_str().encode_wide().chain(std::iter::once(0)).collect();
        extern "system" {
            fn SetDllDirectoryW(lp_path: *const u16) -> i32;
        }
        unsafe {
            SetDllDirectoryW(w.as_ptr());
        }
    }
    unsafe {
        let base_path = dir.join("ggml-base.dll");
        let ggml_path = dir.join("ggml.dll");
        let llama_path = dir.join("llama.dll");
        if !llama_path.exists() {
            return None;
        }
        let base = libloading::Library::new(&base_path).ok()?;
        let ggml = libloading::Library::new(&ggml_path).ok()?;
        let llama = libloading::Library::new(&llama_path).ok()?;
        macro_rules! sym {
            ($lib:expr, $name:literal, $ty:ty) => {{
                let s = $lib.get::<$ty>(concat!($name, "\0").as_bytes()).ok()?;
                *s
            }};
        }
        let api = Api {
            backend_init: sym!(llama, "llama_backend_init", FnBackendInit),
            backend_free: sym!(llama, "llama_backend_free", FnBackendFree),
            load_all_from_path: sym!(ggml, "ggml_backend_load_all_from_path", FnLoadAllFromPath),
            model_default: sym!(llama, "llama_model_default_params", FnModelDefaultParams),
            load_model: sym!(llama, "llama_model_load_from_file", FnLoadModel),
            free_model: sym!(llama, "llama_model_free", FnFreeModel),
            ctx_default: sym!(llama, "llama_context_default_params", FnCtxDefaultParams),
            new_context: sym!(llama, "llama_init_from_model", FnNewContext),
            free: sym!(llama, "llama_free", FnFree),
            get_ctx_model: sym!(llama, "llama_get_model", FnGetCtxModel),
            get_ctx_vocab: sym!(llama, "llama_model_get_vocab", FnGetCtxVocab),
            tokenize: sym!(llama, "llama_tokenize", FnTokenize),
            token_to_piece: sym!(llama, "llama_token_to_piece", FnTokenToPiece),
            vocab_is_eog: sym!(llama, "llama_vocab_is_eog", FnVocabIsEog),
            vocab_bos: sym!(llama, "llama_vocab_bos", FnVocabBos),
            batch_get_one: sym!(llama, "llama_batch_get_one", FnBatchGetOne),
            batch_free: sym!(llama, "llama_batch_free", FnBatchFree),
            decode: sym!(llama, "llama_decode", FnDecode),
            get_logits: sym!(llama, "llama_get_logits_ith", FnGetLogits),
            n_vocab: sym!(llama, "llama_vocab_n_tokens", FnNVocab),
            sampler_chain_default: sym!(llama, "llama_sampler_chain_default_params", FnSamplerChainDefault),
            sampler_chain_init: sym!(llama, "llama_sampler_chain_init", FnSamplerChainInit),
            sampler_init_top_k: sym!(llama, "llama_sampler_init_top_k", FnSamplerInitTopK),
            sampler_init_top_p: sym!(llama, "llama_sampler_init_top_p", FnSamplerInitTopP),
            sampler_init_min_p: sym!(llama, "llama_sampler_init_min_p", FnSamplerInitMinP),
            sampler_init_temp: sym!(llama, "llama_sampler_init_temp", FnSamplerInitTemp),
            sampler_init_dist: sym!(llama, "llama_sampler_init_dist", FnSamplerInitDist),
            sampler_init_greedy: sym!(llama, "llama_sampler_init_greedy", FnSamplerInitGreedy),
            sampler_chain_add: sym!(llama, "llama_sampler_chain_add", FnSamplerChainAdd),
            sampler_free: sym!(llama, "llama_sampler_free", FnSamplerFree),
            sampler_accept: sym!(llama, "llama_sampler_accept", FnSamplerAccept),
            sampler_sample: sym!(llama, "llama_sampler_sample", FnSamplerSample),
            sampler_reset: sym!(llama, "llama_sampler_reset", FnSamplerReset),
            memory_clear: sym!(llama, "llama_memory_clear", FnMemoryClear),
            get_memory: sym!(llama, "llama_get_memory", FnGetMemory),
            model_n_layer: sym!(llama, "llama_model_n_layer", FnModelNLayer),
            batch_ext_init: sym!(llama, "llama_batch_ext_init", FnBatchExtInit),
            batch_ext_free: sym!(llama, "llama_batch_ext_free", FnBatchExtFree),
            batch_ext_clear: sym!(llama, "llama_batch_ext_clear", FnBatchExtClear),
            batch_ext_add_token: sym!(llama, "llama_batch_ext_add_token", FnBatchExtAddToken),
            batch_ext_set_pos: sym!(llama, "llama_batch_ext_set_pos", FnBatchExtSetPos),
            batch_ext_set_output_logits: sym!(llama, "llama_batch_ext_set_output_logits", FnBatchExtSetOutputLogits),
            process: sym!(llama, "llama_process", FnProcess),
            _llama: llama,
            _ggml: ggml,
            _base: base,
        };
        (api.backend_init)();
        let dir_c = CString::new(dir.to_string_lossy().as_bytes()).ok()?;
        (api.load_all_from_path)(dir_c.as_ptr());
        Some(api)
    }
}

pub fn init_backend() {
    if api().is_none() {
        eprintln!("OpenSlave: bundled inference engine not found (llama.dll missing from engine dir)");
    }
}

pub fn shutdown_backend() {
    if let Some(Some(a)) = API.get() {
        unsafe { (a.backend_free)() };
    }
}

/// Load a GGUF model onto the GPU.
pub fn load_model(path: &Path, gpu_layers: i32, overrides: &[(&str, &str)]) -> Option<*mut c_void> {
    let a = api()?;
    let c_path = CString::new(path.to_string_lossy().as_bytes()).ok()?;
    static EMPTY: [KvOverride; 1] = [KvOverride { tag: 0, key: [0; 128], u: KvUnion { val_i64: 0, val_f64: 0.0, val_bool: false, val_str: [0; 128] } }];
    let mut ovs: Vec<KvOverride> = Vec::new();
    let mut keys: Vec<CString> = Vec::new();
    let mut vals: Vec<CString> = Vec::new();
    for (k, v) in overrides {
        let kc = CString::new(*k).ok()?;
        let vc = CString::new(*v).ok()?;
        // typed values: int:N, float:N, bool:1 / str:value; bare numbers parse as int
        let mut o = if let Some(rest) = v.strip_prefix("int:") {
            kv_int(k, rest.parse::<i64>().unwrap_or(0))
        } else if let Some(rest) = v.strip_prefix("float:") {
            kv_float(k, rest.parse::<f64>().unwrap_or(0.0))
        } else if let Some(rest) = v.strip_prefix("bool:") {
            kv_bool(k, rest == "1" || rest == "true")
        } else if let Some(rest) = v.strip_prefix("str:") {
            kv_str(k, rest)
        } else if let Ok(n) = v.parse::<i64>() {
            kv_int(k, n)
        } else {
            kv_str(k, v)
        };
        put(&mut o.key, k);
        keys.push(kc);
        vals.push(vc);
        ovs.push(o);
    }
    ovs.push(KvOverride::default());
    unsafe {
        let mut p = (a.model_default)();
        p.n_gpu_layers = gpu_layers;
        p.load_mode = LLAMA_LOAD_MODE_NONE;
        if !ovs.is_empty() {
            p.kv_overrides = ovs.as_ptr();
        } else {
            p.kv_overrides = EMPTY.as_ptr();
        }
        let m = (a.load_model)(c_path.as_ptr(), p);
        if m.is_null() {
            return None;
        }
        Some(m)
    }
}

pub fn free_model(m: *mut c_void) {
    if let Some(a) = api() {
        unsafe { (a.free_model)(m) };
    }
}

#[derive(Clone, Debug)]
pub struct GenConfig {
    pub n_ctx: u32,
    pub n_batch: u32,
    pub n_ubatch: u32,
    pub flash_attn: bool,
    pub kv_q8: bool,
    pub kv_fp8: bool,
    pub temperature: f32,
    pub top_p: f32,
    pub top_k: i32,
    pub min_p: f32,
    pub seed: u32,
    pub greedy: bool,
}

impl Default for GenConfig {
    fn default() -> Self {
        Self {
            n_ctx: DEFAULT_CTX,
            n_batch: 2048,
            n_ubatch: 512,
            flash_attn: true,
            kv_q8: false,
            kv_fp8: true,
            temperature: 0.7,
            top_p: 0.9,
            top_k: 40,
            min_p: 0.05,
            seed: 0,
            greedy: false,
        }
    }
}

pub struct Context {
    pub ctx: *mut c_void,
    pub model: *mut c_void,
    pub n_vocab: i32,
    pub n_ctx: u32,
    pub n_batch: u32,
    pub vocab: *mut c_void,
}

unsafe impl Send for Context {}

impl Context {
    pub fn new(model: *mut c_void, cfg: &GenConfig) -> Option<Context> {
        let a = api()?;
        unsafe {
            let mut p = (a.ctx_default)();
            p.n_ctx = cfg.n_ctx;
            p.n_batch = cfg.n_batch;
            p.n_ubatch = cfg.n_ubatch;
            p.n_seq_max = 1;
            p.n_threads = 4;
            p.n_threads_batch = 4;
            p.flash_attn_type = if cfg.flash_attn { LLAMA_FLASH_ATTN_TYPE_ENABLED } else { 0 };
            // FP8 E4M3 KV cache is the default (half of f16, same size as q8_0
            // but with the faster native FP8 flash-attention path). `kv_fp8`
            // selects FP8, `kv_q8` keeps q8_0, otherwise f16.
            p.type_k = if cfg.kv_fp8 {
                GGML_TYPE_F8_E4M3
            } else if cfg.kv_q8 {
                GGML_TYPE_Q8_0
            } else {
                GGML_TYPE_F16
            };
            p.type_v = if cfg.kv_fp8 {
                GGML_TYPE_F8_E4M3
            } else if cfg.kv_q8 {
                GGML_TYPE_Q8_0
            } else {
                GGML_TYPE_F16
            };
            let ctx = (a.new_context)(model, p);
            if ctx.is_null() {
                return None;
            }
            let vocab = (a.get_ctx_vocab)(model);
            let n_vocab = (a.n_vocab)(vocab as *const c_void);
            Some(Context { ctx, model, n_vocab, n_ctx: cfg.n_ctx, n_batch: cfg.n_batch, vocab })
        }
    }

    pub fn reset(&self) {
        if let Some(a) = api() {
            unsafe {
                let mem = (a.get_memory)(self.ctx);
                (a.memory_clear)(mem, true);
            }
        }
    }

    pub fn tokenize(&self, text: &str, add_special: bool) -> Vec<i32> {
        let Some(a) = api() else { return vec![] };
        let c = CString::new(text.replace('\0', "")).unwrap_or_default();
        let mut buf = vec![0i32; text.len() + 64];
        let n = unsafe {
            (a.tokenize)(self.vocab as *const c_void, c.as_ptr(), c.as_bytes().len() as i32, buf.as_mut_ptr(), buf.len() as i32, add_special, true)
        };
        if n < 0 {
            return vec![];
        }
        buf.truncate(n as usize);
        buf
    }

    pub fn token_text(&self, id: i32) -> String {
        let Some(a) = api() else { return String::new() };
        let mut buf = [0u8; 256];
        let n = unsafe {
            (a.token_to_piece)(self.vocab as *const c_void, id, buf.as_mut_ptr() as *mut c_char, buf.len() as i32, 0, true)
        };
        if n < 0 {
            return String::new();
        }
        String::from_utf8_lossy(&buf[..n as usize]).to_string()
    }

    pub fn is_eog(&self, id: i32) -> bool {
        let Some(a) = api() else { return true };
        unsafe { (a.vocab_is_eog)(self.vocab as *const c_void, id) }
    }

    pub fn bos(&self) -> i32 {
        let Some(a) = api() else { return 1 };
        unsafe { (a.vocab_bos)(self.vocab as *const c_void) }
    }

    /// Run a token list through the model in batch_ext chunks (no legacy
    /// `llama_batch_get_one` / `llama_batch_free` — the fork deprecates them and
    /// their free path crashes on the get_one layout). Each chunk sets explicit
    /// positions; only the very last token of the list requests logits unless
    /// `all_logits` is set. Returns true on success.
    fn process_tokens(&self, toks: &[i32], start_pos: i32, all_logits: bool) -> bool {
        let Some(a) = api() else { return false };
        unsafe {
            let b = (a.batch_ext_init)(self.ctx);
            if b.is_null() {
                return false;
            }
            let n = toks.len();
            let mut ok = true;
            for (i, &t) in toks.iter().enumerate() {
                if (a.batch_ext_add_token)(b, 0, t) != i as i32 {
                    ok = false;
                    break;
                }
                let pos = start_pos + i as i32;
                (a.batch_ext_set_pos)(b, i as i32, &pos);
                (a.batch_ext_set_output_logits)(b, i as i32, all_logits || i + 1 == n);
            }
            if ok {
                let r = (a.process)(self.ctx, 1, b);
                ok = r == 0;
            }
            (a.batch_ext_free)(b);
            ok
        }
    }

    /// Run the prompt through the model and generate up to `max_tokens` tokens.
    /// Calls `on_token` for every answer-text delta (the text after any
    /// `<think>` block) and returns the full generated text including thinking.
    pub fn generate(
        &self,
        prompt: &str,
        max_tokens: usize,
        cfg: &GenConfig,
        on_token: &mut dyn FnMut(&str, &str),
        should_stop: &dyn Fn() -> bool,
    ) -> String {
        let Some(a) = api() else { return String::new() };
        self.reset();
        let mut toks = self.tokenize(prompt, true);
        if toks.is_empty() {
            toks = vec![self.bos()];
        }
        if toks.len() as u32 >= self.n_ctx {
            let drop = toks.len() as u32 - self.n_ctx + 64;
            toks.drain(0..drop as usize);
        }
        let n_prompt = toks.len();
        let batch = cfg.n_batch.max(1) as usize;
        let mut pos = 0usize;
        while pos < n_prompt {
            let end = (pos + batch).min(n_prompt);
            if !self.process_tokens(&toks[pos..end], pos as i32, false) {
                return String::new();
            }
            pos = end;
        }
        // Build the sampler chain.
        let chain = unsafe {
            let c = (a.sampler_chain_init)((a.sampler_chain_default)());
            if c.is_null() {
                return String::new();
            }
            if cfg.greedy {
                (a.sampler_chain_add)(c, (a.sampler_init_greedy)());
            } else {
                (a.sampler_chain_add)(c, (a.sampler_init_top_k)(cfg.top_k));
                (a.sampler_chain_add)(c, (a.sampler_init_top_p)(cfg.top_p, 1));
                (a.sampler_chain_add)(c, (a.sampler_init_min_p)(cfg.min_p, 1));
                (a.sampler_chain_add)(c, (a.sampler_init_temp)(cfg.temperature));
                (a.sampler_chain_add)(c, (a.sampler_init_dist)(cfg.seed));
            }
            c
        };
        let mut raw = String::new();
        let mut sent = String::new();
        let mut n_generated = 0usize;
        let mut next_tok = unsafe { (a.sampler_sample)(chain, self.ctx, -1) };
        let ext = unsafe { (a.batch_ext_init)(self.ctx) };
        while !ext.is_null() {
            if next_tok < 0 || self.is_eog(next_tok) || n_generated >= max_tokens || should_stop() {
                break;
            }
            unsafe { (a.sampler_accept)(chain, next_tok) };
            let piece = self.token_text(next_tok);
            raw.push_str(&piece);
            // The prompt opens a <think> block, so nothing is shown to the user
            // until the closing </think> tag arrives.
            let answer = crate::engine::chat::streaming_answer(&raw, true);
            if answer.starts_with(sent.as_str()) {
                if answer.len() > sent.len() {
                    let at = sent.len();
                    let mut b = at;
                    while b < answer.len() && !answer.is_char_boundary(b) {
                        b += 1;
                    }
                    let delta = answer[b..].to_string();
                    sent = answer;
                    on_token(&delta, &raw);
                }
            } else {
                // A partial tag on the boundary retracted text; keep the stream
                // monotonic by re-emitting the new answer suffix.
                let delta = answer.clone();
                sent = answer;
                if !delta.is_empty() {
                    on_token(&delta, &raw);
                }
            }
            n_generated += 1;
            let pos = (n_prompt + n_generated - 1) as i32;
            let ok = unsafe {
                (a.batch_ext_clear)(ext);
                (a.batch_ext_add_token)(ext, 0, next_tok);
                (a.batch_ext_set_pos)(ext, 0, &pos);
                (a.batch_ext_set_output_logits)(ext, 0, true);
                (a.process)(self.ctx, 1, ext) == 0
            };
            if !ok {
                break;
            }
            next_tok = unsafe { (a.sampler_sample)(chain, self.ctx, -1) };
        }
        if !ext.is_null() {
            unsafe { (a.batch_ext_free)(ext) };
        }
        unsafe { (a.sampler_free)(chain) };
        let _ = (a.get_logits, self.n_vocab, a.batch_get_one, a.batch_free, a.decode);
        raw
    }
}
impl Drop for Context {
    fn drop(&mut self) {
        if let Some(a) = api() {
            unsafe { (a.free)(self.ctx) };
        }
    }
}

/// Check that the bundled engine can be loaded (DLLs present and answer).
pub fn engine_available() -> bool {
    api().is_some()
}

/// Context default overrides for the RX 9070 XT tuned path.
pub fn tuned_overrides() -> Vec<(String, String)> {
    vec![
        ("dory2.num_loops".into(), DEFAULT_LOOPS.to_string()),
        ("dory2.recurrent_kv_cache_mode".into(), "last_loop".into()),
    ]
}

pub fn revert_overrides() -> Vec<(String, String)> {
    vec![]
}

#[allow(dead_code)]
pub fn cstr_to_string(p: *const c_char) -> String {
    if p.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(p).to_string_lossy().to_string() }
}
