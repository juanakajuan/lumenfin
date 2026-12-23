use super::VideoSink;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    os::unix::fs::FileExt,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::Instant,
};

pub(super) const SHM_SLOTS: u32 = 3;
pub(super) const SHM_SLOT_HEADER_BYTES: u64 = 64;
pub(super) const SHM_SLOT_TRAILER_BYTES: u64 = 8;

#[derive(Default)]
pub(super) struct PipeCounters {
    pub(super) received: AtomicU64,
    pub(super) drops: AtomicU64,
    pub(super) copy_us: AtomicU64,
    pub(super) shm: AtomicBool,
}

impl PipeCounters {
    fn record_copy_us(&self, elapsed_us: u64) {
        let prev = self.copy_us.load(Ordering::Relaxed);
        let smoothed = if prev == 0 {
            elapsed_us
        } else {
            (prev * 3 + elapsed_us + 2) / 4
        };
        self.copy_us.store(smoothed, Ordering::Relaxed);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FrameProtocol {
    PipeLf2,
    ShmLf3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ShmFrameDesc {
    slot: u32,
    width: u32,
    height: u32,
    offset: u64,
    seq: u32,
}

fn valid_dimensions(width: u32, height: u32) -> bool {
    (1..=8192).contains(&width)
        && (1..=8192).contains(&height)
        && u64::from(width) * u64::from(height) <= 8192 * 4320
}

pub(super) fn create_shm_file() -> io::Result<tempfile::NamedTempFile> {
    tempfile::Builder::new()
        .prefix("lumenfin-shm-")
        .tempfile_in("/dev/shm")
        .or_else(|_| tempfile::Builder::new().prefix("lumenfin-shm-").tempfile())
}

pub(super) fn embedded_render_mode(shm: bool, hwdec: &str) -> String {
    if shm {
        if !hwdec.is_empty() && !hwdec.eq_ignore_ascii_case("software") && hwdec != "no" {
            "embedded (shm+hwdec)".into()
        } else {
            "embedded (shm)".into()
        }
    } else {
        "embedded (pipe)".into()
    }
}

pub(super) fn native_render_mode(hwdec: &str) -> String {
    if !hwdec.is_empty() && !hwdec.eq_ignore_ascii_case("software") && hwdec != "no" {
        format!("embedded (wayland-egl+{hwdec})")
    } else {
        "embedded (wayland-egl)".into()
    }
}

pub(super) fn force_shm_backend() -> bool {
    std::env::var("LUMENFIN_VIDEO_BACKEND")
        .ok()
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("shm"))
}

fn read_frame_timed(output: &mut impl Read) -> io::Result<(image::RgbaImage, u64)> {
    let mut header = [0u8; 8];
    output.read_exact(&mut header)?;
    let width = u32::from_be_bytes([header[0], header[1], header[2], header[3]]);
    let height = u32::from_be_bytes([header[4], header[5], header[6], header[7]]);
    if !valid_dimensions(width, height) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let frame_bytes = u64::from(width)
        .checked_mul(u64::from(height))
        .and_then(|px| px.checked_mul(4))
        .ok_or(io::ErrorKind::InvalidData)?;
    let len = usize::try_from(frame_bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let started = Instant::now();
    let mut pixels = Vec::with_capacity(len);
    if output.take(frame_bytes).read_to_end(&mut pixels)? != len {
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let frame =
        image::RgbaImage::from_raw(width, height, pixels).ok_or(io::ErrorKind::InvalidData)?;
    let copy_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
    Ok((frame, copy_us))
}

fn read_lf3_desc(output: &mut impl Read) -> io::Result<ShmFrameDesc> {
    let mut buf = [0u8; 24];
    output.read_exact(&mut buf)?;
    let slot = u32::from_be_bytes([buf[0], buf[1], buf[2], buf[3]]);
    let width = u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]);
    let height = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
    let offset_lo = u32::from_be_bytes([buf[12], buf[13], buf[14], buf[15]]);
    let offset_hi = u32::from_be_bytes([buf[16], buf[17], buf[18], buf[19]]);
    let seq = u32::from_be_bytes([buf[20], buf[21], buf[22], buf[23]]);
    if slot >= SHM_SLOTS || !valid_dimensions(width, height) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let offset = (u64::from(offset_hi) << 32) | u64::from(offset_lo);
    Ok(ShmFrameDesc {
        slot,
        width,
        height,
        offset,
        seq,
    })
}

pub(super) fn shm_done_stamp(seq: u32) -> u64 {
    u64::from(seq) * 2 + 2
}

pub(super) fn shm_trailer_rel_offset(frame_bytes: u64) -> Option<u64> {
    SHM_SLOT_HEADER_BYTES
        .checked_add(frame_bytes)?
        .checked_add(7)
        .map(|n| n & !7)
}

fn read_u64_at(shm: &File, offset: u64) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    shm.read_exact_at(&mut buf, offset)?;
    Ok(u64::from_ne_bytes(buf))
}

fn read_lf3_frame(
    shm: &File,
    desc: &ShmFrameDesc,
    cached_shm_len: &mut u64,
) -> io::Result<Option<image::RgbaImage>> {
    if desc.slot >= SHM_SLOTS {
        return Ok(None);
    }
    let frame_bytes = u64::from(desc.width)
        .checked_mul(u64::from(desc.height))
        .and_then(|px| px.checked_mul(4))
        .ok_or(io::ErrorKind::InvalidData)?;
    let Some(pixel_offset) = desc.offset.checked_add(SHM_SLOT_HEADER_BYTES) else {
        return Ok(None);
    };
    let Some(trailer_rel) = shm_trailer_rel_offset(frame_bytes) else {
        return Ok(None);
    };
    let Some(trailer_offset) = desc.offset.checked_add(trailer_rel) else {
        return Ok(None);
    };
    let Some(end_offset) = trailer_offset.checked_add(SHM_SLOT_TRAILER_BYTES) else {
        return Ok(None);
    };
    if end_offset > *cached_shm_len {
        *cached_shm_len = shm.metadata()?.len();
        if end_offset > *cached_shm_len {
            return Ok(None);
        }
    }
    let expected = shm_done_stamp(desc.seq);
    match read_u64_at(shm, desc.offset) {
        Ok(stamp) if stamp == expected => {}
        Ok(_) => return Ok(None),
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            *cached_shm_len = shm.metadata()?.len();
            return Ok(None);
        }
        Err(err) => return Err(err),
    }
    let len = usize::try_from(frame_bytes).map_err(|_| io::ErrorKind::InvalidData)?;
    let mut pixels = Vec::with_capacity(len);
    let mut reader = shm;
    reader.seek(SeekFrom::Start(pixel_offset))?;
    if reader.take(frame_bytes).read_to_end(&mut pixels)? != len {
        *cached_shm_len = shm.metadata()?.len();
        if end_offset > *cached_shm_len {
            return Ok(None);
        }
        return Err(io::ErrorKind::UnexpectedEof.into());
    }
    let frame = image::RgbaImage::from_raw(desc.width, desc.height, pixels)
        .ok_or(io::ErrorKind::InvalidData)?;
    let post_after = match read_u64_at(shm, trailer_offset) {
        Ok(v) => v,
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            *cached_shm_len = shm.metadata()?.len();
            return Ok(None);
        }
        Err(err) => return Err(err),
    };
    let pre_after = match read_u64_at(shm, desc.offset) {
        Ok(v) => v,
        Err(err) if err.kind() == io::ErrorKind::UnexpectedEof => {
            *cached_shm_len = shm.metadata()?.len();
            return Ok(None);
        }
        Err(err) => return Err(err),
    };
    if post_after != expected || pre_after != expected {
        return Ok(None);
    }
    Ok(Some(frame))
}

pub(super) fn negotiate_protocol(
    output: &mut impl Read,
    has_shm: bool,
) -> io::Result<FrameProtocol> {
    let mut header = [0u8; 4];
    output.read_exact(&mut header)?;
    match &header {
        b"LF3\n" if has_shm => Ok(FrameProtocol::ShmLf3),
        b"LF2\n" => Ok(FrameProtocol::PipeLf2),
        _ => Err(io::ErrorKind::InvalidData.into()),
    }
}

pub(super) fn pump_frames(
    mut output: impl Read,
    protocol: FrameProtocol,
    shm: Option<&File>,
    tx: &VideoSink,
    counters: &PipeCounters,
) {
    match protocol {
        FrameProtocol::ShmLf3 => {
            let Some(shm_file) = shm else {
                return;
            };
            let mut cached_shm_len = 0u64;
            while !tx.is_closed() {
                let Ok(desc) = read_lf3_desc(&mut output) else {
                    break;
                };
                counters.received.fetch_add(1, Ordering::Relaxed);
                if tx.is_full() {
                    counters.drops.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                let started = Instant::now();
                let frame = match read_lf3_frame(shm_file, &desc, &mut cached_shm_len) {
                    Ok(Some(frame)) => frame,
                    Ok(None) => {
                        counters.drops.fetch_add(1, Ordering::Relaxed);
                        continue;
                    }
                    Err(_) => break,
                };
                let copy_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                counters.record_copy_us(copy_us);
                if let Err(async_channel::TrySendError::Full(_)) = tx.try_send(frame) {
                    counters.drops.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
        FrameProtocol::PipeLf2 => {
            while !tx.is_closed() {
                let Ok((frame, copy_us)) = read_frame_timed(&mut output) else {
                    break;
                };
                counters.record_copy_us(copy_us);
                counters.received.fetch_add(1, Ordering::Relaxed);
                if let Err(async_channel::TrySendError::Full(_)) = tx.try_send(frame) {
                    counters.drops.fetch_add(1, Ordering::Relaxed);
                }
            }
        }
    }
}

pub(super) fn frames(
    mut output: std::process::ChildStdout,
    shm: Option<tempfile::NamedTempFile>,
    tx: VideoSink,
    counters: Arc<PipeCounters>,
) -> io::Result<std::thread::JoinHandle<()>> {
    let protocol = negotiate_protocol(&mut output, shm.is_some())?;
    counters
        .shm
        .store(protocol == FrameProtocol::ShmLf3, Ordering::Relaxed);
    let shm_file = match (protocol, shm) {
        (FrameProtocol::ShmLf3, Some(named)) => {
            let (file, path) = named.into_parts();
            drop(path);
            Some(file)
        }
        (_, named) => {
            drop(named);
            None
        }
    };
    Ok(std::thread::spawn(move || {
        pump_frames(output, protocol, shm_file.as_ref(), &tx, &counters);
    }))
}
