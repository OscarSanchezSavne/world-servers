use bevy::{light::NotShadowCaster, prelude::*};
use std::collections::HashMap;

use crate::{ui::utilities::TcpdumpPacket, visualizer};

        
const MIN_SIZE: f32 = 64.0;   // paquete TCP mínimo típico
const MAX_SIZE: f32 = 1514.0; // MTU Ethernet típico

/// Shared unit sphere and a small material palette for all traffic particles.
#[derive(Default)]
pub struct PackageVisuals {
    mesh: Option<Handle<Mesh>>,
    materials: HashMap<(bool, bool, u8), Handle<StandardMaterial>>,
}

pub fn create(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    visuals: &mut PackageVisuals,
    server_source: &visualizer::component::server::Server,
    package: TcpdumpPacket,
    mut package_data: visualizer::component::package_data::PackageData,
) -> Entity {
    let size = package.size as f32;
    let normalized = ((size.ln() - MIN_SIZE.ln()) / (MAX_SIZE.ln() - MIN_SIZE.ln()))
        .clamp(0.1, 0.6);

    package_data.target.x += 0.5;

    let alpha_level = if normalized > 0.4 { 0 } else if normalized > 0.2 { 1 } else { 2 };
    let alpha = [0.4, 0.6, 1.0][alpha_level];


    let (color, emissive) = if package.internal.unwrap_or(false) {
        if package.inbound {
            (
                // Interno entrante - Violeta
                Color::srgba(0.55, 0.31, 0.96, alpha),
                LinearRgba::rgb(0.20, 0.04, 0.45),
            )
        } else {
            (
                // Interno saliente - Magenta
                Color::srgba(0.93, 0.22, 0.55, alpha),
                LinearRgba::rgb(0.40, 0.03, 0.16),
            )
        }
    } else if package.inbound {
        (
            // Externo entrante - Azul
            Color::srgba(0.18, 0.50, 0.93, alpha),
            LinearRgba::rgb(0.02, 0.12, 0.45),
        )
    } else {
        (
            // Externo saliente - Naranja
            Color::srgba(0.91, 0.48, 0.09, alpha),
            LinearRgba::rgb(0.45, 0.12, 0.01),
        )
    };

    let mesh = visuals.mesh.get_or_insert_with(|| meshes.add(Sphere::new(1.0))).clone();
    let key = (package.internal.unwrap_or(false), package.inbound, alpha_level as u8);
    let material = visuals.materials.entry(key).or_insert_with(|| materials.add(StandardMaterial {
        base_color: color,
        emissive,
        alpha_mode: AlphaMode::Blend,
        metallic: 0.0,
        reflectance: 0.0,
        perceptual_roughness: 0.85,
        ..default()
    })).clone();

    commands.spawn((
        Mesh3d(mesh),
        MeshMaterial3d(material),
        NotShadowCaster,
        Transform {
            translation: Vec3::new(
                server_source.position.x,
                server_source.position.y,
                2.5,
            ),
            scale: Vec3::splat(normalized),
            ..default()
        },

        package_data,
    ))
    .id()
}
