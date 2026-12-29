use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};

/// 互斥锁保护任务标识映射，工作线程可直接轮询共享原子标记。
/// A mutex protects the task map while workers poll shared atomic flags directly.
#[derive(Debug, Clone, Default)]
pub struct CancellationRegistry {
    active: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl CancellationRegistry {
    /// 仅通知当前已注册的任务，未知标识不会留下待处理请求。
    /// Signal only a registered task. Unknown IDs leave no pending requests.
    pub fn request_cancel(&self, task_id: &str) {
        let active = self.active.lock().unwrap_or_else(|error| error.into_inner());
        if let Some(flag) = active.get(task_id.trim()) {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

/// 令牌持有本次任务的标记，离开作用域时释放对应注册。
/// The token owns this task's flag and releases its registration on drop.
#[derive(Debug)]
pub struct CancellationToken {
    task_id: Option<String>,
    flag: Arc<AtomicBool>,
    registry: CancellationRegistry,
}

impl CancellationToken {
    /// 非空标识在任务排队前注册，同名任务使用新标记。
    /// Register nonempty IDs before queuing work. Reused IDs receive fresh flags.
    pub fn new(task_id: Option<&str>, registry: CancellationRegistry) -> Self {
        let task_id = task_id.map(str::trim).filter(|id| !id.is_empty()).map(str::to_owned);
        let flag = Arc::new(AtomicBool::new(false));
        if let Some(id) = &task_id {
            registry.active.lock().unwrap_or_else(|error| error.into_inner())
                .insert(id.clone(), flag.clone());
        }
        Self { task_id, flag, registry }
    }

    /// 返回去除首尾空白的标识，供进度事件关联任务。
    /// Return the trimmed ID used to correlate progress events.
    pub fn task_id(&self) -> Option<&str> {
        self.task_id.as_deref()
    }

    /// 标记只传递停止请求，无需同步其他任务数据。
    /// The flag conveys only a stop request and publishes no other task data.
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }

    /// 回调只共享标记，工作线程无需持有注册表。
    /// Share only the flag so worker callbacks need no registry handle.
    pub fn callback(&self) -> Arc<dyn Fn() -> bool + Send + Sync> {
        let flag = self.flag.clone();
        Arc::new(move || flag.load(Ordering::Relaxed))
    }

    /// 在可中断处将取消请求转换成命令层错误。
    /// Turn cancellation into a command error at interruption points.
    pub fn check(&self) -> Result<(), String> {
        if self.is_cancelled() {
            return Err("任务已取消".into());
        }
        Ok(())
    }
}

impl Drop for CancellationToken {
    fn drop(&mut self) {
        if let Some(id) = &self.task_id {
            let mut active = self.registry.active.lock().unwrap_or_else(|error| error.into_inner());
            // 按标记身份注销，避免旧令牌移除同名新任务。
            // Compare flag identity so an old token cannot unregister a newer task with the same ID.
            if active.get(id).is_some_and(|flag| Arc::ptr_eq(flag, &self.flag)) {
                active.remove(id);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_before_worker_start_is_preserved_until_completion() {
        let registry = CancellationRegistry::default();
        let token = CancellationToken::new(Some("queued-task"), registry.clone());
        registry.request_cancel("queued-task");
        assert!(token.check().is_err());
        drop(token);
        assert!(!registry.active.lock().unwrap().contains_key("queued-task"));
    }
}
