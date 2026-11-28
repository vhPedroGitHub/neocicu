//! Schematic capture layer over [`neocicu_model::Model`].

use neocicu_model::Model;

/// A schematic sheet view of a [`Model`].
#[derive(Debug, Clone)]
pub struct Schematic {
    pub model: Model,
}

impl Schematic {
    pub fn from_model(model: &Model) -> Self {
        Self {
            model: model.clone(),
        }
    }

    pub fn component_count(&self) -> usize {
        self.model.component_count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use neocicu_model::ComponentKind;

    #[test]
    fn wraps_model() {
        let mut m = Model::new("x");
        m.add_component("U1", ComponentKind::Microcontroller, "STM32F103");
        let s = Schematic::from_model(&m);
        assert_eq!(s.component_count(), 1);
    }
}
