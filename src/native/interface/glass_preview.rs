use super::surface::WelcomeWallpaper;
use gpui::{ImageFrame, Pixels, RenderImage, Rgba, Size};
use rustyfences::layout::GlassAppearance;
use std::{sync::Arc, time::Duration};

/// A rendered sample of the glass on the bundled wallpaper. The actual glass
/// engine uses desktop capture, which is not the source of this preview.
#[derive(Default)]
pub(super) struct GlassPreview {
    cached: Option<(Scene, Arc<RenderImage>)>,
}

#[derive(Clone, Copy, PartialEq)]
struct Scene {
    viewport: Size<Pixels>,
    panel: Size<Pixels>,
    density: f32,
    tint: Rgba,
    glass: GlassAppearance,
}

impl GlassPreview {
    pub fn image(
        &mut self,
        viewport: Size<Pixels>,
        panel: Size<Pixels>,
        density: f32,
        tint: Rgba,
        glass: GlassAppearance,
        wallpaper: &WelcomeWallpaper,
    ) -> Option<Arc<RenderImage>> {
        let scene = Scene {
            viewport,
            panel,
            density: density.clamp(1.0, 2.0),
            tint,
            glass,
        };
        if let Some((previous, image)) = &self.cached
            && *previous == scene
        {
            return Some(image.clone());
        }
        let image = Arc::new(scene.render(wallpaper)?);
        self.cached = Some((scene, image.clone()));
        Some(image)
    }
}

impl Scene {
    fn render(self, wallpaper: &WelcomeWallpaper) -> Option<RenderImage> {
        let sharp = Texture::new(&wallpaper.sharp)?;
        let frosted = Texture::new(&wallpaper.frosted)?;
        let panel = self.panel.map(f32::from);
        let viewport = self.viewport.map(f32::from);
        if panel.width <= 0.0
            || panel.height <= 0.0
            || viewport.width <= 0.0
            || viewport.height <= 0.0
        {
            return None;
        }
        let width = (panel.width * self.density).ceil() as u32;
        let height = (panel.height * self.density).ceil() as u32;
        let half = [panel.width * 0.5, panel.height * 0.5];
        let scale =
            (viewport.width / sharp.width as f32).max(viewport.height / sharp.height as f32);
        let wallpaper_size = [sharp.width as f32 * scale, sharp.height as f32 * scale];
        let bevel = (half[0].min(half[1]) * 0.68).min(30.0);
        let radius = f32::from(rf_ui::tokens::radius::MEDIUM)
            .min(half[0])
            .min(half[1]);
        let strength = f32::from(self.glass.refraction.min(100)) / 100.0;
        let frost = f32::from(self.glass.frost.min(100)) / 100.0;
        let saturation = 1.0 + f32::from(self.glass.saturation.min(100)) / 160.0;
        let tint = [
            self.tint.b * 255.0,
            self.tint.g * 255.0,
            self.tint.r * 255.0,
        ];
        let mut pixels = Vec::with_capacity(width as usize * height as usize * 4);
        for y in 0..height {
            for x in 0..width {
                let point = [
                    (x as f32 + 0.5) * panel.width / width as f32 - half[0],
                    (y as f32 + 0.5) * panel.height / height as f32 - half[1],
                ];
                let (ray, depth, light) = refract(point, half, radius, bevel, strength);
                let uv = [
                    0.5 + ray[0] / wallpaper_size[0],
                    0.5 + ray[1] / wallpaper_size[1],
                ];
                let detail = sharp.sample(uv);
                let soft = frosted.sample(uv);
                let frost_mix = (frost * (0.18 + 1.52 * (depth / bevel).clamp(0.0, 1.0))).min(1.0);
                let color = std::array::from_fn::<_, 3, _>(|i| mix(detail[i], soft[i], frost_mix));
                let luma = 0.0722 * color[0] + 0.7152 * color[1] + 0.2126 * color[2];
                // Directional reflections and a thin shadow describe the thickness of the rim.
                let glint =
                    (1.0 - depth / 3.8).clamp(0.0, 1.0).powi(2) * (0.16 + 0.69 * light.max(0.0));
                let shade = (1.0 - depth / 8.5).clamp(0.0, 1.0) * (-light).max(0.0) * 0.36;
                for i in 0..3 {
                    let graded = mix(luma, color[i], saturation).clamp(0.0, 255.0);
                    let glazed = mix(graded, tint[i], self.tint.a);
                    pixels.push(mix(glazed * (1.0 - shade), 255.0, glint).round() as u8);
                }
                pixels.push(255);
            }
        }
        let frame = ImageFrame::from_bgra(width, height, pixels, Duration::ZERO).ok()?;
        Some(RenderImage::from_frames([frame]))
    }
}

fn refract(
    point: [f32; 2],
    half: [f32; 2],
    radius: f32,
    bevel: f32,
    strength: f32,
) -> ([f32; 2], f32, f32) {
    let q = [
        point[0].abs() - half[0] + radius,
        point[1].abs() - half[1] + radius,
    ];
    let distance = q[0].max(0.0).hypot(q[1].max(0.0)) + q[0].max(q[1]).min(0.0) - radius;
    let depth = (-distance).max(0.0);
    if depth >= bevel {
        return (point, depth, 0.0);
    }

    // Round the bevel's direction more than the cutout so the bends meet
    // smoothly at the corners, even well inside the visible outline.
    let corner = bevel.max(radius);
    let normal = [
        (point[0].abs() - half[0] + corner).max(0.0) * point[0].signum(),
        (point[1].abs() - half[1] + corner).max(0.0) * point[1].signum(),
    ];
    let length = normal[0].hypot(normal[1]).max(f32::EPSILON);
    let normal = normal.map(|component| component / length);
    let bend = bevel * 2.65 * strength * (1.0 - depth / bevel).powi(3);
    (
        [point[0] - normal[0] * bend, point[1] - normal[1] * bend],
        depth,
        -0.61 * normal[0] - 0.79 * normal[1],
    )
}

struct Texture<'a> {
    bytes: &'a [u8],
    width: usize,
    height: usize,
}

impl<'a> Texture<'a> {
    fn new(image: &'a RenderImage) -> Option<Self> {
        let size = image.size(0);
        Some(Self {
            bytes: image.as_bytes(0)?,
            width: u32::from(size.width) as usize,
            height: u32::from(size.height) as usize,
        })
    }

    fn sample(&self, uv: [f32; 2]) -> [f32; 3] {
        let x = (uv[0] * self.width as f32 - 0.5).clamp(0.0, (self.width - 1) as f32);
        let y = (uv[1] * self.height as f32 - 0.5).clamp(0.0, (self.height - 1) as f32);
        let (left, top) = (x as usize, y as usize);
        let (right, bottom) = (
            (left + 1).min(self.width - 1),
            (top + 1).min(self.height - 1),
        );
        let (dx, dy) = (x.fract(), y.fract());
        let pixel = |x, y, i| f32::from(self.bytes[(y * self.width + x) * 4 + i]);
        std::array::from_fn(|i| {
            mix(
                mix(pixel(left, top, i), pixel(right, top, i), dx),
                mix(pixel(left, bottom, i), pixel(right, bottom, i), dx),
                dy,
            )
        })
    }
}

fn mix(a: f32, b: f32, amount: f32) -> f32 {
    a + (b - a) * amount
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refraction_bends_the_rim_inward_and_leaves_the_center_aligned() {
        let half = [165.0, 54.0];
        let top = [20.0, -52.0];
        let left = [-161.0, 5.0];
        let center = [40.0, 4.0];
        let ray = |point, strength| refract(point, half, 8.0, 30.0, strength).0;
        assert!(ray(top, 0.67)[1] > top[1] + 30.0);
        assert!(ray(left, 0.67)[0] > left[0] + 25.0);
        assert_eq!(ray(center, 0.67), center);
        assert_eq!(ray(top, 0.0), top);
    }
}
