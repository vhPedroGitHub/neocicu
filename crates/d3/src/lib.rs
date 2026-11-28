//! 3D modeling and export.

pub fn units_label() -> &'static str {
    "mm (SI), Z-up"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units() {
        assert!(units_label().contains("mm"));
    }
}
