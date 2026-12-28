//! Italian. Not yet reviewed by a native speaker.

use super::catalog::*;

mod viewer;

pub(super) static CATALOG: Catalog = Catalog {
    tagline: "Trasluz: controlli le sue immagini mediche",
    numbers: Numbers {
        zero_is_singular: false,
        group_from: 1000,
        group: '.',
        decimal: ",",
        percent: "%",
    },
    words: Words {
        images: plural!("{n} immagine", "{n} immagini"),
        images_of: plural!(total; "{n} immagine su {total}", "{n} immagini su {total}"),
        series: plural!("{n} serie", "{n} serie"),
        more_series: plural!("{n} altra serie", "{n} altre serie"),
        studies: plural!("{n} esame", "{n} esami"),
        files: plural!("{n} file", "{n} file"),
        // "ed" before another "e".
        and: |next| if next.starts_with('e') { "ed" } else { "e" },
        or: |_| "o",
        labelled: say!(label, text; "{label}: {text}"),
        other_series: "altre",
        other_numbers: "altri",
        file: say!(n; "file {n}"),
        missing_file: say!(n; "file mancante {n}"),
        unlisted_image: say!(n; "immagine fuori dall'indice {n}"),
        study: say!(n; "Esame {n}"),
        patient: say!(n; "Paziente {n}"),
        patient_inside: say!(n; "paziente {n}"),
        maybe_same_patient: say!(n, other; "Paziente {n} (forse la stessa persona del paziente {other})"),
        maybe_another: say!(n; "Paziente {n} (forse la stessa persona di un altro)"),
        patient_not_stated: "Paziente non indicato",
        several_patients: "Immagini di più di un paziente",
        series_number: say!(n; "Serie {n}"),
        numbers: say!(list; "n. {list}"),
        unknown: "sconosciuta",
        folder: "cartella",
        zip: "ZIP",
        undetermined: "non determinabile",
    },
    status: StatusTexts {
        ok: "Completo, per quanto si può controllare",
        notice: "Utilizzabile, con avvisi",
        problem: "Utilizzabile, con problemi",
        unusable: "Non utilizzabile",
        unchecked: "Non è stato possibile controllare",
        no_studies: "Qui non ci sono esami",
    },
    roles: Roles {
        volume: "Volume 3D",
        localizer: "Immagine di centratura",
        derived: "Serie derivata",
        single: "Immagine singola",
        color: "Serie a colori",
        loose: "Immagini separate",
        unordered: "Immagini senza ordine 3D",
        blank: "Vuota",
        unusable: "Non si apre",
    },
    not_for_3d: NotFor3d {
        localizer: "È l'immagine di riferimento con cui il tecnico prepara l'esame; non serve per il 3D.",
        derived: "È stata calcolata a partire da un'altra serie; per il 3D è meglio l'originale, se c'è.",
        single: "È una sola immagine; non serve per il 3D.",
        color: "Sono immagini a colori; si guardano una per una, non in 3D.",
        loose: "Si guardano una per una. Trasluz non trova la loro posizione nel corpo, quindi non può usarle in 3D.",
        unordered: "I file si leggono, ma non formano una serie ordinata; così com'è, non serve per il 3D.",
        blank: "È vuota, quindi non serve per il 3D.",
        unusable: "Non si può usare in 3D.",
        clips: plural!(
            "Qui c'è {n} video: si riproduce, non si usa in 3D.",
            "Qui ci sono {n} video: si riproducono, non si usano in 3D."
        ),
    },
    modalities: Modalities {
        ct: "TAC",
        mr: "RM",
        ultrasound: "Ecografia",
        pet: "PET",
        nuclear: "Scintigrafia",
        xray: "Radiografia",
        mammogram: "Mammografia",
        fluoroscopy: "Fluoroscopia",
        capture: "Acquisizione secondaria",
        other: "Immagine medica",
    },
    body: BodyParts {
        scan_of: say!(scan, part; "{scan} – {part}"),
        abdomen: "addome",
        abdomen_pelvis: "addome e bacino",
        ankle: "caviglia",
        arm: "braccio",
        bladder: "vescica",
        brain: "cervello",
        breast: "seno",
        chest: "torace",
        cervical_spine: "colonna cervicale",
        elbow: "gomito",
        femur: "femore",
        foot: "piede",
        hand: "mano",
        head: "testa",
        head_neck: "testa e collo",
        heart: "cuore",
        hip: "anca",
        kidney: "rene",
        knee: "ginocchio",
        liver: "fegato",
        lumbar_spine: "colonna lombare",
        lung: "polmone",
        neck: "collo",
        pelvis: "bacino",
        prostate: "prostata",
        sacrum: "osso sacro",
        shoulder: "spalla",
        spine: "colonna vertebrale",
        thoracic_spine: "colonna dorsale",
        thyroid: "tiroide",
        ureter: "uretere",
        urethra: "uretra",
        uterus: "utero",
        wrist: "polso",
    },
    compressions: Compressions {
        encapsulated: "senza compressione, incapsulato",
        rle: "RLE senza perdita",
        jpeg_baseline: "JPEG di base",
        jpeg_extended: "JPEG esteso sequenziale",
        jpeg_lossless: "JPEG senza perdita",
        jpeg_lossless_14: "JPEG senza perdita, processo 14",
        jpeg_lossless_sv1: "JPEG senza perdita SV1",
        jpeg_ls_lossless: "JPEG-LS senza perdita",
        jpeg_ls_near: "JPEG-LS quasi senza perdita",
        j2k_lossless: "JPEG 2000 senza perdita",
        j2k_part_2: "JPEG 2000 parte 2",
        jpip: "JPIP con riferimento",
        jpip_deflate: "JPIP con riferimento e DEFLATE",
        mpeg2_main: "MPEG2 profilo principale / livello principale",
        mpeg2_high: "MPEG2 profilo principale / livello alto",
        h264_high: "MPEG-4 AVC/H.264 profilo alto / livello 4.1",
        h264_bd: "MPEG-4 AVC/H.264 profilo alto compatibile con BD / livello 4.1",
        h264_2d: "MPEG-4 AVC/H.264 profilo alto / livello 4.2 per video 2D",
        h264_3d: "MPEG-4 AVC/H.264 profilo alto / livello 4.2 per video 3D",
        h264_stereo: "MPEG-4 AVC/H.264 profilo alto stereo / livello 4.2",
        hevc_main: "HEVC/H.265 profilo principale / livello 5.1",
        hevc_main_10: "HEVC/H.265 profilo principale 10 bit / livello 5.1",
        htj2k_lossless: "JPEG 2000 ad alta velocità senza perdita",
        htj2k_rpcl: "JPEG 2000 ad alta velocità con RPCL",
        htj2k: "JPEG 2000 ad alta velocità",
    },
    files: Files {
        autorun: "file di avvio automatico",
        viewer: "programma o visualizzatore",
        pdf: "documento PDF",
        jpeg: "immagine JPEG",
        text: "documento di testo",
        archive: "file ZIP",
        system: "file di sistema",
        other: "altro file",
        empty: "file vuoto",
        truncated: "file troncato",
        zeroed: "file azzerato",
        unrecognized: "file non riconosciuto",
        is_empty: "È vuoto; dovrebbe essere un'immagine.",
        is_cut: "È troncato; dovrebbe essere un'immagine.",
        is_zeroed: "È pieno di zeri; dovrebbe essere un'immagine.",
        is_unrecognized: "Il suo contenuto non è riconoscibile; dovrebbe essere un'immagine.",
        is_archive: "È uno ZIP dentro la copia; il suo contenuto non è stato controllato.",
        is_normal: "È normale che ci sia; non è un'immagine medica.",
        image_truncated: "È troncato.",
        image_corrupt: "È danneggiato.",
        no_image_inside: "Risulta essere un'immagine, ma non ne contiene nessuna.",
        image_unreadable: "Non si può leggere.",
        image_compression: "Trasluz non sa leggere la sua compressione.",
        image_unsupported: "Trasluz non sa leggere questo tipo di immagine.",
        image_too_large: "È troppo grande per Trasluz.",
        not_an_image: "Non contiene un'immagine.",
        of_another_patient: "È di un altro paziente rispetto alle immagini.",
        maybe_of_another: "Potrebbe essere di un altro paziente rispetto alle immagini.",
        lost_a_part: "Si apre, ma sembra aver perso una parte.",
        some_images_corrupt: "Una parte delle sue immagini è danneggiata.",
    },
    opens: Opens {
        none: "Non si apre nessuna immagine.",
        the_only_one: "L'immagine si apre bene.",
        all: say!(total; "Si aprono tutte le {total} immagini."),
        some: plural!(total; "Si apre {n} immagine su {total}.", "Si aprono {n} immagini su {total}."),
    },
    verdict: Verdict {
        of_the_study: "dell'esame",
        of_the_studies: say!(n; "dei {n} esami"),
        the_only_one: say!(of; "L'unica immagine {of} si apre"),
        all: say!(total, of; "Si aprono tutte le {total} immagini {of}"),
        some: plural!(total, of; "Si apre {n} delle {total} immagini {of}", "Si aprono {n} delle {total} immagini {of}"),
        no_problems: say!(opens; "Non ho trovato problemi. {opens}."),
        but_lost: plural!(
            ", ma {n} sembra aver perso una parte",
            ", ma {n} sembrano aver perso una parte"
        ),
        but_some_3d: "; qualche serie può venire male in 3D",
        but_3d: "; la ricostruzione in 3D può venire male",
        but_blank: plural!(unnumbered ", ma è vuota", ", ma sono vuote"),
        nothing_opens: "Non si apre nessuna immagine dell'esame.",
        unchecked: "Trasluz non è riuscito ad aprire le immagini, ma la copia potrebbe essere buona.",
        no_images: "Questa copia non contiene immagini da controllare.",
    },
    findings: Findings {
        truncated: plural!(
            "{n} immagine è troncata: il suo file è incompleto.",
            "{n} immagini sono troncate: i loro file sono incompleti."
        ),
        corrupt: plural!(
            "{n} immagine è danneggiata e non si apre.",
            "{n} immagini sono danneggiate e non si aprono."
        ),
        no_image_inside: plural!(
            "{n} file risulta essere un'immagine, ma non ne contiene nessuna.",
            "{n} file risultano essere immagini, ma non ne contengono nessuna."
        ),
        unknown_series: plural!(unnumbered
            "Non si sa di quale serie sia.",
            "Non si sa di quali serie siano."
        ),
        unreadable: plural!(
            "{n} file non si può leggere dal disco.",
            "{n} file non si possono leggere dal disco."
        ),
        too_large: plural!(
            "{n} file è troppo grande perché Trasluz lo controlli; potrebbe essere buono.",
            "{n} file sono troppo grandi perché Trasluz li controlli; potrebbero essere buoni."
        ),
        unsupported: plural!(
            "{n} immagine usa un formato che Trasluz non sa leggere; potrebbe essere buona.",
            "{n} immagini usano un formato che Trasluz non sa leggere; potrebbero essere buone."
        ),
        compression: plural!(name;
            "{n} immagine usa una compressione che Trasluz non sa leggere ({name}); potrebbe essere buona.",
            "{n} immagini usano una compressione che Trasluz non sa leggere ({name}); potrebbero essere buone."
        ),
        corrupt_frames: plural!(
            "{n} immagine è danneggiata e non si apre; le altre del suo file si aprono.",
            "{n} immagini sono danneggiate e non si aprono; le altre dei loro file si aprono."
        ),
        lost_data: plural!(
            "{n} immagine si apre, ma sembra aver perso una parte: c'è un vuoto nei suoi dati.",
            "{n} immagini si aprono, ma sembrano aver perso una parte: ci sono vuoti nei loro dati."
        ),
        nonstandard: plural!(what;
            "{n} immagine non segue la norma DICOM ({what}); qui si apre, ma altri programmi possono rifiutarla.",
            "{n} immagini non seguono la norma DICOM ({what}); qui si aprono, ma altri programmi possono rifiutarle."
        ),
        no_file_header: "senza l'intestazione del file",
        implicit_unsaid: "con i dati scritti in modo diverso da come dice l'intestazione",
        no_modality: "senza il tipo di esame",
        no_series: "senza indicare la serie",
        wrong_high_bit: "con i bit descritti male",
        zero_spacing: "con scala zero",
        extra_bytes: "con dati in più",
        blank_all: plural!(only
            "L'immagine è vuota: tutta di un solo tono.",
            "Tutte le immagini ({n}) sono vuote: di un solo tono."
        ),
        blank_ends: plural!(
            "{n} immagine all'estremità è vuota; di solito è normale.",
            "{n} immagini alle estremità sono vuote; di solito è normale."
        ),
        blank_between: plural!(
            "{n} immagine è vuota (tutta di un solo tono) tra altre che non lo sono.",
            "{n} immagini sono vuote (di un solo tono) tra altre che non lo sono."
        ),
        blank_some: plural!(
            "{n} immagine è vuota: tutta di un solo tono.",
            "{n} immagini sono vuote: di un solo tono."
        ),
        missing_slices: plural!(mm;
            "Manca {n} sezione in mezzo alla serie (ce n'è una ogni {mm} mm).",
            "Mancano {n} sezioni in mezzo alla serie (ce n'è una ogni {mm} mm)."
        ),
        irregular_spacing: "Le sezioni non sono a distanze uguali; potrebbero mancare immagini.",
        lossy: "Le immagini sono state salvate con una compressione che perde dettagli; per misurare o per il 3D è meglio la versione originale.",
        lossy_color: "Le immagini sono state salvate con una compressione che perde qualche dettaglio; è normale per le immagini a colori.",
        gantry_tilt: "Lo scanner era inclinato; alcuni programmi 3D deformano queste serie se non lo correggono.",
        duplicates: plural!(
            "{n} immagine è ripetuta, identica; non dà fastidio.",
            "{n} immagini sono ripetute, identiche; non danno fastidio."
        ),
        no_geometry: plural!(
            "Trasluz non trova la posizione nel corpo di {n} immagine; si può guardare, ma non usare in 3D.",
            "Trasluz non trova la posizione nel corpo di {n} immagini; si possono guardare, ma non usare in 3D."
        ),
        no_rescale: plural!(
            "{n} immagine TAC non dice come convertire i suoi valori in unità Hounsfield; le densità misurate su di essa possono essere sbagliate.",
            "{n} immagini TAC non dicono come convertire i loro valori in unità Hounsfield; le densità misurate su di esse possono essere sbagliate."
        ),
        uneven_rescale: plural!(
            "{n} immagine usa un'altra scala di valori rispetto al resto della serie; le sue densità possono essere sbagliate.",
            "{n} immagini usano un'altra scala di valori rispetto al resto della serie; le loro densità possono essere sbagliate."
        ),
        several_references: "Le immagini della serie indicano punti di riferimento diversi; potrebbero non essere allineate tra loro.",
        several_people: "Le immagini sono di più di una persona.",
        same_position: "Ci sono più immagini diverse nella stessa posizione.",
        several_sizes: "Le immagini hanno dimensioni diverse.",
        several_directions: "Le immagini sono state prese in direzioni diverse.",
        several_modalities: "Le immagini sono di tipi di esame diversi.",
        several_scales: "Le immagini hanno scale diverse (millimetri per pixel).",
        too_large_for_3d: "La serie è troppo grande per montarla in 3D qui.",
        odd_positions: "Le posizioni delle immagini non combaciano tra loro.",
        impossible_direction: "Le immagini dicono che le loro righe e colonne non sono ad angolo retto (90°), e questo non può essere.",
        no_volume: "Non si possono riunire in un volume.",
        zero_slope: plural!(
            "{n} immagine ha una scala di valori pari a zero (RescaleSlope): tutti i suoi valori sono lo stesso numero.",
            "{n} immagini hanno una scala di valori pari a zero (RescaleSlope): tutti i valori di ognuna sono lo stesso numero."
        ),
        missing_numbers: plural!(list;
            "Dalla numerazione, forse manca {n} immagine (numero {list}), oppure l'ospedale l'ha scartata.",
            "Dalla numerazione, forse mancano {n} immagini (numeri {list}), oppure l'ospedale le ha scartate."
        ),
        numbered_in_steps: say!(step; "Le immagini sono numerate di {step} in {step}: forse mancano quelle in mezzo, oppure la macchina le ha numerate così."),
        numbered_in_steps_contiguous: say!(step; "Le immagini sono numerate di {step} in {step}, ma non ci sono vuoti tra le sezioni; di solito è normale."),
        across_studies: "Questa serie è divisa tra due esami; alcuni programmi la mostreranno a pezzi.",
        identity_unclear: say!(fields; "I dati del paziente non coincidono in tutte le immagini ({fields}). Può essere la stessa persona, scritta in due modi, o due persone; lo verifichi."),
        identity_unknown: "Alcune immagini non dicono abbastanza del paziente per sapere se sono tutte della stessa persona; lo verifichi.",
        several_patients: say!(fields; "Ci sono immagini di più di un paziente (cambia: {fields})."),
        objects_of_another: plural!(fields;
            "{n} file che non è un'immagine (un referto o delle annotazioni) è di un altro paziente rispetto alle immagini (cambia: {fields}).",
            "{n} file che non sono immagini (referti o annotazioni) sono di un altro paziente rispetto alle immagini (cambia: {fields})."
        ),
        objects_unclear: plural!(fields;
            "I dati del paziente di {n} file che non è un'immagine (un referto o delle annotazioni) non coincidono con quelli delle immagini ({fields}). Può essere la stessa persona, scritta in due modi, o due persone; lo verifichi.",
            "I dati del paziente di {n} file che non sono immagini (referti o annotazioni) non coincidono con quelli delle immagini ({fields}). Può essere la stessa persona, scritta in due modi, o due persone; lo verifichi."
        ),
        objects_unknown: plural!(
            "Si dice troppo poco del paziente per sapere se {n} file che non è un'immagine (un referto o delle annotazioni) è della stessa persona delle immagini; lo verifichi.",
            "Si dice troppo poco del paziente per sapere se {n} file che non sono immagini (referti o annotazioni) sono della stessa persona delle immagini; lo verifichi."
        ),
        patient_name: "nome",
        patient_id: "numero del paziente",
        birth_date: "data di nascita",
        accession_number: "numero della richiesta",
    },
    copy: CopyFindings {
        damaged_files: plural!(
            "{n} file che dovrebbe essere un'immagine è vuoto, troncato o danneggiato.",
            "{n} file che dovrebbero essere immagini sono vuoti, troncati o danneggiati."
        ),
        nested_zip: plural!(only
            "Dentro c'è uno ZIP con altre immagini, che non sono state controllate. Trascini quello ZIP per controllarle.",
            "Dentro ci sono {n} ZIP con altre immagini, che non sono state controllate. Li trascini uno alla volta per controllarle."
        ),
        other_objects: plural!(
            "C'è {n} file DICOM che non è un'immagine (un referto o delle annotazioni); è normale.",
            "Ci sono {n} file DICOM che non sono immagini (referti o annotazioni); è normale."
        ),
        damaged_objects: plural!(
            "{n} file DICOM che non è un'immagine (un referto o delle annotazioni) è danneggiato.",
            "{n} file DICOM che non sono immagini (referti o annotazioni) sono danneggiati."
        ),
        no_images: "Ci sono file di un esame, ma nessuna immagine: solo referti, annotazioni, piani o dosi, che Trasluz non controlla.",
        index_corrupt: plural!(only
            "L'indice del disco (DICOMDIR) è danneggiato; alcuni visualizzatori non apriranno il disco.",
            "{n} indici del disco (DICOMDIR) sono danneggiati; alcuni visualizzatori non apriranno il disco."
        ),
        index_missing: plural!(
            "Manca {n} file citato nell'indice del disco (DICOMDIR).",
            "Mancano {n} file citati nell'indice del disco (DICOMDIR)."
        ),
        index_unlisted: plural!(
            "{n} immagine è nella copia, ma non nell'indice del disco (DICOMDIR); alcuni visualizzatori non la mostreranno.",
            "{n} immagini sono nella copia, ma non nell'indice del disco (DICOMDIR); alcuni visualizzatori non le mostreranno."
        ),
        index_outside: plural!(
            "L'indice del disco (DICOMDIR) cita {n} file fuori dal disco; non è stato aperto.",
            "L'indice del disco (DICOMDIR) cita {n} file fuori dal disco; non sono stati aperti."
        ),
        links: plural!(
            "C'è {n} collegamento a un'altra cartella; non è stato seguito.",
            "Ci sono {n} collegamenti ad altre cartelle; non sono stati seguiti."
        ),
        unreadable: plural!(
            "{n} cartella o file non si può leggere.",
            "{n} cartelle o file non si possono leggere."
        ),
        zip_count: "Lo ZIP dichiara un numero di file diverso da quello che contiene. Potrebbe essere incompleto; lo scarichi di nuovo.",
        zip_password: plural!(
            "{n} file dello ZIP ha una password. Estragga lo ZIP con la password e trascini la cartella.",
            "{n} file dello ZIP hanno una password. Estragga lo ZIP con la password e trascini la cartella."
        ),
        zip_corrupt: plural!(
            "{n} file dello ZIP è danneggiato. Scarichi di nuovo lo ZIP.",
            "{n} file dello ZIP sono danneggiati. Scarichi di nuovo lo ZIP."
        ),
        zip_too_large: plural!(
            "{n} file dello ZIP è troppo grande per controllarlo.",
            "{n} file dello ZIP sono troppo grandi per controllarli."
        ),
        zip_outside: plural!(
            "{n} file dello ZIP punta fuori dalla sua cartella; non è stato aperto.",
            "{n} file dello ZIP puntano fuori dalla loro cartella; non sono stati aperti."
        ),
        zip_compression: say!(method; "Lo ZIP usa una compressione che Trasluz non sa leggere ({method}). Lo estragga e trascini la cartella."),
    },
    general: General {
        missing_slices: "mancano sezioni in mezzo.",
        nonstandard: "non seguono la norma DICOM; qui si aprono, ma altri programmi possono rifiutarle.",
        missing_numbers: "dalla numerazione, forse mancano immagini.",
        irregular_spacing: "le sezioni non sono a distanze uguali.",
        truncated: "ci sono immagini troncate.",
        corrupt: "ci sono immagini danneggiate.",
        no_image_inside: "ci sono file che risultano essere immagini ma non ne contengono nessuna.",
        corrupt_frames: "ci sono immagini danneggiate; le altre dei loro file si aprono.",
        unreadable: "ci sono file che non si possono leggere.",
        lost_data: "ci sono immagini che sembrano aver perso una parte.",
        blank: "ci sono immagini vuote.",
        no_geometry: "Trasluz non trova la posizione delle immagini nel corpo; non può usarle in 3D.",
        lossy: "sono state salvate con una compressione che perde dettagli.",
        unsupported: "usano un formato che Trasluz non sa leggere; potrebbero essere buone.",
        unordered: "i file si leggono, ma non formano una serie ordinata.",
        no_rescale: "ci sono immagini TAC che non dicono come convertire i loro valori in unità Hounsfield.",
        uneven_rescale: "ci sono immagini con un'altra scala di valori rispetto al resto della loro serie.",
        objects_of_another: "ci sono referti o annotazioni di un altro paziente.",
        objects_unclear: "ci sono referti o annotazioni che potrebbero essere di un altro paziente.",
        other: "hanno lo stesso avviso; guardi ogni serie.",
    },
    impact: Impact {
        missing_slices: plural!("manca {n} sezione", "mancano {n} sezioni"),
        irregular_spacing: "le sezioni non sono a distanze uguali",
        lost_data: plural!(
            "{n} immagine ha perso una parte",
            "{n} immagini hanno perso una parte"
        ),
        blank: plural!("{n} immagine è vuota", "{n} immagini sono vuote"),
        not_open: plural!("{n} immagine non si apre", "{n} immagini non si aprono"),
        affected: say!(reasons; "Per il dentista o il tecnico: {reasons}; la ricostruzione in 3D può venire male."),
        coarse: say!(mm; "Si può montare in 3D, ma con poco dettaglio: c'è una sezione ogni {mm} mm."),
        good: "Va bene per lavorare in 3D.",
    },
    study: StudyTexts {
        fine: "Non ho trovato problemi in questo esame.",
        nothing_opens: "Non si apre nessuna immagine di questo esame.",
        blank: plural!(unnumbered
            "L'unica immagine di questo esame che si apre è vuota.",
            "Le immagini di questo esame che si aprono sono vuote."
        ),
        see_notes: "Si può usare; guardi gli avvisi di ogni serie.",
    },
    advice: Advice {
        try_another_program: "Provi ad aprire la copia con un altro programma (vedi sotto) prima di chiederne un'altra.",
        expected_images: "Se si aspettava delle immagini, controlli di aver dato la cartella, il disco o lo ZIP intero. Se è così, chieda all'ospedale anche le immagini.",
        someone_else: "Ci sono immagini di un'altra persona: non condivida questa copia e avvisi chi gliel'ha data.",
        someone_elses_report: "C'è un referto o un altro file di un'altra persona: non condivida questa copia e avvisi chi gliel'ha data.",
        clean_the_disc: "Se è un disco, lo pulisca e riprovi, oppure provi su un altro computer.",
        ask_for_another: "Chieda un'altra copia alla clinica o all'ospedale che gliel'ha data. Può inviare questo testo:",
        give_the_copy: "Trascini la cartella, il disco o lo ZIP che le hanno dato in ospedale. Di solito contiene una cartella chiamata DICOM o un file chiamato DICOMDIR.",
        request: say!(problems; "Oggetto: Ho bisogno di un'altra copia del mio esame

Buongiorno,

la copia del mio esame che mi avete dato non va bene. Potete darmene un'altra completa, su un disco nuovo o da scaricare?

Nome: ____________________
Data dell'esame: ____________________

Che cosa non va nella copia:
{problems}

Per il vostro reparto tecnico: per favore, esportate tutti i file DICOM originali, con il loro DICOMDIR se sono su un disco.

Grazie."),
    },
    viewing: Viewing {
        here: "Per vedere tutte le immagini, trascini questa stessa copia su Trasluz: si aprono nel browser di questo computer e non viene inviato nulla.",
        not_all: "Trasluz non può mostrare tutte le immagini di questa copia; un altro programma forse sì.",
        own_viewer_3d: "La copia contiene programmi; di solito è il suo visualizzatore, che forse la mostra anche in 3D. Se si fida di chi gliel'ha data, lo apra su un computer con Windows.",
        own_viewer: "La copia contiene programmi; di solito è il suo visualizzatore. Se si fida di chi gliel'ha data, è la cosa più semplice: lo apra su un computer con Windows.",
        free_viewers: "Visualizzatori gratuiti per uso personale: MicroDicom (Windows) e Weasis (Windows, Mac e Linux). Ne installi uno e apra con esso questa stessa cartella; se è uno ZIP, prima lo estragga.",
        three_d_one: "Per lavorare in 3D: 3D Slicer (gratuito), con la serie di tipo «Volume 3D».",
        three_d_several: "Per lavorare in 3D: 3D Slicer (gratuito), con la serie indicata come «Migliore per il 3D».",
    },
    viewer: viewer::TEXTS,
    uptake: Uptake {
        without: say!(why; "Senza SUV: {why}"),
        missing: say!(what; "i file non dicono {what}, o non si riesce a leggere."),
        wrong: say!(what, value; "non può essere vero ciò che i file dicono di {what}: {value}."),
        other_units: say!(units; "i valori sono in {units} (Units), e non in Bq/ml."),
        not_by_weight: "i file hanno una captazione che non è per peso corporeo (SUVType).",
        no_attenuation: "le immagini non sono corrette per l'attenuazione (manca ATTN in CorrectedImage).",
        no_decay: "le immagini non sono corrette per il decadimento (manca DECY in CorrectedImage).",
        other_moment: say!(moment; "il decadimento è corretto a un momento che non si conosce (DecayCorrection: {moment})."),
        several_injections: "c'è più di un'iniezione, e i file non dicono quale si vede.",
        two_injection_times: "i file dicono due ore di iniezione diverse (RadiopharmaceuticalStartTime e RadiopharmaceuticalStartDateTime).",
        far_apart: say!(injection, series; "l'iniezione ({injection}) non è nelle 24 ore prima della serie ({series})."),
        acquired_apart: "alcune immagini sono state fatte prima dell'ora della loro serie, o più di un giorno dopo (AcquisitionTime e SeriesTime).",
        decay: say!(said, expected; "il decadimento che l'apparecchio ha corretto (DecayFactor {said}) non è quello delle sue ore (con AcquisitionTime e SeriesTime risulta {expected})."),
        philips_disagrees: "i fattori privati di Philips, (7053,1000) e (7053,1009), non portano allo stesso risultato della dose, del peso e delle ore.",
        slices_differ: "non tutte le immagini danno la stessa dose, lo stesso peso o le stesse ore.",
        units: "le unità",
        rescale: "la scala dei valori",
        weight: "il peso del paziente",
        injection: "che cosa è stato iniettato",
        dose: "la dose",
        half_life: "l'emivita",
        injection_time: "l'ora dell'iniezione",
        decay_correction: "a quale momento è corretto il decadimento",
        series_time: "il giorno e l'ora della serie",
        acquisition_time: "l'ora delle immagini",
        philips_factors: "i fattori privati di Philips",
    },
    limits: Limits {
        not_a_device: "Non è un dispositivo medico",
        medical: "Non è un dispositivo medico né un parere medico.",
        no_interpretation: "Non dice nulla sulla sua salute: controlla solo i file.",
        completeness: "Se manca una serie intera, o mancano immagini all'inizio o alla fine di una serie, non si può sapere: non è possibile confermare che ci sia tutto.",
        integrity: "Che un'immagine si apra non garantisce che sia intatta: DICOM non contiene nessuna somma di controllo. Cerco vuoti pieni di zeri, che è ciò che lascia una copia interrotta o un disco rovinato, ma non posso vedere un vuoto in una zona che era già nera, né dati sostituiti da altri.",
        privacy: "Nomi, testi e nomi dei file non vengono scritti.",
        privacy_free_text: "Testi, nomi dei file e UID sono mostrati come sono nella copia: possono contenere il nome o altri dati del paziente. I campi di nome, numero e data di nascita non vengono scritti.",
        thumbnails: "Le miniature possono avere del testo impresso nell'immagine stessa, come il nome.",
    },
    page: PageTexts {
        title: "Controllo della sua copia",
        what_is_wrong: "Che cosa non va",
        what_to_do: "Che cosa fare",
        good_to_know: "Buono a sapersi",
        how_to_see: "Come vedere le immagini",
        inside: "Che cosa c'è dentro",
        what_a_series_is: "Ogni serie è un gruppo di immagini prese di seguito. In una TAC o in una risonanza ogni immagine è una sezione: una fetta sottile del corpo.",
        no_preview: "Nessuna anteprima",
        best_for_3d: "Migliore per il 3D",
        and_more: say!(n; "… e altri {n}."),
        with_problems: say!(n; " ({n} con problemi)"),
        see_series: plural!(only "Vedi la serie", "Vedi le {n} serie"),
        request_label: "Testo per chiedere un'altra copia",
        copy: "Copia la richiesta",
        copied: "Copiato",
        copy_failed: "Non è stato possibile copiare: selezioni il testo e prema Ctrl+C.",
        technical: "Dettagli tecnici",
        index_counts: say!(named, present; "il DICOMDIR ne cita {named}, di cui {present} presenti"),
        missing: "Mancano (secondo il DICOMDIR):",
        unlisted: "Ci sono, ma non nel DICOMDIR:",
        zip_not_opened: "File dello ZIP non aperti:",
        not_dicom: "File che non sono DICOM:",
        keep_private: "Questo rapporto contiene immagini del paziente. Lo conservi e lo condivida come un documento medico.",
    },
    inputs: Inputs {
        not_found: "Non trovo quella cartella o quel file. Se è un disco, controlli che sia ancora inserito.",
        no_permission: "Il sistema non mi lascia leggere quella cartella. La copi sul desktop e trascini la copia.",
        unreadable: "Non sono riuscito a leggerlo. Se è un disco, lo pulisca e riprovi, oppure provi su un altro computer.",
        other_archive: "Non posso leggere questo tipo di archivio (.rar, .7z, .iso…). Lo estragga (un .iso si apre con un doppio clic) e trascini la cartella.",
        shortcut: "Questo è un collegamento. Trascini la cartella vera.",
        link: "Questo è un collegamento a un'altra cartella. Trascini la cartella vera.",
        single_image: "Questo è un solo file di immagine. Trascini la cartella intera.",
        not_a_study: "Questo non è un esame. Trascini la cartella, il disco o lo ZIP che le hanno dato.",
        not_really_zip: "Il file si chiama .zip, ma non lo è. Lo scarichi di nuovo.",
        zip_incomplete: "Lo ZIP è incompleto. Lo scarichi di nuovo.",
        zip_damaged: "Lo ZIP è danneggiato. Lo scarichi di nuovo.",
        zip_too_big: "Lo ZIP è troppo grande per leggerlo così. Lo estragga e trascini la cartella.",
        zip_multi_part: "Lo ZIP è diviso in più parti. Lo estragga e trascini la cartella.",
        too_many_files: "Ci sono troppi file. Trascini solo la cartella dell'esame.",
        cannot_save_report: "Non sono riuscito a salvare il rapporto. Controlli che ci sia spazio sul disco rigido e che possa scrivere in quella cartella.",
        unfinished: say!(detail; "Non sono riuscito a finire il controllo. ({detail})"),
    },
    console: Console {
        looking: "Cerco i file…",
        checking: say!(done, total, percent; "Controllo {done}/{total} ({percent})"),
        time_left: say!(seconds; ", mancano circa {seconds} s"),
        preparing: "Preparo il rapporto…",
        saved_in: "Rapporto salvato in:",
        keep_private: "Contiene immagini del paziente: lo conservi e lo condivida come un documento medico.",
        cannot_open: "Non sono riuscito ad aprirlo: lo cerchi in quella cartella e faccia doppio clic.",
        viewing: "Le immagini sono aperte nel browser. Non chiuda questa finestra mentre le guarda.",
        address: "Se non le vede, copi questo indirizzo nel browser di questo computer:",
        intro: "Questo programma controlla la copia di un esame medico (TAC, risonanza,
radiografia…) che le hanno dato su un disco, in una cartella o come ZIP.

Come si usa:
  - Trascini la cartella, il disco o lo ZIP in questa finestra e prema Invio.
  - Oppure, la prossima volta, lo lasci cadere sull'icona del programma.

Non cambia nulla nella copia e non invia nulla su Internet.",
        another: "Per controllare un'altra copia, la trascini qui e prema Invio. Per finire, chiuda la finestra.",
        nothing_received:
            "Non è arrivato nulla. Trascini la cartella, il disco o lo ZIP in questa finestra
e prema Invio. Per finire, prema di nuovo Invio.",
        goodbye: "È tutto. Arrivederci.",
        press_to_close: "Prema Invio per chiudere questa finestra.",
        several_things: "Ha trascinato più cose. Ne trascini solo una: la cartella, il disco o lo ZIP.",
        copy_of: say!(n, total; "Copia {n} di {total}"),
        results_of: say!(n; "Risultati delle {n} copie, a cominciare dal peggiore"),
        reports_folder: "rapporti",
        report_file: "rapporto",
    },
    cli: Cli {
        what_to_check: "Dica che cosa vuole controllare: trasluz doctor <cartella, disco o ZIP>",
        true_or_false: say!(option; "L'opzione {option} accetta solo «true» o «false»."),
        not_understood: say!(text; "Non capisco «{text}». Se è un percorso con spazi, lo metta tra virgolette."),
        needs_a_value: say!(option; "Manca il valore dell'opzione {option}."),
        languages: say!(codes; "L'opzione --lang accetta solo una di queste lingue: {codes}."),
        no_such_option: say!(option; "L'opzione {option} non esiste."),
        one_copy_only: say!(option; "L'opzione {option} vale solo per una copia."),
        repeated: say!(option; "L'opzione {option} è ripetuta."),
        required: say!(option; "Manca l'opzione {option}."),
        no_such_command: say!(command; "Il comando «{command}» non esiste."),
        needs_a_folder: say!(command; "«{command}» ha bisogno di una cartella, e una sola."),
        only_folders: say!(command; "«{command}» legge solo cartelle. Se quello è uno ZIP, lo decomprima prima, oppure lo controlli intero con «trasluz doctor»."),
        needs_a_file: say!(command; "«{command}» ha bisogno di un file DICOM."),
        whole_number: say!(option, text; "{option} deve essere un numero intero, 0 o più, non «{text}»."),
        positive_number: say!(option, text; "{option} deve essere un numero intero, 1 o più, non «{text}»."),
        at_most: say!(option, limit; "{option} accetta al massimo {limit}."),
        bad_voxel: say!(text; "--voxel deve avere tre numeri interi, x,y,z, non «{text}»."),
        bad_point: say!(text; "--point deve avere tre numeri in mm, x,y,z, non «{text}»."),
        above_zero: say!(option, text; "{option} deve essere un numero maggiore di 0, come 12.5, non «{text}»."),
        one_middle: "Dica dov'è il centro della sfera con --voxel o con --point, uno dei due.",
        one_threshold: "Dia --percent o --suv, ma non entrambi. Senza nessuno dei due si conta tutta la sfera.",
        pet_only: "In quella serie non si può misurare nessun volume: serve una PET con SUV, le cui sezioni siano tutte alla stessa distanza ed entrino in memoria.",
        pet_other_slices: "Non si misura nessun volume: le sezioni di quella serie non sono le stesse se si contano le cartelle che ci sono dentro. Metta la serie in una cartella tutta sua.",
        pet_unreadable: "Non si misura nessun volume: qualche sezione non si è potuta rileggere, o non è quella che è stata controllata.",
        pet_outside: "Non c'è nessun numero: una parte della sfera esce dalle immagini. Ne chieda una più piccola, o in un altro punto.",
        pet_missing: "Non c'è nessun numero: manca una sezione dentro la sfera.",
        pet_too_many: "Non c'è nessun numero: la sfera ha troppi voxel. Ne chieda una più piccola.",
        pet_empty: "Non c'è nulla da contare: nessun voxel ha il centro dentro la sfera, o nulla vi capta.",
        pet_below: say!(suv; "Non c'è nulla da contare: nulla nella sfera arriva a SUV {suv}."),
        bad_plane: say!(text; "--plane deve essere axial, coronal o sagittal, non «{text}»."),
        bad_window: say!(text; "--window deve avere un centro e una larghezza maggiore di 0, come 40,400, non «{text}»."),
        one_of: say!(option, words, text; "{option} deve essere {words}, non «{text}»."),
        no_color_mip: "Non esiste la MIP di una serie a colori: solo di immagini in scala di grigi.",
        nifti_all_or_one: "Dia --series per una sola o --all per tutte quelle della cartella, ma non entrambe.",
        nifti_all_done: say!(saved, refused; "Serie salvate: {saved}. Non salvate: {refused}. Il JSON dice perché."),
        nifti_earlier: say!(count; "File che erano già nella cartella e non sono di questa volta: {count}. Possono essere di un'altra persona. Il JSON li elenca in earlier_files."),
        nifti_name: "Il nome in --out deve finire in .nii o, per salvarlo compresso, in .nii.gz.",
        nifti_there: say!(path; "{path} esiste già e non è stato toccato. Dia un altro nome in --out o, per sostituirlo, aggiunga --force."),
        nifti_no_volume: "Non si può salvare come NIfTI: servono almeno due sezioni, in scala di grigi, che dicano dove sono nel paziente.",
        nifti_uneven: "Non si può salvare come NIfTI: manca qualche sezione, o non sono a distanze uguali. Quel file non ha modo di dirlo, e non si inventa nulla per riempirlo.",
        nifti_too_large: "Non si può salvare come NIfTI perché sarebbe troppo grande. Questo formato ammette al massimo 32767 pixel o sezioni per lato.",
        nifti_tilted: say!(degrees; "Non è ancora stato salvato come NIfTI: lo scanner era inclinato di {degrees}°, e le sezioni non salgono dritte. Un file così non si apre in ITK, e in altri programmi si vede storto. Dica che cosa preferisce: con --tilt resample ogni sezione viene spostata nel suo piano fino a stare sopra le altre, con i valori interpolati; con --tilt matrix i voxel restano come sono e lo dice solo la matrice del file."),
        nifti_no_philips_scale: "Non si può salvare con la scala di Philips: qualche sezione non ce l'ha, in (2005,100E) e (2005,100D), o non concorda con la scala dello standard. Senza --scale philips si salva con quest'ultima.",
        outside: say!(point, size; "Il punto {point} è fuori dalla serie, che misura {size}."),
        no_such_slice: say!(index, last; "Non c'è nessuna sezione {index}: vanno da 0 a {last}."),
        series_not_found: say!(series; "Non trovo la serie {series} in quella cartella. «trasluz series» elenca quelle che ci sono."),
        series_skipped: say!(series, reason; "La serie {series} non si può usare. Dettaglio tecnico, in inglese: {reason}"),
        series_of_several: say!(series; "La serie {series} ha immagini di più di una persona, e non vengono riunite in un volume. Metta i file di ogni persona in una cartella a parte e ne usi una sola."),
        series_split: say!(series, parts; "La serie {series} è divisa in più serie. Ne scelga una: {parts}"),
        series_unreadable: say!(series, file; "La serie {series} sarebbe incompleta: non si può leggere il suo file {file}."),
        files_changed: "I file non sono quelli di un momento fa: nel frattempo sono stati cambiati, o c'è un altro disco. Possono essere di un'altra persona, quindi non se ne è fatto nulla. Riprovi senza cambiare nulla.",
        cannot_write: say!(path; "Non sono riuscito a scrivere {path}. Controlli che la cartella esista e che possa scriverci."),
        technical: say!(detail; "Non è stato possibile farlo. Dettaglio tecnico, in inglese: {detail}"),
        warning: "avviso",
        covered: say!(count; "Valori coperti, perché possono dire chi è il paziente o non sono conosciuti: {count}. Con --show-free-text si vedono."),
    },
    help: Help {
        usage: "Uso",
        copy: "cartella, disco o ZIP",
        folder: "cartella",
        open: "Controlla la copia di un esame e apre le sue immagini e il rapporto.",
        doctor: "Lo stesso controllo, scegliendo dove salvarlo.",
        batch: "Più copie in una volta: una riga di JSON per ognuna, e una tabella con dove sono e che cosa è stato trovato. Il codice di uscita è il peggiore, in quest'ordine: 3, 1, 2, 5, 4, 6, 0. Alla fine dice quante ce ne sono di ognuno.",
        series: "Elenca le serie della cartella, in JSON. Il codice di uscita è 5 se non ce n'è nessuna utilizzabile.",
        slice: "Salva una sezione come immagine PNG.",
        mip: "Salva una proiezione di massima intensità come immagine PNG.",
        probe: "Dà il valore e la posizione di un punto, in JSON.",
        pet_volume: "Misura una sfera di una PET con SUV come il visualizzatore e con gli stessi numeri, in JSON: volume, SUVmax e dov'è, SUVmean, SUVpeak e TLG. Tutta, o ciò che arriva a una parte del suo SUVmax (--percent 41) o a un SUV (--suv 2.5). Non la usi per decidere una cura.",
        file: "file",
        nifti: "Salva una serie come file NIfTI, compresso se il nome finisce in .nii.gz, con i suoi valori e il suo posto nel paziente. Se lo scanner era inclinato, --tilt dice che cosa fare; --scale philips dà i valori del produttore in una risonanza di Philips. Un file che esiste già viene sostituito solo con --force.",
        nifti_all: "Salva in un'altra cartella tutte le serie che possono essere un file NIfTI, con il numero che dà loro doctor e senza nulla del paziente nei nomi. Il JSON dice quali sono state salvate e perché le altre no. Il codice di uscita è 1 se un file esisteva già o non si è potuto scrivere, 5 se non ne è stata salvata nessuna e 6 se manca qualche serie di sezioni.",
        tags: "Elenca gli elementi di un file DICOM. Ciò che può dire chi è il paziente è coperto: con --show-free-text si vede tutto, anche i nomi.",
        mcp: "Offre la cartella ad assistenti di IA tramite MCP, in inglese.",
        lang: "Lingua dei messaggi. Senza, quella del sistema.",
        exit_codes: "Codice di uscita di «doctor»",
        not_done: "Non è stato possibile fare il controllo",
        no_volume: "Va bene per guardarlo, ma alcune sezioni non formano un volume intero e gli altri comandi non le accettano («volume_code» di ogni serie)",
    },
};
