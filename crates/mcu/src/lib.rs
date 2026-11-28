//! Microcontroller backends and peripheral models.

/// Number of MCU backends compiled in. Scaffold = 0; tasks add QEMU/simavr/Renode.
pub fn backend_count() -> usize {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffold_has_no_backends_yet() {
        assert_eq!(backend_count(), 0);
    }
}
