//! Low-resolution virtual pixel G-Buffer render target lifecycle & bind groups.

pub(crate) struct EwaTargets {
    pub ewa_albedo_view: wgpu::TextureView,
    pub ewa_normal_view: wgpu::TextureView,
    pub ewa_pbr_view: wgpu::TextureView,
    pub ewa_id_view: wgpu::TextureView,
    pub ewa_resolve_bind_group: wgpu::BindGroup,
}

pub(crate) struct PixelGbufferTargets {
    pub width: u32,
    pub height: u32,
    pub albedo_view: wgpu::TextureView,
    pub normal_ao_view: wgpu::TextureView,
    pub id_mat_view: wgpu::TextureView,
    pub depth_view: wgpu::TextureView,
    /// Lazily allocated only on scenes that actually draw EWA 3D surfels (saves 28 bytes/virtual-px).
    pub ewa: Option<EwaTargets>,
    pub _composite_tex: wgpu::Texture,
    pub composite_view: wgpu::TextureView,
    pub overlay_tex: wgpu::Texture,
    #[allow(dead_code)]
    pub overlay_view: wgpu::TextureView,
    pub gbuf_read_bind_group: wgpu::BindGroup,
    pub blit_bind_group: wgpu::BindGroup,
}

impl PixelGbufferTargets {
    #[allow(clippy::too_many_arguments)]
    pub fn create(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        gbuf_read_bgl: &wgpu::BindGroupLayout,
        blit_bgl: &wgpu::BindGroupLayout,
        nearest_sampler: &wgpu::Sampler,
        virtual_w: u32,
        virtual_h: u32,
    ) -> Self {
        let vw = virtual_w.max(16);
        let vh = virtual_h.max(16);

        let make_color = |label: &str, filterable: bool| -> (wgpu::Texture, wgpu::TextureView) {
            let mut usage =
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            if filterable {
                usage |= wgpu::TextureUsages::COPY_SRC;
            }
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: vw,
                    height: vh,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            (tex, view)
        };

        let (_, albedo_view) = make_color("voxlet-gbuf-albedo", false);
        let (_, normal_ao_view) = make_color("voxlet-gbuf-normal-ao", false);
        let (_, id_mat_view) = make_color("voxlet-gbuf-id-mat", false);
        let (composite_tex, composite_view) = make_color("voxlet-composite-lowres", true);

        let overlay_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-pixel-overlay"),
            size: wgpu::Extent3d {
                width: vw,
                height: vh,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let zeros = vec![0u8; (vw as usize) * (vh as usize) * 4];
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &overlay_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &zeros,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(vw * 4),
                rows_per_image: Some(vh),
            },
            wgpu::Extent3d {
                width: vw,
                height: vh,
                depth_or_array_layers: 1,
            },
        );
        let overlay_view = overlay_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let depth_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("voxlet-gbuf-depth"),
            size: wgpu::Extent3d {
                width: vw,
                height: vh,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let depth_view = depth_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let gbuf_read_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-gbuf-read-bg"),
            layout: gbuf_read_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&albedo_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&normal_ao_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&id_mat_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&depth_view),
                },
            ],
        });

        let blit_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("voxlet-blit-bg"),
            layout: blit_bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&composite_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(nearest_sampler),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&overlay_view),
                },
            ],
        });

        Self {
            width: vw,
            height: vh,
            albedo_view,
            normal_ao_view,
            id_mat_view,
            depth_view,
            ewa: None,
            _composite_tex: composite_tex,
            composite_view,
            overlay_tex,
            overlay_view,
            gbuf_read_bind_group,
            blit_bind_group,
        }
    }

    pub fn ensure_ewa(
        &mut self,
        device: &wgpu::Device,
        ewa_resolve_bgl: &wgpu::BindGroupLayout,
    ) -> &EwaTargets {
        let (vw, vh) = (self.width, self.height);
        self.ewa.get_or_insert_with(|| {
            let make_ewa = |label: &str, format: wgpu::TextureFormat| -> wgpu::TextureView {
                let tex = device.create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: vw,
                        height: vh,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                        | wgpu::TextureUsages::TEXTURE_BINDING,
                    view_formats: &[],
                    texture_binding_view_dimension: None,
                });
                tex.create_view(&wgpu::TextureViewDescriptor::default())
            };
            let ewa_albedo_view = make_ewa("voxlet-ewa-albedo", wgpu::TextureFormat::Rgba16Float);
            let ewa_normal_view = make_ewa("voxlet-ewa-normal", wgpu::TextureFormat::Rgba16Float);
            let ewa_pbr_view = make_ewa("voxlet-ewa-pbr", wgpu::TextureFormat::Rgba16Float);
            let ewa_id_view = make_ewa("voxlet-ewa-id", wgpu::TextureFormat::Rgba8Unorm);
            let ewa_resolve_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("voxlet-ewa-resolve-bg"),
                layout: ewa_resolve_bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&ewa_albedo_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&ewa_normal_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(&ewa_pbr_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(&ewa_id_view),
                    },
                ],
            });
            EwaTargets {
                ewa_albedo_view,
                ewa_normal_view,
                ewa_pbr_view,
                ewa_id_view,
                ewa_resolve_bind_group,
            }
        })
    }
}
