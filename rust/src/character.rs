//! Poseable characters: a skinned mesh with a bone hierarchy and a texture, loaded from glTF
//! binary (.glb). Posing adds a rotation to each bone on top of its rest pose; the mesh is
//! re-skinned on the CPU (linear blend skinning).

use std::collections::BTreeMap;

use serde_json::Value;

use std::sync::Arc;

use crate::math::{v3, Quat, M4, V3};
use crate::mesh::Mesh;

#[derive(Debug)]
pub struct Texture {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<u8>,
}

impl Texture {
    /// Bilinear, wrapping. `v` points down the image as in glTF.
    pub fn sample(&self, u: f32, v: f32) -> [f32; 3] {
        let x = (u - u.floor()) * self.w as f32 - 0.5;
        let y = (v - v.floor()) * self.h as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let px = |xi: i64, yi: i64| {
            let xi = xi.rem_euclid(self.w as i64) as usize;
            let yi = yi.rem_euclid(self.h as i64) as usize;
            let i = (yi * self.w + xi) * 4;
            [self.rgba[i] as f32, self.rgba[i + 1] as f32, self.rgba[i + 2] as f32]
        };
        let (x0, y0) = (x0 as i64, y0 as i64);
        let (a, b, c, d) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
        let mut out = [0.0; 3];
        for k in 0..3 {
            let top = a[k] + (b[k] - a[k]) * fx;
            let bottom = c[k] + (d[k] - c[k]) * fx;
            out[k] = top + (bottom - top) * fy;
        }
        out
    }
}

#[derive(Clone, Debug)]
pub struct Bone {
    pub name: String,
    pub parent: Option<usize>,
    pub rest_t: V3,
    pub rest_r: Quat,
    pub rest_s: V3,
    pub inv_bind: M4,
    /// Bones the user rotates directly (twist helpers follow their parent instead).
    pub posable: bool,
}

/// A loaded character, shared by every copy placed in a work.
#[derive(Debug)]
pub struct Asset {
    /// Parents always come before their children.
    pub bones: Vec<Bone>,
    /// Transform above the root bone (the armature), with glTF's Y-up turned into Z-up.
    pub root_parent: M4,
    pub positions: Vec<V3>,
    pub normals: Vec<V3>,
    pub uvs: Vec<[f32; 2]>,
    pub joints: Vec<[u16; 4]>,
    pub weights: Vec<[f32; 4]>,
    /// Base colour per vertex (the material's colour factor).
    pub tint: Vec<[f32; 3]>,
    pub tris: Vec<[u32; 3]>,
    pub texture: Option<Texture>,
    /// Edges between triangles, with vertices split at UV seams welded back together:
    /// (vertex a, vertex b, triangle, other triangle or `u32::MAX` on an open border).
    pub edges: Vec<(u32, u32, u32, u32)>,
}

/// glTF is Y-up; this app is Z-up: (x, y, z) -> (x, -z, y).
const Y_UP_TO_Z_UP: M4 = M4([[1.0, 0.0, 0.0, 0.0], [0.0, 0.0, -1.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);

fn err<T>(msg: &str) -> Result<T, String> {
    Err(msg.to_string())
}

struct Glb<'a> {
    json: Value,
    bin: &'a [u8],
}

fn parse_glb(data: &[u8]) -> Result<Glb<'_>, String> {
    let u32_at = |i: usize| -> Result<usize, String> {
        data.get(i..i + 4).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize).ok_or_else(|| "truncated".to_string())
    };
    if data.get(0..4) != Some(b"glTF") || u32_at(4)? != 2 {
        return err("not a glTF 2.0 binary");
    }
    let json_len = u32_at(12)?;
    if data.get(16..20) != Some(b"JSON") {
        return err("missing JSON chunk");
    }
    let json: Value = serde_json::from_slice(data.get(20..20 + json_len).ok_or("truncated JSON")?).map_err(|e| e.to_string())?;
    let bin_start = 20 + json_len;
    let bin = if data.len() >= bin_start + 8 && &data[bin_start + 4..bin_start + 8] == b"BIN\0" {
        let len = u32_at(bin_start)?;
        data.get(bin_start + 8..bin_start + 8 + len).ok_or("truncated BIN")?
    } else {
        &[][..]
    };
    Ok(Glb { json, bin })
}

impl Glb<'_> {
    fn view(&self, index: usize) -> Result<(&[u8], usize), String> {
        let v = &self.json["bufferViews"][index];
        let off = v["byteOffset"].as_u64().unwrap_or(0) as usize;
        let len = v["byteLength"].as_u64().ok_or("bufferView without length")? as usize;
        let stride = v["byteStride"].as_u64().unwrap_or(0) as usize;
        Ok((self.bin.get(off..off + len).ok_or("bufferView out of range")?, stride))
    }

    /// Reads an accessor as f32 rows (normalised integers become 0..1).
    fn floats(&self, index: usize) -> Result<Vec<Vec<f32>>, String> {
        let a = &self.json["accessors"][index];
        let count = a["count"].as_u64().ok_or("accessor without count")? as usize;
        let n = match a["type"].as_str() {
            Some("SCALAR") => 1,
            Some("VEC2") => 2,
            Some("VEC3") => 3,
            Some("VEC4") => 4,
            Some("MAT4") => 16,
            _ => return err("unsupported accessor type"),
        };
        let ct = a["componentType"].as_u64().ok_or("accessor without componentType")?;
        let size = match ct {
            5126 | 5125 => 4,
            5123 | 5122 => 2,
            5121 | 5120 => 1,
            _ => return err("unsupported component type"),
        };
        let normalized = a["normalized"].as_bool().unwrap_or(false);
        let (data, stride) = self.view(a["bufferView"].as_u64().ok_or("sparse accessors are not supported")? as usize)?;
        let base = a["byteOffset"].as_u64().unwrap_or(0) as usize;
        let stride = if stride == 0 { n * size } else { stride };
        let mut out = Vec::with_capacity(count);
        for i in 0..count {
            let mut row = Vec::with_capacity(n);
            for k in 0..n {
                let o = base + i * stride + k * size;
                let b = data.get(o..o + size).ok_or("accessor out of range")?;
                let x = match ct {
                    5126 => f32::from_le_bytes(b.try_into().unwrap()),
                    5125 => u32::from_le_bytes(b.try_into().unwrap()) as f32,
                    5123 => {
                        let v = u16::from_le_bytes(b.try_into().unwrap()) as f32;
                        if normalized { v / 65535.0 } else { v }
                    }
                    5122 => i16::from_le_bytes(b.try_into().unwrap()) as f32,
                    5121 => {
                        if normalized { b[0] as f32 / 255.0 } else { b[0] as f32 }
                    }
                    _ => b[0] as i8 as f32,
                };
                row.push(x);
            }
            out.push(row);
        }
        Ok(out)
    }

    fn node_local(&self, n: usize) -> (V3, Quat, V3, Option<M4>) {
        let node = &self.json["nodes"][n];
        if let Some(m) = node["matrix"].as_array() {
            let c: Vec<f32> = m.iter().map(|x| x.as_f64().unwrap_or(0.0) as f32).collect();
            return (v3(0.0, 0.0, 0.0), Quat::IDENTITY, v3(1.0, 1.0, 1.0), Some(M4::from_cols(&c)));
        }
        let f = |key: &str, i: usize, d: f32| node[key][i].as_f64().map_or(d, |x| x as f32);
        (
            v3(f("translation", 0, 0.0), f("translation", 1, 0.0), f("translation", 2, 0.0)),
            Quat { x: f("rotation", 0, 0.0), y: f("rotation", 1, 0.0), z: f("rotation", 2, 0.0), w: f("rotation", 3, 1.0) }.norm(),
            v3(f("scale", 0, 1.0), f("scale", 1, 1.0), f("scale", 2, 1.0)),
            None,
        )
    }

    fn decode_png(&self, image: usize) -> Result<Texture, String> {
        let img = &self.json["images"][image];
        let (data, _) = self.view(img["bufferView"].as_u64().ok_or("external images are not supported")? as usize)?;
        let mut dec = png::Decoder::new(std::io::Cursor::new(data));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut reader = dec.read_info().map_err(|e| e.to_string())?;
        let mut buf = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut buf).map_err(|e| e.to_string())?;
        let (w, h) = (info.width as usize, info.height as usize);
        let src = &buf[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => src.to_vec(),
            png::ColorType::Rgb => src.chunks(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
            png::ColorType::Grayscale => src.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::GrayscaleAlpha => src.chunks(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
            png::ColorType::Indexed => return err("indexed PNG not expanded"),
        };
        Ok(Texture { w, h, rgba })
    }
}

fn weld_edges(pos: &[V3], tris: &[[u32; 3]]) -> Vec<(u32, u32, u32, u32)> {
    let mut first: std::collections::HashMap<[u32; 3], u32> = std::collections::HashMap::new();
    let weld: Vec<u32> = pos.iter().enumerate().map(|(i, p)| *first.entry([p.x.to_bits(), p.y.to_bits(), p.z.to_bits()]).or_insert(i as u32)).collect();
    let mut map: std::collections::HashMap<(u32, u32), (u32, u32, u32, u32)> = std::collections::HashMap::new();
    for (t, tri) in tris.iter().enumerate() {
        for k in 0..3 {
            let (a, b) = (tri[k], tri[(k + 1) % 3]);
            let (wa, wb) = (weld[a as usize], weld[b as usize]);
            if wa == wb {
                continue;
            }
            let key = (wa.min(wb), wa.max(wb));
            map.entry(key).and_modify(|e| if e.3 == u32::MAX { e.3 = t as u32 }).or_insert((a, b, t as u32, u32::MAX));
        }
    }
    let mut out: Vec<_> = map.into_values().collect();
    out.sort_unstable();
    out
}

fn twist_helper(name: &str) -> bool {
    name.contains("twist")
}

impl Asset {
    /// Loads the first skin of a .glb and every skinned primitive bound to it.
    pub fn from_glb(data: &[u8]) -> Result<Asset, String> {
        let g = parse_glb(data)?;
        let nodes = g.json["nodes"].as_array().ok_or("no nodes")?;
        let skin = g.json["skins"].get(0).ok_or("no skin")?;
        let joint_nodes: Vec<usize> =
            skin["joints"].as_array().ok_or("skin without joints")?.iter().filter_map(|j| j.as_u64().map(|x| x as usize)).collect();
        let mut node_parent = vec![None; nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            for c in n["children"].as_array().into_iter().flatten() {
                if let Some(c) = c.as_u64() {
                    node_parent[c as usize] = Some(i);
                }
            }
        }
        let ibm: Vec<M4> = match skin["inverseBindMatrices"].as_u64() {
            Some(a) => g.floats(a as usize)?.iter().map(|c| M4::from_cols(c)).collect(),
            None => vec![M4::IDENTITY; joint_nodes.len()],
        };
        // Bones ordered parents-first.
        let joint_of: BTreeMap<usize, usize> = joint_nodes.iter().enumerate().map(|(j, &n)| (n, j)).collect();
        let depth = |mut n: usize| {
            let mut d = 0;
            while let Some(p) = node_parent[n] {
                d += 1;
                n = p;
            }
            d
        };
        let mut order: Vec<usize> = (0..joint_nodes.len()).collect();
        order.sort_by_key(|&j| depth(joint_nodes[j]));
        let bone_of_joint: BTreeMap<usize, usize> = order.iter().enumerate().map(|(b, &j)| (j, b)).collect();
        let mut root_parent_node = None;
        let mut bones = Vec::with_capacity(order.len());
        for &j in &order {
            let n = joint_nodes[j];
            let parent = node_parent[n].and_then(|p| joint_of.get(&p)).map(|pj| bone_of_joint[pj]);
            if parent.is_none() {
                root_parent_node = node_parent[n];
            }
            let (t, r, s, m) = g.node_local(n);
            if m.is_some() {
                return err("bones with matrices are not supported");
            }
            let name = nodes[n]["name"].as_str().unwrap_or("").to_string();
            bones.push(Bone { posable: !twist_helper(&name), name, parent, rest_t: t, rest_r: r, rest_s: s, inv_bind: ibm[j] });
        }
        // Global transform of the armature node above the root bone.
        let mut root_parent = M4::IDENTITY;
        let mut cur = root_parent_node;
        while let Some(n) = cur {
            let (t, r, s, m) = g.node_local(n);
            root_parent = m.unwrap_or_else(|| M4::trs(t, r, s)).mul(&root_parent);
            cur = node_parent[n];
        }
        let root_parent = Y_UP_TO_Z_UP.mul(&root_parent);

        // Textures used by materials.
        let mut texture = None;
        let mut asset = Asset {
            bones,
            root_parent,
            positions: Vec::new(),
            normals: Vec::new(),
            uvs: Vec::new(),
            joints: Vec::new(),
            weights: Vec::new(),
            tint: Vec::new(),
            tris: Vec::new(),
            texture: None,
            edges: Vec::new(),
        };
        for n in nodes.iter() {
            let (Some(mesh), Some(_)) = (n["mesh"].as_u64(), n["skin"].as_u64()) else { continue };
            for prim in g.json["meshes"][mesh as usize]["primitives"].as_array().into_iter().flatten() {
                let attrs = &prim["attributes"];
                let get = |k: &str| attrs[k].as_u64().map(|a| g.floats(a as usize)).transpose();
                let (Some(pos), Some(joints), Some(weights)) = (get("POSITION")?, get("JOINTS_0")?, get("WEIGHTS_0")?) else { continue };
                let nrm = get("NORMAL")?;
                let uv = get("TEXCOORD_0")?;
                let base = asset.positions.len() as u32;
                let mat = &g.json["materials"][prim["material"].as_u64().unwrap_or(u64::MAX) as usize];
                let pbr = &mat["pbrMetallicRoughness"];
                let factor = |i: usize| pbr["baseColorFactor"][i].as_f64().unwrap_or(1.0) as f32;
                let tint = [factor(0), factor(1), factor(2)];
                if texture.is_none() {
                    if let Some(t) = pbr["baseColorTexture"]["index"].as_u64() {
                        if let Some(src) = g.json["textures"][t as usize]["source"].as_u64() {
                            texture = Some(g.decode_png(src as usize)?);
                        }
                    }
                }
                for (i, p) in pos.iter().enumerate() {
                    asset.positions.push(v3(p[0], p[1], p[2]));
                    let nn = nrm.as_ref().map_or(v3(0.0, 0.0, 1.0), |n| v3(n[i][0], n[i][1], n[i][2]));
                    asset.normals.push(nn);
                    asset.uvs.push(uv.as_ref().map_or([0.0, 0.0], |u| [u[i][0], u[i][1]]));
                    let jb = |k: usize| bone_of_joint.get(&(joints[i][k] as usize)).copied().unwrap_or(0) as u16;
                    asset.joints.push([jb(0), jb(1), jb(2), jb(3)]);
                    let w = &weights[i];
                    let sum: f32 = w.iter().sum::<f32>().max(1e-6);
                    asset.weights.push([w[0] / sum, w[1] / sum, w[2] / sum, w[3] / sum]);
                    asset.tint.push(tint);
                }
                let idx: Vec<u32> = match prim["indices"].as_u64() {
                    Some(a) => g.floats(a as usize)?.iter().map(|r| r[0] as u32).collect(),
                    None => (0..pos.len() as u32).collect(),
                };
                for t in idx.chunks(3).filter(|t| t.len() == 3) {
                    if t.iter().any(|&i| i as usize >= pos.len()) {
                        return err("index out of range");
                    }
                    asset.tris.push([base + t[0], base + t[1], base + t[2]]);
                }
            }
        }
        if asset.tris.is_empty() {
            return err("no skinned triangles");
        }
        asset.texture = texture;
        asset.edges = weld_edges(&asset.positions, &asset.tris);
        Ok(asset)
    }

    pub fn bone_index(&self, name: &str) -> Option<usize> {
        self.bones.iter().position(|b| b.name == name)
    }

    /// The bone a tap on vertex-weighted geometry should select: twist helpers give way to
    /// the bone they hang from.
    pub fn posable_of(&self, mut b: usize) -> usize {
        while !self.bones[b].posable {
            match self.bones[b].parent {
                Some(p) => b = p,
                None => break,
            }
        }
        b
    }

    /// Global bone matrices for a pose (extra local rotation per bone) under `world`.
    pub fn globals(&self, pose: &[Quat], world: &M4) -> Vec<M4> {
        let top = world.mul(&self.root_parent);
        let mut out: Vec<M4> = Vec::with_capacity(self.bones.len());
        for (i, b) in self.bones.iter().enumerate() {
            let r = b.rest_r.mul(pose.get(i).copied().unwrap_or(Quat::IDENTITY)).norm();
            let local = M4::trs(b.rest_t, r, b.rest_s);
            out.push(match b.parent {
                Some(p) => out[p].mul(&local),
                None => top.mul(&local),
            });
        }
        out
    }

    /// Linear blend skinning: posed positions and normals in world space.
    pub fn skin(&self, globals: &[M4]) -> (Vec<V3>, Vec<V3>) {
        let mats: Vec<M4> = globals.iter().zip(&self.bones).map(|(g, b)| g.mul(&b.inv_bind)).collect();
        let mut pos = Vec::with_capacity(self.positions.len());
        let mut nrm = Vec::with_capacity(self.positions.len());
        for i in 0..self.positions.len() {
            let (p, n) = (self.positions[i], self.normals[i]);
            let (mut sp, mut sn) = (v3(0.0, 0.0, 0.0), v3(0.0, 0.0, 0.0));
            for k in 0..4 {
                let w = self.weights[i][k];
                if w <= 0.0 {
                    continue;
                }
                let m = &mats[self.joints[i][k] as usize];
                sp = sp.add(m.point(p).scale(w));
                sn = sn.add(m.vector(n).scale(w));
            }
            pos.push(sp);
            nrm.push(sn.norm());
        }
        (pos, nrm)
    }

    /// Where a bone starts and ends in world space (its tail is the first child's head, or
    /// one bone length along its own axis).
    pub fn bone_ends(&self, globals: &[M4], b: usize) -> (V3, V3) {
        let head = globals[b].translation();
        let child = self.bones.iter().position(|c| c.parent == Some(b) && c.posable);
        let tail = match child {
            Some(c) => globals[c].translation(),
            None => {
                let len = self.bones[b].rest_t.len().max(0.02);
                head.add(globals[b].vector(v3(0.0, 1.0, 0.0)).norm().scale(len * 0.8))
            }
        };
        (head, tail)
    }
}


// ------------------------------------------------------------------------ registry --

static REGISTRY: std::sync::Mutex<BTreeMap<String, Arc<Asset>>> = std::sync::Mutex::new(BTreeMap::new());

/// Makes a character available under `id` (works refer to characters by id).
pub fn register(id: &str, data: &[u8]) -> Result<(), String> {
    if REGISTRY.lock().unwrap().contains_key(id) {
        return Ok(());
    }
    let asset = Arc::new(Asset::from_glb(data)?);
    REGISTRY.lock().unwrap().insert(id.to_string(), asset);
    Ok(())
}

pub fn lookup(id: &str) -> Option<Arc<Asset>> {
    REGISTRY.lock().unwrap().get(id).cloned()
}

// ----------------------------------------------------------------------------- rig --

/// The skinned result of a pose, in world space.
#[derive(Debug)]
pub struct Skinned {
    pub globals: Vec<M4>,
    pub pos: Vec<V3>,
    pub nrm: Vec<V3>,
    /// Triangles over `pos`, for picking, bounds, snapping and export.
    pub mesh: Mesh,
}

/// A placed, posed character. Cheap to clone (the asset and the skinned result are shared),
/// so undo snapshots stay small.
#[derive(Clone)]
pub struct Rig {
    pub asset_id: String,
    pub asset: Arc<Asset>,
    pose: Vec<Quat>,
    world: M4,
    skinned: Arc<Skinned>,
}

impl PartialEq for Rig {
    fn eq(&self, o: &Rig) -> bool {
        self.asset_id == o.asset_id && self.pose == o.pose && self.world == o.world
    }
}

impl std::fmt::Debug for Rig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Rig").field("asset_id", &self.asset_id).field("world", &self.world).finish()
    }
}

impl Rig {
    pub fn new(asset_id: &str, asset: Arc<Asset>, world: M4) -> Rig {
        let pose = vec![Quat::IDENTITY; asset.bones.len()];
        Rig::with_pose(asset_id, asset, world, pose)
    }

    pub fn with_pose(asset_id: &str, asset: Arc<Asset>, world: M4, mut pose: Vec<Quat>) -> Rig {
        pose.resize(asset.bones.len(), Quat::IDENTITY);
        let skinned = Arc::new(skin_all(&asset, &pose, &world));
        Rig { asset_id: asset_id.to_string(), asset, pose, world, skinned }
    }

    pub fn pose(&self) -> &[Quat] {
        &self.pose
    }

    pub fn world(&self) -> &M4 {
        &self.world
    }

    pub fn skinned(&self) -> &Skinned {
        &self.skinned
    }

    pub fn set(&mut self, pose: Vec<Quat>, world: M4) {
        if pose != self.pose || world != self.world {
            *self = Rig::with_pose(&self.asset_id, self.asset.clone(), world, pose);
        }
    }

    pub fn set_pose(&mut self, pose: Vec<Quat>) {
        let w = self.world;
        self.set(pose, w);
    }

    pub fn set_world(&mut self, world: M4) {
        let p = self.pose.clone();
        self.set(p, world);
    }

    /// The bone a tap on triangle `tri` selects: the one weighing most on its corners.
    pub fn bone_at_triangle(&self, tri: usize) -> Option<usize> {
        let a = &self.asset;
        let t = a.tris.get(tri)?;
        let mut w: BTreeMap<u16, f32> = BTreeMap::new();
        for &v in t {
            for k in 0..4 {
                *w.entry(a.joints[v as usize][k]).or_default() += a.weights[v as usize][k];
            }
        }
        let (&b, _) = w.iter().max_by(|x, y| x.1.total_cmp(y.1))?;
        Some(a.posable_of(b as usize))
    }

    /// A bone's own axes in world space (unit length).
    pub fn bone_axes(&self, b: usize) -> [V3; 3] {
        let g = &self.skinned.globals[b];
        [g.vector(v3(1.0, 0.0, 0.0)).norm(), g.vector(v3(0.0, 1.0, 0.0)).norm(), g.vector(v3(0.0, 0.0, 1.0)).norm()]
    }

    pub fn bone_head(&self, b: usize) -> V3 {
        self.skinned.globals[b].translation()
    }

    /// The (upper, lower) bones a hand or foot pulls when moved, if it is such an end.
    pub fn ik_chain(&self, b: usize) -> Option<(usize, usize)> {
        let a = &self.asset;
        let name = &a.bones.get(b)?.name;
        if !(name.starts_with("hand") || name.starts_with("foot")) {
            return None;
        }
        let lower = a.posable_of(a.bones[b].parent?);
        let upper = a.posable_of(a.bones[lower].parent?);
        Some((upper, lower))
    }
}

fn skin_all(asset: &Asset, pose: &[Quat], world: &M4) -> Skinned {
    let globals = asset.globals(pose, world);
    let (pos, nrm) = asset.skin(&globals);
    let faces = asset.tris.iter().map(|t| t.to_vec()).collect();
    let mesh = Mesh { verts: pos.clone(), faces };
    Skinned { globals, pos, nrm, mesh }
}

/// Changes bone `b`'s pose so its world rotation becomes `r` applied on top of what it is now
/// (it turns about its own head; its children follow).
pub fn rotate_bone(asset: &Asset, pose: &mut [Quat], world: &M4, b: usize, r: Quat) {
    let globals = asset.globals(pose, world);
    let parent = match asset.bones[b].parent {
        Some(p) => globals[p],
        None => world.mul(&asset.root_parent),
    };
    let qp = Quat::from_m4(&parent);
    let rest = asset.bones[b].rest_r;
    pose[b] = rest.conj().mul(qp.conj()).mul(r).mul(qp).mul(rest).mul(pose[b]).norm();
}

/// Two-bone IK: bends `upper` and `lower` so the head of `end` reaches `target` (as far as
/// the limb reaches), keeping the bend on the side it is already on and the end's own
/// orientation in the world.
pub fn reach(asset: &Asset, pose: &mut [Quat], world: &M4, upper: usize, lower: usize, end: usize, target: V3) {
    let g = asset.globals(pose, world);
    let (a, b, c) = (g[upper].translation(), g[lower].translation(), g[end].translation());
    let (l1, l2) = (b.sub(a).len(), c.sub(b).len());
    if l1 < 1e-6 || l2 < 1e-6 {
        return;
    }
    let to = target.sub(a);
    let dist = to.len();
    if dist < 1e-6 {
        return;
    }
    let u = to.scale(1.0 / dist);
    let d = dist.clamp((l1 - l2).abs() + 1e-4, l1 + l2 - 1e-4);
    // The bend side: where the joint is now, across the line to the target.
    let mut side = b.sub(a).sub(u.scale(b.sub(a).dot(u)));
    if side.len() < 1e-5 {
        let n = b.sub(a).cross(c.sub(b));
        side = if n.len() > 1e-6 { n.cross(u) } else { g[lower].vector(v3(0.0, 0.0, 1.0)) };
        side = side.sub(u.scale(side.dot(u)));
    }
    let v = side.norm();
    let cos_a = ((l1 * l1 + d * d - l2 * l2) / (2.0 * l1 * d)).clamp(-1.0, 1.0);
    let sin_a = (1.0 - cos_a * cos_a).sqrt();
    let joint = a.add(u.scale(l1 * cos_a)).add(v.scale(l1 * sin_a));
    let end_rot_before = Quat::from_m4(&g[end]);

    let r1 = Quat::between(b.sub(a), joint.sub(a));
    rotate_bone(asset, pose, world, upper, r1);
    let g = asset.globals(pose, world);
    let (b1, c1) = (g[lower].translation(), g[end].translation());
    let goal = a.add(u.scale(d));
    let r2 = Quat::between(c1.sub(b1), goal.sub(b1));
    rotate_bone(asset, pose, world, lower, r2);
    // Keep the hand / foot turned the way it was.
    let g = asset.globals(pose, world);
    let now = Quat::from_m4(&g[end]);
    rotate_bone(asset, pose, world, end, end_rot_before.mul(now.conj()));
}

/// A Japanese name for a bone, for the UI.
pub fn bone_label(name: &str) -> String {
    let side = if name.ends_with(".l") {
        "左"
    } else if name.ends_with(".r") {
        "右"
    } else {
        ""
    };
    let base = name.trim_end_matches(".l").trim_end_matches(".r").trim_end_matches(".x").trim_start_matches("c_");
    let finger = |f: &str| match f {
        "thumb" => "親指",
        "index" => "人差し指",
        "middle" => "中指",
        "ring" => "薬指",
        "pinky" => "小指",
        _ => "指",
    };
    let label = match base {
        "root" => "腰（全体）".to_string(),
        "spine_01" => "腰".to_string(),
        "spine_02" => "おなか".to_string(),
        "spine_03" => "胸".to_string(),
        "neck" => "首".to_string(),
        "head" => "頭".to_string(),
        "shoulder" => "肩".to_string(),
        "arm_stretch" => "上腕".to_string(),
        "forearm_stretch" => "前腕".to_string(),
        "hand" => "手".to_string(),
        "thigh_stretch" => "太もも".to_string(),
        "leg_stretch" => "すね".to_string(),
        "foot" => "足".to_string(),
        "toes_01" => "つま先".to_string(),
        other => {
            let digits: String = other.chars().filter(|c| c.is_ascii_digit()).collect();
            let letters: String = other.chars().take_while(|c| c.is_ascii_alphabetic()).collect();
            let joint = if other.ends_with("_base") { "付け根".to_string() } else { digits };
            format!("{}{}", finger(&letters), joint)
        }
    };
    format!("{side}{label}")
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(crate) fn netai() -> Asset {
        let data = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/characters/netai.glb")).unwrap();
        Asset::from_glb(&data).unwrap()
    }

    #[test]
    fn loads_the_character() {
        let a = netai();
        assert_eq!(a.bones.len(), 68);
        assert!(a.tris.len() > 50_000, "{}", a.tris.len());
        let t = a.texture.as_ref().expect("texture embedded");
        assert_eq!((t.w, t.h), (1024, 1024));
        assert!(a.bones[0].parent.is_none() && a.bones.iter().skip(1).all(|b| b.parent.is_some()));
        assert!(a.bones.iter().enumerate().all(|(i, b)| b.parent.map_or(true, |p| p < i)), "parents first");
        assert!(!a.bones[a.bone_index("thigh_twist.l").unwrap()].posable);
        let t = a.bone_index("thigh_twist.l").unwrap();
        assert_eq!(a.bones[a.posable_of(t)].name, "thigh_stretch.l");
    }

    #[test]
    fn rest_pose_reproduces_the_bind_shape_standing_upright() {
        let a = netai();
        let g = a.globals(&vec![Quat::IDENTITY; a.bones.len()], &M4::IDENTITY);
        let (pos, _) = a.skin(&g);
        // At rest every vertex skins to its bind position (Z-up converted).
        let conv = Y_UP_TO_Z_UP;
        let worst = pos.iter().zip(&a.positions).map(|(p, q)| p.sub(conv.point(*q)).len()).fold(0.0f32, f32::max);
        assert!(worst < 1e-3, "rest pose drifts by {worst}");
        let zmin = pos.iter().map(|p| p.z).fold(f32::MAX, f32::min);
        let zmax = pos.iter().map(|p| p.z).fold(f32::MIN, f32::max);
        assert!(zmin > -0.1 && zmax > 0.8 && zmax < 2.0, "stands on the ground, Z up: {zmin}..{zmax}");
        // The head is above the feet.
        let head = g[a.bone_index("head.x").unwrap()].translation();
        let foot = g[a.bone_index("foot.l").unwrap()].translation();
        assert!(head.z > foot.z + 0.5);
    }

    #[test]
    fn bending_the_elbow_moves_the_hand_but_not_the_head() {
        let a = netai();
        let rest = vec![Quat::IDENTITY; a.bones.len()];
        let g0 = a.globals(&rest, &M4::IDENTITY);
        let mut pose = rest.clone();
        let fore = a.bone_index("forearm_stretch.l").unwrap();
        pose[fore] = Quat::from_axis_angle(v3(0.0, 0.0, 1.0), 1.2);
        let g1 = a.globals(&pose, &M4::IDENTITY);
        let hand = a.bone_index("hand.l").unwrap();
        let head = a.bone_index("head.x").unwrap();
        assert!(g1[hand].translation().sub(g0[hand].translation()).len() > 0.05, "the hand swings");
        assert!(g1[head].translation().sub(g0[head].translation()).len() < 1e-6, "the head stays");
        assert!(g1[fore].translation().sub(g0[fore].translation()).len() < 1e-6, "the elbow stays");
    }

    #[test]
    fn rejects_bad_data() {
        assert!(Asset::from_glb(b"nope").is_err());
        let mut d = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/characters/netai.glb")).unwrap();
        d.truncate(5000);
        assert!(Asset::from_glb(&d).is_err());
    }

    #[test]
    fn rotating_a_bone_turns_it_about_its_head_in_world_space() {
        let a = netai();
        let world = M4::trs(v3(1.0, 2.0, 0.0), Quat::from_axis_angle(v3(0.0, 0.0, 1.0), 0.7), v3(2.0, 2.0, 2.0));
        let mut pose = vec![Quat::IDENTITY; a.bones.len()];
        let fore = a.bone_index("forearm_stretch.l").unwrap();
        let hand = a.bone_index("hand.l").unwrap();
        let g0 = a.globals(&pose, &world);
        let r = Quat::from_axis_angle(v3(0.0, 0.0, 1.0), 0.9);
        rotate_bone(&a, &mut pose, &world, fore, r);
        let g1 = a.globals(&pose, &world);
        let elbow = g0[fore].translation();
        assert!(g1[fore].translation().sub(elbow).len() < 1e-4);
        let expect = elbow.add(r.rotate(g0[hand].translation().sub(elbow)));
        assert!(g1[hand].translation().sub(expect).len() < 1e-3, "{:?} vs {:?}", g1[hand].translation(), expect);
    }

    #[test]
    fn reaching_puts_the_hand_on_the_target_and_keeps_its_orientation() {
        let a = netai();
        let world = M4::IDENTITY;
        let mut pose = vec![Quat::IDENTITY; a.bones.len()];
        let (up, lo, hand) = (a.bone_index("arm_stretch.l").unwrap(), a.bone_index("forearm_stretch.l").unwrap(), a.bone_index("hand.l").unwrap());
        let rig = Rig::new("netai", Arc::new(netai()), world);
        assert_eq!(rig.ik_chain(hand), Some((up, lo)));
        assert_eq!(rig.ik_chain(a.bone_index("head.x").unwrap()), None);
        let g0 = a.globals(&pose, &world);
        let shoulder = g0[up].translation();
        let wrist = g0[hand].translation();
        // A point the arm can reach: pull the wrist halfway toward the shoulder and up a bit.
        let target = shoulder.add(wrist.sub(shoulder).scale(0.6)).add(v3(0.0, -0.03, 0.04));
        reach(&a, &mut pose, &world, up, lo, hand, target);
        let g1 = a.globals(&pose, &world);
        assert!(g1[hand].translation().sub(target).len() < 2e-3, "missed by {}", g1[hand].translation().sub(target).len());
        assert!(g1[up].translation().sub(shoulder).len() < 1e-5, "the shoulder stays");
        let (q0, q1) = (Quat::from_m4(&g0[hand]), Quat::from_m4(&g1[hand]));
        assert!((q0.x * q1.x + q0.y * q1.y + q0.z * q1.z + q0.w * q1.w).abs() > 0.999, "the hand keeps its orientation");
        // Out of reach: the arm points straight at it.
        let far = shoulder.add(v3(0.0, -5.0, 0.0));
        reach(&a, &mut pose, &world, up, lo, hand, far);
        let g2 = a.globals(&pose, &world);
        let dir = g2[hand].translation().sub(shoulder).norm();
        assert!(dir.dot(v3(0.0, -1.0, 0.0)) > 0.99);
    }

    #[test]
    fn taps_pick_bones_and_labels_read_well() {
        let rig = Rig::new("netai", Arc::new(netai()), M4::IDENTITY);
        let a = &rig.asset;
        for t in (0..a.tris.len()).step_by(997) {
            let b = rig.bone_at_triangle(t).unwrap();
            assert!(a.bones[b].posable);
        }
        assert_eq!(bone_label("forearm_stretch.l"), "左前腕");
        assert_eq!(bone_label("head.x"), "頭");
        assert_eq!(bone_label("c_index2.r"), "右人差し指2");
        assert_eq!(bone_label("c_middle1_base.l"), "左中指付け根");
        assert_eq!(bone_label("thumb1.l"), "左親指1");
        let mut r2 = rig.clone();
        assert_eq!(r2, rig);
        let mut p = r2.pose().to_vec();
        p[3] = Quat::from_axis_angle(v3(1.0, 0.0, 0.0), 0.5);
        r2.set_pose(p);
        assert_ne!(r2, rig);
        assert_ne!(r2.skinned().pos, rig.skinned().pos);
    }
}
