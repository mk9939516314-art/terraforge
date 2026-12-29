//! Pure-Rust NativeActivity entry point: one render thread per window.
#![cfg(target_os = "android")]
use ash::{khr, vk};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::thread::{sleep, spawn, JoinHandle};
use std::time::{Duration, Instant};
use terraforge_core::world::{mesh, Player};
use terraforge_render::Renderer;

#[link(name = "android")]
extern "C" {
    fn AInputQueue_getEvent(q: *mut c_void, e: *mut *mut c_void) -> i32;
    fn AInputQueue_preDispatchEvent(q: *mut c_void, e: *mut c_void) -> i32;
    fn AInputQueue_finishEvent(q: *mut c_void, e: *mut c_void, handled: i32);
    fn AInputEvent_getType(e: *const c_void) -> i32;
    fn AMotionEvent_getAction(e: *const c_void) -> i32;
    fn AMotionEvent_getPointerCount(e: *const c_void) -> usize;
    fn AMotionEvent_getPointerId(e: *const c_void, i: usize) -> i32;
    fn AMotionEvent_getX(e: *const c_void, i: usize) -> f32;
    fn AMotionEvent_getY(e: *const c_void, i: usize) -> f32;
}

static QUEUE: Mutex<usize> = Mutex::new(0);

/// One finger: left half is a movement stick, right half turns the camera.
struct Finger {
    id: i32,
    moving: bool,
    start: (f32, f32),
    last: (f32, f32),
}

unsafe fn touch(e: *const c_void, width: f32, fingers: &mut Vec<Finger>, player: &mut Player) {
    let action = AMotionEvent_getAction(e);
    let (kind, index) = (action & 0xff, (action >> 8) as usize);
    for i in 0..AMotionEvent_getPointerCount(e) {
        let id = AMotionEvent_getPointerId(e, i);
        let at = (AMotionEvent_getX(e, i), AMotionEvent_getY(e, i));
        if (kind == 0 || (kind == 5 && i == index)) && !fingers.iter().any(|f| f.id == id) {
            fingers.push(Finger {
                id,
                moving: at.0 < width / 2.0,
                start: at,
                last: at,
            });
        } else if let Some(f) = fingers.iter_mut().find(|f| f.id == id) {
            if !f.moving {
                player.look(at.0 - f.last.0, at.1 - f.last.1);
            }
            f.last = at;
        }
        if kind == 6 && i == index {
            fingers.retain(|f| f.id != id);
        }
    }
    if kind == 1 || kind == 3 {
        fingers.clear();
    }
}

unsafe fn input(width: f32, fingers: &mut Vec<Finger>, player: &mut Player) {
    let Ok(guard) = QUEUE.lock() else { return };
    let q = *guard as *mut c_void;
    let mut e = std::ptr::null_mut();
    while !q.is_null() && AInputQueue_getEvent(q, &mut e) >= 0 {
        if AInputQueue_preDispatchEvent(q, e) != 0 {
            continue;
        }
        let motion = AInputEvent_getType(e) == 2;
        if motion {
            touch(e, width, fingers, player);
        }
        // Keys such as Back stay unhandled so Android processes them.
        AInputQueue_finishEvent(q, e, i32::from(motion));
    }
}

unsafe extern "C" fn queue_created(_: *mut Activity, q: *mut c_void) {
    if let Ok(mut g) = QUEUE.lock() {
        *g = q as usize;
    }
}

unsafe extern "C" fn queue_destroyed(_: *mut Activity, _: *mut c_void) {
    if let Ok(mut g) = QUEUE.lock() {
        *g = 0;
    }
}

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
    queue_created: Option<unsafe extern "C" fn(*mut Activity, *mut c_void)>,
    queue_destroyed: Option<unsafe extern "C" fn(*mut Activity, *mut c_void)>,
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
    let world = mesh();
    let (mut player, mut fingers, mut last) = (Player::default(), Vec::new(), Instant::now());
    while RUNNING.load(Ordering::SeqCst) {
        if renderer.is_none() {
            // SAFETY: stop() joins this thread before Android destroys the window.
            renderer = unsafe {
                Renderer::new(
                    khr::android_surface::NAME,
                    vk::Extent2D::default(),
                    &world,
                    |e, i| {
                        khr::android_surface::Instance::new(e, i)
                            .create_android_surface(&info, None)
                    },
                )
            }
            .ok();
        }
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        let failed = renderer.as_mut().is_none_or(|r| {
            let (w, h) = (r.extent.width as f32, r.extent.height as f32);
            // SAFETY: the queue pointer is only used while its lock is held.
            unsafe { input(w, &mut fingers, &mut player) };
            for f in fingers.iter().filter(|f| f.moving) {
                let stick = |d: f32| (d / (w.min(h) * 0.15)).clamp(-1.0, 1.0);
                player.walk(stick(f.start.1 - f.last.1), stick(f.last.0 - f.start.0), dt);
            }
            r.draw(&player.view_projection(w / h)).is_err()
        });
        if failed {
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
    c.queue_created = Some(queue_created);
    c.queue_destroyed = Some(queue_destroyed);
}
