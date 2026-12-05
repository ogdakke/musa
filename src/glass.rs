//! Liquid glass for the floating player, drawn by Rune's `rune-fx` lens. The player holds one
//! effect slot the size of its capsule. This compositor turns the slot into a lens: it copies
//! what is behind it, frosts it, bends it at the rim and lights the edge. The rest of the
//! window is drawn by Rune as usual.
//!
//! Nothing here animates, so the window still draws no frames at rest.

use rune::compose::{Compositor, DeviceKey, Frame};
use rune::render::{EffectPhase, EffectSite, KIND_EFFECT};
use rune::{Color, El, wgpu};
use rune_fx::{Fx, FxFrame, FxLayer, FxOptions, FxRenderer, FxSlot, LensParams, Rgb, Shape};

use crate::State;

/// The mark of the player's glass slot.
const PLAYER: u32 = 1;

/// The glass of the player: an effect slot to pin behind its controls. `tint` is the colour
/// the glass leans to, `bg-raised`, so text on it reads over any page.
pub fn player(tint: Color) -> El {
    rune::effect(PLAYER)
        // The lens bends a copy of what is behind it, and its shadow falls outside its edge.
        .effect_backdrop(true)
        .effect_bleed(40.0)
        .effect_data([tint.r, tint.g, tint.b, 0.0])
}

fn layer(kind: u32, data: [f32; 4], shape: Shape, t: f32) -> Option<FxLayer> {
    if kind != PLAYER {
        return None;
    }
    let lens = LensParams {
        // Clear glass: the rim squeezes the page, the middle is only lightly frosted, and the
        // edge light is kept low so the capsule doesn't glow.
        bevel: 10.0,
        depth: 14.0,
        dispersion: 0.08,
        magnification: 1.0,
        frost: 0.25,
        frost_sigma: 18.0,
        shadow: 0.4,
        rim: 0.1,
        tint: Rgb([data[0], data[1], data[2]]),
        tint_amount: 0.0,
        veil: 0.2,
        ..LensParams::default()
    };
    Some(Fx::lens(lens).on(shape).at(t))
}

struct Cache {
    device_key: DeviceKey,
    format: wgpu::TextureFormat,
    fx: FxRenderer,
}

/// Musa's compositor: Rune's own pass, with the glass slots drawn as lenses.
#[derive(Default)]
pub struct Glass {
    cache: Option<Cache>,
}

impl Compositor<State> for Glass {
    fn release_gpu(&mut self) {
        self.cache = None;
    }

    fn render(&mut self, f: &mut Frame<'_, State>) {
        let (device, queue, size) = (f.device, f.queue, f.size);
        let t = f.rt.t as f32;
        let marks = &f.rt.marks;
        let mut at: Vec<u32> = Vec::new();
        let mut layers: Vec<FxLayer> = Vec::new();
        let mut placements: Vec<FxSlot> = Vec::new();
        for (n, i) in f.rt.instances.iter().enumerate() {
            if i.params[1] != KIND_EFFECT {
                continue;
            }
            let kind = marks.get(n).copied().unwrap_or(0) & 0xff;
            let k = i.params[3];
            let [x, y, w, h] = i.rect.map(|v| v / k);
            let r = i.radii.iter().fold(0.0f32, |a, v| a.max(v.abs())) / k;
            let Some(l) = layer(kind, i.uv, Shape::rounded(x, y, w, h, r), t) else {
                continue;
            };
            at.push(n as u32);
            layers.push(l);
            placements.push(FxSlot::default().scale(k).clip(i.clip, i.fade));
        }
        let device_key = f.device_key();
        if self
            .cache
            .as_ref()
            .is_none_or(|c| c.device_key != device_key || c.format != f.format)
        {
            let mut fx = FxRenderer::new(device, f.format, FxOptions { dither: true });
            fx.add_format(device, wgpu::TextureFormat::Rgba16Float);
            self.cache = Some(Cache {
                device_key,
                format: f.format,
                fx,
            });
        }
        let Some(cache) = self.cache.as_mut() else {
            return;
        };
        let fx = &mut cache.fx;
        fx.set_srgb_blend(f.srgb_blend());
        let frame = FxFrame {
            viewport: [size.0, size.1],
            scale: 1.0,
            layers: &layers,
            backdrop: None,
            sources: &[],
        };
        fx.prepare_with_encoder(device, queue, f.encoder, &frame, &placements);
        let clear = f.rt.clear_color();
        f.ui.prepare(device, queue, &mut f.rt.text.atlas, &f.rt.instances, size);
        f.ui.draw_with_backdrop(
            f.encoder,
            f.target,
            clear,
            &mut |phase, s: &EffectSite<'_>| {
                let Some(k) = at.iter().position(|n| *n == s.index) else {
                    return;
                };
                match phase {
                    EffectPhase::Backdrop(enc) => {
                        if let Some(backdrop) = s.backdrop {
                            fx.blur_backdrop(device, queue, enc, backdrop, k);
                        }
                    }
                    EffectPhase::Draw(pass) => fx.draw_layer_in(pass, s.format, s.origin, k),
                }
            },
        );
    }
}
