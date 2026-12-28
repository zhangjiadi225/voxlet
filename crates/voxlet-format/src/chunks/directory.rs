//! Fixed-width little-endian wire records. No native struct layout or bincode here.
use std::borrow::Cow;

use super::{bad, limit, narrow, Reader, Result};
use crate::{fnv1a_64, FormatError, VoxletLimits, VXC_MAGIC, VXC_SCHEMA_VERSION};

pub const HEADER_SIZE: usize = 20;
// kind + codec + flags + asset + sub + absolute offset + two lengths + FNV64.
pub const ENTRY_SIZE: usize = 2 + 1 + 1 + 4 + 4 + 8 + 4 + 4 + 8;

#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum VxcChunkKind {
    Manifest = 1,
    WorldChunks = 2,
    BrickFrame = 3,
    CardGop = 4,
    RigClip = 5,
    SurfelLodTier = 6,
    RigDrivers = 7,
    SurfelMorphTable = 8,
    DiscreteAppearance = 9,
    LiveLayers = 10,
    SceneStaging = 11,
    SceneInteractions = 12,
}

#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VxcChunkCodec {
    Raw = 0,
    Lz4 = 1,
}

#[derive(Clone, Copy, Debug)]
pub struct VxcChunkEntry {
    pub kind: VxcChunkKind,
    pub codec: VxcChunkCodec,
    pub flags: u8,
    pub asset_index: u32,
    pub sub_index: u32,
    pub offset: u64,
    pub compressed_len: u32,
    pub uncompressed_len: u32,
    pub checksum: u64,
}

impl VxcChunkEntry {
    fn key(&self) -> (VxcChunkKind, u32, u32) {
        (self.kind, self.asset_index, self.sub_index)
    }

    fn read(input: &mut Reader<'_>) -> Result<Self> {
        use VxcChunkKind::*;
        let kind = match input.u16()? {
            1 => Manifest,
            2 => WorldChunks,
            3 => BrickFrame,
            4 => CardGop,
            5 => RigClip,
            6 => SurfelLodTier,
            _ => return Err(bad("unknown chunk kind")),
        };
        let codec = match input.byte()? {
            0 => VxcChunkCodec::Raw,
            1 => VxcChunkCodec::Lz4,
            _ => return Err(bad("unknown chunk codec")),
        };
        let flags = input.byte()?;
        if flags != 0 {
            return Err(bad("unsupported chunk flags"));
        }
        Ok(Self {
            kind,
            codec,
            flags,
            asset_index: input.u32()?,
            sub_index: input.u32()?,
            offset: input.u64()?,
            compressed_len: input.u32()?,
            uncompressed_len: input.u32()?,
            checksum: input.u64()?,
        })
    }

    fn write(&self, dest: &mut Vec<u8>) {
        dest.extend((self.kind as u16).to_le_bytes());
        dest.extend([self.codec as u8, self.flags]);
        dest.extend(self.asset_index.to_le_bytes());
        dest.extend(self.sub_index.to_le_bytes());
        dest.extend(self.offset.to_le_bytes());
        dest.extend(self.compressed_len.to_le_bytes());
        dest.extend(self.uncompressed_len.to_le_bytes());
        dest.extend(self.checksum.to_le_bytes());
    }
}

fn verify(bytes: &[u8], expected: u64) -> Result<()> {
    let actual = fnv1a_64(bytes);
    if actual != expected {
        return Err(FormatError::ChecksumMismatch { expected, actual });
    }
    Ok(())
}

pub(super) struct Writer {
    directory: Vec<u8>,
    file: Vec<u8>,
}

impl Writer {
    pub fn new(count: usize) -> Result<Self> {
        let len = directory_len(count)?;
        let mut file = Vec::with_capacity(HEADER_SIZE + len);
        file.extend(VXC_MAGIC);
        file.extend(VXC_SCHEMA_VERSION.to_le_bytes());
        file.extend(0u16.to_le_bytes());
        file.extend(narrow(count)?.to_le_bytes());
        file.resize(HEADER_SIZE + len, 0);
        Ok(Self {
            directory: Vec::with_capacity(len),
            file,
        })
    }

    pub fn push(&mut self, kind: VxcChunkKind, asset: usize, sub: usize, raw: &[u8]) -> Result<()> {
        let uncompressed_len = narrow(raw.len())?;
        let packed = lz4_flex::compress(raw);
        let (codec, payload) = if packed.len() < raw.len() {
            (VxcChunkCodec::Lz4, packed.as_slice())
        } else {
            (VxcChunkCodec::Raw, raw)
        };
        let entry = VxcChunkEntry {
            kind,
            codec,
            flags: 0,
            asset_index: narrow(asset)?,
            sub_index: narrow(sub)?,
            offset: 0,
            compressed_len: narrow(payload.len())?,
            uncompressed_len,
            checksum: fnv1a_64(raw),
        };
        self.append(entry, payload);
        Ok(())
    }

    pub(super) fn append(&mut self, mut entry: VxcChunkEntry, payload: &[u8]) {
        entry.offset = self.file.len() as u64;
        entry.write(&mut self.directory);
        self.file.extend_from_slice(payload);
    }

    pub fn finish(mut self) -> Vec<u8> {
        self.file[12..20].copy_from_slice(&fnv1a_64(&self.directory).to_le_bytes());
        self.file[HEADER_SIZE..HEADER_SIZE + self.directory.len()].copy_from_slice(&self.directory);
        self.file
    }
}

fn directory_len(count: usize) -> Result<usize> {
    count
        .checked_mul(ENTRY_SIZE)
        .filter(|n| *n <= usize::MAX - HEADER_SIZE)
        .ok_or_else(|| limit("directory too large"))
}

/// Borrowed core container. Opening validates all addresses and budgets, never reads a payload.
#[derive(Debug)]
pub struct VxcCoreArchive<'a> {
    bytes: &'a [u8],
    entries: Vec<VxcChunkEntry>,
    pub(super) limits: VoxletLimits,
}

impl<'a> VxcCoreArchive<'a> {
    pub fn open(bytes: &'a [u8], limits: &VoxletLimits) -> Result<Self> {
        if !bytes.starts_with(&VXC_MAGIC) {
            return Err(FormatError::InvalidMagic);
        }
        let mut header = Reader(&bytes[4..]);
        let version = header.u16()?;
        if version != VXC_SCHEMA_VERSION {
            return Err(FormatError::UnsupportedVersion(version));
        }
        if header.u16()? != 0 {
            return Err(bad("unsupported archive flags"));
        }
        let count = header.u32()? as usize;
        if count > limits.max_chunks {
            return Err(limit("too many core chunks"));
        }
        let checksum = header.u64()?;
        let dir = header.take(directory_len(count)?)?;
        verify(dir, checksum)?;
        let mut input = Reader(dir);
        let mut entries = Vec::with_capacity(count);
        let mut remaining = limits.max_uncompressed_bytes;
        let start = (HEADER_SIZE + dir.len()) as u64;
        for _ in 0..count {
            let e = VxcChunkEntry::read(&mut input)?;
            if (e.kind == VxcChunkKind::SurfelLodTier
                && e.asset_index as usize >= limits.max_surfels)
                || (e.kind == VxcChunkKind::BrickFrame
                    && e.asset_index as usize >= limits.max_bricks)
            {
                return Err(limit("asset index exceeds limits"));
            }
            if e.offset < start
                || e.offset
                    .checked_add(e.compressed_len as u64)
                    .is_none_or(|end| end > bytes.len() as u64)
            {
                return Err(bad("chunk outside payload"));
            }
            if e.codec == VxcChunkCodec::Raw && e.compressed_len != e.uncompressed_len {
                return Err(bad("raw chunk length mismatch"));
            }
            remaining = remaining
                .checked_sub(e.uncompressed_len as usize)
                .ok_or_else(|| limit("core uncompressed byte budget"))?;
            entries.push(e);
        }
        entries.sort_unstable_by_key(|e| (e.offset, e.compressed_len));
        if entries
            .windows(2)
            .any(|w| w[0].offset + w[0].compressed_len as u64 > w[1].offset)
        {
            return Err(bad("overlapping chunks"));
        }
        entries.sort_unstable_by_key(VxcChunkEntry::key);
        if entries.windows(2).any(|w| w[0].key() == w[1].key())
            || entries.first().map(VxcChunkEntry::key) != Some((VxcChunkKind::Manifest, 0, 0))
        {
            return Err(bad("duplicate chunk or missing manifest"));
        }
        Ok(Self {
            bytes,
            entries,
            limits: *limits,
        })
    }

    pub fn chunks(&self) -> &[VxcChunkEntry] {
        &self.entries
    }

    pub(super) fn stored(
        &self,
        kind: VxcChunkKind,
        asset: u32,
        sub: u32,
    ) -> Result<(VxcChunkEntry, &'a [u8])> {
        let i = self
            .entries
            .binary_search_by_key(&(kind, asset, sub), VxcChunkEntry::key)
            .map_err(|_| bad("chunk not found"))?;
        let e = &self.entries[i];
        let offset = e.offset as usize;
        let bytes = &self.bytes[offset..offset + e.compressed_len as usize];
        Ok((*e, bytes))
    }

    pub(super) fn payload(
        &self,
        kind: VxcChunkKind,
        asset: u32,
        sub: u32,
    ) -> Result<Cow<'a, [u8]>> {
        let (e, bytes) = self.stored(kind, asset, sub)?;
        let raw = match e.codec {
            VxcChunkCodec::Raw => Cow::Borrowed(bytes),
            VxcChunkCodec::Lz4 => {
                let mut buf = vec![0; e.uncompressed_len as usize];
                let len = lz4_flex::block::decompress_into(bytes, &mut buf)
                    .map_err(|e| FormatError::Decompress(e.to_string()))?;
                if len != buf.len() {
                    return Err(bad("LZ4 output length mismatch"));
                }
                Cow::Owned(buf)
            }
        };
        verify(&raw, e.checksum)?;
        Ok(raw)
    }
}
