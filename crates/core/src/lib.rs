//! Núcleo de Vaivén: modelo de documento, animación, geometría vectorial,
//! operaciones de edición, historial e interoperabilidad XML.
//! No depende del navegador ni de la GPU: todo se prueba de forma nativa.

pub mod anim;
pub mod edit;
pub mod fx;
pub mod math;
pub mod model;
pub mod motion;
pub mod path;
pub mod shapes;
pub mod xml;

pub use anim::{Ease, Key, Prop, Repeat};
pub use math::Mat4;
pub use model::*;
