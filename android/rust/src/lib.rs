#![cfg(target_os = "android")]
use android_activity::{AndroidApp, MainEvent, PollEvent};
use ash::{khr, vk};
use std::time::Duration;
use terraforge_render::Renderer;

#[no_mangle]
fn android_main(app: AndroidApp) {
    let (mut window, mut renderer, mut quit) = (false, None::<Renderer>, false);
    while !quit {
        let wait = Duration::from_millis(if window { 0 } else { 100 });
        app.poll_events(Some(wait), |event| match event {
            PollEvent::Main(MainEvent::InitWindow { .. }) => window = true,
            PollEvent::Main(MainEvent::WindowResized { .. }) => renderer = None,
            PollEvent::Main(MainEvent::TerminateWindow { .. }) => {
                renderer = None;
                window = false;
            }
            PollEvent::Main(MainEvent::Destroy) => quit = true,
            _ => {}
        });
        if !window {
            continue;
        }
        if renderer.is_none() {
            if let Some(w) = app.native_window() {
                let info = vk::AndroidSurfaceCreateInfoKHR::default().window(w.ptr().as_ptr().cast());
                // SAFETY: the renderer is dropped on TerminateWindow, before the window dies.
                renderer = unsafe {
                    Renderer::new(khr::android_surface::NAME, vk::Extent2D::default(), |e, i| {
                        khr::android_surface::Instance::new(e, i).create_android_surface(&info, None)
                    })
                }
                .ok();
            }
        }
        if renderer.as_mut().map_or(true, |r| r.draw().is_err()) {
            renderer = None;
            std::thread::sleep(Duration::from_millis(100));
        }
    }
}
