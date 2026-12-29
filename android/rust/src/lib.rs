//! Pure-Rust NativeActivity entry point: one render thread per window.
#![cfg(target_os = "android")]
use ash::{khr, vk};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::{sleep, spawn, JoinHandle};
use std::time::Duration;
use terraforge_render::Renderer;

/// Mirrors ANativeActivityCallbacks from <android/native_activity.h> (order matters).
#[repr(C)]
pub struct Callbacks {
    start_to_stop: [usize; 5], // start, resume, saveInstanceState, pause, stop
    destroy: Option<unsafe extern "C" fn(*mut Activity)>,
    focus: usize,
    window_created: Option<unsafe extern "C" fn(*mut Activity, *mut c_void)>,
    window_resized: usize,
    window_redraw: usize,
    window_destroyed: Option<unsafe extern "C" fn(*mut Activity, *mut c_void)>,
}

/// Leading field of ANativeActivity; the rest is never touched.
#[repr(C)]
pub struct Activity {
    callbacks: *mut Callbacks,
}

static RUNNING: AtomicBool = AtomicBool::new(false);
static THREAD: Mutex<Option<JoinHandle<()>>> = Mutex::new(None);

fn render_loop(window: usize) {
    let info = vk::AndroidSurfaceCreateInfoKHR::default().window(window as *mut _);
    let mut renderer: Option<Renderer> = None;
    while RUNNING.load(Ordering::SeqCst) {
        if renderer.is_none() {
            // SAFETY: stop() joins this thread before Android destroys the window.
            renderer = unsafe {
                Renderer::new(
                    khr::android_surface::NAME,
                    vk::Extent2D::default(),
                    |e, i| {
                        khr::android_surface::Instance::new(e, i)
                            .create_android_surface(&info, None)
                    },
                )
            }
            .ok();
        }
        if renderer.as_mut().map_or(true, |r| r.draw().is_err()) {
            renderer = None;
            sleep(Duration::from_millis(100));
        }
    }
}

fn stop() {
    RUNNING.store(false, Ordering::SeqCst);
    if let Some(t) = THREAD.lock().ok().and_then(|mut g| g.take()) {
        let _ = t.join();
    }
}

unsafe extern "C" fn created(_: *mut Activity, window: *mut c_void) {
    stop();
    RUNNING.store(true, Ordering::SeqCst);
    let window = window as usize;
    if let Ok(mut g) = THREAD.lock() {
        *g = Some(spawn(move || render_loop(window)));
    }
}

unsafe extern "C" fn destroyed(_: *mut Activity, _: *mut c_void) {
    stop();
}

unsafe extern "C" fn finished(_: *mut Activity) {
    stop();
}

/// # Safety
/// Called by Android with a valid ANativeActivity.
#[no_mangle]
pub unsafe extern "C" fn ANativeActivity_onCreate(
    activity: *mut Activity,
    _: *mut c_void,
    _: usize,
) {
    let c = &mut *(*activity).callbacks;
    c.window_created = Some(created);
    c.window_destroyed = Some(destroyed);
    c.destroy = Some(finished);
}
