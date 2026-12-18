// FemtoVG over libhybris EGL on an Android hwcomposer window, for vendor
// kernels with no DRM (Galaxy J2 Prime, Mali-T720 blob). EGL and the window
// come from /usr/local/hybris; everything is loaded at run time, so the same
// binary still starts with the software renderer when hybris is missing.
use std::ffi::{CStr, c_void};
use std::num::NonZeroU32;

use i_slint_core::platform::PlatformError;
use i_slint_core::renderer::DrawOutcome;
use i_slint_renderer_femtovg::FemtoVGRendererExt;

use crate::display::RenderingRotation;

type P = *mut c_void;
const EGL_NONE: i32 = 0x3038;

struct Egl {
    dpy: P,
    surf: P,
    ctx: P,
    make_current: unsafe extern "C" fn(P, P, P, P) -> u32,
    get_current: unsafe extern "C" fn() -> P,
    swap: unsafe extern "C" fn(P, P) -> u32,
    get_proc: unsafe extern "C" fn(*const nix::libc::c_char) -> P,
    gles: P,
}

fn dl(lib: &CStr) -> Result<P, String> {
    let h = unsafe { nix::libc::dlopen(lib.as_ptr(), nix::libc::RTLD_NOW | nix::libc::RTLD_GLOBAL) };
    if h.is_null() {
        let e = unsafe { CStr::from_ptr(nix::libc::dlerror()) };
        return Err(format!("{}: {}", lib.to_string_lossy(), e.to_string_lossy()));
    }
    Ok(h)
}

fn sym(h: P, name: &CStr) -> Result<P, String> {
    let p = unsafe { nix::libc::dlsym(h, name.as_ptr()) };
    if p.is_null() { Err(format!("missing {}", name.to_string_lossy())) } else { Ok(p) }
}

macro_rules! f {
    ($h:expr, $n:literal, $t:ty) => {
        unsafe { std::mem::transmute::<P, $t>(sym($h, $n)?) }
    };
}

impl Egl {
    fn new() -> Result<(Self, u32, u32), String> {
        let egl = dl(c"/usr/local/hybris/lib/libEGL.so.1")?;
        let gles = dl(c"/usr/local/hybris/lib/libGLESv2.so.2")?;
        let hwc = dl(c"/usr/local/hybris/lib/libj2hwc.so")?;
        let window: unsafe extern "C" fn() -> P = f!(hwc, c"j2_hwc_window", _);
        let get_display: unsafe extern "C" fn(P) -> P = f!(egl, c"eglGetDisplay", _);
        let init: unsafe extern "C" fn(P, *mut i32, *mut i32) -> u32 = f!(egl, c"eglInitialize", _);
        let choose: unsafe extern "C" fn(P, *const i32, *mut P, i32, *mut i32) -> u32 = f!(egl, c"eglChooseConfig", _);
        let bind_api: unsafe extern "C" fn(u32) -> u32 = f!(egl, c"eglBindAPI", _);
        let create_surf: unsafe extern "C" fn(P, P, P, *const i32) -> P = f!(egl, c"eglCreateWindowSurface", _);
        let create_ctx: unsafe extern "C" fn(P, P, P, *const i32) -> P = f!(egl, c"eglCreateContext", _);
        let query: unsafe extern "C" fn(P, P, i32, *mut i32) -> u32 = f!(egl, c"eglQuerySurface", _);
        let get_error: unsafe extern "C" fn() -> i32 = f!(egl, c"eglGetError", _);
        let swap_interval: unsafe extern "C" fn(P, i32) -> u32 = f!(egl, c"eglSwapInterval", _);
        let s = Self {
            dpy: std::ptr::null_mut(),
            surf: std::ptr::null_mut(),
            ctx: std::ptr::null_mut(),
            make_current: f!(egl, c"eglMakeCurrent", _),
            get_current: f!(egl, c"eglGetCurrentContext", _),
            swap: f!(egl, c"eglSwapBuffers", _),
            get_proc: f!(egl, c"eglGetProcAddress", _),
            gles,
        };
        unsafe {
            let win = window();
            if win.is_null() {
                return Err("no hwcomposer window".into());
            }
            let dpy = get_display(std::ptr::null_mut());
            let (mut ma, mut mi) = (0, 0);
            if init(dpy, &mut ma, &mut mi) == 0 {
                return Err(format!("eglInitialize 0x{:x}", get_error()));
            }
            bind_api(0x30A0); // EGL_OPENGL_ES_API
            let attrs = [
                0x3033, 0x0004, // SURFACE_TYPE = WINDOW
                0x3040, 0x0004, // RENDERABLE_TYPE = ES2
                0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, // R G B A
                0x3026, 8, // STENCIL
                EGL_NONE,
            ];
            let mut cfg: P = std::ptr::null_mut();
            let mut n = 0;
            if choose(dpy, attrs.as_ptr(), &mut cfg, 1, &mut n) == 0 || n < 1 {
                return Err(format!("eglChooseConfig 0x{:x}", get_error()));
            }
            let surf = create_surf(dpy, cfg, win, std::ptr::null());
            if surf.is_null() {
                return Err(format!("eglCreateWindowSurface 0x{:x}", get_error()));
            }
            let cattrs = [0x3098, 2, EGL_NONE]; // CONTEXT_CLIENT_VERSION 2
            let ctx = create_ctx(dpy, cfg, std::ptr::null_mut(), cattrs.as_ptr());
            if ctx.is_null() {
                return Err(format!("eglCreateContext 0x{:x}", get_error()));
            }
            if (s.make_current)(dpy, surf, surf, ctx) == 0 {
                return Err(format!("eglMakeCurrent 0x{:x}", get_error()));
            }
            // vsync on: swap waits for the panel instead of tearing
            swap_interval(dpy, if std::env::var_os("CHEIP_NO_VSYNC").is_some() { 0 } else { 1 });
            let (mut w, mut h) = (0, 0);
            query(dpy, surf, 0x3057, &mut w); // EGL_WIDTH
            query(dpy, surf, 0x3056, &mut h); // EGL_HEIGHT
            eprintln!("hybris EGL {ma}.{mi}, window {w}x{h}");
            Ok((Self { dpy, surf, ctx, ..s }, w as u32, h as u32))
        }
    }
}

unsafe impl i_slint_renderer_femtovg::opengl::OpenGLInterface for Egl {
    fn ensure_current(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        unsafe {
            if (self.get_current)() != self.ctx && (self.make_current)(self.dpy, self.surf, self.surf, self.ctx) == 0 {
                return Err("eglMakeCurrent failed".into());
            }
        }
        Ok(())
    }
    fn swap_buffers(&self) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        if unsafe { (self.swap)(self.dpy, self.surf) } == 0 {
            return Err("eglSwapBuffers failed".into());
        }
        Ok(())
    }
    fn resize(&self, _w: NonZeroU32, _h: NonZeroU32) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        Ok(())
    }
    fn get_proc_address(&self, name: &CStr) -> *const c_void {
        // the Android blob only gives extensions through eglGetProcAddress;
        // core GLES entry points come from libGLESv2 itself
        let p = unsafe { nix::libc::dlsym(self.gles, name.as_ptr()) };
        if !p.is_null() {
            return p;
        }
        unsafe { (self.get_proc)(name.as_ptr()) }
    }
}

pub struct FemtoVGHybrisRendererAdapter {
    renderer: i_slint_renderer_femtovg::FemtoVGRenderer<i_slint_renderer_femtovg::opengl::OpenGLBackend>,
    size: i_slint_core::api::PhysicalSize,
}

impl FemtoVGHybrisRendererAdapter {
    pub fn new(
        device_opener: &crate::DeviceOpener,
        requested_graphics_api: Option<&i_slint_core::graphics::RequestedGraphicsAPI>,
    ) -> Result<Box<dyn crate::fullscreenwindowadapter::FullscreenRenderer>, PlatformError> {
        let r = if std::env::var_os("CHEIP_FORCE_SW").is_some() { Err("CHEIP_FORCE_SW".to_string()) } else { Self::try_new() };
        match r {
            Ok(r) => {
                unsafe { std::env::set_var("CHEIP_RENDERER", "gpu") };
                eprintln!("Using FemtoVG OpenGL renderer on libhybris hwcomposer");
                Ok(r)
            }
            Err(e) => {
                eprintln!("GPU not available ({e}), using the software renderer");
                unsafe { std::env::set_var("CHEIP_RENDERER", "software") };
                crate::renderer::sw::SoftwareRendererAdapter::new(device_opener, requested_graphics_api)
            }
        }
    }

    fn try_new() -> Result<Box<dyn crate::fullscreenwindowadapter::FullscreenRenderer>, String> {
        let (egl, w, h) = Egl::new()?;
        let renderer = i_slint_renderer_femtovg::FemtoVGRenderer::new(egl).map_err(|e| e.to_string())?;
        Ok(Box::new(Self { renderer, size: i_slint_core::api::PhysicalSize::new(w, h) }))
    }
}

impl crate::fullscreenwindowadapter::FullscreenRenderer for FemtoVGHybrisRendererAdapter {
    fn as_core_renderer(&self) -> &dyn i_slint_core::renderer::Renderer {
        &self.renderer
    }
    fn render_and_present(&self, rotation: RenderingRotation) -> Result<DrawOutcome, PlatformError> {
        self.renderer.render_transformed(
            rotation.degrees(),
            rotation.translation_after_rotation(self.size),
            self.size,
        )
    }
    fn size(&self) -> i_slint_core::api::PhysicalSize {
        self.size
    }
}
