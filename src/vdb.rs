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
    /// Values, x-fastest: index = x + nx*(y + ny*z).  NaN/negative → 0.
    pub values: Vec<f32>,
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

fn sanitize(v: f32) -> f32 {
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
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
            sanitize(
                data[(x as usize)
                    + dims.0 as usize * ((y as usize) + dims.1 as usize * (z as usize))],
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
) {
    let slots = slots_of(level);
    for slot in 0..slots {
        let (_, _, _, co) = slot_child_origin(origin, level, slot);
        if child_present(co, dims) {
            if level.log2 == UPPER.log2 {
                write_internal_buffers(w, co, &LOWER, dims, data);
            } else {
                write_leaf_buffers(w, co, dims, data);
            }
        }
    }
}

fn write_grid(w: &mut Writer, grid: &GridData, cell: f32, creator: &str) {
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

    // AffineMap with baked Y-up -> Blender Z-up rotation (see module docs).
    // Storage: [s,0,0,0] [0,0,s,0] [0,-s,0,0] [tx,ty,tz,1] (row-vector * M).
    let s = cell as f64;
    let tx = -0.5 * (nx as f64) * s;
    let ty = 0.5 * (nz as f64) * s;
    let tz = -0.5 * (ny as f64) * s;
    w.str_raw("AffineMap");
    let m: [f64; 16] = [
        s, 0.0, 0.0, 0.0, //
        0.0, 0.0, s, 0.0, //
        0.0, -s, 0.0, 0.0, //
        tx, ty, tz, 1.0,
    ];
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
        write_internal_buffers(w, origin, &UPPER, grid.dims, data);
    }
    let end_pos = w.pos();
    w.patch_i64(offs_pos, grid_pos);
    w.patch_i64(offs_pos + 8, block_pos);
    w.patch_i64(offs_pos + 16, end_pos);
}

/// Write a complete .vdb file with the given grids.  `cell` is the voxel
/// size in world units (uniform scale).
pub fn write_vdb(path: &std::path::Path, grids: &[GridData], cell: f32) -> io::Result<()> {
    write_vdb_with_creator(path, grids, cell, &creator_string())
}

pub fn write_vdb_with_creator(
    path: &std::path::Path,
    grids: &[GridData],
    cell: f32,
    creator: &str,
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
        write_grid(&mut w, grid, cell, creator);
    }
    std::fs::write(path, &w.buf)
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
        };
        let path = std::env::temp_dir().join("spectrum-test-64.vdb");
        write_vdb_with_creator(&path, &[grid], 0.125, "spectrum-gen/1.0").unwrap();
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
        };
        let path = std::env::temp_dir().join("spectrum-test-8.vdb");
        write_vdb_with_creator(&path, &[grid], 1.0, "spectrum-gen/1.0").unwrap();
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
}
