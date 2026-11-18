//! Embedded images.

use crate::{
    model::Element,
    shape::{Built, ShapeContext},
};

pub fn build_image(_el: &Element, _ctx: &ShapeContext) -> Option<Built> {
    None
}
