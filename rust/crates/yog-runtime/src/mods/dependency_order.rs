//! Validate required runtime mod dependencies before registration.
use std::{collections::HashMap, fmt};

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Error {
    Duplicate(String),
    Missing(Vec<(String, String)>),
    Cycle,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Duplicate(id) => write!(f, "duplicate Yog mod id `{id}`"),
            Self::Missing(entries) => {
                f.write_str("Missing required Yog mods in yog-mods/:")?;
                for (id, dep) in entries {
                    write!(f, "\n  {id} requires {dep}")?;
                }
                f.write_str("\nInstall the required .yog packages and restart the game.")
            }
            Self::Cycle => f.write_str("circular required Yog mod dependency"),
        }
    }
}

pub(super) fn resolve<'a>(
    mods: impl IntoIterator<Item = (&'a str, &'a [String])>,
) -> Result<Vec<usize>, Error> {
    let mods: Vec<_> = mods.into_iter().collect();
    let mut by_id = HashMap::with_capacity(mods.len());
    for (index, (id, _)) in mods.iter().enumerate() {
        if by_id.insert(*id, index).is_some() {
            return Err(Error::Duplicate((*id).into()));
        }
    }
    let mut in_degree = vec![0usize; mods.len()];
    let mut adjacent = vec![Vec::new(); mods.len()];
    let mut missing = Vec::new();
    for (index, (id, dependencies)) in mods.iter().enumerate() {
        for dependency in *dependencies {
            if let Some(&from) = by_id.get(dependency.as_str()) {
                adjacent[from].push(index);
                in_degree[index] += 1;
            } else {
                missing.push(((*id).to_owned(), dependency.clone()));
            }
        }
    }
    if !missing.is_empty() {
        missing.sort();
        missing.dedup();
        return Err(Error::Missing(missing));
    }
    let mut queue: Vec<_> = (0..mods.len()).filter(|&i| in_degree[i] == 0).collect();
    let mut order = Vec::with_capacity(mods.len());
    while let Some(index) = queue.pop() {
        order.push(index);
        for &dependent in &adjacent[index] {
            in_degree[dependent] -= 1;
            if in_degree[dependent] == 0 {
                queue.push(dependent);
            }
        }
    }
    if order.len() == mods.len() {
        Ok(order)
    } else {
        Err(Error::Cycle)
    }
}

#[cfg(test)]
mod tests;
