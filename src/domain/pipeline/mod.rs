//! Pipeline 模块：字段定义、过滤器、归一化、处理管线。

pub mod filters;
pub mod normalizer;

mod output;

#[cfg(test)]
#[path = "../../../tests/unit/domain/pipeline/mod.rs"]
mod tests;

pub use filters::FiltersFeature;
pub use normalizer::NormalizeConfig;
pub(crate) use output::DEFAULT_FIELD_COUNT;
pub use output::{FIELD_NAMES, FieldMask, OutputConfig};

pub(crate) use normalizer::compute_normalized;

use crate::model::LogRecord;

/// 记录处理器接口：实现此接口即可加入处理管线
/// 返回 true 表示保留该记录，false 表示丢弃
pub trait LogProcessor: Send + Sync + std::fmt::Debug {
    fn process(&self, record: &LogRecord) -> bool;

    /// 使用统一记录字段运行过滤逻辑。
    /// 默认实现退化为 `process()`。
    fn process_with_meta(&self, record: &LogRecord) -> bool {
        self.process(record)
    }
}

/// 处理管线：按顺序执行处理器，任一返回 false 则丢弃记录
#[derive(Debug, Default)]
pub struct Pipeline {
    processors: Vec<Box<dyn LogProcessor>>,
}

impl Pipeline {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add(&mut self, processor: Box<dyn LogProcessor>) {
        self.processors.push(processor);
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.processors.is_empty()
    }

    #[inline]
    #[must_use]
    pub fn run_with_meta(&self, record: &LogRecord) -> bool {
        self.processors.iter().all(|p| p.process_with_meta(record))
    }
}
