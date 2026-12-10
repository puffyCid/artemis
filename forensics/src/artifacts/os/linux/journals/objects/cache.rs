use crate::{
    accessor::io::reader::AccessorReader,
    artifacts::os::linux::journals::{
        error::JournalError,
        objects::{
            data::DataObject,
            header::{ObjectHeader, ObjectType},
        },
    },
};
use std::collections::HashMap;
use tracing::{error, warn};

/// Light cache of parsed journal `DataObjects` by file offset
///
/// Cache is emptied at end of file parsing
#[derive(Debug, Default)]
pub(crate) struct ObjectCache {
    /// `HashMap` of parsed `DataObject` values by file offsets
    pub(super) objects: HashMap<u64, DataObject>,
}

impl ObjectCache {
    /// Initialize a new `ObjectCache`
    pub(crate) fn new() -> Self {
        Self {
            objects: HashMap::new(),
        }
    }

    /// Number of unique cached `DataObjects`
    pub(crate) fn len(&self) -> usize {
        self.objects.len()
    }

    /// Check for `DataObject` in our cache.  
    /// If not found, then we will lookup in the journal file and cache for later lookups
    pub(crate) fn resolve(
        &mut self,
        reader: &mut AccessorReader,
        offset: u64,
        is_compact: bool,
    ) -> Result<DataObject, JournalError> {
        if let Some(cached) = self.objects.get(&offset) {
            return Ok(cached.clone());
        }

        let object_header = ObjectHeader::parse_header(reader, offset)?;
        if object_header.obj_type != ObjectType::Data {
            warn!("Did not get Data object type at offset {offset}");
            return Err(JournalError::ObjectHeader);
        }

        let data_object = match DataObject::parse_data_object(
            &object_header.payload,
            is_compact,
            &object_header.flag,
        ) {
            Ok((_, result)) => result,
            Err(_err) => {
                error!("Could not parse data object at offset {offset}");
                return Err(JournalError::ObjectHeader);
            }
        };

        self.objects.insert(offset, data_object.clone());

        Ok(data_object)
    }
}
