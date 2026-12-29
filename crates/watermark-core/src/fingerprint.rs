//! 用 64 位感知差值哈希比较整图与 4×4 网格，定位可能改变的区域。
//! Compares 64-bit perceptual difference hashes across an image and its 4×4 grid to localize possible changes.
use std::collections::HashMap;

use image::{imageops::FilterType, DynamicImage, GenericImageView};
use serde::{Deserialize, Serialize};

/// 每个坐标轴的分区数。
/// Number of partitions along each axis.
pub const PARTITION_GRID: u32 = 4;
const TAMPER_MODIFIED_DISTANCE: u32 = 14;
const TAMPER_UNCERTAIN_DISTANCE: u32 = 8;

/// 行优先索引标识分区，像素矩形属于生成指纹的图像。
/// A row-major index identifies the partition. Pixel bounds refer to the hashed image.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PartitionFingerprint {
    pub index: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub hash_hex: String,
}

/// 可疑区域使用当前图像坐标，便于叠加显示。
/// Suspect regions use current image coordinates for overlays.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TamperRegion {
    pub index: usize,
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub distance: u32,
    pub status: String,
}

/// 缩至 9×8 后以相邻亮度差生成 64 位指纹。
/// Resizes to 9×8 and compares adjacent luma values to form a 64-bit hash.
pub fn difference_hash(image: &DynamicImage) -> u64 {
    hash_gray(&image.resize_exact(9, 8, FilterType::Triangle).to_luma8())
}

fn hash_gray(gray: &image::GrayImage) -> u64 {
    let mut hash = 0_u64;
    // 按行从左到右比较，左侧较亮时置位，左上第一对对应最低位。
    // Compare left to right by row. A brighter left sample sets the bit, starting at the low bit.
    let mut bit = 0_u32;
    for y in 0..8 {
        for x in 0..8 {
            if gray.get_pixel(x, y)[0] > gray.get_pixel(x + 1, y)[0] {
                hash |= 1_u64 << bit;
            }
            bit += 1;
        }
    }
    hash
}

/// 按行输出各分区指纹，任一维为空时返回空列表。
/// Returns row-major fingerprints or an empty list for a zero dimension.
pub fn partition_fingerprints(image: &DynamicImage) -> Vec<PartitionFingerprint> {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 {
        return Vec::new();
    }
    let mut regions = Vec::with_capacity((PARTITION_GRID * PARTITION_GRID) as usize);
    let boundary = |i: u32, size: u32| (i as u64 * size as u64 / PARTITION_GRID as u64) as u32;

    for gy in 0..PARTITION_GRID {
        for gx in 0..PARTITION_GRID {
            let x = boundary(gx, width);
            let y = boundary(gy, height);
            let next_x = boundary(gx + 1, width);
            let next_y = boundary(gy + 1, height);
            let region_width = next_x.saturating_sub(x).max(1);
            let region_height = next_y.saturating_sub(y).max(1);
            let view = image.view(x, y, region_width, region_height);
            let resized = image::imageops::resize(&*view, 9, 8, FilterType::Triangle);
            let hash = hash_gray(&DynamicImage::ImageRgba8(resized).to_luma8());
            regions.push(PartitionFingerprint {
                index: regions.len(),
                x,
                y,
                width: region_width,
                height: region_height,
                hash_hex: format!("{hash:016x}"),
            });
        }
    }

    regions
}

/// 按索引匹配，仅返回当前图中可比较且标记为修改或不确定的区域。
/// Matches indices and returns only comparable regions marked modified or uncertain in the current image.
pub fn compare_partitions(
    original: &[PartitionFingerprint],
    current: &[PartitionFingerprint],
) -> Vec<TamperRegion> {
    let current_by_index: HashMap<usize, &PartitionFingerprint> =
        current.iter().map(|region| (region.index, region)).collect();
    let mut regions = Vec::new();
    for left in original {
        let Some(right) = current_by_index.get(&left.index).copied() else {
            continue;
        };
        let Ok(original_hash) = u64::from_str_radix(&left.hash_hex, 16) else {
            continue;
        };
        let Ok(current_hash) = u64::from_str_radix(&right.hash_hex, 16) else {
            continue;
        };
        let distance = hamming_distance(original_hash, current_hash);
        // 经验阈值将 8 至 13 位差异留作不确定区，14 位起标记修改，避免小幅亮度波动触发标记。
        // Empirical cutoffs leave 8–13 differing bits uncertain and flag 14 or more as modified, tolerating small luma changes.
        let status = if distance >= TAMPER_MODIFIED_DISTANCE {
            "modified"
        } else if distance >= TAMPER_UNCERTAIN_DISTANCE {
            "uncertain"
        } else {
            "intact"
        };
        if status != "intact" {
            // 按稳定分区编号匹配而非按数组位置配对，是为了支持容量自适应抽样后仍能准确定位对应区域。
            // Matching by stable partition index rather than array position keeps localization correct after capacity-adaptive sampling.
            regions.push(TamperRegion {
                index: left.index,
                x: right.x,
                y: right.y,
                width: right.width,
                height: right.height,
                distance,
                status: status.into(),
            });
        }
    }
    regions
}

/// 统计两个 64 位指纹中不同的位数。
/// Counts differing bits between two 64-bit hashes.
pub fn hamming_distance(left: u64, right: u64) -> u32 {
    (left ^ right).count_ones()
}
