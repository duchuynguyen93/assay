//! Shared components. Each is a `RenderOnce` taking explicit input; none reads app state.

mod button;
mod card;
mod chip;
mod parts;
mod segmented;

pub use button::{Button, ButtonKind, IconButton};
pub use card::Card;
pub use chip::{Chip, FilterChip, VerdictBadge};
pub use parts::{Handler, TextField, icon};
pub use segmented::Segmented;
