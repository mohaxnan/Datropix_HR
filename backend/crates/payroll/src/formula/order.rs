//! In which order formulas that use each other are worked out.

use std::collections::{BTreeMap, BTreeSet};

/// `uses`: the code of each item with a formula → the items it names. What has no formula is no step, and the item itself
/// is the amount entered for the employee, so neither makes a circle. Ok: every code once, after everything it uses. Err:
/// the codes of one circle, in the order they use each other.
pub fn order_of(uses: &BTreeMap<String, BTreeSet<String>>) -> Result<Vec<String>, Vec<String>> {
    let needs = |code: &String| -> Vec<&String> {
        let named = uses.get(code).into_iter().flatten();
        named
            .filter(|used| *used != code && uses.contains_key(*used))
            .collect()
    };
    let mut waits: BTreeMap<&String, usize> =
        uses.keys().map(|code| (code, needs(code).len())).collect();
    let mut users: BTreeMap<&String, Vec<&String>> = BTreeMap::new();
    for code in uses.keys() {
        for used in needs(code) {
            users.entry(used).or_default().push(code);
        }
    }
    let mut ready: Vec<&String> = waits
        .iter()
        .filter(|(_, count)| **count == 0)
        .map(|(code, _)| *code)
        .collect();
    let mut order = Vec::with_capacity(uses.len());
    while let Some(code) = ready.pop() {
        waits.remove(code);
        order.push(code.clone());
        for user in users.get(code).into_iter().flatten() {
            if let Some(count) = waits.get_mut(user) {
                *count -= 1;
                if *count == 0 {
                    ready.push(user);
                }
            }
        }
    }
    // Everything left waits for something that is left too: walking along it comes back to where it was.
    let Some(start) = waits.keys().next().copied() else {
        return Ok(order);
    };
    let mut walked = vec![start];
    loop {
        let last = walked[walked.len() - 1];
        let Some(next) = needs(last)
            .into_iter()
            .find(|used| waits.contains_key(used))
        else {
            return Err(walked.into_iter().cloned().collect());
        };
        if let Some(from) = walked.iter().position(|code| *code == next) {
            return Err(walked[from..].iter().map(|code| (*code).clone()).collect());
        }
        walked.push(next);
    }
}
