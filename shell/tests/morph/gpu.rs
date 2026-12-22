//! The MORPH shader against its twin on the CPU, on this computer's GPU:
//!     cd shell/tests/morph && rustc -O --edition 2021 gpu.rs -o /tmp/morph-gpu && /tmp/morph-gpu
#[allow(dead_code)]
#[path = "../../src/morph_engine.rs"]
mod morph_engine;
use morph_engine::*;
use std::ffi::{c_char, c_int, c_void, CStr};

extern "C" {
    fn dlopen(n: *const c_char, f: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, n: *const c_char) -> *const c_void;
}
type P = *mut c_void;

fn main() {
    unsafe {
        let (egl, gles) = (dlopen(c"libEGL.so.1".as_ptr(), 0x102), dlopen(c"libGLESv2.so.2".as_ptr(), 0x102));
        macro_rules! f { ($h:expr, $n:literal, $t:ty) => { std::mem::transmute::<*const c_void, $t>(dlsym($h, $n.as_ptr())) } }
        let dpy = f!(egl, c"eglGetPlatformDisplay", extern "C" fn(u32, P, *const isize) -> P)(0x31DD, std::ptr::null_mut(), std::ptr::null());
        let (mut a, mut b, mut n) = (0, 0, 0);
        assert!(f!(egl, c"eglInitialize", extern "C" fn(P, *mut i32, *mut i32) -> u32)(dpy, &mut a, &mut b) != 0);
        f!(egl, c"eglBindAPI", extern "C" fn(u32) -> u32)(0x30A0);
        let mut cfg: P = std::ptr::null_mut();
        let ca = [0x3040, 4, 0x3033, 1, 0x3038];
        assert!(f!(egl, c"eglChooseConfig", extern "C" fn(P, *const i32, *mut P, i32, *mut i32) -> u32)(dpy, ca.as_ptr(), &mut cfg, 1, &mut n) != 0);
        let (w, h) = (540usize, 1170usize);
        let sa = [0x3057, w as i32, 0x3056, h as i32, 0x3038];
        let sf = f!(egl, c"eglCreatePbufferSurface", extern "C" fn(P, P, *const i32) -> P)(dpy, cfg, sa.as_ptr());
        let xa = [0x3098, 2, 0x3038];
        let cx = f!(egl, c"eglCreateContext", extern "C" fn(P, P, P, *const i32) -> P)(dpy, cfg, std::ptr::null_mut(), xa.as_ptr());
        assert!(f!(egl, c"eglMakeCurrent", extern "C" fn(P, P, P, P) -> u32)(dpy, sf, sf, cx) != 0);
        println!("{:?}", CStr::from_ptr(f!(gles, c"glGetString", extern "C" fn(u32) -> *const c_char)(0x1F01)));
        let gpu = Gpu::new(&|n: &CStr| dlsym(gles, n.as_ptr())).expect("shader");
        let clear = f!(gles, c"glClear", extern "C" fn(u32));
        let color = f!(gles, c"glClearColor", extern "C" fn(f32, f32, f32, f32));
        let read = f!(gles, c"glReadPixels", extern "C" fn(i32, i32, i32, i32, u32, u32, P));
        let s = 1.25;
        let home = Input { w: 432.0, h: 936.0, time: "20:47".into(), sliders: [0.6, 0.4], toggles: vec![true, false, true, false, false, true], apps: 20, recents: 3, notifs: 2, ..Default::default() };
        let (mut px, mut cpu, mut worst, mut frames) = (vec![0u8; w * h * 4], Vec::new(), (0.0f64, String::new()), 0);
        let mut e = Engine::default();
        let mut check = |e: &Engine, i: &Input, what: String| {
            let l = e.layers(i);
            color(0.0, 0.0, 0.0, 1.0);
            clear(0x4000);
            gpu.draw(&l, s, (w as f32, h as f32), 0);
            read(0, 0, w as i32, h as i32, 0x1908, 0x1401, px.as_mut_ptr().cast());
            let (x0, y0, bw, bh) = raster(&l, s, w, h, &mut cpu);
            let mut diff = 0f64;
            let mut lit = 1f64;
            for y in 0..h {
                for x in 0..w {
                    // GL's first row is the bottom one
                    let g = px[((h - 1 - y) * w + x) * 4 + 1] as f64;
                    let c = if x >= x0 && x < x0 + bw && y >= y0 && y < y0 + bh { cpu[((y - y0) * bw + x - x0) * 4 + 1] as f64 } else { 0.0 };
                    diff += (g - c).abs();
                    lit += c;
                }
            }
            let d = diff / lit;
            if d > worst.0 { worst = (d, what); }
            frames += 1;
        };
        for x in 0..EXPR.len() as i32 {
            let i = Input { expr: x, ..home.clone() };
            for k in 0..12 { e.step(1.0 / 60.0, &i); if k % 4 == 0 { check(&e, &i, format!("{} {k}", EXPR[x as usize].name)); } }
        }
        for (n, i) in [Input { clock: true, ..home.clone() }, Input { hud: Some(0.4), ..home.clone() }, Input { peek: true, ..home.clone() }, Input { bot: 2, ..home.clone() }, Input { bot: 3, ..home.clone() }].into_iter().enumerate() {
            for k in 0..30 { e.voice(0.7); e.step(1.0 / 60.0, &i); if k % 5 == 0 { check(&e, &i, format!("use {n} {k}")); } }
            for _ in 0..90 { e.step(1.0 / 60.0, &home); }
        }
        for m in 1..=5 {
            for k in 1..10 { let i = Input { mode: m, open: true, drag: Some(k as f32 / 10.0), ..home.clone() }; e.step(1.0 / 60.0, &i); check(&e, &i, format!("surface {m} {k}")); }
            for _ in 0..90 { e.step(1.0 / 60.0, &home); }
        }
        println!("{frames} frames, GPU and CPU differ at most by {:.2} % of the light ({})", worst.0 * 100.0, worst.1);
        assert!(worst.0 < 0.03);
    }
}
