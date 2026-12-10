//! Which rows are selected. It covers the whole list, not only the rows on
//! screen, and knows only ids: the list supplies the order. The click and key
//! rules are those of the GNOME list (GTK `MultiSelection`).

use std::collections::HashSet;

use alcedo_core::MessageId;

#[derive(Debug, Default)]
pub(super) struct Selection {
    ids: HashSet<MessageId>,
    /// Where a Shift range starts.
    anchor: Option<MessageId>,
    /// The row the keyboard is on. It may be unselected (after Ctrl+click).
    focus: Option<MessageId>,
}

impl Selection {
    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    pub fn contains(&self, id: MessageId) -> bool {
        self.ids.contains(&id)
    }

    pub fn ids(&self) -> &HashSet<MessageId> {
        &self.ids
    }

    pub fn anchor(&self) -> Option<MessageId> {
        self.anchor
    }

    pub fn focus(&self) -> Option<MessageId> {
        self.focus
    }

    /// The selected message when there is exactly one: the one the reader shows.
    pub fn single(&self) -> Option<MessageId> {
        (self.ids.len() == 1)
            .then(|| self.ids.iter().next().copied())
            .flatten()
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    /// A plain click or an arrow key: only `ids`, the last one focused.
    pub fn replace(&mut self, ids: &[MessageId]) {
        self.ids = ids.iter().copied().collect();
        self.focus = ids.last().copied();
        self.anchor = self.focus;
    }

    /// Ctrl+click: add the row or take it out; it becomes focus and anchor.
    pub fn toggle(&mut self, id: MessageId) {
        if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
        self.focus = Some(id);
        self.anchor = Some(id);
    }

    /// Shift+click: exactly `rows` (the list between `anchor` and `target`).
    /// The anchor stays, so the next Shift+click starts from the same row.
    pub fn set_range(
        &mut self,
        rows: impl IntoIterator<Item = MessageId>,
        anchor: MessageId,
        target: MessageId,
    ) {
        self.ids = rows.into_iter().collect();
        self.anchor = Some(anchor);
        self.focus = Some(target);
    }

    /// Select every row; focus and anchor stay where they were.
    pub fn select_all(&mut self, rows: impl IntoIterator<Item = MessageId>) {
        self.ids = rows.into_iter().collect();
    }

    /// Move the keyboard cursor without changing what is selected.
    pub fn set_focus(&mut self, focus: Option<MessageId>) {
        self.focus = focus;
    }

    /// Forget rows that left the list.
    pub fn retain_listed(&mut self, is_listed: impl Fn(MessageId) -> bool) {
        self.ids.retain(|id| is_listed(*id));
        self.anchor = self.anchor.filter(|id| is_listed(*id));
        self.focus = self.focus.filter(|id| is_listed(*id));
    }
}
