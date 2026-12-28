//! What every language has to say. Adding a field here breaks the build until
//! all of them have it.

mod viewer;

pub(crate) use viewer::{Uptake, ViewerTexts};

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
    pub(crate) uptake: Uptake,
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
    /// Not an image, and of another patient, or it may be.
    pub(crate) of_another_patient: Text,
    pub(crate) maybe_of_another: Text,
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
    pub(crate) implicit_unsaid: Text,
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
    /// Images of one series that are of two people.
    pub(crate) several_people: Text,
    pub(crate) same_position: Text,
    pub(crate) several_sizes: Text,
    pub(crate) several_directions: Text,
    pub(crate) several_modalities: Text,
    pub(crate) several_scales: Text,
    pub(crate) too_large_for_3d: Text,
    pub(crate) odd_positions: Text,
    /// Rows and columns that are not at right angles.
    pub(crate) impossible_direction: Text,
    /// After one of those: what comes of it.
    pub(crate) no_volume: Text,
    /// The values of an image are one number, whatever is stored.
    pub(crate) zero_slope: Plural,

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
    /// The same of the files that are not images, compared with the images.
    pub(crate) objects_of_another: Plural<With2>,
    pub(crate) objects_unclear: Plural<With2>,
    pub(crate) objects_unknown: Plural,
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
    pub(crate) objects_of_another: Text,
    pub(crate) objects_unclear: Text,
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
    /// When the images are of one patient, and some other file is not.
    pub(crate) someone_elses_report: Text,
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
    /// Before how many copies there are of each result.
    pub(crate) results_of: With1,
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
    pub(crate) bad_point: With1,
    /// The option and what it was given.
    pub(crate) above_zero: With2,
    pub(crate) one_middle: Text,
    pub(crate) one_threshold: Text,
    /// What it takes to measure a volume.
    pub(crate) pet_only: Text,
    /// The folder has other slices of the series further in.
    pub(crate) pet_other_slices: Text,
    pub(crate) pet_unreadable: Text,
    pub(crate) pet_outside: Text,
    pub(crate) pet_missing: Text,
    pub(crate) pet_too_many: Text,
    pub(crate) pet_empty: Text,
    /// The SUV that nothing gets to.
    pub(crate) pet_below: With1,
    pub(crate) bad_plane: With1,
    pub(crate) bad_window: With1,
    /// The option, the words that it takes and what it was given.
    pub(crate) one_of: With3,
    pub(crate) no_color_mip: Text,
    pub(crate) nifti_name: Text,
    pub(crate) nifti_all_or_one: Text,
    /// How many were saved, and how many were not.
    pub(crate) nifti_all_done: With2,
    /// How many files of other times are still in the folder.
    pub(crate) nifti_earlier: With1,
    /// A file with that name, which is not replaced.
    pub(crate) nifti_there: With1,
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
    /// A series with images of two people.
    pub(crate) series_of_several: With1,
    /// The series and its parts.
    pub(crate) series_split: With2,
    /// The series and the file.
    pub(crate) series_unreadable: With2,
    /// They are not the ones that were read a moment before.
    pub(crate) files_changed: Text,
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
    pub(crate) pet_volume: Text,
    /// Stands for one DICOM file.
    pub(crate) file: Text,
    pub(crate) nifti: Text,
    pub(crate) nifti_all: Text,
    pub(crate) tags: Text,
    pub(crate) mcp: Text,
    pub(crate) lang: Text,
    /// Before the list of them.
    pub(crate) exit_codes: Text,
    pub(crate) not_done: Text,
    /// It opens, and some slices are no volume.
    pub(crate) no_volume: Text,
}
