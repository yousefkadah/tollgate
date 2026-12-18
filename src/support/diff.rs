use serde::Serialize;

/// One line of a line-by-line comparison.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiffLine {
    /// ` `, `-` or `+`.
    pub op: char,
    pub text: String,
}

/// Compares two texts line by line, keeping the longest common run of lines.
pub fn lines(before: &str, after: &str) -> Vec<DiffLine> {
    let old: Vec<&str> = before.lines().collect();
    let new: Vec<&str> = after.lines().collect();

    let mut common = vec![vec![0u32; new.len() + 1]; old.len() + 1];
    for i in (0..old.len()).rev() {
        for j in (0..new.len()).rev() {
            common[i][j] = if old[i] == new[j] {
                common[i + 1][j + 1] + 1
            } else {
                common[i + 1][j].max(common[i][j + 1])
            };
        }
    }

    let line = |op, text: &str| DiffLine {
        op,
        text: text.to_string(),
    };
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::new();
    while i < old.len() && j < new.len() {
        if old[i] == new[j] {
            out.push(line(' ', old[i]));
            i += 1;
            j += 1;
        } else if common[i + 1][j] >= common[i][j + 1] {
            out.push(line('-', old[i]));
            i += 1;
        } else {
            out.push(line('+', new[j]));
            j += 1;
        }
    }
    out.extend(old[i..].iter().map(|text| line('-', text)));
    out.extend(new[j..].iter().map(|text| line('+', text)));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_removed_and_added_lines() {
        let ops: String = lines("a\nb\nc", "a\nx\nc\nd").iter().map(|l| l.op).collect();
        assert_eq!(ops, " -+ +");
    }
}
