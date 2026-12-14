//! MP4 / H.264 playback on a background thread, written entirely in Rust.

use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::Arc;
use std::time::Instant;

use rust_h264::decoder::{Frame, OrderedDecoder};
use rust_h264::nal::{parse_avcc, parse_avcc_config};

/// One frame of a video: where its bytes are, how long, and when it shows.
#[derive(Clone, Copy)]
struct Sample {
    start: usize,
    len: usize,
    time: f64,
    sync: bool,
}

/// The video track: its bytes, decoder settings and frames.
struct Track {
    data: Vec<u8>,
    config: Vec<u8>,
    samples: Vec<Sample>,
}

/// A decoded picture ready to show, with the time it belongs to.
pub struct Picture {
    pub time: f64,
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<u8>,
}

/// A video being played: the track, the position, and a background thread that decodes frames.
pub struct Player {
    track: Arc<Track>,
    pub duration: f64,
    pub playing: bool,
    /// Playback position in seconds when `since` was taken.
    base: f64,
    since: Instant,
    frames: Receiver<Picture>,
    waiting: Option<Picture>,
    need_first: bool,
}

impl Player {
    /// Opens an MP4 and finds its video track.
    pub fn open(data: Vec<u8>) -> Result<Player, String> {
        let mp4 = re_mp4::Mp4::read_bytes(&data).map_err(|e| format!("not a playable MP4: {e}"))?;
        let track = mp4
            .tracks()
            .values()
            .find(|t| matches!(t.kind, Some(re_mp4::TrackKind::Video)))
            .ok_or("the file has no video track")?;
        let codec = track.codec_string(&mp4).unwrap_or_default();
        if !codec.starts_with("avc") {
            return Err(format!("the video uses {codec}, which the built-in player does not read"));
        }
        let config = track.raw_codec_config(&mp4).ok_or("the video has no decoder settings")?;
        // A sample the file does not really hold (or whose place overflows) is left out.
        let samples: Vec<Sample> = track
            .samples
            .iter()
            .filter_map(|s| {
                let (start, len) = sample_range(s.offset, s.size as u64, data.len())?;
                Some(Sample {
                    start,
                    len,
                    time: s.composition_timestamp as f64 / s.timescale.max(1) as f64,
                    sync: s.is_sync,
                })
            })
            .collect();
        if samples.is_empty() {
            return Err("the video is empty".into());
        }
        let duration = track.duration as f64 / track.timescale.max(1) as f64;
        let track = Arc::new(Track { data, config, samples });
        let frames = spawn(track.clone(), 0.0);
        Ok(Player {
            track,
            duration,
            playing: false,
            base: 0.0,
            since: Instant::now(),
            frames,
            waiting: None,
            need_first: true,
        })
    }

    /// The current playing position in seconds.
    pub fn position(&self) -> f64 {
        let t = if self.playing {
            self.base + self.since.elapsed().as_secs_f64()
        } else {
            self.base
        };
        t.min(self.duration)
    }

    /// Plays or pauses (and starts again from the beginning if it had ended).
    pub fn toggle(&mut self) {
        if !self.playing && self.position() >= self.duration - 0.05 {
            self.seek(0.0);
        }
        self.base = self.position();
        self.since = Instant::now();
        self.playing = !self.playing;
    }

    /// Jumps to a time and restarts decoding from there.
    pub fn seek(&mut self, to: f64) {
        let to = to.clamp(0.0, self.duration);
        self.base = to;
        self.since = Instant::now();
        self.waiting = None;
        self.need_first = true;
        // Replacing the receiver stops the old decoding thread.
        self.frames = spawn(self.track.clone(), to);
    }

    /// The newest picture due at the current time, if it changed.
    pub fn due(&mut self) -> Option<Picture> {
        let now = self.position();
        let mut out = None;
        loop {
            let next = self.waiting.take().or_else(|| self.frames.try_recv().ok());
            let Some(p) = next else { break };
            if self.need_first || p.time <= now {
                self.need_first = false;
                out = Some(p);
            } else {
                self.waiting = Some(p);
                break;
            }
        }
        if self.playing && now >= self.duration {
            self.base = self.duration;
            self.playing = false;
        }
        out
    }
}

/// Starts the decoding thread from a time; it sends finished pictures back over a channel.
fn spawn(track: Arc<Track>, from: f64) -> Receiver<Picture> {
    let (tx, rx) = sync_channel::<Picture>(8);
    std::thread::spawn(move || {
        let Ok(config) = parse_avcc_config(&track.config) else { return };
        let mut decoder: OrderedDecoder<f64> = OrderedDecoder::with_max_depth(4);
        for nal in config.sps_nals.iter().chain(config.pps_nals.iter()) {
            let _ = decoder.decode_nal_with_meta(nal, 0.0);
        }
        // Start at the last key frame at or before the wanted time.
        let first = track
            .samples
            .iter()
            .rposition(|s| s.sync && s.time <= from)
            .unwrap_or(0);
        for s in &track.samples[first..] {
            let bytes = &track.data[s.start..s.start + s.len];
            for nal in parse_avcc(bytes, config.length_size) {
                if let Ok(out) = decoder.decode_nal_with_meta(&nal, s.time) {
                    for (frame, time) in out {
                        if time + 0.001 >= from && !send(&tx, &frame, time) {
                            return;
                        }
                    }
                }
            }
        }
        for (frame, time) in decoder.flush_with_meta() {
            if !send(&tx, &frame, time) {
                return;
            }
        }
    });
    rx
}

/// Where a sample lies in a file of `file_len` bytes, as `(start, length)`, or `None` if
/// it runs past the end of the file or its place cannot be worked out without overflow
/// (a file can claim any offset and size; on 32-bit phones a sum can wrap).
fn sample_range(offset: u64, size: u64, file_len: usize) -> Option<(usize, usize)> {
    let end = offset.checked_add(size)?;
    (end <= file_len as u64).then(|| (offset as usize, size as usize))
}

/// The bytes of a decoded picture of `w` by `h` (three to a pixel), or `None` if that is
/// more than a picture may hold or overflows: a stream can claim any size it likes.
fn rgb_size(w: usize, h: usize) -> Option<usize> {
    let pixels = w.checked_mul(h)?;
    if pixels as u64 > crate::media::MAX_PIXELS {
        return None;
    }
    pixels.checked_mul(3)
}

/// Converts a decoded frame and sends it; false once nobody is listening. A frame of
/// an impossible size is skipped.
fn send(tx: &SyncSender<Picture>, frame: &Frame, time: f64) -> bool {
    match convert(frame, time) {
        Some(picture) => tx.send(picture).is_ok(),
        None => true,
    }
}

/// BT.601 YUV to RGB.
fn convert(f: &Frame, time: f64) -> Option<Picture> {
    let (w, h) = (f.width as usize, f.height as usize);
    let size = rgb_size(w, h)?;
    let cw = f.chroma_width() as usize;
    let ch = f.chroma_height() as usize;
    let sample = |plane: &[u8], i: usize| (f.sample(plane, i) >> (f.bit_depth - 8)) as i32;
    let mut rgb = vec![0u8; size];
    for y in 0..h {
        let cy = y * ch / h.max(1);
        for x in 0..w {
            let cx = x * cw / w.max(1);
            let c = 298 * (sample(&f.y, y * w + x) - 16);
            let d = sample(&f.u, cy * cw + cx) - 128;
            let e = sample(&f.v, cy * cw + cx) - 128;
            let o = (y * w + x) * 3;
            rgb[o] = ((c + 409 * e + 128) >> 8).clamp(0, 255) as u8;
            rgb[o + 1] = ((c - 100 * d - 208 * e + 128) >> 8).clamp(0, 255) as u8;
            rgb[o + 2] = ((c + 516 * d + 128) >> 8).clamp(0, 255) as u8;
        }
    }
    Some(Picture { time, width: w, height: h, rgb })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sample_that_overflows_or_runs_off_the_file_is_left_out() {
        assert_eq!(sample_range(10, 20, 100), Some((10, 20)));
        assert_eq!(sample_range(80, 20, 100), Some((80, 20)));
        assert_eq!(sample_range(81, 20, 100), None, "past the end");
        // These sums wrap in 32 or 64 bits: the old check `start + len <= data.len()` was fooled.
        assert_eq!(sample_range(u64::MAX - 5, 20, 100), None);
        assert_eq!(sample_range(u32::MAX as u64 - 5, 20, 100), None);
        assert_eq!(sample_range(0, u64::MAX, 100), None);
    }

    #[test]
    fn a_frame_of_an_impossible_size_is_not_made() {
        assert_eq!(rgb_size(1920, 1080), Some(1920 * 1080 * 3));
        assert_eq!(rgb_size(usize::MAX, 2), None);
        assert_eq!(rgb_size(100_000, 100_000), None);
        assert_eq!(rgb_size(0, 0), Some(0));
    }
}
