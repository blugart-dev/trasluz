//! What every language has to say. Adding a field here breaks the build until
//! all of them have it.

type Text = &'static str;
/// A text with one, two or three pieces of data.
type With1 = fn(&str) -> String;
type With2 = fn(&str, &str) -> String;
type With3 = fn(&str, &str, &str) -> String;

pub(crate) struct Plural<F = With1> {
    pub(crate) one: F,
    pub(crate) many: F,
}

pub(crate) struct Catalog {
    /// "Trasluz: check your medical images", without a full stop.
    pub(crate) tagline: Text,
    pub(crate) numbers: Numbers,
    pub(crate) words: Words,
    pub(crate) status: StatusTexts,
    pub(crate) roles: Roles,
    pub(crate) not_for_3d: NotFor3d,
    pub(crate) modalities: Modalities,
    pub(crate) body: BodyParts,
    pub(crate) compressions: Compressions,
    pub(crate) files: Files,
    pub(crate) opens: Opens,
    pub(crate) verdict: Verdict,
    pub(crate) findings: Findings,
    pub(crate) copy: CopyFindings,
    pub(crate) general: General,
    pub(crate) impact: Impact,
    pub(crate) study: StudyTexts,
    pub(crate) advice: Advice,
    pub(crate) viewing: Viewing,
    pub(crate) viewer: ViewerTexts,
    pub(crate) limits: Limits,
    pub(crate) page: PageTexts,
    pub(crate) inputs: Inputs,
    pub(crate) console: Console,
    pub(crate) cli: Cli,
    pub(crate) help: Help,
}

pub(crate) struct Numbers {
    /// Whether nought takes the singular.
    pub(crate) zero_is_singular: bool,
    /// Smallest number whose thousands are set apart, and with what.
    pub(crate) group_from: usize,
    pub(crate) group: char,
    pub(crate) decimal: Text,
    pub(crate) percent: Text,
}

pub(crate) struct Words {
    pub(crate) images: Plural,
    /// `n` of a total, when not all of them open.
    pub(crate) images_of: Plural<With2>,
    pub(crate) series: Plural,
    pub(crate) more_series: Plural,
    pub(crate) studies: Plural,
    pub(crate) files: Plural,
    /// "and", which may depend on the word after it, given in lower case.
    pub(crate) and: fn(&str) -> &'static str,
    /// "or", in the same way.
    pub(crate) or: fn(&str) -> &'static str,
    pub(crate) labelled: With2,
    /// Ends a list of kinds of series, and one of numbers.
    pub(crate) other_series: Text,
    pub(crate) other_numbers: Text,
    /// Names for files that are not to be named.
    pub(crate) file: With1,
    pub(crate) missing_file: With1,
    pub(crate) unlisted_image: With1,
    pub(crate) study: With1,
    /// Who the images belong to: a number, never a name. `patient_inside` goes
    /// in the middle of a sentence.
    pub(crate) patient: With1,
    pub(crate) patient_inside: With1,
    /// The patient and others with smaller numbers: "1" or "1 or 2".
    pub(crate) maybe_same_patient: With2,
    /// The same without saying who the others are.
    pub(crate) maybe_another: With1,
    pub(crate) patient_not_stated: Text,
    pub(crate) several_patients: Text,
    pub(crate) series_number: With1,
    /// With a list such as "2-5, 8".
    pub(crate) numbers: With1,
    /// A compression.
    pub(crate) unknown: Text,
    pub(crate) folder: Text,
    pub(crate) zip: Text,
    pub(crate) undetermined: Text,
}

pub(crate) struct StatusTexts {
    pub(crate) ok: Text,
    pub(crate) notice: Text,
    pub(crate) problem: Text,
    pub(crate) unusable: Text,
    pub(crate) unchecked: Text,
    pub(crate) no_studies: Text,
}

pub(crate) struct Roles {
    pub(crate) volume: Text,
    pub(crate) localizer: Text,
    pub(crate) derived: Text,
    pub(crate) single: Text,
    pub(crate) color: Text,
    pub(crate) loose: Text,
    pub(crate) unordered: Text,
    pub(crate) blank: Text,
    pub(crate) unusable: Text,
}

/// Why a series of each role is not for 3D.
pub(crate) struct NotFor3d {
    pub(crate) localizer: Text,
    pub(crate) derived: Text,
    pub(crate) single: Text,
    pub(crate) color: Text,
    pub(crate) loose: Text,
    pub(crate) unordered: Text,
    pub(crate) blank: Text,
    pub(crate) unusable: Text,
    /// Of any role, when some of its files are clips.
    pub(crate) clips: Plural,
}

pub(crate) struct Modalities {
    pub(crate) ct: Text,
    pub(crate) mr: Text,
    pub(crate) ultrasound: Text,
    pub(crate) pet: Text,
    pub(crate) nuclear: Text,
    pub(crate) xray: Text,
    pub(crate) mammogram: Text,
    pub(crate) fluoroscopy: Text,
    pub(crate) capture: Text,
    pub(crate) other: Text,
}

pub(crate) struct BodyParts {
    /// The kind of scan and the part: "CT of the chest".
    pub(crate) scan_of: With2,
    pub(crate) abdomen: Text,
    pub(crate) abdomen_pelvis: Text,
    pub(crate) ankle: Text,
    pub(crate) arm: Text,
    pub(crate) bladder: Text,
    pub(crate) brain: Text,
    pub(crate) breast: Text,
    pub(crate) chest: Text,
    pub(crate) cervical_spine: Text,
    pub(crate) elbow: Text,
    pub(crate) femur: Text,
    pub(crate) foot: Text,
    pub(crate) hand: Text,
    pub(crate) head: Text,
    pub(crate) head_neck: Text,
    pub(crate) heart: Text,
    pub(crate) hip: Text,
    pub(crate) kidney: Text,
    pub(crate) knee: Text,
    pub(crate) liver: Text,
    pub(crate) lumbar_spine: Text,
    pub(crate) lung: Text,
    pub(crate) neck: Text,
    pub(crate) pelvis: Text,
    pub(crate) prostate: Text,
    pub(crate) sacrum: Text,
    pub(crate) shoulder: Text,
    pub(crate) spine: Text,
    pub(crate) thoracic_spine: Text,
    pub(crate) thyroid: Text,
    pub(crate) ureter: Text,
    pub(crate) urethra: Text,
    pub(crate) uterus: Text,
    pub(crate) wrist: Text,
}

pub(crate) struct Compressions {
    pub(crate) encapsulated: Text,
    pub(crate) rle: Text,
    pub(crate) jpeg_baseline: Text,
    pub(crate) jpeg_extended: Text,
    pub(crate) jpeg_lossless: Text,
    pub(crate) jpeg_lossless_14: Text,
    pub(crate) jpeg_lossless_sv1: Text,
    pub(crate) jpeg_ls_lossless: Text,
    pub(crate) jpeg_ls_near: Text,
    pub(crate) j2k_lossless: Text,
    pub(crate) j2k_part_2: Text,
    pub(crate) jpip: Text,
    pub(crate) jpip_deflate: Text,
    pub(crate) mpeg2_main: Text,
    pub(crate) mpeg2_high: Text,
    pub(crate) h264_high: Text,
    pub(crate) h264_bd: Text,
    pub(crate) h264_2d: Text,
    pub(crate) h264_3d: Text,
    pub(crate) h264_stereo: Text,
    pub(crate) hevc_main: Text,
    pub(crate) hevc_main_10: Text,
    pub(crate) htj2k_lossless: Text,
    pub(crate) htj2k_rpcl: Text,
    pub(crate) htj2k: Text,
}

/// Files that are not images, and what is wrong with one file.
pub(crate) struct Files {
    pub(crate) autorun: Text,
    pub(crate) viewer: Text,
    pub(crate) pdf: Text,
    pub(crate) jpeg: Text,
    pub(crate) text: Text,
    pub(crate) archive: Text,
    pub(crate) system: Text,
    pub(crate) other: Text,
    pub(crate) empty: Text,
    pub(crate) truncated: Text,
    pub(crate) zeroed: Text,
    pub(crate) unrecognized: Text,

    pub(crate) is_empty: Text,
    pub(crate) is_cut: Text,
    pub(crate) is_zeroed: Text,
    pub(crate) is_unrecognized: Text,
    pub(crate) is_archive: Text,
    pub(crate) is_normal: Text,

    pub(crate) image_truncated: Text,
    pub(crate) image_corrupt: Text,
    pub(crate) no_image_inside: Text,
    pub(crate) image_unreadable: Text,
    pub(crate) image_compression: Text,
    pub(crate) image_unsupported: Text,
    pub(crate) image_too_large: Text,
    pub(crate) not_an_image: Text,
    pub(crate) lost_a_part: Text,
    pub(crate) some_images_corrupt: Text,
}

/// How many images of a series open.
pub(crate) struct Opens {
    pub(crate) none: Text,
    pub(crate) the_only_one: Text,
    pub(crate) all: With1,
    /// `n` of a total.
    pub(crate) some: Plural<With2>,
}

/// Pieces of the verdict. "Of the study" is a piece of its own.
pub(crate) struct Verdict {
    pub(crate) of_the_study: Text,
    pub(crate) of_the_studies: With1,
    pub(crate) the_only_one: With1,
    pub(crate) all: With2,
    /// `n`, a total and of what.
    pub(crate) some: Plural<With3>,
    pub(crate) no_problems: With1,
    /// Follow how many images open, before the full stop.
    pub(crate) but_lost: Plural,
    pub(crate) but_some_3d: Text,
    pub(crate) but_3d: Text,
    /// Of the images that open, as many as there are.
    pub(crate) but_blank: Plural,
    pub(crate) nothing_opens: Text,
    pub(crate) unchecked: Text,
    /// Only reports, plans and the like.
    pub(crate) no_images: Text,
}

/// What was found in the images.
pub(crate) struct Findings {
    pub(crate) truncated: Plural,
    pub(crate) corrupt: Plural,
    /// Whole files that say they are images and hold none.
    pub(crate) no_image_inside: Plural,
    /// After a finding about files that do not say their series.
    pub(crate) unknown_series: Plural,
    pub(crate) unreadable: Plural,
    pub(crate) too_large: Plural,
    pub(crate) unsupported: Plural,
    pub(crate) compression: Plural<With2>,
    pub(crate) corrupt_frames: Plural,
    pub(crate) lost_data: Plural,

    pub(crate) nonstandard: Plural<With2>,
    pub(crate) no_file_header: Text,
    pub(crate) no_modality: Text,
    pub(crate) no_series: Text,
    pub(crate) wrong_high_bit: Text,
    pub(crate) zero_spacing: Text,
    pub(crate) extra_bytes: Text,

    pub(crate) blank_all: Plural,
    pub(crate) blank_ends: Plural,
    pub(crate) blank_between: Plural,
    pub(crate) blank_some: Plural,

    /// With the distance between slices.
    pub(crate) missing_slices: Plural<With2>,
    pub(crate) irregular_spacing: Text,
    pub(crate) lossy: Text,
    pub(crate) lossy_color: Text,
    pub(crate) gantry_tilt: Text,
    pub(crate) duplicates: Plural,
    pub(crate) no_geometry: Plural,

    /// CT images with no way to get Hounsfield units.
    pub(crate) no_rescale: Plural,
    pub(crate) uneven_rescale: Plural,
    pub(crate) several_references: Text,
    pub(crate) same_position: Text,
    pub(crate) several_sizes: Text,
    pub(crate) several_directions: Text,
    pub(crate) several_modalities: Text,
    pub(crate) several_scales: Text,
    pub(crate) too_large_for_3d: Text,
    pub(crate) odd_positions: Text,

    /// With the list of numbers.
    pub(crate) missing_numbers: Plural<With2>,
    pub(crate) numbered_in_steps: With1,
    pub(crate) numbered_in_steps_contiguous: With1,
    pub(crate) across_studies: Text,

    /// With the fields that differ.
    pub(crate) identity_unclear: With1,
    /// When nothing differs because too little is said.
    pub(crate) identity_unknown: Text,
    pub(crate) several_patients: With1,
    pub(crate) patient_name: Text,
    pub(crate) patient_id: Text,
    pub(crate) birth_date: Text,
    pub(crate) accession_number: Text,
}

/// What was found in the copy as a whole.
pub(crate) struct CopyFindings {
    pub(crate) damaged_files: Plural,
    pub(crate) nested_zip: Plural,
    pub(crate) other_objects: Plural,
    pub(crate) damaged_objects: Plural,
    pub(crate) no_images: Text,
    pub(crate) index_corrupt: Plural,
    pub(crate) index_missing: Plural,
    pub(crate) index_unlisted: Plural,
    pub(crate) index_outside: Plural,
    pub(crate) links: Plural,
    pub(crate) unreadable: Plural,
    pub(crate) zip_count: Text,
    pub(crate) zip_password: Plural,
    pub(crate) zip_corrupt: Plural,
    pub(crate) zip_too_large: Plural,
    pub(crate) zip_outside: Plural,
    pub(crate) zip_compression: With1,
}

/// A finding shared by many series, without numbers. Follows "5 series (300
/// images): ".
pub(crate) struct General {
    pub(crate) missing_slices: Text,
    pub(crate) nonstandard: Text,
    pub(crate) missing_numbers: Text,
    pub(crate) irregular_spacing: Text,
    pub(crate) truncated: Text,
    pub(crate) corrupt: Text,
    pub(crate) no_image_inside: Text,
    pub(crate) corrupt_frames: Text,
    pub(crate) unreadable: Text,
    pub(crate) lost_data: Text,
    pub(crate) blank: Text,
    pub(crate) no_geometry: Text,
    pub(crate) lossy: Text,
    pub(crate) unsupported: Text,
    pub(crate) unordered: Text,
    pub(crate) no_rescale: Text,
    pub(crate) uneven_rescale: Text,
    pub(crate) other: Text,
}

/// What a series is good for in 3D.
pub(crate) struct Impact {
    pub(crate) missing_slices: Plural,
    pub(crate) irregular_spacing: Text,
    pub(crate) lost_data: Plural,
    pub(crate) blank: Plural,
    pub(crate) not_open: Plural,
    /// With the reasons above.
    pub(crate) affected: With1,
    /// With the distance between slices.
    pub(crate) coarse: With1,
    pub(crate) good: Text,
}

pub(crate) struct StudyTexts {
    pub(crate) fine: Text,
    pub(crate) nothing_opens: Text,
    /// Of the images that open, as many as there are.
    pub(crate) blank: Plural,
    pub(crate) see_notes: Text,
}

pub(crate) struct Advice {
    pub(crate) try_another_program: Text,
    pub(crate) expected_images: Text,
    pub(crate) someone_else: Text,
    pub(crate) clean_the_disc: Text,
    pub(crate) ask_for_another: Text,
    /// What to give when there are no studies.
    pub(crate) give_the_copy: Text,
    /// The message to send, with the list of problems.
    pub(crate) request: With1,
}

pub(crate) struct Viewing {
    /// With this program, which goes first.
    pub(crate) here: Text,
    /// The reason to name other programs for looking at the images.
    pub(crate) not_all: Text,
    pub(crate) own_viewer: Text,
    pub(crate) own_viewer_3d: Text,
    pub(crate) free_viewers: Text,
    pub(crate) three_d_one: Text,
    pub(crate) three_d_several: Text,
}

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
    pub(crate) no_suv: Text,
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
    pub(crate) about_crossing: Text,
    /// One series cut in three directions, and back to its slices.
    pub(crate) three_planes: Text,
    pub(crate) one_plane: Text,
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

/// What the report does not say.
pub(crate) struct Limits {
    /// "Not a medical device", without a full stop.
    pub(crate) not_a_device: Text,
    pub(crate) medical: Text,
    pub(crate) no_interpretation: Text,
    pub(crate) completeness: Text,
    pub(crate) integrity: Text,
    pub(crate) privacy: Text,
    pub(crate) privacy_free_text: Text,
    pub(crate) thumbnails: Text,
}

pub(crate) struct PageTexts {
    pub(crate) title: Text,
    pub(crate) what_is_wrong: Text,
    pub(crate) what_to_do: Text,
    pub(crate) good_to_know: Text,
    pub(crate) how_to_see: Text,
    pub(crate) inside: Text,
    pub(crate) what_a_series_is: Text,
    pub(crate) no_preview: Text,
    pub(crate) best_for_3d: Text,
    /// Ends a list that was cut.
    pub(crate) and_more: With1,
    /// Follows "3 more series".
    pub(crate) with_problems: With1,
    /// To unfold those of a study.
    pub(crate) see_series: Plural,
    pub(crate) request_label: Text,
    pub(crate) copy: Text,
    pub(crate) copied: Text,
    pub(crate) copy_failed: Text,
    pub(crate) technical: Text,
    /// How many files the index names, and how many of them are there.
    pub(crate) index_counts: With2,
    pub(crate) missing: Text,
    pub(crate) unlisted: Text,
    pub(crate) zip_not_opened: Text,
    pub(crate) not_dicom: Text,
    pub(crate) keep_private: Text,
}

/// Reasons an input cannot be checked at all.
pub(crate) struct Inputs {
    pub(crate) not_found: Text,
    pub(crate) no_permission: Text,
    pub(crate) unreadable: Text,
    pub(crate) other_archive: Text,
    pub(crate) shortcut: Text,
    pub(crate) link: Text,
    pub(crate) single_image: Text,
    pub(crate) not_a_study: Text,
    pub(crate) not_really_zip: Text,
    pub(crate) zip_incomplete: Text,
    pub(crate) zip_damaged: Text,
    pub(crate) zip_too_big: Text,
    pub(crate) zip_multi_part: Text,
    pub(crate) too_many_files: Text,
    pub(crate) cannot_save_report: Text,
    /// With a technical detail in English.
    pub(crate) unfinished: With1,
}

/// What the study check says in the console.
pub(crate) struct Console {
    pub(crate) looking: Text,
    /// Done, total and percentage. With `time_left`, at most 60 characters.
    pub(crate) checking: With3,
    pub(crate) time_left: With1,
    /// While the previews are made, which may take a while.
    pub(crate) preparing: Text,
    pub(crate) saved_in: Text,
    pub(crate) keep_private: Text,
    pub(crate) cannot_open: Text,
    /// Said while the images are shown, and before their address.
    pub(crate) viewing: Text,
    pub(crate) address: Text,
    /// Shown by a double click, under the tagline.
    pub(crate) intro: Text,
    pub(crate) another: Text,
    /// The first time that nothing is given, and when it happens again.
    pub(crate) nothing_received: Text,
    pub(crate) goodbye: Text,
    pub(crate) press_to_close: Text,
    pub(crate) several_things: Text,
    /// Before the place of each one, when there are several.
    pub(crate) copy_of: With2,
    /// Names of the folder of reports and of each report in it.
    pub(crate) reports_folder: Text,
    pub(crate) report_file: Text,
}

/// Mistakes with commands and options, whose names are never translated.
pub(crate) struct Cli {
    pub(crate) what_to_check: Text,
    pub(crate) true_or_false: With1,
    pub(crate) not_understood: With1,
    pub(crate) needs_a_value: With1,
    pub(crate) languages: With1,
    pub(crate) no_such_option: With1,
    /// It has no sense with several copies.
    pub(crate) one_copy_only: With1,
    pub(crate) repeated: With1,
    pub(crate) required: With1,
    pub(crate) no_such_command: With1,
    /// With the name of the command.
    pub(crate) needs_a_folder: With1,
    /// The same, when it was given a file.
    pub(crate) only_folders: With1,
    /// With the name of the command.
    pub(crate) needs_a_file: With1,
    /// The option, or the variable, and what it was given.
    pub(crate) whole_number: With2,
    pub(crate) positive_number: With2,
    /// The option and the largest value.
    pub(crate) at_most: With2,
    pub(crate) bad_voxel: With1,
    pub(crate) bad_plane: With1,
    pub(crate) bad_window: With1,
    /// The option, the words that it takes and what it was given.
    pub(crate) one_of: With3,
    pub(crate) no_color_mip: Text,
    pub(crate) nifti_name: Text,
    pub(crate) nifti_no_volume: Text,
    /// The file has one distance for all of them.
    pub(crate) nifti_uneven: Text,
    pub(crate) nifti_too_large: Text,
    /// The degrees, and the two ways to save it.
    pub(crate) nifti_tilted: With1,
    pub(crate) nifti_no_philips_scale: Text,
    /// The point asked for and the size of the series.
    pub(crate) outside: With2,
    /// The number asked for and the last one.
    pub(crate) no_such_slice: With2,
    pub(crate) series_not_found: With1,
    /// The series and why, in English.
    pub(crate) series_skipped: With2,
    /// The series and its parts.
    pub(crate) series_split: With2,
    /// The series and the file.
    pub(crate) series_unreadable: With2,
    pub(crate) cannot_write: With1,
    /// Any other error, in English.
    pub(crate) technical: With1,
    pub(crate) warning: Text,
    /// After the elements of a file: how many have their value covered.
    pub(crate) covered: With1,
}

/// The page shown by `trasluz help`.
pub(crate) struct Help {
    pub(crate) usage: Text,
    /// Stand for what goes in their place, without brackets.
    pub(crate) copy: Text,
    pub(crate) folder: Text,
    pub(crate) open: Text,
    pub(crate) doctor: Text,
    /// The same with several copies.
    pub(crate) batch: Text,
    pub(crate) series: Text,
    pub(crate) slice: Text,
    pub(crate) mip: Text,
    pub(crate) probe: Text,
    /// Stands for one DICOM file.
    pub(crate) file: Text,
    pub(crate) nifti: Text,
    pub(crate) tags: Text,
    pub(crate) mcp: Text,
    pub(crate) lang: Text,
    /// Before the list of them.
    pub(crate) exit_codes: Text,
    pub(crate) not_done: Text,
}
