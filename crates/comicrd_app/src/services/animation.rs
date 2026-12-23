//! Animated pages.
//!
//! The core hands out the first picture of a GIF; what makes it move is
//! decoded here, within a budget, because every frame is a whole picture.

use std::{
    io::Cursor,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

use gpui_kit::RenderImage;
use image::{AnimationDecoder as _, Delay, Frame, RgbaImage, codecs::gif::GifDecoder, imageops};

/// What the frames of one page may take. A longer or larger animation keeps
/// its speed and its length but shows fewer pictures.
const BUDGET: usize = 64 * 1024 * 1024;
/// Shown this long when a frame asks for less than 20 ms, as browsers do: such
/// files mean "as fast as sensible", not fifty pictures a second.
const TOO_SHORT: Duration = Duration::from_millis(20);
const USUAL: Duration = Duration::from_millis(100);

/// The frames of an animation, BGRA, as large as they are shown at the most.
pub struct Animation {
    pub frames: Vec<Frame>,
    /// Size to show it at: its own shape, as large as fits the box.
    pub shown: (u32, u32),
}

/// Decodes a GIF for a box of `room` device pixels. `None` when cancelled.
pub fn decode_gif(
    bytes: &[u8],
    room: (u32, u32),
    cancel: &AtomicBool,
) -> Result<Option<Animation>, String> {
    decode_within(bytes, room, BUDGET, cancel)
}

fn decode_within(
    bytes: &[u8],
    room: (u32, u32),
    budget: usize,
    cancel: &AtomicBool,
) -> Result<Option<Animation>, String> {
    let decoder = GifDecoder::new(Cursor::new(bytes)).map_err(|error| error.to_string())?;
    let mut kept: Vec<(RgbaImage, Duration)> = Vec::new();
    let mut shown = room;
    // Every `stride`th picture is kept; it doubles when the budget is full.
    let (mut stride, mut seen) = (1_usize, 0_usize);
    for frame in decoder.into_frames() {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        // An animation that breaks off shows what it has.
        let frame = match frame {
            Ok(frame) => frame,
            Err(_) if !kept.is_empty() => break,
            Err(error) => return Err(error.to_string()),
        };
        let delay = match Duration::from(frame.delay()) {
            short if short < TOO_SHORT => USUAL,
            delay => delay,
        };
        let is_kept = seen.is_multiple_of(stride);
        seen += 1;
        if !is_kept {
            if let Some((_, last)) = kept.last_mut() {
                *last += delay;
            }
            continue;
        }
        let picture = frame.into_buffer();
        shown = fit(picture.dimensions(), room);
        let mut picture = if shown.0 < picture.width() {
            imageops::resize(&picture, shown.0, shown.1, imageops::Triangle)
        } else {
            picture
        };
        for pixel in picture.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
        let most = (budget / picture.len().max(1)).max(1);
        kept.push((picture, delay));
        if kept.len() > most {
            thin_out(&mut kept);
            stride *= 2;
        }
    }
    if kept.is_empty() {
        return Err("the animation has no pictures".to_string());
    }
    let frames = kept
        .into_iter()
        .map(|(picture, delay)| {
            Frame::from_parts(picture, 0, 0, Delay::from_saturating_duration(delay))
        })
        .collect();
    Ok(Some(Animation { frames, shown }))
}

/// Drops every other picture and shows the one before it longer.
fn thin_out(kept: &mut Vec<(RgbaImage, Duration)>) {
    let mut at = 0;
    let mut dropped = Vec::with_capacity(kept.len() / 2);
    kept.retain(|(_, delay)| {
        let keep = at % 2 == 0;
        if !keep {
            dropped.push(*delay);
        }
        at += 1;
        keep
    });
    for ((_, delay), more) in kept.iter_mut().zip(dropped) {
        *delay += more;
    }
}

/// The largest size of `picture`'s shape inside `room`.
fn fit(picture: (u32, u32), room: (u32, u32)) -> (u32, u32) {
    let (width, height) = (u64::from(picture.0.max(1)), u64::from(picture.1.max(1)));
    let (room_width, room_height) = (u64::from(room.0.max(1)), u64::from(room.1.max(1)));
    let (w, h) = if width * room_height >= height * room_width {
        (room_width, (height * room_width + width / 2) / width)
    } else {
        ((width * room_height + height / 2) / height, room_height)
    };
    let whole = |side: u64| u32::try_from(side.max(1)).unwrap_or(u32::MAX);
    (whole(w), whole(h))
}

/// The picture of an animation to show `elapsed` after it began, and how long
/// it stays. A still picture stays for good.
pub fn frame_at(image: &RenderImage, elapsed: Duration) -> (usize, Option<Duration>) {
    let delays: Vec<Duration> = (0..image.frame_count())
        .map(|at| Duration::from(image.delay(at)))
        .collect();
    current(&delays, elapsed)
}

fn current(delays: &[Duration], elapsed: Duration) -> (usize, Option<Duration>) {
    let round: Duration = delays.iter().sum();
    if delays.len() < 2 || round.is_zero() {
        return (0, None);
    }
    let mut at = Duration::from_nanos_u128(elapsed.as_nanos() % round.as_nanos());
    for (index, delay) in delays.iter().enumerate() {
        if at < *delay {
            return (index, Some(*delay - at));
        }
        at -= *delay;
    }
    (0, Some(delays[0]))
}

#[cfg(test)]
pub(crate) mod tests {
    use image::{Rgba, codecs::gif::GifEncoder};

    use super::*;

    /// A GIF of `count` pictures, `delay` ms each.
    pub fn gif(size: (u32, u32), count: u8, delay: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes);
        for at in 0..count {
            let picture = RgbaImage::from_pixel(size.0, size.1, Rgba([at * 20, 90, 200, 255]));
            let delay = Delay::from_numer_denom_ms(delay, 1);
            encoder
                .encode_frame(Frame::from_parts(picture, 0, 0, delay))
                .unwrap();
        }
        drop(encoder);
        bytes
    }

    fn length(animation: &Animation) -> Duration {
        animation
            .frames
            .iter()
            .map(|frame| Duration::from(frame.delay()))
            .sum()
    }

    fn decode(bytes: &[u8], room: (u32, u32), budget: usize) -> Animation {
        decode_within(bytes, room, budget, &AtomicBool::new(false))
            .unwrap()
            .unwrap()
    }

    #[test]
    fn every_picture_is_there_and_small_ones_are_left_to_the_gpu_to_enlarge() {
        let animation = decode(&gif((20, 30), 4, 80), (200, 300), BUDGET);
        assert_eq!(animation.frames.len(), 4);
        assert_eq!(animation.shown, (200, 300));
        assert_eq!(animation.frames[0].buffer().dimensions(), (20, 30));
        assert_eq!(length(&animation), Duration::from_millis(320));
        let shrunk = decode(&gif((200, 300), 2, 80), (50, 90), BUDGET);
        assert_eq!(shrunk.frames[0].buffer().dimensions(), (50, 75));
    }

    #[test]
    fn a_large_animation_shows_fewer_pictures_at_the_same_speed() {
        // Room for three pictures of 20 x 30.
        let budget = 20 * 30 * 4 * 3;
        for count in [3, 4, 7, 12] {
            let animation = decode(&gif((20, 30), count, 50), (20, 30), budget);
            assert!(animation.frames.len() <= 3, "{count}");
            assert_eq!(
                length(&animation),
                Duration::from_millis(50 * u64::from(count)),
                "{count}"
            );
        }
    }

    #[test]
    fn hurried_pictures_get_the_usual_time() {
        let animation = decode(&gif((8, 8), 2, 0), (8, 8), BUDGET);
        assert_eq!(length(&animation), Duration::from_millis(200));
    }

    #[test]
    fn cancelling_and_garbage_yield_nothing() {
        let bytes = gif((8, 8), 2, 50);
        let cancelled = decode_gif(&bytes, (8, 8), &AtomicBool::new(true));
        assert!(cancelled.unwrap().is_none());
        assert!(decode_gif(b"not a gif", (8, 8), &AtomicBool::new(false)).is_err());
    }

    #[test]
    fn the_picture_changes_with_time_and_starts_over() {
        let ms = Duration::from_millis;
        let delays = [ms(100), ms(50), ms(200)];
        assert_eq!(current(&delays, ms(0)), (0, Some(ms(100))));
        assert_eq!(current(&delays, ms(120)), (1, Some(ms(30))));
        assert_eq!(current(&delays, ms(349)), (2, Some(ms(1))));
        assert_eq!(current(&delays, ms(350 + 10)), (0, Some(ms(90))));
        assert_eq!(current(&delays[..1], ms(500)), (0, None));
    }
}
