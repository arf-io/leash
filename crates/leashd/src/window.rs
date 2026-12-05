use leash_api::{Anchor, Row, Window, WindowPosition, WindowRows};

pub fn take_window<K, V>(mut rows: Vec<Row<K, V>>, window: &Window) -> WindowRows<K, V> {
    let total = rows.len();
    let at = match &window.anchor {
        Anchor::Start => 0,
        Anchor::End => total,
        Anchor::At { sort_key } => rows.partition_point(|row| row.sort_key < *sort_key),
    };
    let first = at.saturating_sub(usize::from(window.before));
    let end = at.saturating_add(usize::from(window.after)).min(total);
    WindowRows {
        position: WindowPosition {
            total: total as u64,
            before: first as u64,
        },
        rows: rows.drain(first..end).collect(),
    }
}
