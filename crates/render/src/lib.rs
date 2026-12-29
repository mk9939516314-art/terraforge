//! Minimal Vulkan 1.1 triangle renderer. On any error, drop it and create a new one.
use ash::{khr, vk, Device, Entry, Instance};
use std::{ffi::CStr, io::Cursor};

pub struct Renderer {
    _entry: Entry,
    instance: Instance,
    surfaces: khr::surface::Instance,
    surface: vk::SurfaceKHR,
    device: Device,
    queue: vk::Queue,
    chains: khr::swapchain::Device,
    chain: vk::SwapchainKHR,
    views: Vec<vk::ImageView>,
    frames: Vec<vk::Framebuffer>,
    done: Vec<vk::Semaphore>,
    pass: vk::RenderPass,
    layout: vk::PipelineLayout,
    pipeline: vk::Pipeline,
    pool: vk::CommandPool,
    cmd: vk::CommandBuffer,
    ready: vk::Semaphore,
    fence: vk::Fence,
    extent: vk::Extent2D,
}

impl Renderer {
    /// # Safety
    /// `make_surface` must return a valid surface whose window outlives the renderer.
    pub unsafe fn new(
        surface_ext: &CStr,
        fallback: vk::Extent2D,
        make_surface: impl FnOnce(&Entry, &Instance) -> Result<vk::SurfaceKHR, vk::Result>,
    ) -> Result<Self, vk::Result> {
        let entry = Entry::load().map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
        let app = vk::ApplicationInfo::default().api_version(vk::API_VERSION_1_1);
        let exts = [khr::surface::NAME.as_ptr(), surface_ext.as_ptr()];
        let info = vk::InstanceCreateInfo::default()
            .application_info(&app)
            .enabled_extension_names(&exts);
        let instance = entry.create_instance(&info, None)?;
        let surfaces = khr::surface::Instance::new(&entry, &instance);
        let surface = make_surface(&entry, &instance)?;
        let (gpu, family) = instance
            .enumerate_physical_devices()?
            .into_iter()
            .find_map(|g| {
                let families = instance.get_physical_device_queue_family_properties(g);
                (0..families.len() as u32)
                    .find(|&i| {
                        families[i as usize]
                            .queue_flags
                            .contains(vk::QueueFlags::GRAPHICS)
                            && surfaces.get_physical_device_surface_support(g, i, surface)
                                == Ok(true)
                    })
                    .map(|i| (g, i))
            })
            .ok_or(vk::Result::ERROR_INITIALIZATION_FAILED)?;
        let queues = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(family)
            .queue_priorities(&[1.0])];
        let dexts = [khr::swapchain::NAME.as_ptr()];
        let dinfo = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queues)
            .enabled_extension_names(&dexts);
        let device = instance.create_device(gpu, &dinfo, None)?;
        let queue = device.get_device_queue(family, 0);

        let caps = surfaces.get_physical_device_surface_capabilities(gpu, surface)?;
        let format = surfaces.get_physical_device_surface_formats(gpu, surface)?[0];
        let extent = if caps.current_extent.width == u32::MAX {
            fallback
        } else {
            caps.current_extent
        };
        let mut count = caps.min_image_count + 1;
        if caps.max_image_count > 0 {
            count = count.min(caps.max_image_count);
        }
        let alpha = caps.supported_composite_alpha.as_raw();
        let transform = if caps
            .supported_transforms
            .contains(vk::SurfaceTransformFlagsKHR::IDENTITY)
        {
            vk::SurfaceTransformFlagsKHR::IDENTITY
        } else {
            caps.current_transform
        };
        let chains = khr::swapchain::Device::new(&instance, &device);
        let sinfo = vk::SwapchainCreateInfoKHR::default()
            .surface(surface)
            .min_image_count(count)
            .image_format(format.format)
            .image_color_space(format.color_space)
            .image_extent(extent)
            .image_array_layers(1)
            .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
            .pre_transform(transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::from_raw(
                alpha & alpha.wrapping_neg(),
            ))
            .present_mode(vk::PresentModeKHR::FIFO)
            .clipped(true);
        let chain = chains.create_swapchain(&sinfo, None)?;

        let attach = [vk::AttachmentDescription::default()
            .format(format.format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .final_layout(vk::ImageLayout::PRESENT_SRC_KHR)];
        let refs = [
            vk::AttachmentReference::default().layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        ];
        let subpass = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&refs)];
        let deps = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT)
            .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE)];
        let pinfo = vk::RenderPassCreateInfo::default()
            .attachments(&attach)
            .subpasses(&subpass)
            .dependencies(&deps);
        let pass = device.create_render_pass(&pinfo, None)?;

        let (mut views, mut frames, mut done) = (vec![], vec![], vec![]);
        for image in chains.get_swapchain_images(chain)? {
            let range = vk::ImageSubresourceRange::default()
                .aspect_mask(vk::ImageAspectFlags::COLOR)
                .level_count(1)
                .layer_count(1);
            let vinfo = vk::ImageViewCreateInfo::default()
                .image(image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(format.format)
                .subresource_range(range);
            let view = device.create_image_view(&vinfo, None)?;
            let att = [view];
            let finfo = vk::FramebufferCreateInfo::default()
                .render_pass(pass)
                .attachments(&att)
                .width(extent.width)
                .height(extent.height)
                .layers(1);
            frames.push(device.create_framebuffer(&finfo, None)?);
            views.push(view);
            done.push(device.create_semaphore(&Default::default(), None)?);
        }

        let module = |bytes: &[u8]| -> Result<vk::ShaderModule, vk::Result> {
            let code = ash::util::read_spv(&mut Cursor::new(bytes))
                .map_err(|_| vk::Result::ERROR_INITIALIZATION_FAILED)?;
            device.create_shader_module(&vk::ShaderModuleCreateInfo::default().code(&code), None)
        };
        let vs = module(include_bytes!(concat!(env!("OUT_DIR"), "/tri.vert.spv")))?;
        let fs = module(include_bytes!(concat!(env!("OUT_DIR"), "/tri.frag.spv")))?;
        let main = CStr::from_bytes_with_nul(b"main\0").unwrap();
        let stages = [
            (vk::ShaderStageFlags::VERTEX, vs),
            (vk::ShaderStageFlags::FRAGMENT, fs),
        ]
        .map(|(s, m)| {
            vk::PipelineShaderStageCreateInfo::default()
                .stage(s)
                .module(m)
                .name(main)
        });
        let input = vk::PipelineVertexInputStateCreateInfo::default();
        let assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST);
        let viewports = [vk::Viewport {
            x: 0.0,
            y: 0.0,
            width: extent.width as f32,
            height: extent.height as f32,
            min_depth: 0.0,
            max_depth: 1.0,
        }];
        let scissors = [vk::Rect2D::from(extent)];
        let viewport = vk::PipelineViewportStateCreateInfo::default()
            .viewports(&viewports)
            .scissors(&scissors);
        let raster = vk::PipelineRasterizationStateCreateInfo::default().line_width(1.0);
        let samples = vk::PipelineMultisampleStateCreateInfo::default()
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let blends = [vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)];
        let blend = vk::PipelineColorBlendStateCreateInfo::default().attachments(&blends);
        let layout = device.create_pipeline_layout(&Default::default(), None)?;
        let ginfo = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&samples)
            .color_blend_state(&blend)
            .layout(layout)
            .render_pass(pass);
        let pipeline = device
            .create_graphics_pipelines(vk::PipelineCache::null(), &[ginfo], None)
            .map_err(|e| e.1)?[0];
        device.destroy_shader_module(vs, None);
        device.destroy_shader_module(fs, None);

        let cinfo = vk::CommandPoolCreateInfo::default()
            .queue_family_index(family)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let pool = device.create_command_pool(&cinfo, None)?;
        let ainfo = vk::CommandBufferAllocateInfo::default()
            .command_pool(pool)
            .command_buffer_count(1);
        let cmd = device.allocate_command_buffers(&ainfo)?[0];
        let ready = device.create_semaphore(&Default::default(), None)?;
        let signaled = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        let fence = device.create_fence(&signaled, None)?;
        Ok(Self {
            _entry: entry,
            instance,
            surfaces,
            surface,
            device,
            queue,
            chains,
            chain,
            views,
            frames,
            done,
            pass,
            layout,
            pipeline,
            pool,
            cmd,
            ready,
            fence,
            extent,
        })
    }

    pub fn draw(&mut self) -> Result<(), vk::Result> {
        // SAFETY: all handles are owned by self; the fence guards command buffer reuse.
        unsafe {
            let d = &self.device;
            d.wait_for_fences(&[self.fence], true, u64::MAX)?;
            let (i, _) = self.chains.acquire_next_image(
                self.chain,
                u64::MAX,
                self.ready,
                vk::Fence::null(),
            )?;
            d.reset_fences(&[self.fence])?;
            d.begin_command_buffer(self.cmd, &Default::default())?;
            let clear = [vk::ClearValue {
                color: vk::ClearColorValue {
                    float32: [0.05, 0.07, 0.12, 1.0],
                },
            }];
            let begin = vk::RenderPassBeginInfo::default()
                .render_pass(self.pass)
                .framebuffer(self.frames[i as usize])
                .render_area(self.extent.into())
                .clear_values(&clear);
            d.cmd_begin_render_pass(self.cmd, &begin, vk::SubpassContents::INLINE);
            d.cmd_bind_pipeline(self.cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline);
            d.cmd_draw(self.cmd, 3, 1, 0, 0);
            d.cmd_end_render_pass(self.cmd);
            d.end_command_buffer(self.cmd)?;
            let (wait, sig, cmds) = ([self.ready], [self.done[i as usize]], [self.cmd]);
            let stage = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT];
            let submit = vk::SubmitInfo::default()
                .wait_semaphores(&wait)
                .wait_dst_stage_mask(&stage)
                .command_buffers(&cmds)
                .signal_semaphores(&sig);
            d.queue_submit(self.queue, &[submit], self.fence)?;
            let (chains, images) = ([self.chain], [i]);
            let present = vk::PresentInfoKHR::default()
                .wait_semaphores(&sig)
                .swapchains(&chains)
                .image_indices(&images);
            self.chains.queue_present(self.queue, &present)?;
        }
        Ok(())
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: the device is idle before anything is destroyed.
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            d.destroy_fence(self.fence, None);
            d.destroy_semaphore(self.ready, None);
            d.destroy_command_pool(self.pool, None);
            d.destroy_pipeline(self.pipeline, None);
            d.destroy_pipeline_layout(self.layout, None);
            self.frames
                .iter()
                .for_each(|&f| d.destroy_framebuffer(f, None));
            self.views
                .iter()
                .for_each(|&v| d.destroy_image_view(v, None));
            self.done.iter().for_each(|&s| d.destroy_semaphore(s, None));
            d.destroy_render_pass(self.pass, None);
            self.chains.destroy_swapchain(self.chain, None);
            d.destroy_device(None);
            self.surfaces.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}
