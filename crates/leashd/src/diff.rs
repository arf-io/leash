//! Compare only verified, exportable file bytes. Bound work and wire response independently.
use leash_api::{DiffLine, FileDiff, Refusal};
use leash_model::Custody;
use leash_store::Archive;

pub(crate) fn compare(
    archive: &Archive,
    before: &Custody,
    after: &Custody,
) -> Result<FileDiff, Refusal> {
    if before.blob == after.blob {
        return Ok(FileDiff::Identical);
    }
    let size = FileDiff::TooLarge {
        before_bytes: before.length,
        after_bytes: after.length,
    };
    if before.length.max(after.length) > 262144 {
        return Ok(size);
    }
    let old = archive.read(before).map_err(|_| Refusal::Unavailable)?;
    let new = archive.read(after).map_err(|_| Refusal::Unavailable)?;
    let text = |b: &[u8]| !b.contains(&0) && std::str::from_utf8(b).is_ok();
    if !text(&old) || !text(&new) {
        return Ok(FileDiff::Binary {
            before_bytes: before.length,
            after_bytes: after.length,
        });
    }
    Ok(lines(
        std::str::from_utf8(&old).unwrap(),
        std::str::from_utf8(&new).unwrap(),
    )
    .unwrap_or(size))
}

/// Equal leading/trailing lines require no matrix; remaining edits use longest common subsequence.
fn lines(before: &str, after: &str) -> Option<FileDiff> {
    let old: Vec<_> = before.split_inclusive('\n').collect();
    let new: Vec<_> = after.split_inclusive('\n').collect();
    let prefix = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
    let (old, new) = (&old[prefix..], &new[prefix..]);
    let suffix = old
        .iter()
        .rev()
        .zip(new.iter().rev())
        .take_while(|(a, b)| a == b)
        .count();
    let (old, new) = (&old[..old.len() - suffix], &new[..new.len() - suffix]);
    let width = new.len() + 1;
    let cells = (old.len() + 1).checked_mul(width)?;
    if cells > 1_000_000 {
        return None;
    }
    let mut lengths = vec![0u32; cells];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            let at = i * width + j;
            lengths[at] = if old[i] == new[j] {
                1 + lengths[at + width + 1]
            } else {
                lengths[at + 1].max(lengths[at + width])
            };
        }
    }
    let (mut i, mut j) = (0, 0);
    let mut edits = Vec::new();
    let mut omitted = 0;
    while i < old.len() || j < new.len() {
        if i < old.len() && j < new.len() && old[i] == new[j] {
            i += 1;
            j += 1;
            continue;
        }
        let (from, to, line) = if i < old.len()
            && (j == new.len() || lengths[(i + 1) * width + j] >= lengths[i * width + j + 1])
        {
            i += 1;
            (Some((prefix + i) as u32), None, old[i - 1])
        } else {
            j += 1;
            (None, Some((prefix + j) as u32), new[j - 1])
        };
        if edits.len() == 200 {
            omitted += 1;
            continue;
        }
        let content = line.strip_suffix('\n').unwrap_or(line);
        let end = content
            .char_indices()
            .nth(256)
            .map_or(content.len(), |(offset, _)| offset);
        edits.push(DiffLine {
            before: from,
            after: to,
            text: content[..end].into(),
            clipped: end < content.len(),
            newline: line.ends_with('\n'),
        });
    }
    Some(FileDiff::Text {
        lines: edits,
        omitted,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_keep_line_numbers_and_the_missing_final_newline() {
        let Some(FileDiff::Text { lines, omitted: 0 }) =
            lines("one\ntwo\nthree\nfour\n", "one\nnew\nthree\nfour")
        else {
            panic!()
        };
        assert_eq!(
            lines
                .iter()
                .map(|l| (l.before, l.after, l.newline))
                .collect::<Vec<_>>(),
            [
                (Some(2), None, true),
                (None, Some(2), true),
                (Some(4), None, true),
                (None, Some(4), false)
            ]
        );
    }
}
