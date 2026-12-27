//! What the page with the images says.

use super::{Text, With1, With2};

/// The page with all the images.
pub(crate) struct ViewerTexts {
    pub(crate) title: Text,
    /// Follows "not a medical device".
    pub(crate) not_for_diagnosis: Text,
    pub(crate) report: Text,
    pub(crate) see_images: Text,
    /// When there is only one.
    pub(crate) see_image: Text,
    /// The images of a study that are the only one of their series.
    pub(crate) singles: Text,
    pub(crate) close: Text,
    pub(crate) closed: Text,
    pub(crate) series: Text,
    pub(crate) image: Text,
    pub(crate) previous: Text,
    pub(crate) next: Text,
    pub(crate) how_to_move: Text,
    pub(crate) zoom_in: Text,
    pub(crate) zoom_out: Text,
    /// Back to the size that shows all of it.
    pub(crate) whole: Text,
    pub(crate) full_screen: Text,
    pub(crate) leave_full_screen: Text,
    pub(crate) loading: Text,
    pub(crate) how_to_zoom: Text,
    /// After that, if there is more than one image.
    pub(crate) how_to_turn: Text,
    pub(crate) brightness: Text,
    pub(crate) contrast: Text,
    /// Brightness and contrast, back as they were.
    pub(crate) reset: Text,
    pub(crate) soft_tissue: Text,
    pub(crate) lungs: Text,
    pub(crate) mediastinum: Text,
    pub(crate) bones: Text,
    pub(crate) brain: Text,
    pub(crate) liver: Text,
    /// Black for white.
    pub(crate) invert: Text,
    /// Of the window: from the darkest to the lightest value, and its middle.
    pub(crate) width: Text,
    pub(crate) level: Text,
    pub(crate) about_levels: Text,
    /// The letters are the same in every language.
    pub(crate) about_sides: Text,
    /// Of a PET whose values are SUV.
    pub(crate) about_suv: Text,
    /// Next to the number of the image: "Thickness [mm]", filled in the page.
    pub(crate) thickness: Text,
    pub(crate) about_position: Text,
    /// The tools: a distance, an angle and two shapes for an area.
    pub(crate) measure: Text,
    pub(crate) angle: Text,
    pub(crate) ellipse: Text,
    pub(crate) rectangle: Text,
    pub(crate) erase: Text,
    pub(crate) erase_all: Text,
    pub(crate) how_to_measure: Text,
    pub(crate) how_to_angle: Text,
    /// Of an angle, when it has the first line.
    pub(crate) second_line: Text,
    pub(crate) how_to_area: Text,
    pub(crate) cannot_measure: Text,
    /// When what is seen is reduced, or made of many slices.
    pub(crate) no_areas: Text,
    /// Of what is inside an area. The page puts the numbers in [mean],
    /// [deviation], [min] and [max], and one of the next two in [here].
    pub(crate) area_values: Text,
    pub(crate) in_this_slice: Text,
    pub(crate) in_this_image: Text,
    /// With [area] and [count], and without a scale only with [count].
    pub(crate) area_size: Text,
    pub(crate) area_pixels: Text,
    /// Only a part of an ultrasound can be measured.
    pub(crate) outside_scale: Text,
    /// The volume of a lesion of a PET. In those with `[...]`, the script puts its numbers.
    pub(crate) volume: Text,
    pub(crate) how_to_volume: Text,
    pub(crate) no_volume: Text,
    /// What is counted of all the balls and, for who does not see it, of one.
    pub(crate) volume_rule: Text,
    pub(crate) volume_rule_own: Text,
    /// That they are not all alike.
    pub(crate) volume_rule_mixed: Text,
    pub(crate) volume_all: Text,
    pub(crate) volume_part: Text,
    pub(crate) volume_suv: Text,
    /// For who does not see it: the box with that number.
    pub(crate) volume_from: Text,
    pub(crate) volume_ball: Text,
    pub(crate) volume_size: Text,
    pub(crate) volume_voxels: Text,
    pub(crate) volume_counted: Text,
    pub(crate) volume_pieces: Text,
    pub(crate) volume_goes_on: Text,
    pub(crate) volume_no_peak: Text,
    /// Why it can be more than the highest value.
    pub(crate) volume_peak_above: Text,
    pub(crate) volume_outside: Text,
    pub(crate) volume_too_many: Text,
    pub(crate) volume_missing: Text,
    pub(crate) volume_empty: Text,
    pub(crate) volume_nothing: Text,
    pub(crate) volume_waiting: Text,
    pub(crate) volume_lost: Text,
    /// A button: to the voxel with the highest value.
    pub(crate) volume_top: Text,
    /// What each number is.
    pub(crate) about_volume: Text,
    /// Two series side by side, and back to one.
    pub(crate) compare: Text,
    pub(crate) stop_comparing: Text,
    /// Before the list of the second one.
    pub(crate) other_series: Text,
    /// Why the second one is not shown.
    pub(crate) other_person: Text,
    pub(crate) several_people: Text,
    /// All the time, when it is not known if both are of one person.
    pub(crate) maybe_other_person: Text,
    /// How they go together, and the button that changes it: by the place that
    /// the scanner says, or by two slices that a person has put together, which
    /// the page writes in [a] and [b].
    pub(crate) linked: Text,
    pub(crate) not_linked: Text,
    pub(crate) link: Text,
    pub(crate) pairable: Text,
    pub(crate) pair: Text,
    pub(crate) paired: Text,
    pub(crate) unpair: Text,
    pub(crate) cannot_link: Text,
    /// How far the nearest one is, in [mm].
    pub(crate) no_slice_there: Text,
    /// Whether a millimetre is as long in both, and the button that changes it.
    /// With how much larger one is in [times].
    pub(crate) same_size: Text,
    pub(crate) sizes_same: Text,
    pub(crate) first_is_larger: Text,
    pub(crate) second_is_larger: Text,
    pub(crate) sizes_unknown: Text,
    /// The same width and level in both.
    pub(crate) same_grey: Text,
    /// With the units of each one in [a] and [b], or the next one.
    pub(crate) greys_differ: Text,
    pub(crate) no_unit: Text,
    pub(crate) about_crossing: Text,
    /// One series cut in three directions, and back to its slices.
    pub(crate) three_planes: Text,
    pub(crate) one_plane: Text,
    /// To have this one in the large place.
    pub(crate) larger_plane: Text,
    /// Seen from the left, from the front and from the feet.
    pub(crate) planes: [Text; 3],
    /// Of a plane made of many slices, with [mm] in the page.
    pub(crate) slices_every: Text,
    pub(crate) how_to_cross: Text,
    pub(crate) about_planes: Text,
    /// Of a series of slices that is not offered so.
    pub(crate) no_planes: Text,
    /// Megabytes of a large series.
    pub(crate) heavy_planes: With1,
    /// A PET in colour over a CT or an MR. The label of the list of them.
    pub(crate) pet_over: Text,
    pub(crate) no_pet_over: Text,
    /// Before its value under the pointer.
    pub(crate) pet: Text,
    /// How much of the colour is seen.
    pub(crate) pet_strength: Text,
    /// The value from which it is white.
    pub(crate) pet_most: Text,
    pub(crate) pet_unreadable: Text,
    /// Of an image without any of it: a slice of the PET is missing there.
    pub(crate) pet_gap: Text,
    /// Or it is out of what was scanned.
    pub(crate) pet_far: Text,
    /// Of an image with a part of it. The stripes are blue in `viewer.css`.
    pub(crate) pet_part: Text,
    /// All the time that there is one.
    pub(crate) about_fusion: Text,
    pub(crate) about_pet_values: Text,
    /// What is seen of an image, as a picture in a file.
    pub(crate) save_view: Text,
    /// Next to a box to tick: what the files call the series, and the day.
    pub(crate) save_about: Text,
    /// Before saving one.
    pub(crate) about_saving: Text,
    pub(crate) not_saved: Text,
    /// Written on every picture that is saved.
    pub(crate) saved_caveat: Text,
    /// Of a picture that is saved with white as black.
    pub(crate) inverted: Text,
    pub(crate) cannot_show: Text,
    pub(crate) play: Text,
    pub(crate) pause: Text,
    pub(crate) speed: Text,
    /// Images per second, as the file says.
    pub(crate) pace: With1,
    /// The same when it does not say it.
    pub(crate) pace_unknown: With1,
    pub(crate) how_to_play: Text,
    /// Where images are missing, before what is wrong there.
    pub(crate) gap_between: With2,
    pub(crate) gap_before: Text,
    pub(crate) gap_after: Text,
    /// What is wrong when the slices are only too far apart.
    pub(crate) gap_wide: Text,
    pub(crate) how_to_gaps: Text,
    /// The whole body at once, and back to the slices.
    pub(crate) overall: Text,
    pub(crate) slices: Text,
    pub(crate) from_front: Text,
    pub(crate) from_side: Text,
    pub(crate) about_overall: Text,
}

/// Why a PET has no uptake.
pub(crate) struct Uptake {
    /// Before the reason.
    pub(crate) without: With1,
    /// With one of the data below, and its name in the standard.
    pub(crate) missing: With1,
    /// The same, with its value.
    pub(crate) wrong: With2,
    pub(crate) other_units: With1,
    pub(crate) not_by_weight: Text,
    pub(crate) no_attenuation: Text,
    pub(crate) no_decay: Text,
    pub(crate) other_moment: With1,
    pub(crate) several_injections: Text,
    pub(crate) two_injection_times: Text,
    /// The day and the hour of the injection, and those of the series.
    pub(crate) far_apart: With2,
    pub(crate) acquired_apart: Text,
    /// The factor that the file says, and that of its hours.
    pub(crate) decay: With2,
    pub(crate) philips_disagrees: Text,
    pub(crate) slices_differ: Text,

    pub(crate) units: Text,
    pub(crate) rescale: Text,
    pub(crate) weight: Text,
    pub(crate) injection: Text,
    pub(crate) dose: Text,
    pub(crate) half_life: Text,
    pub(crate) injection_time: Text,
    pub(crate) decay_correction: Text,
    pub(crate) series_time: Text,
    pub(crate) acquisition_time: Text,
    pub(crate) philips_factors: Text,
}
