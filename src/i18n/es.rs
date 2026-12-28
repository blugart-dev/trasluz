//! Spanish.

use super::catalog::*;

mod viewer;

pub(super) static CATALOG: Catalog = Catalog {
    tagline: "Trasluz: compruebe sus imágenes médicas",
    numbers: Numbers {
        zero_is_singular: false,
        group_from: 10_000,
        group: '\u{a0}',
        decimal: ",",
        percent: "\u{a0}%",
    },
    words: Words {
        images: plural!("{n} imagen", "{n} imágenes"),
        images_of: plural!(total; "{n} de {total} imágenes", "{n} de {total} imágenes"),
        series: plural!("{n} serie", "{n} series"),
        more_series: plural!("{n} serie más", "{n} series más"),
        studies: plural!("{n} estudio", "{n} estudios"),
        files: plural!("{n} archivo", "{n} archivos"),
        // "e" before the sound "i".
        and: |next| if next.starts_with('i') { "e" } else { "y" },
        or: |next| match next {
            // "u" before the sound "o": "7 u 8".
            "11" => "u",
            _ if next.starts_with(['o', 'ó', '8']) => "u",
            _ => "o",
        },
        labelled: say!(label, text; "{label}: {text}"),
        other_series: "otras",
        other_numbers: "otros",
        file: say!(n; "archivo {n}"),
        missing_file: say!(n; "archivo que falta {n}"),
        unlisted_image: say!(n; "imagen no listada {n}"),
        study: say!(n; "Estudio {n}"),
        patient: say!(n; "Paciente {n}"),
        patient_inside: say!(n; "paciente {n}"),
        maybe_same_patient: say!(n, other; "Paciente {n} (puede ser la misma persona que el paciente {other})"),
        maybe_another: say!(n; "Paciente {n} (puede ser la misma persona que otro)"),
        patient_not_stated: "Paciente no indicado",
        several_patients: "Imágenes de más de un paciente",
        series_number: say!(n; "Serie {n}"),
        numbers: say!(list; "n.º {list}"),
        unknown: "desconocida",
        folder: "carpeta",
        zip: "ZIP",
        undetermined: "no se puede determinar",
    },
    status: StatusTexts {
        ok: "Completo hasta donde se puede comprobar",
        notice: "Se puede usar, con avisos",
        problem: "Se puede usar, con problemas",
        unusable: "No se puede usar",
        unchecked: "No se ha podido comprobar",
        no_studies: "No hay estudios aquí",
    },
    roles: Roles {
        volume: "Volumen 3D",
        localizer: "Localizador",
        derived: "Serie derivada",
        single: "Imagen única",
        color: "Serie en color",
        loose: "Imágenes sueltas",
        unordered: "Imágenes sin orden 3D",
        blank: "Vacía",
        unusable: "No se abre",
    },
    not_for_3d: NotFor3d {
        localizer: "Es la imagen de referencia con la que el técnico planifica la prueba; no sirve para 3D.",
        derived: "Está calculada a partir de otra serie; para 3D es mejor la original, si está.",
        single: "Es una sola imagen; no sirve para 3D.",
        color: "Son imágenes en color; se ven una a una, no en 3D.",
        loose: "Se ven una a una. Trasluz no encuentra su posición en el cuerpo, así que no las puede usar en 3D.",
        unordered: "Los archivos se leen, pero no forman una serie ordenada; no sirve para 3D tal como está.",
        blank: "Está vacía, así que no sirve para 3D.",
        unusable: "No se puede usar en 3D.",
        clips: plural!(
            "Aquí hay {n} vídeo: se reproduce, no se usa en 3D.",
            "Aquí hay {n} vídeos: se reproducen, no se usan en 3D."
        ),
    },
    modalities: Modalities {
        ct: "TAC",
        mr: "RM",
        ultrasound: "Ecografía",
        pet: "PET",
        nuclear: "Gammagrafía",
        xray: "Radiografía",
        mammogram: "Mamografía",
        fluoroscopy: "Fluoroscopia",
        capture: "Captura secundaria",
        other: "Imagen médica",
    },
    body: BodyParts {
        scan_of: say!(scan, part; "{scan} de {part}"),
        abdomen: "abdomen",
        abdomen_pelvis: "abdomen y pelvis",
        ankle: "tobillo",
        arm: "brazo",
        bladder: "vejiga",
        brain: "cerebro",
        breast: "mama",
        chest: "tórax",
        cervical_spine: "columna cervical",
        elbow: "codo",
        femur: "fémur",
        foot: "pie",
        hand: "mano",
        head: "cabeza",
        head_neck: "cabeza y cuello",
        heart: "corazón",
        hip: "cadera",
        kidney: "riñón",
        knee: "rodilla",
        liver: "hígado",
        lumbar_spine: "columna lumbar",
        lung: "pulmón",
        neck: "cuello",
        pelvis: "pelvis",
        prostate: "próstata",
        sacrum: "sacro",
        shoulder: "hombro",
        spine: "columna",
        thoracic_spine: "columna dorsal",
        thyroid: "tiroides",
        ureter: "uréter",
        urethra: "uretra",
        uterus: "útero",
        wrist: "muñeca",
    },
    compressions: Compressions {
        encapsulated: "sin compresión encapsulada",
        rle: "RLE sin pérdida",
        jpeg_baseline: "JPEG básico",
        jpeg_extended: "JPEG extendido secuencial",
        jpeg_lossless: "JPEG sin pérdida",
        jpeg_lossless_14: "JPEG sin pérdida proceso 14",
        jpeg_lossless_sv1: "JPEG sin pérdida SV1",
        jpeg_ls_lossless: "JPEG-LS sin pérdida",
        jpeg_ls_near: "JPEG-LS casi sin pérdida",
        j2k_lossless: "JPEG 2000 sin pérdida",
        j2k_part_2: "JPEG 2000 Parte 2",
        jpip: "JPIP referenciado",
        jpip_deflate: "JPIP referenciado con DEFLATE",
        mpeg2_main: "MPEG2 perfil principal / nivel principal",
        mpeg2_high: "MPEG2 perfil principal / nivel alto",
        h264_high: "MPEG-4 AVC/H.264 perfil alto / nivel 4.1",
        h264_bd: "MPEG-4 AVC/H.264 perfil alto compatible con BD / nivel 4.1",
        h264_2d: "MPEG-4 AVC/H.264 perfil alto / nivel 4.2 para vídeo 2D",
        h264_3d: "MPEG-4 AVC/H.264 perfil alto / nivel 4.2 para vídeo 3D",
        h264_stereo: "MPEG-4 AVC/H.264 perfil alto estéreo / nivel 4.2",
        hevc_main: "HEVC/H.265 perfil principal / nivel 5.1",
        hevc_main_10: "HEVC/H.265 perfil principal 10 bits / nivel 5.1",
        htj2k_lossless: "JPEG 2000 de alto rendimiento sin pérdida",
        htj2k_rpcl: "JPEG 2000 de alto rendimiento con RPCL",
        htj2k: "JPEG 2000 de alto rendimiento",
    },
    files: Files {
        autorun: "archivo de inicio automático",
        viewer: "programa o visor",
        pdf: "documento PDF",
        jpeg: "imagen JPEG",
        text: "documento de texto",
        archive: "ZIP",
        system: "archivo del sistema",
        other: "otro archivo",
        empty: "archivo vacío",
        truncated: "archivo cortado",
        zeroed: "archivo en blanco",
        unrecognized: "archivo irreconocible",
        is_empty: "Está vacío; debería ser una imagen.",
        is_cut: "Está cortado; debería ser una imagen.",
        is_zeroed: "Está relleno de ceros; debería ser una imagen.",
        is_unrecognized: "Su contenido es irreconocible; debería ser una imagen.",
        is_archive: "Es un ZIP dentro de la copia; su contenido no se ha comprobado.",
        is_normal: "Es normal que esté; no es una imagen médica.",
        image_truncated: "Está cortado.",
        image_corrupt: "Está dañado.",
        no_image_inside: "Dice ser una imagen, pero no lleva ninguna dentro.",
        image_unreadable: "No se puede leer.",
        image_compression: "Trasluz no sabe leer su compresión.",
        image_unsupported: "Trasluz no sabe leer este tipo de imagen.",
        image_too_large: "Es demasiado grande para Trasluz.",
        not_an_image: "No contiene una imagen.",
        of_another_patient: "Es de otro paciente que las imágenes.",
        maybe_of_another: "Puede ser de otro paciente que las imágenes.",
        lost_a_part: "Se abre, pero parece que ha perdido una parte.",
        some_images_corrupt: "Una parte de sus imágenes está dañada.",
    },
    opens: Opens {
        none: "No se abre ninguna imagen.",
        the_only_one: "La imagen se abre bien.",
        all: say!(total; "Se abren las {total} imágenes."),
        some: plural!(total; "Se abre {n} de {total} imágenes.", "Se abren {n} de {total} imágenes."),
    },
    verdict: Verdict {
        of_the_study: "del estudio",
        of_the_studies: say!(n; "de los {n} estudios"),
        the_only_one: say!(of; "Se abre la única imagen {of}"),
        all: say!(total, of; "Se abren las {total} imágenes {of}"),
        some: plural!(total, of; "Se abre {n} de {total} imágenes {of}", "Se abren {n} de {total} imágenes {of}"),
        no_problems: say!(opens; "No he encontrado problemas. {opens}."),
        but_lost: plural!(
            ", pero {n} parece haber perdido una parte",
            ", pero {n} parecen haber perdido una parte"
        ),
        but_some_3d: "; alguna serie puede salir mal en 3D",
        but_3d: "; la reconstrucción en 3D puede salir mal",
        but_blank: plural!(unnumbered ", pero está vacía", ", pero están vacías"),
        nothing_opens: "No se abre ninguna imagen del estudio.",
        unchecked: "Trasluz no ha podido abrir las imágenes, pero puede que la copia esté bien.",
        no_images: "Esta copia no lleva imágenes que comprobar.",
    },
    findings: Findings {
        truncated: plural!(
            "{n} imagen está cortada: su archivo está incompleto.",
            "{n} imágenes están cortadas: sus archivos están incompletos."
        ),
        corrupt: plural!(
            "{n} imagen está dañada y no se puede abrir.",
            "{n} imágenes están dañadas y no se pueden abrir."
        ),
        no_image_inside: plural!(
            "{n} archivo dice ser una imagen, pero no lleva ninguna dentro.",
            "{n} archivos dicen ser imágenes, pero no llevan ninguna dentro."
        ),
        unknown_series: plural!(unnumbered
            "No se sabe de qué serie es.",
            "No se sabe de qué series son."
        ),
        unreadable: plural!(
            "{n} archivo no se puede leer del disco.",
            "{n} archivos no se pueden leer del disco."
        ),
        too_large: plural!(
            "{n} archivo es demasiado grande para que Trasluz lo compruebe; puede que esté bien.",
            "{n} archivos son demasiado grandes para que Trasluz los compruebe; puede que estén bien."
        ),
        unsupported: plural!(
            "{n} imagen usa un formato que Trasluz no sabe leer; puede que esté bien.",
            "{n} imágenes usan un formato que Trasluz no sabe leer; puede que estén bien."
        ),
        compression: plural!(name;
            "{n} imagen usa una compresión que Trasluz no sabe leer ({name}); puede que esté bien.",
            "{n} imágenes usan una compresión que Trasluz no sabe leer ({name}); puede que estén bien."
        ),
        corrupt_frames: plural!(
            "{n} imagen está dañada y no se puede abrir; las demás de su archivo sí se abren.",
            "{n} imágenes están dañadas y no se pueden abrir; las demás de sus archivos sí se abren."
        ),
        lost_data: plural!(
            "{n} imagen se abre, pero parece que ha perdido una parte: hay un hueco en sus datos.",
            "{n} imágenes se abren, pero parece que han perdido una parte: hay huecos en sus datos."
        ),
        nonstandard: plural!(what;
            "{n} imagen no sigue la norma DICOM ({what}); aquí se abre, pero otros programas pueden rechazarla.",
            "{n} imágenes no siguen la norma DICOM ({what}); aquí se abren, pero otros programas pueden rechazarlas."
        ),
        no_file_header: "sin la cabecera del archivo",
        implicit_unsaid: "con los datos escritos de otra forma que la que dice la cabecera",
        no_modality: "sin el tipo de prueba",
        no_series: "sin decir su serie",
        wrong_high_bit: "con los bits mal descritos",
        zero_spacing: "con escala cero",
        extra_bytes: "con datos de sobra",
        blank_all: plural!(only
            "La imagen está vacía: toda de un solo tono.",
            "Todas las imágenes ({n}) están vacías: de un solo tono."
        ),
        blank_ends: plural!(
            "{n} imagen del extremo está vacía; suele ser normal.",
            "{n} imágenes de los extremos están vacías; suele ser normal."
        ),
        blank_between: plural!(
            "{n} imagen está vacía (toda de un solo tono) entre otras que no lo están.",
            "{n} imágenes están vacías (de un solo tono) entre otras que no lo están."
        ),
        blank_some: plural!(
            "{n} imagen está vacía: toda de un solo tono.",
            "{n} imágenes están vacías: de un solo tono."
        ),
        missing_slices: plural!(mm;
            "Falta {n} corte en medio de la serie (hay uno cada {mm} mm).",
            "Faltan {n} cortes en medio de la serie (hay uno cada {mm} mm)."
        ),
        irregular_spacing: "Los cortes no están a distancias iguales; pueden faltar imágenes.",
        lossy: "Las imágenes se guardaron con compresión que pierde detalle; para medir o para 3D es mejor la versión original.",
        lossy_color: "Las imágenes se guardaron con compresión que pierde algo de detalle; es lo habitual en las imágenes en color.",
        gantry_tilt: "El escáner estaba inclinado; algunos programas 3D deforman estas series si no lo corrigen.",
        duplicates: plural!(
            "{n} imagen está repetida, idéntica; no molesta.",
            "{n} imágenes están repetidas, idénticas; no molestan."
        ),
        no_geometry: plural!(
            "Trasluz no encuentra la posición en el cuerpo de {n} imagen; se ve, pero no se puede usar en 3D.",
            "Trasluz no encuentra la posición en el cuerpo de {n} imágenes; se ven, pero no se pueden usar en 3D."
        ),
        no_rescale: plural!(
            "{n} imagen de TAC no dice cómo pasar sus valores a unidades Hounsfield; las densidades que se midan en ella pueden ser falsas.",
            "{n} imágenes de TAC no dicen cómo pasar sus valores a unidades Hounsfield; las densidades que se midan en ellas pueden ser falsas."
        ),
        uneven_rescale: plural!(
            "{n} imagen usa otra escala de valores que el resto de la serie; sus densidades pueden ser falsas.",
            "{n} imágenes usan otra escala de valores que el resto de la serie; sus densidades pueden ser falsas."
        ),
        several_references: "Las imágenes de la serie dicen tener puntos de referencia distintos; puede que no estén alineadas entre sí.",
        several_people: "Las imágenes son de más de una persona.",
        same_position: "Hay varias imágenes distintas en la misma posición.",
        several_sizes: "Las imágenes tienen tamaños distintos.",
        several_directions: "Las imágenes están tomadas en direcciones distintas.",
        several_modalities: "Las imágenes son de tipos de prueba distintos.",
        several_scales: "Las imágenes tienen escalas distintas (milímetros por píxel).",
        too_large_for_3d: "La serie es demasiado grande para montarla en 3D aquí.",
        odd_positions: "Las posiciones de las imágenes no encajan entre sí.",
        impossible_direction: "Las imágenes dicen que sus filas y sus columnas no forman ángulo recto (90°), y eso no puede ser.",
        no_volume: "No se pueden juntar en un volumen.",
        zero_slope: plural!(
            "{n} imagen tiene una escala de valores de cero (RescaleSlope): todos sus valores son el mismo número.",
            "{n} imágenes tienen una escala de valores de cero (RescaleSlope): todos los valores de cada una son el mismo número."
        ),
        missing_numbers: plural!(list;
            "Por la numeración, puede que falte {n} imagen (número {list}), o que el hospital la descartara.",
            "Por la numeración, puede que falten {n} imágenes (números {list}), o que el hospital las descartara."
        ),
        numbered_in_steps: say!(step; "Las imágenes están numeradas de {step} en {step}: puede que falten las de en medio, o que la máquina las numerara así."),
        numbered_in_steps_contiguous: say!(step; "Las imágenes están numeradas de {step} en {step}, pero no quedan huecos entre los cortes; suele ser normal."),
        across_studies: "Esta serie está repartida entre dos estudios; algunos programas la mostrarán a trozos.",
        identity_unclear: say!(fields; "Los datos del paciente no coinciden en todas las imágenes ({fields}). Puede ser la misma persona, escrita de dos maneras, o dos personas; compruébelo."),
        identity_unknown: "Algunas imágenes no dicen lo bastante del paciente para saber si todas son de la misma persona; compruébelo.",
        several_patients: say!(fields; "Hay imágenes de más de un paciente (cambia: {fields})."),
        objects_of_another: plural!(fields;
            "{n} archivo que no es una imagen (un informe o unas marcas) es de otro paciente que las imágenes (cambia: {fields}).",
            "{n} archivos que no son imágenes (informes o marcas) son de otro paciente que las imágenes (cambia: {fields})."
        ),
        objects_unclear: plural!(fields;
            "Los datos del paciente de {n} archivo que no es una imagen (un informe o unas marcas) no coinciden con los de las imágenes ({fields}). Puede ser la misma persona, escrita de dos maneras, o dos personas; compruébelo.",
            "Los datos del paciente de {n} archivos que no son imágenes (informes o marcas) no coinciden con los de las imágenes ({fields}). Puede ser la misma persona, escrita de dos maneras, o dos personas; compruébelo."
        ),
        objects_unknown: plural!(
            "Se dice demasiado poco del paciente para saber si {n} archivo que no es una imagen (un informe o unas marcas) es de la misma persona que las imágenes; compruébelo.",
            "Se dice demasiado poco del paciente para saber si {n} archivos que no son imágenes (informes o marcas) son de la misma persona que las imágenes; compruébelo."
        ),
        patient_name: "nombre",
        patient_id: "número de paciente",
        birth_date: "fecha de nacimiento",
        accession_number: "número de petición",
    },
    copy: CopyFindings {
        damaged_files: plural!(
            "{n} archivo que debería ser una imagen está vacío, cortado o dañado.",
            "{n} archivos que deberían ser imágenes están vacíos, cortados o dañados."
        ),
        nested_zip: plural!(only
            "Dentro hay un ZIP con más imágenes, que no se han comprobado. Arrastre ese ZIP para comprobarlas.",
            "Dentro hay {n} ZIP con más imágenes, que no se han comprobado. Arrástrelos de uno en uno para comprobarlas."
        ),
        other_objects: plural!(
            "Hay {n} archivo DICOM que no es una imagen (un informe o unas marcas); es normal.",
            "Hay {n} archivos DICOM que no son imágenes (informes o marcas); es normal."
        ),
        damaged_objects: plural!(
            "{n} archivo DICOM que no es una imagen (un informe o unas marcas) está dañado.",
            "{n} archivos DICOM que no son imágenes (informes o marcas) están dañados."
        ),
        no_images: "Hay archivos de un estudio, pero ninguna imagen: solo informes, marcas, planes o dosis, que Trasluz no comprueba.",
        index_corrupt: plural!(only
            "El índice del disco (DICOMDIR) está dañado; algunos visores no abrirán el disco.",
            "{n} índices del disco (DICOMDIR) están dañados; algunos visores no abrirán el disco."
        ),
        index_missing: plural!(
            "Falta {n} archivo que el índice del disco (DICOMDIR) nombra.",
            "Faltan {n} archivos que el índice del disco (DICOMDIR) nombra."
        ),
        index_unlisted: plural!(
            "{n} imagen está en la copia pero no en el índice del disco (DICOMDIR); algunos visores no la mostrarán.",
            "{n} imágenes están en la copia pero no en el índice del disco (DICOMDIR); algunos visores no las mostrarán."
        ),
        index_outside: plural!(
            "El índice del disco (DICOMDIR) nombra {n} archivo fuera del disco; no se ha abierto.",
            "El índice del disco (DICOMDIR) nombra {n} archivos fuera del disco; no se han abierto."
        ),
        links: plural!(
            "Hay {n} enlace a otra carpeta; no se ha seguido.",
            "Hay {n} enlaces a otras carpetas; no se han seguido."
        ),
        unreadable: plural!(
            "{n} carpeta o archivo no se puede leer.",
            "{n} carpetas o archivos no se pueden leer."
        ),
        zip_count: "El ZIP dice contener un número de archivos distinto del que tiene. Puede estar incompleto; vuelva a descargarlo.",
        zip_password: plural!(
            "{n} archivo del ZIP tiene contraseña. Descomprímalo con ella y arrastre la carpeta.",
            "{n} archivos del ZIP tienen contraseña. Descomprímalo con ella y arrastre la carpeta."
        ),
        zip_corrupt: plural!(
            "{n} archivo del ZIP está dañado. Vuelva a descargar el ZIP.",
            "{n} archivos del ZIP están dañados. Vuelva a descargar el ZIP."
        ),
        zip_too_large: plural!(
            "{n} archivo del ZIP es demasiado grande para comprobarlo.",
            "{n} archivos del ZIP son demasiado grandes para comprobarlos."
        ),
        zip_outside: plural!(
            "{n} archivo del ZIP apunta fuera de su carpeta; no se ha abierto.",
            "{n} archivos del ZIP apuntan fuera de su carpeta; no se han abierto."
        ),
        zip_compression: say!(method; "El ZIP usa una compresión que Trasluz no sabe leer ({method}). Descomprímalo y arrastre la carpeta."),
    },
    general: General {
        missing_slices: "faltan cortes en medio.",
        nonstandard: "no siguen la norma DICOM; aquí se abren, pero otros programas pueden rechazarlas.",
        missing_numbers: "por la numeración, puede que falten imágenes.",
        irregular_spacing: "los cortes no están a distancias iguales.",
        truncated: "hay imágenes cortadas.",
        corrupt: "hay imágenes dañadas.",
        no_image_inside: "hay archivos que dicen ser imágenes y no llevan ninguna dentro.",
        corrupt_frames: "hay imágenes dañadas; las demás de sus archivos se abren.",
        unreadable: "hay archivos que no se pueden leer.",
        lost_data: "hay imágenes que parecen haber perdido una parte.",
        blank: "hay imágenes vacías.",
        no_geometry: "Trasluz no encuentra la posición de las imágenes en el cuerpo; no las puede usar en 3D.",
        lossy: "se guardaron con compresión que pierde detalle.",
        unsupported: "usan un formato que Trasluz no sabe leer; puede que estén bien.",
        unordered: "los archivos se leen, pero no forman una serie ordenada.",
        no_rescale: "hay imágenes de TAC que no dicen cómo pasar sus valores a unidades Hounsfield.",
        uneven_rescale: "hay imágenes con otra escala de valores que el resto de su serie.",
        objects_of_another: "hay informes o marcas de otro paciente.",
        objects_unclear: "hay informes o marcas que pueden ser de otro paciente.",
        other: "tienen el mismo aviso; mire cada serie.",
    },
    impact: Impact {
        missing_slices: plural!("falta {n} corte", "faltan {n} cortes"),
        irregular_spacing: "los cortes no están a distancias iguales",
        lost_data: plural!(
            "{n} imagen ha perdido una parte",
            "{n} imágenes han perdido una parte"
        ),
        blank: plural!("{n} imagen está vacía", "{n} imágenes están vacías"),
        not_open: plural!("{n} imagen no se abre", "{n} imágenes no se abren"),
        affected: say!(reasons; "Para el dentista o el técnico: {reasons}; la reconstrucción en 3D puede salir mal."),
        coarse: say!(mm; "Se puede montar en 3D, pero con poco detalle: hay un corte cada {mm} mm."),
        good: "Sirve para trabajar en 3D.",
    },
    study: StudyTexts {
        fine: "No he encontrado problemas en este estudio.",
        nothing_opens: "No se abre ninguna imagen de este estudio.",
        blank: plural!(unnumbered
            "La única imagen de este estudio que se abre está vacía.",
            "Las imágenes de este estudio que se abren están vacías."
        ),
        see_notes: "Se puede usar; mire los avisos de cada serie.",
    },
    advice: Advice {
        try_another_program: "Pruebe a abrir la copia con otro programa (vea más abajo) antes de pedir otra.",
        expected_images: "Si esperaba imágenes, compruebe que arrastró la carpeta, el disco o el ZIP entero. Si es así, pida al hospital también las imágenes.",
        someone_else: "Hay imágenes de otra persona: no comparta esta copia y avise a quien se la dio.",
        someone_elses_report: "Hay un informe u otro archivo de otra persona: no comparta esta copia y avise a quien se la dio.",
        clean_the_disc: "Si es un disco, límpielo y pruebe otra vez, o pruebe en otro ordenador.",
        ask_for_another: "Pida otra copia a la clínica u hospital que se la dio. Puede enviar este texto:",
        give_the_copy: "Arrastre la carpeta, el disco o el ZIP que le dieron en el hospital. Suele llevar dentro una carpeta llamada DICOM o un archivo llamado DICOMDIR.",
        request: say!(problems; "Asunto: Necesito otra copia de mi prueba de imagen

Hola:

La copia que me dieron de mi prueba no está bien. ¿Pueden darme otra completa, en un disco nuevo o para descargar?

Nombre: ____________________
Fecha de la prueba: ____________________

Qué le pasa a la copia:
{problems}

Para su equipo técnico: por favor, exporten todos los archivos DICOM originales, con su DICOMDIR si va en un disco.

Gracias."),
    },
    viewing: Viewing {
        here: "Para ver todas las imágenes, arrastre esta misma copia a Trasluz: se abren en el navegador de este ordenador y no se envía nada.",
        not_all: "Trasluz no puede enseñar todas las imágenes de esta copia; otro programa quizá sí.",
        own_viewer_3d: "La copia trae programas; suele ser su propio visor, que quizá también la muestre en 3D. Si se fía de quien se la dio, ábralo en un ordenador con Windows.",
        own_viewer: "La copia trae programas; suele ser su propio visor. Si se fía de quien se la dio, es lo más sencillo: ábralo en un ordenador con Windows.",
        free_viewers: "Visores gratuitos para uso personal: MicroDicom (Windows) y Weasis (Windows, Mac y Linux). Instale uno y abra con él esta misma carpeta; si es un ZIP, descomprímalo antes.",
        three_d_one: "Para trabajar en 3D: 3D Slicer (gratuito), con la serie de tipo «Volumen 3D».",
        three_d_several: "Para trabajar en 3D: 3D Slicer (gratuito), con la serie marcada como «Mejor para 3D».",
    },
    viewer: viewer::TEXTS,
    uptake: Uptake {
        without: say!(why; "Sin SUV: {why}"),
        missing: say!(what; "los archivos no dicen {what}, o no se puede leer."),
        wrong: say!(what, value; "no puede ser lo que los archivos dicen de {what}: {value}."),
        other_units: say!(units; "los valores están en {units} (Units), y no en Bq/ml."),
        not_by_weight: "los archivos traen una captación que no es por peso corporal (SUVType).",
        no_attenuation: "las imágenes no están corregidas por atenuación (falta ATTN en CorrectedImage).",
        no_decay: "las imágenes no están corregidas por desintegración (falta DECY en CorrectedImage).",
        other_moment: say!(moment; "la desintegración está corregida a un momento que no se conoce (DecayCorrection: {moment})."),
        several_injections: "hay más de una inyección, y los archivos no dicen cuál es la que se ve.",
        two_injection_times: "los archivos dicen dos horas de inyección distintas (RadiopharmaceuticalStartTime y RadiopharmaceuticalStartDateTime).",
        far_apart: say!(injection, series; "la inyección ({injection}) no está en las 24 horas anteriores a la serie ({series})."),
        acquired_apart: "algunas imágenes se hicieron antes de la hora de su serie, o más de un día después (AcquisitionTime y SeriesTime).",
        decay: say!(said, expected; "la desintegración que corrigió el equipo (DecayFactor {said}) no es la de sus horas (con AcquisitionTime y SeriesTime sale {expected})."),
        philips_disagrees: "los factores privados de Philips, (7053,1000) y (7053,1009), no llevan a lo mismo que la dosis, el peso y las horas.",
        slices_differ: "no todas las imágenes dan la misma dosis, el mismo peso o las mismas horas.",
        units: "las unidades",
        rescale: "la escala de los valores",
        weight: "el peso del paciente",
        injection: "qué se inyectó",
        dose: "la dosis",
        half_life: "el periodo de semidesintegración",
        injection_time: "la hora de la inyección",
        decay_correction: "a qué momento está corregida la desintegración",
        series_time: "el día y la hora de la serie",
        acquisition_time: "la hora de las imágenes",
        philips_factors: "los factores privados de Philips",
    },
    limits: Limits {
        not_a_device: "No es un dispositivo médico",
        medical: "No es un dispositivo médico ni una opinión médica.",
        no_interpretation: "No dice nada sobre su salud: solo comprueba los archivos.",
        completeness: "Si falta una serie entera, o imágenes al principio o al final de una serie, no se puede saber: la integridad total no se puede confirmar.",
        integrity: "Que una imagen se abra no asegura que esté intacta: DICOM no lleva ninguna suma de comprobación. Busco huecos a cero, que es lo que deja una copia interrumpida o un disco dañado, pero no puedo ver un hueco en una zona que ya era negra, ni datos cambiados por otros.",
        privacy: "No se escriben nombres, textos ni nombres de archivo.",
        privacy_free_text: "Se muestran textos, nombres de archivo y UID tal como están en la copia: pueden contener el nombre u otros datos del paciente. No se escriben los campos de nombre, número y fecha de nacimiento.",
        thumbnails: "Las miniaturas pueden llevar texto grabado en la propia imagen, como el nombre.",
    },
    page: PageTexts {
        title: "Comprobación de su copia",
        what_is_wrong: "Qué está mal",
        what_to_do: "Qué hacer",
        good_to_know: "Conviene saber",
        how_to_see: "Cómo ver las imágenes",
        inside: "Qué hay dentro",
        what_a_series_is: "Cada serie es un grupo de imágenes tomadas seguidas. En un TAC o una resonancia, cada imagen es un corte: una rebanada fina del cuerpo.",
        no_preview: "Sin vista previa",
        best_for_3d: "Mejor para 3D",
        and_more: say!(n; "… y {n} más."),
        with_problems: say!(n; " ({n} con problemas)"),
        see_series: plural!(only "Ver la serie", "Ver las {n} series"),
        request_label: "Texto para pedir otra copia",
        copy: "Copiar solicitud",
        copied: "Copiado",
        copy_failed: "No se ha podido copiar: seleccione el texto y pulse Ctrl+C.",
        technical: "Detalles técnicos",
        index_counts: say!(named, present; "el DICOMDIR nombra {named} y están {present}"),
        missing: "Faltan (según el DICOMDIR):",
        unlisted: "Están, pero el DICOMDIR no las nombra:",
        zip_not_opened: "Archivos del ZIP no abiertos:",
        not_dicom: "Archivos que no son DICOM:",
        keep_private: "Este informe contiene imágenes del paciente. Guárdelo y compártalo como un documento médico.",
    },
    inputs: Inputs {
        not_found: "No encuentro esa carpeta o ese archivo. Si es un disco, compruebe que sigue puesto.",
        no_permission: "El sistema no me deja leer esa carpeta. Cópiela al escritorio y arrastre la copia.",
        unreadable: "No he podido leerlo. Si es un disco, límpielo y pruebe otra vez, o pruebe en otro ordenador.",
        other_archive: "No puedo leer este tipo de archivo comprimido (.rar, .7z, .iso…). Descomprímalo (un .iso se abre con doble clic) y arrastre la carpeta.",
        shortcut: "Eso es un acceso directo. Arrastre la carpeta de verdad.",
        link: "Eso es un enlace a otra carpeta. Arrastre la carpeta de verdad.",
        single_image: "Eso es un solo archivo de imagen. Arrastre la carpeta entera.",
        not_a_study: "Eso no es un estudio. Arrastre la carpeta, el disco o el ZIP que le dieron.",
        not_really_zip: "El archivo se llama .zip, pero no lo es. Vuelva a descargarlo.",
        zip_incomplete: "El ZIP está incompleto. Vuelva a descargarlo.",
        zip_damaged: "El ZIP está dañado. Vuelva a descargarlo.",
        zip_too_big: "El ZIP es demasiado grande para leerlo así. Descomprímalo y arrastre la carpeta.",
        zip_multi_part: "El ZIP está partido en varios trozos. Descomprímalo y arrastre la carpeta.",
        too_many_files: "Hay demasiados archivos. Arrastre solo la carpeta del estudio.",
        cannot_save_report: "No he podido guardar el informe. Compruebe que hay espacio en el disco duro y permiso para escribir en esa carpeta.",
        unfinished: say!(detail; "No he podido terminar la comprobación. ({detail})"),
    },
    console: Console {
        looking: "Buscando los archivos…",
        checking: say!(done, total, percent; "Revisando {done}/{total} ({percent})"),
        time_left: say!(seconds; ", quedan unos {seconds} s"),
        preparing: "Preparando el informe…",
        saved_in: "Informe guardado en:",
        keep_private: "Contiene imágenes del paciente: guárdelo y compártalo como un documento médico.",
        cannot_open: "No he podido abrirlo: búsquelo en esa carpeta y haga doble clic.",
        viewing: "Las imágenes están abiertas en el navegador. No cierre esta ventana mientras las mira.",
        address: "Si no las ve, copie esta dirección en el navegador de este ordenador:",
        intro: "Este programa comprueba la copia de una prueba médica (TAC, resonancia,
radiografía…) que le dieron en un disco, una carpeta o un ZIP.

Cómo se usa:
  - Arrastre la carpeta, el disco o el ZIP a esta ventana y pulse Intro.
  - O, la próxima vez, suéltelo encima del icono del programa.

No cambia nada en la copia ni envía nada por internet.",
        another: "Para comprobar otra copia, arrástrela aquí y pulse Intro. Para terminar, cierre la ventana.",
        nothing_received:
            "No ha llegado nada. Arrastre la carpeta, el disco o el ZIP a esta ventana
y pulse Intro. Para terminar, pulse Intro otra vez.",
        goodbye: "Eso es todo. Hasta otra.",
        press_to_close: "Pulse Intro para cerrar esta ventana.",
        several_things: "Ha arrastrado varias cosas. Arrastre solo una: la carpeta, el disco o el ZIP.",
        copy_of: say!(n, total; "Copia {n} de {total}"),
        results_of: say!(n; "Resultados de las {n} copias, empezando por el peor"),
        reports_folder: "informes",
        report_file: "informe",
    },
    cli: Cli {
        what_to_check: "Diga qué quiere comprobar: trasluz doctor <carpeta, disco o ZIP>",
        true_or_false: say!(option; "La opción {option} solo admite «true» o «false»."),
        not_understood: say!(text; "No entiendo «{text}». Si es una ruta con espacios, póngala entre comillas."),
        needs_a_value: say!(option; "Falta el valor de la opción {option}."),
        languages: say!(codes; "La opción --lang solo admite uno de estos idiomas: {codes}."),
        no_such_option: say!(option; "No existe la opción {option}."),
        one_copy_only: say!(option; "La opción {option} es solo para una copia."),
        repeated: say!(option; "La opción {option} está repetida."),
        required: say!(option; "Falta la opción {option}."),
        no_such_command: say!(command; "No existe la orden «{command}»."),
        needs_a_folder: say!(command; "«{command}» necesita una carpeta, y solo una."),
        only_folders: say!(command; "«{command}» solo lee carpetas. Si eso es un ZIP, descomprímalo antes, o compruébelo entero con «trasluz doctor»."),
        needs_a_file: say!(command; "«{command}» necesita un archivo DICOM."),
        whole_number: say!(option, text; "{option} debe ser un número entero, 0 o más, no «{text}»."),
        positive_number: say!(option, text; "{option} debe ser un número entero, 1 o más, no «{text}»."),
        at_most: say!(option, limit; "{option} admite como mucho {limit}."),
        bad_voxel: say!(text; "--voxel debe llevar tres números enteros, x,y,z, no «{text}»."),
        bad_point: say!(text; "--point debe llevar tres números en mm, x,y,z, no «{text}»."),
        above_zero: say!(option, text; "{option} debe ser un número mayor que 0, como 12.5, no «{text}»."),
        one_middle: "Diga dónde está el centro de la esfera con --voxel o con --point, uno de los dos.",
        one_threshold: "Dé --percent o --suv, pero no los dos. Sin ninguno se cuenta toda la esfera.",
        pet_only: "En esa serie no se puede medir ningún volumen: hace falta un PET con SUV, cuyos cortes estén todos a la misma distancia y quepan en la memoria.",
        pet_other_slices: "No se mide ningún volumen: los cortes de esa serie no son los mismos si se cuentan las carpetas que hay dentro. Ponga la serie en una carpeta propia.",
        pet_unreadable: "No se mide ningún volumen: algún corte no se ha podido volver a leer, o no es el que se revisó.",
        pet_outside: "No hay número: una parte de la esfera se sale de las imágenes. Pida una más pequeña, o en otro sitio.",
        pet_missing: "No hay número: falta un corte dentro de la esfera.",
        pet_too_many: "No hay número: la esfera tiene demasiados vóxeles. Pida una más pequeña.",
        pet_empty: "No hay nada que contar: ningún vóxel tiene su centro dentro de la esfera, o nada capta en ella.",
        pet_below: say!(suv; "No hay nada que contar: nada en la esfera llega a SUV {suv}."),
        bad_plane: say!(text; "--plane debe ser axial, coronal o sagittal, no «{text}»."),
        bad_window: say!(text; "--window debe llevar un centro y un ancho mayor que 0, como 40,400, no «{text}»."),
        one_of: say!(option, words, text; "{option} debe ser {words}, no «{text}»."),
        no_color_mip: "No hay MIP de una serie en color: solo de imágenes en escala de grises.",
        nifti_all_or_one: "Dé --series para una sola o --all para todas las de la carpeta, pero no las dos.",
        nifti_all_done: say!(saved, refused; "Series guardadas: {saved}. Sin guardar: {refused}. El JSON dice por qué."),
        nifti_earlier: say!(count; "Archivos que ya estaban en la carpeta y no son de esta vez: {count}. Pueden ser de otra persona. El JSON los enumera en earlier_files."),
        nifti_name: "El nombre de --out tiene que acabar en .nii o, para guardarlo comprimido, en .nii.gz.",
        nifti_there: say!(path; "{path} ya existe y no se ha tocado. Dé otro nombre en --out o, para sustituirlo, añada --force."),
        nifti_no_volume: "No se puede guardar como NIfTI: hacen falta dos cortes o más, en escala de grises, que digan dónde están en el paciente.",
        nifti_uneven: "No se puede guardar como NIfTI: falta algún corte, o no están a distancias iguales. Ese archivo no tiene forma de decirlo, y no se inventa nada para rellenarlo.",
        nifti_too_large: "No se puede guardar como NIfTI porque sería demasiado grande. Ese formato admite como mucho 32767 píxeles o cortes por lado.",
        nifti_tilted: say!(degrees; "Aún no se ha guardado como NIfTI: el escáner estaba inclinado {degrees}°, y los cortes no suben rectos. Un archivo así no se abre en ITK, y en otros programas se ve torcido. Diga qué prefiere: con --tilt resample cada corte se desplaza dentro de su plano hasta quedar sobre los demás, con los valores interpolados; con --tilt matrix los vóxeles se quedan como están y solo lo dice la matriz del archivo."),
        nifti_no_philips_scale: "No se puede guardar con la escala de Philips: algún corte no la trae, en (2005,100E) y (2005,100D), o no cuadra con la escala del estándar. Sin --scale philips se guarda con esta última.",
        outside: say!(point, size; "El punto {point} está fuera de la serie, que mide {size}."),
        no_such_slice: say!(index, last; "No hay ningún corte {index}: van del 0 al {last}."),
        series_not_found: say!(series; "No encuentro la serie {series} en esa carpeta. «trasluz series» lista las que hay."),
        series_skipped: say!(series, reason; "La serie {series} no se puede usar. Detalle técnico, en inglés: {reason}"),
        series_of_several: say!(series; "La serie {series} tiene imágenes de más de una persona, y no se juntan en un volumen. Ponga los archivos de cada persona en una carpeta aparte y use solo una de ellas."),
        series_split: say!(series, parts; "La serie {series} está dividida en varias. Elija una de estas: {parts}"),
        series_unreadable: say!(series, file; "La serie {series} quedaría incompleta: no se puede leer su archivo {file}."),
        files_changed: "Los archivos no son los que había hace un momento: se han cambiado entretanto, o hay otro disco. Pueden ser de otra persona, así que no se ha hecho nada con ellos. Vuelva a intentarlo sin cambiar nada.",
        cannot_write: say!(path; "No he podido escribir {path}. Compruebe que la carpeta existe y que puede escribir en ella."),
        technical: say!(detail; "No se ha podido hacer. Detalle técnico, en inglés: {detail}"),
        warning: "aviso",
        covered: say!(count; "Valores tapados, porque pueden decir quién es el paciente o no se conocen: {count}. Con --show-free-text se ven."),
    },
    help: Help {
        usage: "Uso",
        copy: "carpeta, disco o ZIP",
        folder: "carpeta",
        open: "Comprueba la copia de un estudio y abre sus imágenes y el informe.",
        doctor: "La misma comprobación, eligiendo dónde se guarda.",
        batch: "Varias copias de una vez: una línea de JSON por cada una, y una tabla con dónde están y qué se encontró. El código de salida es el peor, por este orden: 3, 1, 2, 5, 4, 6, 0. Al final dice cuántas hay de cada uno.",
        series: "Lista las series de la carpeta, en JSON. El código de salida es 5 si no hay ninguna que se pueda usar.",
        slice: "Guarda un corte como imagen PNG.",
        mip: "Guarda una proyección de máxima intensidad como imagen PNG.",
        probe: "Da el valor y la posición de un punto, en JSON.",
        pet_volume: "Mide una esfera de un PET con SUV como el visor y con los mismos números, en JSON: volumen, SUVmax y dónde está, SUVmean, SUVpeak y TLG. Toda ella, o lo que llega a una parte de su SUVmax (--percent 41) o a un SUV (--suv 2.5). No lo use para decidir un tratamiento.",
        file: "archivo",
        nifti: "Guarda una serie como archivo NIfTI, comprimido si el nombre acaba en .nii.gz, con sus valores y su lugar en el paciente. Si el escáner estaba inclinado, --tilt dice qué hacer; --scale philips da los valores del fabricante en una resonancia de Philips. Un archivo que ya exista solo se sustituye con --force.",
        nifti_all: "Guarda en otra carpeta todas las series que pueden ser un archivo NIfTI, con el número que les da doctor y sin nada del paciente en los nombres. El JSON dice cuáles se han guardado y por qué no las demás. El código de salida es 1 si algún archivo ya existía o no se ha podido escribir, 5 si no se ha guardado ninguna y 6 si falta alguna serie de cortes.",
        tags: "Lista los elementos de un archivo DICOM. Lo que puede decir quién es el paciente sale tapado: con --show-free-text se ve todo, también los nombres.",
        mcp: "Sirve la carpeta a asistentes de IA por MCP, en inglés.",
        lang: "Idioma de los mensajes. Sin ella, el del sistema.",
        exit_codes: "Código de salida de «doctor»",
        not_done: "No se ha podido hacer la comprobación",
        no_volume: "Sirve para mirarlo, pero algunos cortes no forman un volumen entero y las demás órdenes no los admiten («volume_code» de cada serie)",
    },
};
