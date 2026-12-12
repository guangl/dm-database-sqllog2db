use super::{ParquetExporter, Projection};
use crate::config::{ParquetCompression, ParquetExporterConfig};
use crate::exporter::Exporter;
use crate::model::LogRecord;
use crate::pipeline::OutputField;
use arrow_array::{Int32Array, Int64Array, StringArray};
use parquet::arrow::arrow_reader::ParquetRecordBatchReaderBuilder;

fn sample_record() -> LogRecord {
    LogRecord {
        ts: "2025-01-15 10:30:28.001".into(),
        tag: Some("SEL".into()),
        username: "TESTUSER".into(),
        sess_id: "0x0001".into(),
        sql: "SELECT 1".into(),
        ..Default::default()
    }
}

#[test]
fn writes_readable_parquet_with_projection() {
    let dir = tempfile::TempDir::new().unwrap();
    let path = dir.path().join("out.parquet");
    let config = ParquetExporterConfig {
        file: path.to_string_lossy().into_owned(),
        overwrite: true,
        compression: ParquetCompression::Zstd,
        row_group_rows: 1,
    };
    let mut exporter = ParquetExporter::from_config(&config);
    exporter.projection = Projection::new(
        vec![
            OutputField::Sql,
            OutputField::Ep,
            OutputField::ExecTimeMs,
            OutputField::NormalizedSql,
            OutputField::ExecTimeUs,
        ],
        true,
    );
    exporter.initialize().unwrap();
    exporter
        .export_one_normalized(&sample_record(), Some("SELECT ?"))
        .unwrap();
    exporter.finalize().unwrap();

    let mut reader = ParquetRecordBatchReaderBuilder::try_new(File::open(path).unwrap())
        .unwrap()
        .build()
        .unwrap();
    let batch = reader.next().unwrap().unwrap();
    assert_eq!(batch.num_rows(), 1);
    assert_eq!(batch.schema().field(0).name(), "sql");
    assert_eq!(batch.schema().field(1).name(), "ep");
    assert_eq!(batch.schema().field(2).name(), "exec_time_ms");
    assert_eq!(batch.schema().field(3).name(), "normalized_sql");
    assert_eq!(batch.schema().field(4).name(), "exec_time_us");
    assert!(batch.column(4).is_null(0));
    assert_ne!(
        batch
            .column(0)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .value(0),
        ""
    );
    assert!(
        batch
            .column(1)
            .as_any()
            .downcast_ref::<Int32Array>()
            .is_some()
    );
    assert!(
        batch
            .column(2)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap()
            .is_null(0)
    );
    assert_eq!(
        batch
            .column(3)
            .as_any()
            .downcast_ref::<StringArray>()
            .unwrap()
            .value(0),
        "SELECT ?"
    );
}

use arrow_array::Array;
use std::fs::File;

#[test]
fn arrow_batches_preserve_row_groups_and_record_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("groups.parquet");
    let group_rows = super::ARROW_BATCH_ROWS + 3;
    let mut exporter = ParquetExporter::from_config(&ParquetExporterConfig {
        file: path.to_string_lossy().into_owned(),
        row_group_rows: group_rows,
        ..Default::default()
    });
    exporter.projection = Projection::new(vec![OutputField::ExecId], false);
    exporter.initialize().unwrap();
    let group_rows = i64::try_from(group_rows).unwrap();
    let total_rows = group_rows * 2 + 1;
    let mut record = LogRecord::default();
    for id in 1..=total_rows {
        record.exec_id = id;
        exporter.export(&record).unwrap();
    }
    exporter.finalize().unwrap();

    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(path).unwrap()).unwrap();
    let sizes: Vec<_> = reader
        .metadata()
        .row_groups()
        .iter()
        .map(parquet::file::metadata::RowGroupMetaData::num_rows)
        .collect();
    assert_eq!(sizes, [group_rows, group_rows, 1]);
    let mut expected = 1..=total_rows;
    for batch in reader.build().unwrap() {
        let batch = batch.unwrap();
        let ids = batch
            .column(0)
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        for id in ids {
            assert_eq!(id.unwrap(), expected.next().unwrap());
        }
    }
    assert!(expected.next().is_none());
}

#[test]
fn default_schema_keeps_column_types_and_optional_metrics() {
    use crate::model::SourceDuration;
    use arrow_schema::DataType;

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("metrics.parquet");
    let mut exporter = ParquetExporter::from_config(&ParquetExporterConfig {
        file: path.to_string_lossy().into_owned(),
        row_group_rows: 2,
        ..Default::default()
    });
    exporter.initialize().unwrap();
    exporter.export(&LogRecord::default()).unwrap();
    exporter
        .export(&LogRecord {
            source_duration: Some(SourceDuration::Microseconds(0)),
            rowcount: 3,
            ..LogRecord::default()
        })
        .unwrap();
    exporter.finalize().unwrap();

    let reader = ParquetRecordBatchReaderBuilder::try_new(File::open(path).unwrap()).unwrap();
    for (field, name) in reader
        .schema()
        .fields()
        .iter()
        .zip(crate::pipeline::FIELD_NAMES)
    {
        let (data_type, nullable) = match *name {
            "ep" => (DataType::Int32, false),
            "exec_time_ms" | "row_count" | "exec_id" | "exec_time_us" => (DataType::Int64, true),
            "tag" | "normalized_sql" => (DataType::Utf8, true),
            _ => (DataType::Utf8, false),
        };
        assert_eq!(field.name(), name);
        assert_eq!(field.data_type(), &data_type, "{name}");
        assert_eq!(field.is_nullable(), nullable, "{name}");
    }
    let batch = reader.build().unwrap().next().unwrap().unwrap();
    assert_eq!(batch.num_columns(), crate::pipeline::FIELD_NAMES.len());
    assert_eq!(batch.num_rows(), 2);
    for (name, second) in [
        ("exec_time_ms", None),
        ("row_count", Some(3)),
        ("exec_id", Some(0)),
        ("exec_time_us", Some(0)),
    ] {
        let column = batch
            .column_by_name(name)
            .unwrap()
            .as_any()
            .downcast_ref::<Int64Array>()
            .unwrap();
        assert_eq!(column.iter().collect::<Vec<_>>(), [None, second], "{name}");
    }
}

#[test]
fn arrow_batch_resets_builders_and_limits_after_each_drain() {
    let mut batch = super::ArrowBatch::new(&[OutputField::Sql, OutputField::Ep], 2);
    assert!(batch.take().unwrap().is_none());
    let mut record = sample_record();
    batch.append(&record, None);
    assert!(!batch.is_full());
    batch.append(&record, None);
    assert!(batch.is_full());
    let first = batch.take().unwrap().unwrap();
    assert_eq!(first.num_rows(), 2);
    assert!(!batch.is_full());
    assert_eq!(batch.bytes, 0);

    record.sql = "SELECT 2".into();
    batch.append(&record, None);
    let next = batch.take().unwrap().unwrap();
    assert_eq!(next.num_rows(), 1);
    let values = next
        .column(0)
        .as_any()
        .downcast_ref::<StringArray>()
        .unwrap();
    assert_eq!(values.value(0), "SELECT 2");
    assert!(batch.take().unwrap().is_none());
}

#[test]
fn parquet_lifecycle_errors_and_drop_preserve_valid_footer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("result.parquet");
    for compression in [ParquetCompression::Snappy, ParquetCompression::Uncompressed] {
        let cfg = ParquetExporterConfig {
            file: path.display().to_string(),
            overwrite: true,
            compression,
            ..Default::default()
        };
        let mut out = ParquetExporter::from_config(&cfg);
        assert!(format!("{out:?}").contains("result.parquet"));
        assert!(
            out.export(&sample_record())
                .unwrap_err()
                .to_string()
                .contains("not initialized")
        );
        out.initialize().unwrap();
        out.export(&sample_record()).unwrap();
        assert!(format!("{out:?}").contains("buffered_rows: 1"));
        drop(out);
        assert_eq!(
            ParquetRecordBatchReaderBuilder::try_new(File::open(&path).unwrap())
                .unwrap()
                .metadata()
                .file_metadata()
                .num_rows(),
            1
        );
        let mut out = ParquetExporter::from_config(&cfg);
        out.initialize().unwrap();
        out.export(&sample_record()).unwrap();
        out.writer.as_mut().unwrap().batch.schema =
            std::sync::Arc::new(arrow_schema::Schema::empty());
        assert!(
            out.finalize()
                .unwrap_err()
                .to_string()
                .contains("build record batch failed")
        );
    }
}

#[test]
fn parquet_parent_creation_error_includes_output_path() {
    let dir = tempfile::tempdir().unwrap();
    let parent = dir.path().join("file");
    std::fs::write(&parent, "keep").unwrap();
    let mut output = ParquetExporter::from_config(&ParquetExporterConfig {
        file: parent.join("sub/out.parquet").display().to_string(),
        ..Default::default()
    });
    assert!(
        output
            .initialize()
            .unwrap_err()
            .to_string()
            .contains("out.parquet")
    );
}

#[test]
fn finalize_is_idempotent_and_reports_a_read_only_sink() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("readonly");
    std::fs::write(&path, "keep").unwrap();
    let mut out = ParquetExporter::from_config(&ParquetExporterConfig::default());
    out.finalize().unwrap();
    let batch = super::ArrowBatch::new(&[OutputField::Sql], 1);
    let encoder =
        super::ArrowWriter::try_new(File::open(&path).unwrap(), batch.schema.clone(), None)
            .unwrap();
    out.writer = Some(super::ParquetWriter { encoder, batch });
    assert!(
        out.finalize()
            .unwrap_err()
            .to_string()
            .contains("finalize failed")
    );
    out.finalize().unwrap();
    assert_eq!(std::fs::read(path).unwrap(), b"keep");
}
