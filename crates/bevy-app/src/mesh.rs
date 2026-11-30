//! Custom cuboid mesh builder with per-face repeated UVs (1 block = 1x1 UV) and mesh cache.

use std::collections::HashMap;

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

#[derive(Resource, Default)]
pub struct BoxMeshCache {
    meshes: HashMap<(u32, u32, u32), Handle<Mesh>>,
    grass_tops: HashMap<(u32, u32, bool), Handle<Mesh>>,
}

impl BoxMeshCache {
    pub fn get_or_insert(&mut self, meshes: &mut Assets<Mesh>, size: Vec3) -> Handle<Mesh> {
        let key = (
            size.x.round().max(1.0) as u32,
            size.y.round().max(1.0) as u32,
            size.z.round().max(1.0) as u32,
        );
        if let Some(handle) = self.meshes.get(&key) {
            return handle.clone();
        }
        let handle = meshes.add(build_repeated_cuboid_mesh(size));
        self.meshes.insert(key, handle.clone());
        handle
    }

    pub fn get_or_insert_grass_top(
        &mut self,
        meshes: &mut Assets<Mesh>,
        size: Vec3,
        is_terrain: bool,
    ) -> Handle<Mesh> {
        let key = (
            size.x.round().max(1.0) as u32,
            size.z.round().max(1.0) as u32,
            is_terrain,
        );
        if let Some(handle) = self.grass_tops.get(&key) {
            return handle.clone();
        }
        let top_w = if is_terrain {
            size.x
        } else {
            (size.x - 0.02).max(0.98)
        };
        let top_d = if is_terrain {
            size.z
        } else {
            (size.z - 0.02).max(0.98)
        };
        let handle = meshes.add(Cuboid::new(top_w, 0.02, top_d));
        self.grass_tops.insert(key, handle.clone());
        handle
    }
}

/// Builds a cuboid mesh centered at origin with `size = (sx, sy, sz)`.
///
/// UVs are scaled by face dimensions so repeating textures align 1:1 with each 1x1x1 block.
pub fn build_repeated_cuboid_mesh(size: Vec3) -> Mesh {
    let hx = size.x * 0.5;
    let hy = size.y * 0.5;
    let hz = size.z * 0.5;

    let sx = size.x;
    let sy = size.y;
    let sz = size.z;

    let mut positions: Vec<[f32; 3]> = Vec::with_capacity(24);
    let mut normals: Vec<[f32; 3]> = Vec::with_capacity(24);
    let mut uvs: Vec<[f32; 2]> = Vec::with_capacity(24);
    let mut indices: Vec<u32> = Vec::with_capacity(36);

    struct FaceSpec {
        normal: [f32; 3],
        corners: [[f32; 3]; 4],
        u_scale: f32,
        v_scale: f32,
    }

    let faces = [
        // +Z (South)
        FaceSpec {
            normal: [0.0, 0.0, 1.0],
            corners: [[-hx, -hy, hz], [hx, -hy, hz], [hx, hy, hz], [-hx, hy, hz]],
            u_scale: sx,
            v_scale: sy,
        },
        // -Z (North)
        FaceSpec {
            normal: [0.0, 0.0, -1.0],
            corners: [
                [hx, -hy, -hz],
                [-hx, -hy, -hz],
                [-hx, hy, -hz],
                [hx, hy, -hz],
            ],
            u_scale: sx,
            v_scale: sy,
        },
        // +X (East)
        FaceSpec {
            normal: [1.0, 0.0, 0.0],
            corners: [[hx, -hy, hz], [hx, -hy, -hz], [hx, hy, -hz], [hx, hy, hz]],
            u_scale: sz,
            v_scale: sy,
        },
        // -X (West)
        FaceSpec {
            normal: [-1.0, 0.0, 0.0],
            corners: [
                [-hx, -hy, -hz],
                [-hx, -hy, hz],
                [-hx, hy, hz],
                [-hx, hy, -hz],
            ],
            u_scale: sz,
            v_scale: sy,
        },
        // +Y (Top)
        FaceSpec {
            normal: [0.0, 1.0, 0.0],
            corners: [[-hx, hy, hz], [hx, hy, hz], [hx, hy, -hz], [-hx, hy, -hz]],
            u_scale: sx,
            v_scale: sz,
        },
        // -Y (Bottom)
        FaceSpec {
            normal: [0.0, -1.0, 0.0],
            corners: [
                [-hx, -hy, -hz],
                [hx, -hy, -hz],
                [hx, -hy, hz],
                [-hx, -hy, hz],
            ],
            u_scale: sx,
            v_scale: sz,
        },
    ];

    for (face_idx, face) in faces.into_iter().enumerate() {
        let base = (face_idx * 4) as u32;
        positions.extend_from_slice(&face.corners);
        normals.extend_from_slice(&[face.normal; 4]);
        uvs.extend_from_slice(&[
            [0.0, face.v_scale],
            [face.u_scale, face.v_scale],
            [face.u_scale, 0.0],
            [0.0, 0.0],
        ]);
        indices.extend_from_slice(&[base, base + 1, base + 2, base + 2, base + 3, base]);
    }

    Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::default(),
    )
    .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, positions)
    .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
    .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uvs)
    .with_inserted_indices(Indices::U32(indices))
}
