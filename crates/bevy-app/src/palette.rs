//! Procedural block textures and PBR materials aligned with Unity `DemoPalette`.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use sync_core::world::{BlockAppearance, BlockKind, BrickKind, WoolColor};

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
    pub wool: [Handle<StandardMaterial>; 16],
    pub tinted_glass: Handle<StandardMaterial>,
    pub ice: Handle<StandardMaterial>,
    pub packed_ice: Handle<StandardMaterial>,
    pub blue_ice: Handle<StandardMaterial>,
    pub slime: Handle<StandardMaterial>,
    pub honey: Handle<StandardMaterial>,
    pub bricks: [Handle<StandardMaterial>; 7],
    pub unknown: Handle<StandardMaterial>,
    pub highlight: Handle<StandardMaterial>,
    pub guide_solid: Handle<StandardMaterial>,
    pub guide_dotted: Handle<StandardMaterial>,
    pub sun: Handle<StandardMaterial>,
    pub moon: Handle<StandardMaterial>,
}

impl BlockPalette {
    pub fn build(images: &mut Assets<Image>, materials: &mut Assets<StandardMaterial>) -> Self {
        let border_tex = images.add(make_border_texture());
        let glass_tex = images.add(make_glass_texture());
        let tinted_glass_tex = images.add(make_glass_frame_texture(0.80, 0.94));
        let gel_core_tex = images.add(make_core_gel_texture());
        let wool_tex = images.add(make_wool_weave_texture());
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

        let wool = [
            Color::srgb_u8(0xE6, 0xE9, 0xE9), // White
            Color::srgb_u8(0xF0, 0x76, 0x13), // Orange
            Color::srgb_u8(0xBD, 0x44, 0xB3), // Magenta
            Color::srgb_u8(0x3A, 0xAF, 0xD9), // LightBlue
            Color::srgb_u8(0xF8, 0xC6, 0x27), // Yellow
            Color::srgb_u8(0x70, 0xB9, 0x19), // Lime
            Color::srgb_u8(0xED, 0x8D, 0xAC), // Pink
            Color::srgb_u8(0x3E, 0x44, 0x47), // Gray
            Color::srgb_u8(0x8E, 0x8E, 0x86), // LightGray
            Color::srgb_u8(0x15, 0x89, 0x91), // Cyan
            Color::srgb_u8(0x79, 0x2A, 0xAC), // Purple
            Color::srgb_u8(0x35, 0x39, 0x9D), // Blue
            Color::srgb_u8(0x72, 0x47, 0x28), // Brown
            Color::srgb_u8(0x54, 0x6D, 0x1B), // Green
            Color::srgb_u8(0xA1, 0x27, 0x22), // Red
            Color::srgb_u8(0x18, 0x18, 0x1D), // Black
        ]
        .map(|c| make_block_mat(materials, c, Some(wool_tex.clone()), 0.0, 0.95));

        let tinted_glass = materials.add(StandardMaterial {
            base_color: Color::srgb(0.20, 0.16, 0.24),
            base_color_texture: Some(tinted_glass_tex),
            alpha_mode: AlphaMode::Blend,
            metallic: 0.0,
            perceptual_roughness: 0.28,
            ..default()
        });
        let ice = materials.add(StandardMaterial {
            base_color: Color::srgba(0.56, 0.77, 0.98, 0.55),
            alpha_mode: AlphaMode::Blend,
            metallic: 0.0,
            perceptual_roughness: 0.08,
            ..default()
        });
        let packed_ice = make_block_mat(materials, Color::srgb(0.54, 0.71, 0.92), None, 0.0, 0.30);
        let blue_ice = make_block_mat(materials, Color::srgb(0.40, 0.62, 0.97), None, 0.0, 0.14);
        let slime = materials.add(StandardMaterial {
            base_color: Color::srgb_u8(0x73, 0xC7, 0x54),
            base_color_texture: Some(gel_core_tex.clone()),
            alpha_mode: AlphaMode::Blend,
            metallic: 0.0,
            perceptual_roughness: 0.22,
            ..default()
        });
        let honey = materials.add(StandardMaterial {
            base_color: Color::srgb_u8(0xF2, 0x9B, 0x24),
            base_color_texture: Some(gel_core_tex),
            alpha_mode: AlphaMode::Blend,
            metallic: 0.0,
            perceptual_roughness: 0.12,
            ..default()
        });

        let make_brick = |materials: &mut Assets<StandardMaterial>,
                          images: &mut Assets<Image>,
                          mortar: [u8; 3],
                          light: [u8; 3],
                          mid: [u8; 3],
                          dark: [u8; 3],
                          courses: u32,
                          glossiness: f32| {
            let tex = images.add(make_brick_pattern_texture(
                mortar, light, mid, dark, courses,
            ));
            make_block_mat(materials, Color::WHITE, Some(tex), 0.0, 1.0 - glossiness)
        };
        let bricks = [
            // Red bricks
            make_brick(
                materials,
                images,
                [0xC6, 0xBE, 0xB5],
                [0x9E, 0x4B, 0x3A],
                [0x8F, 0x40, 0x31],
                [0x7D, 0x35, 0x29],
                4,
                0.14,
            ),
            // Stone bricks
            make_brick(
                materials,
                images,
                [0x4C, 0x4F, 0x53],
                [0x8A, 0x8D, 0x90],
                [0x7B, 0x7E, 0x82],
                [0x6E, 0x71, 0x75],
                2,
                0.18,
            ),
            // Deepslate bricks
            make_brick(
                materials,
                images,
                [0x28, 0x2A, 0x2F],
                [0x56, 0x59, 0x60],
                [0x49, 0x4C, 0x52],
                [0x3E, 0x41, 0x47],
                2,
                0.20,
            ),
            // Mud bricks
            make_brick(
                materials,
                images,
                [0x5A, 0x44, 0x32],
                [0x9E, 0x7D, 0x5E],
                [0x8D, 0x6E, 0x52],
                [0x7C, 0x5F, 0x45],
                4,
                0.10,
            ),
            // Quartz bricks
            make_brick(
                materials,
                images,
                [0xC2, 0xBC, 0xB2],
                [0xF2, 0xEF, 0xE9],
                [0xEA, 0xE5, 0xDC],
                [0xE1, 0xDB, 0xD0],
                2,
                0.28,
            ),
            // Prismarine bricks
            make_brick(
                materials,
                images,
                [0x2E, 0x62, 0x5A],
                [0x66, 0xB0, 0xA0],
                [0x55, 0x9E, 0x90],
                [0x48, 0x8C, 0x7F],
                4,
                0.24,
            ),
            // End stone bricks
            make_brick(
                materials,
                images,
                [0x9F, 0x9C, 0x68],
                [0xE3, 0xE1, 0xA7],
                [0xD7, 0xD4, 0x97],
                [0xC8, 0xC5, 0x87],
                2,
                0.16,
            ),
        ];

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
        let sun = materials.add(StandardMaterial {
            base_color: Color::srgb(1.0, 0.96, 0.72),
            unlit: true,
            fog_enabled: false,
            ..default()
        });
        let moon = materials.add(StandardMaterial {
            base_color: Color::srgb(0.84, 0.90, 1.0),
            unlit: true,
            fog_enabled: false,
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
            wool,
            tinted_glass,
            ice,
            packed_ice,
            blue_ice,
            slime,
            honey,
            bricks,
            unknown,
            highlight,
            guide_solid,
            guide_dotted,
            sun,
            moon,
        }
    }

    /// Adjusts emissive brightness of luminous blocks (`sea_lantern`, `unstable_tnt`) based on night factor.
    pub fn update_night_glow(
        &self,
        materials: &mut Assets<StandardMaterial>,
        night_factor: f32,
        emissive_boost: f32,
    ) {
        let nf = night_factor.clamp(0.0, 1.0);
        if let Some(mut mat) = materials.get_mut(&self.lantern) {
            let lantern_color = Color::srgb(0.74, 0.92, 0.88);
            mat.emissive = LinearRgba::from(lantern_color) * emissive_boost;
        }
        if let Some(mut mat) = materials.get_mut(&self.unstable_tnt) {
            mat.emissive = LinearRgba::rgb(0.35 + nf * 0.85, 0.06 + nf * 0.16, 0.02 + nf * 0.05);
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
            BlockKind::Wool(color) => self.wool[wool_index(color)].clone(),
            BlockKind::TintedGlass => self.tinted_glass.clone(),
            BlockKind::Ice => self.ice.clone(),
            BlockKind::PackedIce => self.packed_ice.clone(),
            BlockKind::BlueIce => self.blue_ice.clone(),
            BlockKind::Slime => self.slime.clone(),
            BlockKind::Honey => self.honey.clone(),
            BlockKind::Brick(brick) => self.bricks[brick_index(brick)].clone(),
            BlockKind::Unknown | BlockKind::Air => self.unknown.clone(),
        }
    }
}

const fn wool_index(color: WoolColor) -> usize {
    match color {
        WoolColor::White => 0,
        WoolColor::Orange => 1,
        WoolColor::Magenta => 2,
        WoolColor::LightBlue => 3,
        WoolColor::Yellow => 4,
        WoolColor::Lime => 5,
        WoolColor::Pink => 6,
        WoolColor::Gray => 7,
        WoolColor::LightGray => 8,
        WoolColor::Cyan => 9,
        WoolColor::Purple => 10,
        WoolColor::Blue => 11,
        WoolColor::Brown => 12,
        WoolColor::Green => 13,
        WoolColor::Red => 14,
        WoolColor::Black => 15,
    }
}

const fn brick_index(brick: BrickKind) -> usize {
    match brick {
        BrickKind::Red => 0,
        BrickKind::Stone => 1,
        BrickKind::Deepslate => 2,
        BrickKind::Mud => 3,
        BrickKind::Quartz => 4,
        BrickKind::Prismarine => 5,
        BrickKind::EndStone => 6,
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

fn make_glass_frame_texture(interior_alpha: f32, border_alpha: f32) -> Image {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    let border_a = (border_alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let interior_a = (interior_alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let streak_a = ((interior_alpha + 0.26).clamp(0.0, 1.0) * 255.0).round() as u8;
    for y in 0..32 {
        for x in 0..32 {
            if !(2..=29).contains(&x) || !(2..=29).contains(&y) {
                push_rgba(&mut data, 189, 189, 189, border_a);
            } else if ((5..=8).contains(&x) && y == 18 + x)
                || ((9..=11).contains(&x) && y == 16 + x)
            {
                push_rgba(&mut data, 255, 255, 255, streak_a);
            } else {
                push_rgba(&mut data, 255, 255, 255, interior_a);
            }
        }
    }
    build_rgba8_repeating_image(32, 32, data)
}

fn make_core_gel_texture() -> Image {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            if x == 0 || y == 0 || x == 31 || y == 31 {
                push_rgba(&mut data, 199, 199, 199, 184);
            } else if (7..=24).contains(&x) && (7..=24).contains(&y) {
                push_rgba(&mut data, 219, 219, 219, 219);
            } else {
                push_rgba(&mut data, 250, 250, 250, 112);
            }
        }
    }
    build_rgba8_repeating_image(32, 32, data)
}

fn make_wool_weave_texture() -> Image {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32_u32 {
        for x in 0..32_u32 {
            let wx = (x / 2) & 1;
            let wy = (y / 2) & 1;
            let weave = if (wx ^ wy) == 0 { 0.94_f32 } else { 1.00_f32 };
            let h = ((x / 2).wrapping_mul(2_654_435_761)) ^ ((y / 2).wrapping_mul(2_246_822_519));
            let grain = ((h % 3) as f32 - 1.0) * 0.02;
            let v = ((weave + grain).clamp(0.0, 1.0) * 255.0).round() as u8;
            push_rgba(&mut data, v, v, v, 255);
        }
    }
    build_rgba8_repeating_image(32, 32, data)
}

fn make_brick_pattern_texture(
    mortar: [u8; 3],
    brick_light: [u8; 3],
    brick_mid: [u8; 3],
    brick_dark: [u8; 3],
    courses: u32,
) -> Image {
    let mut data = Vec::with_capacity(32 * 32 * 4);
    let row_h = if courses <= 2 { 16_u32 } else { 8_u32 };
    for y in 0..32_u32 {
        let row = y / row_h;
        let local_y = y % row_h;
        let horizontal_mortar = local_y == 0;
        let offset_x = if (row & 1) == 1 { 8_u32 } else { 0_u32 };

        for x in 0..32_u32 {
            let shifted_x = (x + offset_x) & 31;
            let local_x = shifted_x & 15;
            let vertical_mortar = local_x == 0;
            if horizontal_mortar || vertical_mortar {
                push_rgba(&mut data, mortar[0], mortar[1], mortar[2], 255);
                continue;
            }

            let col = shifted_x / 16;
            let h = (row.wrapping_mul(73_856_093))
                ^ (col.wrapping_mul(19_349_663))
                ^ (courses.wrapping_mul(83_492_791));
            let base = match h % 3 {
                0 => brick_light,
                1 => brick_mid,
                _ => brick_dark,
            };
            let delta: i16 = if local_y == row_h - 1 {
                13
            } else if local_y == 1 {
                -15
            } else {
                0
            };
            let r = (base[0] as i16 + delta).clamp(0, 255) as u8;
            let g = (base[1] as i16 + delta).clamp(0, 255) as u8;
            let b = (base[2] as i16 + delta).clamp(0, 255) as u8;
            push_rgba(&mut data, r, g, b, 255);
        }
    }
    build_rgba8_repeating_image(32, 32, data)
}
