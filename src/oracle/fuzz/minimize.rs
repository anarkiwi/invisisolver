use anyhow::Result;

/// The input fails and the empty edit set passes. Every single removal
/// from the result passes, even when failure is nonmonotonic.
pub(super) fn reduce(
    mut edits: Vec<usize>,
    mut fails: impl FnMut(&[usize]) -> Result<bool>,
) -> Result<Vec<usize>> {
    let mut parts = 2;
    'refine: while edits.len() > 1 {
        let len = edits.len();
        let count = parts;
        let bounds = |i: usize| i * (len / parts) + i.min(len % parts);
        for i in 0..count {
            let chunk = &edits[bounds(i)..bounds(i + 1)];
            if fails(chunk)? {
                edits = chunk.to_vec();
                parts = 2;
                continue 'refine;
            }
        }
        if parts > 2 {
            let mut candidate = Vec::with_capacity(len - 1);
            for i in 0..count {
                candidate.clear();
                candidate.extend_from_slice(&edits[..bounds(i)]);
                candidate.extend_from_slice(&edits[bounds(i + 1)..]);
                if fails(&candidate)? {
                    edits = candidate;
                    parts -= 1;
                    continue 'refine;
                }
            }
        }
        if parts == len {
            break;
        }
        parts = (2 * parts).min(len);
    }
    Ok(edits)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisits_removals_after_nonmonotonic_changes() -> Result<()> {
        let fails = |s: &[usize]| matches!(s, [1, 2, 3, 4] | [1, 2, 3] | [2, 3]);
        assert_eq!(reduce(vec![1, 2, 3, 4], |s| Ok(fails(s)))?, [2, 3]);
        Ok(())
    }

    #[test]
    fn isolated_and_distributed_failures() -> Result<()> {
        assert_eq!(reduce((0..17).collect(), |s| Ok(s.contains(&11)))?, [11]);
        let required = [0, 5, 8, 13, 16];
        assert_eq!(
            reduce((0..17).collect(), |s| Ok(required
                .iter()
                .all(|x| s.contains(x))))?,
            required
        );
        assert!(reduce(vec![1, 2], |_| anyhow::bail!("replay error")).is_err());
        Ok(())
    }
}
