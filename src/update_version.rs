use anyhow::{Context, Result, ensure};

pub fn version(s: &str) -> Result<[u32; 3]> {
    let mut parts = s.split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next().context("Incomplete release version.")?;
        *n = part.parse().context("Invalid release version.")?;
        ensure!(part == n.to_string(), "Invalid release version.");
    }
    ensure!(parts.next().is_none(), "Invalid release version.");
    Ok(result)
}
