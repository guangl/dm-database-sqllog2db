//! Compile only active metadata fields. Values within a field are alternatives.
use super::types::FiltersFeature;
use crate::model::LogRecord;

#[derive(Clone, Copy)]
enum Field {
    User,
    Ip,
    Session,
    Thread,
    App,
    Tag,
}

struct Group {
    field: Field,
    values: Vec<String>,
}

impl Group {
    fn matches(&self, record: &LogRecord) -> bool {
        let value = match self.field {
            Field::User => &record.username,
            Field::Ip => &record.client_ip,
            Field::Session => &record.sess_id,
            Field::Thread => &record.thrd_id,
            Field::App => &record.appname,
            Field::Tag => {
                return record
                    .tag
                    .as_ref()
                    .is_some_and(|tag| self.values.contains(tag));
            }
        };
        self.values.contains(value)
    }
}

#[derive(Default)]
pub(super) struct MetadataFilters {
    include: Vec<Group>,
    exclude: Vec<Group>,
}

impl MetadataFilters {
    pub(super) fn new(feature: &FiltersFeature) -> Self {
        let mut filters = Self::default();
        let (include, exclude) = (&feature.include, &feature.exclude);
        for (field, allowed, denied) in [
            (Field::User, &include.users, &exclude.users),
            (Field::Ip, &include.ips, &exclude.ips),
            (Field::Session, &include.sessions, &exclude.sessions),
            (Field::Thread, &include.threads, &exclude.threads),
            (Field::App, &include.apps, &exclude.apps),
            (Field::Tag, &include.tags, &exclude.tags),
        ] {
            if let Some(values) = allowed.as_ref().filter(|v| !v.is_empty()) {
                filters.include.push(Group {
                    field,
                    values: values.clone(),
                });
            }
            if let Some(values) = denied.as_ref().filter(|v| !v.is_empty()) {
                filters.exclude.push(Group {
                    field,
                    values: values.clone(),
                });
            }
        }
        filters
    }

    pub(super) fn accepts(&self, record: &LogRecord) -> bool {
        !self.exclude.iter().any(|group| group.matches(record))
            && self.include.iter().all(|group| group.matches(record))
    }
}
