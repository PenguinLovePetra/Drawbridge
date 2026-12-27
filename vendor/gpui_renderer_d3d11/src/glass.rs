//! Glass panes: quads that show what is painted behind them, blurred and bent at the rim.
//!
//! This file is not part of the upstream crate. See README.md.
//!
//! GPUI's scene has no primitive for this. A pane therefore travels through the scene as a
//! plain quad whose gradient has an impossible angle, and the renderer replaces that quad
//! with the pane. [`Glass::background`] and [`Glass::read`] are the only places that know
//! how the values are packed.

use std::slice;

use anyhow::{Context, Result};
use gpui::{
    Background, Bounds, Hsla, Point, Quad, ScaledPixels, linear_color_stop, linear_gradient, point,
};
use windows::Win32::Graphics::{
    Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP,
    Direct3D11::*,
    Dxgi::Common::{
        DXGI_FORMAT, DXGI_FORMAT_R11G11B10_FLOAT, DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC,
    },
};

use crate::directx_renderer::{
    RENDER_TARGET_FORMAT, create_constant_buffer, create_glass_blend_state, create_depth_stencil_state,
    create_fragment_shader, create_opaque_blend_state, create_vertex_shader,
    shader_resources::{ShaderModule, ShaderStage, shader_bytes},
    update_buffer,
};

/// Angles from here on mark a quad as glass. Real gradients stay within a few turns.
const MARK: f32 = 100_000.;
const KIND_STEP: f32 = 10_000.;

/// What a marked quad draws.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum GlassKind {
    /// A pane with a rounded rim that bends light.
    #[default]
    Pane,
    /// A veil without a rim that fades out towards its bottom and left edges, over `bezel`.
    Veil,
    /// Only the shadow that a pane would cast, for panes that must not darken each other.
    Shadow,
}

/// How a pane looks. Lengths are in physical pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Glass {
    pub kind: GlassKind,
    pub radius: f32,
    /// Standard deviation of the blur.
    pub blur: f32,
    /// Width of the curved rim, which bends what is behind it.
    pub bezel: f32,
    /// Relative luminance that what is behind the pane is compressed below.
    pub brightest: f32,
    /// A gray laid over what is behind the pane, and how much of it.
    pub gray: f32,
    pub cover: f32,
    /// Strength of the light along the rim.
    pub rim: f32,
    /// A light that follows the mouse, relative to the pane's center.
    pub pointer: Point<f32>,
    /// Elevation, which decides the size of the shadow.
    pub elevation: f32,
}

impl Glass {
    /// The brightest gray that can be seen through a pane, when a part of `hole` of the window
    /// behind it is transparent and something white is behind the window.
    pub fn brightest_gray(&self, hole: f32) -> f32 {
        let hole = hole * self.through();
        (self.gray_limit() - hole).max(0.03) + hole
    }

    /// `brightest` as a gray.
    fn gray_limit(&self) -> f32 {
        1.055 * self.brightest.max(0.001).powf(1. / 2.4) - 0.055
    }

    /// How much of the window's transparency is left behind the pane. Darker panes let less of
    /// it through. A veil has to go unnoticed, so it leaves the window as it is.
    fn through(&self) -> f32 {
        match self.kind {
            GlassKind::Veil => 1.,
            GlassKind::Pane | GlassKind::Shadow => (self.gray_limit() * 2.7).clamp(0., 0.8),
        }
    }

    /// The background that turns a square quad without borders into this pane.
    pub fn background(&self) -> Background {
        let kind = match self.kind {
            GlassKind::Pane => 0.,
            GlassKind::Veil => 1.,
            GlassKind::Shadow => 2.,
        };
        let elevation = self.elevation.clamp(0., KIND_STEP / 2.);
        // Fading an element multiplies both alphas, so the second one tells how far it has faded.
        let first = Hsla {
            h: self.pointer.x,
            s: self.pointer.y,
            l: self.gray,
            a: self.cover.clamp(0., 1.),
        };
        let second = Hsla {
            h: self.radius,
            s: self.blur,
            l: self.bezel,
            a: 1.,
        };
        linear_gradient(
            MARK + kind * KIND_STEP + elevation,
            linear_color_stop(first, self.brightest),
            linear_color_stop(second, self.rim),
        )
    }

    /// The pane in a quad's background and its opacity, if the quad is marked.
    fn read(background: &Background) -> Option<(Glass, f32)> {
        // GPUI uploads this struct to the GPU as it is, so its layout is as fixed as the shader's.
        const { assert!(size_of::<Background>() == 72 && align_of::<Background>() == 4) };
        // SAFETY: `Background` is `repr(C)`, has the size and alignment of `[u32; 18]`, and
        // consists only of four-byte fields without padding.
        let words = unsafe { &*(background as *const Background).cast::<[u32; 18]>() };
        let value = |ix: usize| f32::from_bits(words[ix]);
        const LINEAR_GRADIENT: u32 = 1;
        let marked = value(6) - MARK;
        if words[0] != LINEAR_GRADIENT || !(0. ..KIND_STEP * 3.).contains(&marked) {
            return None;
        }
        let presence = value(15);
        let glass = Glass {
            kind: match (marked / KIND_STEP) as u32 {
                0 => GlassKind::Pane,
                1 => GlassKind::Veil,
                _ => GlassKind::Shadow,
            },
            pointer: point(value(7), value(8)),
            gray: value(9),
            cover: value(10) / presence.max(1e-4),
            brightest: value(11),
            radius: value(12),
            blur: value(13),
            bezel: value(14),
            rim: value(16),
            elevation: marked % KIND_STEP,
        };
        Some((glass, presence))
    }
}

/// A pane at its place in [`gpui::Scene::quads`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct Placed {
    pub(crate) index: usize,
    glass: Glass,
    presence: f32,
    bounds: Bounds<ScaledPixels>,
    mask: Bounds<ScaledPixels>,
}

pub(crate) fn find(quads: &[Quad]) -> Vec<Placed> {
    let placed = |(index, quad): (usize, &Quad)| {
        let (glass, presence) = Glass::read(&quad.background)?;
        Some(Placed {
            index,
            glass,
            presence,
            bounds: quad.bounds,
            mask: quad.content_mask.bounds,
        })
    };
    quads.iter().enumerate().filter_map(placed).collect()
}

/// A rectangle of whole pixels: left, top, right, bottom.
type Region = [u32; 4];

/// The pixels a pane needs from behind it, on a grid that every level of the blur shares.
fn region_behind(pane: &Placed, width: u32, height: u32) -> Option<Region> {
    const GRID: f32 = (1 << (LEVELS - 1)) as f32;
    let shown = pane.bounds.intersect(&pane.mask);
    if shown.is_empty() {
        return None;
    }
    // The rim never looks further than about twice its width, and only inwards.
    let reach = pane.glass.blur * 3. + 2.;
    let low = |value: ScaledPixels, most: u32| {
        let value = ((value.as_f32() - reach) / GRID).floor() * GRID;
        value.clamp(0., most as f32) as u32
    };
    let high = |value: ScaledPixels, most: u32| {
        let value = ((value.as_f32() + reach) / GRID).ceil() * GRID;
        value.clamp(0., most as f32) as u32
    };
    // Bending can look past the part that is not clipped, but not past the pane.
    let bend = ScaledPixels(pane.glass.bezel * 2.);
    let seen = shown.dilate(bend).intersect(&pane.bounds);
    let region = [
        low(seen.left(), width),
        low(seen.top(), height),
        high(seen.right(), width),
        high(seen.bottom(), height),
    ];
    (region[0] < region[2] && region[1] < region[3]).then_some(region)
}

/// The level to blur in, and the deviation that is left there. Each level halves the picture,
/// which keeps the number of samples the same for every amount of blur.
fn level_for(blur: f32) -> (usize, f32) {
    let mut level = 0;
    let mut blur = blur.max(0.01);
    while blur > 4. && level + 1 < LEVELS {
        blur /= 2.;
        level += 1;
    }
    (level, blur.min(5.))
}

const LEVELS: usize = 5;

struct Layer {
    texture: ID3D11Texture2D,
    target: Option<ID3D11RenderTargetView>,
    view: Option<ID3D11ShaderResourceView>,
    width: u32,
    height: u32,
}

impl Layer {
    fn new(device: &ID3D11Device, width: u32, height: u32, format: DXGI_FORMAT) -> Result<Layer> {
        let desc = D3D11_TEXTURE2D_DESC {
            Width: width,
            Height: height,
            MipLevels: 1,
            ArraySize: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: (D3D11_BIND_SHADER_RESOURCE.0 | D3D11_BIND_RENDER_TARGET.0) as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let (mut texture, mut target, mut view) = (None, None, None);
        unsafe {
            device.CreateTexture2D(&desc, None, Some(&mut texture))?;
            let texture: &ID3D11Texture2D = texture.as_ref().context("missing glass texture")?;
            device.CreateRenderTargetView(texture, None, Some(&mut target))?;
            device.CreateShaderResourceView(texture, None, Some(&mut view))?;
        }
        Ok(Layer {
            texture: texture.context("missing glass texture")?,
            target,
            view,
            width,
            height,
        })
    }
}

/// Copies of the window that panes are made from, kept between frames.
struct Backdrop {
    width: u32,
    height: u32,
    transparent: bool,
    sharp: Layer,
    /// Two pictures for each level, so that one can be blurred into the other.
    soft: Vec<[Layer; 2]>,
}

impl Backdrop {
    fn new(
        device: &ID3D11Device,
        width: u32,
        height: u32,
        transparent: bool,
    ) -> Result<Backdrop> {
        // Twice the size, so alpha is only kept where there is any.
        let format = match transparent {
            true => DXGI_FORMAT_R16G16B16A16_FLOAT,
            false => DXGI_FORMAT_R11G11B10_FLOAT,
        };
        let soft = (0..LEVELS).map(|level| {
            let part = |length: u32| length.div_ceil(1 << level).max(1);
            let layer = || {
                Layer::new(device, part(width), part(height), format)
            };
            Ok([layer()?, layer()?])
        });
        Ok(Backdrop {
            width,
            height,
            transparent,
            sharp: Layer::new(device, width, height, RENDER_TARGET_FORMAT)?,
            soft: soft.collect::<Result<_>>()?,
        })
    }
}

impl Backdrop {
    /// A clearer picture for the rim, left over from halving the window down to `level`. The
    /// window itself is too detailed: squeezed into the rim, it turns into streaks.
    fn clear(&self, level: usize) -> (&Layer, usize) {
        match level {
            0 | 1 => (&self.soft[level][0], level),
            _ => (&self.soft[level - 1][0], level - 1),
        }
    }
}

/// See `BlurParams` in glass.hlsl.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
struct BlurParams {
    /// Left, top, right, bottom, in pixels of the target.
    region: [f32; 4],
    /// Left, top, right, bottom of the pixel centers that may be read from the source.
    readable: [f32; 4],
    target_size: [f32; 2],
    source_size: [f32; 2],
    direction: [f32; 2],
    deviation: f32,
    _pad: f32,
}

/// See `GlassParams` in glass.hlsl.
#[derive(Clone, Copy, Debug, Default)]
#[repr(C)]
struct GlassParams {
    bounds: [f32; 4],
    mask: [f32; 4],
    readable: [f32; 4],
    viewport: [f32; 2],
    soft_size: [f32; 2],
    clear_readable: [f32; 4],
    clear_size: [f32; 2],
    clear_scale: f32,
    through: f32,
    pointer: [f32; 2],
    soft_scale: f32,
    kind: u32,
    radius: f32,
    bezel: f32,
    brightest: f32,
    presence: f32,
    gray: f32,
    cover: f32,
    rim: f32,
    elevation: f32,
}

struct Shaders {
    vertex: ID3D11VertexShader,
    fragment: ID3D11PixelShader,
}

impl Shaders {
    fn new(device: &ID3D11Device, module: ShaderModule) -> Result<Shaders> {
        let vertex = shader_bytes(module, ShaderStage::Vertex)?;
        let fragment = shader_bytes(module, ShaderStage::Fragment)?;
        Ok(Shaders {
            vertex: create_vertex_shader(device, vertex)?,
            fragment: create_fragment_shader(device, fragment)?,
        })
    }
}

/// Where the window is drawn, to go back to after preparing what is behind a pane.
pub(crate) struct Target<'a> {
    pub(crate) texture: &'a ID3D11Texture2D,
    pub(crate) view: &'a Option<ID3D11RenderTargetView>,
    pub(crate) depth: Option<&'a ID3D11DepthStencilView>,
    /// Its depth range is the pane's place among the quads.
    pub(crate) viewport: D3D11_VIEWPORT,
    /// Whether what is behind the window can be seen through it.
    pub(crate) transparent: bool,
}

pub(crate) struct GlassPipeline {
    down: Shaders,
    blur: Shaders,
    glass: Shaders,
    blur_params: Option<ID3D11Buffer>,
    glass_params: Option<ID3D11Buffer>,
    replace: ID3D11BlendState,
    blend: ID3D11BlendState,
    depth: ID3D11DepthStencilState,
    /// Made when the first pane is drawn, so windows without glass don't pay for it.
    backdrop: Option<Backdrop>,
}

impl GlassPipeline {
    pub(crate) fn new(device: &ID3D11Device) -> Result<GlassPipeline> {
        Ok(GlassPipeline {
            down: Shaders::new(device, ShaderModule::BackdropDown)?,
            blur: Shaders::new(device, ShaderModule::BackdropBlur)?,
            glass: Shaders::new(device, ShaderModule::Glass)?,
            blur_params: create_constant_buffer::<BlurParams>(device)?,
            glass_params: create_constant_buffer::<GlassParams>(device)?,
            replace: create_opaque_blend_state(device)?,
            blend: create_glass_blend_state(device)?,
            depth: create_depth_stencil_state(device, D3D11_DEPTH_WRITE_MASK_ZERO)?,
            backdrop: None,
        })
    }

    /// Forgets the copies of the window, which are as large as the window was.
    pub(crate) fn release_backdrop(&mut self) {
        self.backdrop = None;
    }

    pub(crate) fn draw(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        target: &Target,
        pane: &Placed,
    ) -> Result<()> {
        let (width, height) = (target.viewport.Width as u32, target.viewport.Height as u32);
        let Some(region) = region_behind(pane, width, height) else {
            return Ok(());
        };
        let (level, deviation) = level_for(pane.glass.blur);
        let mut params = pane.params(target, level);
        if pane.glass.kind != GlassKind::Shadow {
            let fits = |kept: &Backdrop| {
                (kept.width, kept.height, kept.transparent) == (width, height, target.transparent)
            };
            if !self.backdrop.as_ref().is_some_and(fits) {
                self.backdrop = None;
                self.backdrop = Some(Backdrop::new(device, width, height, target.transparent)?);
            }
            let backdrop = self.backdrop.as_ref().context("missing glass backdrop")?;
            self.prepare(context, sampler, target, backdrop, region, level, deviation)?;
            let soft = &backdrop.soft[level][0];
            params.soft_size = [soft.width as f32, soft.height as f32];
            params.readable = readable(part(region, level, soft));
            let (clear, clear_level) = backdrop.clear(level);
            params.clear_size = [clear.width as f32, clear.height as f32];
            params.clear_readable = readable(part(region, clear_level, clear));
            params.clear_scale = 1. / (1 << clear_level) as f32;
        }
        let views = match self.backdrop.as_ref() {
            Some(backdrop) if pane.glass.kind != GlassKind::Shadow => [
                backdrop.soft[level][0].view.clone(),
                backdrop.clear(level).0.view.clone(),
            ],
            _ => [None, None],
        };
        let buffer = self.glass_params.as_ref().context("missing glass buffer")?;
        update_buffer(context, buffer, &[params])?;
        unsafe {
            context.OMSetRenderTargets(Some(slice::from_ref(target.view)), target.depth);
            context.RSSetViewports(Some(&[target.viewport]));
            context.VSSetConstantBuffers(PARAMS_SLOT, Some(slice::from_ref(&self.glass_params)));
            context.PSSetConstantBuffers(PARAMS_SLOT, Some(slice::from_ref(&self.glass_params)));
            context.PSSetSamplers(0, Some(slice::from_ref(sampler)));
            context.PSSetShaderResources(PICTURE_SLOT, Some(&views));
            self.glass.draw(context, &self.blend, &self.depth);
            // The pictures are drawn into for the next pane.
            context.PSSetShaderResources(PICTURE_SLOT, Some(&[None, None]));
        }
        Ok(())
    }

    /// Copies what the window shows in `region`, and blurs it into the first picture of `level`.
    fn prepare(
        &self,
        context: &ID3D11DeviceContext,
        sampler: &Option<ID3D11SamplerState>,
        target: &Target,
        backdrop: &Backdrop,
        region: Region,
        level: usize,
        deviation: f32,
    ) -> Result<()> {
        let [left, top, right, bottom] = region;
        let copied = D3D11_BOX {
            left,
            top,
            front: 0,
            right,
            bottom,
            back: 1,
        };
        unsafe {
            let sharp = &backdrop.sharp.texture;
            context.CopySubresourceRegion(sharp, 0, left, top, 0, target.texture, 0, Some(&copied));
            context.PSSetSamplers(0, Some(slice::from_ref(sampler)));
        }
        let mut source = (&backdrop.sharp, 0);
        for next in 1..=level {
            let into = &backdrop.soft[next][0];
            self.pass(
                context,
                &self.down,
                source,
                (into, next),
                region,
                [0.; 2],
                0.,
            )?;
            source = (into, next);
        }
        let [first, second] = &backdrop.soft[level];
        let across = (second, level);
        self.pass(
            context,
            &self.blur,
            source,
            across,
            region,
            [1., 0.],
            deviation,
        )?;
        let along = (first, level);
        self.pass(
            context,
            &self.blur,
            across,
            along,
            region,
            [0., 1.],
            deviation,
        )
    }

    fn pass(
        &self,
        context: &ID3D11DeviceContext,
        shaders: &Shaders,
        (source, source_level): (&Layer, usize),
        (into, level): (&Layer, usize),
        region: Region,
        direction: [f32; 2],
        deviation: f32,
    ) -> Result<()> {
        let (width, height) = (into.width as f32, into.height as f32);
        let params = BlurParams {
            region: part(region, level, into),
            readable: readable(part(region, source_level, source)),
            target_size: [width, height],
            source_size: [source.width as f32, source.height as f32],
            direction,
            deviation,
            _pad: 0.,
        };
        let buffer = self.blur_params.as_ref().context("missing blur buffer")?;
        update_buffer(context, buffer, &[params])?;
        let viewport = D3D11_VIEWPORT {
            TopLeftX: 0.,
            TopLeftY: 0.,
            Width: width,
            Height: height,
            MinDepth: 0.,
            MaxDepth: 1.,
        };
        unsafe {
            context.PSSetShaderResources(PICTURE_SLOT, Some(&[None]));
            context.OMSetRenderTargets(Some(slice::from_ref(&into.target)), None);
            context.RSSetViewports(Some(&[viewport]));
            context.VSSetConstantBuffers(PARAMS_SLOT, Some(slice::from_ref(&self.blur_params)));
            context.PSSetConstantBuffers(PARAMS_SLOT, Some(slice::from_ref(&self.blur_params)));
            context.PSSetShaderResources(PICTURE_SLOT, Some(slice::from_ref(&source.view)));
            shaders.draw(context, &self.replace, &self.depth);
        }
        Ok(())
    }
}

/// Slots that the other pipelines leave alone. Paths keep theirs bound for the whole frame.
const PARAMS_SLOT: u32 = 2;
const PICTURE_SLOT: u32 = 4;

impl Shaders {
    /// # Safety
    /// Everything the shaders read must be bound.
    unsafe fn draw(
        &self,
        context: &ID3D11DeviceContext,
        blend: &ID3D11BlendState,
        depth: &ID3D11DepthStencilState,
    ) {
        unsafe {
            context.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLESTRIP);
            context.VSSetShader(&self.vertex, None);
            context.PSSetShader(&self.fragment, None);
            context.OMSetBlendState(blend, None, 0xFFFFFFFF);
            context.OMSetDepthStencilState(depth, 0);
            context.Draw(4, 0);
        }
    }
}

/// `region` in the pixels of a level.
fn part(region: Region, level: usize, layer: &Layer) -> [f32; 4] {
    let [left, top, right, bottom] = region;
    let step = 1 << level;
    [
        (left / step) as f32,
        (top / step) as f32,
        right.div_ceil(step).min(layer.width) as f32,
        bottom.div_ceil(step).min(layer.height) as f32,
    ]
}

/// What lies outside the region is left over from another pane.
fn readable([left, top, right, bottom]: [f32; 4]) -> [f32; 4] {
    [left + 0.5, top + 0.5, right - 0.5, bottom - 0.5]
}

impl Placed {
    fn params(&self, target: &Target, level: usize) -> GlassParams {
        let corners = |bounds: &Bounds<ScaledPixels>| {
            [bounds.left(), bounds.top(), bounds.right(), bounds.bottom()].map(ScaledPixels::as_f32)
        };
        let glass = &self.glass;
        GlassParams {
            bounds: corners(&self.bounds),
            mask: corners(&self.mask),
            readable: [0.; 4],
            viewport: [target.viewport.Width, target.viewport.Height],
            soft_size: [1.; 2],
            clear_readable: [0.; 4],
            clear_size: [1.; 2],
            clear_scale: 1.,
            through: glass.through(),
            pointer: [glass.pointer.x, glass.pointer.y],
            soft_scale: 1. / (1 << level) as f32,
            kind: glass.kind as u32,
            radius: glass.radius,
            bezel: glass.bezel.max(0.5),
            brightest: glass.brightest.max(0.001),
            presence: self.presence,
            gray: glass.gray,
            cover: glass.cover,
            rim: glass.rim,
            elevation: glass.elevation,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ContentMask, size, solid_background};

    fn pane() -> Glass {
        Glass {
            kind: GlassKind::Veil,
            radius: 26.,
            blur: 14.,
            bezel: 18.,
            brightest: 0.09,
            gray: 1.,
            cover: 0.12,
            rim: 0.8,
            pointer: point(-120., 40.),
            elevation: 36.5,
        }
    }

    #[test]
    fn a_pane_survives_the_trip_through_a_quad() {
        let (read, presence) = Glass::read(&pane().background()).unwrap();
        assert_eq!((read, presence), (pane(), 1.));
        let (faded, presence) = Glass::read(&pane().background().opacity(0.25)).unwrap();
        assert_eq!(presence, 0.25);
        assert!((faded.cover - pane().cover).abs() < 1e-5);
        for kind in [GlassKind::Pane, GlassKind::Veil, GlassKind::Shadow] {
            let glass = Glass { kind, ..pane() };
            assert_eq!(Glass::read(&glass.background()).unwrap().0, glass);
        }
    }

    #[test]
    fn ordinary_backgrounds_are_not_glass() {
        let stop = linear_color_stop(gpui::red(), 0.);
        for background in [
            solid_background(gpui::red()),
            linear_gradient(150., stop, stop),
            linear_gradient(-720., stop, stop),
            gpui::pattern_slash(gpui::red(), 9., 9.),
        ] {
            assert!(Glass::read(&background).is_none());
        }
    }

    #[test]
    fn the_region_stays_inside_the_window() {
        let place = |x: f32, y: f32, width: f32, height: f32| {
            let bounds = Bounds::new(point(x, y), size(width, height)).map(ScaledPixels);
            let mask = Bounds::new(point(0., 0.), size(801., 603.)).map(ScaledPixels);
            let quad = Quad {
                bounds,
                content_mask: ContentMask { bounds: mask },
                background: pane().background(),
                ..Quad::default()
            };
            region_behind(&find(&[quad])[0], 801, 603)
        };
        assert_eq!(place(0., 0., 801., 603.), Some([0, 0, 801, 603]));
        let [left, top, right, bottom] = place(200., 200., 100., 80.).unwrap();
        assert!(left <= 158 && top <= 158 && right >= 342 && bottom >= 322);
        assert_eq!((left % 16, top % 16, right % 16, bottom % 16), (0, 0, 0, 0));
        assert_eq!(place(900., 10., 50., 50.), None);
    }

    #[test]
    fn a_larger_blur_uses_a_smaller_picture() {
        assert_eq!(level_for(3.).0, 0);
        assert_eq!(level_for(14.), (2, 3.5));
        assert_eq!(level_for(24.), (3, 3.));
        assert_eq!(level_for(500.).0, LEVELS - 1);
    }
}
