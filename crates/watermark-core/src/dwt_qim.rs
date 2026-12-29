//! 奇偶 QIM 使用一级 Haar 高频载波读取旧媒体，三级金字塔的粗尺度细节用于几何恢复。
//! Parity QIM uses first-level Haar details for older media and coarse three-level pyramid details for geometric recovery.
use image::RgbaImage;

use crate::dct::{apply_luma_delta, read_luma_block, rgba_luma};
use crate::sync::AffineTransform;

const BLOCK: usize = 8;
/// 配置 0 保留一级高频系数位置。
/// Profile 0 preserves the first-level high-frequency pair.
pub const QIM_PROFILE_LEGACY: u8 = 0;
/// 配置 1 在最粗尺度量化方向差。
/// Profile 1 quantizes the coarsest directional difference.
pub const QIM_PROFILE_PYRAMID: u8 = 1;
/// 配置 2 复用金字塔载波，交织由正文路由处理。
/// Profile 2 reuses the pyramid carrier with interleaving handled in body routing.
pub const QIM_PROFILE_INTERLEAVED: u8 = 2;
/// 配置 3 使用金字塔载波并配合同步导频。
/// Profile 3 pairs the pyramid carrier with a synchronization pilot.
pub const QIM_PROFILE_SYNC: u8 = 3;
const LEGACY_COEFF_A: (usize, usize) = (5, 1);
const LEGACY_COEFF_B: (usize, usize) = (1, 5);
const PYRAMID_COEFF_A: (usize, usize) = (1, 0);
const PYRAMID_COEFF_B: (usize, usize) = (0, 1);
const PYRAMID_STEP_MULTIPLIER: f32 = 0.58;

/// 每种物理载波只探测一次，完整头中的配置决定正文路由。
/// Probe each physical carrier once. The recovered profile selects the body route.
pub(crate) const HEADER_CARRIERS: [u8; 2] = [QIM_PROFILE_PYRAMID, QIM_PROFILE_LEGACY];

/// 仅配置 1 到 3 共用金字塔载波，解析公开头时拒绝未知配置。
/// Only profiles 1 through 3 share the pyramid carrier. Public header parsing rejects unknown profiles.
pub(crate) fn uses_pyramid_carrier(profile: u8) -> bool {
    matches!(profile, QIM_PROFILE_PYRAMID | QIM_PROFILE_INTERLEAVED | QIM_PROFILE_SYNC)
}

/// 奇偶判决附带范围为 `[0.05, 1.0]` 的投票权重，靠近量化中心时权重较大。
/// Parity decisions carry a vote weight in `[0.05, 1.0]` that increases near quantization centers.
#[derive(Debug, Clone, Copy)]
pub struct BitObservation {
    pub bit: bool,
    pub confidence: f32,
}

/// 按块坐标读取完整的 8×8 旧版载波。
/// Reads a complete legacy 8×8 block at block coordinates.
pub fn read_bit(image: &RgbaImage, block_x: u32, block_y: u32, step: f32) -> BitObservation {
    read_bit_with_profile(image, block_x, block_y, step, QIM_PROFILE_LEGACY)
}

/// 调用方保证整块在图内。金字塔步长乘 0.58 后至少为 1。
/// The caller supplies an in-bounds block. Pyramid steps scale by 0.58 with a minimum of 1.
pub fn read_bit_with_profile(
    image: &RgbaImage,
    block_x: u32,
    block_y: u32,
    step: f32,
    profile: u8,
) -> BitObservation {
    // 不能仅凭块接近纯白或纯黑就把它当作旋转补边，因为正常照片、JPEG 压缩和缩放重采样都可能产生这类有效载荷块；补边应在几何层按边界连通性处理。
    // A block must not be treated as rotation padding merely because it is nearly white or black, since normal photos, JPEG compression, and resize resampling can all produce valid payload blocks of that kind; padding belongs in the geometry layer where boundary connectivity is known.
    read_bit_at_pixel(
        image,
        block_x * BLOCK as u32,
        block_y * BLOCK as u32,
        step,
        profile,
    )
}

// 直接读取任意像素起点，避免裁剪相位扫描为每个小块分配临时图像；方向系数仍按原 Haar 运算顺序计算，以保留历史判决边界。
// Read arbitrary pixel origins directly to avoid allocating a temporary image for every crop-phase block; directional coefficients keep the original Haar operation order to preserve historical decision boundaries.
pub(crate) fn read_bit_at_pixel(
    image: &RgbaImage,
    pixel_x: u32,
    pixel_y: u32,
    step: f32,
    profile: u8,
) -> BitObservation {
    observe_difference(
        read_difference_at_pixel(image, pixel_x, pixel_y, profile),
        step,
        profile,
    )
}

pub(crate) fn read_difference_at_pixel(
    image: &RgbaImage,
    pixel_x: u32,
    pixel_y: u32,
    profile: u8,
) -> f32 {
    directional_difference(
        |x, y| {
            let pixel = image.get_pixel(pixel_x + x as u32, pixel_y + y as u32);
            rgba_luma(pixel)
        },
        profile,
    )
}

// 逐级两两平均保持完整 Haar 的浮点运算顺序，避免临界位翻转。
// Pairwise means follow the full Haar operation order to preserve bit decisions near thresholds.
fn directional_difference(mut sample: impl FnMut(usize, usize) -> f32, profile: u8) -> f32 {
    let mut quadrants = [[0.0_f32; 2]; 2];
    if uses_pyramid_carrier(profile) {
        for (qy, row) in quadrants.iter_mut().enumerate() {
            for (qx, mean) in row.iter_mut().enumerate() {
                let mut averages = [[0.0_f32; 2]; 2];
                for (y, average_row) in averages.iter_mut().enumerate() {
                    for (x, value) in average_row.iter_mut().enumerate() {
                        let px = qx * 4 + x * 2;
                        let py = qy * 4 + y * 2;
                        let upper = (sample(px, py) + sample(px + 1, py)) * 0.5;
                        let lower = (sample(px, py + 1) + sample(px + 1, py + 1)) * 0.5;
                        *value = (upper + lower) * 0.5;
                    }
                }
                let upper = (averages[0][0] + averages[0][1]) * 0.5;
                let lower = (averages[1][0] + averages[1][1]) * 0.5;
                *mean = (upper + lower) * 0.5;
            }
        }
    } else {
        for (y, row) in quadrants.iter_mut().enumerate() {
            for (x, value) in row.iter_mut().enumerate() {
                *value = sample(x + 2, y + 2);
            }
        }
    }
    let horizontal = ((quadrants[0][0] - quadrants[0][1]) * 0.5
        + (quadrants[1][0] - quadrants[1][1]) * 0.5)
        * 0.5;
    let vertical = ((quadrants[0][0] + quadrants[0][1]) * 0.5
        - (quadrants[1][0] + quadrants[1][1]) * 0.5)
        * 0.5;
    horizontal - vertical
}

// 旧版即使只用中心系数也采样全部 64 点，任一点越出源图即放弃该块。
// Even legacy observations sample all 64 pixels to reject any block crossing the source boundary.
pub(crate) fn read_transformed_bit(
    image: &RgbaImage,
    transform: &AffineTransform,
    pixel_x: u32,
    pixel_y: u32,
    step: f32,
    profile: u8,
) -> Option<BitObservation> {
    if pixel_x.checked_add(BLOCK as u32)? > transform.output_width()
        || pixel_y.checked_add(BLOCK as u32)? > transform.output_height()
    {
        return None;
    }
    let mut block = [[0.0_f32; BLOCK]; BLOCK];
    for (y, row) in block.iter_mut().enumerate() {
        for (x, value) in row.iter_mut().enumerate() {
            *value = transform.sample_luma(
                image,
                (pixel_x + x as u32) as f32,
                (pixel_y + y as u32) as f32,
            )?;
        }
    }
    Some(observe_luma_block(block, step, profile))
}

/// 在图内完整的 8×8 块上用旧版步长写入奇偶位。
/// Writes parity with the legacy step into a complete in-bounds 8×8 block.
pub fn write_bit(image: &mut RgbaImage, block_x: u32, block_y: u32, bit: bool, step: f32) {
    write_bit_with_profile(image, block_x, block_y, bit, step, QIM_PROFILE_LEGACY);
}

/// 完整块的系数差移至最近的目标奇偶格点，读写共用步长规则。
/// Moves a complete block’s coefficient difference to the nearest target parity using the reader’s step rule.
pub fn write_bit_with_profile(
    image: &mut RgbaImage,
    block_x: u32,
    block_y: u32,
    bit: bool,
    step: f32,
    profile: u8,
) {
    let original = read_luma_block(image, block_x, block_y);
    let mut coeffs = forward_profile(original, profile);
    let (coeff_a, coeff_b) = coefficient_pair(profile);
    let difference = coeffs[coeff_a.1][coeff_a.0] - coeffs[coeff_b.1][coeff_b.0];
    let step = effective_step(step, profile);
    let normalized = difference / step;
    let rounded = normalized.round() as i32;
    let wanted_parity = i32::from(bit);
    let target_integer = if rounded.rem_euclid(2) == wanted_parity {
        rounded
    } else {
        let lower = rounded - 1;
        let upper = rounded + 1;
        if (normalized - lower as f32).abs() <= (normalized - upper as f32).abs() {
            lower
        } else {
            upper
        }
    };
    let target_difference = target_integer as f32 * step;
    let correction = (target_difference - difference) / 2.0;

    // 在配置所选的一对方向平衡系数上执行奇偶 QIM，是为了让新媒体使用粗尺度方向细节抵抗旋转和重采样，同时仍能按原一级高频配置读取历史媒体。
    // Applying parity QIM to a profile-selected balanced directional pair lets new media use coarse-scale details against rotation and resampling while preserving the original one-level high-frequency reader for historical media.
    coeffs[coeff_a.1][coeff_a.0] += correction;
    coeffs[coeff_b.1][coeff_b.0] -= correction;

    let modified = inverse_profile(coeffs, profile);
    apply_luma_delta(image, block_x, block_y, &original, &modified);
}

fn observe_luma_block(block: [[f32; BLOCK]; BLOCK], step: f32, profile: u8) -> BitObservation {
    let difference = directional_difference(|x, y| block[y][x], profile);
    observe_difference(difference, step, profile)
}

// 缓存未量化的系数差后可复用不同步长的投票，避免压缩恢复在相同像素上反复执行变换。
// Caching the unquantized coefficient difference lets step-adaptive votes reuse the same pixels without repeating transforms during compression recovery.
pub(crate) fn observe_difference(difference: f32, step: f32, profile: u8) -> BitObservation {
    let normalized = difference / effective_step(step, profile);
    let nearest = normalized.round();
    let bit = (nearest as i32).rem_euclid(2) == 1;
    let confidence = (1.0 - (normalized - nearest).abs() * 2.0).clamp(0.05, 1.0);
    BitObservation { bit, confidence }
}

fn effective_step(step: f32, profile: u8) -> f32 {
    if !step.is_finite() || step <= 0.0 {
        return 1.0;
    }
    if uses_pyramid_carrier(profile) {
        // 0.58 而不是更大的乘数，是因为公开头仍用固定 HEADER_STEP、自动降强度只降正文；过大的金字塔步长会让典型照片卡在 40 dB 门槛之下无法保存。
        // 0.58 rather than a larger multiplier because the public header still uses a fixed HEADER_STEP while auto-backoff only reduces body strength; a larger pyramid step leaves typical photos below the 40 dB save gate.
        (step * PYRAMID_STEP_MULTIPLIER).max(1.0)
    } else {
        step.max(1.0)
    }
}

fn coefficient_pair(profile: u8) -> ((usize, usize), (usize, usize)) {
    if uses_pyramid_carrier(profile) {
        // 最粗尺度的水平与垂直细节在缩放、插值和轻微旋转后仍保留稳定方向能量，因此比原一级高频载波更适合几何恢复。
        // Coarsest-scale horizontal and vertical details retain stable directional energy after resizing, interpolation, and small rotations, making them better suited to geometric recovery than the original one-level high-frequency carrier.
        (PYRAMID_COEFF_A, PYRAMID_COEFF_B)
    } else {
        (LEGACY_COEFF_A, LEGACY_COEFF_B)
    }
}

fn forward_profile(values: [[f32; BLOCK]; BLOCK], profile: u8) -> [[f32; BLOCK]; BLOCK] {
    if uses_pyramid_carrier(profile) {
        forward_haar_pyramid(values)
    } else {
        forward_haar_level(values)
    }
}

fn inverse_profile(values: [[f32; BLOCK]; BLOCK], profile: u8) -> [[f32; BLOCK]; BLOCK] {
    if uses_pyramid_carrier(profile) {
        inverse_haar_pyramid(values)
    } else {
        inverse_haar_level(values)
    }
}

fn forward_haar_level(mut values: [[f32; BLOCK]; BLOCK]) -> [[f32; BLOCK]; BLOCK] {
    forward_haar_region(&mut values, BLOCK);
    values
}

fn inverse_haar_level(mut values: [[f32; BLOCK]; BLOCK]) -> [[f32; BLOCK]; BLOCK] {
    inverse_haar_region(&mut values, BLOCK);
    values
}

fn forward_haar_pyramid(mut values: [[f32; BLOCK]; BLOCK]) -> [[f32; BLOCK]; BLOCK] {
    let mut size = BLOCK;
    while size >= 2 {
        forward_haar_region(&mut values, size);
        size /= 2;
    }
    values
}

fn inverse_haar_pyramid(mut values: [[f32; BLOCK]; BLOCK]) -> [[f32; BLOCK]; BLOCK] {
    let mut size = 2;
    while size <= BLOCK {
        inverse_haar_region(&mut values, size);
        size *= 2;
    }
    values
}

// 先行后列，将相邻 a、b 分为均值 (a+b)/2 和细节 (a−b)/2。
// Process rows then columns, splitting neighbors into mean (a+b)/2 and detail (a−b)/2.
fn forward_haar_region(values: &mut [[f32; BLOCK]; BLOCK], size: usize) {
    let half = size / 2;
    let mut row_pass = *values;
    for y in 0..size {
        for pair in 0..half {
            let left = values[y][pair * 2];
            let right = values[y][pair * 2 + 1];
            row_pass[y][pair] = (left + right) * 0.5;
            row_pass[y][pair + half] = (left - right) * 0.5;
        }
    }
    for x in 0..size {
        for pair in 0..half {
            let top = row_pass[pair * 2][x];
            let bottom = row_pass[pair * 2 + 1][x];
            values[pair][x] = (top + bottom) * 0.5;
            values[pair + half][x] = (top - bottom) * 0.5;
        }
    }
}

// 先列后行，以均值加减细节恢复原相邻样本。
// Reconstruct neighbors as mean plus and minus detail, processing columns before rows.
fn inverse_haar_region(values: &mut [[f32; BLOCK]; BLOCK], size: usize) {
    let half = size / 2;
    let mut column_pass = *values;
    for x in 0..size {
        for pair in 0..half {
            let average = values[pair][x];
            let detail = values[pair + half][x];
            column_pass[pair * 2][x] = average + detail;
            column_pass[pair * 2 + 1][x] = average - detail;
        }
    }
    for y in 0..size {
        for pair in 0..half {
            let average = column_pass[y][pair];
            let detail = column_pass[y][pair + half];
            values[y][pair * 2] = average + detail;
            values[y][pair * 2 + 1] = average - detail;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{imageops::FilterType, Rgba, RgbaImage};

    #[test]
    fn direct_directional_reads_match_full_haar_at_every_pixel_phase() {
        let image = RgbaImage::from_fn(24, 24, |x, y| {
            Rgba([
                ((x * 47 + y * 61) % 256) as u8,
                ((x * 89 + y * 23) % 256) as u8,
                ((x * 17 + y * 97) % 256) as u8,
                255,
            ])
        });
        for profile in [QIM_PROFILE_LEGACY, QIM_PROFILE_PYRAMID] {
            for y in 0..8 {
                for x in 0..8 {
                    let view = image::imageops::crop_imm(&image, x, y, 8, 8).to_image();
                    let coefficients = forward_profile(read_luma_block(&view, 0, 0), profile);
                    let (a, b) = coefficient_pair(profile);
                    let reference = coefficients[a.1][a.0] - coefficients[b.1][b.0];
                    let direct = read_difference_at_pixel(&image, x, y, profile);
                    // 位级等值保护 QIM 边界；仅比较解出的文本会漏掉决定奇偶的细微浮点漂移。
                    // Bitwise equality protects QIM boundaries; comparing decoded text alone would miss small floating-point changes that determine parity.
                    assert_eq!(direct.to_bits(), reference.to_bits());
                    for step in [3.0, 8.0, 12.0, 16.0] {
                        let actual = read_bit_at_pixel(&image, x, y, step, profile);
                        let expected = observe_difference(reference, step, profile);
                        assert_eq!(actual.bit, expected.bit);
                        assert_eq!(actual.confidence.to_bits(), expected.confidence.to_bits());
                    }
                }
            }
        }
    }

    #[test]
    fn legacy_qim_round_trip_recovers_both_bits() {
        let mut image = RgbaImage::from_pixel(16, 8, Rgba([110, 130, 150, 255]));
        write_bit(&mut image, 0, 0, false, 12.0);
        write_bit(&mut image, 1, 0, true, 12.0);
        assert!(!read_bit(&image, 0, 0, 12.0).bit);
        assert!(read_bit(&image, 1, 0, 12.0).bit);
    }

    #[test]
    fn pyramid_profile_round_trip_recovers_both_bits() {
        let mut image = RgbaImage::from_pixel(16, 8, Rgba([110, 130, 150, 255]));
        write_bit_with_profile(&mut image, 0, 0, false, 12.0, QIM_PROFILE_PYRAMID);
        write_bit_with_profile(&mut image, 1, 0, true, 12.0, QIM_PROFILE_PYRAMID);
        assert!(!read_bit_with_profile(&image, 0, 0, 12.0, QIM_PROFILE_PYRAMID).bit);
        assert!(read_bit_with_profile(&image, 1, 0, 12.0, QIM_PROFILE_PYRAMID).bit);
    }

    #[test]
    fn pyramid_profile_survives_half_scale_round_trip() {
        let mut image = RgbaImage::from_fn(128, 128, |x, y| {
            Rgba([
                ((x + y) % 200 + 20) as u8,
                ((x * 2) % 180 + 30) as u8,
                ((y * 2) % 180 + 30) as u8,
                255,
            ])
        });
        for block_y in 0..16 {
            for block_x in 0..16 {
                write_bit_with_profile(
                    &mut image,
                    block_x,
                    block_y,
                    (block_x + block_y) % 2 == 1,
                    16.0,
                    QIM_PROFILE_PYRAMID,
                );
            }
        }
        let reduced = image::imageops::resize(&image, 64, 64, FilterType::Triangle);
        let restored = image::imageops::resize(&reduced, 128, 128, FilterType::Triangle);
        let mut correct = 0_usize;
        for block_y in 0..16 {
            for block_x in 0..16 {
                let expected = (block_x + block_y) % 2 == 1;
                let actual =
                    read_bit_with_profile(&restored, block_x, block_y, 16.0, QIM_PROFILE_PYRAMID)
                        .bit;
                correct += usize::from(actual == expected);
            }
        }
        // 通过缩小再恢复的测试保护新载波的核心目的：粗尺度方向细节应在常见分辨率重采样后保留大多数可判定位，而不是只在无损原图上往返成功。
        // The downscale-and-restore test protects the new carrier's purpose: coarse directional details should retain most decidable bits after common resolution resampling rather than only round-tripping on an untouched image.
        assert!(correct >= 230);
    }

    #[test]
    fn pyramid_transform_round_trip_preserves_samples() {
        let mut block = [[0.0_f32; BLOCK]; BLOCK];
        for (y, row) in block.iter_mut().enumerate() {
            for (x, value) in row.iter_mut().enumerate() {
                *value = (x * 13 + y * 17) as f32;
            }
        }
        let restored = inverse_haar_pyramid(forward_haar_pyramid(block));
        for y in 0..BLOCK {
            for x in 0..BLOCK {
                assert!((restored[y][x] - block[y][x]).abs() < 0.001);
            }
        }
    }
}
