//! Horizontal canvas tiles. Each worker owns disjoint rows of the destination, so
//! no intermediate frame, stitching pass or locks around the pixels are needed.

use tiny_skia::{PixmapMut, Transform};

use crate::{Scene, display::Item, raster, raster_cache::RasterCache};

pub(crate) fn draw(scene: &Scene, dst: &mut PixmapMut<'_>, view: Transform, look: raster::Look, cache: &RasterCache) {
    let (w, h) = (dst.width(), dst.height());
    let items: Vec<_> = scene.visible_canvas_items(view, w, h).collect();
    // Keep short draws on the caller. Wide bands limit the number of times we
    // flatten and stroke paths straddling a boundary, particularly at low zoom.
    let bands = (h / 240).min(6).min((items.len() / 12) as u32);
    let bands = if bands > 1 && w >= 512 {
        bands.min(std::thread::available_parallelism().map_or(1, |n| n.get() as u32))
    } else {
        1
    };
    raster::warm_images(&items, view, look, bands > 1);
    if bands <= 1 {
        // Tiny scenes and small edits are cheaper to draw directly than to
        // allocate and populate coverage for every transient path.
        let cache = (items.len() >= 8).then_some(cache);
        raster::draw_visible(&items, dst, view, look, cache);
        return;
    }
    draw_bands(&items, dst, view, look, cache, bands);
}

fn draw_bands(
    items: &[&Item],
    dst: &mut PixmapMut<'_>,
    view: Transform,
    look: raster::Look,
    cache: &RasterCache,
    bands: u32,
) {
    let (w, h) = (dst.width(), dst.height());
    let rows = h.div_ceil(bands);
    let stride = w as usize * 4;
    let mut buckets = vec![Vec::new(); bands as usize];
    for &item in items {
        let [_, top, _, bottom] = raster::pixel_bounds(item, view);
        for (index, bucket) in buckets.iter_mut().enumerate() {
            let y = index as u32 * rows;
            if bottom >= y as f32 && top <= (y + rows) as f32 {
                bucket.push(item);
            }
        }
    }
    std::thread::scope(|scope| {
        let bytes = &mut dst.data_mut()[..stride * h as usize];
        let mut tiles = bytes.chunks_mut(stride * rows as usize).zip(buckets).enumerate();
        let draw = |index: usize, data: &mut [u8], items: &[&Item]| {
            let height = (data.len() / stride) as u32;
            let mut tile = PixmapMut::from_bytes(data, w, height).unwrap();
            let local = view.post_translate(0., -((index as u32 * rows) as f32));
            raster::draw_visible(items, &mut tile, local, look, Some(cache));
        };
        // The caller paints one band too.
        let (_, (first, items)) = tiles.next().unwrap();
        for (index, (data, bucket)) in tiles {
            if !bucket.is_empty() {
                scope.spawn(move || draw(index, data, &bucket));
            }
        }
        draw(0, first, &items);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use tiny_skia::{Color, Pixmap};

    #[test]
    fn a_translucent_overlap_is_painted_once_across_every_band() {
        let scene = crate::load_str(
            r##"{"elements":[
            {"type":"rectangle","id":"a","x":2,"y":-5,"width":75,"height":110,
             "strokeColor":"transparent","backgroundColor":"#ff0000","fillStyle":"solid","roughness":0},
            {"type":"rectangle","id":"b","x":25,"y":3,"width":60,"height":90,"opacity":50,
             "strokeColor":"transparent","backgroundColor":"#0000ff","fillStyle":"solid","roughness":0}
        ]}"##,
        )
        .unwrap();
        let view = Transform::identity();
        let items: Vec<_> = scene.visible_canvas_items(view, 90, 85).collect();
        assert_eq!(items.len(), 2);
        let mut expected = Pixmap::new(90, 85).unwrap();
        let mut actual = expected.clone();
        raster::draw_items(items.iter().copied(), &mut expected.as_mut(), view, raster::Look::default());
        draw_bands(&items, &mut actual.as_mut(), view, raster::Look::default(), &RasterCache::default(), 6);
        assert!(actual.data() == expected.data());
        assert_ne!(actual.pixel(10, 10), actual.pixel(40, 10));
    }

    #[test]
    fn non_divisible_bands_preserve_paint_order_and_clip_at_seams() {
        let scene = crate::load_str(include_str!("../../../tests/fixtures/synthetic/diagram.excalidraw")).unwrap();
        let (w, h) = (1101, 719);
        let b = scene.bounds().unwrap();
        let scale = (w as f32 / b.width()).min(h as f32 / b.height());
        let view = Transform::from_translate(-b.min_x, -b.min_y).post_scale(scale, scale).post_translate(-3.25, 0.75);
        let items: Vec<_> = scene.visible_canvas_items(view, w, h).collect();
        let look = raster::Look { theme: crate::Theme::Dark };
        let mut reference = Pixmap::new(w, h).unwrap();
        reference.fill(Color::BLACK);
        raster::draw_items(items.iter().copied(), &mut reference.as_mut(), view, look);
        let mut cache = RasterCache::default();
        for bands in [3, 5, 3] {
            cache.prepare(view);
            let mut actual = Pixmap::new(w, h).unwrap();
            actual.fill(Color::BLACK);
            draw_bands(&items, &mut actual.as_mut(), view, look, &cache, bands);
            // tiny-skia rounds antialiased edges differently at local origins.
            // Check every row separately so even a single seam can't be hidden by empty space.
            let stride = w as usize * 4;
            let errors = actual
                .data()
                .chunks_exact(stride)
                .zip(reference.data().chunks_exact(stride))
                .map(|(a, b)| a.iter().zip(b).map(|(x, y)| usize::from(x.abs_diff(*y))).sum::<usize>());
            let (row, error) = errors.enumerate().max_by_key(|&(_, e)| e).unwrap();
            assert!(error < 2 * stride, "{bands} bands, row {row}, total channel error {error}");
        }
    }
}
