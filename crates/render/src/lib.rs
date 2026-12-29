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
    pub extent: vk::Extent2D,
    depth: (vk::Image, vk::DeviceMemory, vk::ImageView),
    vertices: (vk::Buffer, vk::DeviceMemory),
    count: u32,
    images: Vec<vk::Image>,
    mem: vk::PhysicalDeviceMemoryProperties,
    readback: Option<vk::Buffer>,
}

impl Renderer {
    /// # Safety
    /// `make_surface` must return a valid surface whose window outlives the renderer.
    pub unsafe fn new(
        surface_ext: &CStr,
        fallback: vk::Extent2D,
        mesh: &[f32],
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
            .image_usage(
                vk::ImageUsageFlags::COLOR_ATTACHMENT
                    | (caps.supported_usage_flags & vk::ImageUsageFlags::TRANSFER_SRC),
            )
            .pre_transform(transform)
            .composite_alpha(vk::CompositeAlphaFlagsKHR::from_raw(
                alpha & alpha.wrapping_neg(),
            ))
            .present_mode(vk::PresentModeKHR::FIFO)
            .clipped(true);
        let chain = chains.create_swapchain(&sinfo, None)?;

        let attach = [
            vk::AttachmentDescription::default()
                .format(format.format)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::STORE)
                .final_layout(vk::ImageLayout::PRESENT_SRC_KHR),
            vk::AttachmentDescription::default()
                .format(vk::Format::D16_UNORM)
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR)
                .store_op(vk::AttachmentStoreOp::DONT_CARE)
                .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL),
        ];
        let dref = vk::AttachmentReference::default()
            .attachment(1)
            .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let refs = [
            vk::AttachmentReference::default().layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL)
        ];
        let subpass = [vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&refs)
            .depth_stencil_attachment(&dref)];
        let deps = [vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .src_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
            )
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
            )];
        let pinfo = vk::RenderPassCreateInfo::default()
            .attachments(&attach)
            .subpasses(&subpass)
            .dependencies(&deps);
        let pass = device.create_render_pass(&pinfo, None)?;

        let mem = instance.get_physical_device_memory_properties(gpu);
        let dinfo = vk::ImageCreateInfo::default()
            .image_type(vk::ImageType::TYPE_2D)
            .format(vk::Format::D16_UNORM)
            .extent(extent.into())
            .mip_levels(1)
            .array_layers(1)
            .samples(vk::SampleCountFlags::TYPE_1)
            .usage(vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT);
        let dimage = device.create_image(&dinfo, None)?;
        let dmem = alloc(
            &device,
            &mem,
            device.get_image_memory_requirements(dimage),
            vk::MemoryPropertyFlags::DEVICE_LOCAL,
        )?;
        device.bind_image_memory(dimage, dmem, 0)?;
        let drange = vk::ImageSubresourceRange::default()
            .aspect_mask(vk::ImageAspectFlags::DEPTH)
            .level_count(1)
            .layer_count(1);
        let dview = device.create_image_view(
            &vk::ImageViewCreateInfo::default()
                .image(dimage)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(vk::Format::D16_UNORM)
                .subresource_range(drange),
            None,
        )?;

        let binfo = vk::BufferCreateInfo::default()
            .size(std::mem::size_of_val(mesh) as u64)
            .usage(vk::BufferUsageFlags::VERTEX_BUFFER);
        let buffer = device.create_buffer(&binfo, None)?;
        let host = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
        let bmem = alloc(
            &device,
            &mem,
            device.get_buffer_memory_requirements(buffer),
            host,
        )?;
        device.bind_buffer_memory(buffer, bmem, 0)?;
        let ptr = device.map_memory(bmem, 0, vk::WHOLE_SIZE, Default::default())?;
        std::ptr::copy_nonoverlapping(mesh.as_ptr(), ptr.cast(), mesh.len());
        device.unmap_memory(bmem);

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
            let att = [view, dview];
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
        let stages = [
            (vk::ShaderStageFlags::VERTEX, vs),
            (vk::ShaderStageFlags::FRAGMENT, fs),
        ]
        .map(|(s, m)| {
            vk::PipelineShaderStageCreateInfo::default()
                .stage(s)
                .module(m)
                .name(c"main")
        });
        let bind = [vk::VertexInputBindingDescription::default().stride(24)];
        let attrs = [0u32, 1].map(|i| {
            vk::VertexInputAttributeDescription::default()
                .location(i)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(i * 12)
        });
        let input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&bind)
            .vertex_attribute_descriptions(&attrs);
        let depth_state = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS);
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
        let push = [vk::PushConstantRange::default()
            .stage_flags(vk::ShaderStageFlags::VERTEX)
            .size(64)];
        let linfo = vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&push);
        let layout = device.create_pipeline_layout(&linfo, None)?;
        let ginfo = vk::GraphicsPipelineCreateInfo::default()
            .stages(&stages)
            .vertex_input_state(&input)
            .input_assembly_state(&assembly)
            .viewport_state(&viewport)
            .rasterization_state(&raster)
            .multisample_state(&samples)
            .color_blend_state(&blend)
            .depth_stencil_state(&depth_state)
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
        let images = chains.get_swapchain_images(chain)?;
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
            depth: (dimage, dmem, dview),
            vertices: (buffer, bmem),
            count: (mesh.len() / 6) as u32,
            images,
            mem,
            readback: None,
        })
    }

    pub fn draw(&mut self, mvp: &[f32; 16]) -> Result<(), vk::Result> {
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
            let clear = [
                vk::ClearValue {
                    color: vk::ClearColorValue {
                        float32: [0.55, 0.72, 0.9, 1.0],
                    },
                },
                vk::ClearValue {
                    depth_stencil: vk::ClearDepthStencilValue {
                        depth: 1.0,
                        stencil: 0,
                    },
                },
            ];
            let begin = vk::RenderPassBeginInfo::default()
                .render_pass(self.pass)
                .framebuffer(self.frames[i as usize])
                .render_area(self.extent.into())
                .clear_values(&clear);
            d.cmd_begin_render_pass(self.cmd, &begin, vk::SubpassContents::INLINE);
            d.cmd_bind_pipeline(self.cmd, vk::PipelineBindPoint::GRAPHICS, self.pipeline);
            let bytes: Vec<u8> = mvp.iter().flat_map(|a| a.to_ne_bytes()).collect();
            d.cmd_push_constants(
                self.cmd,
                self.layout,
                vk::ShaderStageFlags::VERTEX,
                0,
                &bytes,
            );
            d.cmd_bind_vertex_buffers(self.cmd, 0, &[self.vertices.0], &[0]);
            d.cmd_draw(self.cmd, self.count, 1, 0, 0);
            d.cmd_end_render_pass(self.cmd);
            if let Some(buffer) = self.readback {
                let image = self.images[i as usize];
                let range = vk::ImageSubresourceRange::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .level_count(1)
                    .layer_count(1);
                let barrier = |from, to| {
                    [vk::ImageMemoryBarrier::default()
                        .image(image)
                        .old_layout(from)
                        .new_layout(to)
                        .src_access_mask(vk::AccessFlags::MEMORY_WRITE)
                        .dst_access_mask(vk::AccessFlags::MEMORY_READ)
                        .subresource_range(range)]
                };
                let all = vk::PipelineStageFlags::ALL_COMMANDS;
                let (present, source) = (
                    vk::ImageLayout::PRESENT_SRC_KHR,
                    vk::ImageLayout::TRANSFER_SRC_OPTIMAL,
                );
                d.cmd_pipeline_barrier(
                    self.cmd,
                    all,
                    all,
                    Default::default(),
                    &[],
                    &[],
                    &barrier(present, source),
                );
                let layers = vk::ImageSubresourceLayers::default()
                    .aspect_mask(vk::ImageAspectFlags::COLOR)
                    .layer_count(1);
                let region = [vk::BufferImageCopy::default()
                    .image_subresource(layers)
                    .image_extent(self.extent.into())];
                d.cmd_copy_image_to_buffer(self.cmd, image, source, buffer, &region);
                d.cmd_pipeline_barrier(
                    self.cmd,
                    all,
                    all,
                    Default::default(),
                    &[],
                    &[],
                    &barrier(source, present),
                );
            }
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

impl Renderer {
    /// Draws one frame and returns its 4-byte pixels (for tests and screenshots).
    pub fn capture(&mut self, mvp: &[f32; 16]) -> Result<Vec<u8>, vk::Result> {
        let size = (self.extent.width * self.extent.height * 4) as usize;
        // SAFETY: the buffer is used by one submission and freed after the device is idle.
        unsafe {
            let info = vk::BufferCreateInfo::default()
                .size(size as u64)
                .usage(vk::BufferUsageFlags::TRANSFER_DST);
            let buffer = self.device.create_buffer(&info, None)?;
            let host =
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
            let memory = alloc(
                &self.device,
                &self.mem,
                self.device.get_buffer_memory_requirements(buffer),
                host,
            )?;
            self.device.bind_buffer_memory(buffer, memory, 0)?;
            self.readback = Some(buffer);
            let drawn = self.draw(mvp);
            self.readback = None;
            self.device.device_wait_idle()?;
            let ptr = self
                .device
                .map_memory(memory, 0, vk::WHOLE_SIZE, Default::default())?;
            let pixels = std::slice::from_raw_parts(ptr.cast::<u8>(), size).to_vec();
            self.device.destroy_buffer(buffer, None);
            self.device.free_memory(memory, None);
            drawn.map(|_| pixels)
        }
    }
}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: the device is idle before anything is destroyed.
        unsafe {
            let d = &self.device;
            let _ = d.device_wait_idle();
            d.destroy_buffer(self.vertices.0, None);
            d.free_memory(self.vertices.1, None);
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
            d.destroy_image_view(self.depth.2, None);
            d.destroy_image(self.depth.0, None);
            d.free_memory(self.depth.1, None);
            d.destroy_render_pass(self.pass, None);
            self.chains.destroy_swapchain(self.chain, None);
            d.destroy_device(None);
            self.surfaces.destroy_surface(self.surface, None);
            self.instance.destroy_instance(None);
        }
    }
}

unsafe fn alloc(
    device: &Device,
    mem: &vk::PhysicalDeviceMemoryProperties,
    need: vk::MemoryRequirements,
    want: vk::MemoryPropertyFlags,
) -> Result<vk::DeviceMemory, vk::Result> {
    let index = (0..mem.memory_type_count)
        .find(|&i| {
            need.memory_type_bits & (1 << i) != 0
                && mem.memory_types[i as usize].property_flags.contains(want)
        })
        .ok_or(vk::Result::ERROR_OUT_OF_DEVICE_MEMORY)?;
    let info = vk::MemoryAllocateInfo::default()
        .allocation_size(need.size)
        .memory_type_index(index);
    device.allocate_memory(&info, None)
}
