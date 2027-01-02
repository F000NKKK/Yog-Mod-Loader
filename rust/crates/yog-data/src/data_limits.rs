/// Resource budgets for reading untrusted typed game data. Callers handling larger
/// trusted documents can supply larger limits; container depth remains bounded.
#[derive(Clone, Copy, Debug)]
pub struct DataLimits {
    pub max_bytes: usize,
    pub max_values: usize,
}

impl Default for DataLimits {
    fn default() -> Self {
        Self {
            max_bytes: 16 * 1024 * 1024,
            max_values: 1_000_000,
        }
    }
}
