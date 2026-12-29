//! GPU detection for the built-in "Default" AI engine.
//!
//! Enumerates GPUs through Vulkan (`vulkan-1.dll`, present on every Windows
//! install with a GPU driver) so the app knows the adapter name, vendor, VRAM
//! size and device type before it tries to load the 16 GB model set. The same
//! VRAM figure is also read from the registry as a fallback so detection works
//! even when the Vulkan loader is broken.

use serde::Serialize;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct GpuInfo {
    pub name: String,
    pub vendor: String,
    pub vendor_id: u32,
    pub device_id: u32,
    /// Total VRAM in MiB.
    pub vram_mb: u64,
    /// True for discrete / external GPUs.
    pub discrete: bool,
    /// Backend the inference engine uses on this machine ("vulkan").
    pub backend: String,
    /// True when this is the card the tuned kernels target (RX 9070 XT).
    pub tuned: bool,
    /// Human readable one-liner for the settings panel.
    pub device: String,
    /// Adapter class label.
    pub arch: String,
}

pub fn detect() -> Option<GpuInfo> {
    let mut info = detect_vulkan()?;
    if info.vram_mb == 0 {
        info.vram_mb = registry_vram_mb(&info.name).unwrap_or(0);
    }
    let tuned = is_rx9070xt(&info);
    let arch = if tuned {
        "RDNA4 (gfx1201)".into()
    } else if info.vendor_id == 0x1002 {
        "AMD RDNA (Vulkan)".into()
    } else if info.vendor_id == 0x10de {
        "NVIDIA (Vulkan)".into()
    } else if info.vendor_id == 0x8086 {
        "Intel (Vulkan)".into()
    } else {
        "Vulkan GPU".into()
    };
    info.tuned = tuned;
    info.arch = arch;
    info.backend = "vulkan".into();
    info.device = format!(
        "{} · {:.1} GB VRAM · {}",
        info.name,
        info.vram_mb as f64 / 1024.0,
        if tuned { "RX 9070 XT tuned kernels" } else { "Vulkan backend" }
    );
    Some(info)
}

fn is_rx9070xt(info: &GpuInfo) -> bool {
    let n = info.name.to_lowercase();
    (n.contains("9070") && n.contains("xt")) || (info.vendor_id == 0x1002 && info.device_id == 0x7550)
}

fn vendor_name(id: u32) -> String {
    match id {
        0x1002 => "AMD".into(),
        0x10de => "NVIDIA".into(),
        0x8086 => "Intel".into(),
        0x5143 => "Qualcomm".into(),
        0x1414 => "Microsoft".into(),
        _ => format!("0x{id:04x}"),
    }
}

// ---------------------------------------------------------------------------
// Vulkan enumeration (works without the Vulkan SDK: loads vulkan-1.dll)
// ---------------------------------------------------------------------------
#[cfg(windows)]
mod vk {
    use std::ffi::c_void;

    pub const VK_API_VERSION_1_1: u32 = (1 << 22) | (1 << 12);

    #[repr(C)]
    pub struct VkApplicationInfo {
        pub s_type: i32,
        pub p_next: *const c_void,
        pub p_application_name: *const u8,
        pub application_version: u32,
        pub p_engine_name: *const u8,
        pub engine_version: u32,
        pub api_version: u32,
    }

    #[repr(C)]
    pub struct VkInstanceCreateInfo {
        pub s_type: i32,
        pub p_next: *const c_void,
        pub flags: u32,
        pub p_application_info: *const VkApplicationInfo,
        pub enabled_layer_count: u32,
        pub pp_enabled_layer_names: *const *const u8,
        pub enabled_extension_count: u32,
        pub pp_enabled_extension_names: *const *const u8,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct VkPhysicalDeviceProperties {
        pub api_version: u32,
        pub driver_version: u32,
        pub vendor_id: u32,
        pub device_id: u32,
        pub device_type: u32,
        pub device_name: [u8; 256],
        pub pipeline_cache_uuid: [u8; 16],
        pub limits: [u8; 504],
        pub sparse_properties: [u8; 20],
        pub reserved: [u8; 16],
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct VkMemoryType {
        pub property_flags: u32,
        pub heap_index: u32,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    pub struct VkMemoryHeap {
        pub size: u64,
        pub flags: u32,
    }

    #[repr(C)]
    pub struct VkMemoryProperties {
        pub memory_type_count: u32,
        pub memory_types: [VkMemoryType; 32],
        pub memory_heap_count: u32,
        pub memory_heaps: [VkMemoryHeap; 16],
    }

    pub const VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT: u32 = 0x1;

    #[derive(Clone, Debug)]
    pub struct Dev {
        pub name: String,
        pub vendor_id: u32,
        pub device_id: u32,
        pub device_type: u32,
        pub vram_bytes: u64,
    }

    pub fn enumerate() -> Option<Vec<Dev>> {
        // SAFETY: plain C ABI calls into vulkan-1.dll; handles are validated before use.
        unsafe {
            let lib = libloading::Library::new("vulkan-1.dll").ok()?;
            type PfnGetInstanceProcAddr = unsafe extern "system" fn(*mut c_void, *const u8) -> *const c_void;
            let gipa: PfnGetInstanceProcAddr = {
                let s = lib.get::<*const c_void>(b"vkGetInstanceProcAddr\0").ok()?;
                std::mem::transmute(*s)
            };

            type FnCreateInstance =
                unsafe extern "system" fn(*const VkInstanceCreateInfo, *const c_void, *mut *mut c_void) -> i32;
            type FnDestroyInstance = unsafe extern "system" fn(*mut c_void);
            type FnEnumPhys = unsafe extern "system" fn(*mut c_void, *mut u32, *mut *mut c_void) -> i32;
            type FnGetProps = unsafe extern "system" fn(*mut c_void, *mut VkPhysicalDeviceProperties);
            type FnGetMemProps = unsafe extern "system" fn(*mut c_void, *mut VkMemoryProperties);

            // Instance-level functions must be resolved through a real VkInstance:
            // vkGetInstanceProcAddr(NULL, ...) returns null for everything except
            // global commands, which made the old code jump to 0x0.
            let create_instance: FnCreateInstance = {
                let p = gipa(std::ptr::null_mut(), b"vkCreateInstance\0".as_ptr());
                if p.is_null() {
                    return None;
                }
                std::mem::transmute(p)
            };

            let app_name = b"OpenSlave\0";
            let engine_name = b"OpenSlave\0";
            let app = VkApplicationInfo {
                s_type: 0,
                p_next: std::ptr::null(),
                p_application_name: app_name.as_ptr(),
                application_version: 1,
                p_engine_name: engine_name.as_ptr(),
                engine_version: 1,
                api_version: VK_API_VERSION_1_1,
            };
            let ci = VkInstanceCreateInfo {
                s_type: 1,
                p_next: std::ptr::null(),
                flags: 0,
                p_application_info: &app,
                enabled_layer_count: 0,
                pp_enabled_layer_names: std::ptr::null(),
                enabled_extension_count: 0,
                pp_enabled_extension_names: std::ptr::null(),
            };
            let mut instance: *mut c_void = std::ptr::null_mut();
            let res = create_instance(&ci, std::ptr::null(), &mut instance);
            if res != 0 || instance.is_null() {
                return None;
            }
            let resolve = |name: &[u8]| -> *const c_void { gipa(instance, name.as_ptr()) };
            let destroy_ptr = resolve(b"vkDestroyInstance\0");
            let enum_ptr = resolve(b"vkEnumeratePhysicalDevices\0");
            let props_ptr = resolve(b"vkGetPhysicalDeviceProperties\0");
            let mem_ptr = resolve(b"vkGetPhysicalDeviceMemoryProperties\0");
            if destroy_ptr.is_null() || enum_ptr.is_null() || props_ptr.is_null() || mem_ptr.is_null() {
                if !destroy_ptr.is_null() {
                    let destroy_instance: FnDestroyInstance = std::mem::transmute(destroy_ptr);
                    destroy_instance(instance);
                }
                return None;
            }
            let destroy_instance: FnDestroyInstance = std::mem::transmute(destroy_ptr);
            let enum_phys: FnEnumPhys = std::mem::transmute(enum_ptr);
            let get_props: FnGetProps = std::mem::transmute(props_ptr);
            let get_mem_props: FnGetMemProps = std::mem::transmute(mem_ptr);
            let mut count: u32 = 0;
            if enum_phys(instance, &mut count, std::ptr::null_mut()) != 0 || count == 0 {
                destroy_instance(instance);
                return None;
            }
            let mut devices: Vec<*mut c_void> = vec![std::ptr::null_mut(); count as usize];
            if enum_phys(instance, &mut count, devices.as_mut_ptr()) != 0 {
                destroy_instance(instance);
                return None;
            }
            let mut out = Vec::new();
            for dev in devices.into_iter().take(count as usize) {
                if dev.is_null() {
                    continue;
                }
                let mut props: VkPhysicalDeviceProperties = std::mem::zeroed();
                get_props(dev, &mut props);
                let end = props.device_name.iter().position(|&c| c == 0).unwrap_or(props.device_name.len());
                let name = String::from_utf8_lossy(&props.device_name[..end]).to_string();
                let mut mem: VkMemoryProperties = std::mem::zeroed();
                get_mem_props(dev, &mut mem);
                let mut vram: u64 = 0;
                for i in 0..mem.memory_type_count.min(32) as usize {
                    let t = mem.memory_types[i];
                    if t.property_flags & VK_MEMORY_PROPERTY_DEVICE_LOCAL_BIT != 0 {
                        let h = mem.memory_heaps[t.heap_index.min(15) as usize];
                        vram = vram.max(h.size);
                    }
                }
                if vram == 0 {
                    for h in mem.memory_heaps.iter().take(mem.memory_heap_count.min(16) as usize) {
                        vram = vram.max(h.size);
                    }
                }
                out.push(Dev {
                    name,
                    vendor_id: props.vendor_id,
                    device_id: props.device_id,
                    device_type: props.device_type,
                    vram_bytes: vram,
                });
            }
            destroy_instance(instance);
            Some(out)
        }
    }
}

#[cfg(not(windows))]
mod vk {
    #[derive(Clone, Debug)]
    pub struct Dev {
        pub name: String,
        pub vendor_id: u32,
        pub device_id: u32,
        pub device_type: u32,
        pub vram_bytes: u64,
    }
    pub fn enumerate() -> Option<Vec<Dev>> {
        None
    }
}

fn detect_vulkan() -> Option<GpuInfo> {
    let devs = vk::enumerate()?;
    let best = devs.iter().max_by_key(|d| ((d.device_type == 2) as u8 as u64, d.vram_bytes)).cloned()?;
    Some(GpuInfo {
        name: best.name.clone(),
        vendor: vendor_name(best.vendor_id),
        vendor_id: best.vendor_id,
        device_id: best.device_id,
        vram_mb: best.vram_bytes / (1024 * 1024),
        discrete: best.device_type == 2,
        backend: "vulkan".into(),
        tuned: false,
        device: String::new(),
        arch: String::new(),
    })
}

// ---------------------------------------------------------------------------
// Fallback VRAM lookup from the display adapter registry key.
// ---------------------------------------------------------------------------
#[cfg(windows)]
fn registry_vram_mb(name_hint: &str) -> Option<u64> {
    use windows_sys::Win32::System::Registry::*;
    let hk = HKEY_LOCAL_MACHINE;
    let base = wide(r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}");
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(hk, base.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let needle = name_hint.to_lowercase();
        let mut idx = 0u32;
        let mut buf = [0u16; 256];
        let mut best: Option<u64> = None;
        loop {
            let mut len = buf.len() as u32;
            let r = RegEnumKeyExW(
                key,
                idx,
                buf.as_mut_ptr(),
                &mut len,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if r != 0 {
                break;
            }
            idx += 1;
            let sub = String::from_utf16_lossy(&buf[..len as usize]);
            if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
                continue;
            }
            let path = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{sub}");
            let wpath = wide(&path);
            let mut k: HKEY = std::ptr::null_mut();
            if RegOpenKeyExW(hk, wpath.as_ptr(), 0, KEY_READ, &mut k) != 0 {
                continue;
            }
            let mut desc_buf = [0u16; 512];
            let mut desc_len = (desc_buf.len() * 2) as u32;
            let desc_name = wide("DriverDesc");
            let dr = RegQueryValueExW(
                k,
                desc_name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                desc_buf.as_mut_ptr() as *mut u8,
                &mut desc_len,
            );
            let desc = if dr == 0 {
                String::from_utf16_lossy(&desc_buf[..(desc_len as usize / 2).saturating_sub(1)]).to_lowercase()
            } else {
                String::new()
            };
            if !needle.is_empty() && !desc.contains(&needle) && !desc.is_empty() {
                RegCloseKey(k);
                continue;
            }
            let mem_name = wide("HardwareInformation.qwMemorySize");
            let mut mem: u64 = 0;
            let mut mem_len = 8u32;
            let mr = RegQueryValueExW(
                k,
                mem_name.as_ptr(),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                &mut mem as *mut u64 as *mut u8,
                &mut mem_len,
            );
            if mr == 0 && mem > 0 {
                best = Some(best.unwrap_or(0).max(mem / (1024 * 1024)));
            }
            RegCloseKey(k);
            if best.is_some() {
                break;
            }
        }
        RegCloseKey(key);
        best
    }
}

#[cfg(not(windows))]
fn registry_vram_mb(_name_hint: &str) -> Option<u64> {
    None
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Total system RAM in MiB — diagnostics only.
pub fn system_ram_mb() -> u64 {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::SystemInformation::*;
        let mut st: MEMORYSTATUSEX = std::mem::zeroed();
        st.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut st) != 0 {
            return st.ullTotalPhys / (1024 * 1024);
        }
    }
    0
}
