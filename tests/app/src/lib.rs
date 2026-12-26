//! What the browser tests drive. Each section covers one area.

mod bridge;
mod elements;

use super_crunch_ui::*;

fn inputs() -> View {
    // Accepts digits only, so other edits have to be undone in the DOM.
    let digits = signal(String::from("1"));
    let locked = signal(true);
    let choice = signal(String::from("b"));
    let text = signal(String::from("line 1\nline 2"));
    let committed = signal(String::from("x"));
    view! {
        <section>
            <input id="digits" value={digits} on:input={move |e| {
                if e.value().bytes().all(|b| b.is_ascii_digit()) { digits.set(e.value().into()) }
            }}/>
            <output id="digits-out">{digits}</output>
            <input id="locked" type="checkbox" checked={locked}/>
            <select id="choice" bind:value={choice}>
                <option value="a">"A"</option><option value="b">"B"</option><option value="c">"C"</option>
            </select>
            <output id="choice-out">{choice}</output>
            <textarea id="text" bind:value={text}/>
            <output id="text-out">{text}</output>
            <input id="committed" value={committed} on:change={move |e| committed.set(e.value().to_uppercase())}/>
            <button id="set-digits" on:click={move |_| digits.set("42".into())}>"42"</button>
        </section>
    }
}

/// Removing a focused element fires `blur` in the middle of a batch.
fn focus() -> View {
    let open = signal(false);
    let blurs = signal(0);
    let focused = signal(0);
    view! {
        <section>
            <button id="open" on:click={move |_| open.set(true)}>"open"</button>
            {show(move || open.get(), move || {
                let input = node_ref();
                let view = view! {
                    <input id="field" ref={input} value={"select me"}
                        on:focus={move |_| focused.update(|n| *n += 1)}
                        on:blur={move |_| blurs.update(|n| *n += 1)}
                        on:keydown={move |e| if e.key() == "Escape" { open.set(false) }}/>
                };
                input.focus_and_select();
                view
            })}
            <output id="focus-out">{focused} "/" {blurs}</output>
        </section>
    }
}

fn strings() -> View {
    let which = signal(0usize);
    let samples = [
        "\u{FEFF}starts with a BOM",
        "é ü 漢字 🎉 \u{1F468}\u{200D}\u{1F469}\u{200D}\u{1F467} 𝄞",
        "<b>&amp; \"quotes\" 'n' \u{0} nul \r\n\ttab\u{A0}",
        "",
    ];
    let long = memo(move || "aé🎉".repeat(which.get() * 20_000));
    view! {
        <section>
            <button id="next-string" on:click={move |_| which.update(|w| *w = (*w + 1) % 4)}>"next"</button>
            <p id="string" title={move || samples[which.get()]}>{move || samples[which.get()]}</p>
            <p id="after-string">"after"</p>
            <p id="long" hidden>{long}</p>
        </section>
    }
}

/// Fragments that move as a unit, inside a keyed list.
fn fragments() -> View {
    let items = signal((0..6u32).collect::<Vec<_>>());
    view! {
        <section>
            <button id="reverse" on:click={move |_| items.update(|i| i.reverse())}>"reverse"</button>
            <button id="rotate" on:click={move |_| items.update(|i| i.rotate_left(2))}>"rotate"</button>
            <button id="shrink" on:click={move |_| items.update(|i| i.truncate(2))}>"shrink"</button>
            <button id="grow" on:click={move |_| items.set((0..9).collect())}>"grow"</button>
            <dl id="list">{each(items, |i| *i, |i| view! {
                <dt>{i}</dt>
                {move || (i.get() % 2 == 0).then(|| view! { <dd>"even"</dd> })}
            })}</dl>
        </section>
    }
}

fn events() -> View {
    let log = signal(String::new());
    let push = move |s: &str| log.update(|l| { l.push_str(s); l.push(' ') });
    view! {
        <section on:click={move |_| push("section")}>
            <div on:mouseenter={move |_| push("enter")} id="hover">
                <a id="link" href="#away" on:click={move |e| { e.prevent_default(); push("link") }}>"link"</a>
                <button id="stop" on:click={move |e| { e.stop_propagation(); push("stop") }}>"stop"</button>
            </div>
            <input id="keys" on:keydown={move |e| push(&format!("{}{}", if e.ctrl() { "ctrl+" } else { "" }, e.key()))}/>
            <button id="clear-log" on:click={move |e| { e.stop_propagation(); log.set(String::new()) }}>"clear"</button>
            <output id="log">{log}</output>
        </section>
    }
}

fn timers() -> View {
    let ticks = signal(0);
    let running = signal(false);
    let late = signal(false);
    view! {
        <section>
            <button id="start-timer" on:click={move |_| {
                running.set(true);
                set_timeout(20.0, move || late.set(true));
            }}>"start"</button>
            <button id="stop-timer" on:click={move |_| running.set(false)}>"stop"</button>
            {show(move || running.get(), move || {
                set_interval(5.0, move || ticks.update(|t| *t += 1));
                "running"
            })}
            <output id="ticks">{ticks}</output>
            <output id="late">{move || if late.get() { "yes" } else { "no" }}</output>
        </section>
    }
}

fn styles() -> View {
    let n = signal(1);
    view! {
        <section>
            <button id="style" on:click={move |_| n.update(|n| *n += 1)}>"style"</button>
            <p id="one-class" class:odd={move || n.get() % 2 == 1}>"one class"</p>
            <svg><g id="one-class-svg" class:odd={move || n.get() % 2 == 1}/></svg>
            <p id="styled" class="  one two  one " style="color:red;margin:1px 2px" class:odd={move || n.get() % 2 == 1}
                style:width={move || format!("{}PX", n.get())} style:--gap={move || format!("{}px", n.get())}
                style:background-color={move || (n.get() % 2 == 0).then_some("#FF0000")}>"styled"</p>
        </section>
    }
}

fn app() -> View {
    view! {
        {inputs()} {focus()} {strings()} {fragments()} {events()} {timers()} {styles()} {bridge::view()} {elements::all()}
    }
}

app!(app);

/// Answers one address itself. Everything else is up to the cache.
async fn answer(request: js::JsObject) -> Option<js::JsObject> {
    let url: String = request.get_as("url").ok()?;
    let name = url.split("/from-wasm/").nth(1)?;
    sleep(1.0).await;
    js::global().construct("Response", (format!("hello {name}"),)).ok()
}
service_worker!(answer);
