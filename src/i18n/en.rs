//! English, also for what has no other language: MCP and library errors.

use super::catalog::*;

mod viewer;

pub(super) static CATALOG: Catalog = Catalog {
    tagline: "Trasluz: check your medical images",
    numbers: Numbers {
        zero_is_singular: false,
        group_from: 1000,
        group: ',',
        decimal: ".",
        percent: "%",
    },
    words: Words {
        images: plural!("{n} image", "{n} images"),
        images_of: plural!(total; "{n} of {total} images", "{n} of {total} images"),
        series: plural!("{n} series", "{n} series"),
        more_series: plural!("{n} more series", "{n} more series"),
        studies: plural!("{n} study", "{n} studies"),
        files: plural!("{n} file", "{n} files"),
        and: |_| "and",
        or: |_| "or",
        labelled: say!(label, text; "{label}: {text}"),
        other_series: "others",
        other_numbers: "others",
        file: say!(n; "file {n}"),
        missing_file: say!(n; "missing file {n}"),
        unlisted_image: say!(n; "unlisted image {n}"),
        study: say!(n; "Study {n}"),
        patient: say!(n; "Patient {n}"),
        patient_inside: say!(n; "patient {n}"),
        maybe_same_patient: say!(n, other; "Patient {n} (may be the same person as patient {other})"),
        maybe_another: say!(n; "Patient {n} (may be the same person as another one)"),
        patient_not_stated: "Patient not stated",
        several_patients: "Images of more than one patient",
        series_number: say!(n; "Series {n}"),
        numbers: say!(list; "no. {list}"),
        unknown: "unknown",
        folder: "folder",
        zip: "zip",
        undetermined: "unknown",
    },
    status: StatusTexts {
        ok: "Complete as far as can be known",
        notice: "Usable, with notes",
        problem: "Usable with problems",
        unusable: "Cannot be used",
        unchecked: "Could not be checked",
        no_studies: "No studies here",
    },
    roles: Roles {
        volume: "3D volume",
        localizer: "Localizer",
        derived: "Derived series",
        single: "Single image",
        color: "Colour series",
        loose: "Separate images",
        unordered: "Images without 3D order",
        blank: "Blank",
        unusable: "Does not open",
    },
    not_for_3d: NotFor3d {
        localizer: "It is the reference image the technician plans the scan with; it is not for 3D.",
        derived: "It was computed from another series; for 3D the original is better, if present.",
        single: "It is a single image; it is not for 3D.",
        color: "These are colour images; they are viewed one by one, not in 3D.",
        loose: "They are viewed one by one. Trasluz finds no position in the body (geometry) in them, so it cannot use them in 3D.",
        unordered: "The files can be read, but they do not form one ordered series; it is not for 3D as it is.",
        blank: "It is blank, so it is not for 3D.",
        unusable: "It cannot be used in 3D.",
        clips: plural!(
            "There is {n} video clip here: it is played, not used in 3D.",
            "There are {n} video clips here: they are played, not used in 3D."
        ),
    },
    modalities: Modalities {
        ct: "CT",
        mr: "MRI",
        ultrasound: "Ultrasound",
        pet: "PET",
        nuclear: "Nuclear medicine scan",
        xray: "X-ray",
        mammogram: "Mammogram",
        fluoroscopy: "Fluoroscopy",
        capture: "Secondary capture",
        other: "Medical image",
    },
    body: BodyParts {
        scan_of: say!(scan, part; "{scan} of the {part}"),
        abdomen: "abdomen",
        abdomen_pelvis: "abdomen and pelvis",
        ankle: "ankle",
        arm: "arm",
        bladder: "bladder",
        brain: "brain",
        breast: "breast",
        chest: "chest",
        cervical_spine: "cervical spine",
        elbow: "elbow",
        femur: "femur",
        foot: "foot",
        hand: "hand",
        head: "head",
        head_neck: "head and neck",
        heart: "heart",
        hip: "hip",
        kidney: "kidney",
        knee: "knee",
        liver: "liver",
        lumbar_spine: "lumbar spine",
        lung: "lung",
        neck: "neck",
        pelvis: "pelvis",
        prostate: "prostate",
        sacrum: "sacrum",
        shoulder: "shoulder",
        spine: "spine",
        thoracic_spine: "thoracic spine",
        thyroid: "thyroid",
        ureter: "ureter",
        urethra: "urethra",
        uterus: "uterus",
        wrist: "wrist",
    },
    compressions: Compressions {
        encapsulated: "Encapsulated Uncompressed",
        rle: "RLE Lossless",
        jpeg_baseline: "JPEG Baseline",
        jpeg_extended: "JPEG Extended Sequential",
        jpeg_lossless: "JPEG Lossless",
        jpeg_lossless_14: "JPEG Lossless Process 14",
        jpeg_lossless_sv1: "JPEG Lossless SV1",
        jpeg_ls_lossless: "JPEG-LS Lossless",
        jpeg_ls_near: "JPEG-LS Near-Lossless",
        j2k_lossless: "JPEG 2000 Lossless",
        j2k_part_2: "JPEG 2000 Part 2",
        jpip: "JPIP Referenced",
        jpip_deflate: "JPIP Referenced Deflate",
        mpeg2_main: "MPEG2 Main Profile / Main Level",
        mpeg2_high: "MPEG2 Main Profile / High Level",
        h264_high: "MPEG-4 AVC/H.264 High Profile / Level 4.1",
        h264_bd: "MPEG-4 AVC/H.264 BD-compatible High Profile / Level 4.1",
        h264_2d: "MPEG-4 AVC/H.264 High Profile / Level 4.2 For 2D Video",
        h264_3d: "MPEG-4 AVC/H.264 High Profile / Level 4.2 For 3D Video",
        h264_stereo: "MPEG-4 AVC/H.264 Stereo High Profile / Level 4.2",
        hevc_main: "HEVC/H.265 Main Profile / Level 5.1",
        hevc_main_10: "HEVC/H.265 Main 10 Profile / Level 5.1",
        htj2k_lossless: "High-Throughput JPEG 2000 Lossless",
        htj2k_rpcl: "High-Throughput JPEG 2000 with RPCL",
        htj2k: "High-Throughput JPEG 2000",
    },
    files: Files {
        autorun: "startup information file",
        viewer: "viewer or executable",
        pdf: "PDF document",
        jpeg: "JPEG image",
        text: "text document",
        archive: "ZIP file",
        system: "system file",
        other: "other file",
        empty: "empty file",
        truncated: "truncated file",
        zeroed: "blank file",
        unrecognized: "unrecognized file",
        is_empty: "It is empty; it should be an image.",
        is_cut: "It is truncated; it should be an image.",
        is_zeroed: "It is filled with zeros; it should be an image.",
        is_unrecognized: "Its content is unrecognized; it should be an image.",
        is_archive: "It is a ZIP inside the copy; its content was not checked.",
        is_normal: "It is normal to find it; it is not a medical image.",
        image_truncated: "It is truncated.",
        image_corrupt: "It is corrupt.",
        no_image_inside: "It says it is an image, but has no image inside.",
        image_unreadable: "It cannot be read.",
        image_compression: "Trasluz cannot read its compression.",
        image_unsupported: "Trasluz cannot read this kind of image.",
        image_too_large: "It is too large for Trasluz.",
        not_an_image: "It does not hold an image.",
        of_another_patient: "It is of another patient than the images.",
        maybe_of_another: "It may be of another patient than the images.",
        lost_a_part: "It opens, but seems to have lost a part.",
        some_images_corrupt: "Some of its images are corrupt.",
    },
    opens: Opens {
        none: "No image can be opened.",
        the_only_one: "The image opens.",
        all: say!(total; "All {total} images open."),
        some: plural!(total; "{n} of {total} images opens.", "{n} of {total} images open."),
    },
    verdict: Verdict {
        of_the_study: "of the study",
        of_the_studies: say!(n; "of the {n} studies"),
        the_only_one: say!(of; "The only image {of} opens"),
        all: say!(total, of; "All {total} images {of} open"),
        some: plural!(total, of; "{n} of {total} images {of} opens", "{n} of {total} images {of} open"),
        no_problems: say!(opens; "I found no problems. {opens}."),
        but_lost: plural!(
            ", but {n} seems to have lost a part",
            ", but {n} seem to have lost a part"
        ),
        but_some_3d: "; some series may come out wrong in 3D",
        but_3d: "; the 3D model may come out wrong",
        but_blank: plural!(unnumbered ", but is blank", ", but are blank"),
        nothing_opens: "No image of the study can be opened.",
        unchecked: "Trasluz could not open the images, but the copy may be fine.",
        no_images: "This copy holds no images to check.",
    },
    findings: Findings {
        truncated: plural!(
            "{n} image is truncated: its file is incomplete.",
            "{n} images are truncated: their files are incomplete."
        ),
        corrupt: plural!(
            "{n} image is corrupt and cannot be opened.",
            "{n} images are corrupt and cannot be opened."
        ),
        no_image_inside: plural!(
            "{n} file says it is an image, but has no image inside.",
            "{n} files say they are images, but have no image inside."
        ),
        unknown_series: plural!(unnumbered
            "It is not known which series it belongs to.",
            "It is not known which series they belong to."
        ),
        unreadable: plural!(
            "{n} file cannot be read from the disc.",
            "{n} files cannot be read from the disc."
        ),
        too_large: plural!(
            "{n} file is too large for Trasluz to check; it may be fine.",
            "{n} files are too large for Trasluz to check; they may be fine."
        ),
        unsupported: plural!(
            "{n} image uses a format Trasluz cannot read; it may be fine.",
            "{n} images use a format Trasluz cannot read; they may be fine."
        ),
        compression: plural!(name;
            "{n} image uses a compression Trasluz cannot read ({name}); it may be fine.",
            "{n} images use a compression Trasluz cannot read ({name}); they may be fine."
        ),
        corrupt_frames: plural!(
            "{n} image is corrupt and cannot be opened; the others in its file do open.",
            "{n} images are corrupt and cannot be opened; the others in their files do open."
        ),
        lost_data: plural!(
            "{n} image opens, but seems to have lost a part: there is a gap in its data.",
            "{n} images open, but seem to have lost a part: there are gaps in their data."
        ),
        nonstandard: plural!(what;
            "{n} image does not follow the DICOM standard ({what}); it opens here, but other programs may reject it.",
            "{n} images do not follow the DICOM standard ({what}); they open here, but other programs may reject them."
        ),
        no_file_header: "no file header",
        implicit_unsaid: "data written in another way than the header says",
        no_modality: "no kind of scan",
        no_series: "no series",
        wrong_high_bit: "wrongly described bits",
        zero_spacing: "a scale of zero",
        extra_bytes: "surplus data",
        blank_all: plural!(only
            "The image is blank: a single flat tone.",
            "All images ({n}) are blank: a single flat tone."
        ),
        blank_ends: plural!(
            "{n} image at the end is blank; this is usually normal.",
            "{n} images at the ends are blank; this is usually normal."
        ),
        blank_between: plural!(
            "{n} image is blank (a single flat tone) between others that are not.",
            "{n} images are blank (a single flat tone) between others that are not."
        ),
        blank_some: plural!(
            "{n} image is blank: a single flat tone.",
            "{n} images are blank: a single flat tone."
        ),
        missing_slices: plural!(mm;
            "{n} slice is missing in the middle of the series (one every {mm} mm).",
            "{n} slices are missing in the middle of the series (one every {mm} mm)."
        ),
        irregular_spacing: "The spacing between slices is irregular; images may be missing.",
        lossy: "The images were saved with lossy compression; for measuring or 3D the original version is better.",
        lossy_color: "The images were saved with compression that loses some detail; this is usual for colour images.",
        gantry_tilt: "The scanner was tilted; some 3D programs distort these series unless they correct it.",
        duplicates: plural!(
            "{n} image is an identical duplicate; it does no harm.",
            "{n} images are identical duplicates; they do no harm."
        ),
        no_geometry: plural!(
            "Trasluz finds no position in the body (geometry) in {n} image; it can be viewed, but not used in 3D.",
            "Trasluz finds no position in the body (geometry) in {n} images; they can be viewed, but not used in 3D."
        ),
        no_rescale: plural!(
            "{n} CT image does not say how to turn its values into Hounsfield units; densities measured on it may be wrong.",
            "{n} CT images do not say how to turn their values into Hounsfield units; densities measured on them may be wrong."
        ),
        uneven_rescale: plural!(
            "{n} image is on another scale of values than the rest of the series; its densities may be wrong.",
            "{n} images are on another scale of values than the rest of the series; their densities may be wrong."
        ),
        several_references: "The images of the series say they were taken from different points of reference; they may not be aligned with each other.",
        several_people: "The images are of more than one person.",
        same_position: "Several different images are at the same position.",
        several_sizes: "The images have different sizes.",
        several_directions: "The images were taken in different directions.",
        several_modalities: "The images are of different kinds of scan.",
        several_scales: "The images have different scales (millimetres per pixel).",
        too_large_for_3d: "The series is too large to assemble in 3D here.",
        odd_positions: "The positions of the images do not fit together.",
        impossible_direction: "The images say that their rows and columns are not at right angles (90°), which cannot be.",
        no_volume: "They cannot be put together as a volume.",
        zero_slope: plural!(
            "{n} image has a scale of values of zero (RescaleSlope): all its values are the same number.",
            "{n} images have a scale of values of zero (RescaleSlope): all the values of each one are the same number."
        ),
        missing_numbers: plural!(list;
            "Going by the numbers, {n} image may be missing (number {list}), or the hospital may have discarded it.",
            "Going by the numbers, {n} images may be missing (numbers {list}), or the hospital may have discarded them."
        ),
        numbered_in_steps: say!(step; "The images are numbered in steps of {step}: those in between may be missing, or the machine may have numbered them so."),
        numbered_in_steps_contiguous: say!(step; "The images are numbered in steps of {step}, but there are no gaps between slices; this is usually normal."),
        across_studies: "This series is spread over two studies; some programs will show it in pieces.",
        identity_unclear: say!(fields; "The patient data differ between images ({fields}). It may be one person written in two ways, or two people; check it."),
        identity_unknown: "Some images do not say enough about the patient to know whether they are all of the same person; check it.",
        several_patients: say!(fields; "There are images of more than one patient (differing: {fields})."),
        objects_of_another: plural!(fields;
            "{n} file that is not an image (a report or annotations) is of another patient than the images (differing: {fields}).",
            "{n} files that are not images (reports or annotations) are of another patient than the images (differing: {fields})."
        ),
        objects_unclear: plural!(fields;
            "The patient data of {n} file that is not an image (a report or annotations) differ from those of the images ({fields}). It may be one person written in two ways, or two people; check it.",
            "The patient data of {n} files that are not images (reports or annotations) differ from those of the images ({fields}). It may be one person written in two ways, or two people; check it."
        ),
        objects_unknown: plural!(
            "Too little is said about the patient to know whether {n} file that is not an image (a report or annotations) is of the same person as the images; check it.",
            "Too little is said about the patient to know whether {n} files that are not images (reports or annotations) are of the same person as the images; check it."
        ),
        patient_name: "patient name",
        patient_id: "patient ID",
        birth_date: "date of birth",
        accession_number: "accession number",
    },
    copy: CopyFindings {
        damaged_files: plural!(
            "{n} file that should be an image is empty, truncated or damaged.",
            "{n} files that should be images are empty, truncated or damaged."
        ),
        nested_zip: plural!(only
            "There is a ZIP inside with more images, which were not checked. Drop that ZIP to check them.",
            "There are {n} ZIP files inside with more images, which were not checked. Drop them one by one to check them."
        ),
        other_objects: plural!(
            "There is {n} DICOM file that is not an image (a report or annotations); this is normal.",
            "There are {n} DICOM files that are not images (reports or annotations); this is normal."
        ),
        damaged_objects: plural!(
            "{n} DICOM file that is not an image (a report or annotations) is damaged.",
            "{n} DICOM files that are not images (reports or annotations) are damaged."
        ),
        no_images: "There are files of a study, but no images: only reports, annotations, plans or doses, which Trasluz does not check.",
        index_corrupt: plural!(only
            "The disc index (DICOMDIR) is corrupt; some viewers will not open the disc.",
            "{n} disc indexes (DICOMDIR) are corrupt; some viewers will not open the disc."
        ),
        index_missing: plural!(
            "{n} file named by the disc index (DICOMDIR) is missing.",
            "{n} files named by the disc index (DICOMDIR) are missing."
        ),
        index_unlisted: plural!(
            "{n} image is in the copy but not in the disc index (DICOMDIR); some viewers will not show it.",
            "{n} images are in the copy but not in the disc index (DICOMDIR); some viewers will not show them."
        ),
        index_outside: plural!(
            "The disc index (DICOMDIR) names {n} file outside the disc; it was not opened.",
            "The disc index (DICOMDIR) names {n} files outside the disc; they were not opened."
        ),
        links: plural!(
            "There is {n} link to another folder; it was not followed.",
            "There are {n} links to other folders; they were not followed."
        ),
        unreadable: plural!(
            "{n} folder or file cannot be read.",
            "{n} folders or files cannot be read."
        ),
        zip_count: "The ZIP claims a different number of files than it has. It may be incomplete; download it again.",
        zip_password: plural!(
            "{n} file in the ZIP has a password. Extract it with the password and drop the folder.",
            "{n} files in the ZIP have a password. Extract it with the password and drop the folder."
        ),
        zip_corrupt: plural!(
            "{n} file in the ZIP is corrupt. Download the ZIP again.",
            "{n} files in the ZIP are corrupt. Download the ZIP again."
        ),
        zip_too_large: plural!(
            "{n} file in the ZIP is too large to check.",
            "{n} files in the ZIP are too large to check."
        ),
        zip_outside: plural!(
            "{n} file in the ZIP points outside its folder; it was not opened.",
            "{n} files in the ZIP point outside their folder; they were not opened."
        ),
        zip_compression: say!(method; "The ZIP uses a compression Trasluz cannot read ({method}). Extract it and drop the folder."),
    },
    general: General {
        missing_slices: "slices are missing in the middle.",
        nonstandard: "they do not follow the DICOM standard; they open here, but other programs may reject them.",
        missing_numbers: "going by the numbers, images may be missing.",
        irregular_spacing: "the spacing between slices is irregular.",
        truncated: "there are truncated images.",
        corrupt: "there are corrupt images.",
        no_image_inside: "there are files that say they are images and have no image inside.",
        corrupt_frames: "there are corrupt images; the others in their files open.",
        unreadable: "there are files that cannot be read.",
        lost_data: "there are images that seem to have lost a part.",
        blank: "there are blank images.",
        no_geometry: "Trasluz finds no position in the body in the images; it cannot use them in 3D.",
        lossy: "they were saved with lossy compression.",
        unsupported: "they use a format Trasluz cannot read; they may be fine.",
        unordered: "the files can be read, but do not form one ordered series.",
        no_rescale: "CT images do not say how to turn their values into Hounsfield units.",
        uneven_rescale: "some images are on another scale of values than the rest of their series.",
        objects_of_another: "there are reports or annotations of another patient.",
        objects_unclear: "there are reports or annotations that may be of another patient.",
        other: "they share a note; see each series.",
    },
    impact: Impact {
        missing_slices: plural!("{n} slice is missing", "{n} slices are missing"),
        irregular_spacing: "slice spacing is irregular",
        lost_data: plural!("{n} image lost a part", "{n} images lost a part"),
        blank: plural!("{n} image is blank", "{n} images are blank"),
        not_open: plural!("{n} image does not open", "{n} images do not open"),
        affected: say!(reasons; "For the dentist or technician: {reasons}; the 3D model may be wrong."),
        coarse: say!(mm; "It can be used in 3D, with little detail: one slice every {mm} mm."),
        good: "Good for 3D work.",
    },
    study: StudyTexts {
        fine: "I found no problems in this study.",
        nothing_opens: "No image of this study can be opened.",
        blank: plural!(unnumbered
            "The only image of this study that opens is blank.",
            "The images of this study that open are blank."
        ),
        see_notes: "It can be used; see the notes of each series.",
    },
    advice: Advice {
        try_another_program: "Try opening the copy with another program (see below) before asking for a new one.",
        expected_images: "If you expected images, check that you gave the whole folder, disc or ZIP. If you did, ask the hospital for the images too.",
        someone_else: "There are images of someone else: do not share this copy and tell whoever gave it to you.",
        someone_elses_report: "There is a report or another file of someone else: do not share this copy and tell whoever gave it to you.",
        clean_the_disc: "If it is a disc, clean it and try again, or try another computer.",
        ask_for_another: "Ask the clinic or hospital that gave it to you for another copy. You can send this text:",
        give_the_copy: "Drop the folder, disc or ZIP the hospital gave you. It usually has a folder called DICOM inside, or a file called DICOMDIR.",
        request: say!(problems; "Subject: I need another copy of my imaging study

Hello,

The copy of my study you gave me is not right. Could you give me another complete one, on a new disc or as a download?

Name: ____________________
Date of the study: ____________________

What is wrong with the copy:
{problems}

For your technical team: please export all the original DICOM files, with their DICOMDIR if they go on a disc.

Thank you."),
    },
    viewing: Viewing {
        here: "To see all the images, drop this same copy on Trasluz: they open in the browser of this computer and nothing is sent.",
        not_all: "Trasluz cannot show all the images of this copy; another program may.",
        own_viewer_3d: "The copy includes programs, usually its own viewer, which may show it in 3D too. If you trust who gave it to you, open it on a Windows computer.",
        own_viewer: "The copy includes programs, usually its own viewer. If you trust who gave it to you, that is the simplest way: open it on a Windows computer.",
        free_viewers: "Viewers that are free for personal use: MicroDicom (Windows) and Weasis (Windows, Mac and Linux). Install one and open this same folder with it; if it is a ZIP, extract it first.",
        three_d_one: "To work in 3D: 3D Slicer (free), with the series of type “3D volume”.",
        three_d_several: "To work in 3D: 3D Slicer (free), with the series marked “Best for 3D”.",
    },
    viewer: viewer::TEXTS,
    uptake: Uptake {
        without: say!(why; "Without SUV: {why}"),
        missing: say!(what; "the files do not say {what}, or it cannot be read."),
        wrong: say!(what, value; "it cannot be true what the files say of {what}: {value}."),
        other_units: say!(units; "the values are in {units} (Units), and not in Bq/ml."),
        not_by_weight: "the files have an uptake that is not by body weight (SUVType).",
        no_attenuation: "the images are not corrected for attenuation (ATTN is not in CorrectedImage).",
        no_decay: "the images are not corrected for decay (DECY is not in CorrectedImage).",
        other_moment: say!(moment; "the decay is corrected to a moment that is not known (DecayCorrection: {moment})."),
        several_injections: "there is more than one injection, and the files do not say which one is seen.",
        two_injection_times: "the files say two different times of injection (RadiopharmaceuticalStartTime and RadiopharmaceuticalStartDateTime).",
        far_apart: say!(injection, series; "the injection ({injection}) is not within the 24 hours before the series ({series})."),
        acquired_apart: "some images were made before the time of their series, or more than a day later (AcquisitionTime and SeriesTime).",
        decay: say!(said, expected; "the decay that the scanner corrected (DecayFactor {said}) is not that of its times (AcquisitionTime and SeriesTime give {expected})."),
        philips_disagrees: "the private factors of Philips, (7053,1000) and (7053,1009), do not lead to the same with the dose, the weight and the times.",
        slices_differ: "not all the images give the same dose, weight or times.",
        units: "the units",
        rescale: "the scale of the values",
        weight: "the weight of the patient",
        injection: "what was injected",
        dose: "the dose",
        half_life: "the half-life",
        injection_time: "the time of injection",
        decay_correction: "to which moment the decay is corrected",
        series_time: "the day and the time of the series",
        acquisition_time: "the time of the images",
        philips_factors: "the private factors of Philips",
    },
    limits: Limits {
        not_a_device: "Not a medical device",
        medical: "Not a medical device or medical advice.",
        no_interpretation: "It says nothing about your health: no medical interpretation, it only checks the files.",
        completeness: "A whole missing series, or images missing at the start or end of one, cannot be noticed: full completeness cannot be confirmed.",
        integrity: "An image that opens may still not be intact: DICOM carries no checksum. I look for gaps of zeros, which is what an interrupted copy or a bad disc leaves, but I cannot see a gap in an area that was already black, or data replaced by other data.",
        privacy: "Names, free text and file names are not written.",
        privacy_free_text: "Free text, file names and UIDs are shown as they are in the copy: they may contain the name or other data of the patient. The fields for name, ID and birth date are not written.",
        thumbnails: "Thumbnails may contain burned-in text, such as the name.",
    },
    page: PageTexts {
        title: "Check of your copy",
        what_is_wrong: "What is wrong",
        what_to_do: "What to do",
        good_to_know: "Good to know",
        how_to_see: "How to see the images",
        inside: "What is inside",
        what_a_series_is: "Each series is a group of images taken in a row. In a CT or MRI scan each image is a slice: a thin cut of the body.",
        no_preview: "No preview",
        best_for_3d: "Best for 3D",
        and_more: say!(n; "… and {n} more."),
        with_problems: say!(n; " ({n} with problems)"),
        see_series: plural!(only "See the series", "See the {n} series"),
        request_label: "Text to ask for another copy",
        copy: "Copy request",
        copied: "Copied",
        copy_failed: "Could not copy: select the text and press Ctrl+C.",
        technical: "Technical details",
        index_counts: say!(named, present; "the DICOMDIR names {named}, of which {present} are present"),
        missing: "Missing (by the DICOMDIR):",
        unlisted: "Present, but not in the DICOMDIR:",
        zip_not_opened: "Files in the ZIP not opened:",
        not_dicom: "Files that are not DICOM:",
        keep_private: "This report contains images of the patient. Keep and share it as a medical document.",
    },
    inputs: Inputs {
        not_found: "I cannot find that folder or file. If it is a disc, check that it is still inserted.",
        no_permission: "The system does not let me read that folder. Copy it to the desktop and drop the copy.",
        unreadable: "I could not read it. If it is a disc, clean it and try again, or try another computer.",
        other_archive: "I cannot read this kind of archive (.rar, .7z, .iso…). Extract it (an .iso opens with a double click) and drop the folder.",
        shortcut: "That is a shortcut. Drop the real folder.",
        link: "That is a link to another folder. Drop the real folder.",
        single_image: "That is a single image file. Drop the whole folder.",
        not_a_study: "That is not a study. Drop the folder, disc or ZIP you were given.",
        not_really_zip: "The file is named .zip, but it is not one. Download it again.",
        zip_incomplete: "The ZIP is incomplete. Download it again.",
        zip_damaged: "The ZIP is damaged. Download it again.",
        zip_too_big: "The ZIP is too big to read directly. Extract it and drop the folder.",
        zip_multi_part: "The ZIP is split into several parts. Extract it and drop the folder.",
        too_many_files: "There are too many files. Drop only the study folder.",
        cannot_save_report: "I could not save the report. Check that the hard disk has free space and that you may write to that folder.",
        unfinished: say!(detail; "I could not finish the check. ({detail})"),
    },
    console: Console {
        looking: "Looking for the files…",
        checking: say!(done, total, percent; "Checking {done}/{total} ({percent})"),
        time_left: say!(seconds; ", about {seconds} s left"),
        preparing: "Preparing the report…",
        saved_in: "Report saved in:",
        keep_private: "It contains images of the patient: keep and share it as a medical document.",
        cannot_open: "I could not open it: find it in that folder and double-click it.",
        viewing: "The images are open in the browser. Do not close this window while you look at them.",
        address: "If you do not see them, copy this address into the browser of this computer:",
        intro: "This program checks the copy of a medical imaging study (CT, MRI, X-ray…)
you were given on a disc, in a folder or as a ZIP.

How to use it:
  - Drag the folder, the disc or the ZIP into this window and press Enter.
  - Or, next time, drop it on the icon of the program.

It changes nothing in the copy and sends nothing over the internet.",
        another: "To check another copy, drag it here and press Enter. To finish, close the window.",
        nothing_received:
            "Nothing has arrived. Drag the folder, the disc or the ZIP into this window
and press Enter. To finish, press Enter again.",
        goodbye: "That is all. Goodbye.",
        press_to_close: "Press Enter to close this window.",
        several_things: "You dropped several things. Drop just one: the folder, the disc or the ZIP.",
        copy_of: say!(n, total; "Copy {n} of {total}"),
        results_of: say!(n; "Results of the {n} copies, from the worst one"),
        reports_folder: "reports",
        report_file: "report",
    },
    cli: Cli {
        what_to_check: "Say what to check: trasluz doctor <folder, disc or ZIP>",
        true_or_false: say!(option; "Option {option} takes only “true” or “false”."),
        not_understood: say!(text; "I do not understand “{text}”. If it is a path with spaces, put it in quotes."),
        needs_a_value: say!(option; "Option {option} needs a value."),
        languages: say!(codes; "Option --lang takes one of these languages: {codes}."),
        no_such_option: say!(option; "There is no option {option}."),
        one_copy_only: say!(option; "Option {option} is for one copy only."),
        repeated: say!(option; "Option {option} is repeated."),
        required: say!(option; "Option {option} is missing."),
        no_such_command: say!(command; "There is no command “{command}”."),
        needs_a_folder: say!(command; "“{command}” needs one folder."),
        only_folders: say!(command; "“{command}” only reads folders. If that is a ZIP, unpack it first, or check it whole with “trasluz doctor”."),
        needs_a_file: say!(command; "“{command}” needs one DICOM file."),
        whole_number: say!(option, text; "{option} must be a whole number, 0 or more, not “{text}”."),
        positive_number: say!(option, text; "{option} must be a whole number, 1 or more, not “{text}”."),
        at_most: say!(option, limit; "{option} can be at most {limit}."),
        bad_voxel: say!(text; "--voxel must be three whole numbers, x,y,z, not “{text}”."),
        bad_point: say!(text; "--point must be three numbers in mm, x,y,z, not “{text}”."),
        above_zero: say!(option, text; "{option} must be a number above 0, such as 12.5, not “{text}”."),
        one_middle: "Say where the middle of the ball is with --voxel or with --point, one of the two.",
        one_threshold: "Give --percent or --suv, and not both. Without either, all the ball is counted.",
        pet_only: "No volume can be measured in that series: it takes a PET with SUV, whose slices are all at the same distance from each other and fit in the memory.",
        pet_other_slices: "No volume is measured: the slices of that series are not the same if the folders inside that one are counted. Put the series in a folder of its own.",
        pet_unreadable: "No volume is measured: some slice could not be read again, or is not the one that was checked.",
        pet_outside: "There is no number: a part of the ball is out of the images. Ask for a smaller one, or for another place.",
        pet_missing: "There is no number: a slice is missing inside the ball.",
        pet_too_many: "There is no number: the ball has too many voxels. Ask for a smaller one.",
        pet_empty: "There is nothing to count: no voxel has its middle inside the ball, or nothing there takes up.",
        pet_below: say!(suv; "There is nothing to count: nothing in the ball reaches SUV {suv}."),
        bad_plane: say!(text; "--plane must be axial, coronal or sagittal, not “{text}”."),
        bad_window: say!(text; "--window must be a centre and a width above 0, such as 40,400, not “{text}”."),
        one_of: say!(option, words, text; "{option} must be {words}, not “{text}”."),
        no_color_mip: "There is no MIP of a colour series: it is only for greyscale images.",
        nifti_all_or_one: "Give --series for one, or --all for every one of the folder, and not both.",
        nifti_all_done: say!(saved, refused; "Series saved: {saved}. Not saved: {refused}. The JSON says why."),
        nifti_earlier: say!(count; "Files in the folder from before, not from this time: {count}. They may be of another person. The JSON lists them in earlier_files."),
        nifti_name: "The name in --out must end in .nii or, to save it compressed, in .nii.gz.",
        nifti_there: say!(path; "{path} is already there, and it has not been touched. Give another name in --out or, to replace it, add --force."),
        nifti_no_volume: "It cannot be saved as NIfTI: it needs two slices or more, in greyscale, that say where they are in the patient.",
        nifti_uneven: "It cannot be saved as NIfTI: some slice is missing, or they are not at even distances. That file has no way to say so, and nothing is made up to fill it.",
        nifti_too_large: "It cannot be saved as NIfTI, as it would be too large. That format takes at most 32767 pixels or slices to a side.",
        nifti_tilted: say!(degrees; "It is not saved as NIfTI yet: the scanner was tilted {degrees}°, and the slices do not go straight up. A file like that does not open in ITK, and in others it is seen leaning. Say what you prefer: with --tilt resample each slice is moved within its plane to stand on the others, with its values interpolated; with --tilt matrix the voxels stay as they are and only the matrix of the file says it."),
        nifti_no_philips_scale: "It cannot be saved with the scale of Philips: some slice does not have it, in (2005,100E) and (2005,100D), or it does not agree with the scale of the standard. Without --scale philips it is saved with the latter.",
        outside: say!(point, size; "The point {point} is outside the series, whose size is {size}."),
        no_such_slice: say!(index, last; "There is no slice {index}: they go from 0 to {last}."),
        series_not_found: say!(series; "I cannot find the series {series} in that folder. “trasluz series” lists those there are."),
        series_skipped: say!(series, reason; "The series {series} was skipped, as it cannot be used: {reason}"),
        series_of_several: say!(series; "The series {series} has images of more than one person, and they are not put together as a volume. Put the files of each person in a folder of their own, and use only one of them."),
        series_split: say!(series, parts; "The series {series} is split into several. Choose one of: {parts}"),
        series_unreadable: say!(series, file; "The series {series} would be incomplete: its file {file} cannot be read."),
        files_changed: "The files are not the ones that were there a moment ago: they were changed meanwhile, or there is another disc. They may be of another person, so nothing has been done with them. Try again without changing anything.",
        cannot_write: say!(path; "I could not write {path}. Check that the folder exists and that you may write to it."),
        technical: say!(detail; "It could not be done: {detail}"),
        warning: "warning",
        covered: say!(count; "Values covered, as they may say who the patient is or are not known: {count}. With --show-free-text they are shown."),
    },
    help: Help {
        usage: "Usage",
        copy: "folder, disc or ZIP",
        folder: "folder",
        open: "Checks the copy of a study and opens its images and the report.",
        doctor: "The same check, choosing where it is saved.",
        batch: "Several copies in one go: a line of JSON for each one, and a table with where they are and what was found. The exit code is the worst one, in this order: 3, 1, 2, 5, 4, 6, 0. At the end it says how many there are of each.",
        series: "Lists the series of the folder as JSON. The exit code is 5 if there are none that can be used.",
        slice: "Saves one slice as a PNG image.",
        mip: "Saves a maximum intensity projection as a PNG image.",
        probe: "Gives the value and the position of one point as JSON.",
        pet_volume: "Measures a ball of a PET with SUV as the viewer does, with the same numbers, as JSON: volume, SUVmax and where it is, SUVmean, SUVpeak and TLG. All of it, or what reaches a part of its SUVmax (--percent 41) or an SUV (--suv 2.5). Do not use it to decide a treatment.",
        file: "file",
        nifti: "Saves a series as a NIfTI file, compressed if its name ends in .nii.gz, with its values and its place in the patient. If the scanner was tilted, --tilt says what to do; --scale philips gives the values of the maker in an MRI of Philips. A file that is already there is only replaced with --force.",
        nifti_all: "Saves every series of the folder that can be a NIfTI file in another folder, with the numbers that doctor gives them and nothing of the patient in the names. The JSON says which ones were saved and why the others were not. The exit code is 1 if a file was already there or could not be written, 5 if none was saved, and 6 if some series of slices was not.",
        tags: "Lists the elements of a DICOM file. What may say who the patient is, is covered: with --show-free-text everything is shown, names too.",
        mcp: "Serves the folder to AI assistants over MCP, in English.",
        lang: "Language of the messages. Without it, that of the system.",
        exit_codes: "Exit code of “doctor”",
        not_done: "The check could not be done",
        no_volume: "Usable to look at, but some of its slices do not make a whole volume, and the other commands do not take them (“volume_code” of each series)",
    },
};
