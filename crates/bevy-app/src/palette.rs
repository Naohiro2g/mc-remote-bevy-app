//! Procedural block textures and PBR materials aligned with Unity `DemoPalette`.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use sync_core::world::{BlockAppearance, BlockKind};

#[derive(Resource)]
pub struct BlockPalette {
    pub gold: Handle<StandardMaterial>,
    pub iron: Handle<StandardMaterial>,
    pub lantern: Handle<StandardMaterial>,
    pub glass: Handle<StandardMaterial>,
    pub diamond: Handle<StandardMaterial>,
    pub grass_side: Handle<StandardMaterial>,
    pub grass_top: Handle<StandardMaterial>,
    pub snowy_grass_top: Handle<StandardMaterial>,
    pub dirt: Handle<StandardMaterial>,
    pub stone: Handle<StandardMaterial>,
    pub tnt: Handle<StandardMaterial>,
    pub unstable_tnt: Handle<StandardMaterial>,
    pub unknown: Handle<StandardMaterial>,
    pub highlight: Handle<StandardMaterial>,
    pub guide_solid: Handle<StandardMaterial>,
    pub guide_dotted: Handle<StandardMaterial>,
}

impl BlockPalette {
    pub fn build(images: &mut Assets<Image>, materials: &mut Assets<StandardMaterial>) -> Self {
        let border_tex = images.add(make_border_texture());
        let glass_tex = images.add(make_glass_texture());
        let tnt_tex = images.add(make_tnt_texture());
        let dotted_tex = images.add(make_dotted_line_texture());

        let make_block_mat = |materials: &mut Assets<StandardMaterial>,
                              color: Color,
                              tex: Option<Handle<Image>>,
                              metallic: f32,
                              roughness: f32| {
            materials.add(StandardMaterial {
                base_color: color,
                base_color_texture: tex,
                metallic,
                perceptual_roughness: roughness,
                ..default()
            })
        };

        let gold = make_block_mat(
            materials,
            Color::srgb(1.0, 0.72, 0.17),
            Some(border_tex.clone()),
            0.55,
            0.55,
        );
        let iron = make_block_mat(
            materials,
            Color::srgb(0.78, 0.83, 0.88),
            Some(border_tex.clone()),
            0.55,
            0.55,
        );
        let lantern_color = Color::srgb(0.74, 0.89, 0.85);
        let lantern = materials.add(StandardMaterial {
            base_color: lantern_color,
            base_color_texture: Some(border_tex.clone()),
            emissive: LinearRgba::from(lantern_color) * 0.15,
            emissive_texture: Some(border_tex.clone()),
            metallic: 0.05,
            perceptual_roughness: 0.78,
            ..default()
        });
        let glass = materials.add(StandardMaterial {
            base_color: Color::WHITE,
            base_color_texture: Some(glass_tex),
            alpha_mode: AlphaMode::Blend,
            metallic: 0.05,
            perceptual_roughness: 0.35,
            ..default()
        });
        let diamond = make_block_mat(
            materials,
            Color::srgb(0.08, 0.58, 0.98),
            Some(border_tex.clone()),
            0.05,
            0.78,
        );
        let grass_side = make_block_mat(materials, Color::srgb(0.42, 0.27, 0.13), None, 0.0, 0.97);
        let grass_top = materials.add(StandardMaterial {
            base_color: Color::srgb(0.29, 0.53, 0.18),
            metallic: 0.0,
            perceptual_roughness: 1.0,
            reflectance: 0.0,
            ..default()
        });
        let snowy_grass_top =
            make_block_mat(materials, Color::srgb(0.92, 0.96, 1.0), None, 0.0, 0.92);
        let dirt = make_block_mat(materials, Color::srgb(0.45, 0.29, 0.15), None, 0.0, 0.97);
        let stone = make_block_mat(materials, Color::srgb(0.52, 0.54, 0.57), None, 0.05, 0.78);
        let tnt = make_block_mat(materials, Color::WHITE, Some(tnt_tex.clone()), 0.05, 0.78);
        let unstable_tnt = materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.88, 0.82),
            base_color_texture: Some(tnt_tex),
            emissive: LinearRgba::rgb(0.35, 0.06, 0.02),
            metallic: 0.05,
            perceptual_roughness: 0.78,
            ..default()
        });
        let unknown = make_block_mat(
            materials,
            Color::srgb(0.74, 0.46, 0.85),
            Some(border_tex),
            0.05,
            0.78,
        );
        let highlight = materials.add(StandardMaterial {
            base_color: Color::srgba(1.0, 0.28, 0.72, 0.44),
            emissive: LinearRgba::rgb(0.65, 0.14, 0.44),
            alpha_mode: AlphaMode::Blend,
            metallic: 0.0,
            perceptual_roughness: 0.6,
            ..default()
        });

        let guide_color = Color::srgb(0.85, 0.90, 0.75);
        let guide_solid = materials.add(StandardMaterial {
            base_color: guide_color,
            unlit: true,
            ..default()
        });
        let guide_dotted = materials.add(StandardMaterial {
            base_color: guide_color,
            base_color_texture: Some(dotted_tex),
            alpha_mode: AlphaMode::Mask(0.5),
            unlit: true,
            ..default()
        });

        Self {
            gold,
            iron,
            lantern,
            glass,
            diamond,
            grass_side,
            grass_top,
            snowy_grass_top,
            dirt,
            stone,
            tnt,
            unstable_tnt,
            unknown,
            highlight,
            guide_solid,
            guide_dotted,
        }
    }

    pub fn material_for(&self, block: &BlockAppearance) -> Handle<StandardMaterial> {
        match block.kind {
            BlockKind::Gold => self.gold.clone(),
            BlockKind::Iron => self.iron.clone(),
            BlockKind::SeaLantern => self.lantern.clone(),
            BlockKind::Glass => self.glass.clone(),
            BlockKind::Diamond => self.diamond.clone(),
            BlockKind::Grass => self.grass_side.clone(),
            BlockKind::Dirt => self.dirt.clone(),
            BlockKind::Stone => self.stone.clone(),
            BlockKind::Tnt => {
                if block.unstable {
                    self.unstable_tnt.clone()
                } else {
                    self.tnt.clone()
                }
            }
            BlockKind::Unknown | BlockKind::Air => self.unknown.clone(),
        }
    }
}

fn build_rgba8_repeating_image(width: u32, height: u32, data: Vec<u8>) -> Image {
    let mut image = Image::new(
        Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::default(),
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Nearest,
        min_filter: ImageFilterMode::Nearest,
        ..default()
    });
    image
}

fn push_rgba(buf: &mut Vec<u8>, r: u8, g: u8, b: u8, a: u8) {
    buf.extend_from_slice(&[r, g, b, a]);
}

fn make_border_texture() -> Image {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            if !(2..=29).contains(&x) || !(2..=29).contains(&y) {
                push_rgba(&mut data, 158, 158, 158, 255); // ~0.62 border
            } else if x == 2 || y == 2 || x == 29 || y == 29 {
                push_rgba(&mut data, 242, 242, 242, 255); // ~0.95 bevel
            } else {
                push_rgba(&mut data, 255, 255, 255, 255);
            }
        }
    }
    build_rgba8_repeating_image(32, 32, data)
}

fn make_glass_texture() -> Image {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            if !(2..=29).contains(&x) || !(2..=29).contains(&y) {
                push_rgba(&mut data, 71, 148, 194, 199);
            } else {
                push_rgba(&mut data, 122, 217, 255, 87);
            }
        }
    }
    build_rgba8_repeating_image(32, 32, data)
}

fn make_tnt_texture() -> Image {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let mut rgba = if (x / 4) % 2 == 0 {
                [214, 46, 36, 255]
            } else {
                [166, 31, 26, 255]
            };
            if (11..=20).contains(&y) {
                rgba = [240, 235, 219, 255];
            }
            if (13..=18).contains(&y)
                && ((5..=9).contains(&x) || (13..=18).contains(&x) || (22..=26).contains(&x))
            {
                rgba = [41, 31, 31, 255];
            }
            if !(2..=29).contains(&x) || !(2..=29).contains(&y) {
                rgba = [122, 26, 20, 255];
            }
            data.extend_from_slice(&rgba);
        }
    }
    build_rgba8_repeating_image(32, 32, data)
}

fn make_dotted_line_texture() -> Image {
    let mut data = Vec::with_capacity(32 * 4 * 4);
    for _y in 0..4 {
        for x in 0..32 {
            if x < 16 {
                push_rgba(&mut data, 255, 255, 255, 255);
            } else {
                push_rgba(&mut data, 255, 255, 255, 0);
            }
        }
    }
    build_rgba8_repeating_image(32, 4, data)
}
