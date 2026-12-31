#[cfg(not(target_os = "macos"))]
use crate::family::{App, DISCORD_PICTURE};
use crate::{
    capture::{Area, Frame},
    family::Site,
    icons::Icon,
    media::Edit,
    theme::{Color, Theme},
};
use ab_glyph::{Font, FontArc, point};
#[cfg(target_os = "linux")]
use anyhow::ensure;
use anyhow::{Context, Result};
use snipbara_engine::{
    Original,
    backdrop::{Backdrop, Ground, Wall},
    font::Cut,
    note,
};
use std::{
    borrow::Cow,
    collections::HashMap,
    io::Cursor,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use wgpu as g;
use winit::window::Window;

#[derive(Debug, Copy, Clone, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub const fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    #[cfg(target_os = "linux")]
    pub fn touches(self, other: Self) -> bool {
        self.x < other.right()
            && other.x < self.right()
            && self.y < other.bottom()
            && other.y < self.bottom()
    }
    /// The part of it that is in the other one.
    #[cfg(target_os = "linux")]
    pub fn clip(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, low) = (
            self.right().min(other.right()),
            self.bottom().min(other.bottom()),
        );
        rect(x, y, (right - x).max(0.), (low - y).max(0.))
    }
    /// The same with points of another size, on whole ones.
    #[cfg(target_os = "linux")]
    pub fn times(self, k: f32) -> Self {
        let whole = |n: f32| (n * k).round();
        rect(whole(self.x), whole(self.y), whole(self.w), whole(self.h))
    }
    pub fn contains(self, (x, y): (f32, f32)) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn mid(self) -> (f32, f32) {
        (self.x + self.w * 0.5, self.y + self.h * 0.5)
    }
    pub fn inset(self, s: f32) -> Rect {
        rect(self.x + s, self.y + s, self.w - 2. * s, self.h - 2. * s)
    }
    /// What is left of it to the right of something in it.
    pub fn after(self, taken: Rect, gap: f32) -> Rect {
        let x = taken.right() + gap;
        rect(x, self.y, (self.right() - x).max(0.), self.h)
    }
    /// What is left of it to the left of something in it.
    pub fn before(self, taken: Rect, gap: f32) -> Rect {
        rect(self.x, self.y, (taken.x - gap - self.x).max(0.), self.h)
    }
    pub fn fit(self, w: u32, h: u32) -> Rect {
        let ratio = (self.w / w as f32).min(self.h / h as f32);
        let (width, height) = (ratio * w as f32, ratio * h as f32);
        rect(
            self.x + (self.w - width) / 2.,
            self.y + (self.h - height) / 2.,
            width,
            height,
        )
    }
}

pub const LOGO: &[u8] = include_bytes!("../packaging/icons/linux/snipbara-128.png");

pub fn logo() -> (Vec<u8>, u32, u32) {
    decode(LOGO)
}

/// What the window can draw besides captures, from the left to the right of one
/// texture. On the Mac AppKit draws the others.
const PICTURES: &[(Site, &[u8])] = cfg_select! {
    target_os = "macos" => &[(Site::Snipbara, LOGO)],
    _ => &{
        let mut all = [(Site::Snipbara, LOGO); App::ALL.len() + 2];
        all[1] = (Site::Discord, DISCORD_PICTURE);
        let mut i = 0;
        while i < App::ALL.len() {
            all[i + 2] = (Site::App(App::ALL[i]), App::ALL[i].picture());
            i += 1;
        }
        all
    },
};

/// Half as large as in their files, or they would flicker as small as they are
/// drawn.
fn pictures() -> (Vec<u8>, u32, u32) {
    const SIDE: usize = 64;
    let wide = SIDE * PICTURES.len();
    let mut all = vec![0; wide * SIDE * 4];
    for (i, (_, png)) in PICTURES.iter().enumerate() {
        let (from, w, _) = decode(png);
        let at = |x: usize, y: usize| 4 * (y * w as usize + x);
        for (y, x) in (0..SIDE).flat_map(|y| (0..SIDE).map(move |x| (y, x))) {
            let four = [(0, 0), (1, 0), (0, 1), (1, 1)];
            let four = four.map(|(dx, dy)| &from[at(2 * x + dx, 2 * y + dy)..][..4]);
            let alpha: u32 = four.iter().map(|p| u32::from(p[3])).sum();
            let to = &mut all[4 * (y * wide + i * SIDE + x)..][..4];
            for (c, to) in to[..3].iter_mut().enumerate() {
                let sum: u32 = four.iter().map(|p| u32::from(p[c]) * u32::from(p[3])).sum();
                *to = (sum / alpha.max(1)) as u8;
            }
            to[3] = (alpha / 4) as u8;
        }
    }
    (all, wide as u32, SIDE as u32)
}

/// Only for our own pictures, which are known to be fine.
pub fn decode(png: &[u8]) -> (Vec<u8>, u32, u32) {
    let mut reader = png::Decoder::new(Cursor::new(png)).read_info().unwrap();
    let mut data = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut data).unwrap();
    (data, info.width, info.height)
}

type Quad = [[f32; 4]; 5];
const UV: [f32; 4] = [0., 0., 1., 1.];
const ATLAS: u32 = 2048;
/// Letters sit on quarters of a pixel, or their spacing looks uneven.
const STEPS: f32 = 4.;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Weight {
    Regular,
    Medium,
    Bold,
}

/// A text style. Sizes are points.
#[derive(Clone, Copy)]
pub struct Type {
    pub size: f32,
    pub weight: Weight,
    /// Give every digit the same width, so a running time doesn't wobble.
    pub even: bool,
}

pub const fn regular(size: f32) -> Type {
    Type {
        size,
        weight: Weight::Regular,
        even: false,
    }
}
pub const fn medium(size: f32) -> Type {
    Type {
        size,
        weight: Weight::Medium,
        even: false,
    }
}
pub const fn bold(size: f32) -> Type {
    Type {
        size,
        weight: Weight::Bold,
        even: false,
    }
}
impl Type {
    pub const fn even(self) -> Self {
        Self { even: true, ..self }
    }

    fn face(self) -> usize {
        match self.weight {
            Weight::Regular => 0,
            Weight::Medium => 1,
            Weight::Bold if self.size < 20. => 2,
            Weight::Bold => 3,
        }
    }

    /// The space macOS adds between letters of its own font, in points.
    fn tracking(self) -> f32 {
        if !cfg!(target_os = "macos") {
            return 0.;
        }
        const TABLE: [(f32, f32); 11] = [
            (9., 38.),
            (10., 24.),
            (11., 12.),
            (12., 0.),
            (13., -12.),
            (14., -22.),
            (15., -32.),
            (17., -52.),
            (20., -46.),
            (24., 6.),
            (28., 28.),
        ];
        let next = TABLE.partition_point(|(size, _)| *size < self.size);
        let (a, b) = (
            TABLE[next.saturating_sub(1)],
            TABLE[next.min(TABLE.len() - 1)],
        );
        let t = if b.0 > a.0 {
            (self.size - a.0) / (b.0 - a.0)
        } else {
            0.
        };
        (a.1 + (b.1 - a.1) * t) / 2048. * self.size
    }
}

/// Letters look the same size in light and dark, but thin strokes fade less
/// if they start out a little heavier.
const CUTS: [Cut; 4] = [
    Cut {
        weight: 420.,
        optical: 17.,
    },
    Cut {
        weight: 530.,
        optical: 17.,
    },
    Cut {
        weight: 620.,
        optical: 17.,
    },
    Cut {
        weight: 620.,
        optical: 24.,
    },
];

#[derive(Clone, Copy)]
struct Glyph {
    offset: Rect,
    uv: [f32; 4],
}

pub struct Canvas {
    device: g::Device,
    queue: g::Queue,
    #[cfg(target_os = "linux")]
    instance: g::Instance,
    #[cfg(target_os = "linux")]
    adapter: g::Adapter,
    /// Nothing while there is no window.
    surface: Option<g::Surface<'static>>,
    /// The graphics card has gone, for example after a driver update.
    lost: Arc<AtomicBool>,
    config: g::SurfaceConfiguration,
    pipeline: g::RenderPipeline,
    bind: g::BindGroup,
    sampler: g::Sampler,
    picture: g::Texture,
    /// The picture has see-through parts.
    translucent: bool,
    icon: g::Texture,
    atlas: g::Texture,
    fonts: [FontArc; 4],
    /// Height of a capital letter as a part of the point size.
    caps: [f32; 4],
    cache: HashMap<(char, u32, u8), Glyph>,
    advances: HashMap<(char, usize), f32>,
    icons: HashMap<(Icon, u32), [f32; 4]>,
    /// The atlas ran out of room. Start over with the next picture.
    crowded: bool,
    instances: g::Buffer,
    tiles: g::Texture,
    marks: Vec<u64>,
    tile_size: (u32, u32),
    preview: Option<u64>,
    /// The part of a long page on the GPU, and the size of all of it.
    page: Option<(Area, (f32, f32))>,
    clips: Vec<(std::ops::Range<u32>, Rect)>,
    /// What is being clipped now, from this quad on.
    clip: Option<(u32, Rect)>,
    backdrop: g::Texture,
    /// The webcam, already in shape.
    bubble: g::Texture,
    /// Small pictures of other captures.
    proofs: g::Texture,
    /// What the backdrop texture shows.
    staged: Option<Staged>,
    ground: Option<Ground>,
    shelf: [u32; 3],
    quads: Vec<Quad>,
    pub scale: f32,
    pub theme: Theme,
    /// Everything fades by this much, from 0 to 1.
    pub seen: f32,
    /// Where the desktop should blur what is behind us, and how round that is.
    /// Nothing if it can't.
    #[cfg(target_os = "linux")]
    pub frost: Option<Vec<(Rect, f32)>>,
    /// The next picture is the first one of this size.
    resized: bool,
    /// When to draw once more.
    settle: Option<Instant>,
    /// Text drawn since the last picture, if a screen reader wants it.
    pub heard: Option<Vec<(String, Rect)>>,
}

/// What became of a picture.
enum Shown {
    Done,
    /// The window has changed under it.
    Again,
    Nothing,
}

/// Where to draw something that floats on the screen.
#[cfg(target_os = "linux")]
pub struct Sheet {
    surface: Option<g::Surface<'static>>,
    config: g::SurfaceConfiguration,
    /// Pictures that only this one shows. They are beside the large picture,
    /// never in its place.
    board: Option<g::Texture>,
}

/// The part of a background that is on screen, in physical pixels.
#[derive(Clone, PartialEq)]
struct Staged {
    look: Backdrop,
    crop: Area,
    /// Which pixels the shadow was made from.
    source: usize,
    covered: Vec<Area>,
    wall: Option<Wall>,
    scale: f32,
    window: Area,
}

/// Columns and rows of the small pictures, and the pixels of one.
#[cfg(target_os = "macos")]
pub const PROOFS: (usize, usize) = (3, 2);
#[cfg(target_os = "macos")]
pub const PROOF: (u32, u32) = (164, 108);

fn vertices(device: &g::Device, bytes: u64) -> g::Buffer {
    device.create_buffer(&g::BufferDescriptor {
        label: Some("Snipbara draw list"),
        size: bytes,
        usage: g::BufferUsages::VERTEX | g::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    })
}

fn texture(d: &g::Device, w: u32, h: u32, format: g::TextureFormat) -> g::Texture {
    d.create_texture(&g::TextureDescriptor {
        label: None,
        size: g::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: g::TextureDimension::D2,
        format,
        usage: g::TextureUsages::COPY_DST | g::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    })
}
fn upload(q: &g::Queue, t: &g::Texture, x: u32, y: u32, w: u32, h: u32, data: &[u8]) {
    let bpp = if t.format() == g::TextureFormat::R8Unorm {
        1
    } else {
        4
    };
    let mut target = t.as_image_copy();
    target.origin.x = x;
    target.origin.y = y;
    q.write_texture(
        target,
        data,
        g::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * bpp),
            rows_per_image: None,
        },
        g::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}

fn bind(
    d: &g::Device,
    p: &g::RenderPipeline,
    s: &g::Sampler,
    textures: [&g::Texture; 7],
) -> g::BindGroup {
    let views = textures.map(|t| t.create_view(&Default::default()));
    let view = |i: usize| g::BindGroupEntry {
        binding: i as u32 + 1,
        resource: g::BindingResource::TextureView(&views[i]),
    };
    d.create_bind_group(&g::BindGroupDescriptor {
        label: None,
        layout: &p.get_bind_group_layout(0),
        entries: &[
            g::BindGroupEntry {
                binding: 0,
                resource: g::BindingResource::Sampler(s),
            },
            view(0),
            view(1),
            view(2),
            view(3),
            view(4),
            view(5),
            view(6),
        ],
    })
}

impl Canvas {
    pub fn new(window: Arc<Window>) -> Result<Self> {
        let size = window.inner_size();
        let instance = g::Instance::new(g::InstanceDescriptor::new_without_display_handle());
        let surface = instance.create_surface(window.clone())?;
        let adapter = pollster::block_on(instance.request_adapter(&g::RequestAdapterOptions {
            compatible_surface: Some(&surface),
            power_preference: g::PowerPreference::LowPower,
            ..Default::default()
        }))?;
        let mut descriptor = g::DeviceDescriptor::default();
        descriptor.required_limits.max_texture_dimension_2d =
            adapter.limits().max_texture_dimension_2d;
        let (device, queue) = pollster::block_on(adapter.request_device(&descriptor))?;
        let card = adapter.get_info();
        note!(
            "Drawing with {} through {:?} {} {}",
            card.name,
            card.backend,
            card.driver,
            card.driver_info
        );
        // By default the app would end here, in the middle of a recording.
        device.on_uncaptured_error(Arc::new(|e| note!("Drawing failed: {e}")));
        let lost = Arc::new(AtomicBool::new(false));
        let gone = lost.clone();
        device.set_device_lost_callback(move |reason, about| {
            note!("The graphics card is gone: {reason:?}, {about}");
            gone.store(true, Ordering::Release);
        });
        let mut config = surface
            .get_default_config(&adapter, size.width.max(1), size.height.max(1))
            .context("Cannot display this window")?;
        config.format = config.format.remove_srgb_suffix();
        surface.configure(&device, &config);
        let module = device.create_shader_module(g::include_wgsl!("ui.wgsl"));
        let pipeline=device.create_render_pipeline(&g::RenderPipelineDescriptor{
            label:Some("Snipbara UI"),layout:None,
            vertex:g::VertexState{module:&module,entry_point:Some("vs"),compilation_options:Default::default(),buffers:&[
                Some(g::VertexBufferLayout{array_stride:std::mem::size_of::<Quad>() as u64,step_mode:g::VertexStepMode::Instance,
                    attributes:&g::vertex_attr_array![0=>Float32x4,1=>Float32x4,2=>Float32x4,3=>Float32x4,4=>Float32x4]})]},
            fragment:Some(g::FragmentState{module:&module,entry_point:Some("fs"),compilation_options:Default::default(),
                targets:&[Some(g::ColorTargetState{format:config.format,blend:Some(g::BlendState::ALPHA_BLENDING),write_mask:g::ColorWrites::ALL})]}),
            primitive:Default::default(),depth_stencil:None,multisample:Default::default(),multiview_mask:None,cache:None,
        });
        let sampler = device.create_sampler(&g::SamplerDescriptor {
            mag_filter: g::FilterMode::Linear,
            min_filter: g::FilterMode::Linear,
            ..Default::default()
        });
        let atlas = texture(&device, ATLAS, ATLAS, g::TextureFormat::R8Unorm);
        let picture = texture(&device, 1, 1, g::TextureFormat::Bgra8Unorm);
        let (rgba, w, h) = pictures();
        let icon = texture(&device, w, h, g::TextureFormat::Rgba8Unorm);
        upload(&queue, &icon, 0, 0, w, h, &rgba);
        let tiles = texture(&device, 1, 1, g::TextureFormat::Bgra8Unorm);
        let backdrop = texture(&device, 1, 1, g::TextureFormat::Bgra8Unorm);
        let bubble = texture(&device, 1, 1, g::TextureFormat::Bgra8Unorm);
        let proofs = texture(&device, 1, 1, g::TextureFormat::Bgra8Unorm);
        let bind = bind(
            &device,
            &pipeline,
            &sampler,
            [&atlas, &picture, &icon, &tiles, &backdrop, &bubble, &proofs],
        );
        let instances = vertices(&device, 128 * 1024);
        let fonts = snipbara_engine::font::cuts(CUTS)?;
        let caps = fonts.each_ref().map(|font| {
            font.outline(font.glyph_id('H'))
                .zip(font.units_per_em())
                .map_or(0.7, |(h, em)| h.bounds.height().abs() / em)
        });
        Ok(Self {
            device,
            queue,
            #[cfg(target_os = "linux")]
            instance,
            #[cfg(target_os = "linux")]
            adapter,
            surface: Some(surface),
            lost,
            config,
            pipeline,
            bind,
            sampler,
            picture,
            translucent: false,
            atlas,
            icon,
            fonts,
            caps,
            instances,
            tiles,
            marks: vec![],
            tile_size: (1, 1),
            preview: None,
            page: None,
            clips: vec![],
            clip: None,
            backdrop,
            bubble,
            proofs,
            staged: None,
            ground: None,
            cache: HashMap::new(),
            advances: HashMap::new(),
            icons: HashMap::new(),
            crowded: false,
            shelf: [1, 1, 0],
            quads: vec![],
            scale: window.scale_factor() as f32,
            theme: Theme::LIGHT,
            seen: 1.,
            #[cfg(target_os = "linux")]
            frost: None,
            resized: true,
            settle: None,
            heard: None,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32, scale: f32) {
        if width == 0 || height == 0 {
            return;
        }
        self.scale = scale;
        if self.config.width == width && self.config.height == height {
            return;
        }
        self.config.width = width;
        self.config.height = height;
        self.configure();
        self.resized = true;
    }

    fn configure(&self) {
        if let Some(surface) = &self.surface {
            surface.configure(&self.device, &self.config);
        }
    }

    /// Draw into another window from now on.
    #[cfg(target_os = "linux")]
    pub fn enter(&mut self, window: Arc<Window>) -> Result<()> {
        let size = window.inner_size();
        self.scale = window.scale_factor() as f32;
        let surface = self.instance.create_surface(window)?;
        ensure!(
            self.adapter.is_surface_supported(&surface),
            "Cannot display this window"
        );
        self.surface = Some(surface);
        (self.config.width, self.config.height) = (size.width.max(1), size.height.max(1));
        self.configure();
        self.resized = true;
        Ok(())
    }

    /// The window is about to close.
    #[cfg(target_os = "linux")]
    pub fn leave(&mut self) {
        self.surface = None;
    }

    /// macOS applies a new window size a moment later and can bring an older
    /// picture back with it. Returns when to look again, or whether it is time
    /// for another picture.
    pub fn settle(&mut self) -> (Option<Duration>, bool) {
        let Some(at) = self.settle else {
            return (None, false);
        };
        let left = at.saturating_duration_since(Instant::now());
        if left.is_zero() {
            self.settle = None;
            return (None, true);
        }
        (Some(left), false)
    }

    pub fn size(&self) -> (f32, f32) {
        (
            self.config.width as f32 / self.scale,
            self.config.height as f32 / self.scale,
        )
    }

    pub fn set_picture(&mut self, frame: &Frame) {
        self.translucent = frame.translucent();
        self.preview = None;
        self.page = None;
        if (self.picture.width(), self.picture.height()) != (frame.width(), frame.height()) {
            self.picture = texture(
                &self.device,
                frame.width(),
                frame.height(),
                g::TextureFormat::Bgra8Unorm,
            );
            self.rebind();
        }
        upload(
            &self.queue,
            &self.picture,
            0,
            0,
            frame.width(),
            frame.height(),
            frame.bgra(),
        );
    }

    /// The part of the picture that is on the GPU.
    pub fn loaded(&self) -> Area {
        self.page.map_or_else(
            || Area::full(self.picture.width(), self.picture.height()),
            |(part, _)| part,
        )
    }

    /// Replace part of the picture. `area` lies within the loaded part.
    pub fn patch(&mut self, area: Area, pixels: &Frame) {
        let part = self.loaded();
        let (x, y) = (area.x - part.x, area.y - part.y);
        if x + area.w <= self.picture.width() && y + area.h <= self.picture.height() {
            upload(
                &self.queue,
                &self.picture,
                x,
                y,
                area.w,
                area.h,
                pixels.bgra(),
            );
        }
    }

    fn rebind(&mut self) {
        self.bind = self.bound(&self.proofs);
    }

    /// Everything that can be drawn, with these small pictures.
    fn bound(&self, proofs: &g::Texture) -> g::BindGroup {
        bind(
            &self.device,
            &self.pipeline,
            &self.sampler,
            [
                &self.atlas,
                &self.picture,
                &self.icon,
                &self.tiles,
                &self.backdrop,
                &self.bubble,
                proofs,
            ],
        )
    }

    pub fn set_strip(&mut self, tiles: &[(u64, Frame)]) {
        self.marks.clear();
        let (w, h) = tiles
            .first()
            .map_or((1, 1), |(_, f)| (f.width(), f.height()));
        let cols = tiles.len().clamp(1, 12) as u32;
        let rows = tiles.len().div_ceil(cols as usize).max(1) as u32;
        self.tile_size = (w, h);
        self.tiles = texture(
            &self.device,
            w * cols,
            h * rows,
            g::TextureFormat::Bgra8Unorm,
        );
        for (i, (n, tile)) in tiles.iter().enumerate() {
            self.marks.push(*n);
            upload(
                &self.queue,
                &self.tiles,
                (i as u32 % cols) * w,
                (i as u32 / cols) * h,
                w,
                h,
                tile.bgra(),
            );
        }
        self.rebind();
    }

    pub fn approximate(&mut self, frame: u64) {
        self.preview = Some(frame);
    }

    /// Sample only inside the tile's texel centers to avoid adjacent frames
    /// bleeding into the preview when the playhead is moving quickly.
    pub fn thumbnail(&mut self, r: Rect, frame: u64, cover: bool, radius: f32) {
        self.tile(r, UV, frame, cover, radius);
    }

    /// `part` selects a piece of the tile.
    fn tile(&mut self, r: Rect, part: [f32; 4], frame: u64, cover: bool, radius: f32) {
        let Some((i, _)) = self
            .marks
            .iter()
            .enumerate()
            .min_by_key(|(_, n)| n.abs_diff(frame))
        else {
            return;
        };
        let (w, h) = self.tile_size;
        let cols = self.tiles.width() / w;
        let (tw, th) = (self.tiles.width() as f32, self.tiles.height() as f32);
        let x = ((i as u32 % cols) * w) as f32;
        let y = ((i as u32 / cols) * h) as f32;
        let (w, h) = (w as f32, h as f32);
        let (sw, sh) = if cover {
            (w.min(h * r.w / r.h), h.min(w * r.h / r.w))
        } else {
            (w, h)
        };
        let uv = [
            (x + (w - sw) * 0.5 + 0.5) / tw,
            (y + (h - sh) * 0.5 + 0.5) / th,
            (sw - 1.).max(0.) / tw,
            (sh - 1.).max(0.) / th,
        ];
        let uv = [
            uv[0] + part[0] * uv[2],
            uv[1] + part[1] * uv[3],
            uv[2] * part[2],
            uv[3] * part[3],
        ];
        self.quad(r, 0xffffffff, uv, [radius, 0., 4., 0.]);
    }

    pub fn clear_picture(&mut self) {
        if !self.marks.is_empty() {
            self.set_strip(&[]);
        }
        self.preview = None;
        self.page = None;
        self.picture = texture(&self.device, 1, 1, g::TextureFormat::Bgra8Unorm);
        self.rebind();
    }

    fn quad(&mut self, r: Rect, tint: u32, uv: [f32; 4], style: [f32; 4]) {
        let [radius, stroke, mode, angle] = style;
        if r.w <= 0. || r.h <= 0. {
            return;
        }
        let (x, y) = r.mid();
        let (width, height) = self.size();
        let mut color = tint.to_be_bytes().map(|v| v as f32 / 255.);
        color[3] *= self.seen;
        self.quads.push([
            [
                x * 2. / width - 1.,
                1. - y * 2. / height,
                2. / self.config.width as f32,
                -2. / self.config.height as f32,
            ],
            uv,
            color,
            [
                r.w * self.scale,
                r.h * self.scale,
                radius * self.scale,
                stroke * self.scale,
            ],
            [mode, angle.cos(), angle.sin(), 0.],
        ]);
    }

    /// From the top left to the bottom right corner.
    pub fn gradient(&mut self, r: Rect, radius: f32, [a, b]: [u32; 2]) {
        self.quad(r, a, UV, [radius, 0., 7., 0.]);
        if let Some(quad) = self.quads.last_mut() {
            // 24 bits fit a float exactly.
            quad[4][3] = (b >> 8) as f32;
        }
    }

    /// Draw the visible part of a background. `r` is the whole output on
    /// screen and `view` limits what can be seen.
    pub fn stage(&mut self, edit: &Edit, picture: &Original, r: Rect, view: Rect) {
        let (Some(look), crop) = (edit.backdrop, edit.crop) else {
            return;
        };
        let s = self.scale;
        let left = (r.x.max(view.x) * s).round();
        let top = (r.y.max(view.y) * s).round();
        let right = (r.right().min(view.right()) * s).round();
        let bottom = (r.bottom().min(view.bottom()) * s).round();
        if right <= left || bottom <= top {
            return;
        }
        let staged = Staged {
            look,
            crop,
            source: picture.uncovered().bgra().as_ptr() as usize,
            covered: edit.covered(picture.rect()),
            wall: edit.wall.clone(),
            scale: r.w * s / look.place(crop).w as f32,
            window: Area {
                x: (left - r.x * s).max(0.).round() as u32,
                y: (top - r.y * s).max(0.).round() as u32,
                w: (right - left) as u32,
                h: (bottom - top) as u32,
            },
        };
        if self.staged.as_ref() != Some(&staged) {
            let w = staged.window;
            // Scrolling and resizing keep the ground.
            let same = self.staged.as_ref().is_some_and(|s| {
                (s.look, s.crop, s.source, &s.covered, &s.wall)
                    == (look, crop, staged.source, &staged.covered, &staged.wall)
            });
            let ground = self.ground.take().filter(|_| same).unwrap_or_else(|| {
                look.ground(crop, picture, &staged.covered, staged.wall.as_ref())
            });
            let view = look.view(crop, &ground, staged.scale, w);
            self.ground = Some(ground);
            match view {
                Ok(frame) => {
                    if (self.backdrop.width(), self.backdrop.height()) != (w.w, w.h) {
                        self.backdrop =
                            texture(&self.device, w.w, w.h, g::TextureFormat::Bgra8Unorm);
                        self.rebind();
                    }
                    upload(&self.queue, &self.backdrop, 0, 0, w.w, w.h, frame.bgra());
                    self.staged = Some(staged);
                }
                Err(e) => note!("{e:#}"),
            }
        }
        let at = rect(left / s, top / s, (right - left) / s, (bottom - top) / s);
        self.quad(at, 0xffffffff, UV, [0., 0., 6., 0.]);
    }

    /// Pictures that all have the size of `PROOF`, or nothing where one is
    /// still missing.
    #[cfg(target_os = "macos")]
    pub fn set_proofs(&mut self, pictures: &[Option<Frame>]) {
        let ((columns, rows), (w, h)) = (PROOFS, PROOF);
        let (columns, rows) = (columns as u32, rows as u32);
        self.proofs = texture(
            &self.device,
            w * columns,
            h * rows,
            g::TextureFormat::Bgra8Unorm,
        );
        for (i, picture) in (0..columns * rows).zip(pictures) {
            if let Some(frame) = picture {
                let at = (i % columns * w, i / columns * h);
                upload(&self.queue, &self.proofs, at.0, at.1, w, h, frame.bgra());
            }
        }
        self.rebind();
    }

    #[cfg(target_os = "macos")]
    pub fn proof(&mut self, r: Rect, index: usize, radius: f32) {
        let (columns, rows) = PROOFS;
        let (w, h) = (columns as f32, rows as f32);
        let at = ((index % columns) as f32, (index / columns) as f32);
        let uv = [at.0 / w, at.1 / h, 1. / w, 1. / h];
        self.quad(r, 0xffffffff, uv, [radius, 0., 10., 0.]);
    }

    pub fn set_bubble(&mut self, frame: &Frame) {
        let (w, h) = (frame.width(), frame.height());
        if self.bubble_size() != (w, h) {
            self.bubble = texture(&self.device, w, h, g::TextureFormat::Bgra8Unorm);
            self.rebind();
        }
        upload(&self.queue, &self.bubble, 0, 0, w, h, frame.bgra());
    }

    /// In physical pixels.
    pub fn bubble_size(&self) -> (u32, u32) {
        (self.bubble.width(), self.bubble.height())
    }

    pub fn bubble(&mut self, r: Rect) {
        self.quad(r, 0xffffffff, UV, [0., 0., 9., 0.]);
    }

    pub fn fill(&mut self, r: Rect, radius: f32, c: u32) {
        self.quad(r, c, UV, [radius, 0., 0., 0.]);
    }
    /// A circle in the middle of `r`. Its edges are on whole pixels, or one
    /// side of a small one gets softer than the other.
    pub fn disc(&mut self, r: Rect, size: f32, c: u32) -> Rect {
        let dot = self.round(r, size);
        self.fill(dot, dot.w / 2., c);
        dot
    }

    /// Where that circle is.
    fn round(&self, r: Rect, size: f32) -> Rect {
        let (x, y) = r.mid();
        let side = (size * self.scale).round() / self.scale;
        let snap = |v: f32| ((v - side / 2.) * self.scale).round() / self.scale;
        rect(snap(x), snap(y), side, side)
    }

    /// Every hue in a circle.
    #[cfg(target_os = "macos")]
    pub fn wheel(&mut self, r: Rect, size: f32) -> Rect {
        let dot = self.round(r, size);
        self.quad(dot, 0xffffffff, UV, [dot.w / 2., 0., 11., 0.]);
        dot
    }

    pub fn border(&mut self, r: Rect, radius: f32, px: f32, c: u32) {
        self.quad(r, c, UV, [radius, px, 0., 0.]);
    }
    #[cfg(not(target_os = "macos"))]
    pub fn logo(&mut self, r: Rect) {
        self.site(Site::Snipbara, r);
    }
    /// The picture of something that `family.rs` leads to.
    #[cfg(not(target_os = "macos"))]
    pub fn site(&mut self, site: Site, r: Rect) {
        let all = PICTURES.len() as f32;
        let at = PICTURES.iter().position(|(own, _)| *own == site);
        let uv = [at.unwrap_or(0) as f32 / all, 0., 1. / all, 1.];
        self.quad(r, 0xffffffff, uv, [0., 0., 3., 0.]);
    }
    pub fn image(&mut self, r: Rect) {
        if let Some(frame) = self.preview
            && !self.marks.is_empty()
        {
            self.thumbnail(r, frame, false, 0.);
        } else {
            self.image_region(r, UV, 0.);
        }
    }
    /// Draw the piece of the picture that lies in `part`, where `image` is
    /// the whole of it.
    pub fn piece(&mut self, image: Rect, part: Rect, radius: f32) {
        let uv = [
            (part.x - image.x) / image.w,
            (part.y - image.y) / image.h,
            part.w / image.w,
            part.h / image.h,
        ];
        if let Some(frame) = self.preview
            && !self.marks.is_empty()
        {
            self.tile(part, uv, frame, false, radius);
            return;
        }
        // Only the nearby part of a long page is on the GPU.
        let uv = self.page.map_or(uv, |(on, (w, h))| {
            [
                (uv[0] * w - on.x as f32) / on.w as f32,
                (uv[1] * h - on.y as f32) / on.h as f32,
                uv[2] * w / on.w as f32,
                uv[3] * h / on.h as f32,
            ]
        });
        self.image_region(part, uv, radius);
    }

    // Long screenshots can exceed the GPU texture limit. Cache the part
    // around what is visible so ordinary scrolling only changes UVs.
    pub fn load_page(&mut self, frame: &Original, edit: &Edit, image: Rect, view: Rect) {
        self.translucent = frame.translucent();
        let (w, h) = (frame.width(), frame.height());
        let limit = self.device.limits().max_texture_dimension_2d;
        let scale = h as f32 / image.h;
        // Start and length of what is needed and of what to load.
        let span = |start: f32, shown: f32, all: u32| {
            let start = (start * scale).clamp(0., all as f32);
            let shown = (shown * scale).min(all as f32);
            let len = ((shown.ceil() as u32 + 2) * 2).min(limit).min(all);
            let first = (start + (shown - len as f32) * 0.5).max(0.) as u32;
            let end = (start + shown).min(all as f32);
            ((start, end), (first.min(all - len), len))
        };
        let (across, (x, columns)) = span(view.x - image.x, view.w, w);
        let (down, (y, rows)) = span(view.y - image.y, view.h, h);
        let covered = self.page.is_some_and(|(on, _)| {
            let holds = |first: u32, len: u32, (start, end): (f32, f32)| {
                first as f32 <= start && (first + len) as f32 >= end
            };
            holds(on.x, on.w, across) && holds(on.y, on.h, down)
        });
        if !covered {
            if (self.picture.width(), self.picture.height()) != (columns, rows) {
                self.picture = texture(&self.device, columns, rows, g::TextureFormat::Bgra8Unorm);
                self.rebind();
            }
            let part = Area {
                x,
                y,
                w: columns,
                h: rows,
            };
            let pixels = edit.patch(frame, 0, part).expect("part of the page");
            self.page = Some((part, (w as f32, h as f32)));
            upload(
                &self.queue,
                &self.picture,
                0,
                0,
                columns,
                rows,
                pixels.bgra(),
            );
        }
    }

    /// Run this without drawing, to know how much room it takes.
    pub fn measure<T>(&mut self, draw: impl FnOnce(&mut Self) -> T) -> T {
        let (quads, clips, clip) = (self.quads.len(), self.clips.len(), self.clip);
        let heard = self.heard.take();
        let result = draw(self);
        self.quads.truncate(quads);
        self.clips.truncate(clips);
        self.clip = clip;
        self.heard = heard;
        result
    }

    /// Draw nothing outside of these bounds, nor outside of the ones around
    /// them.
    pub fn clip_overlays(&mut self, bounds: Rect, draw: impl FnOnce(&mut Self)) {
        let outer = self.clip.map(|(_, r)| r);
        let bounds = outer.map_or(bounds, |r| {
            let (x, y) = (bounds.x.max(r.x), bounds.y.max(r.y));
            let right = bounds.right().min(r.right());
            let bottom = bounds.bottom().min(r.bottom());
            rect(x, y, (right - x).max(0.), (bottom - y).max(0.))
        });
        self.clip_to(Some(bounds));
        draw(self);
        self.clip_to(outer);
    }

    fn clip_to(&mut self, bounds: Option<Rect>) {
        let now = self.quads.len() as u32;
        if let Some((from, r)) = self.clip {
            self.clips.push((from..now, r));
        }
        self.clip = bounds.map(|r| (now, r));
    }

    pub fn image_region(&mut self, r: Rect, uv: [f32; 4], radius: f32) {
        let mode = if self.translucent { 5. } else { 2. };
        self.quad(r, 0xffffffff, uv, [radius, 0., mode, 0.]);
    }
    /// The same with a hard edge around every pixel, and `beyond` where the
    /// picture has none.
    #[cfg(not(target_os = "macos"))]
    pub fn image_enlarged(&mut self, r: Rect, uv: [f32; 4], radius: f32, beyond: u32) {
        self.quad(r, beyond, uv, [radius, 0., 13., 0.]);
    }
    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), thick: f32, c: u32) {
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy) + thick;
        self.quad(
            rect((a.0 + b.0 - len) / 2., (a.1 + b.1 - thick) / 2., len, thick),
            c,
            UV,
            [thick / 2., 0., 0., dy.atan2(dx)],
        );
    }

    /// Pixels per em, in the unit that ab_glyph scales by.
    fn pixels(&self, t: Type) -> f32 {
        let font = &self.fonts[t.face()];
        t.size * self.scale * font.height_unscaled() / font.units_per_em().unwrap_or(1000.)
    }

    /// Room for one character, in points.
    fn advance(&self, ch: char, t: Type) -> f32 {
        let ch = if t.even && ch.is_ascii_digit() {
            '0'
        } else {
            ch
        };
        let face = t.face();
        let unit = self.advances.get(&(ch, face)).copied().unwrap_or_else(|| {
            let font = &self.fonts[face];
            font.h_advance_unscaled(font.glyph_id(ch)) / font.units_per_em().unwrap_or(1000.)
        });
        unit * t.size + t.tracking()
    }

    pub fn width(&self, s: &str, t: Type) -> f32 {
        s.chars().map(|ch| self.advance(ch, t)).sum()
    }

    /// Find room for a shape and copy it there.
    fn place(&mut self, w: u32, h: u32, pixels: &[u8]) -> Option<[f32; 4]> {
        let [mut sx, mut sy, mut row] = self.shelf;
        if sx + w + 1 >= ATLAS {
            sx = 1;
            sy += row + 2;
            row = 0;
        }
        if sy + h + 1 >= ATLAS || sx + w >= ATLAS {
            self.crowded = true;
            return None;
        }
        upload(&self.queue, &self.atlas, sx, sy, w, h, pixels);
        self.shelf = [sx + w + 2, sy, row.max(h)];
        Some([sx, sy, w, h].map(|v| v as f32 / ATLAS as f32))
    }

    fn glyph(&mut self, ch: char, t: Type, step: u8) -> Glyph {
        let pixels = self.pixels(t);
        let face = t.face();
        // Sizes share a cache entry only if they look the same.
        let key = (
            ch,
            (pixels * 16.).round() as u32,
            face as u8 * STEPS as u8 + step,
        );
        if let Some(glyph) = self.cache.get(&key) {
            return *glyph;
        }
        let font = self.fonts[face].clone();
        let id = font.glyph_id(ch);
        let mut glyph = Glyph {
            offset: Rect::default(),
            uv: UV,
        };
        if !ch.is_whitespace()
            && let Some(outline) = font.outline_glyph(
                id.with_scale_and_position(pixels, point(f32::from(step) / STEPS, 0.)),
            )
        {
            let bounds = outline.px_bounds();
            let (w, h) = (bounds.width() as u32, bounds.height() as u32);
            if w > 0 && h > 0 {
                let mut pixels = vec![0; (w * h) as usize];
                outline.draw(|x, y, a| pixels[(y * w + x) as usize] = (a * 255.).round() as u8);
                let Some(uv) = self.place(w, h, &pixels) else {
                    return glyph;
                };
                glyph.offset = rect(bounds.min.x, bounds.min.y, w as f32, h as f32);
                glyph.uv = uv;
            }
        }
        let unit = font.h_advance_unscaled(id) / font.units_per_em().unwrap_or(1000.);
        self.advances.insert((ch, face), unit);
        self.cache.insert(key, glyph);
        glyph
    }

    /// Our own words at the left of a box, which has to have room for them.
    /// Returns the part of the box they take.
    #[track_caller]
    pub fn text(&mut self, s: &str, r: Rect, t: Type, c: Color) -> Rect {
        self.fits(s, r, t);
        self.line_of(s, r, 0., t, c)
    }

    #[track_caller]
    pub fn center(&mut self, s: &str, r: Rect, t: Type, c: Color) -> Rect {
        self.fits(s, r, t);
        self.line_of(s, r, 0.5, t, c)
    }

    #[track_caller]
    pub fn right(&mut self, s: &str, r: Rect, t: Type, c: Color) -> Rect {
        self.fits(s, r, t);
        self.line_of(s, r, 1., t, c)
    }

    /// Words of someone else, as long as they like. The end is cut off if
    /// there is no room for it.
    pub fn cut(&mut self, s: &str, r: Rect, t: Type, c: Color) -> Rect {
        self.line_of(s, r, 0., t, c)
    }

    /// Whoever changes a text or a box finds out right away if they don't go
    /// together.
    #[track_caller]
    fn fits(&self, s: &str, r: Rect, t: Type) {
        if cfg!(debug_assertions) {
            let over = self.width(s, t) - r.w;
            if over > 0.5 {
                let at = std::panic::Location::caller();
                note!("A text is {over:.1} points too long for its box: {at}");
            }
        }
    }

    /// As much of a text as there is room for, and "…" if that isn't all.
    pub fn shorten<'a>(&self, s: &'a str, room: f32, t: Type) -> Cow<'a, str> {
        // Widths add up to a little more or less than a box made for them.
        if self.width(s, t) <= room + 0.1 {
            return s.into();
        }
        let mut left = room - self.advance('…', t);
        if left < 0. {
            return "".into();
        }
        let end = s.char_indices().find(|(_, ch)| {
            left -= self.advance(*ch, t);
            left < 0.
        });
        let line = &s[..end.map_or(s.len(), |(at, _)| at)];
        format!("{}…", line.trim_end()).into()
    }

    /// `part` is 0 at the left of the box and 1 at its right.
    fn line_of(&mut self, s: &str, r: Rect, part: f32, t: Type, c: Color) -> Rect {
        let line = self.shorten(s, r.w, t);
        let wide = self.width(&line, t);
        // A box may go on forever for something that grows with its text.
        let free = if part > 0. { r.w - wide } else { 0. };
        let at = rect(r.x + free.max(0.) * part, r.y, wide, r.h);
        self.letters(&line, at.x, r.mid().1, t, c);
        if let Some(heard) = &mut self.heard {
            let tall = rect(at.x, r.mid().1 - t.size * 0.7, wide, t.size * 1.4);
            heard.push((s.to_owned(), tall));
        }
        at
    }

    /// Letters from `x` on, with the capital ones centered on `cy`.
    fn letters(&mut self, s: &str, x: f32, cy: f32, t: Type, c: Color) {
        let scale = self.scale;
        let baseline = ((cy + self.caps[t.face()] * t.size / 2.) * scale).round();
        let mut x = x;
        for ch in s.chars() {
            let advance = self.advance(ch, t);
            let mut left = x;
            if t.even && ch.is_ascii_digit() {
                left += (advance - self.advance(ch, Type { even: false, ..t })) / 2.;
            }
            let at = (left * scale * STEPS).round() / STEPS;
            let step = ((at - at.floor()) * STEPS) as u8;
            let glyph = self.glyph(ch, t, step);
            if glyph.offset.w > 0. {
                let r = glyph.offset;
                self.quad(
                    rect(
                        (at.floor() + r.x) / scale,
                        (baseline + r.y) / scale,
                        r.w / scale,
                        r.h / scale,
                    ),
                    c,
                    glyph.uv,
                    [0., 0., 1., 0.],
                );
            }
            x += advance;
        }
    }

    /// `size` is the side of the icon's box, centered in `r`.
    pub fn icon(&mut self, icon: Icon, r: Rect, size: f32, c: Color) {
        let pixels = (size * self.scale).round();
        let key = (icon, pixels as u32);
        let uv = match self.icons.get(&key) {
            Some(uv) => *uv,
            None => {
                // The same line weight at every size.
                let stroke = self.scale * if size < 14. { 1.3 } else { 1.5 };
                let shape = icon.coverage(key.1, stroke);
                let Some(uv) = self.place(key.1, key.1, &shape) else {
                    return;
                };
                self.icons.insert(key, uv);
                uv
            }
        };
        let (x, y) = r.mid();
        let side = pixels / self.scale;
        let snap = |v: f32| (v * self.scale).round() / self.scale;
        let at = rect(snap(x - side / 2.), snap(y - side / 2.), side, side);
        self.quad(at, c, uv, [0., 0., 1., 0.]);
    }

    /// A soft shadow below `r`.
    pub fn shadow(&mut self, r: Rect, radius: f32, blur: f32, down: f32, c: Color) {
        let r = rect(r.x, r.y + down, r.w, r.h).inset(-blur);
        self.quad(r, c, UV, [radius, blur, 8., 0.]);
    }

    /// Forget old letters if there was no room for new ones. Returns true if
    /// the last picture is missing some.
    pub fn tidy(&mut self) -> bool {
        if !std::mem::take(&mut self.crowded) {
            return false;
        }
        self.cache.clear();
        self.icons.clear();
        self.shelf = [1, 1, 0];
        true
    }

    pub fn present(&mut self, window: &Window) {
        match self.show(g::Color::BLACK, || window.pre_present_notify()) {
            Shown::Done => {
                if std::mem::take(&mut self.resized) {
                    self.settle = Some(Instant::now() + Duration::from_millis(50));
                }
            }
            Shown::Again => window.request_redraw(),
            Shown::Nothing => {}
        }
    }

    /// Something that floats on the screen, `size` pixels large.
    #[cfg(target_os = "linux")]
    pub fn sheet(&self, target: g::SurfaceTargetUnsafe, size: (u32, u32)) -> Result<Sheet> {
        // SAFETY: whoever floats it keeps both handles until the sheet is gone.
        let surface = unsafe { self.instance.create_surface_unsafe(target) }?;
        let can = surface.get_capabilities(&self.adapter);
        ensure!(
            can.formats.contains(&self.config.format)
                && can
                    .alpha_modes
                    .contains(&g::CompositeAlphaMode::PreMultiplied),
            "Nothing see-through can be shown here"
        );
        let mut config = self.config.clone();
        config.alpha_mode = g::CompositeAlphaMode::PreMultiplied;
        // The other way waits for the screen, and that can take for ever if
        // something covers it.
        if can.present_modes.contains(&g::PresentMode::Mailbox) {
            config.present_mode = g::PresentMode::Mailbox;
        }
        (config.width, config.height) = (size.0.max(1), size.1.max(1));
        surface.configure(&self.device, &config);
        Ok(Sheet {
            surface: Some(surface),
            config,
            board: None,
        })
    }

    /// Load pictures for this one only. Returns where to find each of them.
    #[cfg(target_os = "linux")]
    pub fn load(&self, sheet: &mut Sheet, pictures: &[&Frame]) -> Vec<[f32; 4]> {
        let w = pictures.iter().map(|p| p.width()).max().unwrap_or(1);
        let h = pictures.iter().map(|p| p.height()).sum::<u32>().max(1);
        let board = texture(&self.device, w, h, g::TextureFormat::Bgra8Unorm);
        let mut y = 0;
        let place = |picture: &&Frame| {
            let (own, tall) = (picture.width(), picture.height());
            upload(&self.queue, &board, 0, y, own, tall, picture.bgra());
            let part = |n: u32, all: u32| n as f32 / all as f32;
            let at = [0., part(y, h), part(own, w), part(tall, h)];
            y += tall;
            at
        };
        let places = pictures.iter().map(place).collect();
        sheet.board = Some(board);
        places
    }

    /// Load the only picture of this one, in the place of the one before.
    #[cfg(target_os = "linux")]
    pub fn renew(&self, sheet: &mut Sheet, picture: &Frame) -> [f32; 4] {
        let (w, h) = (picture.width(), picture.height());
        let fits = |board: &&g::Texture| (board.width(), board.height()) == (w, h);
        let Some(board) = sheet.board.as_ref().filter(fits) else {
            return self.load(sheet, &[picture])[0];
        };
        upload(&self.queue, board, 0, 0, w, h, picture.bgra());
        UV
    }

    /// One of the pictures that `load` has placed.
    #[cfg(target_os = "linux")]
    pub fn loaded_picture(&mut self, r: Rect, at: [f32; 4], radius: f32, see_through: bool) {
        let mode = if see_through { 10. } else { 12. };
        self.quad(r, 0xffffffff, at, [radius, 0., mode, 0.]);
    }

    /// Whole pixels, so a picture that rests is sharp.
    #[cfg(target_os = "linux")]
    pub fn snapped(&self, r: Rect) -> Rect {
        let snap = |v: f32| (v * self.scale).round() / self.scale;
        let (x, y) = (snap(r.x), snap(r.y));
        rect(x, y, snap(r.w), snap(r.h))
    }

    /// Draw on it instead of the window. Returns false if it has to be drawn
    /// again.
    #[cfg(target_os = "linux")]
    pub fn draw_on(
        &mut self,
        sheet: &mut Sheet,
        size: (u32, u32),
        scale: f32,
        draw: impl FnOnce(&mut Self),
    ) -> bool {
        let scale = std::mem::replace(&mut self.scale, scale);
        let heard = self.heard.take();
        std::mem::swap(&mut self.surface, &mut sheet.surface);
        std::mem::swap(&mut self.config, &mut sheet.config);
        let bind = sheet.board.as_ref().map(|board| {
            let with = self.bound(board);
            std::mem::replace(&mut self.bind, with)
        });
        if (self.config.width, self.config.height) != size {
            (self.config.width, self.config.height) = size;
            self.configure();
        }
        draw(self);
        self.seen = 1.;
        let shown = self.show(g::Color::TRANSPARENT, || {});
        if let Some(bind) = bind {
            self.bind = bind;
        }
        std::mem::swap(&mut self.config, &mut sheet.config);
        std::mem::swap(&mut self.surface, &mut sheet.surface);
        (self.heard, self.scale) = (heard, scale);
        !matches!(shown, Shown::Again)
    }

    fn show(&mut self, ground: g::Color, before: impl FnOnce()) -> Shown {
        let quads = std::mem::take(&mut self.quads);
        let clips = std::mem::take(&mut self.clips);
        let Some(surface) = &self.surface else {
            return Shown::Nothing;
        };
        // Asking again would go on for ever.
        if self.lost.load(Ordering::Acquire) {
            return Shown::Nothing;
        }
        let frame = match surface.get_current_texture() {
            g::CurrentSurfaceTexture::Success(frame)
            | g::CurrentSurfaceTexture::Suboptimal(frame) => frame,
            g::CurrentSurfaceTexture::Lost | g::CurrentSurfaceTexture::Outdated => {
                self.configure();
                return Shown::Again;
            }
            _ => return Shown::Nothing,
        };
        let view = frame.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let data = bytemuck::cast_slice(&quads);
        if self.instances.size() < data.len() as u64 {
            self.instances = vertices(&self.device, data.len().next_power_of_two() as u64);
        }
        self.queue.write_buffer(&self.instances, 0, data);
        {
            let mut pass = encoder.begin_render_pass(&g::RenderPassDescriptor {
                color_attachments: &[Some(g::RenderPassColorAttachment {
                    view: &view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: g::Operations {
                        load: g::LoadOp::Clear(ground),
                        store: g::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind, &[]);
            pass.set_vertex_buffer(0, self.instances.slice(..));
            let mut start = 0;
            // They never overlap, and later ones were drawn later.
            for (range, bounds) in clips {
                let (w, h) = (self.config.width, self.config.height);
                let x = ((bounds.x * self.scale).round() as u32).min(w);
                let right = ((bounds.right() * self.scale).round() as u32).min(w);
                let y = ((bounds.y * self.scale).round() as u32).min(h);
                let bottom = ((bounds.bottom() * self.scale).round() as u32).min(h);
                pass.draw(0..6, start..range.start);
                start = range.end;
                if bottom > y && right > x {
                    pass.set_scissor_rect(x, y, right - x, bottom - y);
                    pass.draw(0..6, range);
                    pass.set_scissor_rect(0, 0, w, h);
                }
            }
            pass.draw(0..6, start..quads.len() as u32);
        }
        self.queue.submit([encoder.finish()]);
        before();
        self.queue.present(frame);
        self.quads = quads;
        self.quads.clear();
        Shown::Done
    }
}
