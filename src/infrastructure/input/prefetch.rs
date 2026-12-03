//! Bounded read-ahead for regular files. Dropping the iterator disconnects the
//! receiver before joining a worker that may be blocked sending its next batch.
use super::{Record, RecordIterator};

const QUEUED_BATCHES: usize = 2;
const BATCH_RECORDS: usize = 512;
const BATCH_BYTES: usize = 1024 * 1024;

fn record_bytes(record: &Record) -> usize {
    record.as_ref().map_or(1024, |r| {
        std::mem::size_of_val(r)
            + r.ts.capacity()
            + r.sess_id.capacity()
            + r.thrd_id.capacity()
            + r.username.capacity()
            + r.trxid.capacity()
            + r.statement.capacity()
            + r.appname.capacity()
            + r.client_ip.capacity()
            + r.tag.as_ref().map_or(0, String::capacity)
            + r.sql.capacity()
    })
}

pub(super) fn prefetch(records: RecordIterator) -> RecordIterator {
    let (sender, receiver) = std::sync::mpsc::sync_channel(QUEUED_BATCHES);
    let worker = std::thread::spawn(move || {
        let mut batch = Vec::with_capacity(BATCH_RECORDS);
        let mut bytes = 0;
        for record in records {
            bytes += record_bytes(&record);
            batch.push(record);
            if batch.len() >= BATCH_RECORDS || bytes >= BATCH_BYTES {
                if sender
                    .send(std::mem::replace(
                        &mut batch,
                        Vec::with_capacity(BATCH_RECORDS),
                    ))
                    .is_err()
                {
                    return;
                }
                bytes = 0;
            }
        }
        if !batch.is_empty() {
            let _ = sender.send(batch);
        }
    });
    Box::new(PrefetchedRecords {
        receiver: Some(receiver),
        worker: Some(worker),
        batch: Vec::new().into_iter(),
    })
}

struct PrefetchedRecords {
    receiver: Option<std::sync::mpsc::Receiver<Vec<Record>>>,
    worker: Option<std::thread::JoinHandle<()>>,
    batch: std::vec::IntoIter<Record>,
}

impl Iterator for PrefetchedRecords {
    type Item = Record;

    fn next(&mut self) -> Option<Record> {
        if let Some(record) = self.batch.next() {
            return Some(record);
        }
        if let Ok(batch) = self.receiver.as_ref()?.recv() {
            self.batch = batch.into_iter();
            self.batch.next()
        } else {
            if let Some(worker) = self.worker.take()
                && let Err(panic) = worker.join()
            {
                std::panic::resume_unwind(panic);
            }
            None
        }
    }
}

impl Drop for PrefetchedRecords {
    fn drop(&mut self) {
        self.receiver.take();
        if let Some(worker) = self.worker.take() {
            let result = worker.join();
            if !std::thread::panicking()
                && let Err(panic) = result
            {
                std::panic::resume_unwind(panic);
            }
        }
    }
}
