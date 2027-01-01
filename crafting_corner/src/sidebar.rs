use leptos::prelude::*;
use leptos_router::{components::A, hooks::use_location};

type Link = (&'static str, &'static str);

const PROJECTS: &[Link] = &[
    ("/", "All projects"),
    ("/projects/crochet", "Crochet"),
    ("/projects/knitting", "Knitting"),
    ("/projects/embroidery", "Embroidery"),
    ("/projects/digital-art", "Digital Art"),
];
const RESEARCH: &[Link] = &[
    ("/research", "All research"),
    ("/research/youtube", "YouTube"),
    ("/research/ravelry", "Ravelry"),
    ("/research/links", "Assorted Links"),
];

/// `on_navigate` runs whenever a link is chosen.
#[component]
pub fn Sidebar(on_navigate: impl Fn() + Copy + Send + Sync + 'static) -> impl IntoView {
    let link = move |(href, label): Link| {
        view! {
            <li>
                <A href=href exact=true on:click=move |_| on_navigate()>{label}</A>
            </li>
        }
    };
    let group = move |title: &'static str, links: &'static [Link]| {
        let pathname = use_location().pathname;
        // Opens the group when navigation enters it. A memo, so moving within
        // the group doesn't undo a manual collapse.
        let active = Memo::new(move |_| links.iter().any(|(href, _)| *href == pathname.get()));
        view! {
            <li>
                <details prop:open=active>
                    <summary>{title}</summary>
                    <ul>{links.iter().copied().map(link).collect_view()}</ul>
                </details>
            </li>
        }
    };

    view! {
        <nav id="sidebar" aria-label="Main">
            <ul>
                {group("Projects", PROJECTS)}
                {link(("/archive", "Archive"))}
                {link(("/threads", "ThreadTracker"))}
                {link(("/cart", "Cart"))}
                {group("Research", RESEARCH)}
            </ul>
        </nav>
    }
}
