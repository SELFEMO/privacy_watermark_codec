//! 旧版 PWW1 以 8×8 可分离二维 DCT-II 的中频系数 (2,3) 与 (3,2) 的次序携带一位。
//! Legacy PWW1 stores one bit in the ordering of midband coefficients (2,3) and (3,2) of a separable 8×8 DCT-II.
use std::sync::OnceLock;

use image::RgbaImage;

const BLOCK: usize = 8;
const COEFF_A: (usize, usize) = (2, 3);
const COEFF_B: (usize, usize) = (3, 2);

/// 块须完整落在图内，横向满足 `block_x * 8 + 8 <= width`，纵向同理。
/// Requires a complete block with `block_x * 8 + 8 <= width` and the equivalent vertical bound.
pub fn read_bit(image: &RgbaImage, block_x: u32, block_y: u32) -> bool {
    let block = read_luma_block(image, block_x, block_y);
    let coeffs = forward_dct(&block);
    coeffs[COEFF_A.1][COEFF_A.0] >= coeffs[COEFF_B.1][COEFF_B.0]
}

/// 用于旧版兼容测试。完整块内的目标系数间距下限由有限正强度指定。
/// For legacy compatibility tests. A finite positive strength sets the minimum target gap in a complete block.
pub fn write_bit(image: &mut RgbaImage, block_x: u32, block_y: u32, bit: bool, strength: f32) {
    if !strength.is_finite() || strength <= 0.0 {
        return;
    }
    let original_luma = read_luma_block(image, block_x, block_y);
    let mut coeffs = forward_dct(&original_luma);
    let a = coeffs[COEFF_A.1][COEFF_A.0];
    let b = coeffs[COEFF_B.1][COEFF_B.0];
    let difference = a - b;

    // 通过调整一对中频系数的相对大小编码比特，可以避开低频可见失真和高频压缩损失。
    // Encoding in the ordering of two mid-frequency coefficients avoids visible low-frequency distortion and fragile high frequencies.
    let target_difference = if bit { strength } else { -strength };
    if (bit && difference < strength) || (!bit && difference > -strength) {
        let correction = (target_difference - difference) / 2.0;
        coeffs[COEFF_A.1][COEFF_A.0] += correction;
        coeffs[COEFF_B.1][COEFF_B.0] -= correction;
    }

    let modified_luma = inverse_dct(&coeffs);
    apply_luma_delta(image, block_x, block_y, &original_luma, &modified_luma);
}

pub(crate) fn rgba_luma(pixel: &image::Rgba<u8>) -> f32 {
    0.299 * pixel[0] as f32 + 0.587 * pixel[1] as f32 + 0.114 * pixel[2] as f32
}

pub(crate) fn read_luma_block(image: &RgbaImage, block_x: u32, block_y: u32) -> [[f32; BLOCK]; BLOCK] {
    let mut block = [[0_f32; BLOCK]; BLOCK];
    let start_x = block_x * BLOCK as u32;
    let start_y = block_y * BLOCK as u32;

    // 使用行、列迭代器直接访问目标元素，既消除不必要的范围索引，也避免改变像素遍历顺序。
    // Iterating over rows and cells directly removes needless range indexing without changing pixel traversal order.
    for (y, row) in block.iter_mut().enumerate() {
        for (x, luma) in row.iter_mut().enumerate() {
            let pixel = image.get_pixel(start_x + x as u32, start_y + y as u32);
            *luma = rgba_luma(pixel);
        }
    }
    block
}

pub(crate) fn apply_luma_delta(
    image: &mut RgbaImage,
    block_x: u32,
    block_y: u32,
    original: &[[f32; BLOCK]; BLOCK],
    modified: &[[f32; BLOCK]; BLOCK],
) {
    let start_x = block_x * BLOCK as u32;
    let start_y = block_y * BLOCK as u32;

    // 同步遍历原始与修改后的亮度块，可保证每个增量严格作用于相同坐标。
    // Zipping the original and modified luma blocks guarantees that each delta is applied to the matching coordinate.
    for (y, (original_row, modified_row)) in original.iter().zip(modified.iter()).enumerate() {
        for (x, (&original_luma, &modified_luma)) in
            original_row.iter().zip(modified_row.iter()).enumerate()
        {
            let px = start_x + x as u32;
            let py = start_y + y as u32;
            let pixel = image.get_pixel_mut(px, py);
            let delta = modified_luma - original_luma;

            // 同量调整 RGB 三通道可近似只改变亮度，并尽量保持原有色度不变。
            // Applying the same delta to RGB changes luminance while approximately preserving the original chroma.
            for channel in 0..3 {
                pixel[channel] = (pixel[channel] as f32 + delta).round().clamp(0.0, 255.0) as u8;
            }
        }
    }
}

// 亮度减去 128 使直流分量居中，两轴归一化因子相乘得到 0.25。
// Subtracting 128 centers the DC level. The two axis normalization factors multiply to 0.25.
fn forward_dct(input: &[[f32; BLOCK]; BLOCK]) -> [[f32; BLOCK]; BLOCK] {
    let transform = transform_matrix();
    let mut horizontal = [[0_f32; BLOCK]; BLOCK];
    let mut output = [[0_f32; BLOCK]; BLOCK];

    // 可分离二维 DCT 将复杂度从每块 4096 次乘加降到约 1024 次，视频逐帧处理才具有可用性能。
    // The separable 2-D DCT cuts each block from roughly 4096 multiply-adds to about 1024, making frame-by-frame video practical.
    for (input_row, horizontal_row) in input.iter().zip(horizontal.iter_mut()) {
        for (u, horizontal_value) in horizontal_row.iter_mut().enumerate() {
            *horizontal_value = input_row
                .iter()
                .zip(transform[u].iter())
                .map(|(&sample, &basis)| (sample - 128.0) * basis)
                .sum();
        }
    }

    for (v, output_row) in output.iter_mut().enumerate() {
        for (u, output_value) in output_row.iter_mut().enumerate() {
            *output_value = 0.25
                * transform[v]
                    .iter()
                    .zip(horizontal.iter())
                    .map(|(&basis, horizontal_row)| basis * horizontal_row[u])
                    .sum::<f32>();
        }
    }
    output
}

// 逆变换使用转置基底和相同的 0.25 缩放，最后恢复亮度偏置。
// The inverse uses transposed bases with the same 0.25 scale and restores the level shift last.
fn inverse_dct(input: &[[f32; BLOCK]; BLOCK]) -> [[f32; BLOCK]; BLOCK] {
    let transform = transform_matrix();
    let mut vertical = [[0_f32; BLOCK]; BLOCK];
    let mut output = [[0_f32; BLOCK]; BLOCK];

    for (y, vertical_row) in vertical.iter_mut().enumerate() {
        for (u, vertical_value) in vertical_row.iter_mut().enumerate() {
            *vertical_value = transform
                .iter()
                .zip(input.iter())
                .map(|(transform_row, input_row)| transform_row[y] * input_row[u])
                .sum();
        }
    }

    for (y, output_row) in output.iter_mut().enumerate() {
        for (x, output_value) in output_row.iter_mut().enumerate() {
            *output_value = 0.25
                * transform
                    .iter()
                    .zip(vertical[y].iter())
                    .map(|(transform_row, &vertical_value)| transform_row[x] * vertical_value)
                    .sum::<f32>()
                + 128.0;
        }
    }
    output
}

// 按频率和位置缓存带归一化权重的余弦基底。
// Cache weighted cosine bases by frequency and position.
fn transform_matrix() -> &'static [[f32; BLOCK]; BLOCK] {
    static MATRIX: OnceLock<[[f32; BLOCK]; BLOCK]> = OnceLock::new();
    MATRIX.get_or_init(|| {
        let mut matrix = [[0_f32; BLOCK]; BLOCK];

        // 直接遍历矩阵元素可以满足 Clippy 的严格检查，同时保留 frequency/position 的数学含义。
        // Iterating over matrix cells directly satisfies strict Clippy checks while preserving the frequency/position semantics.
        for (frequency, row) in matrix.iter_mut().enumerate() {
            for (position, value) in row.iter_mut().enumerate() {
                *value = alpha(frequency) * cosine(position, frequency);
            }
        }
        matrix
    })
}

#[inline]
// 零频基底为常数，乘以 1/√2 使其与其他基底等范数。
// Weight the constant DC basis by 1/√2 to match the other basis norms.
fn alpha(index: usize) -> f32 {
    if index == 0 {
        1.0 / 2_f32.sqrt()
    } else {
        1.0
    }
}

#[inline]
// DCT-II 在半采样点求值，八点块的相角为 (2x+1)kπ/16。
// DCT-II evaluates half samples at phase (2x+1)kπ/16 for an eight-point block.
fn cosine(position: usize, frequency: usize) -> f32 {
    (((2 * position + 1) * frequency) as f32 * std::f32::consts::PI / 16.0).cos()
}
