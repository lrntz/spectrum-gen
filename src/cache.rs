//! Simulation snapshot cache (issue #23 phase 1) and shared raw-field
//! snapshot format.
//!
//! A snapshot stores the full simulation state needed to resume or
//! re-render a frame exactly: velocity (4 half-float channels; w keeps
//! the stored |curl| magnitude), scalars (smoke/fuel/temperature),
//! pressure x, and the deterministic clocks (`sim_frame`, `sim_time`,
//! render `frame_index`).  Values are stored as the raw half-float
//! texel bits read from the GPU fields (little-endian u16) with no
//! conversion, so save -> load is bit-exact.
//!
//! Cache directory layout:
//!   manifest.json          (JSON manifest: grid/fps/seed + frame list)
//!   frame_%04d.spcsnap     (one FrameSnapshot per recorded frame)
//!
//! Field payload sizes per texel: velocity 4x u16, scalars 3x u16
//! (smoke, fuel, temperature; alpha is always zero in the sim),
//! pressure 1x u16 (only x is used).  All in dense x-fastest order
//! (index = x + nx*(y + ny*z)).
//!
//! Format version 2 (issue #25) appends the colored-smoke tint field
//! (4x u16 per texel) after pressure. Version 1 files (no tint) load
//! with an empty tint; colorless snapshots keep writing version 1,
//! so caches recorded before colored smoke existed stay byte-identical.

use crate::engine::{Engine, decode_f16};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const SNAPSHOT_MAGIC: &[u8; 8] = b"SPCSNAP1";
pub const SNAPSHOT_VERSION: u32 = 1;
pub const CACHE_FORMAT: &str = "spectrum-snapshot-cache";
pub const CACHE_VERSION: u32 = 1;
/// Default disk cap for recorded caches (MiB). Overridable via
/// `--cache-max-mb` (CLI) / the Cache controls (GUI).
pub const DEFAULT_CACHE_MAX_MB: f32 = 512.0;
/// Default RAM ring-cache cap (MiB, issue #23 phase 2). Editor pref
/// in the GUI (machine-local, like the disk cap — not a Params field).
pub const DEFAULT_RAM_CACHE_MAX_MB: f32 = 256.0;
pub const MANIFEST_FILE: &str = "manifest.json";

/// Header bytes before field payload: magic(8) + version(4) + grid(4)
/// + sim_frame(8) + sim_time(4) + frame_index(4) + reserved(4).
const HEADER_LEN: usize = 36;

/// One dense field snapshot (zero-copy half-float bits).
#[derive(Clone, Debug)]
pub struct FrameSnapshot {
    pub grid_res: u32,
    pub sim_frame: u64,
    pub sim_time: f32,
    /// Render-jitter phase used for this frame's render (issue #13):
    /// restoring it reproduces the exact frame render.
    pub frame_index: u32,
    /// 4 u16 per texel: velocity x, y, z, |curl|.
    pub velocity: Vec<u16>,
    /// 3 u16 per texel: smoke, fuel, temperature.
    pub scalars: Vec<u16>,
    /// 1 u16 per texel: pressure x.
    pub pressure: Vec<u16>,
    /// 4 u16 per texel: colored-smoke tint (issue #25). Empty when the
    /// snapshot was recorded without colored smoke (version 1 files).
    pub color: Vec<u16>,
}

impl FrameSnapshot {
    /// Number of texels for a grid resolution (checked cube).
    pub fn texel_count(grid_res: u32) -> Result<usize, String> {
        if !(2..=512).contains(&grid_res) {
            return Err(format!("invalid snapshot grid resolution {grid_res}"));
        }
        let g = grid_res as usize;
        Ok(g * g * g)
    }

    /// Exact encoded byte length for these field vectors (header + payload).
    pub fn byte_len(&self) -> usize {
        HEADER_LEN
            + (self.velocity.len() + self.scalars.len() + self.pressure.len() + self.color.len())
                * 2
    }

    /// Format version written for this snapshot: 2 only when a tint
    /// field is present, else the legacy 1 (byte-identical files).
    fn write_version(&self) -> u32 {
        if self.color.is_empty() {
            SNAPSHOT_VERSION
        } else {
            2
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::with_capacity(self.byte_len());
        buf.extend_from_slice(SNAPSHOT_MAGIC);
        buf.extend_from_slice(&self.write_version().to_le_bytes());
        buf.extend_from_slice(&self.grid_res.to_le_bytes());
        buf.extend_from_slice(&self.sim_frame.to_le_bytes());
        buf.extend_from_slice(&self.sim_time.to_le_bytes());
        buf.extend_from_slice(&self.frame_index.to_le_bytes());
        buf.extend_from_slice(&0u32.to_le_bytes()); // reserved
        for h in self
            .velocity
            .iter()
            .chain(self.scalars.iter())
            .chain(self.pressure.iter())
            .chain(self.color.iter())
        {
            buf.extend_from_slice(&h.to_le_bytes());
        }
        buf
    }

    pub fn from_bytes(buf: &[u8]) -> Result<Self, String> {
        if buf.len() < HEADER_LEN {
            return Err(format!(
                "snapshot too short: {} bytes (need at least {HEADER_LEN})",
                buf.len()
            ));
        }
        if &buf[0..8] != SNAPSHOT_MAGIC {
            return Err("not a Spectrum snapshot file (bad magic)".into());
        }
        let rd_u32 = |at: usize| u32::from_le_bytes(buf[at..at + 4].try_into().unwrap());
        let version = rd_u32(8);
        if version != SNAPSHOT_VERSION && version != 2 {
            return Err(format!(
                "unsupported snapshot version {version} (expected {SNAPSHOT_VERSION} or 2)"
            ));
        }
        let has_color = version == 2;
        let grid_res = rd_u32(12);
        let n = Self::texel_count(grid_res)?;
        let sim_frame = u64::from_le_bytes(buf[16..24].try_into().unwrap());
        let sim_time = f32::from_le_bytes(buf[24..28].try_into().unwrap());
        if !sim_time.is_finite() {
            return Err("corrupt snapshot: sim_time is not finite".into());
        }
        let frame_index = rd_u32(28);
        let expected = HEADER_LEN + n * (4 + 3 + 1 + if has_color { 4 } else { 0 }) * 2;
        if buf.len() != expected {
            return Err(format!(
                "snapshot size mismatch for {grid_res}³: expected {expected} bytes, got {}",
                buf.len()
            ));
        }
        let payload = &buf[HEADER_LEN..];
        let read_u16s = |start: usize, count: usize| -> Vec<u16> {
            let slice = &payload[start * 2..(start + count) * 2];
            slice
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect()
        };
        let vel_n = n * 4;
        let scal_n = n * 3;
        let velocity = read_u16s(0, vel_n);
        let scalars = read_u16s(vel_n, scal_n);
        let pressure = read_u16s(vel_n + scal_n, n);
        let color = if has_color {
            read_u16s(vel_n + scal_n + n, n * 4)
        } else {
            Vec::new()
        };
        Ok(Self {
            grid_res,
            sim_frame,
            sim_time,
            frame_index,
            velocity,
            scalars,
            pressure,
            color,
        })
    }

    pub fn load(path: &Path) -> Result<Self, String> {
        let buf = std::fs::read(path)
            .map_err(|e| format!("cannot read snapshot '{}': {e}", path.display()))?;
        Self::from_bytes(&buf).map_err(|e| format!("corrupt snapshot '{}': {e}", path.display()))
    }
}

/// Field maxima + non-zero scalar texel count (mirrors the headless
/// `field_stats` diagnostic, computed on CPU from a snapshot).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SnapshotStats {
    #[serde(default)]
    pub smoke_max: f32,
    #[serde(default)]
    pub fuel_max: f32,
    #[serde(default)]
    pub temp_max: f32,
    #[serde(default)]
    pub vel_max: f32,
    #[serde(default)]
    pub nonzero: usize,
}

pub fn snapshot_stats(snap: &FrameSnapshot) -> SnapshotStats {
    let mut st = SnapshotStats::default();
    let n = snap.pressure.len();
    for i in 0..n {
        let smoke = decode_f16(snap.scalars[i * 3]);
        let fuel = decode_f16(snap.scalars[i * 3 + 1]);
        let temp = decode_f16(snap.scalars[i * 3 + 2]);
        if smoke.abs() > 0.001 || fuel.abs() > 0.001 || temp.abs() > 0.001 {
            st.nonzero += 1;
        }
        st.smoke_max = st.smoke_max.max(smoke);
        st.fuel_max = st.fuel_max.max(fuel);
        st.temp_max = st.temp_max.max(temp);
        let vx = decode_f16(snap.velocity[i * 4]);
        let vy = decode_f16(snap.velocity[i * 4 + 1]);
        let vz = decode_f16(snap.velocity[i * 4 + 2]);
        let v = (vx * vx + vy * vy + vz * vz).sqrt();
        st.vel_max = st.vel_max.max(v);
    }
    st
}

fn stats_match(a: &SnapshotStats, b: &SnapshotStats) -> bool {
    let close = |x: f32, y: f32| (x - y).abs() <= 1e-4 * x.abs().max(y.abs()).max(1.0);
    close(a.smoke_max, b.smoke_max)
        && close(a.fuel_max, b.fuel_max)
        && close(a.temp_max, b.temp_max)
        && close(a.vel_max, b.vel_max)
        && a.nonzero == b.nonzero
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CacheFrameEntry {
    /// Output frame index the snapshot was recorded for (0-based).
    pub index: u32,
    pub file: String,
    #[serde(default)]
    pub sim_frame: u64,
    #[serde(default)]
    pub sim_time: f32,
    #[serde(default)]
    pub frame_index: u32,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default)]
    pub stats: SnapshotStats,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct CacheManifest {
    pub format: String,
    pub version: u32,
    pub grid_res: u32,
    #[serde(default)]
    pub fps: f32,
    #[serde(default)]
    pub frame_dt: f32,
    #[serde(default)]
    pub seed: u32,
    #[serde(default)]
    pub domain_size: f32,
    #[serde(default)]
    pub frames: Vec<CacheFrameEntry>,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub truncated: bool,
    #[serde(default)]
    pub max_bytes: u64,
}

pub fn manifest_path(dir: &Path) -> PathBuf {
    dir.join(MANIFEST_FILE)
}

pub fn frame_file_name(index: u32) -> String {
    format!("frame_{index:04}.spcsnap")
}

pub fn save_manifest(dir: &Path, m: &CacheManifest) -> Result<(), String> {
    std::fs::create_dir_all(dir)
        .map_err(|e| format!("cannot create cache directory '{}': {e}", dir.display()))?;
    let path = manifest_path(dir);
    let text = serde_json::to_string_pretty(m)
        .map_err(|e| format!("cannot serialize cache manifest: {e}"))?;
    std::fs::write(&path, text)
        .map_err(|e| format!("cannot write cache manifest '{}': {e}", path.display()))
}

pub fn load_manifest(dir: &Path) -> Result<CacheManifest, String> {
    let path = manifest_path(dir);
    let text = std::fs::read_to_string(&path).map_err(|e| {
        format!(
            "no snapshot cache at '{}' (cannot read {}: {e})",
            dir.display(),
            path.display()
        )
    })?;
    let m: CacheManifest = serde_json::from_str(&text)
        .map_err(|e| format!("corrupt cache manifest '{}': {e}", path.display()))?;
    if m.format != CACHE_FORMAT {
        return Err(format!(
            "corrupt cache manifest '{}': unknown format '{}'",
            path.display(),
            m.format
        ));
    }
    if m.version != CACHE_VERSION {
        return Err(format!(
            "unsupported cache version {} in '{}' (expected {CACHE_VERSION})",
            m.version,
            path.display()
        ));
    }
    Ok(m)
}

/// Find a cached frame entry by output frame index.
pub fn find_frame(manifest: &CacheManifest, index: u32) -> Result<&CacheFrameEntry, String> {
    manifest
        .frames
        .iter()
        .find(|f| f.index == index)
        .ok_or_else(|| {
            let avail: Vec<String> = manifest
                .frames
                .iter()
                .map(|f| f.index.to_string())
                .collect();
            if avail.is_empty() {
                "cache contains no frames".to_string()
            } else {
                format!(
                    "cache has no frame {index} (available: {})",
                    avail.join(", ")
                )
            }
        })
}

/// Load a cached frame snapshot and verify its grid + stored stats.
pub fn load_snapshot_frame(
    dir: &Path,
    manifest: &CacheManifest,
    index: u32,
) -> Result<FrameSnapshot, String> {
    let entry = find_frame(manifest, index)?;
    let path = dir.join(&entry.file);
    let snap = FrameSnapshot::load(&path)?;
    if snap.grid_res != manifest.grid_res {
        return Err(format!(
            "cache frame {index} grid {}³ does not match manifest grid {}³",
            snap.grid_res, manifest.grid_res
        ));
    }
    let stats = snapshot_stats(&snap);
    if !stats_match(&stats, &entry.stats) {
        return Err(format!(
            "cache frame {index} stats mismatch (file may be corrupt): stored {:?}, loaded {:?}",
            entry.stats, stats
        ));
    }
    Ok(snap)
}

/// Streaming cache writer: creates the directory, cleans old Spectrum
/// cache files in it, records snapshots up to the byte cap, and
/// rewrites `manifest.json` after every frame.
pub struct CacheRecorder {
    pub dir: PathBuf,
    pub manifest: CacheManifest,
    pub max_bytes: u64,
    pub stopped: bool,
    /// Most recently recorded snapshot (issue #23 phase 2), so the
    /// caller can feed the RAM ring without a second readback.
    pub last_snapshot: Option<FrameSnapshot>,
}

impl CacheRecorder {
    pub fn create(
        dir: &Path,
        grid_res: u32,
        fps: f32,
        frame_dt: f32,
        seed: u32,
        domain_size: f32,
        max_mb: f32,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("cannot create cache directory '{}': {e}", dir.display()))?;
        // Remove only Spectrum cache artifacts so a re-record starts
        // clean; unrelated files in the directory are left alone.
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name == MANIFEST_FILE
                    || (name.starts_with("frame_") && name.ends_with(".spcsnap"))
                {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
        // Small positive caps are honored (tests/tools); only
        // zero/negative/non-finite fall back to the default.
        let max_mb = if max_mb.is_finite() && max_mb > 0.0 {
            max_mb
        } else {
            DEFAULT_CACHE_MAX_MB
        };
        let max_bytes = ((max_mb as f64 * 1024.0 * 1024.0) as u64).max(1);
        let manifest = CacheManifest {
            format: CACHE_FORMAT.to_string(),
            version: CACHE_VERSION,
            grid_res,
            fps,
            frame_dt,
            seed,
            domain_size,
            frames: Vec::new(),
            total_bytes: 0,
            truncated: false,
            max_bytes,
        };
        let rec = Self {
            dir: dir.to_path_buf(),
            manifest,
            max_bytes,
            stopped: false,
            last_snapshot: None,
        };
        save_manifest(&rec.dir, &rec.manifest)?;
        Ok(rec)
    }

    pub fn cap_mb(&self) -> f32 {
        self.max_bytes as f32 / (1024.0 * 1024.0)
    }

    /// Capture the current engine fields + clocks as frame `index`.
    /// `frame_index_override` lets GUI capture-after-render store the
    /// jitter index that render actually used. Returns Ok(false) when
    /// the byte cap stopped recording (manifest marked truncated).
    pub fn record(
        &mut self,
        engine: &Engine,
        index: u32,
        frame_index_override: Option<u32>,
    ) -> Result<bool, String> {
        if self.stopped {
            return Ok(false);
        }
        let Some(mut snap) = engine.capture_frame_snapshot() else {
            return Err("field readback failed".into());
        };
        if snap.grid_res != self.manifest.grid_res {
            return Err(format!(
                "engine grid {}³ no longer matches cache grid {}³",
                snap.grid_res, self.manifest.grid_res
            ));
        }
        if let Some(fi) = frame_index_override {
            snap.frame_index = fi;
        }
        let bytes = snap.to_bytes();
        let next_total = self.manifest.total_bytes + bytes.len() as u64;
        if next_total > self.max_bytes {
            self.stopped = true;
            self.manifest.truncated = true;
            save_manifest(&self.dir, &self.manifest)?;
            return Ok(false);
        }
        let file = frame_file_name(index);
        let path = self.dir.join(&file);
        std::fs::write(&path, &bytes)
            .map_err(|e| format!("cannot write cache frame '{}': {e}", path.display()))?;
        let stats = snapshot_stats(&snap);
        self.manifest.total_bytes = next_total;
        self.manifest.frames.push(CacheFrameEntry {
            index,
            file,
            sim_frame: snap.sim_frame,
            sim_time: snap.sim_time,
            frame_index: snap.frame_index,
            bytes: bytes.len() as u64,
            stats,
        });
        save_manifest(&self.dir, &self.manifest)?;
        self.last_snapshot = Some(snap);
        Ok(true)
    }

    pub fn finish(self) -> Result<CacheManifest, String> {
        save_manifest(&self.dir, &self.manifest)?;
        Ok(self.manifest)
    }
}

/// In-memory ring of recent snapshots (issue #23 phase 2), fed while
/// a GUI sequence export records to disk. Keyed by output frame
/// index; byte-capped with oldest-first (smallest index) eviction.
/// Grid-specific: inserting a snapshot at a different grid clears
/// the ring first (fields from two grids are never mixed).
#[derive(Debug)]
pub struct RamFrameCache {
    frames: std::collections::BTreeMap<u32, FrameSnapshot>,
    total_bytes: u64,
    max_bytes: u64,
    grid_res: Option<u32>,
}

impl RamFrameCache {
    pub fn new(max_mb: f32) -> Self {
        Self {
            frames: std::collections::BTreeMap::new(),
            total_bytes: 0,
            max_bytes: Self::cap_bytes(max_mb),
            grid_res: None,
        }
    }

    fn cap_bytes(max_mb: f32) -> u64 {
        let mb = if max_mb.is_finite() && max_mb > 0.0 {
            max_mb
        } else {
            DEFAULT_RAM_CACHE_MAX_MB
        };
        ((mb as f64 * 1024.0 * 1024.0) as u64).max(1)
    }

    /// Resize the cap, evicting oldest frames until within it.
    pub fn set_max_mb(&mut self, max_mb: f32) {
        self.max_bytes = Self::cap_bytes(max_mb);
        self.evict();
    }

    pub fn max_mb(&self) -> f32 {
        self.max_bytes as f32 / (1024.0 * 1024.0)
    }

    pub fn total_mb(&self) -> f32 {
        self.total_bytes as f32 / (1024.0 * 1024.0)
    }

    pub fn len(&self) -> usize {
        self.frames.len()
    }

    pub fn clear(&mut self) {
        self.frames.clear();
        self.total_bytes = 0;
        self.grid_res = None;
    }

    /// Frame indices currently held, ascending (sparse-safe scrub list).
    pub fn indices(&self) -> Vec<u32> {
        self.frames.keys().copied().collect()
    }

    pub fn get(&self, index: u32) -> Option<&FrameSnapshot> {
        self.frames.get(&index)
    }

    fn evict(&mut self) {
        while self.total_bytes > self.max_bytes {
            let Some((&oldest, snap)) = self.frames.iter().next() else {
                break;
            };
            let bytes = snap.byte_len() as u64;
            self.frames.remove(&oldest);
            self.total_bytes = self.total_bytes.saturating_sub(bytes);
        }
        if self.frames.is_empty() {
            self.grid_res = None;
        }
    }

    /// Insert (or replace) a snapshot under its recorded output
    /// `index`. Returns false when the single frame itself exceeds
    /// the cap (ring left unchanged).
    pub fn insert(&mut self, index: u32, snap: FrameSnapshot) -> bool {
        let bytes = snap.byte_len() as u64;
        if bytes > self.max_bytes {
            return false;
        }
        if self.grid_res.is_some_and(|g| g != snap.grid_res) {
            self.clear();
        }
        if let Some(old) = self.frames.insert(index, snap) {
            self.total_bytes = self.total_bytes.saturating_sub(old.byte_len() as u64);
        }
        self.grid_res = self.frames.values().next().map(|s| s.grid_res);
        self.total_bytes += bytes;
        self.evict();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_snapshot(grid: u32) -> FrameSnapshot {
        let n = FrameSnapshot::texel_count(grid).unwrap();
        let velocity = (0..n * 4)
            .map(|i| crate::engine::encode_f16(((i % 17) as f32 - 8.0) * 0.125))
            .collect();
        let scalars = (0..n * 3)
            .map(|i| crate::engine::encode_f16((i % 13) as f32 * 0.1))
            .collect();
        let pressure = (0..n)
            .map(|i| crate::engine::encode_f16((i % 7) as f32 * 0.05 - 0.1))
            .collect();
        FrameSnapshot {
            grid_res: grid,
            sim_frame: 1234,
            sim_time: 2.5,
            frame_index: 77,
            velocity,
            scalars,
            pressure,
            color: Vec::new(),
        }
    }

    #[test]
    fn snapshot_bytes_roundtrip_is_bit_exact() {
        let snap = sample_snapshot(8);
        let bytes = snap.to_bytes();
        assert_eq!(bytes.len(), snap.byte_len());
        let back = FrameSnapshot::from_bytes(&bytes).unwrap();
        assert_eq!(back.grid_res, 8);
        assert_eq!(back.sim_frame, 1234);
        assert_eq!(back.sim_time, 2.5);
        assert_eq!(back.frame_index, 77);
        assert_eq!(back.velocity, snap.velocity);
        assert_eq!(back.scalars, snap.scalars);
        assert_eq!(back.pressure, snap.pressure);
        assert!(back.color.is_empty());
        // Colorless snapshots keep the legacy version 1 header.
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 1);
    }

    #[test]
    fn snapshot_v2_color_roundtrip_and_v1_compat() {
        // Version 2 (issue #25): tint field round-trips bit-exact.
        let mut snap = sample_snapshot(8);
        let n = FrameSnapshot::texel_count(8).unwrap();
        snap.color = (0..n * 4)
            .map(|i| crate::engine::encode_f16((i % 5) as f32 * 0.25))
            .collect();
        let bytes = snap.to_bytes();
        assert_eq!(u32::from_le_bytes(bytes[8..12].try_into().unwrap()), 2);
        let back = FrameSnapshot::from_bytes(&bytes).unwrap();
        assert_eq!(back.color, snap.color);
        assert_eq!(back.velocity, snap.velocity);
        assert_eq!(back.scalars, snap.scalars);
        assert_eq!(back.pressure, snap.pressure);
        // A v2 header on a v1-sized file is a clean size error.
        let mut short = snap.to_bytes();
        short.truncate(short.len() - 8);
        assert!(FrameSnapshot::from_bytes(&short).is_err());
    }

    #[test]
    fn snapshot_decode_rejects_corrupt_inputs_cleanly() {
        let snap = sample_snapshot(8);
        let bytes = snap.to_bytes();
        // Bad magic.
        let mut bad = bytes.clone();
        bad[0] = b'X';
        assert!(
            FrameSnapshot::from_bytes(&bad)
                .unwrap_err()
                .contains("magic")
        );
        // Unsupported version.
        let mut bad = bytes.clone();
        bad[8..12].copy_from_slice(&9u32.to_le_bytes());
        assert!(
            FrameSnapshot::from_bytes(&bad)
                .unwrap_err()
                .contains("version")
        );
        // Truncated.
        let e = FrameSnapshot::from_bytes(&bytes[..bytes.len() - 5]).unwrap_err();
        assert!(e.contains("mismatch") || e.contains("too short"), "{e}");
        // Unreasonable grid resolution.
        let mut bad = bytes.clone();
        bad[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(
            FrameSnapshot::from_bytes(&bad)
                .unwrap_err()
                .contains("grid resolution")
        );
        // Non-finite time.
        let mut bad = bytes.clone();
        bad[24..28].copy_from_slice(&f32::NAN.to_le_bytes());
        assert!(
            FrameSnapshot::from_bytes(&bad)
                .unwrap_err()
                .contains("finite")
        );
        // Empty slice.
        assert!(FrameSnapshot::from_bytes(&[]).is_err());
    }

    #[test]
    fn stats_match_snapshot_contents() {
        let mut snap = sample_snapshot(8);
        // Zero everything except texel 0: smoke=1.5, fuel=0.5, temp=0.25, vel=(3,4,0).
        snap.velocity.fill(0);
        snap.scalars.fill(0);
        snap.velocity[0] = crate::engine::encode_f16(3.0);
        snap.velocity[1] = crate::engine::encode_f16(4.0);
        snap.scalars[0] = crate::engine::encode_f16(1.5);
        snap.scalars[1] = crate::engine::encode_f16(0.5);
        snap.scalars[2] = crate::engine::encode_f16(0.25);
        let st = snapshot_stats(&snap);
        assert_eq!(st.smoke_max, 1.5);
        assert_eq!(st.fuel_max, 0.5);
        assert_eq!(st.temp_max, 0.25);
        assert!((st.vel_max - 5.0).abs() < 1e-6);
        assert_eq!(st.nonzero, 1);
    }

    #[test]
    fn manifest_recorder_roundtrip_and_cap() {
        let dir = std::env::temp_dir().join(format!("spectrum-cache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // 8^3 snapshot = 36 + 512*16 = 8228 bytes. Cap 20 KiB fits 2 frames.
        let mut rec =
            CacheRecorder::create(&dir, 8, 60.0, 1.0 / 60.0, 0, 8.0, 20.0 / 1024.0).unwrap();
        // Fake engine isn't available in a CPU unit test; write frames
        // through the same manifest helpers and verify load path pieces.
        let snap = sample_snapshot(8);
        let bytes = snap.to_bytes();
        assert_eq!(bytes.len(), 8228);
        std::fs::write(dir.join(frame_file_name(0)), &bytes).unwrap();
        rec.manifest.total_bytes = bytes.len() as u64;
        rec.manifest.frames.push(CacheFrameEntry {
            index: 0,
            file: frame_file_name(0),
            sim_frame: snap.sim_frame,
            sim_time: snap.sim_time,
            frame_index: snap.frame_index,
            bytes: bytes.len() as u64,
            stats: snapshot_stats(&snap),
        });
        let m = rec.finish().unwrap();
        let loaded = load_manifest(&dir).unwrap();
        assert_eq!(loaded.format, CACHE_FORMAT);
        assert_eq!(loaded.frames.len(), 1);
        assert_eq!(loaded.frames[0].sim_frame, 1234);
        assert_eq!(loaded.total_bytes, m.total_bytes);
        let back = load_snapshot_frame(&dir, &loaded, 0).unwrap();
        assert_eq!(back.velocity, snap.velocity);
        // Missing frame index -> clean error.
        let e = load_snapshot_frame(&dir, &loaded, 5).unwrap_err();
        assert!(
            e.contains("no frame 5") && e.contains("available: 0"),
            "{e}"
        );
        // Stats drift (corrupt manifest entry) -> clean error.
        let mut tampered = loaded.clone();
        tampered.frames[0].stats.smoke_max += 1.0;
        let e = load_snapshot_frame(&dir, &tampered, 0).unwrap_err();
        assert!(e.contains("stats mismatch"), "{e}");
        // Missing file -> clean error.
        let mut missing = loaded.clone();
        missing.frames[0].file = "frame_9999.spcsnap".into();
        let e = load_snapshot_frame(&dir, &missing, 0).unwrap_err();
        assert!(e.contains("cannot read snapshot"), "{e}");
        let _ = std::fs::remove_dir_all(&dir);
        // Missing manifest directory -> clean error.
        let e = load_manifest(&dir).unwrap_err();
        assert!(e.contains("no snapshot cache"), "{e}");
        // Small positive caps are honored (not silently defaulted).
        let rec2 = CacheRecorder::create(&dir, 8, 60.0, 1.0 / 60.0, 0, 8.0, 20.0 / 1024.0).unwrap();
        assert_eq!(rec2.max_bytes, 20 * 1024);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn ram_cache_eviction_replace_and_grid_guard() {
        // 8^3 snapshot = 8228 bytes; cap ~20 KiB fits two frames.
        let mut ram = RamFrameCache::new(20.0 / 1024.0);
        for i in 0..4u32 {
            assert!(ram.insert(i, sample_snapshot(8)));
        }
        assert_eq!(ram.indices(), vec![2, 3], "oldest evicted first");
        assert!(ram.get(0).is_none() && ram.get(3).is_some());
        // Replacing an index keeps byte accounting exact.
        let before = ram.total_mb();
        assert!(ram.insert(3, sample_snapshot(8)));
        assert_eq!(ram.total_mb(), before);
        assert_eq!(ram.len(), 2);
        // Shrinking the cap evicts immediately.
        ram.set_max_mb((8228.0 * 1.5) / (1024.0 * 1024.0));
        assert_eq!(ram.indices(), vec![3]);
        // A single oversized frame is refused, ring unchanged.
        assert!(!ram.insert(9, sample_snapshot(16)));
        assert_eq!(ram.indices(), vec![3]);
        // Grid change clears first, then accepts.
        ram.set_max_mb(64.0);
        assert!(ram.insert(0, sample_snapshot(16)));
        assert_eq!(ram.indices(), vec![0]);
        assert_eq!(ram.get(0).unwrap().grid_res, 16);
        ram.clear();
        assert_eq!(ram.len(), 0);
        assert!(ram.indices().is_empty());
    }
}
