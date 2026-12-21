//! Assay design system: role-based tokens and shared components.
//!
//! Rule: every colour, text size, radius and spacing lives in [`theme`]; components are
//! `RenderOnce` and take explicit input, never app state. Missing a variant? Add it here instead of
//! drawing it again in `assay-app`.

#![recursion_limit = "256"]

pub mod colormap;
pub mod components;
pub mod theme;

pub use components::*;
