//! The icon in the menu bar or tray. A disc marks a running node and a
//! triangle one that needs attention, so that color is not needed to tell.

use tauri::image::Image;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Badge {
    None,
    Running,
    Problem,
}

/// Side of the drawing that all coordinates refer to.
const SIDE: f32 = 32.0;

/// Free space around the badge.
const GAP: f32 = 2.0;

#[cfg(target_os = "macos")]
pub(super) fn image(badge: Badge) -> Image<'static> {
    template(badge)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn image(badge: Badge) -> Image<'static> {
    colored(badge)
}

/// The app's mark in black, which macOS recolors to match the menu bar. Twice
/// the 18 points that it is shown at, always the full height of the image. So
/// the drawing takes only the middle 14, to be as large as other icons there.
#[cfg(any(target_os = "macos", test))]
fn template(badge: Badge) -> Image<'static> {
    const PIXELS: u32 = 36;
    const DRAWN: u32 = 28;
    let scale = DRAWN as f32 / SIDE;
    let spread = PIXELS as f32 / DRAWN as f32;
    let place = |at: f32| (at - SIDE / 2.0) * spread + SIDE / 2.0;
    let mut rgba = Vec::with_capacity((PIXELS * PIXELS * 4) as usize);
    for (x, y) in points(PIXELS, PIXELS) {
        let (x, y) = (place(x), place(y));
        let mark = coverage(mark(x, y), scale) * free(badge, x, y, scale);
        let alpha = mark.max(coverage(shape(badge, x, y), scale));
        rgba.extend([0, 0, 0, byte(alpha)]);
    }
    Image::new_owned(rgba, PIXELS, PIXELS)
}

/// The app's own icon, readable on light and dark taskbars.
#[cfg(any(not(target_os = "macos"), test))]
fn colored(badge: Badge) -> Image<'static> {
    let app: Image<'static> = tauri::include_image!("icons/32x32.png");
    let color = match badge {
        Badge::Problem => [232, 89, 12],
        _ => [47, 158, 68],
    };
    let (width, height) = (app.width(), app.height());
    let scale = width as f32 / SIDE;
    let mut rgba = Vec::with_capacity(app.rgba().len());
    for ((x, y), pixel) in points(width, height).zip(app.rgba().as_chunks::<4>().0) {
        let badge_alpha = coverage(shape(badge, x, y), scale);
        if badge_alpha > 0.0 {
            // The gap keeps the two apart, so they never mix.
            rgba.extend(color);
            rgba.push(byte(badge_alpha));
        } else {
            let alpha = f32::from(pixel[3]) / 255.0 * free(badge, x, y, scale);
            rgba.extend([pixel[0], pixel[1], pixel[2], byte(alpha)]);
        }
    }
    Image::new_owned(rgba, width, height)
}

/// The middle of every pixel, row by row.
fn points(width: u32, height: u32) -> impl Iterator<Item = (f32, f32)> {
    let scale = SIDE / width as f32;
    (0..height).flat_map(move |y| {
        (0..width).map(move |x| ((x as f32 + 0.5) * scale, (y as f32 + 0.5) * scale))
    })
}

/// How much of a pixel lies inside a shape at `distance` from its edge.
fn coverage(distance: f32, scale: f32) -> f32 {
    (0.5 - distance * scale).clamp(0.0, 1.0)
}

fn free(badge: Badge, x: f32, y: f32, scale: f32) -> f32 {
    1.0 - coverage(shape(badge, x, y) - GAP, scale)
}

fn byte(alpha: f32) -> u8 {
    (alpha * 255.0).round() as u8
}

/// Distance to the edge of the badge at the lower right, negative inside.
fn shape(badge: Badge, x: f32, y: f32) -> f32 {
    match badge {
        Badge::None => f32::INFINITY,
        Badge::Running => (x - 25.0).hypot(y - 25.0) - 6.0,
        Badge::Problem => {
            let (dx, dy) = ((x - 25.0).abs(), y - 26.0);
            let side = dx * 0.75_f32.sqrt() - dy * 0.5;
            dy.max(side) - 3.6
        }
    }
}

/// Distance to the edge of the mark that the launcher shows: eight strokes
/// with round ends, turned by 45 degrees.
#[cfg(any(target_os = "macos", test))]
fn mark(x: f32, y: f32) -> f32 {
    /// Where a stroke lies across its direction, its start, and its end.
    const STROKES: [(f32, f32, f32); 4] = [
        (11.0, 3.0, 16.25),
        (11.0, 25.75, 29.0),
        (21.0, 3.0, 6.25),
        (21.0, 15.75, 29.0),
    ];
    const WIDTH: f32 = 3.5;
    let half = 0.5_f32.sqrt();
    let (dx, dy) = (x - 16.0, y - 16.0);
    let (u, v) = (16.0 + (dx + dy) * half, 16.0 + (dy - dx) * half);
    let stroke = |along: f32, across: f32, (at, start, end): (f32, f32, f32)| {
        (along - along.clamp(start, end)).hypot(across - at)
    };
    STROKES
        .into_iter()
        // The upright strokes are the level ones, mirrored.
        .map(|(at, start, end)| {
            let level = stroke(u, v, (at, start, end));
            let upright = stroke(v, u, (at, SIDE - end, SIDE - start));
            level.min(upright)
        })
        .fold(f32::INFINITY, f32::min)
        - WIDTH / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn states_differ_by_shape_alone() {
        for draw in [template, colored] {
            let alpha = |badge| {
                let image = draw(badge);
                assert_eq!(
                    image.rgba().len(),
                    (image.width() * image.height() * 4) as usize
                );
                image
                    .rgba()
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|pixel| pixel[3])
                    .collect::<Vec<_>>()
            };
            let [none, running, problem] = [Badge::None, Badge::Running, Badge::Problem].map(alpha);
            assert!(none.contains(&255));
            assert_ne!(none, running);
            assert_ne!(none, problem);
            assert_ne!(running, problem);
        }
    }
}
