//! AMD FidelityFX Frame Generation 3.x (2x) on host D3D12.
//!
//! Loads the user-supplied signed `amd_fidelityfx_framegeneration_dx12.dll`
//! from `VICTORY_FIDELITYFX_DIR` (or a `fidelityfx` folder beside
//! `victory.exe`), creates FidelityFX's frame-interpolation proxy swap chain,
//! and feeds it depth, motion vectors, jitter, camera parameters and a
//! HUD-less colour buffer on each present.
//!
//! No auto-downloaders, no unsigned binaries, and graceful fallback: if the
//! DLL is absent or `VICTORY_FSR_FRAMEGEN` is not `1`, plain presentation
//! runs unchanged with zero overhead.

use std::ffi::{CStr, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_HEAP_PROPERTIES, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_DIMENSION_TEXTURE2D, D3D12_RESOURCE_STATE_COMMON,
    D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE,
    D3D12_RESOURCE_STATE_DEPTH_READ, D3D12_RESOURCE_STATE_DEPTH_WRITE,
    D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
    D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
    D3D12_RESOURCE_STATES, ID3D12CommandQueue, ID3D12Device, ID3D12Resource,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_SWAP_CHAIN_DESC1, IDXGIFactory2, IDXGISwapChain3, IDXGISwapChain4,
};
use windows::core::Interface;

use crate::host::HostList;
use crate::resource::HostTexture;

/// The PC FidelityFX Frame Generation DLL (exports the five FFX API functions directly).
const DLL: &str = "amd_fidelityfx_framegeneration_dx12.dll";

const OK: u32 = 0;

// Description types (FidelityFX SDK 2.4.0, ffx_api_types.h / ffx_framegeneration.h).
const BACKEND_DX12: u64 = 0x2;
const GET_VERSIONS: u64 = 0x4;
const OVERRIDE_VERSION: u64 = 0x5;
const PROVIDER_VERSION: u64 = 0x6;
const CREATE: u64 = 0x2_0001;
const CONFIGURE: u64 = 0x2_0002;
const PREPARE: u64 = 0x2_000c;
const VERSION: u64 = 0x2_000e;
const SWAPCHAIN_CREATE: u64 = 0x3_0006;
const SWAPCHAIN_WAIT: u64 = 0x3_0007;
const SWAPCHAIN_KEY_VALUE: u64 = 0x3_0008;
const SWAPCHAIN_VERSION: u64 = 0x3_000b;

// Key for SWAPCHAIN_KEY_VALUE: frame pacing tuning.
const KEY_FRAME_PACING: u64 = 2;

// Resource description fields.
const TEXTURE_2D: u32 = 2;
const RGBA8_UNORM: u32 = 10;

// FfxApiResourceState bitflags.
const FFX_STATE_COMMON: u32 = 1 << 0;
const FFX_STATE_UNORDERED_ACCESS: u32 = 1 << 1;
const FFX_STATE_COMPUTE_READ: u32 = 1 << 2;
const FFX_STATE_PIXEL_READ: u32 = 1 << 3;
const FFX_STATE_COPY_SRC: u32 = 1 << 4;
const FFX_STATE_COPY_DEST: u32 = 1 << 5;
const FFX_STATE_RENDER_TARGET: u32 = 1 << 8;
const FFX_STATE_DEPTH_ATTACHMENT: u32 = 1 << 9;

// Frame generation create flags matching the upscaler's motion/depth bits:
// DISPLAY_RESOLUTION_MOTION_VECTORS (1<<1), MV_JITTER_CANCELLATION (1<<2),
// DEPTH_INVERTED (1<<3), DEPTH_INFINITE (1<<4).
const MOTION_DEPTH_FLAGS: u32 = (1 << 1) | (1 << 2) | (1 << 3) | (1 << 4);

// Optional debug overlay flags (`VICTORY_FSR_FRAMEGEN_DEBUG=1`).
const FG_DRAW_DEBUG_TEAR_LINES: u32 = 1 << 0;
const FG_DRAW_DEBUG_PACING_LINES: u32 = 1 << 4;

#[repr(C)]
struct Header {
    kind: u64,
    next: *mut Header,
}

fn header(kind: u64) -> Header {
    Header { kind, next: null_mut() }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    resource: *mut c_void,
    description: [u32; 8],
    state: u32,
}

impl Resource {
    const NONE: Self = Self {
        resource: null_mut(),
        description: [0; 8],
        state: 0,
    };
}

#[repr(C)]
struct Versions {
    header: Header,
    effect: u64,
    device: *mut c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const std::ffi::c_char,
}

#[repr(C)]
struct ProviderOverride {
    header: Header,
    id: u64,
}

#[repr(C)]
struct SwapchainDesc {
    header: Header,
    output: *mut *mut c_void,
    hwnd: HWND,
    desc: *const DXGI_SWAP_CHAIN_DESC1,
    fullscreen_desc: *const c_void,
    factory: *mut c_void,
    queue: *mut c_void,
}

#[repr(C)]
struct BackendDx12 {
    header: Header,
    device: *mut c_void,
}

#[repr(C)]
struct Version {
    header: Header,
    version: u32,
}

#[repr(C)]
struct Create {
    header: Header,
    flags: u32,
    display: [u32; 2],
    max_render: [u32; 2],
    format: u32,
}

type Callback = unsafe extern "C" fn(*mut Generate, *mut c_void) -> u32;

#[repr(C)]
struct Configure {
    header: Header,
    swapchain: *mut c_void,
    present_callback: *const c_void,
    present_user: *mut c_void,
    generate_callback: Option<Callback>,
    generate_user: *mut c_void,
    enabled: bool,
    allow_async: bool,
    hudless: Resource,
    flags: u32,
    only_generated: bool,
    rect: [i32; 4],
    id: u64,
}

#[repr(C)]
struct KeyValue {
    header: Header,
    key: u64,
    value: u64,
    ptr: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct PacingTuning {
    safety_margin_ms: f32,
    variance_factor: f32,
    allow_hybrid_spin: bool,
    hybrid_spin_time: u32,
    allow_wait_for_single_object_on_fence: bool,
}

impl PacingTuning {
    fn with_fence_waits(on: bool) -> Self {
        Self {
            safety_margin_ms: 0.1,
            variance_factor: 0.1,
            allow_hybrid_spin: false,
            hybrid_spin_time: 2,
            allow_wait_for_single_object_on_fence: on,
        }
    }
}

#[repr(C)]
struct Prepare {
    header: Header,
    id: u64,
    flags: u32,
    list: *mut c_void,
    render: [u32; 2],
    jitter: [f32; 2],
    scale: [f32; 2],
    time_ms: f32,
    reset: bool,
    camera: [f32; 4],
    depth: Resource,
    motion: Resource,
    camera_position: [f32; 3],
    camera_up: [f32; 3],
    camera_right: [f32; 3],
    camera_forward: [f32; 3],
}

#[repr(C)]
struct Generate {
    header: Header,
    list: *mut c_void,
    color: Resource,
    output: [Resource; 4],
    count: u32,
}

#[repr(C)]
struct ProviderVersion {
    header: Header,
    id: u64,
    name: *const std::ffi::c_char,
}

// Compile-time x64 ABI layout assertions matching FidelityFX SDK 2.4.0 headers.
const _: () = {
    use std::mem::offset_of;

    assert!(size_of::<Header>() == 16);
    assert!(size_of::<Resource>() == 48);
    assert!(offset_of!(Resource, description) == 8);
    assert!(offset_of!(Resource, state) == 40);
    assert!(size_of::<Versions>() == 56);
    assert!(offset_of!(Versions, count) == 32);
    assert!(offset_of!(Versions, ids) == 40);
    assert!(offset_of!(Versions, names) == 48);
    assert!(size_of::<ProviderOverride>() == 24);
    assert!(offset_of!(ProviderOverride, id) == 16);
    assert!(size_of::<SwapchainDesc>() == 64);
    assert!(offset_of!(SwapchainDesc, output) == 16);
    assert!(offset_of!(SwapchainDesc, desc) == 32);
    assert!(offset_of!(SwapchainDesc, queue) == 56);
    assert!(size_of::<Create>() == 40);
    assert!(offset_of!(Create, display) == 20);
    assert!(offset_of!(Create, max_render) == 28);
    assert!(size_of::<Configure>() == 144);
    assert!(offset_of!(Configure, generate_callback) == 40);
    assert!(offset_of!(Configure, generate_user) == 48);
    assert!(offset_of!(Configure, enabled) == 56);
    assert!(offset_of!(Configure, hudless) == 64);
    assert!(offset_of!(Configure, id) == 136);
    assert!(size_of::<KeyValue>() == 40);
    assert!(offset_of!(KeyValue, key) == 16);
    assert!(offset_of!(KeyValue, ptr) == 32);
    assert!(size_of::<PacingTuning>() == 20);
    assert!(offset_of!(PacingTuning, allow_hybrid_spin) == 8);
    assert!(offset_of!(PacingTuning, hybrid_spin_time) == 12);
    assert!(offset_of!(PacingTuning, allow_wait_for_single_object_on_fence) == 16);
    assert!(size_of::<Prepare>() == 232);
    assert!(offset_of!(Prepare, render) == 40);
    assert!(offset_of!(Prepare, jitter) == 48);
    assert!(offset_of!(Prepare, scale) == 56);
    assert!(offset_of!(Prepare, depth) == 88);
    assert!(offset_of!(Prepare, motion) == 136);
    assert!(offset_of!(Generate, color) == 24);
    assert!(offset_of!(Generate, output) == 72);
    assert!(offset_of!(Generate, count) == 264);
};

type CreateFn = unsafe extern "C" fn(*mut *mut c_void, *mut Header, *const c_void) -> u32;
type DestroyFn = unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> u32;
type CallFn = unsafe extern "C" fn(*mut *mut c_void, *mut Header) -> u32;

#[derive(Clone, Copy)]
struct Providers {
    generator: u64,
    swapchain: u64,
}

struct Api {
    create: CreateFn,
    destroy: DestroyFn,
    configure: CallFn,
    query: CallFn,
    dispatch: CallFn,
    providers: Providers,
}

// SAFETY: FidelityFX API function pointers and provider IDs are immutable.
unsafe impl Send for Api {}
// SAFETY: as above.
unsafe impl Sync for Api {}

static API: OnceLock<Api> = OnceLock::new();

/// Whether frame generation is currently armed on the presenter.
static ARMED: AtomicBool = AtomicBool::new(false);

/// Live user toggle (F4 while our window is focused; starts enabled).
static USER_ON: AtomicBool = AtomicBool::new(true);

/// Polls F4 (ignoring Alt+F4) when our process owns the foreground window.
/// Toggles `USER_ON` on rising edge and returns the current desired state.
fn user_enabled() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F4, VK_MENU};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId,
    };
    static DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: plain Win32 key state query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F4)) } < 0
        && unsafe { GetAsyncKeyState(i32::from(VK_MENU)) } >= 0;
    if !DOWN.swap(down, Ordering::Relaxed) && down {
        let mut process = 0u32;
        // SAFETY: plain Win32 foreground window query.
        unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
        if process == std::process::id() {
            let now = !USER_ON.fetch_xor(true, Ordering::Relaxed);
            tracing::info!(
                enabled = now,
                "FSR 3 frame generation: toggled via F4"
            );
            return now;
        }
    }
    USER_ON.load(Ordering::Relaxed)
}

/// Total frames presented by the proxy swap chain (including generated frames).
static SHOWN: AtomicU64 = AtomicU64::new(0);

// Periodic report counters.
static OVERWRITTEN: AtomicU64 = AtomicU64::new(0);
static WITHOUT: AtomicU64 = AtomicU64::new(0);
static GENERATED_FOR: AtomicU64 = AtomicU64::new(0);
static RESETS: AtomicU64 = AtomicU64::new(0);
static WAITED_US: AtomicU64 = AtomicU64::new(0);

fn fence_waits() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("VICTORY_FG_FENCE_WAIT").is_some_and(|v| v == "1"))
}

fn debug_flags() -> u32 {
    static FLAGS: OnceLock<u32> = OnceLock::new();
    *FLAGS.get_or_init(|| {
        if std::env::var_os("VICTORY_FSR_FRAMEGEN_DEBUG").is_some_and(|v| v == "1") {
            FG_DRAW_DEBUG_TEAR_LINES | FG_DRAW_DEBUG_PACING_LINES
        } else {
            0
        }
    })
}

/// Finds a built-in FidelityFX provider matching `version` (prefix if ending with `.`).
fn find_provider(query: CallFn, effect: u64, device: *mut c_void, version: &[u8]) -> Option<u64> {
    let mut count = 0u64;
    let mut versions = Versions {
        header: header(GET_VERSIONS),
        effect,
        device,
        count: &mut count,
        ids: null_mut(),
        names: null_mut(),
    };
    // SAFETY: a null context requests version enumeration; `count` is live.
    if unsafe { query(null_mut(), &mut versions.header) } != OK || !(1..=64).contains(&count) {
        return None;
    }
    let mut ids = vec![0u64; count as usize];
    let mut names = vec![null(); count as usize];
    versions.ids = ids.as_mut_ptr();
    versions.names = names.as_mut_ptr();
    // SAFETY: both arrays have capacity `count`.
    if unsafe { query(null_mut(), &mut versions.header) } != OK {
        return None;
    }
    ids.into_iter().zip(names).take(count as usize).find_map(|(id, name)| {
        if id == 0 || name.is_null() {
            return None;
        }
        // SAFETY: the API returns static NUL-terminated version names.
        let name = unsafe { CStr::from_ptr(name) }.to_bytes();
        let matches = if version.ends_with(b".") {
            name.starts_with(version)
        } else {
            name == version
        };
        matches.then_some(id)
    })
}

/// Loads AMD's signed `amd_fidelityfx_framegeneration_dx12.dll` from `dir`
/// and selects its built-in FSR 3.x frame generation and swap chain providers.
pub fn load(dir: &Path) -> Result<String, String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    };
    let path = std::path::absolute(dir.join(DLL)).map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err(format!("no {DLL} in {}", dir.display()));
    }
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: a NUL-terminated absolute path; searches only its own folder and System32.
    let module = unsafe {
        LoadLibraryExW(
            wide.as_ptr(),
            null_mut(),
            LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )
    };
    if module.is_null() {
        return Err(format!("{DLL} did not load ({})", std::io::Error::last_os_error()));
    }
    let find = |name: &CStr| {
        // SAFETY: a loaded module and a NUL-terminated symbol name.
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("{DLL} has no {}", name.to_string_lossy()))
    };
    // SAFETY: ffxQuery has the declared C ABI signature.
    let query = unsafe { std::mem::transmute::<*const c_void, CallFn>(find(c"ffxQuery")?) };
    let providers = Providers {
        generator: find_provider(query, CREATE, null_mut(), b"3.")
            .ok_or("no built-in FSR 3 frame generation provider in DLL")?,
        swapchain: find_provider(query, SWAPCHAIN_CREATE, null_mut(), b"3.")
            .ok_or("no built-in FSR 3 swap chain provider in DLL")?,
    };
    // SAFETY: FidelityFX API exports with their declared signatures.
    let api = unsafe {
        Api {
            create: std::mem::transmute::<*const c_void, CreateFn>(find(c"ffxCreateContext")?),
            destroy: std::mem::transmute::<*const c_void, DestroyFn>(find(c"ffxDestroyContext")?),
            configure: std::mem::transmute::<*const c_void, CallFn>(find(c"ffxConfigure")?),
            query,
            dispatch: std::mem::transmute::<*const c_void, CallFn>(find(c"ffxDispatch")?),
            providers,
        }
    };
    let _ = API.set(api);
    tracing::info!(dll = %path.display(), "FSR 3 frame generation: DLL loaded");
    Ok(path.display().to_string())
}

fn api() -> Option<&'static Api> {
    API.get()
}

/// Whether FSR 3 frame generation is enabled (DLL loaded).
pub fn enabled() -> bool {
    API.get().is_some()
}

/// Frames shown per rendered frame: 2 while frame generation is armed, else 1.
pub(crate) fn shown_per_frame() -> u32 {
    if ARMED.load(Ordering::Relaxed) { 2 } else { 1 }
}

/// Total frames shown by the proxy swap chain since startup.
#[allow(dead_code)]
pub(crate) fn shown_total() -> u64 {
    SHOWN.load(Ordering::Relaxed)
}

/// Upscale inputs captured from `fidelityfx::ffxDispatch` for the next present.
#[derive(Clone)]
pub(crate) struct Inputs {
    pub(crate) depth: Arc<HostTexture>,
    pub(crate) motion: Arc<HostTexture>,
    pub(crate) frame: crate::external::FrameInputs,
}

// SAFETY: D3D12 resources are free-threaded; the rest is plain data.
unsafe impl Send for Inputs {}
// SAFETY: as above.
unsafe impl Sync for Inputs {}

static SUBMITTED: Mutex<Option<Inputs>> = Mutex::new(None);

/// Records upscale inputs on `list`; they become visible for the next present
/// only when `list` is submitted on the host queue.
pub(crate) fn record(list: &HostList, inputs: Inputs) {
    list.defer_host(move || {
        if SUBMITTED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .replace(inputs.clone())
            .is_some()
        {
            OVERWRITTEN.fetch_add(1, Ordering::Relaxed);
        }
    });
}

fn take_inputs() -> Option<Inputs> {
    SUBMITTED.lock().unwrap_or_else(|e| e.into_inner()).take()
}

/// Converts a D3D12 resource state bitmask into FidelityFX's `FfxApiResourceState`.
fn ffx_state(state: u32) -> u32 {
    let s = D3D12_RESOURCE_STATES(state as i32);
    if s == D3D12_RESOURCE_STATE_COMMON {
        return FFX_STATE_COMMON;
    }
    let mut out = 0;
    if s.contains(D3D12_RESOURCE_STATE_UNORDERED_ACCESS) {
        out |= FFX_STATE_UNORDERED_ACCESS;
    }
    if s.contains(D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE) {
        out |= FFX_STATE_COMPUTE_READ;
    }
    if s.contains(D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE) {
        out |= FFX_STATE_PIXEL_READ;
    }
    if s.contains(D3D12_RESOURCE_STATE_COPY_SOURCE) {
        out |= FFX_STATE_COPY_SRC;
    }
    if s.contains(D3D12_RESOURCE_STATE_COPY_DEST) {
        out |= FFX_STATE_COPY_DEST;
    }
    if s.contains(D3D12_RESOURCE_STATE_RENDER_TARGET) {
        out |= FFX_STATE_RENDER_TARGET;
    }
    if s.contains(D3D12_RESOURCE_STATE_DEPTH_WRITE) || s.contains(D3D12_RESOURCE_STATE_DEPTH_READ) {
        out |= FFX_STATE_DEPTH_ATTACHMENT;
    }
    if out == 0 { FFX_STATE_COMMON } else { out }
}

fn wait_queued(proxy: &Context) -> u32 {
    let started = std::time::Instant::now();
    let code = proxy.dispatch(&mut header(SWAPCHAIN_WAIT));
    WAITED_US.fetch_add(started.elapsed().as_micros() as u64, Ordering::Relaxed);
    code
}

struct Context {
    api: &'static Api,
    handle: *mut c_void,
}

// SAFETY: the presenter's mutex serializes every use, including SDK callbacks during Present.
unsafe impl Send for Context {}

impl Context {
    fn create(api: &'static Api, desc: &mut Header) -> Result<Self, u32> {
        let mut ctx = Self { api, handle: null_mut() };
        // SAFETY: typed chain and handle slot live through the call.
        let code = unsafe { (api.create)(&mut ctx.handle, desc, null()) };
        if code == OK && !ctx.handle.is_null() { Ok(ctx) } else { Err(code) }
    }

    fn configure(&self, desc: &mut Configure) -> u32 {
        // SAFETY: live context and matching description.
        unsafe { (self.api.configure)(&mut { self.handle }, &mut desc.header) }
    }

    fn pace(&self, fence_waits: bool) -> u32 {
        static TUNINGS: std::sync::LazyLock<[PacingTuning; 2]> = std::sync::LazyLock::new(|| {
            [PacingTuning::with_fence_waits(false), PacingTuning::with_fence_waits(true)]
        });
        let tuning: *const PacingTuning = &TUNINGS[usize::from(fence_waits)];
        let mut desc = KeyValue {
            header: header(SWAPCHAIN_KEY_VALUE),
            key: KEY_FRAME_PACING,
            value: 0,
            ptr: tuning.cast_mut().cast(),
        };
        // SAFETY: proxy context and static tuning struct.
        unsafe { (self.api.configure)(&mut { self.handle }, &mut desc.header) }
    }

    fn dispatch(&self, desc: &mut Header) -> u32 {
        // SAFETY: live context and matching description.
        unsafe { (self.api.dispatch)(&mut { self.handle }, desc) }
    }

    fn provider(&self) -> String {
        let mut q = ProviderVersion {
            header: header(PROVIDER_VERSION),
            id: 0,
            name: null(),
        };
        // SAFETY: provider query on a live context.
        let code = unsafe { (self.api.query)(&mut { self.handle }, &mut q.header) };
        if code != OK || q.name.is_null() {
            return String::new();
        }
        // SAFETY: static NUL-terminated string owned by the SDK.
        unsafe { CStr::from_ptr(q.name) }.to_string_lossy().into_owned()
    }
}

impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: owned context, destroyed after queued presents have finished.
        unsafe { (self.api.destroy)(&mut self.handle, null()) };
    }
}

struct Generator {
    context: Context,
    generated: AtomicU64,
    error: AtomicU32,
}

/// Callback invoked by FidelityFX's proxy swap chain during Present to generate the interpolated frame.
unsafe extern "C" fn generate(desc: *mut Generate, user: *mut c_void) -> u32 {
    // SAFETY: `user` is our boxed `Generator`; `desc` is owned by the SDK for this call.
    let g = unsafe { &*user.cast::<Generator>() };
    // SAFETY: as above.
    let code = unsafe { (g.context.api.dispatch)(&mut { g.context.handle }, desc.cast()) };
    if code == OK {
        // SAFETY: `desc` is live; SDK records how many frames were generated.
        let count = unsafe { std::ptr::addr_of!((*desc).count).read() };
        g.generated.fetch_add(u64::from(count), Ordering::Relaxed);
    } else {
        g.error.store(code, Ordering::Relaxed);
    }
    code
}

/// Frame generation state owned by `Presenter`.
pub(crate) struct Presentation {
    api: &'static Api,
    generator_provider: u64,
    proxy: Context,
    generator: Option<Box<Generator>>,
    key: Option<([u32; 2], [u32; 2], u32)>,
    armed: bool,
    next_id: u64,
    continuous: u64,
    last_frame: u64,
    base_presents: u32,
    logged: bool,
    hudless: Option<(ID3D12Resource, [u32; 2])>,
    hudless_kept: bool,
    shown_count: u32,
}

impl Presentation {
    /// Creates FidelityFX's proxy swap chain for `hwnd` in place of a plain DXGI swap chain.
    /// Returns `None` if frame generation is not loaded, format is unsupported, or creation fails.
    pub(crate) fn create(
        factory: &IDXGIFactory2,
        queue: &ID3D12CommandQueue,
        hwnd: HWND,
        desc: &DXGI_SWAP_CHAIN_DESC1,
    ) -> Option<(IDXGISwapChain3, Self)> {
        let api = api()?;
        if desc.Format != DXGI_FORMAT_R8G8B8A8_UNORM {
            tracing::warn!(
                format = desc.Format.0,
                "FSR 3 frame generation: only RGBA8_UNORM swap chains supported; presenting plainly"
            );
            return None;
        }
        let mut version = Version {
            header: header(SWAPCHAIN_VERSION),
            version: 4 << 22,
        };
        let mut provider = ProviderOverride {
            header: Header {
                kind: OVERRIDE_VERSION,
                next: &mut version.header,
            },
            id: api.providers.swapchain,
        };
        let mut output = null_mut();
        let mut args = SwapchainDesc {
            header: Header {
                kind: SWAPCHAIN_CREATE,
                next: &mut provider.header,
            },
            output: &mut output,
            hwnd,
            desc,
            fullscreen_desc: null(),
            factory: factory.as_raw(),
            queue: queue.as_raw(),
        };
        let proxy = Context::create(api, &mut args.header)
            .inspect_err(|code| {
                tracing::warn!(code, "FSR 3 frame generation: proxy swap chain creation failed; off");
            })
            .ok()?;
        if output.is_null() {
            return None;
        }
        // SAFETY: SDK returned an owned IDXGISwapChain4 reference.
        let swap_chain = unsafe { IDXGISwapChain4::from_raw(output) }.cast().ok()?;
        let proxy_provider = proxy.provider();
        let waits = fence_waits();
        let pace_code = proxy.pace(waits);
        tracing::info!(
            provider = proxy_provider,
            width = desc.Width,
            height = desc.Height,
            fence_waits = waits,
            pace_code,
            "FSR 3 frame generation: proxy swap chain active (2x)"
        );
        Some((
            swap_chain,
            Self {
                api,
                generator_provider: api.providers.generator,
                proxy,
                generator: None,
                key: None,
                armed: false,
                next_id: 0,
                continuous: 0,
                last_frame: 0,
                base_presents: 0,
                logged: false,
                hudless: None,
                hudless_kept: false,
                shown_count: 0,
            },
        ))
    }

    /// Disables frame generation and waits for queued proxy presents (called before ResizeBuffers
    /// or when a frame has no upscale inputs).
    pub(crate) fn disable(&mut self, chain: &IDXGISwapChain3) {
        if !self.armed {
            return;
        }
        if let Some(g) = &self.generator {
            let code = g.context.configure(&mut self.config(chain, false, [0; 2]));
            if code != OK {
                tracing::warn!(code, "FSR 3 frame generation: disable configure failed");
            }
        }
        let _ = wait_queued(&self.proxy);
        self.armed = false;
        ARMED.store(false, Ordering::Release);
    }

    fn config(&self, chain: &IDXGISwapChain3, armed: bool, display: [u32; 2]) -> Configure {
        let generator = self.generator.as_deref().filter(|_| armed);
        Configure {
            header: header(CONFIGURE),
            swapchain: chain.as_raw(),
            present_callback: null(),
            present_user: null_mut(),
            generate_callback: generator.map(|_| generate as Callback),
            generate_user: generator.map_or(null_mut(), |g| std::ptr::from_ref(g).cast_mut().cast()),
            enabled: armed,
            allow_async: false,
            hudless: match &self.hudless {
                Some((texture, size)) if armed && self.hudless_kept && *size == display => {
                    Resource {
                        resource: texture.as_raw(),
                        description: [TEXTURE_2D, RGBA8_UNORM, size[0], size[1], 1, 1, 0, 0],
                        state: FFX_STATE_COMPUTE_READ,
                    }
                }
                _ => Resource::NONE,
            },
            flags: debug_flags(),
            only_generated: false,
            rect: [0, 0, display[0] as i32, display[1] as i32],
            id: self.next_id,
        }
    }

    /// Copies a HUD-less RGBA8 source texture (either the Series S base plane before HUD
    /// compositing, or the back buffer before our F3 stats panel) into a compute-readable
    /// texture so FidelityFX excludes UI/panel pixels from optical flow interpolation.
    pub(crate) fn keep_hudless(
        &mut self,
        device: &ID3D12Device,
        list: &HostList,
        src: &ID3D12Resource,
        src_state: D3D12_RESOURCE_STATES,
        size: [u32; 2],
    ) {
        use crate::host::transition;
        self.hudless_kept = false;
        // SAFETY: live resource.
        let desc = unsafe { src.GetDesc() };
        if desc.Format != DXGI_FORMAT_R8G8B8A8_UNORM
            || desc.Width != u64::from(size[0])
            || desc.Height != size[1]
        {
            return;
        }
        let reuse = self.hudless.as_ref().is_some_and(|(_, s)| *s == size);
        if !reuse {
            self.hudless = hudless_texture(device, size).map(|t| (t, size));
        }
        let Some((texture, _)) = &self.hudless else { return };
        let mut before = Vec::with_capacity(2);
        if src_state != D3D12_RESOURCE_STATE_COPY_SOURCE {
            before.push(transition(src, src_state, D3D12_RESOURCE_STATE_COPY_SOURCE));
        }
        if reuse {
            before.push(transition(
                texture,
                D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
                D3D12_RESOURCE_STATE_COPY_DEST,
            ));
        }
        let mut after = Vec::with_capacity(2);
        if src_state != D3D12_RESOURCE_STATE_COPY_SOURCE {
            after.push(transition(src, D3D12_RESOURCE_STATE_COPY_SOURCE, src_state));
        }
        after.push(transition(
            texture,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE,
        ));
        // SAFETY: open list; both textures live with matching size and format.
        unsafe {
            if !before.is_empty() {
                list.list.ResourceBarrier(&before);
            }
            list.list.CopyResource(texture, src);
            list.list.ResourceBarrier(&after);
        }
        list.keep(texture);
        self.hudless_kept = true;
    }

    /// Dispatches `PREPARE` into `list` and configures FidelityFX for this present.
    /// Returns `true` if frame generation is active for this present.
    pub(crate) fn prepare(
        &mut self,
        chain: &IDXGISwapChain3,
        device: &ID3D12Device,
        list: &HostList,
        display: [u32; 2],
        frame: u64,
    ) -> bool {
        if frame.is_multiple_of(300) && frame > 0 {
            let take = |c: &AtomicU64| c.swap(0, Ordering::Relaxed);
            tracing::info!(
                frame,
                generated_for = take(&GENERATED_FOR),
                without_upscale = take(&WITHOUT),
                upscales_overwritten = take(&OVERWRITTEN),
                resets = take(&RESETS),
                waited_ms = take(&WAITED_US) / 1000,
                "FSR 3 frame generation: presents since last report"
            );
        }
        if !user_enabled() {
            let _ = take_inputs();
            self.disable(chain);
            return false;
        }
        let Some(input) = take_inputs()
            .filter(|i| i.frame.render.into_iter().zip(display).all(|(r, d)| r > 0 && r <= d))
        else {
            WITHOUT.fetch_add(1, Ordering::Relaxed);
            self.disable(chain);
            return false;
        };
        let flags = input.frame.flags & MOTION_DEPTH_FLAGS;
        let key = (display, input.frame.render, flags);
        if self.key != Some(key) {
            self.renew(chain, device, key);
        }
        let Some(g) = &self.generator else { return false };
        let code = g.context.configure(&mut self.config(chain, true, display));
        if code != OK {
            tracing::warn!(code, "FSR 3 frame generation: configure failed");
            self.disable(chain);
            return false;
        }
        let reset = input.frame.reset || !self.armed || self.last_frame + 1 != frame;
        let depth_state = input.depth.state.load(Ordering::Acquire);
        let motion_state = input.motion.state.load(Ordering::Acquire);
        let depth = Resource {
            resource: input.depth.texture.as_raw(),
            description: input.frame.depth_desc,
            state: ffx_state(depth_state),
        };
        let motion = Resource {
            resource: input.motion.texture.as_raw(),
            description: input.frame.motion_desc,
            state: ffx_state(motion_state),
        };
        list.keep(&input.depth.texture);
        list.keep(&input.motion.texture);
        let mut prepare = Prepare {
            header: header(PREPARE),
            id: self.next_id,
            flags: debug_flags(),
            list: list.list.as_raw(),
            render: input.frame.render,
            jitter: input.frame.jitter,
            scale: input.frame.motion_scale,
            time_ms: input.frame.frame_time_ms,
            reset,
            camera: input.frame.camera,
            depth,
            motion,
            // Legacy FSR 3.x does not consume world-space camera basis vectors.
            camera_position: [0.0; 3],
            camera_up: [0.0, 1.0, 0.0],
            camera_right: [1.0, 0.0, 0.0],
            camera_forward: [0.0, 0.0, 1.0],
        };
        self.armed = true;
        ARMED.store(true, Ordering::Release);
        let code = g.context.dispatch(&mut prepare.header);
        if code != OK {
            tracing::warn!(code, "FSR 3 frame generation: prepare dispatch failed");
            self.disable(chain);
            return false;
        }
        self.last_frame = frame;
        self.next_id += 1;
        self.continuous += u64::from(!reset);
        GENERATED_FOR.fetch_add(1, Ordering::Relaxed);
        RESETS.fetch_add(u64::from(reset), Ordering::Relaxed);
        if self.next_id == 1 {
            let screen = display;
            tracing::info!(
                frame,
                render = ?input.frame.render,
                ?screen,
                hudless = self.hudless_kept,
                depth_state = format_args!("{depth_state:#x}"),
                motion_state = format_args!("{motion_state:#x}"),
                "FSR 3 frame generation: first frame prepared from depth and motion vectors"
            );
        }
        true
    }

    fn renew(
        &mut self,
        chain: &IDXGISwapChain3,
        device: &ID3D12Device,
        key: ([u32; 2], [u32; 2], u32),
    ) {
        self.disable(chain);
        self.generator = None;
        self.key = Some(key);
        self.next_id = 0;
        self.continuous = 0;
        let _ = wait_queued(&self.proxy);
        // SAFETY: live proxy swap chain serialized by Presenter's mutex.
        self.base_presents = unsafe { chain.GetLastPresentCount() }.unwrap_or(0);
        let (screen, render, flags) = key;
        let mut backend = BackendDx12 {
            header: header(BACKEND_DX12),
            device: device.as_raw(),
        };
        let mut version = Version {
            header: Header {
                kind: VERSION,
                next: &mut backend.header,
            },
            version: (4 << 22) | 2,
        };
        let mut provider = ProviderOverride {
            header: Header {
                kind: OVERRIDE_VERSION,
                next: &mut version.header,
            },
            id: self.generator_provider,
        };
        let mut args = Create {
            header: Header {
                kind: CREATE,
                next: &mut provider.header,
            },
            flags,
            display: screen,
            max_render: render,
            format: RGBA8_UNORM,
        };
        match Context::create(self.api, &mut args.header) {
            Ok(context) => {
                let provider = context.provider();
                if provider.starts_with("3.") {
                    tracing::info!(
                        provider,
                        ?screen,
                        ?render,
                        flags = format_args!("{flags:#x}"),
                        "FSR 3 frame generation: generator context created"
                    );
                    self.generator = Some(Box::new(Generator {
                        context,
                        generated: AtomicU64::new(0),
                        error: AtomicU32::new(0),
                    }));
                } else {
                    tracing::warn!(provider, "FSR 3 frame generation: unexpected provider; off");
                }
            }
            Err(code) => {
                tracing::warn!(code, ?screen, ?render, "FSR 3 frame generation: generator creation failed");
            }
        }
    }

    /// Updates `SHOWN` from the proxy swap chain's present count (includes generated frames).
    pub(crate) fn count_shown(&mut self, chain: &IDXGISwapChain3) {
        // SAFETY: live proxy swap chain serialized by Presenter's mutex.
        let count = unsafe { chain.GetLastPresentCount() }.unwrap_or(self.shown_count);
        let delta = if count >= self.shown_count { count - self.shown_count } else { count };
        SHOWN.fetch_add(u64::from(delta), Ordering::Relaxed);
        self.shown_count = count;
    }

    /// Checks callback errors and logs once steady frame generation is confirmed.
    pub(crate) fn presented(&mut self, chain: &IDXGISwapChain3, frame: u64) {
        let Some(g) = &self.generator else { return };
        let error = g.error.load(Ordering::Relaxed);
        if error != OK {
            tracing::warn!(error, "FSR 3 frame generation: callback failed; disabling");
            self.disable(chain);
        } else if !self.logged && self.continuous >= 2 && g.generated.load(Ordering::Relaxed) >= 3 {
            let waited = self.proxy.dispatch(&mut header(SWAPCHAIN_WAIT));
            // SAFETY: live proxy swap chain.
            let presents = unsafe { chain.GetLastPresentCount() }
                .unwrap_or(0)
                .saturating_sub(self.base_presents);
            tracing::info!(
                frame,
                rendered = self.next_id,
                continuous = self.continuous,
                generated = g.generated.load(Ordering::Relaxed),
                presents,
                waited,
                "FSR 3 frame generation: generating frames (2x)"
            );
            self.logged = true;
        }
    }
}

fn hudless_texture(device: &ID3D12Device, size: [u32; 2]) -> Option<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(size[0]),
        Height: size[1],
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: DXGI_FORMAT_R8G8B8A8_UNORM,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        ..Default::default()
    };
    let mut texture: Option<ID3D12Resource> = None;
    // SAFETY: plain committed texture creation on the host device.
    let made = unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES {
                Type: D3D12_HEAP_TYPE_DEFAULT,
                ..Default::default()
            },
            crate::host::not_resident(),
            &desc,
            D3D12_RESOURCE_STATE_COPY_DEST,
            None,
            &mut texture,
        )
    }
    .and_then(|()| texture.as_ref().map_or(Ok(()), |t| crate::host::resident(device, t)));
    match made {
        Ok(()) => texture,
        Err(e) => {
            tracing::warn!(
                error = %e,
                ?size,
                "FSR 3 frame generation: could not allocate HUD-less texture"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_the_dll_frame_generation_stays_off() {
        let dir = std::env::temp_dir().join("victory-no-fsr3-framegen");
        let _ = std::fs::create_dir_all(&dir);
        assert!(load(&dir).unwrap_err().contains(DLL));
    }

    #[test]
    fn selects_the_builtin_three_provider_for_each_effect() {
        unsafe extern "C" fn query(ctx: *mut *mut c_void, desc: *mut Header) -> u32 {
            // SAFETY: find_provider passes its live Versions descriptor.
            let versions = unsafe { &mut *desc.cast::<Versions>() };
            if !ctx.is_null() || versions.header.kind != GET_VERSIONS || !versions.device.is_null() {
                return 1;
            }
            let provider_id = match versions.effect {
                CREATE => 31,
                SWAPCHAIN_CREATE => 32,
                _ => return 1,
            };
            // SAFETY: count is live; on the second call both arrays have two entries.
            unsafe {
                if versions.ids.is_null() && versions.names.is_null() {
                    *versions.count = 2;
                } else if *versions.count == 2
                    && !versions.ids.is_null()
                    && !versions.names.is_null()
                {
                    *versions.ids = 40;
                    *versions.ids.add(1) = provider_id;
                    *versions.names = c"4.0.2".as_ptr();
                    *versions.names.add(1) = c"3.1.6".as_ptr();
                } else {
                    return 1;
                }
            }
            OK
        }

        assert_eq!(find_provider(query, CREATE, null_mut(), b"3."), Some(31));
        assert_eq!(find_provider(query, SWAPCHAIN_CREATE, null_mut(), b"3."), Some(32));
    }

    #[test]
    fn d3d12_states_convert_to_ffx_states() {
        assert_eq!(ffx_state(0), FFX_STATE_COMMON);
        assert_eq!(ffx_state(0x8), FFX_STATE_UNORDERED_ACCESS);
        assert_eq!(ffx_state(0xC0), FFX_STATE_COMPUTE_READ | FFX_STATE_PIXEL_READ);
        assert_eq!(ffx_state(0x20), FFX_STATE_DEPTH_ATTACHMENT);
    }
}
