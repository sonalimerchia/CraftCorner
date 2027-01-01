mod app;
mod sidebar;

use leptos::prelude::*;

fn main() {
    console_error_panic_hook::set_once();
    leptos::mount::mount_to_body(app::App);
    if let Some(shell) = document().get_element_by_id("shell") {
        shell.remove();
    }
}
