use serde::Deserialize;

/// Logical column types. The encoders choose their physical representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FieldKind {
    Text,
    OptionalText,
    ExecutionPoint,
    Metric,
}

// Each entry determines the config name, mask bit, order and column type.
macro_rules! output_fields {
    ($($field:ident => $name:literal: $kind:ident),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub(crate) enum OutputField {
            $($field),+
        }

        impl OutputField {
            pub(crate) const ALL: &'static [Self] = &[$(Self::$field),+];

            pub(crate) fn kind(self) -> FieldKind {
                match self {
                    $(Self::$field => FieldKind::$kind),+
                }
            }

            // Keep each field constant so the CSV encoder can specialize its default row.
            #[inline]
            pub(crate) fn visit_default(mut visit: impl FnMut(Self)) {
                $(visit(Self::$field);)+
            }
        }

        /// CSV 和 Parquet 可用的导出字段，按默认列顺序排列。
        pub const FIELD_NAMES: &[&str] = &[$($name),+];
    };
}

output_fields! {
    Timestamp => "ts": Text,
    Ep => "ep": ExecutionPoint,
    SessionId => "sess_id": Text,
    ThreadId => "thrd_id": Text,
    Username => "username": Text,
    TransactionId => "trx_id": Text,
    Statement => "statement": Text,
    AppName => "appname": Text,
    ClientIp => "client_ip": Text,
    Tag => "tag": OptionalText,
    Sql => "sql": Text,
    ExecTimeMs => "exec_time_ms": Metric,
    RowCount => "row_count": Metric,
    ExecId => "exec_id": Metric,
    NormalizedSql => "normalized_sql": OptionalText,
    ExecTimeUs => "exec_time_us": Metric,
}

impl OutputField {
    pub(crate) fn name(self) -> &'static str {
        FIELD_NAMES[self as usize]
    }

    fn from_name(name: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|field| field.name() == name)
    }
}

/// 字段投影掩码：u16 位图，bit i=1 表示导出第 i 个字段
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FieldMask(pub u16);

const _: () = assert!(OutputField::ALL.len() <= u16::BITS as usize);

impl FieldMask {
    /// 包含所有可选字段。
    pub const ALL: Self = Self(u16::MAX);

    /// 从字段名列表构建掩码，未知字段名返回错误消息
    ///
    /// # Errors
    ///
    /// 列表中包含未知字段名时返回含该字段名的错误消息。
    pub fn from_names(names: &[String]) -> std::result::Result<Self, String> {
        let mut mask = 0u16;
        for name in names {
            let field =
                OutputField::from_name(name).ok_or_else(|| format!("unknown field: '{name}'"))?;
            mask |= 1u16 << field as usize;
        }
        Ok(Self(mask))
    }

    /// 第 `idx` 个字段是否启用
    #[inline]
    #[must_use]
    pub(crate) fn is_active(self, idx: usize) -> bool {
        idx < FIELD_NAMES.len() && (self.0 >> idx) & 1 == 1
    }

    /// `normalized_sql` 字段（索引 14）是否启用
    #[inline]
    #[must_use]
    pub fn includes_normalized_sql(self) -> bool {
        self.is_active(OutputField::NormalizedSql as usize)
    }
}

impl Default for FieldMask {
    fn default() -> Self {
        Self::ALL
    }
}

/// `[output]` 配置段：字段投影
#[derive(Debug, Deserialize, Clone, Default)]
pub struct OutputConfig {
    /// 字段投影：仅导出指定字段，默认使用全部字段
    #[serde(default)]
    pub fields: Option<Vec<String>>,
}

impl OutputConfig {
    /// 计算字段投影掩码。字段名在 `validate()` 阶段已验证，无效名称回退为默认投影。
    #[must_use]
    pub fn field_mask(&self) -> FieldMask {
        match &self.fields {
            None => FieldMask::ALL,
            Some(names) if names.is_empty() => FieldMask::ALL,
            Some(names) => FieldMask::from_names(names).unwrap_or(FieldMask::ALL),
        }
    }

    /// 按用户配置顺序返回字段索引列表，供 exporter 写入时按序遍历。
    #[must_use]
    pub fn ordered_field_indices(&self) -> Vec<usize> {
        self.ordered_fields()
            .into_iter()
            .map(|field| field as usize)
            .collect()
    }

    pub(crate) fn ordered_fields(&self) -> Vec<OutputField> {
        match self.fields.as_deref() {
            None | Some([]) => OutputField::ALL.to_vec(),
            Some(names) => names
                .iter()
                .filter_map(|name| OutputField::from_name(name))
                .collect(),
        }
    }
}
