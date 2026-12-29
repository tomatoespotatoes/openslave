//! Built-in "Default" AI engine.
//!
//! # What it runs
//! * **Dory2.0-4B** (`netprojects/Nemotron-Labs-Dory2.0-4B-GGUF`, Q8_0 export of
//!   `nvidia/NVIDIA-Nemotron-Labs-Dory2.0-4B-BF16`) as the reasoning brain: a
//!   looped hybrid Gated Delta Product + attention model run with **4 recurrent
//!   loops**, **256k context**, Q8_0 KV cache on the tuned path and every
//!   weight resident in VRAM.
//! * **SmolVLM-500M-Instruct** (`runanywhere/SmolVLM-500M-Instruct-GGUF`, Q8_0
//!   text + F16 mmproj) as the image eye: any image attached to a message (or a
//!   screenshot from a tool) is captioned/understood by SmolVLM on the GPU, and
//!   the description is handed to Dory2 as text.
//!
//! # Engine architecture
//! OpenSlave embeds `llama.dll` + `ggml.dll` + `ggml-base.dll` + backend DLLs
//! built from the Dory2.0 llama.cpp branch (`shan18/llama.cpp@98738892f8`)
//! with the Vulkan backend plus the OpenSlave rectangular-GDN Vulkan patch
//! (`qa/engine-vulkan-rectangular-gdn.patch`), shipped in `engine/`. Models are
//! loaded with `load_mode = none` (no mmap, no mlock) directly onto the GPU
//! (`n_gpu_layers = -1`), so **no model bytes stay in normal RAM** — only the
//! app itself (a tiny Tauri shell plus the engine DLLs) lives there. On
//! machines with less than 16 GB of VRAM the Default engine refuses to load and
//! the app uses the custom OpenAI/Anthropic provider path instead.
//!
//! # Accelerated paths
//! * **RX 9070 XT (gfx1201, RDNA4) — tuned path.** Vulkan backend with custom
//!   kernels: the gated-delta-net scan supports rectangular state (`S_k=64`,
//!   `S_v=32` for Dory2) using `KHR_cooperative_matrix`, subgroup-clustered
//!   reduce and fp16 accumulation, flash-attn on, Q8_0 KV cache
//!   (`type_k = type_v = q8_0`), 4 loops with `recurrent_kv_cache_mode =
//!   last_loop`, 2048-token batch, 512 ubatch, 256k context.
//! * **Other Vulkan GPUs — normal path.** Same Vulkan backend with generic
//!   settings (f16 KV, 512 batch, 256 ubatch) so any 16 GB Vulkan GPU runs the
//!   Default engine.
//! * **CPU — slow fallback** (kept working for development; the Default setting
//!   reports a warning).

pub mod chat;
pub mod gpu;
pub mod llama;
pub mod manager;
pub mod vision;

use std::path::{Path, PathBuf};

pub use manager::{EngineManager, EngineStatus};

/// How much VRAM the Default model set needs, in MiB (Dory2 Q8 ~4.2 GB, KV q8_0
/// 256k ~3.2 GB / f16 ~6.1 GB, SmolVLM + mmproj ~0.6 GB, Vulkan runtime
/// headroom ~1.5 GB).
pub const REQUIRED_VRAM_MB: u64 = 15_360;

/// Context window for the Default engine.
pub const DEFAULT_CTX: u32 = 262_144;
/// Loop count for Dory2 (the model is trained for K=1..4; 4 is best quality).
pub const DEFAULT_LOOPS: u32 = 4;

#[derive(Clone, Debug)]
pub struct LayerSpec {
    /// "M" = linear attention (GDP), "*" = full attention, "-" = MLP.
    pub kind: char,
    pub physical: usize,
}

#[derive(Clone, Debug, Default)]
pub struct DoryPlan {
    pub n_input: usize,
    pub n_recurrent: usize,
    pub n_output: usize,
    pub layers: Vec<LayerSpec>,
}

/// Physical layer mapping for Dory2.0-4B: 14 input + 24 recurrent + 14 output.
/// The recurrent block (indices 14..38) is the one repeated K times.
pub fn dory_plan() -> DoryPlan {
    // 52 physical layers: 14 input -> 24 recurrent (repeated K times) -> 14 output.
    // M = Gated Delta Product (linear attention), * = full attention, - = MLP.
    let pattern = "M-M-M*-M-M-M*-M-M-M*-M-M-M*-M-M-M*-M-M-M-M*-M-M-M-M-";
    let chars: Vec<char> = pattern.chars().collect();
    let n = chars.len();
    let n_input = 14.min(n);
    let n_output = 14.min(n);
    let n_recurrent = n.saturating_sub(n_input + n_output);
    let layers = chars
        .iter()
        .enumerate()
        .map(|(i, c)| LayerSpec {
            kind: *c,
            physical: i,
        })
        .collect();
    DoryPlan {
        n_input,
        n_recurrent,
        n_output,
        layers,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dory_plan_matches_config() {
        let p = dory_plan();
        assert_eq!(p.layers.len(), 52, "Dory2.0-4B has 52 physical layers");
        assert_eq!(p.n_input, 14);
        assert_eq!(p.n_recurrent, 24, "the recurrent middle block has 24 layers");
        assert_eq!(p.n_output, 14);
        let m = p.layers.iter().filter(|l| l.kind == 'M').count();
        let s = p.layers.iter().filter(|l| l.kind == '*').count();
        let d = p.layers.iter().filter(|l| l.kind == '-').count();
        assert_eq!((m, s, d), (23, 6, 23), "23 GDP + 6 full-attn + 23 MLP layers");
    }
}

/// Paths of the files the Default engine needs, inside the model directory.
#[derive(Clone, Debug)]
pub struct ModelPaths {
    pub dir: PathBuf,
    pub dory: PathBuf,
    pub dory_ix: PathBuf,
    pub vision: PathBuf,
    pub mmproj: PathBuf,
    pub tok: PathBuf,
    pub dory_config: PathBuf,
    pub vision_config: PathBuf,
}

impl ModelPaths {
    pub fn new(dir: &Path) -> Self {
        Self {
            dir: dir.to_path_buf(),
            dory: dir.join("Dory2.0-4B-Q8_0.gguf"),
            dory_ix: dir.join("Dory2.0-4B-Q8_0.dory2.json"),
            vision: dir.join("SmolVLM-500M-Instruct-Q8_0.gguf"),
            mmproj: dir.join("mmproj-SmolVLM-500M-Instruct-f16.gguf"),
            tok: dir.join("dory2-tokenizer.json"),
            dory_config: dir.join("dory2-config.json"),
            vision_config: dir.join("smolvlm-config.json"),
        }
    }

    pub fn has_weights(&self) -> bool {
        self.dory.exists() && self.vision.exists() && self.mmproj.exists()
    }

    pub fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.dory.exists() {
            out.push("Dory2.0-4B-Q8_0.gguf");
        }
        if !self.vision.exists() {
            out.push("SmolVLM-500M-Instruct-Q8_0.gguf");
        }
        if !self.mmproj.exists() {
            out.push("mmproj-SmolVLM-500M-Instruct-f16.gguf");
        }
        out
    }
}

/// Approximate GGUF file sizes for the downloader progress UI.
pub mod download_files {
    pub const DORY_NAME: &str = "Dory2.0-4B-Q8_0.gguf";
    pub const DORY_URL: &str = "https://huggingface.co/netprojects/Nemotron-Labs-Dory2.0-4B-GGUF/resolve/main/Nemotron-Labs-Dory2.0-4B-Q8_0.gguf";
    pub const DORY_SIZE: u64 = 4_386_247_616;

    pub const VISION_NAME: &str = "SmolVLM-500M-Instruct-Q8_0.gguf";
    pub const VISION_URL: &str = "https://huggingface.co/runanywhere/SmolVLM-500M-Instruct-GGUF/resolve/main/SmolVLM-500M-Instruct-Q8_0.gguf";
    pub const VISION_SIZE: u64 = 436_806_912;

    pub const MMPROJ_NAME: &str = "mmproj-SmolVLM-500M-Instruct-f16.gguf";
    pub const MMPROJ_URL: &str = "https://huggingface.co/runanywhere/SmolVLM-500M-Instruct-GGUF/resolve/main/mmproj-SmolVLM-500M-Instruct-f16.gguf";
    pub const MMPROJ_SIZE: u64 = 199_468_800;
}
