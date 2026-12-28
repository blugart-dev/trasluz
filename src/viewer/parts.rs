//! What the page has for one image: its list of series, the image with all that
//! is on it, its tools and its help. The page may show two side by side, and the
//! second one is the same with other names.

use crate::doctor::{Language, esc};

/// What the names of the elements of the second image end with, and those of the
/// third one.
const OTHERS: [&str; 2] = ["-b", "-c"];

/// In the order in which they are in the page, each one in its own place.
pub(super) struct Parts {
    pub(super) choice: String,
    pub(super) notes: String,
    pub(super) screen: String,
    pub(super) tools: String,
    pub(super) more: String,
}

/// The names of the elements of some HTML.
fn names(html: &str) -> impl Iterator<Item = &str> {
    html.split(" id=\"")
        .skip(1)
        .filter_map(|rest| rest.split_once('"'))
        .map(|(name, _)| name)
}

impl Parts {
    /// The same for the second image and the third one, out of sight until they
    /// are wanted. The script fills in the list of series, which may be long.
    pub(super) fn others(lang: Language) -> [Self; 2] {
        OTHERS.map(|suffix| Self::other(lang, suffix))
    }

    fn other(lang: Language, suffix: &str) -> Self {
        let first = Self::new(lang, "", "");
        let label = esc(lang.texts().viewer.other_series);
        let choice = first
            .choice
            .replacen(&esc(lang.texts().viewer.series), &label, 1);
        let other = |html: &str, hidden: bool| {
            let mut out = html.to_string();
            for name in names(html) {
                for attribute in ["id", "for"] {
                    let old = format!(" {attribute}=\"{name}\"");
                    out = out.replace(&old, &format!(" {attribute}=\"{name}{suffix}\""));
                }
            }
            match hidden {
                true => out.replacen('>', " hidden>", 1),
                false => out,
            }
        };
        Self {
            choice: other(&choice, true),
            notes: other(&first.notes, true),
            screen: other(&first.screen, true),
            tools: other(&first.tools, true),
            more: other(&first.more, true),
        }
    }

    /// The style of the page: what it says of the first image is for all.
    pub(super) fn style(css: &str) -> String {
        let parts = Self::new(Language::En, "", "");
        let all = [
            parts.choice,
            parts.notes,
            parts.screen,
            parts.tools,
            parts.more,
        ]
        .concat();
        let mut out = String::with_capacity(2 * css.len());
        let mut rest = css;
        while let Some(at) = rest.find('#') {
            let (before, after) = rest.split_at(at);
            out.push_str(before);
            let is_name = |letter: char| letter.is_ascii_alphanumeric() || letter == '-';
            let end = after[1..].find(|letter| !is_name(letter));
            let (name, next) = after.split_at(end.map_or(after.len(), |end| end + 1));
            match names(&all).any(|one| one == &name[1..]) {
                true => {
                    let others = OTHERS.map(|suffix| format!(",{name}{suffix}")).concat();
                    out.push_str(&format!(":is({name}{others})"));
                }
                false => out.push_str(name),
            }
            rest = next;
        }
        out.push_str(rest);
        out
    }

    pub(super) fn new(lang: Language, series: &str, notes: &str) -> Self {
        let choice = format!(
            "<p id=\"choice\"><label for=\"series\">{}</label> <select id=\"series\">{series}</select></p>",
            esc(lang.texts().viewer.series)
        );
        Self {
            choice,
            notes: format!("<div id=\"notes\">{notes}</div>"),
            screen: screen(lang),
            tools: tools(lang),
            more: more(lang),
        }
    }
}

fn button(id: &str, text: &str) -> String {
    format!("<button type=\"button\" id=\"{id}\">{}</button>", esc(text))
}

fn switch(id: &str, text: &str) -> String {
    button(id, text).replace("id=", "aria-pressed=\"false\" id=")
}

/// A button with a sign, and what it does for who does not see it.
fn arrow(id: &str, sign: &str, text: &str) -> String {
    let text = esc(text);
    format!(
        "<button type=\"button\" id=\"{id}\" aria-label=\"{text}\" title=\"{text}\">{sign}</button>"
    )
}

/// To play the clips of a series, with the drawings of its button.
fn cine(lang: Language) -> String {
    let texts = &lang.texts().viewer;
    let speeds: String = [0.25, 0.5, 1.0, 2.0]
        .iter()
        .map(|times| {
            let selected = if *times == 1.0 { " selected" } else { "" };
            let shown = lang.millimetres(*times);
            format!("<option value=\"{times}\"{selected}>×{shown}</option>")
        })
        .collect();
    let (play, pause, speed) = (esc(texts.play), esc(texts.pause), esc(texts.speed));
    format!(
        "<div id=\"cine\" hidden><button type=\"button\" id=\"play\" aria-label=\"{play}\" title=\"{play}\" data-play=\"{play}\" data-pause=\"{pause}\"><svg viewBox=\"0 0 10 10\" aria-hidden=\"true\"><path class=\"start\" d=\"M2 1l7 4-7 4z\"/><path class=\"stop\" d=\"M2 1h2v8h-2zM6 1h2v8h-2z\"/></svg></button><label for=\"speed\">{speed}</label><select id=\"speed\">{speeds}</select><span id=\"pace\"></span></div>"
    )
}

/// The image and all that is on it.
fn screen(lang: Language) -> String {
    let texts = &lang.texts().viewer;
    let [left, right, top, bottom] = ["left", "right", "top", "bottom"]
        .map(|side| format!("<span class=\"side\" id=\"side-{side}\"></span>"));
    // What is said of measuring there, over the image: one at a time.
    let hints = [
        ("second-line", texts.second_line),
        ("cannot-measure", texts.cannot_measure),
        ("no-areas", texts.no_areas),
        ("outside-scale", texts.outside_scale),
        ("no-volume", texts.no_volume),
    ]
    .map(|(id, text)| {
        let text = esc(text);
        format!("<p class=\"hint\" id=\"{id}\" role=\"status\" hidden>{text}</p>")
    })
    .join("\n");
    format!(
        "<div id=\"screen\">
<p id=\"whose\" class=\"whose\"></p>
<p id=\"about\" hidden></p>
<div id=\"stage\">
<canvas id=\"picture\" role=\"img\" aria-label=\"{image}\"></canvas>
<div id=\"missing\" aria-hidden=\"true\"></div>
<div id=\"no-pet\" aria-hidden=\"true\"></div>
<svg id=\"crossing\" aria-hidden=\"true\"><path class=\"under\"/><path id=\"crossing-line\"/></svg>
<svg id=\"balls\" aria-hidden=\"true\"><path class=\"under\"/><path/></svg>
<svg id=\"outlines\" aria-hidden=\"true\"><path class=\"under\"/><path/></svg>
<div id=\"tags\" aria-hidden=\"true\"></div>
<svg id=\"ruler\" aria-hidden=\"true\"><path class=\"under\"/><path/></svg>
<div id=\"readings\" aria-hidden=\"true\"></div>
<p id=\"unreadable\" role=\"status\" hidden>{cannot_show}</p>
<p id=\"refused\" role=\"status\" hidden></p>
<p id=\"loading\" role=\"status\">{loading}</p>
<div id=\"over\">
<div id=\"over-top\">
{hints}
<div class=\"corners\"><p id=\"plane\"></p>
<p id=\"shade\" data-width=\"{width}\" data-level=\"{level}\"></p>
{top}
<p id=\"scale\" data-lost=\"{pet_unreadable}\" data-gap=\"{pet_gap}\" data-far=\"{pet_far}\" data-part=\"{pet_part}\" hidden><span id=\"scale-bar\"></span><span id=\"scale-text\"></span><span id=\"scale-none\" role=\"status\" hidden></span></p></div>
</div>
{left}
{right}
<div id=\"over-bottom\">
<div class=\"corners\"><p id=\"value\" data-pet=\"{pet}\"></p>
{bottom}
<p id=\"position\" data-thickness=\"{thickness}\" data-spacing=\"{spacing}\"></p></div>
<p id=\"gap\" role=\"status\" hidden></p>
</div>
</div>
</div>
<div id=\"slices\">{previous}<span id=\"track\"><span id=\"marks\" aria-hidden=\"true\"></span><input type=\"range\" id=\"slice\" min=\"1\" value=\"1\" aria-label=\"{image}\"></span>{next}<output id=\"where\" for=\"slice\"></output></div>
{cine}
</div>",
        image = esc(texts.image),
        width = esc(texts.width),
        level = esc(texts.level),
        thickness = esc(texts.thickness),
        spacing = esc(texts.slices_every),
        pet_unreadable = esc(texts.pet_unreadable),
        pet_gap = esc(texts.pet_gap),
        pet_far = esc(texts.pet_far),
        pet_part = esc(texts.pet_part),
        pet = esc(texts.pet),
        cannot_show = esc(texts.cannot_show),
        loading = esc(texts.loading),
        previous = arrow("previous", "‹", texts.previous),
        next = arrow("next", "›", texts.next),
        cine = cine(lang),
    )
}

fn tools(lang: Language) -> String {
    let texts = &lang.texts().viewer;
    let slider = |id: &str, text: &str| {
        format!(
            "<label for=\"{id}\">{}</label><input type=\"range\" id=\"{id}\" min=\"-100\" max=\"100\" value=\"0\">",
            esc(text)
        )
    };
    let number_box = |id: &str, text: &str| {
        format!(
            "<label for=\"{id}\">{}</label><input type=\"number\" id=\"{id}\" step=\"any\">",
            esc(text)
        )
    };
    // The script fills them in with its numbers.
    let list_texts = [
        ("values", texts.area_values),
        ("area", texts.area_size),
        ("pixels", texts.area_pixels),
        ("slice", texts.in_this_slice),
        ("image", texts.in_this_image),
        ("erase", texts.erase),
    ]
    .map(|(name, text)| format!(" data-{name}=\"{}\"", esc(text)))
    .concat();
    let windows = [
        (-160, 240, texts.soft_tissue),
        (-1350, 150, texts.lungs),
        (-125, 225, texts.mediastinum),
        (-500, 1300, texts.bones),
        // As they are read about.
        (0, 80, texts.brain),
        (-45, 105, texts.liver),
    ]
    .map(|(low, high, text)| {
        let text = esc(text);
        format!(
            "<button type=\"button\" aria-pressed=\"false\" data-low=\"{low}\" data-high=\"{high}\">{text}</button>"
        )
    })
    .concat();
    let measuring = [
        ("measure", texts.measure),
        ("angle", texts.angle),
        ("ellipse", texts.ellipse),
        ("rectangle", texts.rectangle),
    ]
    .map(|(id, text)| switch(id, text))
    .concat();
    let volume = switch("volume", texts.volume).replacen('>', " hidden>", 1);
    // Next to the buttons, and not over the image, which they would cover.
    let how_to = [
        ("how-to-measure", texts.how_to_measure),
        ("how-to-angle", texts.how_to_angle),
        ("how-to-area", texts.how_to_area),
        ("how-to-volume", texts.how_to_volume),
    ]
    .map(|(id, text)| {
        let text = esc(text);
        format!("<p class=\"how-to\" id=\"{id}\" role=\"status\" hidden>{text}</p>")
    })
    .join("\n");
    format!(
        "<div id=\"tools\">
<button type=\"button\" id=\"overall\" data-overall=\"{overall}\" data-slices=\"{slices}\" hidden>{overall}</button>
<p id=\"about-overall\" hidden>{about_overall}</p>
<div id=\"view\" class=\"buttons\">{zoom_out}<output id=\"zoom\"></output>{zoom_in}{whole}<button type=\"button\" id=\"full\"><span class=\"enter\">{full_screen}</span><span class=\"leave\">{leave_full_screen}</span></button><button type=\"button\" id=\"compare\" data-enter=\"{compare}\" data-leave=\"{stop_comparing}\">{compare}</button><button type=\"button\" id=\"planes\" data-enter=\"{three_planes}\" data-leave=\"{one_plane}\" hidden>{three_planes}</button>{larger}</div>
<div id=\"fusion\" hidden>
<div class=\"pair\"><label for=\"pet\">{pet_over}</label><select id=\"pet\"><option value=\"\">{no_pet_over}</option></select></div>
<div class=\"pair\" id=\"pet-look\"><label for=\"strength\">{pet_strength}</label><input type=\"range\" id=\"strength\" min=\"0\" max=\"100\" value=\"60\"><label for=\"most\">{pet_most}</label><input type=\"number\" id=\"most\" step=\"any\" min=\"0\"><span id=\"most-unit\"></span></div>
<p id=\"about-fusion\" role=\"status\" hidden>{about_fusion}</p>
</div>
<div class=\"buttons\">{measuring}{volume}</div>
{how_to}
<div id=\"measures\" hidden><ol id=\"list\" aria-live=\"polite\"{list_texts}></ol>{erase}</div>
{volumes}
<div id=\"saving\"><button type=\"button\" id=\"save\" data-caveat=\"{saved_caveat}\" data-width=\"{width_text}\" data-level=\"{level_text}\" data-inverted=\"{inverted}\">{save_view}</button><label id=\"with-about\" hidden><input type=\"checkbox\" id=\"named\"> {save_about}</label>
<p id=\"about-saving\">{about_saving}</p>
<p id=\"not-saved\" role=\"status\" hidden>{not_saved}</p></div>
<div class=\"buttons\"><span id=\"windows\">{windows}</span>{invert}{reset}</div>
<div class=\"pair\" id=\"levels\">{width}{level}<span id=\"unit\"></span></div>
<div class=\"pair\">{brightness}</div>
<div class=\"pair\">{contrast}</div>
</div>",
        overall = esc(texts.overall),
        slices = esc(texts.slices),
        about_overall = esc(texts.about_overall),
        zoom_out = arrow("zoom-out", "−", texts.zoom_out),
        zoom_in = arrow("zoom-in", "+", texts.zoom_in),
        whole = button("whole", texts.whole),
        full_screen = esc(texts.full_screen),
        leave_full_screen = esc(texts.leave_full_screen),
        compare = esc(texts.compare),
        stop_comparing = esc(texts.stop_comparing),
        pet_over = esc(texts.pet_over),
        no_pet_over = esc(texts.no_pet_over),
        pet_strength = esc(texts.pet_strength),
        pet_most = esc(texts.pet_most),
        about_fusion = esc(texts.about_fusion),
        three_planes = esc(texts.three_planes),
        one_plane = esc(texts.one_plane),
        larger = button("larger", texts.larger_plane).replace('>', " hidden>").replace("</button hidden>", "</button>"),
        saved_caveat = esc(texts.saved_caveat),
        width_text = esc(texts.width),
        level_text = esc(texts.level),
        inverted = esc(texts.inverted),
        save_view = esc(texts.save_view),
        save_about = esc(texts.save_about),
        about_saving = esc(texts.about_saving),
        not_saved = esc(texts.not_saved),
        erase = button("erase", texts.erase_all),
        volumes = volumes(lang),
        invert = switch("invert", texts.invert),
        reset = button("reset", texts.reset),
        width = number_box("width", texts.width),
        level = number_box("level", texts.level),
        brightness = slider("brightness", texts.brightness),
        contrast = slider("contrast", texts.contrast),
    )
}

/// What is measured of the volumes of a PET. The script fills it in.
fn volumes(lang: Language) -> String {
    let texts = &lang.texts().viewer;
    let sayings = [
        ("ball", texts.volume_ball),
        ("volume", texts.volume_size),
        ("voxels", texts.volume_voxels),
        ("from", texts.volume_counted),
        ("pieces", texts.volume_pieces),
        ("goeson", texts.volume_goes_on),
        ("nopeak", texts.volume_no_peak),
        ("above", texts.volume_peak_above),
        ("outside", texts.volume_outside),
        ("toomany", texts.volume_too_many),
        ("missing", texts.volume_missing),
        ("empty", texts.volume_empty),
        ("nothing", texts.volume_nothing),
        ("waiting", texts.volume_waiting),
        ("lost", texts.volume_lost),
        ("top", texts.volume_top),
        ("own", texts.volume_rule_own),
        ("erase", texts.erase),
    ]
    .map(|(name, text)| format!(" data-{name}=\"{}\"", esc(text)))
    .concat();
    let rules = [
        ("part", texts.volume_part),
        ("suv", texts.volume_suv),
        ("all", texts.volume_all),
    ]
    .map(|(value, text)| format!("<option value=\"{value}\">{}</option>", esc(text)))
    .concat();
    format!(
        "<div id=\"volumes\" hidden><ol id=\"volumes-list\" aria-live=\"polite\"{sayings}></ol>
<div class=\"pair\"><label for=\"rule\">{rule}</label><select id=\"rule\"><option value=\"\" hidden>{mixed}</option>{rules}</select><input type=\"number\" id=\"from\" step=\"any\" min=\"0\" aria-label=\"{from}\"></div>
{erase}
<p id=\"about-volumes\">{about}</p></div>",
        rule = esc(texts.volume_rule),
        mixed = esc(texts.volume_rule_mixed),
        from = esc(texts.volume_from),
        erase = button("erase-volumes", texts.erase_all),
        about = esc(texts.about_volume),
    )
}

/// How each thing is done.
fn more(lang: Language) -> String {
    let texts = &lang.texts().viewer;
    format!(
        "<div id=\"more\">
<p class=\"help\" id=\"heavy-planes\" hidden></p>
<p class=\"help\" id=\"how-to-cross\" hidden>{how_to_cross}</p>
<p class=\"help\" id=\"about-planes\" hidden>{about_planes}</p>
<p class=\"help\" id=\"no-planes\" hidden>{no_planes}</p>
<p class=\"help\" id=\"about-pet-values\" hidden>{about_pet_values}</p>
<p class=\"help\" id=\"how-to-move\">{how_to_move}</p>
<p class=\"help\" id=\"how-to-gaps\" hidden>{how_to_gaps}</p>
<p class=\"help\" id=\"how-to-play\" hidden>{how_to_play}</p>
<p class=\"help\" id=\"about-crossing\" hidden>{about_crossing}</p>
<p class=\"help\" id=\"about-suv\" hidden>{about_suv}</p>
<p class=\"help\" id=\"no-suv\" hidden></p>
<p class=\"help\">{about_sides}</p>
<p class=\"help\">{about_position}</p>
<p class=\"help\" id=\"about-levels\">{about_levels}</p>
<p class=\"help\">{how_to_zoom} <span id=\"how-to-turn\">{how_to_turn}</span></p>
</div>",
        how_to_cross = esc(texts.how_to_cross),
        about_planes = esc(texts.about_planes),
        no_planes = esc(texts.no_planes),
        about_pet_values = esc(texts.about_pet_values),
        how_to_move = esc(texts.how_to_move),
        how_to_gaps = esc(texts.how_to_gaps),
        how_to_play = esc(texts.how_to_play),
        about_crossing = esc(texts.about_crossing),
        about_suv = esc(texts.about_suv),
        about_sides = esc(texts.about_sides),
        about_position = esc(texts.about_position),
        about_levels = esc(texts.about_levels),
        how_to_zoom = esc(texts.how_to_zoom),
        how_to_turn = esc(texts.how_to_turn),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_said_of_one_image_is_for_the_two() {
        let css =
            "#stage { color: #abcdef; }\n.two #screens > #side-top:hover, #track input { top: 0; }";
        assert_eq!(
            Parts::style(css),
            ":is(#stage,#stage-b,#stage-c) { color: #abcdef; }\n.two #screens > :is(#side-top,#side-top-b,#side-top-c):hover, :is(#track,#track-b,#track-c) input { top: 0; }"
        );
        assert_eq!(Parts::style("p { margin: 0; }"), "p { margin: 0; }");
        assert!(Parts::style("#stage").ends_with(')'));
    }

    /// Each name once, and what is of an element is of the one of its image.
    #[test]
    fn the_second_image_has_names_of_its_own() {
        let [second, _] = Parts::others(Language::Es);
        let all = [
            &second.choice,
            &second.notes,
            &second.screen,
            &second.tools,
            &second.more,
        ];
        for part in all {
            assert!(names(part).all(|name| name.ends_with("-b")), "{part}");
            assert!(part.split_once('>').unwrap().0.ends_with(" hidden"));
            for (_, rest) in part.match_indices(" for=\"") {
                assert!(!rest.is_empty());
            }
        }
        assert!(second.choice.contains("for=\"series-b\""));
        assert!(second.screen.contains("for=\"slice-b\""));
    }
}
