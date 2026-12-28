//! French. Not yet reviewed by a native speaker.
//!
//! `\u{a0}` is the space that French puts before `:`, `;`, `?` and `%`, and
//! inside its quotes, and that must not end a line.

use super::catalog::*;

mod viewer;

pub(super) static CATALOG: Catalog = Catalog {
    tagline: "Trasluz\u{a0}: vérifiez vos images médicales",
    numbers: Numbers {
        zero_is_singular: true,
        group_from: 1000,
        group: '\u{a0}',
        decimal: ",",
        percent: "\u{a0}%",
    },
    words: Words {
        images: plural!("{n} image", "{n} images"),
        images_of: plural!(total; "{n} image sur {total}", "{n} images sur {total}"),
        series: plural!("{n} série", "{n} séries"),
        more_series: plural!("{n} autre série", "{n} autres séries"),
        studies: plural!("{n} examen", "{n} examens"),
        files: plural!("{n} fichier", "{n} fichiers"),
        and: |_| "et",
        or: |_| "ou",
        labelled: say!(label, text; "{label}\u{a0}: {text}"),
        other_series: "d'autres",
        other_numbers: "d'autres",
        file: say!(n; "fichier {n}"),
        missing_file: say!(n; "fichier manquant {n}"),
        unlisted_image: say!(n; "image non répertoriée {n}"),
        study: say!(n; "Examen {n}"),
        patient: say!(n; "Patient {n}"),
        patient_inside: say!(n; "patient {n}"),
        maybe_same_patient: say!(n, other; "Patient {n} (peut-être la même personne que le patient {other})"),
        maybe_another: say!(n; "Patient {n} (peut-être la même personne qu'un autre)"),
        patient_not_stated: "Patient non indiqué",
        several_patients: "Images de plus d'un patient",
        series_number: say!(n; "Série {n}"),
        numbers: say!(list; "n° {list}"),
        unknown: "inconnue",
        folder: "dossier",
        zip: "ZIP",
        undetermined: "impossible à déterminer",
    },
    status: StatusTexts {
        ok: "Complet, pour autant qu'on puisse le vérifier",
        notice: "Utilisable, avec des remarques",
        problem: "Utilisable, avec des problèmes",
        unusable: "Inutilisable",
        unchecked: "Vérification impossible",
        no_studies: "Aucun examen ici",
    },
    roles: Roles {
        volume: "Volume 3D",
        localizer: "Image de repérage",
        derived: "Série dérivée",
        single: "Image unique",
        color: "Série en couleur",
        loose: "Images séparées",
        unordered: "Images sans ordre 3D",
        blank: "Vide",
        unusable: "Ne s'ouvre pas",
    },
    not_for_3d: NotFor3d {
        localizer: "C'est l'image de repérage qui sert au technicien à préparer l'examen\u{a0}; elle ne sert pas pour la 3D.",
        derived: "Elle a été calculée à partir d'une autre série\u{a0}; pour la 3D, mieux vaut la série d'origine, si elle est présente.",
        single: "C'est une seule image\u{a0}; elle ne sert pas pour la 3D.",
        color: "Ce sont des images en couleur\u{a0}; elles se regardent une par une, pas en 3D.",
        loose: "Elles se regardent une par une. Trasluz ne trouve pas leur position dans le corps et ne peut donc pas les utiliser en 3D.",
        unordered: "Les fichiers se lisent, mais ils ne forment pas une série ordonnée\u{a0}; en l'état, elle ne sert pas pour la 3D.",
        blank: "Elle est vide et ne sert donc pas pour la 3D.",
        unusable: "Elle ne peut pas être utilisée en 3D.",
        clips: plural!(
            "Il y a {n} vidéo ici\u{a0}: elle se regarde en mouvement, pas en 3D.",
            "Il y a {n} vidéos ici\u{a0}: elles se regardent en mouvement, pas en 3D."
        ),
    },
    modalities: Modalities {
        ct: "Scanner",
        mr: "IRM",
        ultrasound: "Échographie",
        pet: "TEP",
        nuclear: "Scintigraphie",
        xray: "Radiographie",
        mammogram: "Mammographie",
        fluoroscopy: "Radioscopie",
        capture: "Capture secondaire",
        other: "Image médicale",
    },
    body: BodyParts {
        scan_of: say!(scan, part; "{scan} – {part}"),
        abdomen: "abdomen",
        abdomen_pelvis: "abdomen et bassin",
        ankle: "cheville",
        arm: "bras",
        bladder: "vessie",
        brain: "cerveau",
        breast: "sein",
        chest: "thorax",
        cervical_spine: "colonne cervicale",
        elbow: "coude",
        femur: "fémur",
        foot: "pied",
        hand: "main",
        head: "tête",
        head_neck: "tête et cou",
        heart: "cœur",
        hip: "hanche",
        kidney: "rein",
        knee: "genou",
        liver: "foie",
        lumbar_spine: "colonne lombaire",
        lung: "poumon",
        neck: "cou",
        pelvis: "bassin",
        prostate: "prostate",
        sacrum: "sacrum",
        shoulder: "épaule",
        spine: "colonne vertébrale",
        thoracic_spine: "colonne dorsale",
        thyroid: "thyroïde",
        ureter: "uretère",
        urethra: "urètre",
        uterus: "utérus",
        wrist: "poignet",
    },
    compressions: Compressions {
        encapsulated: "sans compression, encapsulé",
        rle: "RLE sans perte",
        jpeg_baseline: "JPEG de base",
        jpeg_extended: "JPEG étendu séquentiel",
        jpeg_lossless: "JPEG sans perte",
        jpeg_lossless_14: "JPEG sans perte, processus 14",
        jpeg_lossless_sv1: "JPEG sans perte SV1",
        jpeg_ls_lossless: "JPEG-LS sans perte",
        jpeg_ls_near: "JPEG-LS presque sans perte",
        j2k_lossless: "JPEG 2000 sans perte",
        j2k_part_2: "JPEG 2000 partie 2",
        jpip: "JPIP référencé",
        jpip_deflate: "JPIP référencé avec DEFLATE",
        mpeg2_main: "MPEG2 profil principal / niveau principal",
        mpeg2_high: "MPEG2 profil principal / niveau haut",
        h264_high: "MPEG-4 AVC/H.264 profil haut / niveau 4.1",
        h264_bd: "MPEG-4 AVC/H.264 profil haut compatible BD / niveau 4.1",
        h264_2d: "MPEG-4 AVC/H.264 profil haut / niveau 4.2 pour vidéo 2D",
        h264_3d: "MPEG-4 AVC/H.264 profil haut / niveau 4.2 pour vidéo 3D",
        h264_stereo: "MPEG-4 AVC/H.264 profil haut stéréo / niveau 4.2",
        hevc_main: "HEVC/H.265 profil principal / niveau 5.1",
        hevc_main_10: "HEVC/H.265 profil principal 10 bits / niveau 5.1",
        htj2k_lossless: "JPEG 2000 haut débit sans perte",
        htj2k_rpcl: "JPEG 2000 haut débit avec RPCL",
        htj2k: "JPEG 2000 haut débit",
    },
    files: Files {
        autorun: "fichier de démarrage automatique",
        viewer: "programme ou visionneuse",
        pdf: "document PDF",
        jpeg: "image JPEG",
        text: "document texte",
        archive: "fichier ZIP",
        system: "fichier du système",
        other: "autre fichier",
        empty: "fichier vide",
        truncated: "fichier tronqué",
        zeroed: "fichier vierge",
        unrecognized: "fichier non reconnu",
        is_empty: "Il est vide\u{a0}; ce devrait être une image.",
        is_cut: "Il est tronqué\u{a0}; ce devrait être une image.",
        is_zeroed: "Il est rempli de zéros\u{a0}; ce devrait être une image.",
        is_unrecognized: "Son contenu n'est pas reconnu\u{a0}; ce devrait être une image.",
        is_archive: "C'est un ZIP à l'intérieur de la copie\u{a0}; son contenu n'a pas été vérifié.",
        is_normal: "Sa présence est normale\u{a0}; ce n'est pas une image médicale.",
        image_truncated: "Il est tronqué.",
        image_corrupt: "Il est endommagé.",
        no_image_inside: "Il se présente comme une image, mais n'en contient aucune.",
        image_unreadable: "Il est illisible.",
        image_compression: "Trasluz ne sait pas lire sa compression.",
        image_unsupported: "Trasluz ne sait pas lire ce type d'image.",
        image_too_large: "Il est trop grand pour Trasluz.",
        not_an_image: "Il ne contient pas d'image.",
        of_another_patient: "Il est d'un autre patient que les images.",
        maybe_of_another: "Il est peut-être d'un autre patient que les images.",
        lost_a_part: "Il s'ouvre, mais semble avoir perdu une partie.",
        some_images_corrupt: "Une partie de ses images est endommagée.",
    },
    opens: Opens {
        none: "Aucune image ne s'ouvre.",
        the_only_one: "L'image s'ouvre bien.",
        all: say!(total; "Les {total} images s'ouvrent."),
        some: plural!(total; "{n} image sur {total} s'ouvre.", "{n} images sur {total} s'ouvrent."),
    },
    verdict: Verdict {
        of_the_study: "de l'examen",
        of_the_studies: say!(n; "des {n} examens"),
        the_only_one: say!(of; "La seule image {of} s'ouvre"),
        all: say!(total, of; "Les {total} images {of} s'ouvrent"),
        some: plural!(total, of; "{n} image sur {total} {of} s'ouvre", "{n} images sur {total} {of} s'ouvrent"),
        no_problems: say!(opens; "Je n'ai trouvé aucun problème. {opens}."),
        but_lost: plural!(
            ", mais {n} semble avoir perdu une partie",
            ", mais {n} semblent avoir perdu une partie"
        ),
        but_some_3d: "\u{a0}; certaines séries peuvent donner un mauvais résultat en 3D",
        but_3d: "\u{a0}; la reconstruction en 3D peut être fausse",
        but_blank: plural!(unnumbered ", mais elle est vide", ", mais elles sont vides"),
        nothing_opens: "Aucune image de l'examen ne s'ouvre.",
        unchecked: "Trasluz n'a pas pu ouvrir les images, mais la copie est peut-être bonne.",
        no_images: "Cette copie ne contient pas d'images à vérifier.",
    },
    findings: Findings {
        truncated: plural!(
            "{n} image est tronquée\u{a0}: son fichier est incomplet.",
            "{n} images sont tronquées\u{a0}: leurs fichiers sont incomplets."
        ),
        corrupt: plural!(
            "{n} image est endommagée et ne s'ouvre pas.",
            "{n} images sont endommagées et ne s'ouvrent pas."
        ),
        no_image_inside: plural!(
            "{n} fichier se présente comme une image, mais n'en contient aucune.",
            "{n} fichiers se présentent comme des images, mais n'en contiennent aucune."
        ),
        unknown_series: plural!(unnumbered
            "On ne sait pas de quelle série il s'agit.",
            "On ne sait pas de quelles séries il s'agit."
        ),
        unreadable: plural!(
            "{n} fichier est illisible sur le disque.",
            "{n} fichiers sont illisibles sur le disque."
        ),
        too_large: plural!(
            "{n} fichier est trop grand pour que Trasluz le vérifie\u{a0}; il est peut-être bon.",
            "{n} fichiers sont trop grands pour que Trasluz les vérifie\u{a0}; ils sont peut-être bons."
        ),
        unsupported: plural!(
            "{n} image utilise un format que Trasluz ne sait pas lire\u{a0}; elle est peut-être bonne.",
            "{n} images utilisent un format que Trasluz ne sait pas lire\u{a0}; elles sont peut-être bonnes."
        ),
        compression: plural!(name;
            "{n} image utilise une compression que Trasluz ne sait pas lire ({name})\u{a0}; elle est peut-être bonne.",
            "{n} images utilisent une compression que Trasluz ne sait pas lire ({name})\u{a0}; elles sont peut-être bonnes."
        ),
        corrupt_frames: plural!(
            "{n} image est endommagée et ne s'ouvre pas\u{a0}; les autres de son fichier s'ouvrent.",
            "{n} images sont endommagées et ne s'ouvrent pas\u{a0}; les autres de leurs fichiers s'ouvrent."
        ),
        lost_data: plural!(
            "{n} image s'ouvre, mais semble avoir perdu une partie\u{a0}: il y a un trou dans ses données.",
            "{n} images s'ouvrent, mais semblent avoir perdu une partie\u{a0}: il y a des trous dans leurs données."
        ),
        nonstandard: plural!(what;
            "{n} image ne respecte pas la norme DICOM ({what})\u{a0}; elle s'ouvre ici, mais d'autres programmes peuvent la refuser.",
            "{n} images ne respectent pas la norme DICOM ({what})\u{a0}; elles s'ouvrent ici, mais d'autres programmes peuvent les refuser."
        ),
        no_file_header: "sans en-tête de fichier",
        implicit_unsaid: "données écrites autrement que ne le dit l'en-tête",
        no_modality: "sans type d'examen",
        no_series: "sans indication de série",
        wrong_high_bit: "bits mal décrits",
        zero_spacing: "échelle nulle",
        extra_bytes: "données en trop",
        blank_all: plural!(only
            "L'image est vide\u{a0}: d'une seule teinte.",
            "Toutes les images ({n}) sont vides\u{a0}: d'une seule teinte."
        ),
        blank_ends: plural!(
            "{n} image à l'extrémité est vide\u{a0}; c'est généralement normal.",
            "{n} images aux extrémités sont vides\u{a0}; c'est généralement normal."
        ),
        blank_between: plural!(
            "{n} image est vide (d'une seule teinte) parmi d'autres qui ne le sont pas.",
            "{n} images sont vides (d'une seule teinte) parmi d'autres qui ne le sont pas."
        ),
        blank_some: plural!(
            "{n} image est vide\u{a0}: d'une seule teinte.",
            "{n} images sont vides\u{a0}: d'une seule teinte."
        ),
        missing_slices: plural!(mm;
            "Il manque {n} coupe au milieu de la série (il y en a une tous les {mm} mm).",
            "Il manque {n} coupes au milieu de la série (il y en a une tous les {mm} mm)."
        ),
        irregular_spacing: "Les coupes ne sont pas à distances égales\u{a0}; il manque peut-être des images.",
        lossy: "Les images ont été enregistrées avec une compression qui perd des détails\u{a0}; pour mesurer ou pour la 3D, mieux vaut la version d'origine.",
        lossy_color: "Les images ont été enregistrées avec une compression qui perd quelques détails\u{a0}; c'est habituel pour les images en couleur.",
        gantry_tilt: "Le scanner était incliné\u{a0}; certains programmes 3D déforment ces séries s'ils n'en tiennent pas compte.",
        duplicates: plural!(
            "{n} image est un double identique\u{a0}; cela ne gêne pas.",
            "{n} images sont des doubles identiques\u{a0}; cela ne gêne pas."
        ),
        no_geometry: plural!(
            "Trasluz ne trouve pas la position dans le corps de {n} image\u{a0}; elle se regarde, mais ne peut pas servir pour la 3D.",
            "Trasluz ne trouve pas la position dans le corps de {n} images\u{a0}; elles se regardent, mais ne peuvent pas servir pour la 3D."
        ),
        no_rescale: plural!(
            "{n} image de scanner ne dit pas comment convertir ses valeurs en unités Hounsfield\u{a0}; les densités qu'on y mesure peuvent être fausses.",
            "{n} images de scanner ne disent pas comment convertir leurs valeurs en unités Hounsfield\u{a0}; les densités qu'on y mesure peuvent être fausses."
        ),
        uneven_rescale: plural!(
            "{n} image utilise une autre échelle de valeurs que le reste de la série\u{a0}; ses densités peuvent être fausses.",
            "{n} images utilisent une autre échelle de valeurs que le reste de la série\u{a0}; leurs densités peuvent être fausses."
        ),
        several_references: "Les images de la série indiquent des points de référence différents\u{a0}; elles ne sont peut-être pas alignées entre elles.",
        several_people: "Les images sont de plus d'une personne.",
        same_position: "Plusieurs images différentes sont à la même position.",
        several_sizes: "Les images n'ont pas toutes la même taille.",
        several_directions: "Les images ont été prises dans des directions différentes.",
        several_modalities: "Les images viennent de types d'examen différents.",
        several_scales: "Les images n'ont pas toutes la même échelle (millimètres par pixel).",
        too_large_for_3d: "La série est trop grande pour être assemblée en 3D ici.",
        odd_positions: "Les positions des images ne vont pas ensemble.",
        impossible_direction: "Les images disent que leurs lignes et leurs colonnes ne sont pas à angle droit (90°), ce qui est impossible.",
        no_volume: "Elles ne peuvent pas être réunies en un volume.",
        zero_slope: plural!(
            "{n} image a une échelle de valeurs nulle (RescaleSlope)\u{a0}: toutes ses valeurs sont le même nombre.",
            "{n} images ont une échelle de valeurs nulle (RescaleSlope)\u{a0}: toutes les valeurs de chacune sont le même nombre."
        ),
        missing_numbers: plural!(list;
            "D'après la numérotation, il manque peut-être {n} image (numéro {list}), ou bien l'hôpital l'a écartée.",
            "D'après la numérotation, il manque peut-être {n} images (numéros {list}), ou bien l'hôpital les a écartées."
        ),
        numbered_in_steps: say!(step; "Les images sont numérotées de {step} en {step}\u{a0}: il manque peut-être celles du milieu, ou bien la machine les a numérotées ainsi."),
        numbered_in_steps_contiguous: say!(step; "Les images sont numérotées de {step} en {step}, mais il n'y a pas de vide entre les coupes\u{a0}; c'est généralement normal."),
        across_studies: "Cette série est répartie entre deux examens\u{a0}; certains programmes l'afficheront en morceaux.",
        identity_unclear: say!(fields; "Les données du patient ne sont pas les mêmes sur toutes les images ({fields}). C'est peut-être la même personne, écrite de deux façons, ou deux personnes\u{a0}; vérifiez-le."),
        identity_unknown: "Certaines images n'en disent pas assez sur le patient pour savoir si elles sont toutes de la même personne\u{a0}; vérifiez-le.",
        several_patients: say!(fields; "Il y a des images de plus d'un patient (ce qui change\u{a0}: {fields})."),
        objects_of_another: plural!(fields;
            "{n} fichier qui n'est pas une image (un compte rendu ou des annotations) est d'un autre patient que les images (ce qui change\u{a0}: {fields}).",
            "{n} fichiers qui ne sont pas des images (comptes rendus ou annotations) sont d'un autre patient que les images (ce qui change\u{a0}: {fields})."
        ),
        objects_unclear: plural!(fields;
            "Les données du patient de {n} fichier qui n'est pas une image (un compte rendu ou des annotations) ne sont pas les mêmes que celles des images ({fields}). C'est peut-être la même personne, écrite de deux façons, ou deux personnes\u{a0}; vérifiez-le.",
            "Les données du patient de {n} fichiers qui ne sont pas des images (comptes rendus ou annotations) ne sont pas les mêmes que celles des images ({fields}). C'est peut-être la même personne, écrite de deux façons, ou deux personnes\u{a0}; vérifiez-le."
        ),
        objects_unknown: plural!(
            "Trop peu est dit sur le patient pour savoir si {n} fichier qui n'est pas une image (un compte rendu ou des annotations) est de la même personne que les images\u{a0}; vérifiez-le.",
            "Trop peu est dit sur le patient pour savoir si {n} fichiers qui ne sont pas des images (comptes rendus ou annotations) sont de la même personne que les images\u{a0}; vérifiez-le."
        ),
        patient_name: "nom",
        patient_id: "numéro de patient",
        birth_date: "date de naissance",
        accession_number: "numéro de demande",
    },
    copy: CopyFindings {
        damaged_files: plural!(
            "{n} fichier qui devrait être une image est vide, tronqué ou endommagé.",
            "{n} fichiers qui devraient être des images sont vides, tronqués ou endommagés."
        ),
        nested_zip: plural!(only
            "Il y a à l'intérieur un ZIP avec d'autres images, qui n'ont pas été vérifiées. Faites glisser ce ZIP pour les vérifier.",
            "Il y a à l'intérieur {n} ZIP avec d'autres images, qui n'ont pas été vérifiées. Faites-les glisser un par un pour les vérifier."
        ),
        other_objects: plural!(
            "Il y a {n} fichier DICOM qui n'est pas une image (un compte rendu ou des annotations)\u{a0}; c'est normal.",
            "Il y a {n} fichiers DICOM qui ne sont pas des images (comptes rendus ou annotations)\u{a0}; c'est normal."
        ),
        damaged_objects: plural!(
            "{n} fichier DICOM qui n'est pas une image (un compte rendu ou des annotations) est endommagé.",
            "{n} fichiers DICOM qui ne sont pas des images (comptes rendus ou annotations) sont endommagés."
        ),
        no_images: "Il y a des fichiers d'un examen, mais aucune image\u{a0}: seulement des comptes rendus, des annotations, des plans ou des doses, que Trasluz ne vérifie pas.",
        index_corrupt: plural!(only
            "L'index du disque (DICOMDIR) est endommagé\u{a0}; certaines visionneuses n'ouvriront pas le disque.",
            "{n} index du disque (DICOMDIR) sont endommagés\u{a0}; certaines visionneuses n'ouvriront pas le disque."
        ),
        index_missing: plural!(
            "Il manque {n} fichier cité par l'index du disque (DICOMDIR).",
            "Il manque {n} fichiers cités par l'index du disque (DICOMDIR)."
        ),
        index_unlisted: plural!(
            "{n} image est dans la copie, mais pas dans l'index du disque (DICOMDIR)\u{a0}; certaines visionneuses ne l'afficheront pas.",
            "{n} images sont dans la copie, mais pas dans l'index du disque (DICOMDIR)\u{a0}; certaines visionneuses ne les afficheront pas."
        ),
        index_outside: plural!(
            "L'index du disque (DICOMDIR) cite {n} fichier hors du disque\u{a0}; il n'a pas été ouvert.",
            "L'index du disque (DICOMDIR) cite {n} fichiers hors du disque\u{a0}; ils n'ont pas été ouverts."
        ),
        links: plural!(
            "Il y a {n} lien vers un autre dossier\u{a0}; il n'a pas été suivi.",
            "Il y a {n} liens vers d'autres dossiers\u{a0}; ils n'ont pas été suivis."
        ),
        unreadable: plural!(
            "{n} dossier ou fichier est illisible.",
            "{n} dossiers ou fichiers sont illisibles."
        ),
        zip_count: "Le ZIP annonce un nombre de fichiers différent de ce qu'il contient. Il est peut-être incomplet\u{a0}; téléchargez-le de nouveau.",
        zip_password: plural!(
            "{n} fichier du ZIP est protégé par un mot de passe. Décompressez le ZIP avec ce mot de passe et faites glisser le dossier.",
            "{n} fichiers du ZIP sont protégés par un mot de passe. Décompressez le ZIP avec ce mot de passe et faites glisser le dossier."
        ),
        zip_corrupt: plural!(
            "{n} fichier du ZIP est endommagé. Téléchargez de nouveau le ZIP.",
            "{n} fichiers du ZIP sont endommagés. Téléchargez de nouveau le ZIP."
        ),
        zip_too_large: plural!(
            "{n} fichier du ZIP est trop grand pour être vérifié.",
            "{n} fichiers du ZIP sont trop grands pour être vérifiés."
        ),
        zip_outside: plural!(
            "{n} fichier du ZIP pointe hors de son dossier\u{a0}; il n'a pas été ouvert.",
            "{n} fichiers du ZIP pointent hors de leur dossier\u{a0}; ils n'ont pas été ouverts."
        ),
        zip_compression: say!(method; "Le ZIP utilise une compression que Trasluz ne sait pas lire ({method}). Décompressez-le et faites glisser le dossier."),
    },
    general: General {
        missing_slices: "il manque des coupes au milieu.",
        nonstandard: "elles ne respectent pas la norme DICOM\u{a0}; elles s'ouvrent ici, mais d'autres programmes peuvent les refuser.",
        missing_numbers: "d'après la numérotation, il manque peut-être des images.",
        irregular_spacing: "les coupes ne sont pas à distances égales.",
        truncated: "il y a des images tronquées.",
        corrupt: "il y a des images endommagées.",
        no_image_inside: "il y a des fichiers qui se présentent comme des images et n'en contiennent aucune.",
        corrupt_frames: "il y a des images endommagées\u{a0}; les autres de leurs fichiers s'ouvrent.",
        unreadable: "il y a des fichiers illisibles.",
        lost_data: "il y a des images qui semblent avoir perdu une partie.",
        blank: "il y a des images vides.",
        no_geometry: "Trasluz ne trouve pas la position des images dans le corps\u{a0}; il ne peut pas les utiliser en 3D.",
        lossy: "elles ont été enregistrées avec une compression qui perd des détails.",
        unsupported: "elles utilisent un format que Trasluz ne sait pas lire\u{a0}; elles sont peut-être bonnes.",
        unordered: "les fichiers se lisent, mais ne forment pas une série ordonnée.",
        no_rescale: "des images de scanner ne disent pas comment convertir leurs valeurs en unités Hounsfield.",
        uneven_rescale: "des images utilisent une autre échelle de valeurs que le reste de leur série.",
        objects_of_another: "il y a des comptes rendus ou des annotations d'un autre patient.",
        objects_unclear: "il y a des comptes rendus ou des annotations qui sont peut-être d'un autre patient.",
        other: "elles ont la même remarque\u{a0}; voyez chaque série.",
    },
    impact: Impact {
        missing_slices: plural!("il manque {n} coupe", "il manque {n} coupes"),
        irregular_spacing: "les coupes ne sont pas à distances égales",
        lost_data: plural!(
            "{n} image a perdu une partie",
            "{n} images ont perdu une partie"
        ),
        blank: plural!("{n} image est vide", "{n} images sont vides"),
        not_open: plural!("{n} image ne s'ouvre pas", "{n} images ne s'ouvrent pas"),
        affected: say!(reasons; "Pour le dentiste ou le technicien\u{a0}: {reasons}\u{a0}; la reconstruction en 3D peut être fausse."),
        coarse: say!(mm; "Elle peut servir en 3D, mais avec peu de détails\u{a0}: il y a une coupe tous les {mm} mm."),
        good: "Convient pour travailler en 3D.",
    },
    study: StudyTexts {
        fine: "Je n'ai trouvé aucun problème dans cet examen.",
        nothing_opens: "Aucune image de cet examen ne s'ouvre.",
        blank: plural!(unnumbered
            "La seule image de cet examen qui s'ouvre est vide.",
            "Les images de cet examen qui s'ouvrent sont vides."
        ),
        see_notes: "Il est utilisable\u{a0}; voyez les remarques de chaque série.",
    },
    advice: Advice {
        try_another_program: "Essayez d'ouvrir la copie avec un autre programme (voir plus bas) avant d'en demander une autre.",
        expected_images: "Si vous attendiez des images, vérifiez que vous avez bien donné le dossier, le disque ou le ZIP en entier. Si oui, demandez aussi les images à l'hôpital.",
        someone_else: "Il y a des images d'une autre personne\u{a0}: ne partagez pas cette copie et prévenez ceux qui vous l'ont remise.",
        someone_elses_report: "Il y a un compte rendu ou un autre fichier d'une autre personne\u{a0}: ne partagez pas cette copie et prévenez ceux qui vous l'ont remise.",
        clean_the_disc: "Si c'est un disque, nettoyez-le et réessayez, ou essayez sur un autre ordinateur.",
        ask_for_another: "Demandez une autre copie à la clinique ou à l'hôpital qui vous l'a remise. Vous pouvez envoyer ce texte\u{a0}:",
        give_the_copy: "Faites glisser le dossier, le disque ou le ZIP que l'hôpital vous a remis. Il contient en général un dossier nommé DICOM ou un fichier nommé DICOMDIR.",
        request: say!(problems; "Objet\u{a0}: J'ai besoin d'une autre copie de mon examen d'imagerie

Bonjour,

La copie de mon examen que vous m'avez remise n'est pas bonne. Pouvez-vous m'en donner une autre, complète, sur un nouveau disque ou à télécharger\u{a0}?

Nom\u{a0}: ____________________
Date de l'examen\u{a0}: ____________________

Ce qui ne va pas dans la copie\u{a0}:
{problems}

Pour votre équipe technique\u{a0}: merci d'exporter tous les fichiers DICOM d'origine, avec leur DICOMDIR s'ils sont sur un disque.

Merci."),
    },
    viewing: Viewing {
        here: "Pour voir toutes les images, faites glisser cette même copie sur Trasluz\u{a0}: elles s'ouvrent dans le navigateur de cet ordinateur et rien n'est envoyé.",
        not_all: "Trasluz ne peut pas montrer toutes les images de cette copie\u{a0}; un autre programme le pourra peut-être.",
        own_viewer_3d: "La copie contient des programmes\u{a0}; c'est en général sa propre visionneuse, qui la montre peut-être aussi en 3D. Si vous faites confiance à ceux qui vous l'ont remise, ouvrez-la sur un ordinateur Windows.",
        own_viewer: "La copie contient des programmes\u{a0}; c'est en général sa propre visionneuse. Si vous faites confiance à ceux qui vous l'ont remise, c'est le plus simple\u{a0}: ouvrez-la sur un ordinateur Windows.",
        free_viewers: "Visionneuses gratuites pour un usage personnel\u{a0}: MicroDicom (Windows) et Weasis (Windows, Mac et Linux). Installez-en une et ouvrez avec elle ce même dossier\u{a0}; si c'est un ZIP, décompressez-le d'abord.",
        three_d_one: "Pour travailler en 3D\u{a0}: 3D Slicer (gratuit), avec la série de type «\u{a0}Volume 3D\u{a0}».",
        three_d_several: "Pour travailler en 3D\u{a0}: 3D Slicer (gratuit), avec la série marquée «\u{a0}La meilleure pour la 3D\u{a0}».",
    },
    viewer: viewer::TEXTS,
    uptake: Uptake {
        without: say!(why; "Sans SUV\u{a0}: {why}"),
        missing: say!(what; "les fichiers n'indiquent pas {what}, ou c'est illisible."),
        wrong: say!(what, value; "la valeur que les fichiers donnent pour {what} est impossible\u{a0}: {value}."),
        other_units: say!(units; "les valeurs sont en {units} (Units), et non en Bq/ml."),
        not_by_weight: "les fichiers contiennent une fixation qui n'est pas rapportée au poids corporel (SUVType).",
        no_attenuation: "les images ne sont pas corrigées de l'atténuation (ATTN manque dans CorrectedImage).",
        no_decay: "les images ne sont pas corrigées de la décroissance (DECY manque dans CorrectedImage).",
        other_moment: say!(moment; "la décroissance est corrigée à un moment inconnu (DecayCorrection\u{a0}: {moment})."),
        several_injections: "il y a plus d'une injection, et les fichiers ne disent pas laquelle on voit.",
        two_injection_times: "les fichiers donnent deux heures d'injection différentes (RadiopharmaceuticalStartTime et RadiopharmaceuticalStartDateTime).",
        far_apart: say!(injection, series; "l'injection ({injection}) n'est pas dans les 24 heures qui précèdent la série ({series})."),
        acquired_apart: "certaines images ont été faites avant l'heure de leur série, ou plus d'un jour après (AcquisitionTime et SeriesTime).",
        decay: say!(said, expected; "la décroissance corrigée par l'appareil (DecayFactor {said}) n'est pas celle de ses heures (AcquisitionTime et SeriesTime donnent {expected})."),
        philips_disagrees: "les facteurs privés de Philips, (7053,1000) et (7053,1009), ne mènent pas au même résultat que la dose, le poids et les heures.",
        slices_differ: "les images ne donnent pas toutes la même dose, le même poids ou les mêmes heures.",
        units: "les unités",
        rescale: "l'échelle des valeurs",
        weight: "le poids du patient",
        injection: "ce qui a été injecté",
        dose: "la dose",
        half_life: "la période radioactive",
        injection_time: "l'heure de l'injection",
        decay_correction: "le moment auquel la décroissance est corrigée",
        series_time: "le jour et l'heure de la série",
        acquisition_time: "l'heure des images",
        philips_factors: "les facteurs privés de Philips",
    },
    limits: Limits {
        not_a_device: "Ce n'est pas un dispositif médical",
        medical: "Ce n'est pas un dispositif médical ni un avis médical.",
        no_interpretation: "Il ne dit rien de votre santé\u{a0}: il vérifie seulement les fichiers.",
        completeness: "S'il manque une série entière, ou des images au début ou à la fin d'une série, on ne peut pas le savoir\u{a0}: il est impossible de confirmer que tout est là.",
        integrity: "Qu'une image s'ouvre ne garantit pas qu'elle soit intacte\u{a0}: DICOM ne contient aucune somme de contrôle. Je cherche des trous remplis de zéros, ce que laisse une copie interrompue ou un disque abîmé, mais je ne peux pas voir un trou dans une zone déjà noire, ni des données remplacées par d'autres.",
        privacy: "Les noms, les textes et les noms de fichier ne sont pas écrits.",
        privacy_free_text: "Les textes, les noms de fichier et les UID sont montrés tels qu'ils sont dans la copie\u{a0}: ils peuvent contenir le nom ou d'autres données du patient. Les champs du nom, du numéro et de la date de naissance ne sont pas écrits.",
        thumbnails: "Les miniatures peuvent contenir du texte incrusté dans l'image, comme le nom.",
    },
    page: PageTexts {
        title: "Vérification de votre copie",
        what_is_wrong: "Ce qui ne va pas",
        what_to_do: "Que faire",
        good_to_know: "Bon à savoir",
        how_to_see: "Comment voir les images",
        inside: "Ce qu'il y a dedans",
        what_a_series_is: "Chaque série est un groupe d'images prises à la suite. Dans un scanner ou une IRM, chaque image est une coupe\u{a0}: une fine tranche du corps.",
        no_preview: "Pas d'aperçu",
        best_for_3d: "La meilleure pour la 3D",
        and_more: say!(n; "… et {n} de plus."),
        with_problems: say!(n; " ({n} avec des problèmes)"),
        see_series: plural!(only "Voir la série", "Voir les {n} séries"),
        request_label: "Texte pour demander une autre copie",
        copy: "Copier la demande",
        copied: "Copié",
        copy_failed: "Impossible de copier\u{a0}: sélectionnez le texte et appuyez sur Ctrl+C.",
        technical: "Détails techniques",
        index_counts: say!(named, present; "le DICOMDIR en cite {named}, dont {present} présents"),
        missing: "Manquants (d'après le DICOMDIR)\u{a0}:",
        unlisted: "Présentes, mais absentes du DICOMDIR\u{a0}:",
        zip_not_opened: "Fichiers du ZIP non ouverts\u{a0}:",
        not_dicom: "Fichiers qui ne sont pas DICOM\u{a0}:",
        keep_private: "Ce rapport contient des images du patient. Conservez-le et partagez-le comme un document médical.",
    },
    inputs: Inputs {
        not_found: "Je ne trouve pas ce dossier ou ce fichier. Si c'est un disque, vérifiez qu'il est toujours inséré.",
        no_permission: "Le système ne me laisse pas lire ce dossier. Copiez-le sur le bureau et faites glisser la copie.",
        unreadable: "Je n'ai pas pu le lire. Si c'est un disque, nettoyez-le et réessayez, ou essayez sur un autre ordinateur.",
        other_archive: "Je ne peux pas lire ce type d'archive (.rar, .7z, .iso…). Décompressez-la (un .iso s'ouvre par un double-clic) et faites glisser le dossier.",
        shortcut: "C'est un raccourci. Faites glisser le vrai dossier.",
        link: "C'est un lien vers un autre dossier. Faites glisser le vrai dossier.",
        single_image: "C'est un seul fichier d'image. Faites glisser le dossier entier.",
        not_a_study: "Ce n'est pas un examen. Faites glisser le dossier, le disque ou le ZIP qu'on vous a remis.",
        not_really_zip: "Le fichier s'appelle .zip, mais ce n'en est pas un. Téléchargez-le de nouveau.",
        zip_incomplete: "Le ZIP est incomplet. Téléchargez-le de nouveau.",
        zip_damaged: "Le ZIP est endommagé. Téléchargez-le de nouveau.",
        zip_too_big: "Le ZIP est trop grand pour être lu tel quel. Décompressez-le et faites glisser le dossier.",
        zip_multi_part: "Le ZIP est divisé en plusieurs parties. Décompressez-le et faites glisser le dossier.",
        too_many_files: "Il y a trop de fichiers. Faites glisser seulement le dossier de l'examen.",
        cannot_save_report: "Je n'ai pas pu enregistrer le rapport. Vérifiez qu'il reste de la place sur le disque dur et que vous pouvez écrire dans ce dossier.",
        unfinished: say!(detail; "Je n'ai pas pu terminer la vérification. ({detail})"),
    },
    console: Console {
        looking: "Recherche des fichiers…",
        checking: say!(done, total, percent; "Vérification {done}/{total} ({percent})"),
        time_left: say!(seconds; ", encore {seconds} s"),
        preparing: "Préparation du rapport…",
        saved_in: "Rapport enregistré dans\u{a0}:",
        keep_private: "Il contient des images du patient\u{a0}: conservez-le et partagez-le comme un document médical.",
        cannot_open: "Je n'ai pas pu l'ouvrir\u{a0}: cherchez-le dans ce dossier et faites un double-clic dessus.",
        viewing: "Les images sont ouvertes dans le navigateur. Ne fermez pas cette fenêtre pendant que vous les regardez.",
        address: "Si vous ne les voyez pas, copiez cette adresse dans le navigateur de cet ordinateur\u{a0}:",
        intro: "Ce programme vérifie la copie d'un examen d'imagerie (scanner, IRM,
radiographie…) qu'on vous a remise sur un disque, dans un dossier ou en ZIP.

Comment l'utiliser\u{a0}:
  - Faites glisser le dossier, le disque ou le ZIP dans cette fenêtre et
    appuyez sur Entrée.
  - Ou, la prochaine fois, déposez-le sur l'icône du programme.

Il ne change rien dans la copie et n'envoie rien par Internet.",
        another: "Pour vérifier une autre copie, faites-la glisser ici et appuyez sur Entrée. Pour terminer, fermez la fenêtre.",
        nothing_received:
            "Rien n'est arrivé. Faites glisser le dossier, le disque ou le ZIP dans cette
fenêtre et appuyez sur Entrée. Pour terminer, appuyez encore sur Entrée.",
        goodbye: "C'est tout. Au revoir.",
        press_to_close: "Appuyez sur Entrée pour fermer cette fenêtre.",
        several_things: "Vous avez fait glisser plusieurs éléments. Un seul suffit\u{a0}: le dossier, le disque ou le ZIP.",
        copy_of: say!(n, total; "Copie {n} sur {total}"),
        results_of: say!(n; "Résultats des {n} copies, en commençant par le pire"),
        reports_folder: "rapports",
        report_file: "rapport",
    },
    cli: Cli {
        what_to_check: "Dites ce qu'il faut vérifier\u{a0}: trasluz doctor <dossier, disque ou ZIP>",
        true_or_false: say!(option; "L'option {option} n'accepte que «\u{a0}true\u{a0}» ou «\u{a0}false\u{a0}»."),
        not_understood: say!(text; "Je ne comprends pas «\u{a0}{text}\u{a0}». Si c'est un chemin avec des espaces, mettez-le entre guillemets."),
        needs_a_value: say!(option; "Il manque la valeur de l'option {option}."),
        languages: say!(codes; "L'option --lang n'accepte qu'une de ces langues\u{a0}: {codes}."),
        no_such_option: say!(option; "L'option {option} n'existe pas."),
        one_copy_only: say!(option; "L'option {option} ne vaut que pour une seule copie."),
        repeated: say!(option; "L'option {option} est répétée."),
        required: say!(option; "Il manque l'option {option}."),
        no_such_command: say!(command; "La commande «\u{a0}{command}\u{a0}» n'existe pas."),
        needs_a_folder: say!(command; "«\u{a0}{command}\u{a0}» a besoin d'un dossier, et d'un seul."),
        only_folders: say!(command; "«\u{a0}{command}\u{a0}» ne lit que des dossiers. Si c'est un ZIP, décompressez-le d'abord, ou vérifiez-le en entier avec «\u{a0}trasluz doctor\u{a0}»."),
        needs_a_file: say!(command; "«\u{a0}{command}\u{a0}» a besoin d'un fichier DICOM."),
        whole_number: say!(option, text; "{option} doit être un nombre entier, 0 ou plus, et non «\u{a0}{text}\u{a0}»."),
        positive_number: say!(option, text; "{option} doit être un nombre entier, 1 ou plus, et non «\u{a0}{text}\u{a0}»."),
        at_most: say!(option, limit; "{option} accepte au plus {limit}."),
        bad_voxel: say!(text; "--voxel doit être suivi de trois nombres entiers, x,y,z, et non de «\u{a0}{text}\u{a0}»."),
        bad_point: say!(text; "--point doit être suivi de trois nombres en mm, x,y,z, et non de «\u{a0}{text}\u{a0}»."),
        above_zero: say!(option, text; "{option} doit être un nombre supérieur à 0, comme 12.5, et non «\u{a0}{text}\u{a0}»."),
        one_middle: "Dites où est le centre de la sphère avec --voxel ou avec --point, l'un des deux.",
        one_threshold: "Donnez --percent ou --suv, mais pas les deux. Sans aucun, toute la sphère est comptée.",
        pet_only: "Aucun volume ne peut être mesuré dans cette série\u{a0}: il faut une TEP avec SUV, dont les coupes soient toutes à la même distance et tiennent en mémoire.",
        pet_other_slices: "Aucun volume n'est mesuré\u{a0}: les coupes de cette série ne sont pas les mêmes si l'on compte les dossiers qui sont à l'intérieur. Mettez la série dans un dossier à elle.",
        pet_unreadable: "Aucun volume n'est mesuré\u{a0}: une coupe n'a pas pu être relue, ou n'est pas celle qui a été vérifiée.",
        pet_outside: "Il n'y a pas de nombre\u{a0}: une partie de la sphère sort des images. Demandez-en une plus petite, ou à un autre endroit.",
        pet_missing: "Il n'y a pas de nombre\u{a0}: il manque une coupe dans la sphère.",
        pet_too_many: "Il n'y a pas de nombre\u{a0}: la sphère a trop de voxels. Demandez-en une plus petite.",
        pet_empty: "Il n'y a rien à compter\u{a0}: aucun voxel n'a son centre dans la sphère, ou rien n'y fixe.",
        pet_below: say!(suv; "Il n'y a rien à compter\u{a0}: rien dans la sphère n'atteint SUV {suv}."),
        bad_plane: say!(text; "--plane doit être axial, coronal ou sagittal, et non «\u{a0}{text}\u{a0}»."),
        bad_window: say!(text; "--window doit être un centre et une largeur supérieure à 0, comme 40,400, et non «\u{a0}{text}\u{a0}»."),
        one_of: say!(option, words, text; "{option} doit être {words}, et non «\u{a0}{text}\u{a0}»."),
        no_color_mip: "Il n'y a pas de MIP d'une série en couleur\u{a0}: seulement d'images en niveaux de gris.",
        nifti_all_or_one: "Donnez --series pour une seule ou --all pour toutes celles du dossier, mais pas les deux.",
        nifti_all_done: say!(saved, refused; "Séries enregistrées\u{a0}: {saved}. Non enregistrées\u{a0}: {refused}. Le JSON dit pourquoi."),
        nifti_earlier: say!(count; "Fichiers qui étaient déjà dans le dossier et ne datent pas de cette fois\u{a0}: {count}. Ils peuvent être d'une autre personne. Le JSON les énumère dans earlier_files."),
        nifti_name: "Le nom donné à --out doit finir par .nii ou, pour un fichier compressé, par .nii.gz.",
        nifti_there: say!(path; "{path} existe déjà et n'a pas été modifié. Donnez un autre nom à --out ou, pour le remplacer, ajoutez --force."),
        nifti_no_volume: "Impossible d'enregistrer en NIfTI\u{a0}: il faut au moins deux coupes, en niveaux de gris, qui disent où elles sont dans le patient.",
        nifti_uneven: "Impossible d'enregistrer en NIfTI\u{a0}: il manque une coupe, ou elles ne sont pas à distances égales. Ce fichier n'a aucun moyen de le dire, et rien n'est inventé pour le remplir.",
        nifti_too_large: "Impossible d'enregistrer en NIfTI, car ce serait trop grand. Ce format accepte au plus 32767 pixels ou coupes par côté.",
        nifti_tilted: say!(degrees; "Le NIfTI n'est pas encore enregistré\u{a0}: le scanner était incliné de {degrees}°, et les coupes ne montent pas droit. Un tel fichier ne s'ouvre pas dans ITK, et d'autres programmes le montrent penché. Dites ce que vous préférez\u{a0}: avec --tilt resample, chaque coupe est déplacée dans son plan pour se poser sur les autres, avec ses valeurs interpolées\u{a0}; avec --tilt matrix, les voxels restent tels quels et seule la matrice du fichier le dit."),
        nifti_no_philips_scale: "Impossible d'enregistrer avec l'échelle de Philips\u{a0}: une coupe ne l'a pas, dans (2005,100E) et (2005,100D), ou elle ne concorde pas avec l'échelle de la norme. Sans --scale philips, c'est cette dernière qui est utilisée.",
        outside: say!(point, size; "Le point {point} est hors de la série, dont la taille est {size}."),
        no_such_slice: say!(index, last; "Il n'y a pas de coupe {index}\u{a0}: elles vont de 0 à {last}."),
        series_not_found: say!(series; "Je ne trouve pas la série {series} dans ce dossier. «\u{a0}trasluz series\u{a0}» donne la liste."),
        series_skipped: say!(series, reason; "La série {series} n'est pas utilisable. Détail technique, en anglais\u{a0}: {reason}"),
        series_of_several: say!(series; "La série {series} contient des images de plus d'une personne, et elles ne sont pas réunies en un volume. Mettez les fichiers de chaque personne dans un dossier à part et n'utilisez qu'un seul de ces dossiers."),
        series_split: say!(series, parts; "La série {series} est divisée en plusieurs. Choisissez-en une\u{a0}: {parts}"),
        series_unreadable: say!(series, file; "La série {series} serait incomplète\u{a0}: son fichier {file} est illisible."),
        files_changed: "Les fichiers ne sont pas ceux d'il y a un instant\u{a0}: ils ont été modifiés entre-temps, ou il y a un autre disque. Ils peuvent être d'une autre personne\u{a0}: rien n'en a été fait. Réessayez sans rien changer.",
        cannot_write: say!(path; "Je n'ai pas pu écrire {path}. Vérifiez que le dossier existe et que vous pouvez y écrire."),
        technical: say!(detail; "Cela n'a pas pu être fait. Détail technique, en anglais\u{a0}: {detail}"),
        warning: "remarque",
        covered: say!(count; "Valeurs masquées, car elles peuvent dire qui est le patient ou ne sont pas connues\u{a0}: {count}. Avec --show-free-text, elles s'affichent."),
    },
    help: Help {
        usage: "Utilisation",
        copy: "dossier, disque ou ZIP",
        folder: "dossier",
        open: "Vérifie la copie d'un examen et ouvre ses images et le rapport.",
        doctor: "La même vérification, en choisissant où elle est enregistrée.",
        batch: "Plusieurs copies à la fois\u{a0}: une ligne de JSON pour chacune, et un tableau avec leur emplacement et ce qui a été trouvé. Le code de sortie est le pire, dans cet ordre\u{a0}: 3, 1, 2, 5, 4, 6, 0. À la fin, il est dit combien il y en a de chacun.",
        series: "Donne la liste des séries du dossier, en JSON. Le code de sortie est 5 s'il n'y en a aucune d'utilisable.",
        slice: "Enregistre une coupe comme image PNG.",
        mip: "Enregistre une projection d'intensité maximale comme image PNG.",
        probe: "Donne la valeur et la position d'un point, en JSON.",
        pet_volume: "Mesure une sphère d'une TEP avec SUV comme la visionneuse et avec les mêmes nombres, en JSON\u{a0}: volume, SUVmax et où il est, SUVmean, SUVpeak et TLG. Toute la sphère, ou ce qui atteint une part de son SUVmax (--percent 41) ou un SUV (--suv 2.5). Ne vous en servez pas pour décider d'un traitement.",
        file: "fichier",
        nifti: "Enregistre une série dans un fichier NIfTI, compressé si son nom finit par .nii.gz, avec ses valeurs et sa place dans le patient. Si le scanner était incliné, --tilt dit quoi faire\u{a0}; --scale philips donne les valeurs du fabricant dans une IRM de Philips. Un fichier qui existe déjà n'est remplacé qu'avec --force.",
        nifti_all: "Enregistre dans un autre dossier toutes les séries qui peuvent être un fichier NIfTI, avec le numéro que leur donne doctor et rien du patient dans les noms. Le JSON dit lesquelles ont été enregistrées et pourquoi pas les autres. Le code de sortie est 1 si un fichier existait déjà ou n'a pas pu être écrit, 5 si aucune n'a été enregistrée et 6 s'il manque une série de coupes.",
        tags: "Liste les éléments d'un fichier DICOM. Ce qui peut dire qui est le patient est masqué\u{a0}: avec --show-free-text, tout est montré, les noms aussi.",
        mcp: "Sert le dossier à des assistants d'IA par MCP, en anglais.",
        lang: "Langue des messages. Sans elle, celle du système.",
        exit_codes: "Code de sortie de «\u{a0}doctor\u{a0}»",
        not_done: "La vérification n'a pas pu être faite",
        no_volume: "Utilisable pour regarder, mais certaines coupes ne forment pas un volume entier et les autres commandes ne les acceptent pas («\u{a0}volume_code\u{a0}» de chaque série)",
    },
};
