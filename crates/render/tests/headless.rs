use ash::{ext, vk};

#[test]
fn draws_on_headless_surface() {
    let size = vk::Extent2D {
        width: 450,
        height: 1000,
    };
    // SAFETY: a headless surface has no window to outlive.
    let mut r = unsafe {
        terraforge_render::Renderer::new(
            ext::headless_surface::NAME,
            size,
            &terraforge_core::world::mesh(),
            |e, i| {
                ext::headless_surface::Instance::new(e, i)
                    .create_headless_surface(&Default::default(), None)
            },
        )
    }
    .unwrap();
    for _ in 0..10 {
        r.draw(&terraforge_core::world::Player::default().view_projection(0.45))
            .unwrap();
    }
    let p = terraforge_core::world::Player {
        pitch: -0.25,
        ..Default::default()
    };
    let px = r.capture(&p.view_projection(0.45)).unwrap();
    assert!(
        px.chunks(4).any(|c| c != &px[..4]),
        "frame is a single colour"
    );
    std::fs::write(concat!(env!("CARGO_TARGET_TMPDIR"), "/frame.raw"), px).unwrap();
}
