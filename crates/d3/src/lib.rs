//! 3D geometry, perspective projection, and mesh preparation for the viewer.
//! 3D modeling, viewport camera, and lightweight mesh projection utilities.

/// Viewport orbit camera. Angles are radians and distance is in scene units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct OrbitCamera {
    pub yaw: f32,
    pub pitch: f32,
    pub distance: f32,
}

impl Default for OrbitCamera {
    fn default() -> Self {
        Self {
            yaw: 0.65,
            pitch: 0.35,
            distance: 6.0,
        }
    }
}

impl OrbitCamera {
    /// Apply pointer deltas and clamp pitch to avoid a singular pole view.
    pub fn orbit(&mut self, delta: [f32; 2]) {
        self.yaw += delta[0] * 0.01;
        self.pitch = (self.pitch + delta[1] * 0.01).clamp(-1.45, 1.45);
    }

    /// Exponential zoom gives similar control at near and far distances.
    pub fn zoom(&mut self, scroll: f32) {
        self.distance = (self.distance * (-scroll * 0.001).exp()).clamp(1.0, 30.0);
    }

    /// Project a world point into viewport-local coordinates with perspective.
    pub fn project(&self, point: [f32; 3], size: [f32; 2]) -> [f32; 2] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let x = cy * point[0] - sy * point[2];
        let z = sy * point[0] + cy * point[2];
        let y = cp * point[1] - sp * z;
        let depth = (self.distance + sp * point[1] + cp * z).max(0.1);
        let scale = size[1].min(size[0]) * 0.9 / depth;
        [size[0] * 0.5 + x * scale, size[1] * 0.5 - y * scale]
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RenderQuality {
    Draft,
    #[default]
    Balanced,
    High,
}

impl RenderQuality {
    /// Edge tessellation budget for interactive viewport details.
    pub const fn segments(self) -> usize {
        match self {
            Self::Draft => 6,
            Self::Balanced => 12,
            Self::High => 24,
        }
    }
}

pub mod pcb;

use std::cmp::Ordering;

/// Coordinates use millimetres with Z up in design space.
pub fn units_label() -> &'static str {
    "mm (SI), Z-up"
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Vec3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Vec3 {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        z: 0.0,
    };
    pub const fn new(x: f32, y: f32, z: f32) -> Self {
        Self { x, y, z }
    }
    #[allow(clippy::should_implement_trait)] // Preserve this existing public API.
    pub fn add(self, rhs: Self) -> Self {
        Self::new(self.x + rhs.x, self.y + rhs.y, self.z + rhs.z)
    }
    #[allow(clippy::should_implement_trait)] // Preserve this existing public API.
    pub fn sub(self, rhs: Self) -> Self {
        Self::new(self.x - rhs.x, self.y - rhs.y, self.z - rhs.z)
    }
    pub fn scale(self, factor: f32) -> Self {
        Self::new(self.x * factor, self.y * factor, self.z * factor)
    }
    pub fn dot(self, rhs: Self) -> f32 {
        self.x * rhs.x + self.y * rhs.y + self.z * rhs.z
    }
    pub fn cross(self, rhs: Self) -> Self {
        Self::new(
            self.y * rhs.z - self.z * rhs.y,
            self.z * rhs.x - self.x * rhs.z,
            self.x * rhs.y - self.y * rhs.x,
        )
    }
    pub fn length(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn normalized(self) -> Option<Self> {
        let length = self.length();
        (length.is_finite() && length > f32::EPSILON).then(|| self.scale(1.0 / length))
    }
    pub fn is_finite(self) -> bool {
        self.x.is_finite() && self.y.is_finite() && self.z.is_finite()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    pub rgba: [u8; 4],
    pub roughness: f32,
    pub metallic: f32,
}
impl Default for Material {
    fn default() -> Self {
        Self {
            rgba: [170, 185, 205, 255],
            roughness: 0.7,
            metallic: 0.0,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub vertices: Vec<Vec3>,
    pub triangles: Vec<[usize; 3]>,
    pub material: Material,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MeshError {
    Empty,
    NonFiniteVertex(usize),
    InvalidTriangle(usize),
    DegenerateTriangle(usize),
    TriangleLimit,
    InvalidMaterial,
}

impl Mesh {
    pub fn validate(&self) -> Result<(), MeshError> {
        if self.vertices.is_empty() || self.triangles.is_empty() {
            return Err(MeshError::Empty);
        }
        if let Some((index, _)) = self
            .vertices
            .iter()
            .enumerate()
            .find(|(_, vertex)| !vertex.is_finite())
        {
            return Err(MeshError::NonFiniteVertex(index));
        }
        if let Some((index, _)) = self.triangles.iter().enumerate().find(|(_, face)| {
            face.iter().any(|vertex| *vertex >= self.vertices.len())
                || face[0] == face[1]
                || face[1] == face[2]
                || face[2] == face[0]
        }) {
            return Err(MeshError::InvalidTriangle(index));
        }
        if let Some(index) = self.triangles.iter().position(|face| {
            let a = self.vertices[face[0]];
            let b = self.vertices[face[1]];
            let c = self.vertices[face[2]];
            b.sub(a).cross(c.sub(a)).length() <= f32::EPSILON
        }) {
            return Err(MeshError::DegenerateTriangle(index));
        }
        if !self.material.roughness.is_finite()
            || !(0.0..=1.0).contains(&self.material.roughness)
            || !self.material.metallic.is_finite()
            || !(0.0..=1.0).contains(&self.material.metallic)
        {
            return Err(MeshError::InvalidMaterial);
        }
        Ok(())
    }
    pub fn bounds(&self) -> Option<(Vec3, Vec3)> {
        let first = *self.vertices.first()?;
        let mut min = first;
        let mut max = first;
        for vertex in &self.vertices[1..] {
            min = Vec3::new(
                min.x.min(vertex.x),
                min.y.min(vertex.y),
                min.z.min(vertex.z),
            );
            max = Vec3::new(
                max.x.max(vertex.x),
                max.y.max(vertex.y),
                max.z.max(vertex.z),
            );
        }
        Some((min, max))
    }
}

/// Write an ASCII STL file. Coordinates remain in millimetres.
pub fn export_stl_ascii(mesh: &Mesh, name: &str) -> Result<String, MeshError> {
    mesh.validate()?;
    let name: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || character == '_' {
                character
            } else {
                '_'
            }
        })
        .take(64)
        .collect();
    let name = if name.is_empty() {
        "neocicu_mesh"
    } else {
        &name
    };
    let mut output = format!("solid {name}\n");
    for (index, triangle) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = (*triangle).map(|vertex| mesh.vertices[vertex]);
        let normal = b
            .sub(a)
            .cross(c.sub(a))
            .normalized()
            .ok_or(MeshError::DegenerateTriangle(index))?;
        output.push_str(&format!(
            "  facet normal {:.7} {:.7} {:.7}\n    outer loop\n",
            normal.x, normal.y, normal.z
        ));
        for vertex in [a, b, c] {
            output.push_str(&format!(
                "      vertex {:.7} {:.7} {:.7}\n",
                vertex.x, vertex.y, vertex.z
            ));
        }
        output.push_str("    endloop\n  endfacet\n");
    }
    output.push_str(&format!("endsolid {name}\n"));
    Ok(output)
}

/// Write binary STL bytes with explicit little-endian fields.
pub fn export_stl_binary(mesh: &Mesh) -> Result<Vec<u8>, MeshError> {
    mesh.validate()?;
    let count = u32::try_from(mesh.triangles.len()).map_err(|_| MeshError::TriangleLimit)?;
    let mut output = Vec::with_capacity(84 + mesh.triangles.len() * 50);
    let mut header = [0u8; 80];
    header[..18].copy_from_slice(b"Neocicu binary STL");
    output.extend_from_slice(&header);
    output.extend_from_slice(&count.to_le_bytes());
    for (index, triangle) in mesh.triangles.iter().enumerate() {
        let [a, b, c] = (*triangle).map(|vertex| mesh.vertices[vertex]);
        let normal = b
            .sub(a)
            .cross(c.sub(a))
            .normalized()
            .ok_or(MeshError::DegenerateTriangle(index))?;
        for value in [
            normal.x, normal.y, normal.z, a.x, a.y, a.z, b.x, b.y, b.z, c.x, c.y, c.z,
        ] {
            output.extend_from_slice(&value.to_le_bytes());
        }
        output.extend_from_slice(&0u16.to_le_bytes());
    }
    Ok(output)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnclosureSpec {
    pub width_mm: f32,
    pub depth_mm: f32,
    pub height_mm: f32,
    pub wall_mm: f32,
    pub floor_mm: f32,
    pub lid_clearance_mm: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnclosureMeshes {
    pub body: Mesh,
    pub lid: Mesh,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnclosureError {
    InvalidDimensions,
    WallConsumesInterior,
}

impl EnclosureSpec {
    pub fn build(&self) -> Result<EnclosureMeshes, EnclosureError> {
        if [
            self.width_mm,
            self.depth_mm,
            self.height_mm,
            self.wall_mm,
            self.floor_mm,
            self.lid_clearance_mm,
        ]
        .iter()
        .any(|value| !value.is_finite())
            || self.width_mm <= 0.0
            || self.depth_mm <= 0.0
            || self.height_mm <= 0.0
            || self.wall_mm <= 0.0
            || self.floor_mm <= 0.0
            || self.lid_clearance_mm < 0.0
            || self.wall_mm * 2.0 >= self.width_mm.min(self.depth_mm)
            || self.floor_mm >= self.height_mm
        {
            return Err(EnclosureError::InvalidDimensions);
        }
        if self.lid_clearance_mm * 2.0 >= self.width_mm.min(self.depth_mm) {
            return Err(EnclosureError::WallConsumesInterior);
        }
        let x = self.width_mm * 0.5;
        let y = self.depth_mm * 0.5;
        let ix = x - self.wall_mm;
        let iy = y - self.wall_mm;
        let zt = self.height_mm;
        let zf = self.floor_mm;
        let mut body = Mesh {
            material: Material {
                rgba: [150, 160, 175, 255],
                ..Material::default()
            },
            ..Mesh::default()
        };
        quad(
            &mut body,
            Vec3::new(-x, -y, 0.0),
            Vec3::new(-x, y, 0.0),
            Vec3::new(x, y, 0.0),
            Vec3::new(x, -y, 0.0),
        );
        quad(
            &mut body,
            Vec3::new(-x, -y, 0.0),
            Vec3::new(x, -y, 0.0),
            Vec3::new(x, -y, zt),
            Vec3::new(-x, -y, zt),
        );
        quad(
            &mut body,
            Vec3::new(x, -y, 0.0),
            Vec3::new(x, y, 0.0),
            Vec3::new(x, y, zt),
            Vec3::new(x, -y, zt),
        );
        quad(
            &mut body,
            Vec3::new(x, y, 0.0),
            Vec3::new(-x, y, 0.0),
            Vec3::new(-x, y, zt),
            Vec3::new(x, y, zt),
        );
        quad(
            &mut body,
            Vec3::new(-x, y, 0.0),
            Vec3::new(-x, -y, 0.0),
            Vec3::new(-x, -y, zt),
            Vec3::new(-x, y, zt),
        );
        quad(
            &mut body,
            Vec3::new(-x, -y, zt),
            Vec3::new(x, -y, zt),
            Vec3::new(ix, -iy, zt),
            Vec3::new(-ix, -iy, zt),
        );
        quad(
            &mut body,
            Vec3::new(x, -y, zt),
            Vec3::new(x, y, zt),
            Vec3::new(ix, iy, zt),
            Vec3::new(ix, -iy, zt),
        );
        quad(
            &mut body,
            Vec3::new(x, y, zt),
            Vec3::new(-x, y, zt),
            Vec3::new(-ix, iy, zt),
            Vec3::new(ix, iy, zt),
        );
        quad(
            &mut body,
            Vec3::new(-x, y, zt),
            Vec3::new(-x, -y, zt),
            Vec3::new(-ix, -iy, zt),
            Vec3::new(-ix, iy, zt),
        );
        quad(
            &mut body,
            Vec3::new(-ix, -iy, zf),
            Vec3::new(-ix, -iy, zt),
            Vec3::new(ix, -iy, zt),
            Vec3::new(ix, -iy, zf),
        );
        quad(
            &mut body,
            Vec3::new(ix, -iy, zf),
            Vec3::new(ix, iy, zf),
            Vec3::new(ix, iy, zt),
            Vec3::new(ix, -iy, zt),
        );
        quad(
            &mut body,
            Vec3::new(ix, iy, zf),
            Vec3::new(-ix, iy, zf),
            Vec3::new(-ix, iy, zt),
            Vec3::new(ix, iy, zt),
        );
        quad(
            &mut body,
            Vec3::new(-ix, iy, zf),
            Vec3::new(-ix, -iy, zf),
            Vec3::new(-ix, -iy, zt),
            Vec3::new(-ix, iy, zt),
        );
        quad(
            &mut body,
            Vec3::new(-ix, -iy, zf),
            Vec3::new(ix, -iy, zf),
            Vec3::new(ix, iy, zf),
            Vec3::new(-ix, iy, zf),
        );
        let mut lid = cuboid_mesh(
            self.width_mm - 2.0 * self.lid_clearance_mm,
            self.depth_mm - 2.0 * self.lid_clearance_mm,
            self.wall_mm,
            zt,
        )?;
        lid.material = Material {
            rgba: [125, 140, 160, 255],
            ..Material::default()
        };
        body.validate()
            .map_err(|_| EnclosureError::InvalidDimensions)?;
        lid.validate()
            .map_err(|_| EnclosureError::InvalidDimensions)?;
        Ok(EnclosureMeshes { body, lid })
    }
}

fn quad(mesh: &mut Mesh, a: Vec3, b: Vec3, c: Vec3, d: Vec3) {
    let start = mesh.vertices.len();
    mesh.vertices.extend([a, b, c, d]);
    mesh.triangles
        .extend([[start, start + 1, start + 2], [start, start + 2, start + 3]]);
}

fn cuboid_mesh(width: f32, depth: f32, height: f32, base_z: f32) -> Result<Mesh, EnclosureError> {
    let x = width * 0.5;
    let y = depth * 0.5;
    let top = base_z + height;
    let mut mesh = Mesh::default();
    quad(
        &mut mesh,
        Vec3::new(-x, -y, base_z),
        Vec3::new(-x, y, base_z),
        Vec3::new(x, y, base_z),
        Vec3::new(x, -y, base_z),
    );
    quad(
        &mut mesh,
        Vec3::new(-x, -y, top),
        Vec3::new(x, -y, top),
        Vec3::new(x, y, top),
        Vec3::new(-x, y, top),
    );
    quad(
        &mut mesh,
        Vec3::new(-x, -y, base_z),
        Vec3::new(x, -y, base_z),
        Vec3::new(x, -y, top),
        Vec3::new(-x, -y, top),
    );
    quad(
        &mut mesh,
        Vec3::new(x, -y, base_z),
        Vec3::new(x, y, base_z),
        Vec3::new(x, y, top),
        Vec3::new(x, -y, top),
    );
    quad(
        &mut mesh,
        Vec3::new(x, y, base_z),
        Vec3::new(-x, y, base_z),
        Vec3::new(-x, y, top),
        Vec3::new(x, y, top),
    );
    quad(
        &mut mesh,
        Vec3::new(-x, y, base_z),
        Vec3::new(-x, -y, base_z),
        Vec3::new(-x, -y, top),
        Vec3::new(-x, y, top),
    );
    Ok(mesh)
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub position: Vec3,
    pub target: Vec3,
    pub up: Vec3,
    pub vertical_fov_rad: f32,
    pub near: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self {
            position: Vec3::new(90.0, -120.0, 90.0),
            target: Vec3::ZERO,
            up: Vec3::new(0.0, 0.0, 1.0),
            vertical_fov_rad: 0.75,
            near: 0.01,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub width: f32,
    pub height: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScreenPoint {
    pub x: f32,
    pub y: f32,
    pub depth: f32,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProjectedTriangle {
    pub points: [ScreenPoint; 3],
    pub material: Material,
    pub face_normal: Vec3,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Viewer {
    pub camera: Camera,
}

impl Camera {
    pub fn project(&self, point: Vec3, viewport: Viewport) -> Option<ScreenPoint> {
        if !point.is_finite()
            || !viewport.width.is_finite()
            || !viewport.height.is_finite()
            || viewport.width <= 0.0
            || viewport.height <= 0.0
            || !self.near.is_finite()
            || self.near <= 0.0
            || !self.vertical_fov_rad.is_finite()
            || self.vertical_fov_rad <= 0.0
            || self.vertical_fov_rad >= std::f32::consts::PI
        {
            return None;
        }
        let forward = self.target.sub(self.position).normalized()?;
        let right = forward.cross(self.up).normalized()?;
        let up = right.cross(forward).normalized()?;
        let relative = point.sub(self.position);
        let depth = relative.dot(forward);
        if depth <= self.near {
            return None;
        }
        let aspect = viewport.width / viewport.height;
        let focal = 1.0 / (self.vertical_fov_rad * 0.5).tan();
        let x_ndc = relative.dot(right) * focal / (depth * aspect);
        let y_ndc = relative.dot(up) * focal / depth;
        let result = ScreenPoint {
            x: (x_ndc + 1.0) * viewport.width * 0.5,
            y: (1.0 - y_ndc) * viewport.height * 0.5,
            depth,
        };
        (result.x.is_finite() && result.y.is_finite()).then_some(result)
    }
}

impl Viewer {
    /// Project visible triangles and order them far-to-near for alpha blending.
    pub fn frame(
        &self,
        mesh: &Mesh,
        viewport: Viewport,
    ) -> Result<Vec<ProjectedTriangle>, MeshError> {
        mesh.validate()?;
        let mut triangles = Vec::new();
        for face in &mesh.triangles {
            let vertices = [
                mesh.vertices[face[0]],
                mesh.vertices[face[1]],
                mesh.vertices[face[2]],
            ];
            let Some(a) = self.camera.project(vertices[0], viewport) else {
                continue;
            };
            let Some(b) = self.camera.project(vertices[1], viewport) else {
                continue;
            };
            let Some(c) = self.camera.project(vertices[2], viewport) else {
                continue;
            };
            let normal = vertices[1]
                .sub(vertices[0])
                .cross(vertices[2].sub(vertices[0]))
                .normalized()
                .unwrap_or(Vec3::ZERO);
            triangles.push(ProjectedTriangle {
                points: [a, b, c],
                material: mesh.material,
                face_normal: normal,
            });
        }
        triangles.sort_by(|a, b| {
            let da = (a.points[0].depth + a.points[1].depth + a.points[2].depth) / 3.0;
            let db = (b.points[0].depth + b.points[1].depth + b.points[2].depth) / 3.0;
            db.partial_cmp(&da).unwrap_or(Ordering::Equal)
        });
        Ok(triangles)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn camera_controls_are_bounded_and_projection_is_centered() {
        let mut camera = OrbitCamera::default();
        camera.orbit([0.0, 10_000.0]);
        camera.zoom(-100_000.0);
        assert!(camera.pitch <= 1.45);
        assert_eq!(camera.distance, 30.0);
        assert_eq!(camera.project([0.0; 3], [400.0, 300.0]), [200.0, 150.0]);
    }

    #[test]
    fn quality_changes_detail_budget() {
        assert!(RenderQuality::Draft.segments() < RenderQuality::High.segments());
    }

    #[test]
    fn units() {
        assert!(units_label().contains("mm"));
    }

    fn triangle_mesh() -> Mesh {
        Mesh {
            vertices: vec![
                Vec3::ZERO,
                Vec3::new(1.0, 0.0, 0.0),
                Vec3::new(0.0, 1.0, 0.0),
            ],
            triangles: vec![[0, 1, 2]],
            material: Material::default(),
        }
    }

    #[test]
    fn mesh_validation_rejects_bad_indices_degeneracy_and_material() {
        let mut mesh = triangle_mesh();
        assert_eq!(mesh.validate(), Ok(()));
        mesh.triangles[0] = [0, 1, 3];
        assert_eq!(mesh.validate(), Err(MeshError::InvalidTriangle(0)));
        mesh.triangles[0] = [0, 1, 2];
        mesh.vertices[2] = Vec3::new(2.0, 0.0, 0.0);
        assert_eq!(mesh.validate(), Err(MeshError::DegenerateTriangle(0)));
        mesh.vertices[2] = Vec3::new(0.0, 1.0, 0.0);
        mesh.material.roughness = f32::NAN;
        assert_eq!(mesh.validate(), Err(MeshError::InvalidMaterial));
    }

    #[test]
    fn mesh_bounds_cover_all_vertices() {
        let mut mesh = triangle_mesh();
        mesh.vertices.push(Vec3::new(-2.0, 3.0, -4.0));
        assert_eq!(
            mesh.bounds(),
            Some((Vec3::new(-2.0, 0.0, -4.0), Vec3::new(1.0, 3.0, 0.0)))
        );
        assert_eq!(Mesh::default().bounds(), None);
    }

    #[test]
    fn stl_exports_preserve_triangle_geometry_and_binary_layout() {
        let mesh = triangle_mesh();
        let ascii = export_stl_ascii(&mesh, "board / top").unwrap();
        assert!(ascii.starts_with("solid board___top\n"));
        assert!(ascii.contains("facet normal 0.0000000 0.0000000 1.0000000"));
        assert!(ascii.contains("vertex 1.0000000 0.0000000 0.0000000"));

        let binary = export_stl_binary(&mesh).unwrap();
        assert_eq!(binary.len(), 84 + 50);
        assert_eq!(&binary[80..84], &1u32.to_le_bytes());
        assert_eq!(
            &binary[84..96],
            &[
                0.0f32.to_le_bytes(),
                0.0f32.to_le_bytes(),
                1.0f32.to_le_bytes()
            ]
            .concat()
        );
        assert_eq!(&binary[132..134], &[0, 0]);
    }

    #[test]
    fn enclosure_build_has_expected_bounds_and_rejects_consumed_interior() {
        let spec = EnclosureSpec {
            width_mm: 20.0,
            depth_mm: 12.0,
            height_mm: 8.0,
            wall_mm: 1.0,
            floor_mm: 1.5,
            lid_clearance_mm: 0.5,
        };
        let meshes = spec.build().unwrap();
        assert_eq!(
            meshes.body.bounds(),
            Some((Vec3::new(-10.0, -6.0, 0.0), Vec3::new(10.0, 6.0, 8.0)))
        );
        assert_eq!(
            meshes.lid.bounds(),
            Some((Vec3::new(-9.5, -5.5, 8.0), Vec3::new(9.5, 5.5, 9.0)))
        );
        assert!(meshes.body.validate().is_ok());
        assert_eq!(
            EnclosureSpec {
                lid_clearance_mm: 6.0,
                ..spec
            }
            .build(),
            Err(EnclosureError::WallConsumesInterior)
        );
    }

    #[test]
    fn camera_rejects_points_behind_or_on_near_plane() {
        let camera = Camera::default();
        let forward = camera.target.sub(camera.position).normalized().unwrap();
        let on_near = camera.position.add(forward.scale(camera.near));
        assert!(camera
            .project(
                on_near,
                Viewport {
                    width: 800.0,
                    height: 600.0
                }
            )
            .is_none());
        assert!(camera
            .project(
                camera.position.sub(forward),
                Viewport {
                    width: 800.0,
                    height: 600.0
                }
            )
            .is_none());
        assert!(camera
            .project(
                Vec3::ZERO,
                Viewport {
                    width: 0.0,
                    height: 600.0
                }
            )
            .is_none());
    }

    #[test]
    fn viewer_frame_orders_visible_triangles_far_to_near_and_skips_clipped_faces() {
        let mut mesh = Mesh::default();
        // Camera default looks toward the origin from +X/-Y/+Z. Build two
        // parallel faces perpendicular to its view direction via a simple
        // camera aligned to -Z for directly-checkable depths.
        let camera = Camera {
            position: Vec3::new(0.0, 0.0, 10.0),
            target: Vec3::ZERO,
            up: Vec3::new(0.0, 1.0, 0.0),
            vertical_fov_rad: 1.0,
            near: 0.1,
        };
        mesh.vertices = vec![
            Vec3::new(-1.0, -1.0, 0.0),
            Vec3::new(1.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(-1.0, -1.0, 5.0),
            Vec3::new(1.0, -1.0, 5.0),
            Vec3::new(0.0, 1.0, 5.0),
            Vec3::new(-1.0, -1.0, 11.0),
            Vec3::new(1.0, -1.0, 11.0),
            Vec3::new(0.0, 1.0, 11.0),
        ];
        mesh.triangles = vec![[0, 1, 2], [3, 4, 5], [6, 7, 8]];
        let frame = Viewer { camera }
            .frame(
                &mesh,
                Viewport {
                    width: 800.0,
                    height: 600.0,
                },
            )
            .unwrap();
        assert_eq!(frame.len(), 2);
        assert_eq!(frame[0].points[0].depth, 10.0);
        assert_eq!(frame[1].points[0].depth, 5.0);
    }
}
