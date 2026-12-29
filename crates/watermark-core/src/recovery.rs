//! 每次恢复共享时间预算、取消信号和盐值筛选。密钥与 QIM 缓存属于请求线程，工作线程显式接收 StopToken。
//! Each recovery shares a budget, cancellation and salt filtering. Key and QIM caches stay on the request thread. Workers receive an explicit StopToken.
use crate::{CoreError, Result, WatermarkKey};
use serde::{Deserialize, Serialize};
use std::{
    cell::RefCell,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};

/// 标准与深入恢复的硬上限分别为 10 秒和 60 秒。
/// Standard and Deep cap recovery at 10 and 60 seconds respectively.
#[derive(Debug, Default, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RecoveryMode {
    #[default]
    Standard,
    Deep,
}

/// 请求线程轮询取消回调并通知工作线程。max_duration 只能缩短模式上限。
/// The request thread polls cancellation and signals workers. max_duration can only shorten the mode limit.
#[derive(Clone, Default)]
pub struct RecoveryOptions {
    pub mode: RecoveryMode,
    pub cancellation: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    pub max_duration: Option<Duration>,
    pub outer_parallel: bool,
}

#[derive(Default)]
struct RequestState {
    mode: RecoveryMode,
    outer_parallel: bool,
    deadline: Option<Instant>,
    stopped: Arc<AtomicBool>,
    cancellation: Option<Arc<dyn Fn() -> bool + Send + Sync>>,
    keys: Vec<([u8; 16], WatermarkKey)>,
    image_id: u64,
    observations: Vec<((u64, u32, u32, u8), Arc<Vec<f32>>)>,
    expected_salt: Option<[u8; 16]>,
}

thread_local! { static REQUEST: RefCell<Option<RequestState>> = const { RefCell::new(None) }; }

// 作用域保存当前线程的上一层请求，退出时由 Drop 恢复。
// The scope saves the thread’s previous request and restores it on drop.
pub(crate) struct RequestScope(Option<RequestState>);
impl RequestScope {
    pub(crate) fn enter(options: RecoveryOptions) -> Self {
        let limit = Duration::from_secs(match options.mode {
            RecoveryMode::Standard => 10,
            RecoveryMode::Deep => 60,
        });
        let duration = options.max_duration.map_or(limit, |value| value.min(limit));
        Self::enter_state(RequestState {
            mode: options.mode,
            outer_parallel: options.outer_parallel,
            deadline: Some(Instant::now() + duration),
            cancellation: options.cancellation,
            ..Default::default()
        })
    }

    pub(crate) fn enter_scan(cancellation: Option<Arc<dyn Fn() -> bool + Send + Sync>>) -> Self {
        // 扫描只需要取消信号，不应继承正文恢复的时间预算。
        // Scanning needs cancellation but must not inherit the payload recovery time budget.
        Self::enter_state(RequestState { cancellation, ..Default::default() })
    }

    fn enter_state(state: RequestState) -> Self {
        // 截止时间和派生密钥属于整次请求，镜像或候选重试不能重置预算，也不能把密码缓存泄漏到下个任务。
        // Deadlines and derived keys belong to the entire request, so mirror/candidate retries cannot reset the budget or leak password caches into another task.
        Self(REQUEST.with(|slot| slot.replace(Some(state))))
    }
}
impl Drop for RequestScope {
    fn drop(&mut self) {
        REQUEST.with(|slot| {
            slot.replace(self.0.take());
        });
    }
}

/// 工作线程共享停止标记和截止时间，无需访问请求线程的密钥和图像缓存。
/// Workers share the stop flag and deadline without accessing the request thread's key or image caches.
#[derive(Clone, Default)]
pub(crate) struct StopToken {
    stopped: Arc<AtomicBool>,
    deadline: Option<Instant>,
    pub(crate) expected_salt: Option<[u8; 16]>,
}

impl StopToken {
    fn current() -> Option<Self> {
        REQUEST.with(|slot| {
            slot.borrow().as_ref().map(|state| Self {
                stopped: state.stopped.clone(),
                deadline: state.deadline,
                expected_salt: state.expected_salt,
            })
        })
    }

    pub(crate) fn stop(&self) {
        self.stopped.store(true, Ordering::Relaxed);
    }

    pub(crate) fn checkpoint(&self) -> Result<()> {
        if self.stopped.load(Ordering::Relaxed) {
            return Err(CoreError::Cancelled);
        }
        // 只取当前作用域的回调，释放 RefCell 借用后再调用，允许回调进入嵌套请求。
        // Copy the current scope's callback and release the RefCell borrow before it can enter a nested request.
        let cancellation = REQUEST.with(|slot| {
            slot.borrow().as_ref()
                .filter(|state| Arc::ptr_eq(&state.stopped, &self.stopped))
                .and_then(|state| state.cancellation.clone())
        });
        if cancellation.is_some_and(|cancel| cancel()) {
            self.stop();
            return Err(CoreError::Cancelled);
        }
        if self.deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return Err(CoreError::RecoveryTimeout);
        }
        Ok(())
    }
}

pub(crate) fn stop_token() -> StopToken {
    StopToken::current().unwrap_or_default()
}

pub(crate) fn checkpoint() -> Result<()> {
    StopToken::current().map_or(Ok(()), |token| token.checkpoint())
}
pub(crate) fn stopped() -> bool {
    checkpoint().is_err()
}

pub(crate) fn is_deep() -> bool {
    REQUEST.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|state| matches!(state.mode, RecoveryMode::Deep))
    })
}

pub(crate) fn outer_parallel() -> bool {
    REQUEST.with(|slot| slot.borrow().as_ref().is_some_and(|state| state.outer_parallel))
}

// 仅单一密钥文件能确定预期盐，多密钥或口令输入须保留其他候选。
// Only one key file fixes the expected salt. Passwords or multiple files leave other candidates eligible.
pub(crate) fn set_key_source(source: &crate::keyfile::DecodeKeys<'_>) {
    REQUEST.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.expected_salt = if source.files.len() == 1 {
                source.files.keys().next().copied()
            } else {
                None
            };
        }
    });
}

pub(crate) fn expected_salt() -> Option<[u8; 16]> {
    REQUEST.with(|slot| slot.borrow().as_ref().and_then(|state| state.expected_salt))
}

pub(crate) fn clear_observations() {
    REQUEST.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            state.image_id += 1;
            state.observations.clear();
        }
    });
}

// 每次换图递增编号，按编号、相位和载波查找，无需为每次重试计算全图摘要。
// Advance the image ID on each switch and look up phase and carrier without rehashing pixels on retries.
pub(crate) fn observations(
    image: &image::RgbaImage,
    px: u32,
    py: u32,
    profile: u8,
) -> Result<Arc<Vec<f32>>> {
    let profile = u8::from(crate::dwt_qim::uses_pyramid_carrier(profile));
    let image_id = REQUEST.with(|slot| slot.borrow().as_ref().map_or(0, |state| state.image_id));
    let cache_key = (image_id, px, py, profile);
    if let Some(values) = REQUEST.with(|slot| {
        slot.borrow().as_ref().and_then(|state| {
            state
                .observations
                .iter()
                .find(|(key, _)| *key == cache_key)
                .map(|(_, values)| values.clone())
        })
    }) {
        return Ok(values);
    }
    let width = image.width().saturating_sub(px) / 8;
    let height = image.height().saturating_sub(py) / 8;
    let mut values = Vec::with_capacity((width as usize).saturating_mul(height as usize));
    for y in 0..height {
        if y % 8 == 0 {
            checkpoint()?;
        }
        for x in 0..width {
            values.push(crate::dwt_qim::read_difference_at_pixel(
                image,
                px + x * 8,
                py + y * 8,
                profile,
            ));
        }
    }
    let values = Arc::new(values);
    // 仅保留当前校正图的四组观测，复用强度和原点重试，同时限制大图缓存占用。
    // Keep four observation grids for the current correction, reusing strength/origin retries while bounding large-image cache memory.
    REQUEST.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            if state.observations.len() >= 4 {
                state.observations.remove(0);
            }
            state.observations.push((cache_key, values.clone()));
        }
    });
    Ok(values)
}

pub(crate) fn cached_key(salt: &[u8; 16]) -> Option<WatermarkKey> {
    REQUEST.with(|slot| {
        slot.borrow().as_ref().and_then(|state| {
            state
                .keys
                .iter()
                .find(|(value, _)| value == salt)
                .map(|(_, key)| key.clone())
        })
    })
}
// 同一请求内按盐复用派生结果，容纳 16 个不同盐后停止新增。
// Reuse derivations by salt within one request and stop inserting after 16 distinct salts.
pub(crate) fn cache_key(salt: [u8; 16], key: &WatermarkKey) {
    REQUEST.with(|slot| {
        if let Some(state) = slot.borrow_mut().as_mut() {
            // 只缓存经完整头校验的有限盐值，避免损坏候选不断增加内存；WatermarkKey 析构时自动清零。
            // Only a bounded set of salts from validated headers is cached, preventing damaged candidates from growing memory; WatermarkKey zeroizes itself on drop.
            if state.keys.len() < 16 && !state.keys.iter().any(|(existing, _)| *existing == salt) {
                state.keys.push((salt, key.clone()));
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cancel_after_four_checks() -> RecoveryOptions {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let count = AtomicUsize::new(0);
        RecoveryOptions {
            cancellation: Some(Arc::new(move || count.fetch_add(1, Ordering::Relaxed) >= 4)),
            ..Default::default()
        }
    }

    #[test]
    fn bch_fft_and_materialization_stop_inside_their_loops() {
        // 信号在计算开始后触发，防止测试只验证入口检查而遗漏真正耗时的内部循环。
        // Trigger stopping after computation begins so tests cover expensive inner loops instead of only entry checks.
        let bits = crate::bch::encode_bytes(&[7; 256]);
        {
            let _scope = RequestScope::enter(cancel_after_four_checks());
            assert!(crate::bch::decode_bits(&bits, 256).is_none());
            assert!(matches!(checkpoint(), Err(CoreError::Cancelled)));
        }
        let image = image::RgbaImage::from_pixel(512, 512, image::Rgba([120, 130, 140, 255]));
        {
            let _scope = RequestScope::enter(cancel_after_four_checks());
            assert!(matches!(
                crate::spectral::grid_hints(&image),
                Err(CoreError::Cancelled)
            ));
        }
        {
            let _scope = RequestScope::enter(cancel_after_four_checks());
            let transform =
                crate::sync::AffineTransform::registered(512, 512, 2.3, 1.0, 0.0, 0.0).unwrap();
            assert!(matches!(
                crate::sync::materialize_transform_checked(&image, &transform, checkpoint),
                Err(CoreError::Cancelled)
            ));
        }
    }

    #[test]
    fn requested_limits_cannot_extend_standard_or_deep_budgets() {
        for (mode, seconds) in [(RecoveryMode::Standard, 10), (RecoveryMode::Deep, 60)] {
            let _scope = RequestScope::enter(RecoveryOptions {
                mode,
                max_duration: Some(Duration::from_secs(120)),
                ..Default::default()
            });
            let deadline = REQUEST.with(|slot| slot.borrow().as_ref().unwrap().deadline.unwrap());
            clear_observations();
            let same_deadline = REQUEST.with(|slot| slot.borrow().as_ref().unwrap().deadline.unwrap());
            assert_eq!(deadline, same_deadline);
            assert!(
                deadline.saturating_duration_since(Instant::now()) <= Duration::from_secs(seconds)
            );
        }
    }
    #[test]
    fn expired_budget_and_early_cancellation_are_distinct() {
        {
            let _scope = RequestScope::enter(RecoveryOptions {
                max_duration: Some(Duration::ZERO),
                ..Default::default()
            });
            assert!(matches!(checkpoint(), Err(CoreError::RecoveryTimeout)));
        }
        {
            let _scope = RequestScope::enter(RecoveryOptions {
                cancellation: Some(Arc::new(|| true)),
                ..Default::default()
            });
            assert!(matches!(checkpoint(), Err(CoreError::Cancelled)));
        }
        assert!(checkpoint().is_ok());
    }
}
