use ash::{ext, vk};

#[test]
fn draws_on_headless_surface() {
    let size = vk::Extent2D {
        width: 64,
        height: 64,
    };
    // SAFETY: a headless surface has no window to outlive.
    let mut r = unsafe {
        terraforge_render::Renderer::new(ext::headless_surface::NAME, size, |e, i| {
            ext::headless_surface::Instance::new(e, i)
                .create_headless_surface(&Default::default(), None)
        })
    }
    .unwrap();
    for _ in 0..10 {
        r.draw().unwrap();
    }
}
