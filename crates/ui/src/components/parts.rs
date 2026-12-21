//! Small shared parts: icon and text input.
//! Copied from duchuynguyen93/timbre parts.rs (MIT), progress bar dropped.

use gpui_kit::component::input::Input;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::*;
use gpui_kit::*;

pub type Handler = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// SVG icon by name (`icons/<name>.svg` in the app bundle).
pub fn icon(name: &str, size: Pixels, color: Hsla) -> Svg {
    svg()
        .path(format!("icons/{name}.svg"))
        .size(size)
        .flex_none()
        .text_color(color)
}

/// Single-line text input.
#[derive(IntoElement)]
pub struct TextField {
    state: Entity<InputState>,
}

impl TextField {
    pub fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
        }
    }
}

impl RenderOnce for TextField {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        Input::new(&self.state).cleanable(true)
    }
}
