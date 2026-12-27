use super::layout::{Bounds, Catalog};
use anyhow::{Context, Result, ensure};
use bytemuck::{Pod, Zeroable};
use flate2::read::GzDecoder;
use glam::{Mat4, Vec3};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::Range,
    path::Path,
};
use w22_protocol::terrain::{Map, SIDE};
#[path = "bogie.rs"]
pub(super) mod bogie;
#[path = "cargo_bed.rs"]
pub(super) mod cargo_bed;
#[path = "cradle.rs"]
pub(super) mod cradle;
#[path = "machined.rs"]
mod machined;
#[path = "station.rs"]
mod station;
#[path = "walker.rs"]
pub mod walker;
#[derive(Clone, Copy, Pod, Zeroable)]
#[repr(C)]
pub struct Vertex {
    pub(super) position: [f32; 3],
    normal: [f32; 3],
    albedo: [u8; 4],
    surface: [u8; 4],
}
fn unorm(value: f32) -> u8 {
    (value.clamp(0., 1.) * 255.).round() as u8
}
impl Vertex {
    fn new(position: Vec3, normal: Vec3, color: Vec3, surface: [u8; 4]) -> Self {
        // Store square roots for better precision on dark linear paint.
        Self {
            position: position.to_array(),
            normal: normal.to_array(),
            albedo: [
                unorm(color.x.sqrt()),
                unorm(color.y.sqrt()),
                unorm(color.z.sqrt()),
                255,
            ],
            surface,
        }
    }
}
#[derive(Clone)]
pub struct Node {
    pub name: String,
    pub local: Mat4,
    pub parent: Option<usize>,
    pub range: Range<u32>,
}
pub struct Asset {
    pub vertices: Vec<Vertex>,
    pub triangles: Vec<u32>,
    pub nodes: Vec<Node>,
    pub origin: Mat4,
    pub size: Vec3,
}
impl Asset {
    fn blank() -> Self {
        Self {
            vertices: vec![],
            triangles: vec![],
            nodes: vec![],
            origin: Mat4::IDENTITY,
            size: Vec3::ONE,
        }
    }
    pub fn name(bytes: &[u8], center: bool) -> Result<Self> {
        // Our compressed GLBs use KHR_mesh_quantization only for signed
        // normal vectors. The gltf crate has no feature switch for it.
        // Consume this one extension and validate the remaining document.
        let mut glb = gltf::Gltf::from_slice_without_validation(bytes)?;
        let mut json = glb.document.into_json();
        json.extensions_required
            .retain(|name| name != "KHR_mesh_quantization");
        glb.document = gltf::Document::from_json(json)?;
        let bin = glb.blob.as_ref().context("missing GLB payload")?.as_slice();
        let mut asset = Self::blank();
        let mut bounds = Bounds::empty();
        let scene = glb
            .default_scene()
            .or_else(|| glb.scenes().next())
            .context("GLB scene")?;
        for root in scene.nodes() {
            asset.insert(root, bin, None, Mat4::IDENTITY, &mut bounds)?
        }
        ensure!(!asset.triangles.is_empty(), "empty geometry");
        let center_point = bounds.center();
        if center {
            asset.origin = Mat4::from_translation(-Vec3::new(center_point.x, bounds.min.y, center_point.z))
        }
        asset.size = bounds.size();
        Ok(asset)
    }
    fn insert(
        &mut self,
        node: gltf::Node<'_>,
        blob: &[u8],
        parent: Option<usize>,
        base: Mat4,
        bounds: &mut Bounds,
    ) -> Result<()> {
        let local = Mat4::from_cols_array_2d(&node.transform().matrix());
        let mark = base * local;
        let index = self.nodes.len();
        let start = self.triangles.len() as u32;
        if let Some(mesh) = node.mesh() {
            for primitive in mesh.primitives() {
                ensure!(primitive.mode() == gltf::mesh::Mode::Triangles, "GLB primitive");
                let info = primitive.material();
                let m = info.pbr_metallic_roughness();
                let base = m.base_color_factor();
                let class = info.name().unwrap_or("");
                let team = class.starts_with("TEAM_LIGHT") || class == "Runway";
                let glow = if class.contains("amber")
                    || class.contains("Signal")
                    || class.contains("LED")
                    || class.contains("Indicator")
                {
                    0.9
                } else if team {
                    0.16
                } else {
                    Vec3::from(info.emissive_factor()).max_element().clamp(0., 1.)
                };
                let reader = primitive.reader(|source| (source.index() == 0).then_some(blob));
                let positions = reader.read_positions().context("missing positions")?;
                let accessor = primitive.get(&gltf::Semantic::Normals).context("normals")?;
                let count = positions.len();
                ensure!(
                    accessor.count() == count && accessor.dimensions() == gltf::accessor::Dimensions::Vec3,
                    "normal count"
                );
                let compressed = accessor.data_type() == gltf::accessor::DataType::I8;
                let mut bytes = if compressed {
                    ensure!(accessor.normalized(), "invalid normal");
                    Some(
                        gltf::accessor::Iter::<[i8; 3]>::new(accessor, |source| {
                            (source.index() == 0).then_some(blob)
                        })
                        .context("normal bytes")?,
                    )
                } else {
                    None
                };
                let mut normals = (!compressed).then(|| reader.read_normals()).flatten();
                let mut colors = reader.read_colors(0).map(|c| c.into_rgb_f32());
                let start = self.vertices.len() as u32;
                for p in positions {
                    let at = Vec3::from(p);
                    bounds.add(mark.transform_point3(at));
                    let normal = if let Some(s) = &mut bytes {
                        Vec3::from(s.next().context("missing normal")?.map(f32::from)).normalize_or(Vec3::Y)
                    } else {
                        Vec3::from(
                            normals
                                .as_mut()
                                .and_then(Iterator::next)
                                .context("float normals")?,
                        )
                    };
                    let color = colors
                        .as_mut()
                        .and_then(Iterator::next)
                        .map_or(Vec3::ONE, Vec3::from);
                    let paint = if team {
                        Vec3::ONE
                    } else {
                        color * Vec3::new(base[0], base[1], base[2])
                    };
                    self.vertices.push(Vertex::new(
                        at,
                        normal,
                        paint,
                        [
                            unorm(m.metallic_factor()),
                            unorm(m.roughness_factor()),
                            unorm(glow),
                            if team { 255 } else { 0 },
                        ],
                    ));
                }
                if let Some(indices) = reader.read_indices() {
                    for idx in indices.into_u32() {
                        ensure!((idx as usize) < count, "index");
                        self.triangles.push(start + idx)
                    }
                } else {
                    self.triangles.extend(start..self.vertices.len() as u32)
                }
            }
        }
        let name = node.name().unwrap_or_default().into();
        self.nodes.push(Node {
            name,
            local,
            parent,
            range: start..self.triangles.len() as u32,
        });
        for child in node.children() {
            self.insert(child, blob, Some(index), mark, bounds)?
        }
        Ok(())
    }

    fn single(mut self, name: &str) -> Self {
        let count = self.triangles.len() as u32;
        self.nodes.push(Node {
            name: name.into(),
            local: Mat4::IDENTITY,
            parent: None,
            range: 0..count,
        });
        self
    }
    pub fn cube() -> Self {
        let mut out = Self::blank();
        for (n, u, v) in [
            (Vec3::X, Vec3::Y, Vec3::Z),
            (Vec3::Y, Vec3::Z, Vec3::X),
            (Vec3::Z, Vec3::X, Vec3::Y),
        ] {
            for sign in [-1., 1.] {
                let i = out.vertices.len() as u32;
                for (a, b) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
                    out.vertices.push(Vertex::new(
                        (n * sign + u * sign * a + v * b) * 0.5,
                        n * sign,
                        Vec3::ONE,
                        [105, 151, 0, 0],
                    ))
                }
                out.triangles.extend([i, i + 1, i + 2, i, i + 2, i + 3])
            }
        }
        out.single("Rail")
    }

    pub fn plane() -> Self {
        let mut out = Self::blank();
        for (x, z) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            out.vertices
                .push(Vertex::new(Vec3::new(x, 0., z), Vec3::Y, Vec3::ONE, [0; 4]))
        }
        out.triangles.extend([0, 2, 1, 0, 3, 2]);
        out.single("Contact")
    }
    // Three angular fragments in a single instanced cluster. Their underside
    // penetrates the terrain so the footprint stays closed on small slopes.
    fn shale() -> Self {
        let mut out = Self::blank();
        let ring = [
            (-0.49, -0.23),
            (-0.12, -0.479),
            (0.37, -0.386),
            (0.537, 0.06),
            (0.263, 0.347),
            (-0.294, 0.446),
            (-0.52, 0.136),
        ];
        for (center, scale, tilt) in [
            (Vec3::ZERO, Vec3::new(1., 0.74, 0.87), 0.41f32),
            (Vec3::new(0.74, 0., 0.293), Vec3::new(0.41, 0.39, 0.51), -1.11),
            (Vec3::new(-0.692, 0., -0.58), Vec3::new(0.271, 0.31, 0.362), 1.81),
        ] {
            let at = |i: usize, top: bool| {
                let (x, z) = ring[i % ring.len()];
                let v = if top {
                    Vec3::new(x * 0.68 + 0.07, 0.45 + 0.27 * x - 0.106 * z, z * 0.64)
                } else {
                    Vec3::new(x, -0.19, z)
                };
                center + Mat4::from_rotation_y(tilt).transform_vector3(scale * v)
            };
            let mut tri = |a: Vec3, b: Vec3, c: Vec3| {
                let n = (b - a).cross(c - a).normalize();
                let start = out.vertices.len() as u32;
                for p in [a, b, c] {
                    let coat = if p.y < 0. { 0.33 } else { 1. };
                    out.vertices
                        .push(Vertex::new(p, n, Vec3::splat(coat), [12, 213, 0, 0]));
                }
                out.triangles.extend([start, start + 1, start + 2]);
            };
            for i in 0..ring.len() {
                let (a, b) = (at(i, false), at(i + 1, false));
                let (c, d) = (at(i, true), at(i + 1, true));
                tri(a, c, d);
                tri(a, d, b);
                if i > 0 && i + 1 < ring.len() {
                    tri(at(0, true), d, c);
                }
            }
        }
        out.single("Basalt chips")
    }

    pub fn terrain(map: &Map) -> Self {
        let mut out = Self::blank();
        let z = |x: usize, y: usize| map.heights[y.min(SIDE - 1) * SIDE + x.min(SIDE - 1)] as f32 * 0.001;
        let span = (SIDE - 1) as f32 * 1.5;
        for j in 0..SIDE {
            for i in 0..SIDE {
                let h = z(i, j);
                let xyz = Vec3::new(i as f32 * 3. - span, h, j as f32 * 3. - span);
                let normal = Vec3::new(
                    z(i.saturating_sub(1), j) - z(i + 1, j),
                    6.,
                    z(i, j.saturating_sub(1)) - z(i, j + 1),
                )
                .normalize();
                // A fixed two-cell neighbourhood supplies soft cavity
                // shading without a depth readback or a second full-screen pass.
                let rim = |r: usize| {
                    let rise = |y: f32| ((y - h) / (3. * r as f32)).clamp(0., 0.92);
                    rise(z(i.saturating_sub(r), j))
                        + rise(z(i + r, j))
                        + rise(z(i, j.saturating_sub(r)))
                        + rise(z(i, j + r))
                };
                let sky = (1. - 0.18 * rim(1) - 0.125 * rim(2)).max(0.47);
                out.vertices
                    .push(Vertex::new(xyz, normal, Vec3::splat(sky), [4, 229, 0, 0]));
            }
        }
        super::terrain::indices(&mut out.triangles);
        out.single("Plateau")
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Key {
    Leg(walker::Segment, bool),
    CargoBed(cradle::Style, bool),
    Case(bool),
    Wheel(bool),
    Fork(bool),
    Crossmember(w22_protocol::catalog::Part, bool),
    Shaft(bool),
    Pin(bool),
    Model(String, u8),
    Support(usize, bool),
    Terrain,
    Shale,
    Cube,
    Plane,
}
impl Key {
    pub fn model(k: &str, lod: u8) -> Self {
        Self::Model(k.to_owned(), lod)
    }
    pub fn load(&self, assets: &Path, cat: &Catalog) -> Result<Asset> {
        let mut bytes = Vec::new();
        match self {
            Self::Leg(segment, detail) => return Ok(walker::mesh(*segment, *detail)),
            Self::Wheel(detail) => return Ok(bogie::caster(*detail)),
            Self::Fork(detail) => return Ok(bogie::fork(*detail)),
            Self::Crossmember(kind, detail) => return Ok(bogie::truck(*kind, *detail)),
            Self::Shaft(detail) => return Ok(bogie::shaft(*detail)),
            Self::Pin(detail) => return Ok(bogie::pin(*detail)),
            Self::Case(detail) => return Ok(cradle::case(*detail)),
            Self::CargoBed(kit, detail) => return Ok(cradle::model(*kit, *detail)),
            Self::Support(i, detailed) => {
                let [offset, length] = cat.hardware[*i][*detailed as usize];
                let mut file = File::open(assets.join("layouts/support.bin"))?;
                file.seek(SeekFrom::Start(offset))?;
                GzDecoder::new(file.take(length))
                    .take(24 * 1024 * 1024)
                    .read_to_end(&mut bytes)?;
            }
            Self::Model(name, lod) => {
                ensure!(
                    name.bytes().all(|n| n.is_ascii_alphanumeric() || n == b'-'),
                    "model"
                );
                let folder = ["distant", "game", "studio"][(*lod).min(2) as usize];
                let mut file = assets.join(folder).join(name);
                if *lod == 2 {
                    file.set_extension("bin");
                    GzDecoder::new(File::open(file)?)
                        .take(64 * 1024 * 1024)
                        .read_to_end(&mut bytes)?;
                } else {
                    file.set_extension("glb");
                    bytes = std::fs::read(file)?
                }
            }
            Self::Shale => return Ok(Asset::shale()),
            Self::Cube => return Ok(Asset::cube()),
            Self::Plane => return Ok(Asset::plane()),
            Self::Terrain => anyhow::bail!("Map source"),
        }
        let model = Asset::name(&bytes, matches!(self, Self::Model(..)))?;
        if let Self::Model(name, level) = self
            && name == "center"
            && *level > 0
        {
            return Ok(station::equip(model, *level == 2));
        }
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn all_geometry_and_couplings_have_valid_indices_normals_and_materials() {
        let catalog = Catalog::read();
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        let mut silhouettes = 0usize;
        let mut check = |key: Key| {
            let m = key
                .load(&root, &catalog)
                .unwrap_or_else(|e| panic!("{key:?}: {e:#}"));
            assert!(m.size.is_finite() && m.size.min_element() > 0., "{key:?}");
            assert!(
                m.vertices
                    .iter()
                    .all(|v| Vec3::from(v.position).is_finite() && Vec3::from(v.normal).is_finite())
            );
            assert!(m.nodes.iter().all(|n| n.range.len() % 3 == 0));
            if matches!(key, Key::Model(_, 0)) {
                silhouettes += m.vertices.len() * size_of::<Vertex>() + m.triangles.len() * size_of::<u32>();
            }
        };
        for file in std::fs::read_dir(root.join("game")).unwrap() {
            let file = file.unwrap().path();
            if !file.extension().is_some_and(|ext| ext == "glb") {
                continue;
            }
            let name = file.file_stem().unwrap().to_str().unwrap();
            for level in 0..3 {
                check(Key::model(name, level));
            }
        }
        for quality in [false, true] {
            check(Key::Wheel(quality));
            check(Key::Fork(quality));
            check(Key::Crossmember(w22_protocol::catalog::Part::HullM, quality));
            check(Key::Shaft(quality));
            check(Key::Pin(quality));
        }
        check(Key::Shale);
        check(Key::Case(true));
        check(Key::Case(false));
        use cradle::Style::*;
        for style in [Wings, Drawer, Rollers, Twin, RearM, RearL] {
            for detail in [false, true] {
                check(Key::CargoBed(style, detail));
            }
        }
        for i in 0..catalog.hardware.len() {
            for fine in [false, true] {
                check(Key::Support(i, fine))
            }
        }
        eprintln!("Distant geometry buffers: {silhouettes} bytes");
        // Even after visiting every model, retained vertex and index data
        // should fit in the footprint of one full-HD RGBA8 colour buffer.
        assert!(silhouettes <= 1920 * 1080 * 4, "resident mesh budget");
    }
}
