//! German. Not yet reviewed by a native speaker.

use super::catalog::*;

mod viewer;

pub(super) static CATALOG: Catalog = Catalog {
    tagline: "Trasluz: prüfen Sie Ihre medizinischen Bilder",
    numbers: Numbers {
        zero_is_singular: false,
        group_from: 1000,
        group: '.',
        decimal: ",",
        percent: "\u{a0}%",
    },
    words: Words {
        images: plural!("{n} Bild", "{n} Bilder"),
        images_of: plural!(total; "{n} von {total} Bildern", "{n} von {total} Bildern"),
        series: plural!("{n} Serie", "{n} Serien"),
        more_series: plural!("{n} weitere Serie", "{n} weitere Serien"),
        studies: plural!("{n} Untersuchung", "{n} Untersuchungen"),
        files: plural!("{n} Datei", "{n} Dateien"),
        and: |_| "und",
        or: |_| "oder",
        labelled: say!(label, text; "{label}: {text}"),
        other_series: "weitere",
        other_numbers: "weitere",
        file: say!(n; "Datei {n}"),
        missing_file: say!(n; "fehlende Datei {n}"),
        unlisted_image: say!(n; "nicht verzeichnetes Bild {n}"),
        study: say!(n; "Untersuchung {n}"),
        patient: say!(n; "Patient {n}"),
        patient_inside: say!(n; "Patient {n}"),
        maybe_same_patient: say!(n, other; "Patient {n} (vielleicht dieselbe Person wie Patient {other})"),
        maybe_another: say!(n; "Patient {n} (vielleicht dieselbe Person wie ein anderer)"),
        patient_not_stated: "Patient nicht angegeben",
        several_patients: "Bilder von mehr als einem Patienten",
        series_number: say!(n; "Serie {n}"),
        numbers: say!(list; "Nr. {list}"),
        unknown: "unbekannt",
        folder: "Ordner",
        zip: "ZIP",
        undetermined: "nicht feststellbar",
    },
    status: StatusTexts {
        ok: "Vollständig, soweit es sich prüfen lässt",
        notice: "Verwendbar, mit Hinweisen",
        problem: "Verwendbar, mit Problemen",
        unusable: "Nicht verwendbar",
        unchecked: "Konnte nicht geprüft werden",
        no_studies: "Hier sind keine Untersuchungen",
    },
    roles: Roles {
        volume: "3D-Volumen",
        localizer: "Übersichtsaufnahme",
        derived: "Abgeleitete Serie",
        single: "Einzelbild",
        color: "Farbserie",
        loose: "Einzelne Bilder",
        unordered: "Bilder ohne 3D-Reihenfolge",
        blank: "Leer",
        unusable: "Lässt sich nicht öffnen",
    },
    not_for_3d: NotFor3d {
        localizer: "Das ist die Übersichtsaufnahme, mit der die Untersuchung geplant wird; sie eignet sich nicht für 3D.",
        derived: "Sie wurde aus einer anderen Serie berechnet; für 3D ist das Original besser, falls es dabei ist.",
        single: "Das ist ein einzelnes Bild; es eignet sich nicht für 3D.",
        color: "Das sind Farbbilder; man sieht sie einzeln an, nicht in 3D.",
        loose: "Man sieht sie einzeln an. Trasluz findet ihre Lage im Körper nicht und kann sie deshalb nicht in 3D verwenden.",
        unordered: "Die Dateien sind lesbar, bilden aber keine geordnete Serie; so eignet sie sich nicht für 3D.",
        blank: "Sie ist leer und eignet sich deshalb nicht für 3D.",
        unusable: "Sie lässt sich nicht in 3D verwenden.",
        clips: plural!(
            "Hier ist {n} Video: Man spielt es ab, in 3D sieht man es nicht.",
            "Hier sind {n} Videos: Man spielt sie ab, in 3D sieht man sie nicht."
        ),
    },
    modalities: Modalities {
        ct: "CT",
        mr: "MRT",
        ultrasound: "Ultraschall",
        pet: "PET",
        nuclear: "Szintigrafie",
        xray: "Röntgenbild",
        mammogram: "Mammografie",
        fluoroscopy: "Durchleuchtung",
        capture: "Sekundäraufnahme",
        other: "Medizinisches Bild",
    },
    body: BodyParts {
        scan_of: say!(scan, part; "{scan} – {part}"),
        abdomen: "Bauch",
        abdomen_pelvis: "Bauch und Becken",
        ankle: "Sprunggelenk",
        arm: "Arm",
        bladder: "Harnblase",
        brain: "Gehirn",
        breast: "Brust",
        chest: "Brustkorb",
        cervical_spine: "Halswirbelsäule",
        elbow: "Ellenbogen",
        femur: "Oberschenkelknochen",
        foot: "Fuß",
        hand: "Hand",
        head: "Kopf",
        head_neck: "Kopf und Hals",
        heart: "Herz",
        hip: "Hüfte",
        kidney: "Niere",
        knee: "Knie",
        liver: "Leber",
        lumbar_spine: "Lendenwirbelsäule",
        lung: "Lunge",
        neck: "Hals",
        pelvis: "Becken",
        prostate: "Prostata",
        sacrum: "Kreuzbein",
        shoulder: "Schulter",
        spine: "Wirbelsäule",
        thoracic_spine: "Brustwirbelsäule",
        thyroid: "Schilddrüse",
        ureter: "Harnleiter",
        urethra: "Harnröhre",
        uterus: "Gebärmutter",
        wrist: "Handgelenk",
    },
    compressions: Compressions {
        encapsulated: "unkomprimiert, gekapselt",
        rle: "RLE verlustfrei",
        jpeg_baseline: "JPEG Baseline",
        jpeg_extended: "JPEG erweitert sequenziell",
        jpeg_lossless: "JPEG verlustfrei",
        jpeg_lossless_14: "JPEG verlustfrei, Prozess 14",
        jpeg_lossless_sv1: "JPEG verlustfrei SV1",
        jpeg_ls_lossless: "JPEG-LS verlustfrei",
        jpeg_ls_near: "JPEG-LS nahezu verlustfrei",
        j2k_lossless: "JPEG 2000 verlustfrei",
        j2k_part_2: "JPEG 2000 Teil 2",
        jpip: "JPIP mit Verweis",
        jpip_deflate: "JPIP mit Verweis und DEFLATE",
        mpeg2_main: "MPEG2 Hauptprofil / Hauptstufe",
        mpeg2_high: "MPEG2 Hauptprofil / hohe Stufe",
        h264_high: "MPEG-4 AVC/H.264 hohes Profil / Stufe 4.1",
        h264_bd: "MPEG-4 AVC/H.264 hohes Profil, BD-kompatibel / Stufe 4.1",
        h264_2d: "MPEG-4 AVC/H.264 hohes Profil / Stufe 4.2 für 2D-Video",
        h264_3d: "MPEG-4 AVC/H.264 hohes Profil / Stufe 4.2 für 3D-Video",
        h264_stereo: "MPEG-4 AVC/H.264 hohes Stereoprofil / Stufe 4.2",
        hevc_main: "HEVC/H.265 Hauptprofil / Stufe 5.1",
        hevc_main_10: "HEVC/H.265 Hauptprofil 10 Bit / Stufe 5.1",
        htj2k_lossless: "JPEG 2000 mit hohem Durchsatz, verlustfrei",
        htj2k_rpcl: "JPEG 2000 mit hohem Durchsatz und RPCL",
        htj2k: "JPEG 2000 mit hohem Durchsatz",
    },
    files: Files {
        autorun: "Autostart-Datei",
        viewer: "Programm oder Bildbetrachter",
        pdf: "PDF-Dokument",
        jpeg: "JPEG-Bild",
        text: "Textdokument",
        archive: "ZIP-Datei",
        system: "Systemdatei",
        other: "andere Datei",
        empty: "leere Datei",
        truncated: "abgeschnittene Datei",
        zeroed: "mit Nullen gefüllte Datei",
        unrecognized: "nicht erkannte Datei",
        is_empty: "Sie ist leer; es sollte ein Bild sein.",
        is_cut: "Sie ist abgeschnitten; es sollte ein Bild sein.",
        is_zeroed: "Sie enthält nur Nullen; es sollte ein Bild sein.",
        is_unrecognized: "Ihr Inhalt ist nicht erkennbar; es sollte ein Bild sein.",
        is_archive: "Das ist ein ZIP innerhalb der Kopie; sein Inhalt wurde nicht geprüft.",
        is_normal: "Es ist normal, dass sie da ist; sie ist kein medizinisches Bild.",
        image_truncated: "Sie ist abgeschnitten.",
        image_corrupt: "Sie ist beschädigt.",
        no_image_inside: "Sie ist als Bild gekennzeichnet, enthält aber keines.",
        image_unreadable: "Sie ist nicht lesbar.",
        image_compression: "Trasluz kann ihre Komprimierung nicht lesen.",
        image_unsupported: "Trasluz kann diese Art von Bild nicht lesen.",
        image_too_large: "Sie ist zu groß für Trasluz.",
        not_an_image: "Sie enthält kein Bild.",
        of_another_patient: "Sie gehört zu einem anderen Patienten als die Bilder.",
        maybe_of_another: "Sie gehört vielleicht zu einem anderen Patienten als die Bilder.",
        lost_a_part: "Sie lässt sich öffnen, hat aber anscheinend einen Teil verloren.",
        some_images_corrupt: "Ein Teil ihrer Bilder ist beschädigt.",
    },
    opens: Opens {
        none: "Kein Bild lässt sich öffnen.",
        the_only_one: "Das Bild lässt sich öffnen.",
        all: say!(total; "Alle {total} Bilder lassen sich öffnen."),
        some: plural!(total; "{n} von {total} Bildern lässt sich öffnen.", "{n} von {total} Bildern lassen sich öffnen."),
    },
    verdict: Verdict {
        of_the_study: "der Untersuchung",
        of_the_studies: say!(n; "der {n} Untersuchungen"),
        the_only_one: say!(of; "Das einzige Bild {of} lässt sich öffnen"),
        all: say!(total, of; "Alle {total} Bilder {of} lassen sich öffnen"),
        some: plural!(total, of; "{n} von {total} Bildern {of} lässt sich öffnen", "{n} von {total} Bildern {of} lassen sich öffnen"),
        no_problems: say!(opens; "Ich habe keine Probleme gefunden. {opens}."),
        but_lost: plural!(
            ", aber {n} hat anscheinend einen Teil verloren",
            ", aber {n} haben anscheinend einen Teil verloren"
        ),
        but_some_3d: "; manche Serien können in 3D fehlerhaft werden",
        but_3d: "; das 3D-Modell kann fehlerhaft werden",
        but_blank: plural!(unnumbered ", ist aber leer", ", sind aber leer"),
        nothing_opens: "Kein Bild der Untersuchung lässt sich öffnen.",
        unchecked: "Trasluz konnte die Bilder nicht öffnen, aber die Kopie ist vielleicht in Ordnung.",
        no_images: "Diese Kopie enthält keine Bilder, die zu prüfen wären.",
    },
    findings: Findings {
        truncated: plural!(
            "{n} Bild ist abgeschnitten: Die Datei ist unvollständig.",
            "{n} Bilder sind abgeschnitten: Die Dateien sind unvollständig."
        ),
        corrupt: plural!(
            "{n} Bild ist beschädigt und lässt sich nicht öffnen.",
            "{n} Bilder sind beschädigt und lassen sich nicht öffnen."
        ),
        no_image_inside: plural!(
            "{n} Datei ist als Bild gekennzeichnet, enthält aber keines.",
            "{n} Dateien sind als Bilder gekennzeichnet, enthalten aber keine."
        ),
        unknown_series: plural!(unnumbered
            "Die zugehörige Serie ist nicht bekannt.",
            "Die zugehörigen Serien sind nicht bekannt."
        ),
        unreadable: plural!(
            "{n} Datei lässt sich nicht vom Datenträger lesen.",
            "{n} Dateien lassen sich nicht vom Datenträger lesen."
        ),
        too_large: plural!(
            "{n} Datei ist zu groß, um von Trasluz geprüft zu werden; sie ist vielleicht in Ordnung.",
            "{n} Dateien sind zu groß, um von Trasluz geprüft zu werden; sie sind vielleicht in Ordnung."
        ),
        unsupported: plural!(
            "{n} Bild hat ein Format, das Trasluz nicht lesen kann; es ist vielleicht in Ordnung.",
            "{n} Bilder haben ein Format, das Trasluz nicht lesen kann; sie sind vielleicht in Ordnung."
        ),
        compression: plural!(name;
            "{n} Bild hat eine Komprimierung, die Trasluz nicht lesen kann ({name}); es ist vielleicht in Ordnung.",
            "{n} Bilder haben eine Komprimierung, die Trasluz nicht lesen kann ({name}); sie sind vielleicht in Ordnung."
        ),
        corrupt_frames: plural!(
            "{n} Bild ist beschädigt und lässt sich nicht öffnen; die anderen in seiner Datei lassen sich öffnen.",
            "{n} Bilder sind beschädigt und lassen sich nicht öffnen; die anderen in ihren Dateien lassen sich öffnen."
        ),
        lost_data: plural!(
            "{n} Bild lässt sich öffnen, hat aber anscheinend einen Teil verloren: In seinen Daten ist eine Lücke.",
            "{n} Bilder lassen sich öffnen, haben aber anscheinend einen Teil verloren: In ihren Daten sind Lücken."
        ),
        nonstandard: plural!(what;
            "{n} Bild entspricht nicht der DICOM-Norm ({what}); hier lässt es sich öffnen, aber andere Programme können es ablehnen.",
            "{n} Bilder entsprechen nicht der DICOM-Norm ({what}); hier lassen sie sich öffnen, aber andere Programme können sie ablehnen."
        ),
        no_file_header: "ohne Dateikopf",
        implicit_unsaid: "Daten anders geschrieben, als der Dateikopf angibt",
        no_modality: "ohne Art der Untersuchung",
        no_series: "ohne Angabe der Serie",
        wrong_high_bit: "falsch beschriebene Bits",
        zero_spacing: "Maßstab null",
        extra_bytes: "überzählige Daten",
        blank_all: plural!(only
            "Das Bild ist leer: ein einziger Farbton.",
            "Alle Bilder ({n}) sind leer: ein einziger Farbton."
        ),
        blank_ends: plural!(
            "{n} Bild am Ende ist leer; das ist meist normal.",
            "{n} Bilder an den Enden sind leer; das ist meist normal."
        ),
        blank_between: plural!(
            "{n} Bild ist leer (ein einziger Farbton), obwohl es zwischen anderen liegt, die es nicht sind.",
            "{n} Bilder sind leer (ein einziger Farbton), obwohl sie zwischen anderen liegen, die es nicht sind."
        ),
        blank_some: plural!(
            "{n} Bild ist leer: ein einziger Farbton.",
            "{n} Bilder sind leer: ein einziger Farbton."
        ),
        missing_slices: plural!(mm;
            "{n} Schicht fehlt mitten in der Serie (es gibt eine alle {mm} mm).",
            "{n} Schichten fehlen mitten in der Serie (es gibt eine alle {mm} mm)."
        ),
        irregular_spacing: "Die Abstände zwischen den Schichten sind ungleich; vielleicht fehlen Bilder.",
        lossy: "Die Bilder wurden mit einer Komprimierung gespeichert, bei der Details verloren gehen; zum Messen oder für 3D ist die Originalfassung besser.",
        lossy_color: "Die Bilder wurden mit einer Komprimierung gespeichert, bei der einige Details verloren gehen; das ist bei Farbbildern üblich.",
        gantry_tilt: "Der Scanner war geneigt; manche 3D-Programme verzerren solche Serien, wenn sie das nicht ausgleichen.",
        duplicates: plural!(
            "{n} Bild ist doppelt vorhanden, völlig gleich; das stört nicht.",
            "{n} Bilder sind doppelt vorhanden, völlig gleich; das stört nicht."
        ),
        no_geometry: plural!(
            "Bei {n} Bild findet Trasluz die Lage im Körper nicht; man kann es ansehen, aber nicht in 3D verwenden.",
            "Bei {n} Bildern findet Trasluz die Lage im Körper nicht; man kann sie ansehen, aber nicht in 3D verwenden."
        ),
        no_rescale: plural!(
            "{n} CT-Bild sagt nicht, wie seine Werte in Hounsfield-Einheiten umzurechnen sind; darin gemessene Dichten können falsch sein.",
            "{n} CT-Bilder sagen nicht, wie ihre Werte in Hounsfield-Einheiten umzurechnen sind; darin gemessene Dichten können falsch sein."
        ),
        uneven_rescale: plural!(
            "{n} Bild hat eine andere Werteskala als der Rest der Serie; seine Dichten können falsch sein.",
            "{n} Bilder haben eine andere Werteskala als der Rest der Serie; ihre Dichten können falsch sein."
        ),
        several_references: "Die Bilder der Serie nennen verschiedene Bezugspunkte; vielleicht liegen sie nicht genau übereinander.",
        several_people: "Die Bilder sind von mehr als einer Person.",
        same_position: "Mehrere verschiedene Bilder liegen an derselben Stelle.",
        several_sizes: "Die Bilder sind verschieden groß.",
        several_directions: "Die Bilder wurden in verschiedenen Richtungen aufgenommen.",
        several_modalities: "Die Bilder stammen von verschiedenen Arten von Untersuchungen.",
        several_scales: "Die Bilder haben verschiedene Maßstäbe (Millimeter pro Pixel).",
        too_large_for_3d: "Die Serie ist zu groß, um sie hier in 3D zusammenzusetzen.",
        odd_positions: "Die Lagen der Bilder passen nicht zusammen.",
        impossible_direction: "Laut den Bildern stehen ihre Zeilen und Spalten nicht im rechten Winkel (90°), was nicht sein kann.",
        no_volume: "Sie lassen sich nicht zu einem Volumen zusammensetzen.",
        zero_slope: plural!(
            "{n} Bild hat eine Werteskala von null (RescaleSlope): Alle seine Werte sind dieselbe Zahl.",
            "{n} Bilder haben eine Werteskala von null (RescaleSlope): Alle Werte jedes dieser Bilder sind dieselbe Zahl."
        ),
        missing_numbers: plural!(list;
            "Nach der Nummerierung fehlt vielleicht {n} Bild (Nummer {list}), oder das Krankenhaus hat es aussortiert.",
            "Nach der Nummerierung fehlen vielleicht {n} Bilder (Nummern {list}), oder das Krankenhaus hat sie aussortiert."
        ),
        numbered_in_steps: say!(step; "Die Bilder sind in Schritten von {step} nummeriert: Vielleicht fehlen die dazwischen, oder das Gerät hat sie so nummeriert."),
        numbered_in_steps_contiguous: say!(step; "Die Bilder sind in Schritten von {step} nummeriert, aber zwischen den Schichten ist keine Lücke; das ist meist normal."),
        across_studies: "Diese Serie ist auf zwei Untersuchungen verteilt; manche Programme zeigen sie in Stücken an.",
        identity_unclear: say!(fields; "Die Patientendaten sind nicht bei allen Bildern gleich ({fields}). Vielleicht ist es dieselbe Person, auf zwei Arten geschrieben, oder es sind zwei Personen; prüfen Sie das."),
        identity_unknown: "Einige Bilder sagen zu wenig über den Patienten, um zu wissen, ob alle von derselben Person sind; prüfen Sie das.",
        several_patients: say!(fields; "Es gibt Bilder von mehr als einem Patienten (verschieden: {fields})."),
        objects_of_another: plural!(fields;
            "{n} Datei, die kein Bild ist (ein Bericht oder Markierungen), gehört zu einem anderen Patienten als die Bilder (verschieden: {fields}).",
            "{n} Dateien, die keine Bilder sind (Berichte oder Markierungen), gehören zu einem anderen Patienten als die Bilder (verschieden: {fields})."
        ),
        objects_unclear: plural!(fields;
            "Die Patientendaten sind bei {n} Datei, die kein Bild ist (ein Bericht oder Markierungen), anders als bei den Bildern ({fields}). Vielleicht ist es dieselbe Person, auf zwei Arten geschrieben, oder es sind zwei Personen; prüfen Sie das.",
            "Die Patientendaten sind bei {n} Dateien, die keine Bilder sind (Berichte oder Markierungen), anders als bei den Bildern ({fields}). Vielleicht ist es dieselbe Person, auf zwei Arten geschrieben, oder es sind zwei Personen; prüfen Sie das."
        ),
        objects_unknown: plural!(
            "Über den Patienten steht zu wenig da, um zu wissen, ob {n} Datei, die kein Bild ist (ein Bericht oder Markierungen), zu derselben Person gehört wie die Bilder; prüfen Sie das.",
            "Über den Patienten steht zu wenig da, um zu wissen, ob {n} Dateien, die keine Bilder sind (Berichte oder Markierungen), zu derselben Person gehören wie die Bilder; prüfen Sie das."
        ),
        patient_name: "Name",
        patient_id: "Patientennummer",
        birth_date: "Geburtsdatum",
        accession_number: "Auftragsnummer",
    },
    copy: CopyFindings {
        damaged_files: plural!(
            "{n} Datei, die ein Bild sein sollte, ist leer, abgeschnitten oder beschädigt.",
            "{n} Dateien, die Bilder sein sollten, sind leer, abgeschnitten oder beschädigt."
        ),
        nested_zip: plural!(only
            "In der Kopie ist ein ZIP mit weiteren Bildern, die nicht geprüft wurden. Ziehen Sie dieses ZIP hierher, um sie zu prüfen.",
            "In der Kopie sind {n} ZIP-Dateien mit weiteren Bildern, die nicht geprüft wurden. Ziehen Sie sie einzeln hierher, um sie zu prüfen."
        ),
        other_objects: plural!(
            "Es gibt {n} DICOM-Datei, die kein Bild ist (ein Bericht oder Markierungen); das ist normal.",
            "Es gibt {n} DICOM-Dateien, die keine Bilder sind (Berichte oder Markierungen); das ist normal."
        ),
        damaged_objects: plural!(
            "{n} DICOM-Datei, die kein Bild ist (ein Bericht oder Markierungen), ist beschädigt.",
            "{n} DICOM-Dateien, die keine Bilder sind (Berichte oder Markierungen), sind beschädigt."
        ),
        no_images: "Es gibt Dateien einer Untersuchung, aber kein Bild: nur Befunde, Markierungen, Pläne oder Dosen, die Trasluz nicht prüft.",
        index_corrupt: plural!(only
            "Das Verzeichnis der CD (DICOMDIR) ist beschädigt; manche Bildbetrachter öffnen die CD dann nicht.",
            "{n} Verzeichnisse der CD (DICOMDIR) sind beschädigt; manche Bildbetrachter öffnen die CD dann nicht."
        ),
        index_missing: plural!(
            "{n} Datei fehlt, die im Verzeichnis der CD (DICOMDIR) steht.",
            "{n} Dateien fehlen, die im Verzeichnis der CD (DICOMDIR) stehen."
        ),
        index_unlisted: plural!(
            "{n} Bild ist in der Kopie, steht aber nicht im Verzeichnis der CD (DICOMDIR); manche Bildbetrachter zeigen es nicht an.",
            "{n} Bilder sind in der Kopie, stehen aber nicht im Verzeichnis der CD (DICOMDIR); manche Bildbetrachter zeigen sie nicht an."
        ),
        index_outside: plural!(
            "Das Verzeichnis der CD (DICOMDIR) nennt {n} Datei außerhalb der CD; sie wurde nicht geöffnet.",
            "Das Verzeichnis der CD (DICOMDIR) nennt {n} Dateien außerhalb der CD; sie wurden nicht geöffnet."
        ),
        links: plural!(
            "Es gibt {n} Verknüpfung zu einem anderen Ordner; ihr wurde nicht gefolgt.",
            "Es gibt {n} Verknüpfungen zu anderen Ordnern; ihnen wurde nicht gefolgt."
        ),
        unreadable: plural!(
            "{n} Ordner oder Datei ist nicht lesbar.",
            "{n} Ordner oder Dateien sind nicht lesbar."
        ),
        zip_count: "Das ZIP gibt eine andere Zahl von Dateien an, als es enthält. Vielleicht ist es unvollständig; laden Sie es noch einmal herunter.",
        zip_password: plural!(
            "{n} Datei im ZIP hat ein Passwort. Entpacken Sie das ZIP damit und ziehen Sie den Ordner hierher.",
            "{n} Dateien im ZIP haben ein Passwort. Entpacken Sie das ZIP damit und ziehen Sie den Ordner hierher."
        ),
        zip_corrupt: plural!(
            "{n} Datei im ZIP ist beschädigt. Laden Sie das ZIP noch einmal herunter.",
            "{n} Dateien im ZIP sind beschädigt. Laden Sie das ZIP noch einmal herunter."
        ),
        zip_too_large: plural!(
            "{n} Datei im ZIP ist zu groß, um sie zu prüfen.",
            "{n} Dateien im ZIP sind zu groß, um sie zu prüfen."
        ),
        zip_outside: plural!(
            "{n} Datei im ZIP verweist aus ihrem Ordner hinaus; sie wurde nicht geöffnet.",
            "{n} Dateien im ZIP verweisen aus ihrem Ordner hinaus; sie wurden nicht geöffnet."
        ),
        zip_compression: say!(method; "Das ZIP hat eine Komprimierung, die Trasluz nicht lesen kann ({method}). Entpacken Sie es und ziehen Sie den Ordner hierher."),
    },
    general: General {
        missing_slices: "mitten in der Serie fehlen Schichten.",
        nonstandard: "sie entsprechen nicht der DICOM-Norm; hier lassen sie sich öffnen, aber andere Programme können sie ablehnen.",
        missing_numbers: "nach der Nummerierung fehlen vielleicht Bilder.",
        irregular_spacing: "die Abstände zwischen den Schichten sind ungleich.",
        truncated: "es gibt abgeschnittene Bilder.",
        corrupt: "es gibt beschädigte Bilder.",
        no_image_inside: "es gibt Dateien, die als Bilder gekennzeichnet sind, aber keine enthalten.",
        corrupt_frames: "es gibt beschädigte Bilder; die anderen in ihren Dateien lassen sich öffnen.",
        unreadable: "es gibt Dateien, die nicht lesbar sind.",
        lost_data: "es gibt Bilder, die anscheinend einen Teil verloren haben.",
        blank: "es gibt leere Bilder.",
        no_geometry: "Trasluz findet die Lage der Bilder im Körper nicht; es kann sie nicht in 3D verwenden.",
        lossy: "sie wurden mit einer Komprimierung gespeichert, bei der Details verloren gehen.",
        unsupported: "sie haben ein Format, das Trasluz nicht lesen kann; sie sind vielleicht in Ordnung.",
        unordered: "die Dateien sind lesbar, bilden aber keine geordnete Serie.",
        no_rescale: "CT-Bilder sagen nicht, wie ihre Werte in Hounsfield-Einheiten umzurechnen sind.",
        uneven_rescale: "einige Bilder haben eine andere Werteskala als der Rest ihrer Serie.",
        objects_of_another: "es gibt Berichte oder Markierungen eines anderen Patienten.",
        objects_unclear: "es gibt Berichte oder Markierungen, die vielleicht zu einem anderen Patienten gehören.",
        other: "sie haben denselben Hinweis; sehen Sie bei jeder Serie nach.",
    },
    impact: Impact {
        missing_slices: plural!("{n} Schicht fehlt", "{n} Schichten fehlen"),
        irregular_spacing: "die Abstände zwischen den Schichten sind ungleich",
        lost_data: plural!(
            "{n} Bild hat einen Teil verloren",
            "{n} Bilder haben einen Teil verloren"
        ),
        blank: plural!("{n} Bild ist leer", "{n} Bilder sind leer"),
        not_open: plural!(
            "{n} Bild lässt sich nicht öffnen",
            "{n} Bilder lassen sich nicht öffnen"
        ),
        affected: say!(reasons; "Für die Zahnarztpraxis oder die Technik: {reasons}; das 3D-Modell kann fehlerhaft werden."),
        coarse: say!(mm; "Sie lässt sich in 3D verwenden, aber mit wenig Details: Es gibt eine Schicht alle {mm} mm."),
        good: "Eignet sich für die Arbeit in 3D.",
    },
    study: StudyTexts {
        fine: "Ich habe in dieser Untersuchung keine Probleme gefunden.",
        nothing_opens: "Kein Bild dieser Untersuchung lässt sich öffnen.",
        blank: plural!(unnumbered
            "Das einzige Bild dieser Untersuchung, das sich öffnen lässt, ist leer.",
            "Die Bilder dieser Untersuchung, die sich öffnen lassen, sind leer."
        ),
        see_notes: "Sie ist verwendbar; beachten Sie die Hinweise zu jeder Serie.",
    },
    advice: Advice {
        try_another_program: "Versuchen Sie, die Kopie mit einem anderen Programm zu öffnen (siehe unten), bevor Sie eine neue verlangen.",
        expected_images: "Wenn Sie Bilder erwartet haben, prüfen Sie, ob Sie den ganzen Ordner, die ganze CD oder das ganze ZIP genommen haben. Wenn ja, bitten Sie das Krankenhaus auch um die Bilder.",
        someone_else: "Es gibt Bilder einer anderen Person: Geben Sie diese Kopie nicht weiter und sagen Sie der Stelle Bescheid, von der Sie sie haben.",
        someone_elses_report: "Es gibt einen Bericht oder eine andere Datei einer anderen Person: Geben Sie diese Kopie nicht weiter und sagen Sie der Stelle Bescheid, von der Sie sie haben.",
        clean_the_disc: "Wenn es eine CD ist, reinigen Sie sie und versuchen Sie es noch einmal, oder versuchen Sie es an einem anderen Computer.",
        ask_for_another: "Bitten Sie die Praxis oder das Krankenhaus, von dem Sie die Kopie haben, um eine neue. Sie können diesen Text schicken:",
        give_the_copy: "Ziehen Sie den Ordner, die CD oder das ZIP hierher, das Sie vom Krankenhaus bekommen haben. Meistens ist darin ein Ordner namens DICOM oder eine Datei namens DICOMDIR.",
        request: say!(problems; "Betreff: Ich brauche eine neue Kopie meiner Aufnahmen

Guten Tag,

die Kopie meiner Aufnahmen, die Sie mir gegeben haben, ist nicht in Ordnung. Können Sie mir eine neue, vollständige geben, auf einer neuen CD oder zum Herunterladen?

Name: ____________________
Datum der Untersuchung: ____________________

Was mit der Kopie nicht stimmt:
{problems}

Für Ihre Technik: Bitte exportieren Sie alle originalen DICOM-Dateien, mit ihrem DICOMDIR, wenn sie auf einer CD sind.

Vielen Dank."),
    },
    viewing: Viewing {
        here: "Um alle Bilder zu sehen, ziehen Sie dieselbe Kopie auf Trasluz: Sie öffnen sich im Browser dieses Computers, und nichts wird gesendet.",
        not_all: "Trasluz kann nicht alle Bilder dieser Kopie zeigen; ein anderes Programm vielleicht schon.",
        own_viewer_3d: "Die Kopie enthält Programme; meist ist das ihr eigener Bildbetrachter, der sie vielleicht auch in 3D zeigt. Wenn Sie der Stelle vertrauen, von der Sie die Kopie haben, öffnen Sie ihn auf einem Windows-Computer.",
        own_viewer: "Die Kopie enthält Programme; meist ist das ihr eigener Bildbetrachter. Wenn Sie der Stelle vertrauen, von der Sie die Kopie haben, ist das am einfachsten: Öffnen Sie ihn auf einem Windows-Computer.",
        free_viewers: "Für private Nutzung kostenlose Bildbetrachter: MicroDicom (Windows) und Weasis (Windows, Mac und Linux). Installieren Sie einen davon und öffnen Sie damit denselben Ordner; ein ZIP entpacken Sie vorher.",
        three_d_one: "Für die Arbeit in 3D: 3D Slicer (kostenlos), mit der Serie vom Typ „3D-Volumen“.",
        three_d_several: "Für die Arbeit in 3D: 3D Slicer (kostenlos), mit der Serie, die als „Am besten für 3D“ markiert ist.",
    },
    viewer: viewer::TEXTS,
    uptake: Uptake {
        without: say!(why; "Ohne SUV: {why}"),
        missing: say!(what; "In den Dateien fehlt eine Angabe oder sie ist nicht lesbar: {what}."),
        wrong: say!(what, value; "Diese Angabe der Dateien kann nicht stimmen: {what}, {value}."),
        other_units: say!(units; "Die Werte sind in {units} (Units) und nicht in Bq/ml."),
        not_by_weight: "Die Dateien enthalten eine Aufnahme, die nicht auf das Körpergewicht bezogen ist (SUVType).",
        no_attenuation: "Die Bilder sind nicht schwächungskorrigiert (ATTN fehlt in CorrectedImage).",
        no_decay: "Die Bilder sind nicht zerfallskorrigiert (DECY fehlt in CorrectedImage).",
        other_moment: say!(moment; "Der Zerfall ist auf einen unbekannten Zeitpunkt korrigiert (DecayCorrection: {moment})."),
        several_injections: "Es gibt mehr als eine Injektion, und die Dateien sagen nicht, welche zu sehen ist.",
        two_injection_times: "Die Dateien nennen zwei verschiedene Injektionszeiten (RadiopharmaceuticalStartTime und RadiopharmaceuticalStartDateTime).",
        far_apart: say!(injection, series; "Die Injektion ({injection}) liegt nicht in den 24 Stunden vor der Serie ({series})."),
        acquired_apart: "Einige Bilder entstanden vor der Uhrzeit ihrer Serie oder mehr als einen Tag danach (AcquisitionTime und SeriesTime).",
        decay: say!(said, expected; "Der vom Gerät korrigierte Zerfall (DecayFactor {said}) passt nicht zu seinen Uhrzeiten (AcquisitionTime und SeriesTime ergeben {expected})."),
        philips_disagrees: "Die privaten Faktoren von Philips, (7053,1000) und (7053,1009), führen nicht zum selben Ergebnis wie Dosis, Gewicht und Uhrzeiten.",
        slices_differ: "Nicht alle Bilder nennen dieselbe Dosis, dasselbe Gewicht oder dieselben Uhrzeiten.",
        units: "die Einheiten",
        rescale: "die Skala der Werte",
        weight: "das Gewicht des Patienten",
        injection: "was injiziert wurde",
        dose: "die Dosis",
        half_life: "die Halbwertszeit",
        injection_time: "die Uhrzeit der Injektion",
        decay_correction: "der Zeitpunkt, auf den der Zerfall korrigiert ist",
        series_time: "Tag und Uhrzeit der Serie",
        acquisition_time: "die Uhrzeit der Bilder",
        philips_factors: "die privaten Faktoren von Philips",
    },
    limits: Limits {
        not_a_device: "Kein Medizinprodukt",
        medical: "Kein Medizinprodukt und keine ärztliche Beurteilung.",
        no_interpretation: "Der Prüfbericht sagt nichts über Ihre Gesundheit: Geprüft werden nur die Dateien.",
        completeness: "Wenn eine ganze Serie fehlt, oder Bilder am Anfang oder am Ende einer Serie, lässt sich das nicht erkennen: Ob wirklich alles da ist, kann niemand bestätigen.",
        integrity: "Dass sich ein Bild öffnen lässt, heißt nicht, dass es unversehrt ist: DICOM enthält keine Prüfsumme. Ich suche Lücken aus Nullen, wie sie eine abgebrochene Kopie oder ein beschädigter Datenträger hinterlässt, aber ich kann keine Lücke in einem Bereich sehen, der schon schwarz war, und keine Daten, die durch andere ersetzt wurden.",
        privacy: "Namen, Texte und Dateinamen werden nicht geschrieben.",
        privacy_free_text: "Texte, Dateinamen und UID werden so gezeigt, wie sie in der Kopie stehen: Sie können den Namen oder andere Daten des Patienten enthalten. Die Felder für Name, Nummer und Geburtsdatum werden nicht geschrieben.",
        thumbnails: "Die Vorschaubilder können Text enthalten, der ins Bild eingebrannt ist, zum Beispiel den Namen.",
    },
    page: PageTexts {
        title: "Prüfung Ihrer Kopie",
        what_is_wrong: "Was nicht stimmt",
        what_to_do: "Was zu tun ist",
        good_to_know: "Gut zu wissen",
        how_to_see: "Wie Sie die Bilder ansehen",
        inside: "Was in der Kopie ist",
        what_a_series_is: "Jede Serie ist eine Gruppe von Bildern, die nacheinander aufgenommen wurden. Bei einem CT oder MRT ist jedes Bild eine Schicht: eine dünne Scheibe des Körpers.",
        no_preview: "Keine Vorschau",
        best_for_3d: "Am besten für 3D",
        and_more: say!(n; "… und {n} weitere."),
        with_problems: say!(n; " ({n} mit Problemen)"),
        see_series: plural!(only "Die Serie ansehen", "Die {n} Serien ansehen"),
        request_label: "Text, um eine neue Kopie zu verlangen",
        copy: "Text kopieren",
        copied: "Kopiert",
        copy_failed: "Kopieren nicht möglich: Markieren Sie den Text und drücken Sie Strg+C.",
        technical: "Technische Einzelheiten",
        index_counts: say!(named, present; "das DICOMDIR nennt {named}, davon vorhanden: {present}"),
        missing: "Fehlen (laut DICOMDIR):",
        unlisted: "Vorhanden, aber nicht im DICOMDIR:",
        zip_not_opened: "Nicht geöffnete Dateien im ZIP:",
        not_dicom: "Dateien, die kein DICOM sind:",
        keep_private: "Dieser Prüfbericht enthält Bilder des Patienten. Bewahren Sie ihn auf und geben Sie ihn weiter wie ein medizinisches Dokument.",
    },
    inputs: Inputs {
        not_found: "Ich finde diesen Ordner oder diese Datei nicht. Wenn es eine CD ist, prüfen Sie, ob sie noch eingelegt ist.",
        no_permission: "Das System lässt mich diesen Ordner nicht lesen. Kopieren Sie ihn auf den Desktop und ziehen Sie die Kopie hierher.",
        unreadable: "Ich konnte es nicht lesen. Wenn es eine CD ist, reinigen Sie sie und versuchen Sie es noch einmal, oder versuchen Sie es an einem anderen Computer.",
        other_archive: "Ich kann diese Art von Archiv nicht lesen (.rar, .7z, .iso…). Entpacken Sie es (ein .iso öffnet sich mit einem Doppelklick) und ziehen Sie den Ordner hierher.",
        shortcut: "Das ist eine Verknüpfung. Ziehen Sie den richtigen Ordner hierher.",
        link: "Das ist ein Verweis auf einen anderen Ordner. Ziehen Sie den richtigen Ordner hierher.",
        single_image: "Das ist eine einzelne Bilddatei. Ziehen Sie den ganzen Ordner hierher.",
        not_a_study: "Das ist keine Untersuchung. Ziehen Sie den Ordner, die CD oder das ZIP hierher, das man Ihnen gegeben hat.",
        not_really_zip: "Die Datei heißt .zip, ist aber keine ZIP-Datei. Laden Sie sie noch einmal herunter.",
        zip_incomplete: "Das ZIP ist unvollständig. Laden Sie es noch einmal herunter.",
        zip_damaged: "Das ZIP ist beschädigt. Laden Sie es noch einmal herunter.",
        zip_too_big: "Das ZIP ist zu groß, um es direkt zu lesen. Entpacken Sie es und ziehen Sie den Ordner hierher.",
        zip_multi_part: "Das ZIP ist in mehrere Teile geteilt. Entpacken Sie es und ziehen Sie den Ordner hierher.",
        too_many_files: "Es sind zu viele Dateien. Ziehen Sie nur den Ordner der Untersuchung hierher.",
        cannot_save_report: "Ich konnte den Prüfbericht nicht speichern. Prüfen Sie, ob auf der Festplatte Platz ist und ob Sie in diesen Ordner schreiben dürfen.",
        unfinished: say!(detail; "Ich konnte die Prüfung nicht beenden. ({detail})"),
    },
    console: Console {
        looking: "Dateien werden gesucht…",
        checking: say!(done, total, percent; "Prüfe {done}/{total} ({percent})"),
        time_left: say!(seconds; ", noch etwa {seconds} s"),
        preparing: "Der Prüfbericht wird erstellt…",
        saved_in: "Prüfbericht gespeichert in:",
        keep_private: "Er enthält Bilder des Patienten: Bewahren Sie ihn auf und geben Sie ihn weiter wie ein medizinisches Dokument.",
        cannot_open: "Ich konnte ihn nicht öffnen: Suchen Sie ihn in diesem Ordner und doppelklicken Sie darauf.",
        viewing: "Die Bilder sind im Browser geöffnet. Schließen Sie dieses Fenster nicht, solange Sie sie ansehen.",
        address: "Falls Sie sie nicht sehen, kopieren Sie diese Adresse in den Browser dieses Computers:",
        intro: "Dieses Programm prüft die Kopie medizinischer Aufnahmen (CT, MRT,
Röntgen…), die man Ihnen auf einer CD, in einem Ordner oder als ZIP gegeben hat.

So geht es:
  - Ziehen Sie den Ordner, die CD oder das ZIP in dieses Fenster und drücken
    Sie die Eingabetaste.
  - Oder ziehen Sie es beim nächsten Mal auf das Symbol des Programms.

Es ändert nichts an der Kopie und schickt nichts über das Internet.",
        another: "Um eine weitere Kopie zu prüfen, ziehen Sie sie hierher und drücken Sie die Eingabetaste. Zum Beenden schließen Sie das Fenster.",
        nothing_received:
            "Es ist nichts angekommen. Ziehen Sie den Ordner, die CD oder das ZIP in dieses
Fenster und drücken Sie die Eingabetaste. Zum Beenden drücken Sie sie noch einmal.",
        goodbye: "Das war alles. Auf Wiedersehen.",
        press_to_close: "Drücken Sie die Eingabetaste, um dieses Fenster zu schließen.",
        several_things: "Sie haben mehrere Dinge hierher gezogen. Ziehen Sie nur eines: den Ordner, die CD oder das ZIP.",
        copy_of: say!(n, total; "Kopie {n} von {total}"),
        results_of: say!(n; "Ergebnisse der {n} Kopien, das schlechteste zuerst"),
        reports_folder: "Prüfberichte",
        report_file: "Prüfbericht",
    },
    cli: Cli {
        what_to_check: "Sagen Sie, was geprüft werden soll: trasluz doctor <Ordner, CD oder ZIP>",
        true_or_false: say!(option; "Die Option {option} akzeptiert nur „true“ oder „false“."),
        not_understood: say!(text; "Ich verstehe „{text}“ nicht. Wenn es ein Pfad mit Leerzeichen ist, setzen Sie ihn in Anführungszeichen."),
        needs_a_value: say!(option; "Der Option {option} fehlt der Wert."),
        languages: say!(codes; "Die Option --lang akzeptiert nur eine dieser Sprachen: {codes}."),
        no_such_option: say!(option; "Die Option {option} gibt es nicht."),
        one_copy_only: say!(option; "Die Option {option} gilt nur für eine einzelne Kopie."),
        repeated: say!(option; "Die Option {option} kommt mehrmals vor."),
        required: say!(option; "Die Option {option} fehlt."),
        no_such_command: say!(command; "Den Befehl „{command}“ gibt es nicht."),
        needs_a_folder: say!(command; "„{command}“ braucht genau einen Ordner."),
        only_folders: say!(command; "„{command}“ liest nur Ordner. Wenn das ein ZIP ist, entpacken Sie es zuerst, oder prüfen Sie es ganz mit „trasluz doctor“."),
        needs_a_file: say!(command; "„{command}“ braucht eine DICOM-Datei."),
        whole_number: say!(option, text; "{option} muss eine ganze Zahl ab 0 sein, nicht „{text}“."),
        positive_number: say!(option, text; "{option} muss eine ganze Zahl ab 1 sein, nicht „{text}“."),
        at_most: say!(option, limit; "{option} darf höchstens {limit} sein."),
        bad_voxel: say!(text; "--voxel braucht drei ganze Zahlen, x,y,z, nicht „{text}“."),
        bad_point: say!(text; "--point braucht drei Zahlen in mm, x,y,z, nicht „{text}“."),
        above_zero: say!(option, text; "{option} muss eine Zahl über 0 sein, etwa 12.5, nicht „{text}“."),
        one_middle: "Geben Sie die Mitte der Kugel mit --voxel oder mit --point an, mit einem von beiden.",
        one_threshold: "Geben Sie --percent oder --suv an, aber nicht beides. Ohne beide wird die ganze Kugel gezählt.",
        pet_only: "In dieser Serie lässt sich kein Volumen messen: Nötig ist ein PET mit SUV, dessen Schichten alle den gleichen Abstand haben und in den Speicher passen.",
        pet_other_slices: "Es wird kein Volumen gemessen: Die Schichten dieser Serie sind nicht dieselben, wenn die Ordner darin mitgezählt werden. Legen Sie die Serie in einen eigenen Ordner.",
        pet_unreadable: "Es wird kein Volumen gemessen: Eine Schicht ließ sich nicht noch einmal lesen oder ist nicht die geprüfte.",
        pet_outside: "Es gibt keine Zahl: Ein Teil der Kugel liegt außerhalb der Bilder. Verlangen Sie eine kleinere oder eine an einer anderen Stelle.",
        pet_missing: "Es gibt keine Zahl: In der Kugel fehlt eine Schicht.",
        pet_too_many: "Es gibt keine Zahl: Die Kugel hat zu viele Voxel. Verlangen Sie eine kleinere.",
        pet_empty: "Es gibt nichts zu zählen: Kein Voxel hat seine Mitte in der Kugel, oder nichts darin speichert.",
        pet_below: say!(suv; "Es gibt nichts zu zählen: Nichts in der Kugel erreicht SUV {suv}."),
        bad_plane: say!(text; "--plane muss axial, coronal oder sagittal sein, nicht „{text}“."),
        bad_window: say!(text; "--window braucht eine Mitte und eine Breite über 0, zum Beispiel 40,400, nicht „{text}“."),
        one_of: say!(option, words, text; "{option} muss {words} sein, nicht „{text}“."),
        no_color_mip: "Von einer Farbserie gibt es keine MIP: nur von Graustufenbildern.",
        nifti_all_or_one: "Geben Sie --series für eine einzelne oder --all für alle des Ordners an, aber nicht beides.",
        nifti_all_done: say!(saved, refused; "Gespeicherte Serien: {saved}. Nicht gespeichert: {refused}. Das JSON sagt, warum."),
        nifti_earlier: say!(count; "Dateien, die schon vorher im Ordner waren und nicht von diesem Mal sind: {count}. Sie können von einer anderen Person sein. Das JSON führt sie unter earlier_files auf."),
        nifti_name: "Der Name in --out muss auf .nii enden oder, um komprimiert zu speichern, auf .nii.gz.",
        nifti_there: say!(path; "{path} gibt es schon, und die Datei wurde nicht verändert. Geben Sie in --out einen anderen Namen an oder fügen Sie --force hinzu, um sie zu ersetzen."),
        nifti_no_volume: "Es kann nicht als NIfTI gespeichert werden: Nötig sind mindestens zwei Schichten in Graustufen, die angeben, wo sie im Patienten liegen.",
        nifti_uneven: "Es kann nicht als NIfTI gespeichert werden: Es fehlt eine Schicht, oder die Abstände sind ungleich. Diese Datei kann das nicht ausdrücken, und zum Auffüllen wird nichts erfunden.",
        nifti_too_large: "Es kann nicht als NIfTI gespeichert werden, weil es zu groß wäre. Dieses Format erlaubt höchstens 32767 Pixel oder Schichten pro Seite.",
        nifti_tilted: say!(degrees; "Es wurde noch nicht als NIfTI gespeichert: Der Scanner war um {degrees}° geneigt, und die Schichten liegen nicht gerade übereinander. Eine solche Datei öffnet ITK nicht, und andere Programme zeigen sie schief. Sagen Sie, was Sie möchten: Mit --tilt resample wird jede Schicht in ihrer Ebene verschoben, bis sie über den anderen liegt, mit interpolierten Werten; mit --tilt matrix bleiben die Voxel, wie sie sind, und nur die Matrix der Datei sagt es."),
        nifti_no_philips_scale: "Es kann nicht mit der Skala von Philips gespeichert werden: Eine Schicht enthält sie nicht, in (2005,100E) und (2005,100D), oder sie passt nicht zur Skala des Standards. Ohne --scale philips wird mit dieser gespeichert.",
        outside: say!(point, size; "Der Punkt {point} liegt außerhalb der Serie, deren Größe {size} ist."),
        no_such_slice: say!(index, last; "Eine Schicht {index} gibt es nicht: Sie gehen von 0 bis {last}."),
        series_not_found: say!(series; "Ich finde die Serie {series} nicht in diesem Ordner. „trasluz series“ zeigt, welche es gibt."),
        series_skipped: say!(series, reason; "Die Serie {series} ist nicht verwendbar. Technische Einzelheit, auf Englisch: {reason}"),
        series_of_several: say!(series; "Die Serie {series} hat Bilder von mehr als einer Person, und sie werden nicht zu einem Volumen zusammengesetzt. Legen Sie die Dateien jeder Person in einen eigenen Ordner und verwenden Sie nur einen davon."),
        series_split: say!(series, parts; "Die Serie {series} ist in mehrere geteilt. Wählen Sie eine davon: {parts}"),
        series_unreadable: say!(series, file; "Die Serie {series} wäre unvollständig: Ihre Datei {file} ist nicht lesbar."),
        files_changed: "Die Dateien sind nicht mehr die von eben: Sie wurden inzwischen geändert, oder es liegt eine andere Disc ein. Sie können von einer anderen Person sein, deshalb wurde nichts mit ihnen gemacht. Versuchen Sie es noch einmal, ohne etwas zu ändern.",
        cannot_write: say!(path; "Ich konnte {path} nicht schreiben. Prüfen Sie, ob es den Ordner gibt und ob Sie hineinschreiben dürfen."),
        technical: say!(detail; "Das war nicht möglich. Technische Einzelheit, auf Englisch: {detail}"),
        warning: "Hinweis",
        covered: say!(count; "Verdeckte Werte, weil sie verraten können, wer der Patient ist, oder unbekannt sind: {count}. Mit --show-free-text werden sie gezeigt."),
    },
    help: Help {
        usage: "Verwendung",
        copy: "Ordner, CD oder ZIP",
        folder: "Ordner",
        open: "Prüft die Kopie einer Untersuchung und öffnet ihre Bilder und den Prüfbericht.",
        doctor: "Dieselbe Prüfung, mit Wahl des Speicherorts.",
        batch: "Mehrere Kopien auf einmal: eine JSON-Zeile für jede und eine Tabelle mit ihrem Ort und dem Befund der Prüfung. Der Exit-Code ist der schlechteste, in dieser Reihenfolge: 3, 1, 2, 5, 4, 6, 0. Am Ende steht, wie viele es von jedem gibt.",
        series: "Zeigt die Serien des Ordners als JSON. Der Exit-Code ist 5, wenn keine davon brauchbar ist.",
        slice: "Speichert eine Schicht als PNG-Bild.",
        mip: "Speichert eine Maximumintensitätsprojektion als PNG-Bild.",
        probe: "Gibt Wert und Lage eines Punktes als JSON aus.",
        pet_volume: "Misst eine Kugel in einem PET mit SUV wie der Betrachter und mit denselben Zahlen, als JSON: Volumen, SUVmax und wo er liegt, SUVmean, SUVpeak und TLG. Die ganze Kugel oder das, was einen Teil ihres SUVmax (--percent 41) oder einen SUV (--suv 2.5) erreicht. Entscheiden Sie damit nicht über eine Behandlung.",
        file: "Datei",
        nifti: "Speichert eine Serie als NIfTI-Datei, komprimiert, wenn der Name auf .nii.gz endet, mit ihren Werten und ihrer Lage im Patienten. War der Scanner geneigt, sagt --tilt, was zu tun ist; --scale philips gibt bei einer MRT von Philips die Werte des Herstellers. Eine schon vorhandene Datei wird nur mit --force ersetzt.",
        nifti_all: "Speichert alle Serien des Ordners, die eine NIfTI-Datei sein können, in einem anderen Ordner, mit der Nummer, die doctor ihnen gibt, und ohne etwas vom Patienten in den Namen. Das JSON sagt, welche gespeichert wurden und warum die anderen nicht. Der Exit-Code ist 1, wenn eine Datei schon da war oder nicht geschrieben werden konnte, 5, wenn keine gespeichert wurde, und 6, wenn eine Serie von Schichten fehlt.",
        tags: "Listet die Elemente einer DICOM-Datei auf. Was verraten kann, wer der Patient ist, ist verdeckt: Mit --show-free-text wird alles gezeigt, auch Namen.",
        mcp: "Stellt den Ordner KI-Assistenten über MCP bereit, auf Englisch.",
        lang: "Sprache der Meldungen. Ohne sie gilt die des Systems.",
        exit_codes: "Exit-Code von „doctor“",
        not_done: "Die Prüfung konnte nicht durchgeführt werden",
        no_volume: "Zum Ansehen brauchbar, aber einige Schichten ergeben kein ganzes Volumen, und die anderen Befehle nehmen sie nicht an („volume_code“ jeder Serie)",
    },
};
