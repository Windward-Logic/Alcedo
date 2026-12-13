//! One untagged `FETCH` response, read by [`crate::answer`].
//!
//! async-imap's own `Fetch` can only be built inside that crate, from the
//! stream that drops the tagged status, so the answer is read here and this
//! type gives the same view of each response.

use async_imap::imap_proto::Response;
use async_imap::imap_proto::types::{
    AttributeValue, BodyStructure, Envelope, MessageSection, SectionPath,
};
use async_imap::types::Flag;
use chrono::{DateTime, FixedOffset};

/// RFC 3501 `date-time`, as `INTERNALDATE` carries it.
const INTERNALDATE_FORMAT: &str = "%d-%b-%Y %H:%M:%S %z";

/// The attributes of one `* n FETCH (…)` response.
#[derive(Debug)]
pub(crate) struct FetchItem {
    attributes: Vec<AttributeValue<'static>>,
    /// `UID`, when the response carries one.
    pub(crate) uid: Option<u32>,
    /// `RFC822.SIZE`, when asked for.
    pub(crate) size: Option<u32>,
    /// `MODSEQ` (CONDSTORE), when the server sent it.
    pub(crate) modseq: Option<u64>,
}

impl FetchItem {
    /// The FETCH in `response`; `None` for any other response.
    pub(crate) fn from_response(response: Response<'static>) -> Option<Self> {
        let Response::Fetch(_, attributes) = response else {
            return None;
        };
        let (mut uid, mut size, mut modseq) = (None, None, None);
        for attribute in &attributes {
            match *attribute {
                AttributeValue::Uid(value) => uid = Some(value),
                AttributeValue::Rfc822Size(value) => size = Some(value),
                AttributeValue::ModSeq(value) => modseq = Some(value),
                _ => {}
            }
        }
        Some(Self {
            attributes,
            uid,
            size,
            modseq,
        })
    }

    fn attributes(&self) -> &[AttributeValue<'static>] {
        &self.attributes
    }

    fn first<'a, T: ?Sized + 'a>(
        &'a self,
        pick: impl FnMut(&'a AttributeValue<'static>) -> Option<&'a T>,
    ) -> Option<&'a T> {
        self.attributes().iter().find_map(pick)
    }

    pub(crate) fn flags(&self) -> impl Iterator<Item = Flag<'_>> {
        self.attributes()
            .iter()
            .filter_map(|attribute| match attribute {
                AttributeValue::Flags(flags) => Some(flags),
                _ => None,
            })
            .flatten()
            .map(|flag| Flag::from(flag.as_ref()))
    }

    /// `BODY[HEADER]` or `RFC822.HEADER`.
    pub(crate) fn header(&self) -> Option<&[u8]> {
        self.first(|attribute| match attribute {
            AttributeValue::BodySection {
                section: Some(SectionPath::Full(MessageSection::Header)),
                data: Some(data),
                ..
            }
            | AttributeValue::Rfc822Header(Some(data)) => Some(data.as_ref()),
            _ => None,
        })
    }

    /// `BODY[]` or `RFC822`: the whole message, or the prefix asked for.
    pub(crate) fn body(&self) -> Option<&[u8]> {
        self.first(|attribute| match attribute {
            AttributeValue::BodySection {
                section: None,
                data: Some(data),
                ..
            }
            | AttributeValue::Rfc822(Some(data)) => Some(data.as_ref()),
            _ => None,
        })
    }

    /// `BODY[TEXT]` or `RFC822.TEXT`.
    pub(crate) fn text(&self) -> Option<&[u8]> {
        self.first(|attribute| match attribute {
            AttributeValue::BodySection {
                section: Some(SectionPath::Full(MessageSection::Text)),
                data: Some(data),
                ..
            }
            | AttributeValue::Rfc822Text(Some(data)) => Some(data.as_ref()),
            _ => None,
        })
    }

    /// `BODY[path]` for exactly this section path.
    pub(crate) fn section(&self, path: &SectionPath) -> Option<&[u8]> {
        self.first(|attribute| match attribute {
            AttributeValue::BodySection {
                section: Some(section),
                data: Some(data),
                ..
            } if section == path => Some(data.as_ref()),
            _ => None,
        })
    }

    pub(crate) fn envelope(&self) -> Option<&Envelope<'_>> {
        self.first(|attribute| match attribute {
            AttributeValue::Envelope(envelope) => Some(&**envelope),
            _ => None,
        })
    }

    pub(crate) fn bodystructure(&self) -> Option<&BodyStructure<'_>> {
        self.first(|attribute| match attribute {
            AttributeValue::BodyStructure(structure) => Some(structure),
            _ => None,
        })
    }

    /// `INTERNALDATE`; `None` when missing or not a valid `date-time`.
    pub(crate) fn internal_date(&self) -> Option<DateTime<FixedOffset>> {
        let date = self.first(|attribute| match attribute {
            AttributeValue::InternalDate(date) => Some(date.as_ref()),
            _ => None,
        })?;
        DateTime::parse_from_str(date, INTERNALDATE_FORMAT).ok()
    }
}
