use image::DynamicImage;
use image::imageops::FilterType;

const MAX_SIDE: u32 = 1600;
const MAX_DIMENSION: u32 = 16_384;
const MAX_DECODE_BYTES: u64 = 512 * 1024 * 1024;

pub(crate) fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    use image::codecs::{bmp, gif, jpeg, png, tiff, webp};
    use image::{ImageDecoder, ImageFormat};

    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_DECODE_BYTES);
    let reader = std::io::Cursor::new(bytes);
    let mut decoder: Box<dyn ImageDecoder + '_> = match image::guess_format(bytes).ok()? {
        ImageFormat::Png => Box::new(png::PngDecoder::with_limits(reader, limits.clone()).ok()?),
        ImageFormat::Jpeg => Box::new(jpeg::JpegDecoder::new(reader).ok()?),
        ImageFormat::Gif => Box::new(gif::GifDecoder::new(reader).ok()?),
        ImageFormat::WebP => Box::new(webp::WebPDecoder::new(reader).ok()?),
        ImageFormat::Bmp => Box::new(bmp::BmpDecoder::new(reader).ok()?),
        ImageFormat::Tiff => Box::new(tiff::TiffDecoder::new(reader).ok()?),
        _ => return None,
    };
    limits.reserve(decoder.total_bytes()).ok()?;
    decoder.set_limits(limits).ok()?;
    DynamicImage::from_decoder(decoder).ok()
}

pub(crate) struct Picture {
    pub width: usize,
    pub height: usize,
    pub rgb: Vec<[f32; 3]>,
}

impl Picture {
    pub(crate) fn decode(bytes: &[u8]) -> Option<Picture> {
        decode(bytes).map(|image| Picture::of(&image))
    }

    pub(crate) fn of(image: &DynamicImage) -> Picture {
        let scaled;
        let image = if image.width().max(image.height()) > MAX_SIDE {
            scaled = image.resize(MAX_SIDE, MAX_SIDE, FilterType::Triangle);
            &scaled
        } else {
            image
        };
        let rgba = image.to_rgba8();
        let rgb = rgba
            .pixels()
            .map(|pixel| {
                let [r, g, b, a] = pixel.0;
                let alpha = f32::from(a) / 255.;
                let over_white = |channel: u8| f32::from(channel) * alpha + 255. * (1. - alpha);
                [over_white(r), over_white(g), over_white(b)]
            })
            .collect();
        Picture {
            width: rgba.width() as usize,
            height: rgba.height() as usize,
            rgb,
        }
    }

    pub(crate) fn luma(&self) -> Vec<f32> {
        self.rgb.iter().map(|&pixel| luma(pixel)).collect()
    }
}

pub(crate) fn luma([r, g, b]: [f32; 3]) -> f32 {
    0.299 * r + 0.587 * g + 0.114 * b
}

pub(crate) fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let [dr, dg, db] = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (dr * dr + dg * dg + db * db).sqrt()
}

pub(crate) fn median(values: &mut [f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    let middle = values.len() / 2;
    let (_, value, _) = values.select_nth_unstable_by(middle, f32::total_cmp);
    Some(*value)
}

pub(crate) fn median_colour(colours: impl Iterator<Item = [f32; 3]>) -> Option<[f32; 3]> {
    let mut channels: [Vec<f32>; 3] = Default::default();
    for colour in colours {
        for (channel, value) in channels.iter_mut().zip(colour) {
            channel.push(value);
        }
    }
    let [r, g, b] = &mut channels;
    Some([median(r)?, median(g)?, median(b)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_in_another_format_is_refused() {
        let mut png = Vec::new();
        image::RgbImage::from_pixel(1, 1, image::Rgb([255, 0, 0]))
            .write_with_encoder(image::codecs::png::PngEncoder::new(&mut png))
            .unwrap();
        assert!(Picture::decode(&png).is_some());
        let (width, height) = (1u32, 1u32);
        let rgb_in_srgb = [3, 0];
        let one_red_pixel = [0xfe, 255, 0, 0];
        let end_marker = [0, 0, 0, 0, 0, 0, 0, 1];
        let mut qoi = b"qoif".to_vec();
        qoi.extend(width.to_be_bytes());
        qoi.extend(height.to_be_bytes());
        qoi.extend(rgb_in_srgb);
        qoi.extend(one_red_pixel);
        qoi.extend(end_marker);
        assert_eq!(
            image::guess_format(&qoi).ok(),
            Some(image::ImageFormat::Qoi)
        );
        assert!(Picture::decode(&qoi).is_none());
    }
}
