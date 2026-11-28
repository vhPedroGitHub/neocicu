//! Persistence: `.ncic` project format + libraries.

/// On-disk format identifier written into project files.
pub const FORMAT_ID: &str = "neocicu-project/1";

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_id() {
        assert!(FORMAT_ID.starts_with("neocicu-project/"));
    }
}
