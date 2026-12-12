use serde::{Deserialize, Deserializer};

/// `trxid` 过滤集合类型。
pub(crate) type TrxidSet = std::collections::HashSet<String>;

/// Empty lists in TOML disable filtering. An empty set from a completed
/// transaction scan, on the other hand, means that no records matched.
pub(super) fn nonempty_set<'de, T, D>(
    deserializer: D,
) -> Result<Option<std::collections::HashSet<T>>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Eq + std::hash::Hash,
{
    let set = Option::<std::collections::HashSet<T>>::deserialize(deserializer)?;
    Ok(set.filter(|items| !items.is_empty()))
}

/// 反序列化毫秒阈值：拒绝负数与非有限值（NaN/inf），在配置加载阶段即报错。
pub(super) fn non_negative_finite_ms<'de, D>(deserializer: D) -> Result<Option<f32>, D::Error>
where
    D: Deserializer<'de>,
{
    let v: Option<f32> = Option::deserialize(deserializer)?;
    if let Some(ms) = v
        && (!ms.is_finite() || ms < 0.0)
    {
        return Err(serde::de::Error::custom(format!(
            "min_runtime_ms must be a non-negative finite number, got {ms}"
        )));
    }
    Ok(v)
}
