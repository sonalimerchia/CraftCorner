use leptos::{ev, prelude::*};
use leptos_router::{
    components::{Route, Router, Routes},
    path,
};

use crate::sidebar::Sidebar;

/// At this width and up the sidebar sits beside the page instead of over it.
/// Keep in sync with the media query in styles.css.
const WIDE_PX: f64 = 768.0;

fn is_wide() -> bool {
    window()
        .inner_width()
        .ok()
        .and_then(|width| width.as_f64())
        .is_some_and(|width| width >= WIDE_PX)
}

#[component]
pub fn App() -> impl IntoView {
    let nav_open = RwSignal::new(is_wide());
    let toggle = NodeRef::<leptos::html::Button>::new();

    // Closes the drawer on narrow screens; the wide sidebar stays put.
    let dismiss = move || {
        if nav_open.get_untracked() && !is_wide() {
            nav_open.set(false);
            // Focus would otherwise be lost along with the hidden sidebar.
            if let Some(button) = toggle.get_untracked() {
                let _ = button.focus();
            }
        }
    };
    let _ = window_event_listener(ev::keydown, move |event| {
        if event.key() == "Escape" {
            dismiss();
        }
    });

    view! {
        <Router>
            <header>
                <button
                    type="button"
                    class="menu"
                    node_ref=toggle
                    aria-label="Navigation"
                    aria-controls="sidebar"
                    aria-expanded=move || nav_open.get().to_string()
                    on:click=move |_| nav_open.update(|open| *open = !*open)
                >
                    <span aria-hidden="true">"☰"</span>
                </button>
                <strong>"Crafting Corner"</strong>
            </header>
            <div class="layout" class:nav-open=nav_open>
                <Sidebar on_navigate=dismiss />
                <div class="scrim" on:click=move |_| dismiss()></div>
                <main>
                    <Routes fallback=|| view! { <Page title="Page not found" body="Check the address." /> }>
                        <Route path=path!("/") view=|| view! { <Page title="Projects" body="No projects yet." /> } />
                        <Route path=path!("/projects/crochet") view=|| view! { <Page title="Crochet" body="No crochet projects yet." /> } />
                        <Route path=path!("/projects/knitting") view=|| view! { <Page title="Knitting" body="No knitting projects yet." /> } />
                        <Route path=path!("/projects/embroidery") view=|| view! { <Page title="Embroidery" body="No embroidery projects yet." /> } />
                        <Route path=path!("/projects/digital-art") view=|| view! { <Page title="Digital Art" body="No digital art projects yet." /> } />
                        <Route path=path!("/archive") view=|| view! { <Page title="Archive" body="No archived projects yet." /> } />
                        <Route path=path!("/threads") view=|| view! { <Page title="ThreadTracker" body="No threads tracked yet." /> } />
                        <Route path=path!("/cart") view=|| view! { <Page title="Cart" body="Your cart is empty." /> } />
                        <Route path=path!("/research") view=|| view! { <Page title="Research" body="No links or notes yet." /> } />
                        <Route path=path!("/research/youtube") view=|| view! { <Page title="YouTube" body="No videos yet." /> } />
                        <Route path=path!("/research/ravelry") view=|| view! { <Page title="Ravelry" body="No patterns yet." /> } />
                        <Route path=path!("/research/links") view=|| view! { <Page title="Assorted Links" body="No links yet." /> } />
                    </Routes>
                </main>
            </div>
        </Router>
    }
}

/// Placeholder until each tab has its own component.
#[component]
fn Page(title: &'static str, body: &'static str) -> impl IntoView {
    view! {
        <h1>{title}</h1>
        <p>{body}</p>
    }
}
