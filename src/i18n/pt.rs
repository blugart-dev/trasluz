//! Brazilian Portuguese. Not yet reviewed by a native speaker.

use super::catalog::*;

mod viewer;

pub(super) static CATALOG: Catalog = Catalog {
    tagline: "Trasluz: confira suas imagens médicas",
    numbers: Numbers {
        zero_is_singular: true,
        group_from: 1000,
        group: '.',
        decimal: ",",
        percent: "%",
    },
    words: Words {
        images: plural!("{n} imagem", "{n} imagens"),
        images_of: plural!(total; "{n} de {total} imagens", "{n} de {total} imagens"),
        series: plural!("{n} série", "{n} séries"),
        more_series: plural!("mais {n} série", "mais {n} séries"),
        studies: plural!("{n} exame", "{n} exames"),
        files: plural!("{n} arquivo", "{n} arquivos"),
        and: |_| "e",
        or: |_| "ou",
        labelled: say!(label, text; "{label}: {text}"),
        other_series: "outras",
        other_numbers: "outros",
        file: say!(n; "arquivo {n}"),
        missing_file: say!(n; "arquivo que falta {n}"),
        unlisted_image: say!(n; "imagem fora do índice {n}"),
        study: say!(n; "Exame {n}"),
        patient: say!(n; "Paciente {n}"),
        patient_inside: say!(n; "paciente {n}"),
        maybe_same_patient: say!(n, other; "Paciente {n} (pode ser a mesma pessoa que o paciente {other})"),
        maybe_another: say!(n; "Paciente {n} (pode ser a mesma pessoa que outro)"),
        patient_not_stated: "Paciente não informado",
        several_patients: "Imagens de mais de um paciente",
        series_number: say!(n; "Série {n}"),
        numbers: say!(list; "nº {list}"),
        unknown: "desconhecida",
        folder: "pasta",
        zip: "ZIP",
        undetermined: "não é possível determinar",
    },
    status: StatusTexts {
        ok: "Completo até onde é possível verificar",
        notice: "Pode ser usado, com avisos",
        problem: "Pode ser usado, com problemas",
        unusable: "Não pode ser usado",
        unchecked: "Não foi possível verificar",
        no_studies: "Não há exames aqui",
    },
    roles: Roles {
        volume: "Volume 3D",
        localizer: "Localizador",
        derived: "Série derivada",
        single: "Imagem única",
        color: "Série em cores",
        loose: "Imagens avulsas",
        unordered: "Imagens sem ordem 3D",
        blank: "Vazia",
        unusable: "Não abre",
    },
    not_for_3d: NotFor3d {
        localizer: "É a imagem de referência que o técnico usa para planejar o exame; não serve para 3D.",
        derived: "Foi calculada a partir de outra série; para 3D é melhor a original, se estiver presente.",
        single: "É uma única imagem; não serve para 3D.",
        color: "São imagens em cores; são vistas uma a uma, não em 3D.",
        loose: "São vistas uma a uma. O Trasluz não encontra sua posição no corpo, por isso não pode usá-las em 3D.",
        unordered: "Os arquivos podem ser lidos, mas não formam uma série ordenada; do jeito que está, não serve para 3D.",
        blank: "Está vazia, por isso não serve para 3D.",
        unusable: "Não pode ser usada em 3D.",
        clips: plural!(
            "Aqui há {n} vídeo: ele é reproduzido, não usado em 3D.",
            "Aqui há {n} vídeos: eles são reproduzidos, não usados em 3D."
        ),
    },
    modalities: Modalities {
        ct: "Tomografia",
        mr: "Ressonância",
        ultrasound: "Ultrassom",
        pet: "PET",
        nuclear: "Cintilografia",
        xray: "Radiografia",
        mammogram: "Mamografia",
        fluoroscopy: "Fluoroscopia",
        capture: "Captura secundária",
        other: "Imagem médica",
    },
    body: BodyParts {
        scan_of: say!(scan, part; "{scan} de {part}"),
        abdomen: "abdome",
        abdomen_pelvis: "abdome e pelve",
        ankle: "tornozelo",
        arm: "braço",
        bladder: "bexiga",
        brain: "cérebro",
        breast: "mama",
        chest: "tórax",
        cervical_spine: "coluna cervical",
        elbow: "cotovelo",
        femur: "fêmur",
        foot: "pé",
        hand: "mão",
        head: "cabeça",
        head_neck: "cabeça e pescoço",
        heart: "coração",
        hip: "quadril",
        kidney: "rim",
        knee: "joelho",
        liver: "fígado",
        lumbar_spine: "coluna lombar",
        lung: "pulmão",
        neck: "pescoço",
        pelvis: "pelve",
        prostate: "próstata",
        sacrum: "sacro",
        shoulder: "ombro",
        spine: "coluna",
        thoracic_spine: "coluna torácica",
        thyroid: "tireoide",
        ureter: "ureter",
        urethra: "uretra",
        uterus: "útero",
        wrist: "punho",
    },
    compressions: Compressions {
        encapsulated: "sem compressão, encapsulado",
        rle: "RLE sem perdas",
        jpeg_baseline: "JPEG básico",
        jpeg_extended: "JPEG estendido sequencial",
        jpeg_lossless: "JPEG sem perdas",
        jpeg_lossless_14: "JPEG sem perdas, processo 14",
        jpeg_lossless_sv1: "JPEG sem perdas SV1",
        jpeg_ls_lossless: "JPEG-LS sem perdas",
        jpeg_ls_near: "JPEG-LS quase sem perdas",
        j2k_lossless: "JPEG 2000 sem perdas",
        j2k_part_2: "JPEG 2000 parte 2",
        jpip: "JPIP referenciado",
        jpip_deflate: "JPIP referenciado com DEFLATE",
        mpeg2_main: "MPEG2 perfil principal / nível principal",
        mpeg2_high: "MPEG2 perfil principal / nível alto",
        h264_high: "MPEG-4 AVC/H.264 perfil alto / nível 4.1",
        h264_bd: "MPEG-4 AVC/H.264 perfil alto compatível com BD / nível 4.1",
        h264_2d: "MPEG-4 AVC/H.264 perfil alto / nível 4.2 para vídeo 2D",
        h264_3d: "MPEG-4 AVC/H.264 perfil alto / nível 4.2 para vídeo 3D",
        h264_stereo: "MPEG-4 AVC/H.264 perfil alto estéreo / nível 4.2",
        hevc_main: "HEVC/H.265 perfil principal / nível 5.1",
        hevc_main_10: "HEVC/H.265 perfil principal 10 bits / nível 5.1",
        htj2k_lossless: "JPEG 2000 de alto rendimento sem perdas",
        htj2k_rpcl: "JPEG 2000 de alto rendimento com RPCL",
        htj2k: "JPEG 2000 de alto rendimento",
    },
    files: Files {
        autorun: "arquivo de início automático",
        viewer: "programa ou visualizador",
        pdf: "documento PDF",
        jpeg: "imagem JPEG",
        text: "documento de texto",
        archive: "arquivo ZIP",
        system: "arquivo do sistema",
        other: "outro arquivo",
        empty: "arquivo vazio",
        truncated: "arquivo cortado",
        zeroed: "arquivo em branco",
        unrecognized: "arquivo não reconhecido",
        is_empty: "Está vazio; deveria ser uma imagem.",
        is_cut: "Está cortado; deveria ser uma imagem.",
        is_zeroed: "Está cheio de zeros; deveria ser uma imagem.",
        is_unrecognized: "Seu conteúdo não é reconhecido; deveria ser uma imagem.",
        is_archive: "É um ZIP dentro da cópia; seu conteúdo não foi verificado.",
        is_normal: "É normal que esteja aí; não é uma imagem médica.",
        image_truncated: "Está cortado.",
        image_corrupt: "Está danificado.",
        no_image_inside: "Diz ser uma imagem, mas não tem nenhuma dentro.",
        image_unreadable: "Não pode ser lido.",
        image_compression: "O Trasluz não sabe ler sua compressão.",
        image_unsupported: "O Trasluz não sabe ler este tipo de imagem.",
        image_too_large: "É grande demais para o Trasluz.",
        not_an_image: "Não contém uma imagem.",
        of_another_patient: "É de outro paciente que não o das imagens.",
        maybe_of_another: "Pode ser de outro paciente que não o das imagens.",
        lost_a_part: "Abre, mas parece ter perdido uma parte.",
        some_images_corrupt: "Uma parte de suas imagens está danificada.",
    },
    opens: Opens {
        none: "Nenhuma imagem abre.",
        the_only_one: "A imagem abre bem.",
        all: say!(total; "Todas as {total} imagens abrem."),
        some: plural!(total; "{n} de {total} imagens abre.", "{n} de {total} imagens abrem."),
    },
    verdict: Verdict {
        of_the_study: "do exame",
        of_the_studies: say!(n; "dos {n} exames"),
        the_only_one: say!(of; "A única imagem {of} abre"),
        all: say!(total, of; "Todas as {total} imagens {of} abrem"),
        some: plural!(total, of; "{n} de {total} imagens {of} abre", "{n} de {total} imagens {of} abrem"),
        no_problems: say!(opens; "Não encontrei problemas. {opens}."),
        but_lost: plural!(
            ", mas {n} parece ter perdido uma parte",
            ", mas {n} parecem ter perdido uma parte"
        ),
        but_some_3d: "; alguma série pode sair errada em 3D",
        but_3d: "; a reconstrução em 3D pode sair errada",
        but_blank: plural!(unnumbered ", mas está vazia", ", mas estão vazias"),
        nothing_opens: "Nenhuma imagem do exame abre.",
        unchecked: "O Trasluz não conseguiu abrir as imagens, mas a cópia pode estar boa.",
        no_images: "Esta cópia não traz imagens para verificar.",
    },
    findings: Findings {
        truncated: plural!(
            "{n} imagem está cortada: seu arquivo está incompleto.",
            "{n} imagens estão cortadas: seus arquivos estão incompletos."
        ),
        corrupt: plural!(
            "{n} imagem está danificada e não abre.",
            "{n} imagens estão danificadas e não abrem."
        ),
        no_image_inside: plural!(
            "{n} arquivo diz ser uma imagem, mas não tem nenhuma dentro.",
            "{n} arquivos dizem ser imagens, mas não têm nenhuma dentro."
        ),
        unknown_series: plural!(unnumbered
            "Não se sabe de que série é.",
            "Não se sabe de que séries são."
        ),
        unreadable: plural!(
            "{n} arquivo não pode ser lido do disco.",
            "{n} arquivos não podem ser lidos do disco."
        ),
        too_large: plural!(
            "{n} arquivo é grande demais para o Trasluz verificar; pode estar bom.",
            "{n} arquivos são grandes demais para o Trasluz verificar; podem estar bons."
        ),
        unsupported: plural!(
            "{n} imagem usa um formato que o Trasluz não sabe ler; pode estar boa.",
            "{n} imagens usam um formato que o Trasluz não sabe ler; podem estar boas."
        ),
        compression: plural!(name;
            "{n} imagem usa uma compressão que o Trasluz não sabe ler ({name}); pode estar boa.",
            "{n} imagens usam uma compressão que o Trasluz não sabe ler ({name}); podem estar boas."
        ),
        corrupt_frames: plural!(
            "{n} imagem está danificada e não abre; as outras do mesmo arquivo abrem.",
            "{n} imagens estão danificadas e não abrem; as outras dos mesmos arquivos abrem."
        ),
        lost_data: plural!(
            "{n} imagem abre, mas parece ter perdido uma parte: há um buraco nos seus dados.",
            "{n} imagens abrem, mas parecem ter perdido uma parte: há buracos nos seus dados."
        ),
        nonstandard: plural!(what;
            "{n} imagem não segue a norma DICOM ({what}); aqui ela abre, mas outros programas podem rejeitá-la.",
            "{n} imagens não seguem a norma DICOM ({what}); aqui elas abrem, mas outros programas podem rejeitá-las."
        ),
        no_file_header: "sem o cabeçalho do arquivo",
        implicit_unsaid: "com os dados escritos de outra forma que a indicada no cabeçalho",
        no_modality: "sem o tipo de exame",
        no_series: "sem dizer sua série",
        wrong_high_bit: "com os bits mal descritos",
        zero_spacing: "com escala zero",
        extra_bytes: "com dados a mais",
        blank_all: plural!(only
            "A imagem está vazia: toda de um só tom.",
            "Todas as imagens ({n}) estão vazias: de um só tom."
        ),
        blank_ends: plural!(
            "{n} imagem da ponta está vazia; costuma ser normal.",
            "{n} imagens das pontas estão vazias; costuma ser normal."
        ),
        blank_between: plural!(
            "{n} imagem está vazia (toda de um só tom) entre outras que não estão.",
            "{n} imagens estão vazias (de um só tom) entre outras que não estão."
        ),
        blank_some: plural!(
            "{n} imagem está vazia: toda de um só tom.",
            "{n} imagens estão vazias: de um só tom."
        ),
        missing_slices: plural!(mm;
            "Falta {n} corte no meio da série (há um a cada {mm} mm).",
            "Faltam {n} cortes no meio da série (há um a cada {mm} mm)."
        ),
        irregular_spacing: "Os cortes não estão a distâncias iguais; podem faltar imagens.",
        lossy: "As imagens foram salvas com compressão que perde detalhes; para medir ou para 3D é melhor a versão original.",
        lossy_color: "As imagens foram salvas com compressão que perde alguns detalhes; é o habitual em imagens em cores.",
        gantry_tilt: "O tomógrafo estava inclinado; alguns programas 3D deformam estas séries se não corrigirem isso.",
        duplicates: plural!(
            "{n} imagem está repetida, idêntica; não atrapalha.",
            "{n} imagens estão repetidas, idênticas; não atrapalham."
        ),
        no_geometry: plural!(
            "O Trasluz não encontra a posição no corpo de {n} imagem; ela pode ser vista, mas não usada em 3D.",
            "O Trasluz não encontra a posição no corpo de {n} imagens; elas podem ser vistas, mas não usadas em 3D."
        ),
        no_rescale: plural!(
            "{n} imagem de TC não diz como converter seus valores em unidades Hounsfield; as densidades medidas nela podem estar erradas.",
            "{n} imagens de TC não dizem como converter seus valores em unidades Hounsfield; as densidades medidas nelas podem estar erradas."
        ),
        uneven_rescale: plural!(
            "{n} imagem usa outra escala de valores que o resto da série; suas densidades podem estar erradas.",
            "{n} imagens usam outra escala de valores que o resto da série; suas densidades podem estar erradas."
        ),
        several_references: "As imagens da série indicam pontos de referência diferentes; podem não estar alinhadas entre si.",
        several_people: "As imagens são de mais de uma pessoa.",
        same_position: "Há várias imagens diferentes na mesma posição.",
        several_sizes: "As imagens têm tamanhos diferentes.",
        several_directions: "As imagens foram feitas em direções diferentes.",
        several_modalities: "As imagens são de tipos de exame diferentes.",
        several_scales: "As imagens têm escalas diferentes (milímetros por pixel).",
        too_large_for_3d: "A série é grande demais para ser montada em 3D aqui.",
        odd_positions: "As posições das imagens não combinam entre si.",
        impossible_direction: "As imagens dizem que suas linhas e colunas não formam ângulo reto (90°), e isso não pode ser.",
        no_volume: "Não podem ser reunidas em um volume.",
        zero_slope: plural!(
            "{n} imagem tem uma escala de valores igual a zero (RescaleSlope): todos os seus valores são o mesmo número.",
            "{n} imagens têm uma escala de valores igual a zero (RescaleSlope): todos os valores de cada uma são o mesmo número."
        ),
        missing_numbers: plural!(list;
            "Pela numeração, talvez falte {n} imagem (número {list}), ou o hospital a descartou.",
            "Pela numeração, talvez faltem {n} imagens (números {list}), ou o hospital as descartou."
        ),
        numbered_in_steps: say!(step; "As imagens estão numeradas de {step} em {step}: talvez faltem as do meio, ou a máquina as numerou assim."),
        numbered_in_steps_contiguous: say!(step; "As imagens estão numeradas de {step} em {step}, mas não há espaços entre os cortes; costuma ser normal."),
        across_studies: "Esta série está dividida entre dois exames; alguns programas vão mostrá-la em pedaços.",
        identity_unclear: say!(fields; "Os dados do paciente não coincidem em todas as imagens ({fields}). Pode ser a mesma pessoa, escrita de duas maneiras, ou duas pessoas; confira."),
        identity_unknown: "Algumas imagens não dizem o bastante sobre o paciente para saber se são todas da mesma pessoa; confira.",
        several_patients: say!(fields; "Há imagens de mais de um paciente (muda: {fields})."),
        objects_of_another: plural!(fields;
            "{n} arquivo que não é uma imagem (um laudo ou marcações) é de outro paciente que não o das imagens (muda: {fields}).",
            "{n} arquivos que não são imagens (laudos ou marcações) são de outro paciente que não o das imagens (muda: {fields})."
        ),
        objects_unclear: plural!(fields;
            "Os dados do paciente de {n} arquivo que não é uma imagem (um laudo ou marcações) não coincidem com os das imagens ({fields}). Pode ser a mesma pessoa, escrita de duas maneiras, ou duas pessoas; confira.",
            "Os dados do paciente de {n} arquivos que não são imagens (laudos ou marcações) não coincidem com os das imagens ({fields}). Pode ser a mesma pessoa, escrita de duas maneiras, ou duas pessoas; confira."
        ),
        objects_unknown: plural!(
            "Diz-se muito pouco sobre o paciente para saber se {n} arquivo que não é uma imagem (um laudo ou marcações) é da mesma pessoa que as imagens; confira.",
            "Diz-se muito pouco sobre o paciente para saber se {n} arquivos que não são imagens (laudos ou marcações) são da mesma pessoa que as imagens; confira."
        ),
        patient_name: "nome",
        patient_id: "número do paciente",
        birth_date: "data de nascimento",
        accession_number: "número do pedido",
    },
    copy: CopyFindings {
        damaged_files: plural!(
            "{n} arquivo que deveria ser uma imagem está vazio, cortado ou danificado.",
            "{n} arquivos que deveriam ser imagens estão vazios, cortados ou danificados."
        ),
        nested_zip: plural!(only
            "Dentro há um ZIP com mais imagens, que não foram verificadas. Arraste esse ZIP para verificá-las.",
            "Dentro há {n} arquivos ZIP com mais imagens, que não foram verificadas. Arraste um de cada vez para verificá-las."
        ),
        other_objects: plural!(
            "Há {n} arquivo DICOM que não é uma imagem (um laudo ou marcações); é normal.",
            "Há {n} arquivos DICOM que não são imagens (laudos ou marcações); é normal."
        ),
        damaged_objects: plural!(
            "{n} arquivo DICOM que não é uma imagem (um laudo ou marcações) está danificado.",
            "{n} arquivos DICOM que não são imagens (laudos ou marcações) estão danificados."
        ),
        no_images: "Há arquivos de um exame, mas nenhuma imagem: só laudos, marcações, planos ou doses, que o Trasluz não verifica.",
        index_corrupt: plural!(only
            "O índice do disco (DICOMDIR) está danificado; alguns visualizadores não vão abrir o disco.",
            "{n} índices do disco (DICOMDIR) estão danificados; alguns visualizadores não vão abrir o disco."
        ),
        index_missing: plural!(
            "Falta {n} arquivo citado no índice do disco (DICOMDIR).",
            "Faltam {n} arquivos citados no índice do disco (DICOMDIR)."
        ),
        index_unlisted: plural!(
            "{n} imagem está na cópia, mas não no índice do disco (DICOMDIR); alguns visualizadores não vão mostrá-la.",
            "{n} imagens estão na cópia, mas não no índice do disco (DICOMDIR); alguns visualizadores não vão mostrá-las."
        ),
        index_outside: plural!(
            "O índice do disco (DICOMDIR) cita {n} arquivo fora do disco; ele não foi aberto.",
            "O índice do disco (DICOMDIR) cita {n} arquivos fora do disco; eles não foram abertos."
        ),
        links: plural!(
            "Há {n} link para outra pasta; ele não foi seguido.",
            "Há {n} links para outras pastas; eles não foram seguidos."
        ),
        unreadable: plural!(
            "{n} pasta ou arquivo não pode ser lido.",
            "{n} pastas ou arquivos não podem ser lidos."
        ),
        zip_count: "O ZIP informa um número de arquivos diferente do que contém. Pode estar incompleto; baixe-o de novo.",
        zip_password: plural!(
            "{n} arquivo do ZIP tem senha. Descompacte o ZIP com ela e arraste a pasta.",
            "{n} arquivos do ZIP têm senha. Descompacte o ZIP com ela e arraste a pasta."
        ),
        zip_corrupt: plural!(
            "{n} arquivo do ZIP está danificado. Baixe o ZIP de novo.",
            "{n} arquivos do ZIP estão danificados. Baixe o ZIP de novo."
        ),
        zip_too_large: plural!(
            "{n} arquivo do ZIP é grande demais para ser verificado.",
            "{n} arquivos do ZIP são grandes demais para serem verificados."
        ),
        zip_outside: plural!(
            "{n} arquivo do ZIP aponta para fora da sua pasta; ele não foi aberto.",
            "{n} arquivos do ZIP apontam para fora da sua pasta; eles não foram abertos."
        ),
        zip_compression: say!(method; "O ZIP usa uma compressão que o Trasluz não sabe ler ({method}). Descompacte-o e arraste a pasta."),
    },
    general: General {
        missing_slices: "faltam cortes no meio.",
        nonstandard: "não seguem a norma DICOM; aqui elas abrem, mas outros programas podem rejeitá-las.",
        missing_numbers: "pela numeração, talvez faltem imagens.",
        irregular_spacing: "os cortes não estão a distâncias iguais.",
        truncated: "há imagens cortadas.",
        corrupt: "há imagens danificadas.",
        no_image_inside: "há arquivos que dizem ser imagens e não têm nenhuma dentro.",
        corrupt_frames: "há imagens danificadas; as outras dos mesmos arquivos abrem.",
        unreadable: "há arquivos que não podem ser lidos.",
        lost_data: "há imagens que parecem ter perdido uma parte.",
        blank: "há imagens vazias.",
        no_geometry: "o Trasluz não encontra a posição das imagens no corpo; não pode usá-las em 3D.",
        lossy: "foram salvas com compressão que perde detalhes.",
        unsupported: "usam um formato que o Trasluz não sabe ler; podem estar boas.",
        unordered: "os arquivos podem ser lidos, mas não formam uma série ordenada.",
        no_rescale: "há imagens de TC que não dizem como converter seus valores em unidades Hounsfield.",
        uneven_rescale: "há imagens com outra escala de valores que o resto da sua série.",
        objects_of_another: "há laudos ou marcações de outro paciente.",
        objects_unclear: "há laudos ou marcações que podem ser de outro paciente.",
        other: "têm o mesmo aviso; veja cada série.",
    },
    impact: Impact {
        missing_slices: plural!("falta {n} corte", "faltam {n} cortes"),
        irregular_spacing: "os cortes não estão a distâncias iguais",
        lost_data: plural!(
            "{n} imagem perdeu uma parte",
            "{n} imagens perderam uma parte"
        ),
        blank: plural!("{n} imagem está vazia", "{n} imagens estão vazias"),
        not_open: plural!("{n} imagem não abre", "{n} imagens não abrem"),
        affected: say!(reasons; "Para o dentista ou o técnico: {reasons}; a reconstrução em 3D pode sair errada."),
        coarse: say!(mm; "Pode ser montada em 3D, mas com pouco detalhe: há um corte a cada {mm} mm."),
        good: "Serve para trabalhar em 3D.",
    },
    study: StudyTexts {
        fine: "Não encontrei problemas neste exame.",
        nothing_opens: "Nenhuma imagem deste exame abre.",
        blank: plural!(unnumbered
            "A única imagem deste exame que abre está vazia.",
            "As imagens deste exame que abrem estão vazias."
        ),
        see_notes: "Pode ser usado; veja os avisos de cada série.",
    },
    advice: Advice {
        try_another_program: "Tente abrir a cópia com outro programa (veja mais abaixo) antes de pedir outra.",
        expected_images: "Se esperava imagens, verifique se deu a pasta, o disco ou o ZIP inteiro. Se deu, peça ao hospital também as imagens.",
        someone_else: "Há imagens de outra pessoa: não compartilhe esta cópia e avise quem a entregou a você.",
        someone_elses_report: "Há um laudo ou outro arquivo de outra pessoa: não compartilhe esta cópia e avise quem a entregou a você.",
        clean_the_disc: "Se for um disco, limpe-o e tente de novo, ou tente em outro computador.",
        ask_for_another: "Peça outra cópia à clínica ou ao hospital que a entregou. Você pode enviar este texto:",
        give_the_copy: "Arraste a pasta, o disco ou o ZIP que o hospital entregou a você. Dentro costuma haver uma pasta chamada DICOM ou um arquivo chamado DICOMDIR.",
        request: say!(problems; "Assunto: Preciso de outra cópia do meu exame de imagem

Olá,

A cópia do meu exame que vocês me entregaram não está boa. Podem me dar outra completa, em um disco novo ou para baixar?

Nome: ____________________
Data do exame: ____________________

O que há de errado com a cópia:
{problems}

Para a equipe técnica: por favor, exportem todos os arquivos DICOM originais, com o DICOMDIR se forem em um disco.

Agradeço desde já."),
    },
    viewing: Viewing {
        here: "Para ver todas as imagens, arraste esta mesma cópia para o Trasluz: elas abrem no navegador deste computador e nada é enviado.",
        not_all: "O Trasluz não consegue mostrar todas as imagens desta cópia; outro programa talvez consiga.",
        own_viewer_3d: "A cópia traz programas; costuma ser seu próprio visualizador, que talvez também a mostre em 3D. Se você confia em quem a entregou, abra-o em um computador com Windows.",
        own_viewer: "A cópia traz programas; costuma ser seu próprio visualizador. Se você confia em quem a entregou, é o mais simples: abra-o em um computador com Windows.",
        free_viewers: "Visualizadores gratuitos para uso pessoal: MicroDicom (Windows) e Weasis (Windows, Mac e Linux). Instale um deles e abra com ele esta mesma pasta; se for um ZIP, descompacte-o antes.",
        three_d_one: "Para trabalhar em 3D: 3D Slicer (gratuito), com a série do tipo “Volume 3D”.",
        three_d_several: "Para trabalhar em 3D: 3D Slicer (gratuito), com a série marcada como “Melhor para 3D”.",
    },
    viewer: viewer::TEXTS,
    uptake: Uptake {
        without: say!(why; "Sem SUV: {why}"),
        missing: say!(what; "os arquivos não dizem {what}, ou não é possível ler."),
        wrong: say!(what, value; "não pode ser o que os arquivos dizem sobre {what}: {value}."),
        other_units: say!(units; "os valores estão em {units} (Units), e não em Bq/ml."),
        not_by_weight: "os arquivos trazem uma captação que não é por peso corporal (SUVType).",
        no_attenuation: "as imagens não estão corrigidas para atenuação (falta ATTN em CorrectedImage).",
        no_decay: "as imagens não estão corrigidas para decaimento (falta DECY em CorrectedImage).",
        other_moment: say!(moment; "o decaimento está corrigido para um momento desconhecido (DecayCorrection: {moment})."),
        several_injections: "há mais de uma injeção, e os arquivos não dizem qual é a que se vê.",
        two_injection_times: "os arquivos dizem duas horas de injeção diferentes (RadiopharmaceuticalStartTime e RadiopharmaceuticalStartDateTime).",
        far_apart: say!(injection, series; "a injeção ({injection}) não está nas 24 horas anteriores à série ({series})."),
        acquired_apart: "algumas imagens foram feitas antes da hora da sua série, ou mais de um dia depois (AcquisitionTime e SeriesTime).",
        decay: say!(said, expected; "o decaimento que o aparelho corrigiu (DecayFactor {said}) não é o das suas horas (AcquisitionTime e SeriesTime dão {expected})."),
        philips_disagrees: "os fatores privados da Philips, (7053,1000) e (7053,1009), não levam ao mesmo resultado que a dose, o peso e as horas.",
        slices_differ: "nem todas as imagens dão a mesma dose, o mesmo peso ou as mesmas horas.",
        units: "as unidades",
        rescale: "a escala dos valores",
        weight: "o peso do paciente",
        injection: "o que foi injetado",
        dose: "a dose",
        half_life: "a meia-vida",
        injection_time: "a hora da injeção",
        decay_correction: "para que momento o decaimento está corrigido",
        series_time: "o dia e a hora da série",
        acquisition_time: "a hora das imagens",
        philips_factors: "os fatores privados da Philips",
    },
    limits: Limits {
        not_a_device: "Não é um dispositivo médico",
        medical: "Não é um dispositivo médico nem uma opinião médica.",
        no_interpretation: "Não diz nada sobre sua saúde: só verifica os arquivos.",
        completeness: "Se faltar uma série inteira, ou imagens no começo ou no fim de uma série, não há como saber: não é possível confirmar que está tudo aí.",
        integrity: "O fato de uma imagem abrir não garante que esteja intacta: o DICOM não traz nenhuma soma de verificação. Procuro buracos de zeros, que é o que deixa uma cópia interrompida ou um disco danificado, mas não consigo ver um buraco em uma área que já era preta, nem dados trocados por outros.",
        privacy: "Nomes, textos e nomes de arquivo não são escritos.",
        privacy_free_text: "Textos, nomes de arquivo e UID são mostrados como estão na cópia: podem conter o nome ou outros dados do paciente. Os campos de nome, número e data de nascimento não são escritos.",
        thumbnails: "As miniaturas podem ter texto gravado na própria imagem, como o nome.",
    },
    page: PageTexts {
        title: "Verificação da sua cópia",
        what_is_wrong: "O que está errado",
        what_to_do: "O que fazer",
        good_to_know: "Bom saber",
        how_to_see: "Como ver as imagens",
        inside: "O que há dentro",
        what_a_series_is: "Cada série é um grupo de imagens feitas em sequência. Em uma tomografia ou ressonância, cada imagem é um corte: uma fatia fina do corpo.",
        no_preview: "Sem prévia",
        best_for_3d: "Melhor para 3D",
        and_more: say!(n; "… e mais {n}."),
        with_problems: say!(n; " ({n} com problemas)"),
        see_series: plural!(only "Ver a série", "Ver as {n} séries"),
        request_label: "Texto para pedir outra cópia",
        copy: "Copiar pedido",
        copied: "Copiado",
        copy_failed: "Não foi possível copiar: selecione o texto e pressione Ctrl+C.",
        technical: "Detalhes técnicos",
        index_counts: say!(named, present; "o DICOMDIR cita {named}, dos quais {present} estão presentes"),
        missing: "Faltam (segundo o DICOMDIR):",
        unlisted: "Estão presentes, mas não no DICOMDIR:",
        zip_not_opened: "Arquivos do ZIP não abertos:",
        not_dicom: "Arquivos que não são DICOM:",
        keep_private: "Este relatório contém imagens do paciente. Guarde-o e compartilhe-o como um documento médico.",
    },
    inputs: Inputs {
        not_found: "Não encontro essa pasta ou esse arquivo. Se for um disco, confira se ele ainda está inserido.",
        no_permission: "O sistema não me deixa ler essa pasta. Copie-a para a área de trabalho e arraste a cópia.",
        unreadable: "Não consegui ler. Se for um disco, limpe-o e tente de novo, ou tente em outro computador.",
        other_archive: "Não consigo ler este tipo de arquivo compactado (.rar, .7z, .iso…). Descompacte-o (um .iso abre com um clique duplo) e arraste a pasta.",
        shortcut: "Isso é um atalho. Arraste a pasta de verdade.",
        link: "Isso é um link para outra pasta. Arraste a pasta de verdade.",
        single_image: "Isso é um único arquivo de imagem. Arraste a pasta inteira.",
        not_a_study: "Isso não é um exame. Arraste a pasta, o disco ou o ZIP que entregaram a você.",
        not_really_zip: "O arquivo se chama .zip, mas não é um ZIP. Baixe-o de novo.",
        zip_incomplete: "O ZIP está incompleto. Baixe-o de novo.",
        zip_damaged: "O ZIP está danificado. Baixe-o de novo.",
        zip_too_big: "O ZIP é grande demais para ser lido assim. Descompacte-o e arraste a pasta.",
        zip_multi_part: "O ZIP está dividido em várias partes. Descompacte-o e arraste a pasta.",
        too_many_files: "Há arquivos demais. Arraste só a pasta do exame.",
        cannot_save_report: "Não consegui salvar o relatório. Confira se há espaço no disco rígido e permissão para gravar nessa pasta.",
        unfinished: say!(detail; "Não consegui terminar a verificação. ({detail})"),
    },
    console: Console {
        looking: "Procurando os arquivos…",
        checking: say!(done, total, percent; "Verificando {done}/{total} ({percent})"),
        time_left: say!(seconds; ", faltam uns {seconds} s"),
        preparing: "Preparando o relatório…",
        saved_in: "Relatório salvo em:",
        keep_private: "Ele contém imagens do paciente: guarde-o e compartilhe-o como um documento médico.",
        cannot_open: "Não consegui abri-lo: procure-o nessa pasta e dê um clique duplo.",
        viewing: "As imagens estão abertas no navegador. Não feche esta janela enquanto as estiver vendo.",
        address: "Se elas não aparecerem, copie este endereço no navegador deste computador:",
        intro: "Este programa verifica a cópia de um exame de imagem (tomografia,
ressonância, radiografia…) que você recebeu em um disco, uma pasta ou um ZIP.

Como usar:
  - Arraste a pasta, o disco ou o ZIP para esta janela e pressione Enter.
  - Ou, na próxima vez, solte-o em cima do ícone do programa.

Ele não muda nada na cópia nem envia nada pela internet.",
        another: "Para verificar outra cópia, arraste-a para cá e pressione Enter. Para terminar, feche a janela.",
        nothing_received: "Não chegou nada. Arraste a pasta, o disco ou o ZIP para esta janela
e pressione Enter. Para terminar, pressione Enter outra vez.",
        goodbye: "É tudo. Até logo.",
        press_to_close: "Pressione Enter para fechar esta janela.",
        several_things: "Você arrastou várias coisas. Arraste só uma: a pasta, o disco ou o ZIP.",
        copy_of: say!(n, total; "Cópia {n} de {total}"),
        results_of: say!(n; "Resultados das {n} cópias, começando pelo pior"),
        reports_folder: "relatórios",
        report_file: "relatório",
    },
    cli: Cli {
        what_to_check: "Diga o que quer verificar: trasluz doctor <pasta, disco ou ZIP>",
        true_or_false: say!(option; "A opção {option} só aceita “true” ou “false”."),
        not_understood: say!(text; "Não entendo “{text}”. Se for um caminho com espaços, coloque-o entre aspas."),
        needs_a_value: say!(option; "Falta o valor da opção {option}."),
        languages: say!(codes; "A opção --lang só aceita um destes idiomas: {codes}."),
        no_such_option: say!(option; "A opção {option} não existe."),
        one_copy_only: say!(option; "A opção {option} é só para uma cópia."),
        repeated: say!(option; "A opção {option} está repetida."),
        required: say!(option; "Falta a opção {option}."),
        no_such_command: say!(command; "O comando “{command}” não existe."),
        needs_a_folder: say!(command; "“{command}” precisa de uma pasta, e só uma."),
        only_folders: say!(command; "“{command}” só lê pastas. Se isso é um ZIP, descompacte-o antes, ou verifique-o inteiro com “trasluz doctor”."),
        needs_a_file: say!(command; "“{command}” precisa de um arquivo DICOM."),
        whole_number: say!(option, text; "{option} deve ser um número inteiro, 0 ou mais, não “{text}”."),
        positive_number: say!(option, text; "{option} deve ser um número inteiro, 1 ou mais, não “{text}”."),
        at_most: say!(option, limit; "{option} aceita no máximo {limit}."),
        bad_voxel: say!(text; "--voxel deve ter três números inteiros, x,y,z, não “{text}”."),
        bad_point: say!(text; "--point deve ter três números em mm, x,y,z, não “{text}”."),
        above_zero: say!(option, text; "{option} deve ser um número maior que 0, como 12.5, não “{text}”."),
        one_middle: "Diga onde está o centro da esfera com --voxel ou com --point, um dos dois.",
        one_threshold: "Dê --percent ou --suv, mas não os dois. Sem nenhum, conta-se toda a esfera.",
        pet_only: "Nessa série não se pode medir nenhum volume: é preciso um PET com SUV, cujos cortes estejam todos à mesma distância e caibam na memória.",
        pet_other_slices: "Nenhum volume é medido: os cortes dessa série não são os mesmos quando se contam as pastas que há dentro. Ponha a série em uma pasta própria.",
        pet_unreadable: "Nenhum volume é medido: algum corte não pôde ser lido de novo, ou não é o que foi conferido.",
        pet_outside: "Não há número: uma parte da esfera sai das imagens. Peça uma menor, ou em outro lugar.",
        pet_missing: "Não há número: falta um corte dentro da esfera.",
        pet_too_many: "Não há número: a esfera tem voxels demais. Peça uma menor.",
        pet_empty: "Não há nada para contar: nenhum voxel tem seu centro dentro da esfera, ou nada capta nela.",
        pet_below: say!(suv; "Não há nada para contar: nada na esfera chega a SUV {suv}."),
        bad_plane: say!(text; "--plane deve ser axial, coronal ou sagittal, não “{text}”."),
        bad_window: say!(text; "--window deve ter um centro e uma largura maior que 0, como 40,400, não “{text}”."),
        one_of: say!(option, words, text; "{option} deve ser {words}, não “{text}”."),
        no_color_mip: "Não existe MIP de uma série em cores: só de imagens em tons de cinza.",
        nifti_all_or_one: "Dê --series para uma só ou --all para todas as da pasta, mas não as duas.",
        nifti_all_done: say!(saved, refused; "Séries salvas: {saved}. Não salvas: {refused}. O JSON diz por quê."),
        nifti_earlier: say!(count; "Arquivos que já estavam na pasta e não são desta vez: {count}. Podem ser de outra pessoa. O JSON os enumera em earlier_files."),
        nifti_name: "O nome em --out precisa terminar em .nii ou, para salvar comprimido, em .nii.gz.",
        nifti_there: say!(path; "{path} já existe e não foi alterado. Dê outro nome em --out ou, para substituí-lo, acrescente --force."),
        nifti_no_volume: "Não é possível salvar como NIfTI: são necessários dois cortes ou mais, em tons de cinza, que digam onde estão no paciente.",
        nifti_uneven: "Não é possível salvar como NIfTI: falta algum corte, ou eles não estão a distâncias iguais. Esse arquivo não tem como dizer isso, e nada é inventado para preenchê-lo.",
        nifti_too_large: "Não é possível salvar como NIfTI, porque seria grande demais. Esse formato aceita no máximo 32767 pixels ou cortes por lado.",
        nifti_tilted: say!(degrees; "Ainda não foi salvo como NIfTI: o aparelho estava inclinado {degrees}°, e os cortes não sobem retos. Um arquivo assim não abre no ITK, e em outros programas aparece torto. Diga o que prefere: com --tilt resample cada corte é deslocado dentro do seu plano até ficar sobre os outros, com os valores interpolados; com --tilt matrix os voxels ficam como estão e só a matriz do arquivo diz isso."),
        nifti_no_philips_scale: "Não é possível salvar com a escala da Philips: algum corte não a traz, em (2005,100E) e (2005,100D), ou ela não bate com a escala do padrão. Sem --scale philips, é salvo com esta última.",
        outside: say!(point, size; "O ponto {point} está fora da série, cujo tamanho é {size}."),
        no_such_slice: say!(index, last; "Não existe o corte {index}: eles vão de 0 a {last}."),
        series_not_found: say!(series; "Não encontro a série {series} nessa pasta. “trasluz series” lista as que existem."),
        series_skipped: say!(series, reason; "A série {series} não pode ser usada. Detalhe técnico, em inglês: {reason}"),
        series_of_several: say!(series; "A série {series} tem imagens de mais de uma pessoa, e elas não são reunidas em um volume. Coloque os arquivos de cada pessoa em uma pasta separada e use só uma delas."),
        series_split: say!(series, parts; "A série {series} está dividida em várias. Escolha uma destas: {parts}"),
        series_unreadable: say!(series, file; "A série {series} ficaria incompleta: não é possível ler seu arquivo {file}."),
        files_changed: "Os arquivos não são os que havia há um momento: foram alterados nesse meio-tempo, ou há outro disco. Podem ser de outra pessoa, por isso nada foi feito com eles. Tente de novo sem alterar nada.",
        cannot_write: say!(path; "Não consegui gravar {path}. Confira se a pasta existe e se você pode gravar nela."),
        technical: say!(detail; "Não foi possível fazer isso. Detalhe técnico, em inglês: {detail}"),
        warning: "aviso",
        covered: say!(count; "Valores encobertos, porque podem dizer quem é o paciente ou não são conhecidos: {count}. Com --show-free-text eles aparecem."),
    },
    help: Help {
        usage: "Uso",
        copy: "pasta, disco ou ZIP",
        folder: "pasta",
        open: "Verifica a cópia de um exame e abre suas imagens e o relatório.",
        doctor: "A mesma verificação, escolhendo onde ela é salva.",
        batch: "Várias cópias de uma vez: uma linha de JSON para cada uma, e uma tabela com onde estão e o que foi encontrado. O código de saída é o pior, nesta ordem: 3, 1, 2, 5, 4, 6, 0. No fim diz quantas há de cada um.",
        series: "Lista as séries da pasta, em JSON. O código de saída é 5 se não houver nenhuma que possa ser usada.",
        slice: "Salva um corte como imagem PNG.",
        mip: "Salva uma projeção de intensidade máxima como imagem PNG.",
        probe: "Dá o valor e a posição de um ponto, em JSON.",
        pet_volume: "Mede uma esfera de um PET com SUV como o visualizador e com os mesmos números, em JSON: volume, SUVmax e onde está, SUVmean, SUVpeak e TLG. Toda ela, ou o que chega a uma parte do seu SUVmax (--percent 41) ou a um SUV (--suv 2.5). Não o use para decidir um tratamento.",
        file: "arquivo",
        nifti: "Salva uma série como arquivo NIfTI, comprimido se o nome terminar em .nii.gz, com seus valores e seu lugar no paciente. Se o aparelho estava inclinado, --tilt diz o que fazer; --scale philips dá os valores do fabricante em uma ressonância da Philips. Um arquivo que já exista só é substituído com --force.",
        nifti_all: "Salva em outra pasta todas as séries que podem ser um arquivo NIfTI, com o número que doctor lhes dá e sem nada do paciente nos nomes. O JSON diz quais foram salvas e por que não as outras. O código de saída é 1 se algum arquivo já existia ou não pôde ser escrito, 5 se nenhuma foi salva e 6 se falta alguma série de cortes.",
        tags: "Lista os elementos de um arquivo DICOM. O que pode dizer quem é o paciente sai encoberto: com --show-free-text tudo é mostrado, inclusive os nomes.",
        mcp: "Oferece a pasta a assistentes de IA por MCP, em inglês.",
        lang: "Idioma das mensagens. Sem ela, o do sistema.",
        exit_codes: "Código de saída de “doctor”",
        not_done: "Não foi possível fazer a verificação",
        no_volume: "Serve para olhar, mas alguns cortes não formam um volume inteiro e os outros comandos não os aceitam (“volume_code” de cada série)",
    },
};
