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
    menu_bar(badge)
}

#[cfg(not(target_os = "macos"))]
pub(super) fn image(badge: Badge) -> Image<'static> {
    colored(badge)
}

/// White on transparent, not a template that macOS would recolor. Keep the
/// badge in the middle 14 points of the 18-point menu bar image at 2x.
#[cfg(any(target_os = "macos", test))]
fn menu_bar(badge: Badge) -> Image<'static> {
    let mark = tauri::include_image!("icons/menu-white.png");
    badged(mark, badge, [255; 3], 4.0)
}

/// The app's own icon, readable on light and dark taskbars.
#[cfg(any(not(target_os = "macos"), test))]
fn colored(badge: Badge) -> Image<'static> {
    let app: Image<'static> = tauri::include_image!("icons/32x32.png");
    let color = match badge {
        Badge::Problem => [232, 89, 12],
        _ => [47, 158, 68],
    };
    badged(app, badge, color, 0.0)
}

fn badged(app: Image<'static>, badge: Badge, [r, g, b]: [u8; 3], inset: f32) -> Image<'static> {
    if badge == Badge::None {
        return app;
    }
    let width = app.width();
    let scale = (width as f32 - 2.0 * inset) / SIDE;
    let center = |pixel: usize| (pixel as f32 + 0.5 - inset) / scale;
    let coverage = |distance: f32| (0.5 - distance * scale).clamp(0.0, 1.0);
    let mut rgba = app.rgba().to_vec();
    let pixels = rgba.as_chunks_mut::<4>().0;
    for (y, row) in pixels.chunks_exact_mut(width as usize).enumerate() {
        let y = center(y);
        for (x, pixel) in row.iter_mut().enumerate() {
            let distance = shape(badge, center(x), y);
            let alpha = coverage(distance);
            if alpha > 0.0 {
                // The gap keeps the two apart, so they never mix.
                *pixel = [r, g, b, (255.0 * alpha).round() as u8];
            } else {
                let free = 1.0 - coverage(distance - GAP);
                pixel[3] = (f32::from(pixel[3]) * free).round() as u8;
            }
        }
    }
    Image::new_owned(rgba, width, app.height())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn menu_bar_keeps_the_mark_and_badges_white_on_transparent() {
        for badge in [Badge::None, Badge::Running, Badge::Problem] {
            let icon = menu_bar(badge);
            assert_eq!((icon.width(), icon.height()), (36, 36));
            let pixels = icon.rgba().as_chunks::<4>().0;
            for &[r, g, b, alpha] in pixels {
                if alpha != 0 {
                    assert_eq!([r, g, b], [255; 3]);
                }
            }
            let alpha = |x: usize, y: usize| pixels[36 * y + x][3];
            assert_eq!(alpha(0, 0), 0);
            assert_eq!(alpha(18, 18), 0); // Center cutout.
            assert!(alpha(21, 17) > 0);
            // The badge cuts a gap into the mark without filling the background.
            if badge == Badge::None {
                assert_eq!(alpha(26, 26), 0);
                assert!(alpha(21, 21) > 0);
                assert!(alpha(22, 24) > 0);
            } else {
                assert_eq!(alpha(26, 26), 255);
                let (x, y) = if badge == Badge::Running {
                    (21, 21)
                } else {
                    (22, 24)
                };
                assert_eq!(alpha(x, y), 0);
            }
        }
    }

    #[test]
    fn states_differ_by_shape_alone() {
        for draw in [menu_bar, colored] {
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
