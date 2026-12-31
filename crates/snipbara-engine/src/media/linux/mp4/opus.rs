//! libopus handles only the codec. MP4 timing, interleaving, priming and
//! the final partial packet belong to Snipbara's muxer.
use super::{Boxes, IDENTITY};
use crate::audio::{RATE, Stereo};
use anyhow::{Context, Result, ensure};
use std::{ffi::c_void, io::Write, ptr::NonNull};

const PACKET: usize = 960; // 20 ms at 48 kHz
const APPLICATION_AUDIO: i32 = 2049;
const GET_LOOKAHEAD: i32 = 4027;
#[link(name = "opus")]
unsafe extern "C" {
    fn opus_encoder_create(
        rate: i32,
        channels: i32,
        application: i32,
        error: *mut i32,
    ) -> *mut c_void;
    fn opus_encoder_ctl(encoder: *mut c_void, request: i32, ...) -> i32;
    fn opus_encode(
        encoder: *mut c_void,
        pcm: *const i16,
        frames: i32,
        bytes: *mut u8,
        len: i32,
    ) -> i32;
    fn opus_encoder_destroy(encoder: *mut c_void);
}

struct Encoder(NonNull<c_void>);
impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { opus_encoder_destroy(self.0.as_ptr()) }
    }
}

pub(super) struct Track {
    encoder: Encoder,
    skip: u16,
    length: u64,
    buffer: Vec<Stereo>,
    offsets: Vec<u64>,
    sizes: Vec<u32>,
}

impl Track {
    pub(super) fn new() -> Result<Self> {
        let mut error = 0;
        // SAFETY: create transfers ownership to Encoder. GET_LOOKAHEAD
        // writes one signed 32-bit value and does not retain that pointer.
        let mut delay = 0i32;
        let encoder = unsafe {
            let raw = opus_encoder_create(RATE as i32, 2, APPLICATION_AUDIO, &mut error);
            let encoder = Encoder(
                NonNull::new(raw)
                    .with_context(|| format!("Opus initialization failed ({error})"))?,
            );
            ensure!(
                opus_encoder_ctl(raw, GET_LOOKAHEAD, &mut delay as *mut i32) == 0,
                "Missing Opus delay"
            );
            encoder
        };
        Ok(Self {
            encoder,
            skip: delay.try_into()?,
            length: 0,
            buffer: Vec::with_capacity(PACKET),
            offsets: vec![],
            sizes: vec![],
        })
    }

    pub(super) fn push(
        &mut self,
        at: u64,
        mut pcm: &[Stereo],
        file: &mut impl Write,
        offset: &mut u64,
    ) -> Result<()> {
        ensure!(at == self.length, "Noncontiguous audio samples");
        self.length += pcm.len() as u64;
        while !pcm.is_empty() {
            let n = pcm.len().min(PACKET - self.buffer.len());
            self.buffer.extend_from_slice(&pcm[..n]);
            pcm = &pcm[n..];
            if self.buffer.len() == PACKET {
                self.packet(file, offset)?;
            }
        }
        Ok(())
    }

    fn packet(&mut self, file: &mut impl Write, offset: &mut u64) -> Result<()> {
        let mut packet = [0; 4000];
        // SAFETY: every call has exactly PACKET interleaved stereo frames.
        let n = unsafe {
            opus_encode(
                self.encoder.0.as_ptr(),
                self.buffer.as_ptr().cast(),
                PACKET as i32,
                packet.as_mut_ptr(),
                packet.len() as i32,
            )
        };
        ensure!(n > 0, "Opus encode failed ({n})");
        file.write_all(&packet[..n as usize])?;
        self.sizes.push(n as u32);
        self.offsets.push(*offset);
        *offset += n as u64;
        self.buffer.clear();
        Ok(())
    }

    pub(super) fn finish(
        &mut self,
        expected: u64,
        file: &mut impl Write,
        offset: &mut u64,
    ) -> Result<()> {
        ensure!(
            expected == self.length && expected > 0,
            "Audio and video clocks disagree"
        );
        // Drain the codec delay. The edit list skips priming and stts ends
        // the last packet exactly at the video cut, even for one frame.
        self.length += u64::from(self.skip);
        while self.sizes.len() as u64 * (PACKET as u64) < self.length {
            self.buffer.resize(PACKET, [0, 0]);
            self.packet(file, offset)?;
        }
        Ok(())
    }

    pub(super) fn write_track(&self, boxes: &mut Boxes, duration: u32) {
        let count = self.sizes.len() as u32;
        let last = (self.length - u64::from(count - 1) * PACKET as u64) as u32;
        boxes.atom(b"trak", |b| {
            b.atom(b"tkhd", |b| {
                b.words(&[7, 0, 0, 2, 0, duration, 0, 0, 0, 1 << 24]);
                b.words(&IDENTITY);
                b.words(&[0, 0]);
            });
            b.atom(b"edts", |b| {
                b.atom(b"elst", |b| {
                    b.words(&[0, 1, duration, u32::from(self.skip), 65536])
                })
            });
            b.atom(b"mdia", |b| {
                b.atom(b"mdhd", |b| {
                    b.words(&[1 << 24, 0, 0, 0, 0, RATE]);
                    b.bytes(&self.length.to_be_bytes());
                    b.u32(0x55c40000);
                });
                b.atom(b"hdlr", |b| {
                    b.words(&[0, 0]);
                    b.bytes(b"soun");
                    b.words(&[0, 0, 0]);
                    b.bytes(b"Snipbara\0");
                });
                b.atom(b"minf", |b| {
                    b.atom(b"smhd", |b| b.words(&[0, 0]));
                    b.atom(b"dinf", |b| {
                        b.atom(b"dref", |b| {
                            b.words(&[0, 1]);
                            b.atom(b"url ", |b| b.u32(1));
                        })
                    });
                    b.atom(b"stbl", |b| {
                        b.atom(b"stsd", |b| {
                            b.words(&[0, 1]);
                            b.atom(b"Opus", |b| {
                                b.words(&[0, 1, 0, 0, 2 << 16 | 16, 0, RATE << 16]);
                                b.atom(b"dOps", |b| {
                                    b.bytes(&[0, 2]);
                                    b.u16(self.skip);
                                    b.u32(RATE);
                                    b.bytes(&[0, 0, 0]);
                                });
                            });
                        });
                        b.atom(b"stts", |b| {
                            if count > 1 {
                                b.words(&[0, 2, count - 1, PACKET as u32, 1, last]);
                            } else {
                                b.words(&[0, 1, 1, last]);
                            }
                        });
                        b.atom(b"stsc", |b| b.words(&[0, 1, 1, 1, 1]));
                        b.atom(b"stsz", |b| {
                            b.words(&[0, 0, count]);
                            b.words(&self.sizes);
                        });
                        b.atom(b"co64", |b| {
                            b.words(&[0, count]);
                            for off in &self.offsets {
                                b.bytes(&off.to_be_bytes());
                            }
                        });
                        // Four packets of decoder preroll for random seeks.
                        b.atom(b"sgpd", |b| {
                            b.u32(1 << 24);
                            b.bytes(b"roll");
                            b.words(&[2, 1]);
                            b.u16((-4i16) as u16);
                        });
                        b.atom(b"sbgp", |b| {
                            b.u32(0);
                            b.bytes(b"roll");
                            b.words(&[1, count, 1]);
                        });
                    });
                });
            });
        });
    }
}
