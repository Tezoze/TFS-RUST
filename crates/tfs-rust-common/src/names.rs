//! Finds the name a mistyped one was meant to be, for "did you mean" messages.

/// How many letters are missing, too many, wrong or swapped with their neighbour.
pub fn typing_mistakes(a: &str, b: &str) -> usize {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut before_last: Vec<usize> = Vec::new();
    let mut last: Vec<usize> = (0..=b.len()).collect();
    for i in 1..=a.len() {
        let mut row = vec![i];
        for j in 1..=b.len() {
            let wrong = usize::from(a[i - 1] != b[j - 1]);
            let mut best = (last[j] + 1).min(row[j - 1] + 1).min(last[j - 1] + wrong);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                best = best.min(before_last[j - 2] + 1);
            }
            row.push(best);
        }
        before_last = std::mem::replace(&mut last, row);
    }
    last[b.len()]
}

/// The one of `known` that `name` most likely was meant to be, whatever the case: at most two
/// mistakes off, one in a short name. The first one wins a tie.
pub fn closest_name<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let name = name.to_lowercase();
    let allowed = if name.len() <= 5 { 1 } else { 2 };
    known
        .into_iter()
        .map(|candidate| (typing_mistakes(&name, &candidate.to_lowercase()), candidate))
        .filter(|(distance, _)| *distance <= allowed)
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typo_finds_its_name() {
        let known = ["max", "max_health", "mana_cost"];
        assert_eq!(closest_name("maxHealth", known), Some("max_health"));
        assert_eq!(closest_name("man_cost", known), Some("mana_cost"));
        assert_eq!(closest_name("mex", known), Some("max"));
        assert_eq!(closest_name("amx", known), Some("max"));
        assert_eq!(closest_name("min", known), None);
        assert_eq!(closest_name("experience", known), None);
    }
}
