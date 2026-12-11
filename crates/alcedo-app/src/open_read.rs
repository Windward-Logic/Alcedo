//! Whether opening a message in the reader marks it read.

/// Why the reader is opening a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenCause {
    /// The user clicked or keyed to a message, or the app moved on from one
    /// they had acted on.
    Picked,
    /// Nothing was open, so the app showed the first row by itself.
    FirstRow { of_search: bool },
}

/// A search runs on each pause in typing, so the result it shows by itself
/// stays unread until the user picks it. Every other open marks read.
pub fn marks_read(cause: OpenCause) -> bool {
    cause != OpenCause::FirstRow { of_search: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picked_message_is_marked_read() {
        assert!(marks_read(OpenCause::Picked));
    }

    #[test]
    fn the_result_a_search_shows_by_itself_stays_unread() {
        assert!(!marks_read(OpenCause::FirstRow { of_search: true }));
    }

    #[test]
    fn the_first_row_of_a_folder_is_marked_read() {
        assert!(marks_read(OpenCause::FirstRow { of_search: false }));
    }
}
