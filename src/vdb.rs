//! Minimal OpenVDB (.vdb) writer: dense, uncompressed `FloatGrid`s.
//!
//! Format implemented here follows `docs/OPENVDB.md` (byte-level spec
//! derived from OpenVDB v12.1.0 sources): file version 224, per-grid
//! `COMPRESS_NONE`, FloatTree 5-4-3 (upper 32³ / lower 16³ / leaf 8³),
//! topology phase separated from buffers phase, per-buffer tag byte 6.
//!
//! The transform bakes the Y-up → Blender Z-up rotation into an
//! `AffineMap` (creator string deliberately does NOT start with
//! "Houdini", which would make Blender rotate a second time), so files
//! import upright in Blender via every path.  In Houdini (Y-up) the
//! grid appears rotated −90° about X; rotate the object to compensate.
//! Index (0,0,0) maps to the domain corner: voxel centers are at
//! `transform(i,j,k)` with the full block extent centred on the origin.

use std::collections::BTreeMap;
use std::io;

/// One dense scalar grid to export.
pub struct GridData {
    pub name: String,
    /// Grid dimensions (nx, ny, nz) in voxels.
    pub dims: (u32, u32, u32),
    /// Values, x-fastest: index = x + nx*(y + ny*z).
    /// Unsigned grids: NaN/negative → 0. Signed grids (velocity
    /// components): negatives are kept as-is.
    pub values: Vec<f32>,
    /// Keep negative values (velocity components). False = legacy
    /// fog-volume behaviour (negatives sanitized to 0).
    pub signed: bool,
    /// Near-empty threshold (issue #20): values below this (unsigned)
    /// or with |v| below this (signed) are written as 0. 0 = legacy.
    pub threshold: f32,
}

const MAGIC: i64 = 0x5644_4220;
const FILE_VERSION: u32 = 224;
const LIB_MAJOR: u32 = 12;
const LIB_MINOR: u32 = 1;
const TAG_NO_MASK_AND_ALL_VALS: u8 = 6;

fn creator_string() -> String {
    format!("spectrum-gen/{}", env!("CARGO_PKG_VERSION"))
}

struct Writer {
    buf: Vec<u8>,
}

impl Writer {
    fn pos(&self) -> i64 {
        self.buf.len() as i64
    }
    fn u8(&mut self, v: u8) {
        self.buf.push(v);
    }
    fn i32(&mut self, v: i32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn i64(&mut self, v: i64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn u64(&mut self, v: u64) {
        self.buf.extend_from_slice(&v.to_le_bytes());
    }
    fn str_raw(&mut self, s: &str) {
        self.u32(s.len() as u32);
        self.buf.extend_from_slice(s.as_bytes());
    }
    fn patch_i64(&mut self, pos: i64, v: i64) {
        let at = pos as usize;
        self.buf[at..at + 8].copy_from_slice(&v.to_le_bytes());
    }
}

enum MetaValue {
    Str(String),
    Bool(bool),
    I64(i64),
    Vec3i(i32, i32, i32),
}

fn write_metamap(w: &mut Writer, entries: &BTreeMap<String, MetaValue>) {
    w.u32(entries.len() as u32);
    for (name, value) in entries {
        w.str_raw(name);
        match value {
            MetaValue::Str(s) => {
                w.str_raw("string");
                w.u32(s.len() as u32);
                w.buf.extend_from_slice(s.as_bytes());
            }
            MetaValue::Bool(b) => {
                w.str_raw("bool");
                w.u32(1);
                w.u8(if *b { 1 } else { 0 });
            }
            MetaValue::I64(v) => {
                w.str_raw("int64");
                w.u32(8);
                w.i64(*v);
            }
            MetaValue::Vec3i(x, y, z) => {
                w.str_raw("vec3i");
                w.u32(12);
                w.i32(*x);
                w.i32(*y);
                w.i32(*z);
            }
        }
    }
}

fn uuid36() -> String {
    // Deterministic-ish unique-enough UUID from time + a counter-free xorshift.
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x2545F4914F6CDD1D);
    let mut s = nanos ^ 0x9E3779B97F4A7C15;
    let mut hex = String::with_capacity(32);
    for _ in 0..32 {
        s ^= s << 13;
        s ^= s >> 7;
        s ^= s << 17;
        hex.push_str(&format!("{:X}", (s >> 60) & 0xF));
    }
    format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    )
}

fn sanitize_value(v: f32, signed: bool, threshold: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    if signed {
        if v.abs() >= threshold { v } else { 0.0 }
    } else if v > 0.0 && v >= threshold {
        v
    } else {
        0.0
    }
}

fn leaf_mask(origin: (i32, i32, i32), dims: (u32, u32, u32)) -> [u64; 8] {
    let (nx, ny, nz) = (dims.0 as i32, dims.1 as i32, dims.2 as i32);
    let mut words = [0u64; 8];
    for vx in 0..8i32 {
        for vy in 0..8i32 {
            for vz in 0..8i32 {
                let (x, y, z) = (origin.0 + vx, origin.1 + vy, origin.2 + vz);
                if x >= 0 && y >= 0 && z >= 0 && x < nx && y < ny && z < nz {
                    let n = ((vx << 6) | (vy << 3) | vz) as usize;
                    words[n >> 6] |= 1u64 << (n & 63);
                }
            }
        }
    }
    words
}

fn write_leaf_topology(w: &mut Writer, origin: (i32, i32, i32), dims: (u32, u32, u32)) {
    for word in leaf_mask(origin, dims) {
        w.u64(word);
    }
}

fn write_leaf_buffers(
    w: &mut Writer,
    origin: (i32, i32, i32),
    dims: (u32, u32, u32),
    data: &[f32],
    signed: bool,
    threshold: f32,
) {
    for word in leaf_mask(origin, dims) {
        w.u64(word);
    }
    w.u8(TAG_NO_MASK_AND_ALL_VALS);
    let (nx, ny, nz) = (dims.0 as i32, dims.1 as i32, dims.2 as i32);
    for n in 0..512usize {
        let vx = (n >> 6) as i32;
        let vy = ((n >> 3) & 7) as i32;
        let vz = (n & 7) as i32;
        let (x, y, z) = (origin.0 + vx, origin.1 + vy, origin.2 + vz);
        let v = if x >= 0 && y >= 0 && z >= 0 && x < nx && y < ny && z < nz {
            sanitize_value(
                data[(x as usize)
                    + dims.0 as usize * ((y as usize) + dims.1 as usize * (z as usize))],
                signed,
                threshold,
            )
        } else {
            0.0
        };
        w.f32(v);
    }
}

/// One internal node level. `log2` is the node Log2Dim (5 upper, 4 lower);
/// children per axis = 1<<log2, child span in voxels = 4096/128 resp.
struct Level {
    log2: u32,
    child_span: i32,
}

const UPPER: Level = Level {
    log2: 5,
    child_span: 128,
};
const LOWER: Level = Level {
    log2: 4,
    child_span: 8,
};

fn slots_of(level: &Level) -> usize {
    1usize << (3 * level.log2)
}

fn child_present(origin: (i32, i32, i32), dims: (u32, u32, u32)) -> bool {
    // Child block [origin, origin+span) intersects [0, dims)?
    origin.0 < dims.0 as i32 && origin.1 < dims.1 as i32 && origin.2 < dims.2 as i32
}

fn slot_child_origin(
    origin: (i32, i32, i32),
    level: &Level,
    slot: usize,
) -> (usize, usize, usize, (i32, i32, i32)) {
    let mask = ((1u32 << level.log2) - 1) as usize;
    let cz = slot & mask;
    let cy = (slot >> level.log2) & mask;
    let cx = (slot >> (2 * level.log2)) & mask;
    (
        cx,
        cy,
        cz,
        (
            origin.0 + (cx as i32) * level.child_span,
            origin.1 + (cy as i32) * level.child_span,
            origin.2 + (cz as i32) * level.child_span,
        ),
    )
}

fn write_internal_topology(
    w: &mut Writer,
    origin: (i32, i32, i32),
    level: &Level,
    dims: (u32, u32, u32),
    data: &[f32],
) {
    let _ = data;
    let slots = slots_of(level);
    // child mask
    let mut words = vec![0u64; slots / 64];
    for slot in 0..slots {
        let (_, _, _, co) = slot_child_origin(origin, level, slot);
        if child_present(co, dims) {
            words[slot >> 6] |= 1u64 << (slot & 63);
        }
    }
    for word in &words {
        w.u64(*word);
    }
    // value mask: all zero (no active tiles in this writer)
    for _ in 0..slots / 64 {
        w.u64(0);
    }
    w.u8(TAG_NO_MASK_AND_ALL_VALS);
    for _ in 0..slots {
        w.f32(0.0);
    }
    // children in ascending slot order
    for slot in 0..slots {
        let (_, _, _, co) = slot_child_origin(origin, level, slot);
        if child_present(co, dims) {
            if level.log2 == UPPER.log2 {
                write_internal_topology(w, co, &LOWER, dims, data);
            } else {
                write_leaf_topology(w, co, dims);
            }
        }
    }
}

fn write_internal_buffers(
    w: &mut Writer,
    origin: (i32, i32, i32),
    level: &Level,
    dims: (u32, u32, u32),
    data: &[f32],
    signed: bool,
    threshold: f32,
) {
    let slots = slots_of(level);
    for slot in 0..slots {
        let (_, _, _, co) = slot_child_origin(origin, level, slot);
        if child_present(co, dims) {
            if level.log2 == UPPER.log2 {
                write_internal_buffers(w, co, &LOWER, dims, data, signed, threshold);
            } else {
                write_leaf_buffers(w, co, dims, data, signed, threshold);
            }
        }
    }
}

fn write_grid(w: &mut Writer, grid: &GridData, cell: f32, creator: &str, y_up: bool) {
    let (nx, ny, nz) = grid.dims;
    let data = &grid.values;
    debug_assert_eq!(data.len(), (nx * ny * nz) as usize);

    w.str_raw(&grid.name);
    w.str_raw("Tree_float_5_4_3");
    w.str_raw("");
    let offs_pos = w.pos();
    w.i64(0);
    w.i64(0);
    w.i64(0);
    let grid_pos = w.pos();
    w.u32(0); // COMPRESS_NONE

    let mut meta: BTreeMap<String, MetaValue> = BTreeMap::new();
    meta.insert("class".into(), MetaValue::Str("fog volume".into()));
    meta.insert("creator".into(), MetaValue::Str(creator.to_string()));
    meta.insert(
        "file_bbox_max".into(),
        MetaValue::Vec3i(nx as i32 - 1, ny as i32 - 1, nz as i32 - 1),
    );
    meta.insert("file_bbox_min".into(), MetaValue::Vec3i(0, 0, 0));
    meta.insert("file_compression".into(), MetaValue::Str("none".into()));
    meta.insert(
        "file_voxel_count".into(),
        MetaValue::I64((nx as i64) * (ny as i64) * (nz as i64)),
    );
    meta.insert("is_local_space".into(), MetaValue::Bool(false));
    meta.insert("is_saved_as_half_float".into(), MetaValue::Bool(false));
    meta.insert("name".into(), MetaValue::Str(grid.name.clone()));
    meta.insert("vector_type".into(), MetaValue::Str("invariant".into()));
    write_metamap(w, &meta);

    // AffineMap transform (issue #20 axis presets; row-vector * M):
    // Blender Z-up (default): [s,0,0,0] [0,0,s,0] [0,-s,0,0] [tx,ty,tz,1]
    // — sim (x,y,z) index maps to file (x, -z, y), i.e. file.y = -sim.z,
    // file.z = sim.y, block centred on the origin.
    // Y-up: identity rotation, same centring (Houdini/Maya convention).
    let s = cell as f64;
    let m: [f64; 16] = if y_up {
        [
            s,
            0.0,
            0.0,
            0.0, //
            0.0,
            s,
            0.0,
            0.0, //
            0.0,
            0.0,
            s,
            0.0, //
            -0.5 * (nx as f64) * s,
            -0.5 * (ny as f64) * s,
            -0.5 * (nz as f64) * s,
            1.0,
        ]
    } else {
        let tx = -0.5 * (nx as f64) * s;
        let ty = 0.5 * (nz as f64) * s;
        let tz = -0.5 * (ny as f64) * s;
        [
            s, 0.0, 0.0, 0.0, //
            0.0, 0.0, s, 0.0, //
            0.0, -s, 0.0, 0.0, //
            tx, ty, tz, 1.0,
        ]
    };
    w.str_raw("AffineMap");
    for v in m {
        w.f64(v);
    }

    // Upper origins: 4096-aligned blocks covering the domain.
    let mut uppers: Vec<(i32, i32, i32)> = Vec::new();
    let mut ox = 0i32;
    while (ox as u32) < nx {
        let mut oy = 0i32;
        while (oy as u32) < ny {
            let mut oz = 0i32;
            while (oz as u32) < nz {
                uppers.push((ox, oy, oz));
                oz += 4096;
            }
            oy += 4096;
        }
        ox += 4096;
    }
    // std::map<Coord> order is lexicographic (x, then y, then z) — the
    // triple loop above already emits in that order.

    // Topology phase.
    w.i32(1); // bufferCount
    w.f32(0.0); // background
    w.u32(0); // root tiles
    w.u32(uppers.len() as u32); // root children
    for &origin in &uppers {
        w.i32(origin.0);
        w.i32(origin.1);
        w.i32(origin.2);
        write_internal_topology(w, origin, &UPPER, grid.dims, data);
    }

    let block_pos = w.pos();
    for &origin in &uppers {
        write_internal_buffers(
            w,
            origin,
            &UPPER,
            grid.dims,
            data,
            grid.signed,
            grid.threshold,
        );
    }
    let end_pos = w.pos();
    w.patch_i64(offs_pos, grid_pos);
    w.patch_i64(offs_pos + 8, block_pos);
    w.patch_i64(offs_pos + 16, end_pos);
}

/// Write a complete .vdb file with the given grids.  `cell` is the voxel
/// size in world units (uniform scale, already unit-scaled by caller).
/// `y_up = false` bakes the Y-up → Blender Z-up rotation (default);
/// `true` writes the identity-rotation Y-up transform (issue #20).
pub fn write_vdb_axis(
    path: &std::path::Path,
    grids: &[GridData],
    cell: f32,
    y_up: bool,
) -> io::Result<()> {
    write_vdb_with_creator_axis(path, grids, cell, &creator_string(), y_up)
}

pub fn write_vdb_with_creator_axis(
    path: &std::path::Path,
    grids: &[GridData],
    cell: f32,
    creator: &str,
    y_up: bool,
) -> io::Result<()> {
    let mut w = Writer {
        buf: Vec::with_capacity(1 << 20),
    };
    w.i64(MAGIC);
    w.u32(FILE_VERSION);
    w.u32(LIB_MAJOR);
    w.u32(LIB_MINOR);
    w.u8(1); // has grid offsets
    w.buf.extend_from_slice(uuid36().as_bytes());

    let mut file_meta: BTreeMap<String, MetaValue> = BTreeMap::new();
    file_meta.insert("creator".into(), MetaValue::Str(creator.to_string()));
    write_metamap(&mut w, &file_meta);

    w.i32(grids.len() as i32);
    for grid in grids {
        write_grid(&mut w, grid, cell, creator, y_up);
    }
    std::fs::write(path, &w.buf)
}

// ---- reader (issue #20 phase 2) ----

/// Parsed contents of a Spectrum-written `.vdb` file.
pub struct VdbFile {
    pub grids: Vec<GridData>,
    /// True when the grid transform is the identity-rotation Y-up
    /// preset (Houdini/Maya); false = Blender Z-up baked rotation.
    pub y_up: bool,
    /// Voxel size in file units (unit scale already baked in).
    pub cell: f32,
}

struct Reader<'a> {
    buf: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(buf: &'a [u8]) -> Self {
        Self { buf, pos: 0 }
    }
    fn at(buf: &'a [u8], pos: usize) -> Result<Self, String> {
        if pos > buf.len() {
            return Err(format!(
                "truncated VDB: offset {pos} is past end of file ({} bytes)",
                buf.len()
            ));
        }
        Ok(Self { buf, pos })
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.pos.saturating_add(n) > self.buf.len() {
            return Err(format!(
                "truncated VDB: need {n} bytes at offset {}, file is {} bytes",
                self.pos,
                self.buf.len()
            ));
        }
        let s = &self.buf[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.bytes(1)?[0])
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(i32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> Result<i64, String> {
        Ok(i64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.bytes(4)?.try_into().unwrap()))
    }
    fn f64(&mut self) -> Result<f64, String> {
        Ok(f64::from_le_bytes(self.bytes(8)?.try_into().unwrap()))
    }
    fn str_raw(&mut self) -> Result<String, String> {
        let n = self.u32()? as usize;
        if n > (1 << 20) {
            return Err(format!("corrupt VDB: unreasonable string length {n}"));
        }
        let b = self.bytes(n)?;
        String::from_utf8(b.to_vec()).map_err(|_| "corrupt VDB: string is not UTF-8".to_string())
    }
}

/// Skip/read a MetaMap: u32 count, then per entry name/type/len/bytes.
fn read_metamap(r: &mut Reader) -> Result<Vec<(String, String, Vec<u8>)>, String> {
    let count = r.u32()? as usize;
    if count > 4096 {
        return Err(format!("corrupt VDB: unreasonable metadata count {count}"));
    }
    let mut out = Vec::with_capacity(count);
    for _ in 0..count {
        let name = r.str_raw()?;
        let ty = r.str_raw()?;
        let len = r.u32()? as usize;
        let val = r.bytes(len)?.to_vec();
        out.push((name, ty, val));
    }
    Ok(out)
}

fn vec3i_from_bytes(v: &[u8]) -> Option<(i32, i32, i32)> {
    if v.len() != 12 {
        return None;
    }
    Some((
        i32::from_le_bytes(v[0..4].try_into().unwrap()),
        i32::from_le_bytes(v[4..8].try_into().unwrap()),
        i32::from_le_bytes(v[8..12].try_into().unwrap()),
    ))
}

fn read_leaf_buffers(
    r: &mut Reader,
    origin: (i32, i32, i32),
    dims: (u32, u32, u32),
    values: &mut [f32],
) -> Result<(), String> {
    // Leaf buffer layout: 8x u64 value mask, tag byte, 512 f32 (z-fastest).
    let _mask = r.bytes(64)?;
    let tag = r.u8()?;
    if tag != TAG_NO_MASK_AND_ALL_VALS {
        return Err(format!(
            "unsupported VDB leaf buffer encoding tag {tag} (expected {TAG_NO_MASK_AND_ALL_VALS}; only uncompressed Spectrum VDBs are supported)"
        ));
    }
    let (nx, ny, nz) = (dims.0 as i32, dims.1 as i32, dims.2 as i32);
    for n in 0..512usize {
        let v = r.f32()?;
        let vx = (n >> 6) as i32;
        let vy = ((n >> 3) & 7) as i32;
        let vz = (n & 7) as i32;
        let (x, y, z) = (origin.0 + vx, origin.1 + vy, origin.2 + vz);
        if x >= 0 && y >= 0 && z >= 0 && x < nx && y < ny && z < nz {
            values[(x as usize)
                + dims.0 as usize * ((y as usize) + dims.1 as usize * (z as usize))] = v;
        }
    }
    Ok(())
}

fn read_internal_buffers(
    r: &mut Reader,
    origin: (i32, i32, i32),
    level: &Level,
    dims: (u32, u32, u32),
    values: &mut [f32],
) -> Result<(), String> {
    let slots = slots_of(level);
    for slot in 0..slots {
        let (_, _, _, co) = slot_child_origin(origin, level, slot);
        if child_present(co, dims) {
            if level.log2 == UPPER.log2 {
                read_internal_buffers(r, co, &LOWER, dims, values)?;
            } else {
                read_leaf_buffers(r, co, dims, values)?;
            }
        }
    }
    Ok(())
}

/// Parse one Spectrum-written uncompressed `FloatGrid` from a byte slice.
/// Only our own writer's layout is supported (dense, `COMPRESS_NONE`,
/// `Tree_float_5_4_3`, origin-aligned bbox, AffineMap axis presets).
pub fn parse_vdb(buf: &[u8]) -> Result<VdbFile, String> {
    let mut r = Reader::new(buf);
    let magic = r.i64()?;
    if magic != MAGIC {
        return Err(format!(
            "not a Spectrum/OpenVDB file (magic {magic:#x}, expected {MAGIC:#x})"
        ));
    }
    let version = r.u32()?;
    if version != FILE_VERSION {
        return Err(format!(
            "unsupported VDB file version {version} (expected {FILE_VERSION})"
        ));
    }
    let _lib_major = r.u32()?;
    let _lib_minor = r.u32()?;
    let has_offsets = r.u8()?;
    if has_offsets == 0 {
        return Err("VDB file has no grid offset table; cannot locate grids".into());
    }
    let _uuid = r.bytes(36)?;
    let _file_meta = read_metamap(&mut r)?;
    let grid_count = r.i32()?;
    if !(0..=64).contains(&grid_count) {
        return Err(format!("corrupt VDB: unreasonable grid count {grid_count}"));
    }

    let mut grids = Vec::with_capacity(grid_count as usize);
    let mut detected_y_up: Option<bool> = None;
    let mut detected_cell: Option<f32> = None;

    for gi in 0..grid_count {
        let name = r.str_raw()?;
        let tree_type = r.str_raw()?;
        let _instance_parent = r.str_raw()?;
        let grid_pos = r.i64()?;
        let block_pos = r.i64()?;
        let end_pos = r.i64()?;
        if !tree_type.contains("Tree_float_5_4_3") {
            return Err(format!(
                "grid '{name}': unsupported tree type '{tree_type}' (expected Tree_float_5_4_3)"
            ));
        }
        if grid_pos < 0 || block_pos < grid_pos || end_pos < block_pos {
            return Err(format!("grid '{name}': corrupt stream offsets"));
        }
        if end_pos as usize > buf.len() {
            return Err(format!(
                "grid '{name}': truncated (end offset {end_pos} past file size {})",
                buf.len()
            ));
        }

        // --- grid header at gridPos: compression, metadata, transform ---
        let mut gr = Reader::at(buf, grid_pos as usize)?;
        let compression = gr.u32()?;
        if compression != 0 {
            return Err(format!(
                "grid '{name}': compressed VDB buffers (algorithm {compression}) are not supported; only uncompressed COMPRESS_NONE (0) Spectrum output can be imported"
            ));
        }
        let meta = read_metamap(&mut gr)?;
        let mut bbox_max: Option<(i32, i32, i32)> = None;
        let mut bbox_min: Option<(i32, i32, i32)> = None;
        for (k, _ty, v) in &meta {
            if k == "file_bbox_max" {
                bbox_max = vec3i_from_bytes(v);
            } else if k == "file_bbox_min" {
                bbox_min = vec3i_from_bytes(v);
            }
        }
        let max = bbox_max.ok_or_else(|| {
            format!("grid '{name}': missing file_bbox_max metadata; not a dense Spectrum VDB")
        })?;
        let min = bbox_min.unwrap_or((0, 0, 0));
        if min != (0, 0, 0) {
            return Err(format!(
                "grid '{name}': only origin-aligned dense grids are supported (file_bbox_min is {min:?})"
            ));
        }
        if max.0 < 1 || max.1 < 1 || max.2 < 1 || max.0 > 1023 || max.1 > 1023 || max.2 > 1023 {
            return Err(format!("grid '{name}': invalid bbox max {max:?}"));
        }
        let dims = ((max.0 + 1) as u32, (max.1 + 1) as u32, (max.2 + 1) as u32);

        let map_type = gr.str_raw()?;
        if map_type != "AffineMap" {
            return Err(format!(
                "grid '{name}': unsupported grid transform '{map_type}' (expected AffineMap)"
            ));
        }
        let mut m = [0.0f64; 16];
        for v in &mut m {
            *v = gr.f64()?;
        }
        let s = m[0];
        if !s.is_finite() || s <= 0.0 {
            return Err(format!("grid '{name}': invalid AffineMap scale {}", m[0]));
        }
        let tol = 1e-6 * s.max(1.0);
        let close = |a: f64, b: f64| (a - b).abs() <= tol;
        let zero = |i: usize| m[i].abs() <= tol;
        let is_y_up = close(m[0], s)
            && close(m[5], s)
            && close(m[10], s)
            && zero(1)
            && zero(2)
            && zero(4)
            && zero(6)
            && zero(8)
            && zero(9)
            && zero(11)
            && close(m[15], 1.0);
        let is_blender = close(m[0], s)
            && close(m[6], s)
            && close(m[9], -s)
            && zero(1)
            && zero(2)
            && zero(4)
            && zero(5)
            && zero(7)
            && zero(8)
            && zero(10)
            && zero(11)
            && close(m[15], 1.0);
        let y_up = if is_y_up {
            true
        } else if is_blender {
            false
        } else {
            return Err(format!(
                "grid '{name}': unsupported AffineMap (expected Spectrum's Blender Z-up or Y-up axis preset)"
            ));
        };
        if let Some(prev) = detected_y_up
            && prev != y_up
        {
            return Err("VDB mixes axis conventions across grids".into());
        }
        detected_y_up = Some(y_up);
        detected_cell = Some(s as f32);

        // --- dense leaf buffers at blockPos..endPos ---
        let count = (dims.0 as usize)
            .checked_mul(dims.1 as usize)
            .and_then(|v| v.checked_mul(dims.2 as usize))
            .ok_or_else(|| format!("grid '{name}': dimension overflow"))?;
        if count > 512 * 512 * 512 {
            return Err(format!("grid '{name}': grid too large to import"));
        }
        let mut values = vec![0.0f32; count];
        let mut br = Reader::at(buf, block_pos as usize)?;
        // Same upper-origin ordering as the writer (lexicographic, 4096-aligned).
        let mut uppers: Vec<(i32, i32, i32)> = Vec::new();
        let mut ox = 0i32;
        while (ox as u32) < dims.0 {
            let mut oy = 0i32;
            while (oy as u32) < dims.1 {
                let mut oz = 0i32;
                while (oz as u32) < dims.2 {
                    uppers.push((ox, oy, oz));
                    oz += 4096;
                }
                oy += 4096;
            }
            ox += 4096;
        }
        for &origin in &uppers {
            read_internal_buffers(&mut br, origin, &UPPER, dims, &mut values)?;
        }
        if br.pos as i64 != end_pos {
            return Err(format!(
                "grid '{name}': block section ended at byte {} but descriptor says {end_pos}",
                br.pos
            ));
        }
        let _ = gi;
        grids.push(GridData {
            name: name.clone(),
            dims,
            values,
            signed: name.starts_with("velocity"),
            threshold: 0.0,
        });
        // The writer inlines each grid's data between its descriptor and
        // the next grid's descriptor: continue the stream at end_pos.
        r.pos = end_pos as usize;
    }

    Ok(VdbFile {
        grids,
        y_up: detected_y_up.unwrap_or(true),
        cell: detected_cell.unwrap_or(1.0),
    })
}

/// Read and parse a `.vdb` file written by Spectrum.
pub fn read_vdb(path: &std::path::Path) -> Result<VdbFile, String> {
    let buf =
        std::fs::read(path).map_err(|e| format!("cannot read VDB '{}': {e}", path.display()))?;
    parse_vdb(&buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_i64(buf: &[u8], at: usize) -> i64 {
        i64::from_le_bytes(buf[at..at + 8].try_into().unwrap())
    }

    #[test]
    fn dense_64_cubed_matches_spec_layout() {
        // Spec §10 worked example: 64^3 all-active, AffineMap variant.
        let n = 64usize;
        let grid = GridData {
            name: "density".into(),
            dims: (64, 64, 64),
            values: vec![1.0; n * n * n],
            signed: false,
            threshold: 0.0,
        };
        let path = std::env::temp_dir().join("spectrum-test-64.vdb");
        write_vdb_with_creator_axis(&path, &[grid], 0.125, "spectrum-gen/1.0", false).unwrap();
        let buf = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);

        assert_eq!(&buf[0..8], &[0x20, 0x42, 0x44, 0x56, 0, 0, 0, 0], "magic");
        assert_eq!(u32::from_le_bytes(buf[8..12].try_into().unwrap()), 224);
        assert_eq!(
            buf.len(),
            1_272_014,
            "total size (Affine variant, spec §10)"
        );

        // Stream positions are written right after descriptor header:
        // header 57 + filemeta (creator entry) + gridcount 4 + desc header.
        // Find them via the known offsets from the spec worked example:
        // gridPos=165 is for UniformScaleTranslateMap metadata sizing —
        // with our metadata set it must still be 165 (same entries), and
        // blockPos/endPos shift by the transform size delta (-30).
        let offs = 141usize;
        assert_eq!(read_i64(&buf, offs), 165, "gridPos");
        assert_eq!(read_i64(&buf, offs + 8), 190_158, "blockPos");
        assert_eq!(read_i64(&buf, offs + 16), 1_272_014, "endPos == EOF");

        // Compression u32 at gridPos must be 0 (COMPRESS_NONE).
        assert_eq!(u32::from_le_bytes(buf[165..169].try_into().unwrap()), 0);
        // First leaf buffer mask at blockPos: tag byte 6 after 64 mask bytes,
        // then voxel values (1.0f32).
        assert_eq!(buf[190_158 + 64], TAG_NO_MASK_AND_ALL_VALS);
        assert_eq!(
            f32::from_le_bytes(buf[190_158 + 65..190_158 + 69].try_into().unwrap()),
            1.0
        );
    }

    #[test]
    fn small_grid_offsets_are_consistent() {
        let grid = GridData {
            name: "density".into(),
            dims: (8, 8, 8),
            values: (0..512).map(|i| i as f32 * 0.01).collect(),
            signed: false,
            threshold: 0.0,
        };
        let path = std::env::temp_dir().join("spectrum-test-8.vdb");
        write_vdb_with_creator_axis(&path, &[grid], 1.0, "spectrum-gen/1.0", false).unwrap();
        let buf = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        // header 57 + filemeta 45 + count 4 + desc 35 = 141 offsets start
        let offs = 141usize;
        let grid_pos = read_i64(&buf, offs);
        let block_pos = read_i64(&buf, offs + 8);
        let end_pos = read_i64(&buf, offs + 16);
        assert_eq!(end_pos as usize, buf.len());
        assert!(grid_pos < block_pos && block_pos < end_pos);
        // leaf values present near the end: last voxel value written is
        // voxel (7,7,7) = 511 * 0.01 (index order z-fastest within leaf:
        // slot 511 = (7,7,7)).
        let last = f32::from_le_bytes(buf[buf.len() - 4..].try_into().unwrap());
        assert!((last - 5.11).abs() < 1e-5, "last voxel {last}");
    }

    fn affine_map(buf: &[u8]) -> [f64; 16] {
        // str_raw writes u32 len + "AffineMap"; 16 f64s follow.
        let at = buf
            .windows(9)
            .position(|w| w == b"AffineMap")
            .expect("AffineMap present");
        let start = at + 9;
        let mut m = [0.0f64; 16];
        for (i, v) in m.iter_mut().enumerate() {
            *v = f64::from_le_bytes(buf[start + i * 8..start + i * 8 + 8].try_into().unwrap());
        }
        m
    }

    #[test]
    fn sanitize_signed_and_threshold() {
        // Unsigned legacy: negatives die, positives keep.
        assert_eq!(sanitize_value(-2.0, false, 0.0), 0.0);
        assert_eq!(sanitize_value(2.0, false, 0.0), 2.0);
        // Signed (velocity): negatives and sign survive.
        assert_eq!(sanitize_value(-2.0, true, 0.0), -2.0);
        assert_eq!(sanitize_value(2.0, true, 0.0), 2.0);
        // Threshold culls near-empty values on both kinds.
        assert_eq!(sanitize_value(0.05, false, 0.1), 0.0);
        assert_eq!(sanitize_value(0.5, false, 0.1), 0.5);
        assert_eq!(sanitize_value(-0.05, true, 0.1), 0.0);
        assert_eq!(sanitize_value(-0.5, true, 0.1), -0.5);
        // Non-finite always dies.
        assert_eq!(sanitize_value(f32::NAN, true, 0.0), 0.0);
        assert_eq!(sanitize_value(f32::INFINITY, false, 0.0), 0.0);
    }

    #[test]
    fn axis_presets_write_expected_affine_maps() {
        let grid = GridData {
            name: "density".into(),
            dims: (8, 8, 8),
            values: vec![1.0; 512],
            signed: false,
            threshold: 0.0,
        };
        let path = std::env::temp_dir().join("spectrum-test-axis.vdb");
        // Blender Z-up (default): rows [s,0,0,0][0,0,s,0][0,-s,0,0][t..1]
        write_vdb_with_creator_axis(&path, &[grid], 0.5, "spectrum-gen/1.0", false).unwrap();
        let buf = std::fs::read(&path).unwrap();
        let m = affine_map(&buf);
        assert_eq!(m[0], 0.5);
        assert_eq!((m[5], m[6]), (0.0, 0.5), "j index -> file z");
        assert_eq!((m[9], m[10]), (-0.5, 0.0), "k index -> file -y");
        assert_eq!((m[12], m[13], m[14]), (-2.0, 2.0, -2.0), "centred");
        // Y-up: identity rotation, same centring.
        write_vdb_with_creator_axis(&path, &[grid_values_grid()], 0.5, "spectrum-gen/1.0", true)
            .unwrap();
        let buf = std::fs::read(&path).unwrap();
        let m = affine_map(&buf);
        assert_eq!((m[0], m[5], m[10]), (0.5, 0.5, 0.5));
        assert_eq!(
            (m[1], m[2], m[4], m[6], m[8], m[9]),
            (0.0, 0.0, 0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!((m[12], m[13], m[14]), (-2.0, -2.0, -2.0), "centred");
        let _ = std::fs::remove_file(&path);
    }

    fn grid_values_grid() -> GridData {
        GridData {
            name: "density".into(),
            dims: (8, 8, 8),
            values: vec![1.0; 512],
            signed: false,
            threshold: 0.0,
        }
    }

    #[test]
    fn signed_velocity_and_threshold_reach_leaf_bytes() {
        // Last voxel written is (7,7,7). Signed grid keeps its negative
        // value; a threshold above its magnitude zeroes it.
        let mut values = vec![0.0f32; 512];
        values[511] = -3.25;
        let signed_grid = GridData {
            name: "velocity_y".into(),
            dims: (8, 8, 8),
            values: values.clone(),
            signed: true,
            threshold: 0.0,
        };
        let path = std::env::temp_dir().join("spectrum-test-signed.vdb");
        write_vdb_with_creator_axis(&path, &[signed_grid], 1.0, "spectrum-gen/1.0", false).unwrap();
        let buf = std::fs::read(&path).unwrap();
        let last = f32::from_le_bytes(buf[buf.len() - 4..].try_into().unwrap());
        assert_eq!(last, -3.25, "negative velocity survives");

        let culled_grid = GridData {
            name: "velocity_y".into(),
            dims: (8, 8, 8),
            values,
            signed: true,
            threshold: 4.0,
        };
        write_vdb_with_creator_axis(&path, &[culled_grid], 1.0, "spectrum-gen/1.0", false).unwrap();
        let buf = std::fs::read(&path).unwrap();
        let last = f32::from_le_bytes(buf[buf.len() - 4..].try_into().unwrap());
        assert_eq!(last, 0.0, "below-threshold velocity culled");
        let _ = std::fs::remove_file(&path);
    }

    fn sample_grid(name: &str, dims: (u32, u32, u32), signed: bool) -> GridData {
        let n = (dims.0 * dims.1 * dims.2) as usize;
        let values = (0..n)
            .map(|i| {
                let base = ((i * 37 + 11) % 101) as f32 * 0.01;
                if signed { base - 0.5 } else { base }
            })
            .collect();
        GridData {
            name: name.into(),
            dims,
            values,
            signed,
            threshold: 0.0,
        }
    }

    #[test]
    fn reader_roundtrips_dense_nonmultiple_grid_across_axis_presets() {
        // Non-multiple-of-8 dims exercise partial leaves; signed velocity
        // keeps negatives; multi-grid descriptor chain is parsed.
        let dims = (10, 9, 8);
        let grids = vec![
            sample_grid("smoke", dims, false),
            sample_grid("fuel", dims, false),
            sample_grid("velocity_x", dims, true),
        ];
        for y_up in [false, true] {
            let path = std::env::temp_dir().join(format!("spectrum-test-rt-{y_up}.vdb"));
            write_vdb_with_creator_axis(&path, &grids, 0.25, "spectrum-gen/test", y_up).unwrap();
            let parsed = read_vdb(&path).unwrap();
            let _ = std::fs::remove_file(&path);
            assert_eq!(parsed.y_up, y_up);
            assert!((parsed.cell - 0.25).abs() < 1e-6);
            assert_eq!(parsed.grids.len(), 3);
            for (src, dst) in grids.iter().zip(parsed.grids.iter()) {
                assert_eq!(dst.name, src.name);
                assert_eq!(dst.dims, src.dims);
                assert_eq!(dst.signed, src.signed);
                assert_eq!(dst.values.len(), src.values.len());
                for (i, (a, b)) in src.values.iter().zip(dst.values.iter()).enumerate() {
                    // Writer sanitizes unsigned negatives/NaN to 0; our
                    // samples are positive for unsigned grids so values
                    // round-trip bit-for-bit.
                    assert_eq!(a.to_bits(), b.to_bits(), "voxel {i} of {}", src.name);
                }
            }
        }
    }

    #[test]
    fn reader_roundtrips_64_cubed_full_grid() {
        let dims = (64, 64, 64);
        let grid = sample_grid("density", dims, false);
        let path = std::env::temp_dir().join("spectrum-test-rt-64.vdb");
        write_vdb_with_creator_axis(
            &path,
            &[grid_grid(&grid)],
            0.125,
            "spectrum-gen/test",
            false,
        )
        .unwrap();
        let parsed = read_vdb(&path).unwrap();
        let _ = std::fs::remove_file(&path);
        assert_eq!(parsed.grids.len(), 1);
        assert_eq!(parsed.grids[0].values, grid.values);
    }

    fn grid_grid(g: &GridData) -> GridData {
        GridData {
            name: g.name.clone(),
            dims: g.dims,
            values: g.values.clone(),
            signed: g.signed,
            threshold: g.threshold,
        }
    }

    #[test]
    fn reader_reports_clean_errors_for_corrupt_or_unsupported_files() {
        let dims = (8, 8, 8);
        let path = std::env::temp_dir().join("spectrum-test-err.vdb");
        write_vdb_with_creator_axis(
            &path,
            &[sample_grid("smoke", dims, false)],
            1.0,
            "spectrum-gen/test",
            false,
        )
        .unwrap();
        let buf = std::fs::read(&path).unwrap();
        let _ = std::fs::remove_file(&path);

        // Bad magic.
        let mut bad = buf.clone();
        bad[0] ^= 0xff;
        let e = parse_vdb(&bad).err().expect("bad magic rejected");
        assert!(e.contains("magic"), "{e}");
        // Truncated tail.
        let e = parse_vdb(&buf[..buf.len() - 13])
            .err()
            .expect("truncated rejected");
        assert!(
            e.contains("truncated") || e.contains("block section"),
            "{e}"
        );
        // Compressed grid buffer (algorithm id at gridPos): locate the
        // grid descriptor dynamically (file-meta size depends on creator).
        let mut dr = Reader::new(&buf);
        let _ = dr.i64().unwrap();
        let _ = (dr.u32(), dr.u32(), dr.u32(), dr.u8());
        let _ = dr.bytes(36).unwrap();
        let _ = read_metamap(&mut dr).unwrap();
        let _ = dr.i32().unwrap();
        let _ = (dr.str_raw(), dr.str_raw(), dr.str_raw());
        let grid_pos = dr.i64().unwrap() as usize;
        let mut comp = buf.clone();
        comp[grid_pos..grid_pos + 4].copy_from_slice(&5u32.to_le_bytes());
        let e = parse_vdb(&comp).err().expect("compressed rejected");
        assert!(
            e.contains("compressed") && e.contains("COMPRESS_NONE"),
            "{e}"
        );
        // Empty slice.
        assert!(parse_vdb(&[]).is_err());
    }
}
