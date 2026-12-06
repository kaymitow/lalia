//! Texto escrito -> texto para a voz (pt-BR). Puro: sem estado, sem pânico com texto do usuário.

use regex::{Captures, Regex};
use std::sync::OnceLock;

const UNIDADES: &[&str] = &[
    "zero",
    "um",
    "dois",
    "três",
    "quatro",
    "cinco",
    "seis",
    "sete",
    "oito",
    "nove",
    "dez",
    "onze",
    "doze",
    "treze",
    "catorze",
    "quinze",
    "dezesseis",
    "dezessete",
    "dezoito",
    "dezenove",
];
const DEZENAS: &[&str] = &[
    "",
    "",
    "vinte",
    "trinta",
    "quarenta",
    "cinquenta",
    "sessenta",
    "setenta",
    "oitenta",
    "noventa",
];
const CENTENAS_M: &[&str] = &[
    "",
    "cento",
    "duzentos",
    "trezentos",
    "quatrocentos",
    "quinhentos",
    "seiscentos",
    "setecentos",
    "oitocentos",
    "novecentos",
];
const CENTENAS_F: &[&str] = &[
    "",
    "cento",
    "duzentas",
    "trezentas",
    "quatrocentas",
    "quinhentas",
    "seiscentas",
    "setecentas",
    "oitocentas",
    "novecentas",
];
const MESES: &[&str] = &[
    "janeiro",
    "fevereiro",
    "março",
    "abril",
    "maio",
    "junho",
    "julho",
    "agosto",
    "setembro",
    "outubro",
    "novembro",
    "dezembro",
];
/// Femininos que não terminam em "-a/-as" nem nos sufixos de `feminino`.
const FEMININOS: &[&str] = &[
    "mulher", "mulheres", "vez", "vezes", "mãe", "mães", "mão", "mãos", "lei", "leis", "flor",
    "flores", "cor", "cores", "dor", "dores", "voz", "vozes", "luz", "luzes", "noite", "noites",
    "tarde", "tardes", "árvore", "árvores", "parede", "paredes", "chave", "chaves", "ponte",
    "pontes", "fonte", "fontes", "gente", "morte", "mortes", "sorte", "pele", "peles", "classe",
    "classes", "frase", "frases", "fase", "fases", "base", "bases", "crise", "crises", "rede",
    "redes", "fome", "febre", "nuvem", "nuvens", "ordem", "ordens",
];
/// Masculinos (ou palavras que não são substantivo) terminados em "-a/-as".
const MASCULINOS_EM_A: &[&str] = &[
    "a",
    "as",
    "à",
    "às",
    "na",
    "para",
    "era",
    "fora",
    "contra",
    "agora",
    "ainda",
    "nada",
    "toda",
    "dia",
    "dias",
    "mapa",
    "mapas",
    "problema",
    "problemas",
    "sistema",
    "sistemas",
    "tema",
    "temas",
    "programa",
    "programas",
    "planeta",
    "planetas",
    "clima",
    "climas",
    "idioma",
    "idiomas",
    "poema",
    "poemas",
    "drama",
    "dramas",
    "cinema",
    "cinemas",
    "esquema",
    "esquemas",
    "dilema",
    "dilemas",
    "telefonema",
    "telefonemas",
    "fantasma",
    "fantasmas",
    "cometa",
    "cometas",
    "poeta",
    "poetas",
    "atleta",
    "atletas",
    "papa",
    "papas",
    "pijama",
    "pijamas",
    "guarda",
    "guardas",
    "diploma",
    "diplomas",
    "enigma",
    "enigmas",
    "trauma",
    "traumas",
    "aroma",
    "aromas",
    "gorila",
    "gorilas",
    "mas",
    "pelas",
];
/// Abreviações que não encerram frase (a palavra vem sem o ponto).
const ABREVIACOES: &[&str] = &[
    "dr", "dra", "sr", "sra", "srs", "sras", "prof", "profa", "etc", "av", "ex", "jr", "pág",
    "págs", "cap", "séc", "vol", "aprox", "ltda", "vs", "sto", "sta",
];

/// Número por extenso em pt-BR, até 999 bilhões. `None` acima disso.
/// `fem` vale para as centenas e o "mil" ("duzentas e uma", "duas mil").
pub(crate) fn por_extenso(n: u64, fem: bool) -> Option<String> {
    if n == 0 {
        return Some("zero".into());
    }
    if n >= 1_000_000_000_000 {
        return None;
    }
    let mut s = String::new();
    for (div, sing, plur) in [
        (1_000_000_000u64, "bilhão", "bilhões"),
        (1_000_000, "milhão", "milhões"),
        (1_000, "mil", "mil"),
        (1, "", ""),
    ] {
        let g = (n / div) % 1000;
        if g == 0 {
            continue;
        }
        // "mil" concorda com o substantivo ("duzentas mil pessoas"); milhão e bilhão não.
        let txt = match (div, g) {
            (1, _) => ate_mil(g, fem),
            (1_000, 1) => "mil".to_string(),
            (1_000, _) => format!("{} mil", ate_mil(g, fem)),
            (_, 1) => format!("um {sing}"),
            _ => format!("{} {plur}", ate_mil(g, false)),
        };
        if !s.is_empty() {
            // "e" só antes da última classe, se ela for redonda ou menor que cem.
            let e = n.is_multiple_of(div) && (g < 100 || g.is_multiple_of(100));
            s.push_str(if e { " e " } else { " " });
        }
        s.push_str(&txt);
    }
    Some(s)
}

/// Ordinal por extenso, de 1 a 999: "vigésimo primeiro", "centésima".
fn ordinal_extenso(n: u64, fem: bool) -> Option<String> {
    const C: [&str; 10] = [
        "",
        "centésim",
        "ducentésim",
        "trecentésim",
        "quadringentésim",
        "quingentésim",
        "sexcentésim",
        "septingentésim",
        "octingentésim",
        "noningentésim",
    ];
    const D: [&str; 10] = [
        "",
        "décim",
        "vigésim",
        "trigésim",
        "quadragésim",
        "quinquagésim",
        "sexagésim",
        "septuagésim",
        "octogésim",
        "nonagésim",
    ];
    const U: [&str; 10] = [
        "", "primeir", "segund", "terceir", "quart", "quint", "sext", "sétim", "oitav", "non",
    ];
    if n == 0 || n >= 1000 {
        return None;
    }
    let fim = if fem { "a" } else { "o" };
    let partes: Vec<String> = [
        C[(n / 100) as usize],
        D[(n / 10 % 10) as usize],
        U[(n % 10) as usize],
    ]
    .iter()
    .filter(|r| !r.is_empty())
    .map(|r| format!("{r}{fim}"))
    .collect();
    Some(partes.join(" "))
}

/// Palavra feminina depois de um número? Heurística: lista, sufixos e "-a/-as".
fn feminino(palavra: &str, singular: bool) -> bool {
    let p = palavra.to_lowercase();
    if FEMININOS.contains(&p.as_str()) {
        return true;
    }
    if MASCULINOS_EM_A.contains(&p.as_str()) || p.ends_with("ista") || p.ends_with("istas") {
        return false;
    }
    const SUFIXOS: &[&str] = &[
        "ção", "ções", "são", "sões", "dade", "dades", "gem", "gens", "tude", "tudes",
    ];
    if SUFIXOS.iter().any(|s| p.ends_with(s)) {
        return true;
    }
    if singular {
        p.ends_with('a') && p.chars().count() > 2
    } else {
        p.ends_with("as")
    }
}

/// Número cardinal com fallback para os dígitos (números gigantes).
fn num(n: u64) -> String {
    por_extenso(n, false).unwrap_or_else(|| n.to_string())
}

/// Menos de mil, sem sufixo de escala.
fn ate_mil(n: u64, fem: bool) -> String {
    if n == 100 {
        return "cem".into();
    }
    let c = (n / 100) as usize;
    let r = n % 100;
    let mut out = String::new();
    if c > 0 {
        out.push_str(if fem { CENTENAS_F[c] } else { CENTENAS_M[c] });
    }
    if r > 0 {
        if c > 0 {
            out.push_str(" e ");
        }
        if r < 20 {
            out.push_str(palavra_unidade(r as usize, fem));
        } else {
            out.push_str(DEZENAS[(r / 10) as usize]);
            let u = (r % 10) as usize;
            if u > 0 {
                out.push_str(" e ");
                out.push_str(palavra_unidade(u, fem));
            }
        }
    }
    out
}

fn palavra_unidade(n: usize, fem: bool) -> &'static str {
    match (n, fem) {
        (1, true) => "uma",
        (2, true) => "duas",
        _ => UNIDADES[n],
    }
}

/// Dígitos um a um: "11" -> "um um". Para telefone, CPF, CEP e versões.
fn soletrar(s: &str) -> String {
    s.chars()
        .filter_map(|c| c.to_digit(10))
        .map(|d| UNIDADES[d as usize])
        .collect::<Vec<_>>()
        .join(" ")
}
/// Romano -> inteiro. Só a grafia canônica ("IV", não "IIII" nem "IC").
fn romano(s: &str) -> Option<u64> {
    let vals: Vec<u64> = s
        .chars()
        .map(|c| match c {
            'I' => Some(1),
            'V' => Some(5),
            'X' => Some(10),
            'L' => Some(50),
            'C' => Some(100),
            'D' => Some(500),
            'M' => Some(1000),
            _ => None,
        })
        .collect::<Option<_>>()?;
    let mut total: i64 = 0;
    for (i, &a) in vals.iter().enumerate() {
        let b = vals.get(i + 1).copied().unwrap_or(0);
        total += if a < b { -(a as i64) } else { a as i64 };
    }
    let total = u64::try_from(total).ok().filter(|&t| t > 0 && t < 4000)?;
    (canonico(total) == s).then_some(total)
}

/// Inteiro -> romano canônico, para conferir a entrada.
fn canonico(mut n: u64) -> String {
    let mut s = String::new();
    for (v, r) in [
        (1000, "M"),
        (900, "CM"),
        (500, "D"),
        (400, "CD"),
        (100, "C"),
        (90, "XC"),
        (50, "L"),
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= v {
            s.push_str(r);
            n -= v;
        }
    }
    s
}

fn nome_unidade(u: &str, plural: bool) -> &'static str {
    match (u, plural) {
        ("km/h", false) => "quilômetro por hora",
        ("km/h", true) => "quilômetros por hora",
        ("km²", false) => "quilômetro quadrado",
        ("km²", true) => "quilômetros quadrados",
        ("m²", false) => "metro quadrado",
        ("m²", true) => "metros quadrados",
        ("km", false) => "quilômetro",
        ("km", true) => "quilômetros",
        ("kg", false) => "quilograma",
        ("kg", true) => "quilogramas",
        ("cm", false) => "centímetro",
        ("cm", true) => "centímetros",
        ("mm", false) => "milímetro",
        ("mm", true) => "milímetros",
        ("ml", false) => "mililitro",
        ("ml", true) => "mililitros",
        ("m", false) => "metro",
        ("m", true) => "metros",
        ("g", false) => "grama",
        ("g", true) => "gramas",
        ("°C", false) => "grau Celsius",
        _ => "graus Celsius",
    }
}

fn horas(h: u64, m: u64) -> String {
    // "hora" é feminino: "duas horas", "vinte e uma horas".
    let hs = if h == 1 {
        "uma hora".to_string()
    } else {
        format!(
            "{} horas",
            por_extenso(h, true).unwrap_or_else(|| h.to_string())
        )
    };
    if m == 0 {
        return hs;
    }
    let ms = if m == 1 {
        "um minuto".to_string()
    } else {
        format!("{} minutos", num(m))
    };
    format!("{hs} e {ms}")
}

struct Padroes {
    referencia: Regex,
    emoji: Regex,
    url: Regex,
    email: Regex,
    negativo: Regex,
    abreviacoes: Vec<(Regex, &'static str)>,
    etc: Regex,
    dinheiro: Regex,
    telefone: Regex,
    cpf: Regex,
    cep: Regex,
    data: Regex,
    hora: Regex,
    hora_h: Regex,
    ordinal: Regex,
    romano: Regex,
    unidade: Regex,
    percentual: Regex,
    pontuado: Regex,
    as_horas: Regex,
    generico: Regex,
    espacos: Regex,
    linhas: Regex,
    antes_pontuacao: Regex,
}

fn re(p: &str) -> Regex {
    // Padrões fixos no código: se algum falhasse, falharia já no primeiro teste.
    Regex::new(p).expect("regex fixa da Lalia")
}

fn padroes() -> &'static Padroes {
    static P: OnceLock<Padroes> = OnceLock::new();
    P.get_or_init(|| Padroes {
        referencia: re(r"\[\d+\]"),
        emoji: re(r"[\x{1F000}-\x{1FAFF}\x{2600}-\x{27BF}\x{FE0F}\x{200D}]"),
        url: re(r"(?i)(?:https?://|www\.)\S+"),
        email: re(r"[\w.+-]+@[\w-]+(?:\.[\w-]+)+"),
        negativo: re(r"(^|\s)-(\d)"),
        abreviacoes: [
            ("Dr.", "Doutor"),
            ("Dra.", "Doutora"),
            ("Sr.", "Senhor"),
            ("Sra.", "Senhora"),
            ("Srs.", "Senhores"),
            ("Sras.", "Senhoras"),
            ("Prof.", "Professor"),
            ("Profa.", "Professora"),
            ("p. ex.", "por exemplo"),
            ("Av.", "Avenida"),
            ("av.", "avenida"),
            ("pág.", "página"),
            ("págs.", "páginas"),
            ("cap.", "capítulo"),
            ("Cap.", "Capítulo"),
            ("séc.", "século"),
            ("Séc.", "Século"),
            ("vol.", "volume"),
            ("aprox.", "aproximadamente"),
            ("nº", "número"),
            ("n°", "número"),
        ]
        .iter()
        .map(|(a, b)| (re(&format!(r"\b{}", regex::escape(a))), *b))
        .collect(),
        etc: re(r"\betc\.(\s+\p{Lu}|\s*$)?"),
        dinheiro: re(
            r"(R|US)\$\s?(\d{1,3}(?:\.\d{3})+|\d+)(?:,(\d{1,2}))?(?:\s+(mil|milhão|milhões|bilhão|bilhões)\b)?",
        ),
        telefone: re(r"(?:\+\d{2}\s?)?(?:\(\d{2}\)\s?|\b\d{2}\s)\d{4,5}-\d{4}\b|\b\d{5}-\d{4}\b"),
        cpf: re(r"\d{3}\.\d{3}\.\d{3}-\d{2}"),
        cep: re(r"\b\d{5}-\d{3}\b"),
        data: re(r"\b(\d{1,2})/(\d{1,2})/(\d{4})\b"),
        hora: re(r"\b(\d{1,2})(?:h|:)(\d{2})(?:min)?\b"),
        hora_h: re(r"\b(\d{1,2})h\b"),
        ordinal: re(r"\b(\d+)([ªº])"),
        romano: re(
            r"\b((?i:século|capítulo|rei|rainha|papa|volume)|Dom \p{Lu}\p{Ll}+|Pedro|João|Luís|Carlos|Filipe|Afonso|Henrique|Manuel|Bento|Pio|Paulo|Leão|Gregório|Clemente|Isabel|Elizabeth|Maria|Napoleão|Jorge|Eduardo|Guilherme|Fernando)\s+([IVXLCDM]+)\b",
        ),
        unidade: re(r"\b(\d+(?:,\d+)?)\s?(km/h|km²|m²|km|kg|cm|mm|ml|m|g|°C)([^\p{L}\p{N}]|$)"),
        percentual: re(r"\b(\d+(?:,\d+)?)\s?%"),
        pontuado: re(r"\b\d+(?:\.\d+)+\b"),
        as_horas: re(r"(?i)\b(às?\s+)(\d{1,2})\b"),
        generico: re(r"\b(\d{1,3}(?:\.\d{3})+|\d+)(,\d+)?(\s+mil\b)?(\s*\p{L}+)?"),
        espacos: re(r"[^\S\n]+"),
        linhas: re(r" ?\n[\s]*"),
        antes_pontuacao: re(r" ([,.;:!?])"),
    })
}

/// Parte decimal falada: "05" -> "zero cinco", "5" -> "cinco".
fn decimal(frac: &str) -> String {
    if frac.starts_with('0') {
        soletrar(frac)
    } else {
        frac.parse::<u64>().map_or_else(|_| soletrar(frac), num)
    }
}

fn dinheiro(c: &Captures) -> String {
    let (sing, plur) = if &c[1] == "US" {
        ("dólar", "dólares")
    } else {
        ("real", "reais")
    };
    let reais: u64 = c[2].replace('.', "").parse().unwrap_or(0);
    if let Some(escala) = c.get(4) {
        // "R$ 2 milhões" -> "dois milhões de reais"; "R$ 1,5 mil" -> "um vírgula cinco mil reais"
        let virgula = c.get(3).map_or(String::new(), |m| {
            format!(" vírgula {}", decimal(m.as_str()))
        });
        let de = if escala.as_str() == "mil" { "" } else { " de" };
        return format!("{}{virgula} {}{de} {plur}", num(reais), escala.as_str());
    }
    let cent: u64 = c.get(3).map_or(0, |m| {
        let s = m.as_str();
        let v: u64 = s.parse().unwrap_or(0);
        if s.len() == 1 {
            v * 10
        } else {
            v
        }
    });
    let mut partes = Vec::new();
    if reais > 0 || cent == 0 {
        let de = if reais > 0 && reais.is_multiple_of(1_000_000) {
            "de "
        } else {
            ""
        };
        partes.push(format!(
            "{} {de}{}",
            num(reais),
            if reais == 1 { sing } else { plur }
        ));
    }
    if cent > 0 {
        partes.push(format!(
            "{} {}",
            num(cent),
            if cent == 1 { "centavo" } else { "centavos" }
        ));
    }
    partes.join(" e ")
}

fn data(c: &Captures) -> String {
    let dia: u64 = c[1].parse().unwrap_or(0);
    let mes: usize = c[2].parse().unwrap_or(0);
    let ano: u64 = c[3].parse().unwrap_or(0);
    if !(1..=12).contains(&mes) || !(1..=31).contains(&dia) {
        return c[0].to_string();
    }
    let dia_txt = if dia == 1 {
        "primeiro".to_string()
    } else {
        num(dia)
    };
    format!("{dia_txt} de {} de {}", MESES[mes - 1], num(ano))
}

fn ordinal(c: &Captures) -> String {
    let n: u64 = c[1].parse().unwrap_or(0);
    ordinal_extenso(n, &c[2] == "ª").unwrap_or_else(|| num(n))
}

fn romano_txt(c: &Captures) -> String {
    let r = &c[2];
    // "rei D. João": letra solta de valor alto é inicial, não número.
    let inicial = r.len() == 1 && "LCDM".contains(r);
    let Some(n) = romano(r).filter(|_| !inicial) else {
        return c[0].to_string();
    };
    let prefixo = &c[1];
    let fem = ["rainha", "isabel", "elizabeth", "maria"].contains(&prefixo.to_lowercase().as_str());
    // Regra da gramática: ordinal até décimo, cardinal daí em diante.
    let palavra = match ordinal_extenso(n, fem) {
        Some(o) if n <= 10 => o,
        _ => num(n),
    };
    format!("{prefixo} {palavra}")
}

fn unidade(c: &Captures) -> String {
    let numero = &c[1];
    let plural = numero != "1";
    format!("{numero} {}{}", nome_unidade(&c[2], plural), &c[3])
}

fn pontuado(c: &Captures) -> String {
    let partes: Vec<&str> = c[0].split('.').collect();
    let milhar = partes[1..].iter().all(|p| p.len() == 3) && partes[0].len() <= 3;
    if milhar {
        return c[0].to_string(); // milhar: o genérico lê, com gênero
    }
    partes
        .iter()
        .map(|p| soletrar(p))
        .collect::<Vec<_>>()
        .join(" ponto ")
}

fn generico(c: &Captures) -> String {
    let digitos = &c[1];
    let mil = c.get(3).map_or("", |m| m.as_str());
    let resto = c.get(4).map_or("", |m| m.as_str());
    // Número colado em letra ("3D") ganha um espaço; gênero só vale com espaço.
    let colado = !resto.is_empty() && !resto.starts_with(char::is_whitespace);
    let resto = if colado {
        format!(" {resto}")
    } else {
        resto.to_string()
    };
    if digitos.len() > 1 && digitos.starts_with('0') && c.get(2).is_none() && mil.is_empty() {
        return format!("{}{resto}", soletrar(digitos)); // "007"
    }
    let Ok(n) = digitos.replace('.', "").parse::<u64>() else {
        return c[0].to_string();
    };
    let singular = n == 1 && c.get(2).is_none() && mil.is_empty();
    // Ano escrito sem ponto ("Em 2002 muitas pessoas") é sempre masculino.
    // ponytail: "2000 pessoas" sem ponto também sai masculino; escreva "2.000".
    let ano = !digitos.contains('.')
        && (1000..=2100).contains(&n)
        && c.get(2).is_none()
        && mil.is_empty();
    let fem = !colado && !ano && feminino(resto.trim(), singular);
    let Some(base) = por_extenso(n, fem) else {
        return c[0].to_string();
    };
    let virgula = c.get(2).map_or(String::new(), |m| {
        format!(" vírgula {}", decimal(&m.as_str()[1..]))
    });
    format!("{base}{virgula}{mil}{resto}")
}

/// Texto escrito -> texto para a voz.
pub fn normalizar(texto: &str) -> String {
    let p = padroes();
    let mut t = p.referencia.replace_all(texto, "").into_owned();
    t = p.emoji.replace_all(&t, "").into_owned();
    t = p
        .url
        .replace_all(&t, |c: &Captures| {
            // A pontuação no fim pertence à frase, não ao endereço.
            let u = &c[0];
            let corpo = u.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'']);
            format!("link{}", &u[corpo.len()..])
        })
        .into_owned();
    t = p.email.replace_all(&t, "endereço de e-mail").into_owned();
    t = t.replace('&', " e ");
    for (re, sub) in &p.abreviacoes {
        t = re.replace_all(&t, *sub).into_owned();
    }
    t = p
        .etc
        .replace_all(&t, |c: &Captures| match c.get(1) {
            // "etc." no fim da frase também é o ponto final dela.
            Some(depois) => format!("et cetera.{}", depois.as_str()),
            None => "et cetera".to_string(),
        })
        .into_owned();
    t = p.negativo.replace_all(&t, "${1}menos ${2}").into_owned();
    t = p.dinheiro.replace_all(&t, dinheiro).into_owned();
    t = p
        .telefone
        .replace_all(&t, |c: &Captures| soletrar(&c[0]))
        .into_owned();
    t = p
        .cpf
        .replace_all(&t, |c: &Captures| soletrar(&c[0]))
        .into_owned();
    t = p
        .cep
        .replace_all(&t, |c: &Captures| soletrar(&c[0]))
        .into_owned();
    t = p.data.replace_all(&t, data).into_owned();
    t = p
        .hora
        .replace_all(&t, |c: &Captures| {
            let h: u64 = c[1].parse().unwrap_or(0);
            let m: u64 = c[2].parse().unwrap_or(0);
            if m > 59 {
                c[0].to_string()
            } else {
                horas(h, m)
            }
        })
        .into_owned();
    t = p
        .hora_h
        .replace_all(&t, |c: &Captures| horas(c[1].parse().unwrap_or(0), 0))
        .into_owned();
    t = p.ordinal.replace_all(&t, ordinal).into_owned();
    t = p.romano.replace_all(&t, romano_txt).into_owned();
    t = p.unidade.replace_all(&t, unidade).into_owned();
    t = p
        .percentual
        .replace_all(&t, |c: &Captures| format!("{} por cento", &c[1]))
        .into_owned();
    t = p.pontuado.replace_all(&t, pontuado).into_owned();
    t = p
        .as_horas
        .replace_all(&t, |c: &Captures| {
            // "às 2" é hora: feminino, mesmo sem "h".
            let n: u64 = c[2].parse().unwrap_or(0);
            format!("{}{}", &c[1], por_extenso(n, true).unwrap_or_default())
        })
        .into_owned();
    t = p.generico.replace_all(&t, generico).into_owned();
    // Espaços colapsam; a quebra de linha fica (é pausa de título e parágrafo).
    t = p.espacos.replace_all(&t, " ").into_owned();
    t = p.linhas.replace_all(&t, "\n").into_owned();
    t = p.antes_pontuacao.replace_all(&t, "$1").into_owned();
    t.trim().to_string()
}

/// Texto escrito -> texto para a voz, na língua dada. Só o português escreve números, datas,
/// dinheiro e siglas por extenso; em inglês a voz já lê números e símbolos, então só saem o que
/// não se lê (referências, emoji) e endereços viram "link" e "email address".
pub fn normalizar_lingua(texto: &str, lingua: crate::Lingua) -> String {
    if lingua == crate::Lingua::Pt {
        return normalizar(texto);
    }
    let p = padroes();
    let mut t = p.referencia.replace_all(texto, "").into_owned();
    t = p.emoji.replace_all(&t, "").into_owned();
    t = p
        .url
        .replace_all(&t, |c: &Captures| {
            let u = &c[0];
            let corpo = u.trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '"', '\'']);
            format!("link{}", &u[corpo.len()..])
        })
        .into_owned();
    t = p.email.replace_all(&t, "email address").into_owned();
    t = t.replace('&', " and ");
    t = p.espacos.replace_all(&t, " ").into_owned();
    t = p
        .linhas
        .replace_all(
            &t, "
",
        )
        .into_owned();
    t = p.antes_pontuacao.replace_all(&t, "$1").into_owned();
    t.trim().to_string()
}

/// Divide em trechos de até `max_chars` caracteres, sem cortar frase no meio
/// quando dá, nem palavra nunca: palavra maior que o limite vira um trecho só.
/// Não altera o texto: juntar os trechos devolve a entrada, menos os espaços
/// nas bordas.
pub fn frases(texto: &str, max_chars: usize) -> Vec<String> {
    let max = max_chars.max(1);
    let mut unidades: Vec<String> = Vec::new();
    for frase in dividir_frases(texto) {
        if largura(&frase) <= max {
            unidades.push(frase);
        } else {
            unidades.extend(quebrar(&frase, max));
        }
    }
    let mut saida = Vec::new();
    let mut atual = String::new();
    for u in unidades {
        let junto = format!("{atual}{u}");
        if !atual.trim().is_empty() && largura(&junto) > max {
            saida.push(atual.trim().to_string());
            atual = u;
        } else {
            atual = junto;
        }
    }
    if !atual.trim().is_empty() {
        saida.push(atual.trim().to_string());
    }
    saida
}

/// Caracteres que contam, sem os espaços das bordas.
fn largura(s: &str) -> usize {
    s.trim().chars().count()
}

/// Frases com o espaço que vem depois. Não corta em abreviação, inicial,
/// decimal nem reticências.
pub(crate) fn dividir_frases(t: &str) -> Vec<String> {
    let pares: Vec<(usize, char)> = t.char_indices().collect();
    let mut out = Vec::new();
    let mut inicio = 0usize;
    for (i, &(pos, c)) in pares.iter().enumerate() {
        let fim = match c {
            '\n' => pos + 1,
            '.' | '!' | '?' => {
                let prox = pares.get(i + 1).map(|p| p.1);
                let anterior_ponto = i > 0 && pares[i - 1].1 == '.';
                let encerra = prox.is_none_or(char::is_whitespace);
                if !encerra || c == '.' && (prox == Some('.') || anterior_ponto) {
                    continue;
                }
                if c == '.' && abreviacao(&t[..pos]) {
                    continue;
                }
                let depois = pos + c.len_utf8();
                let ws = t[depois..]
                    .chars()
                    .take_while(|ch| ch.is_whitespace() && *ch != '\n')
                    .map(char::len_utf8)
                    .sum::<usize>();
                depois + ws
            }
            _ => continue,
        };
        out.push(t[inicio..fim].to_string());
        inicio = fim;
    }
    if inicio < t.len() {
        out.push(t[inicio..].to_string());
    }
    out
}

fn abreviacao(antes: &str) -> bool {
    let palavra = antes.rsplit(char::is_whitespace).next().unwrap_or("");
    if palavra.chars().count() == 1 {
        return true; // inicial ou letra solta: "J. K.", "p. ex."
    }
    ABREVIACOES.contains(&palavra.to_lowercase().as_str())
}

/// Parte um trecho longo em vírgula, depois em espaço. Palavra inteira fica
/// inteira, mesmo maior que o limite.
fn quebrar(s: &str, max: usize) -> Vec<String> {
    let mut out = Vec::new();
    for p in partir_apos(s, |c| c == ',') {
        if largura(&p) <= max {
            out.push(p);
        } else {
            out.extend(partir_apos(&p, char::is_whitespace));
        }
    }
    out
}

/// Corta depois de cada caractere que satisfaz `pred`, mantendo tudo.
fn partir_apos(s: &str, pred: impl Fn(char) -> bool) -> Vec<String> {
    let mut out = Vec::new();
    let mut atual = String::new();
    for ch in s.chars() {
        atual.push(ch);
        if pred(ch) {
            out.push(std::mem::take(&mut atual));
        }
    }
    if !atual.is_empty() {
        out.push(atual);
    }
    out
}

#[cfg(test)]
mod testes_idioma {
    use super::normalizar_lingua;
    use crate::Lingua;

    #[test]
    fn ingles_nao_escreve_numero_por_extenso() {
        assert_eq!(
            normalizar_lingua(
                "It costs $5.50 at 3:30 PM, see https://x.com/a.",
                Lingua::En
            ),
            "It costs $5.50 at 3:30 PM, see link."
        );
        assert_eq!(
            normalizar_lingua("Mail me at ana@exemplo.com & call.", Lingua::En),
            "Mail me at email address and call."
        );
    }

    #[test]
    fn portugues_segue_igual() {
        let t = "Custa R$ 5,50 às 15h.";
        assert_eq!(normalizar_lingua(t, Lingua::Pt), super::normalizar(t));
        assert!(!normalizar_lingua(t, Lingua::Pt).contains("R$"));
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const CASOS: &[(&str, &str)] = &[
        // números e gênero
        ("2 pessoas", "duas pessoas"),
        ("1 pessoa", "uma pessoa"),
        ("300 fábricas", "trezentas fábricas"),
        ("15 pessoas", "quinze pessoas"),
        ("100 anos", "cem anos"),
        ("101 anos", "cento e um anos"),
        ("1000", "mil"),
        ("1.000 pessoas", "mil pessoas"),
        ("1.000.000", "um milhão"),
        ("1.250", "mil duzentos e cinquenta"),
        ("2.500 km", "dois mil e quinhentos quilômetros"),
        ("12345", "doze mil trezentos e quarenta e cinco"),
        ("1100", "mil e cem"),
        ("1000500", "um milhão e quinhentos"),
        ("2022", "dois mil e vinte e dois"),
        ("2 horas", "duas horas"),
        ("3 de maio", "três de maio"),
        ("-5 graus", "menos cinco graus"),
        ("10-15", "dez-quinze"),
        ("Brasil 2022", "Brasil dois mil e vinte e dois"),
        ("0,5", "zero vírgula cinco"),
        ("1,05", "um vírgula zero cinco"),
        ("3,5%", "três vírgula cinco por cento"),
        // dinheiro e percentual
        (
            "R$ 1.250,50",
            "mil duzentos e cinquenta reais e cinquenta centavos",
        ),
        ("R$ 10", "dez reais"),
        ("R$ 1", "um real"),
        ("R$ 5,90", "cinco reais e noventa centavos"),
        ("15%", "quinze por cento"),
        // ordinais e romanos
        ("3ª vez", "terceira vez"),
        ("1º lugar", "primeiro lugar"),
        ("2º", "segundo"),
        ("1ª", "primeira"),
        ("séc. XIX", "século dezenove"),
        ("Dom Pedro II", "Dom Pedro segundo"),
        ("Carlos V", "Carlos quinto"),
        ("capítulo IV", "capítulo quarto"),
        ("capítulo 3", "capítulo três"),
        ("rei XIV", "rei catorze"),
        // datas e horas
        (
            "07/09/1822",
            "sete de setembro de mil oitocentos e vinte e dois",
        ),
        ("01/01/2000", "primeiro de janeiro de dois mil"),
        ("15h30", "quinze horas e trinta minutos"),
        ("15:30", "quinze horas e trinta minutos"),
        ("15h", "quinze horas"),
        ("9:05", "nove horas e cinco minutos"),
        ("00:00", "zero horas"),
        ("Me encontre às 15h.", "Me encontre às quinze horas."),
        // unidades
        ("10 km/h", "dez quilômetros por hora"),
        ("25 °C", "vinte e cinco graus Celsius"),
        ("2 m²", "dois metros quadrados"),
        ("3 km²", "três quilômetros quadrados"),
        ("1 km", "um quilômetro"),
        ("10 kg", "dez quilogramas"),
        ("10 minutos", "dez minutos"),
        // abreviações
        ("Dr. Silva", "Doutor Silva"),
        ("Dra. Ana", "Doutora Ana"),
        ("Sra. Ana", "Senhora Ana"),
        ("p. ex. isso", "por exemplo isso"),
        ("etc.", "et cetera."),
        ("av. Paulista", "avenida Paulista"),
        ("nº 5", "número cinco"),
        // URLs, e-mails, símbolos e lixo
        ("veja https://exemplo.com/a", "veja link"),
        (
            "escreva joao@exemplo.com.br agora",
            "escreva endereço de e-mail agora",
        ),
        ("A & B", "A e B"),
        ("oi 🎉 tudo", "oi tudo"),
        ("texto[1] final[23]", "texto final"),
        // telefone, CPF, CEP, versões
        (
            "fone (11) 98765-4321",
            "fone um um nove oito sete seis cinco quatro três dois um",
        ),
        (
            "CPF 123.456.789-09",
            "CPF um dois três quatro cinco seis sete oito nove zero nove",
        ),
        ("CEP 01310-100", "CEP zero um três um zero um zero zero"),
        ("3.12", "três ponto um dois"),
        ("versão 2.0.1", "versão dois ponto zero ponto um"),
        // NÃO devem mudar
        ("USP e ONU", "USP e ONU"),
        ("vinte e cinco", "vinte e cinco"),
        ("Ele disse oi.", "Ele disse oi."),
        ("Brasil", "Brasil"),
        ("", ""),
    ];

    #[test]
    fn casos_de_tabela() {
        for (entrada, esperado) in CASOS {
            assert_eq!(normalizar(entrada), *esperado, "entrada: {entrada:?}");
        }
    }

    #[test]
    fn numero_grande_fica_em_digitos() {
        assert_eq!(normalizar("9999999999999"), "9999999999999");
    }

    #[test]
    fn texto_hostil_nao_entra_em_panico() {
        for entrada in [
            "%",
            "R$",
            "[",
            "h",
            "08/13/2020",
            "31/12/1999",
            "\u{0}",
            "é€ß",
        ] {
            let _ = normalizar(entrada);
        }
    }

    #[test]
    fn frase_nao_corta_em_abreviacao() {
        assert_eq!(frases("Dr. Silva chegou.", 12), ["Dr. Silva", "chegou."]);
    }

    #[test]
    fn frase_nao_corta_em_decimal() {
        assert_eq!(
            frases("Pi é 3.14 aqui. Fim.", 12),
            ["Pi é 3.14", "aqui. Fim."]
        );
    }

    #[test]
    fn frase_nao_corta_em_reticencias() {
        assert_eq!(frases("Ele parou... e foi.", 100), ["Ele parou... e foi."]);
    }

    #[test]
    fn frases_agrupam_respeitando_max() {
        assert_eq!(frases("Olá. Tudo bem?", 100), ["Olá. Tudo bem?"]);
        assert_eq!(frases("Olá. Tudo bem?", 6), ["Olá.", "Tudo", "bem?"]);
    }

    #[test]
    fn frase_gigante_corta_em_virgula_e_depois_espaco() {
        assert_eq!(frases("a, b, c, d", 4), ["a,", "b,", "c, d"]);
    }

    #[test]
    fn palavra_longa_nao_e_cortada() {
        assert_eq!(
            frases("supercalifragilistico", 5),
            ["supercalifragilistico"]
        );
    }

    #[test]
    fn frases_nao_quebram_caractere_multibyte() {
        assert_eq!(frases("ação é ótima", 4), ["ação", "é", "ótima"]);
    }

    #[test]
    fn frases_vazio_e_quebra_de_linha() {
        assert!(frases("", 10).is_empty());
        assert_eq!(frases("Um\nDois", 100), ["Um\nDois"]);
    }

    #[test]
    fn frases_nao_perdem_conteudo() {
        let texto = "Primeira frase, com vírgula. Segunda sem nada depois de nada! Terceira? Sim.";
        let juntado: String = frases(texto, 10).join(" ");
        let sem_espacos = |s: &str| s.split_whitespace().collect::<String>();
        assert_eq!(sem_espacos(&juntado), sem_espacos(texto));
        assert!(frases(texto, 10).iter().all(|p| !p.is_empty()));
    }

    #[test]
    fn romano_basico() {
        assert_eq!(romano("XIX"), Some(19));
        assert_eq!(romano("IV"), Some(4));
        assert_eq!(romano(""), None);
    }
}

/// Casos adversariais da auditoria: o que estraga a leitura em voz alta.
#[cfg(test)]
mod auditoria {
    use super::*;

    const CASOS: &[(&str, &str)] = &[
        // gênero
        ("2h", "duas horas"),
        ("21h", "vinte e uma horas"),
        ("22:00", "vinte e duas horas"),
        ("12h01", "doze horas e um minuto"),
        ("2 semanas", "duas semanas"),
        ("2 dias", "dois dias"),
        ("2 problemas", "dois problemas"),
        ("2 artistas", "dois artistas"),
        ("200.000 pessoas", "duzentas mil pessoas"),
        ("2 mil pessoas", "duas mil pessoas"),
        ("2 milhões de pessoas", "dois milhões de pessoas"),
        ("1 noite", "uma noite"),
        ("1 dia", "um dia"),
        ("2 noites", "duas noites"),
        ("3 canções", "três canções"),
        ("2 cidades", "duas cidades"),
        ("às 2 da tarde", "às duas da tarde"),
        ("2 Pessoas", "duas Pessoas"),
        ("1.001 noites", "mil e uma noites"),
        ("de 2 a 3 dias", "de dois a três dias"),
        ("artigo 2 da Constituição", "artigo dois da Constituição"),
        (
            "Em 2002 muitas pessoas",
            "Em dois mil e dois muitas pessoas",
        ),
        (
            "Em 1822 várias revoltas",
            "Em mil oitocentos e vinte e dois várias revoltas",
        ),
        ("às 2", "às duas"),
        ("a 2 metros", "a dois metros"),
        ("2 vezes", "duas vezes"),
        ("1 hora", "uma hora"),
        ("2 para 3", "dois para três"),
        ("R$ 1.000.000,50", "um milhão de reais e cinquenta centavos"),
        ("Capítulo 1", "Capítulo um"),
        // "e" entre as classes
        ("1.250.000", "um milhão duzentos e cinquenta mil"),
        ("1.200.300", "um milhão duzentos mil e trezentos"),
        ("1.200.000", "um milhão e duzentos mil"),
        ("1.001.000", "um milhão e mil"),
        ("2.000.050", "dois milhões e cinquenta"),
        ("1.000,50", "mil vírgula cinquenta"),
        // dinheiro
        ("R$ 2 milhões", "dois milhões de reais"),
        ("R$ 1,5 bilhão", "um vírgula cinco bilhão de reais"),
        ("R$ 3 mil", "três mil reais"),
        ("R$ 1.000.000", "um milhão de reais"),
        ("R$ 0,50", "cinquenta centavos"),
        ("R$ 1,00", "um real"),
        ("R$ 0,01", "um centavo"),
        ("R$5,5", "cinco reais e cinquenta centavos"),
        ("US$ 10", "dez dólares"),
        ("US$ 1", "um dólar"),
        // decimais e porcentagem
        ("3.120", "três mil cento e vinte"),
        ("50 %", "cinquenta por cento"),
        ("100%", "cem por cento"),
        // horas
        ("15h30min", "quinze horas e trinta minutos"),
        ("das 8h às 18h", "das oito horas às dezoito horas"),
        // ordinais
        ("21º", "vigésimo primeiro"),
        ("100ª", "centésima"),
        ("32ª edição", "trigésima segunda edição"),
        ("10º", "décimo"),
        // romanos
        ("Século XXI", "Século vinte e um"),
        ("século V", "século quinto"),
        ("cap. III", "capítulo terceiro"),
        ("Papa Bento XVI", "Papa Bento dezesseis"),
        ("rainha Isabel II", "rainha Isabel segunda"),
        ("D. Pedro II", "D. Pedro segundo"),
        ("rei D. João VI", "rei D. João sexto"),
        ("eu vi a vitamina C", "eu vi a vitamina C"),
        ("Eu vi.", "Eu vi."),
        ("capítulo IIII", "capítulo IIII"),
        ("capítulo IC", "capítulo IC"),
        // telefone, CPF, CEP, anos
        (
            "ligue 98765-4321",
            "ligue nove oito sete seis cinco quatro três dois um",
        ),
        (
            "de 1939-1945",
            "de mil novecentos e trinta e nove-mil novecentos e quarenta e cinco",
        ),
        ("CEP 01310-100.", "CEP zero um três um zero um zero zero."),
        // abreviações e fim de frase
        (
            "Comprei pão etc. Depois saí.",
            "Comprei pão et cetera. Depois saí.",
        ),
        ("pão, leite etc., e café", "pão, leite et cetera, e café"),
        ("Fim etc.", "Fim et cetera."),
        ("Acesse https://x.com. Depois", "Acesse link. Depois"),
        ("Veja (www.x.com).", "Veja (link)."),
        ("pág. 5", "página cinco"),
        // vírgula depois de mil e pontuação do autor
        ("Eram mil, talvez mais.", "Eram mil, talvez mais."),
        ("Eram 1000, talvez mais.", "Eram mil, talvez mais."),
        // número colado a letras
        ("3D", "três D"),
        ("4G", "quatro G"),
        ("MP3", "MP3"),
        ("007", "zero zero sete"),
        // quebras de linha não somem
        ("Título\nTexto aqui.", "Título\nTexto aqui."),
        ("a  \n\n  b", "a\nb"),
        // texto que NÃO muda
        ("Vitamina C e plano B.", "Vitamina C e plano B."),
        ("Ele vive em Mil Pedras.", "Ele vive em Mil Pedras."),
        ("família, casa", "família, casa"),
        ("→ ← «aspas» — travessão", "→ ← «aspas» — travessão"),
    ];

    #[test]
    fn casos_adversariais() {
        let mut falhas = Vec::new();
        for (entrada, esperado) in CASOS {
            let obtido = normalizar(entrada);
            if obtido != *esperado {
                falhas.push(format!("{entrada:?}: {obtido:?} != {esperado:?}"));
            }
        }
        assert!(falhas.is_empty(), "{}", falhas.join("\n"));
    }

    /// Gerador determinístico (xorshift), sem dependência nova.
    fn proximo(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    const PEDACOS: &[&str] = &[
        "casa",
        "Dr.",
        "R$",
        "1.250",
        "3,5",
        "%",
        "15h30",
        " ",
        "  ",
        "\n",
        ".",
        "...",
        "!",
        "?",
        ",",
        "ação",
        "é",
        "XIV",
        "século",
        "-",
        "/",
        ":",
        "º",
        "ª",
        "(11)",
        "98765-4321",
        "🎉",
        "\u{301}",
        "mil",
        "etc.",
        "https://a.b",
        "a@b.co",
        "0",
        "999999999999999",
        "Sr.",
        "\t",
        "supercalifragilístico",
    ];

    fn texto_aleatorio(s: &mut u64) -> String {
        let n = (proximo(s) % 40) as usize;
        (0..n)
            .map(|_| PEDACOS[(proximo(s) % PEDACOS.len() as u64) as usize])
            .collect()
    }

    #[test]
    fn milhares_de_entradas_sem_panico_e_sem_perda() {
        let mut s = 0x9e37_79b9_7f4a_7c15u64;
        for _ in 0..5_000 {
            let t = texto_aleatorio(&mut s);
            let _ = normalizar(&t);
            let max = (proximo(&mut s) % 30) as usize;
            let partes = frases(&t, max);
            // nada perdido, nada duplicado: só os espaços nas bordas mudam
            let sem_espaco = |x: &str| x.chars().filter(|c| !c.is_whitespace()).collect::<String>();
            assert_eq!(
                sem_espaco(&partes.concat()),
                sem_espaco(&t),
                "{t:?} max {max}"
            );
            for p in &partes {
                assert!(!p.trim().is_empty(), "{t:?}");
                assert!(
                    p.chars().count() <= max.max(1) || !p.contains(char::is_whitespace),
                    "{p:?} > {max} em {t:?}"
                );
            }
        }
    }

    #[test]
    fn palavras_sem_numero_sobrevivem_a_normalizacao() {
        let mut s = 42u64;
        const PALAVRAS: &[&str] = &[
            "casa", "eu", "vi", "mil", "Mil", "ação", "Brasil", "di", "mix", "livro", "vez", "dia",
            "C", "D", "M", "pão", "café", "Maria",
        ];
        for _ in 0..2_000 {
            let n = 1 + (proximo(&mut s) % 12) as usize;
            let ws: Vec<&str> = (0..n)
                .map(|_| PALAVRAS[(proximo(&mut s) % PALAVRAS.len() as u64) as usize])
                .collect();
            let t = ws.join(" ");
            assert_eq!(normalizar(&t), t);
        }
    }

    #[test]
    fn frases_palavra_maior_que_o_limite_fica_inteira() {
        assert_eq!(frases("ab abcdefghij cd", 4), ["ab", "abcdefghij", "cd"]);
        assert_eq!(frases("e\u{301}e\u{301}", 1), ["e\u{301}e\u{301}"]);
    }

    #[test]
    fn frases_nao_corta_em_sr_nem_em_numero() {
        assert_eq!(
            frases("O Sr. Silva pagou R$ 3.50. Depois foi.", 30),
            ["O Sr. Silva pagou R$ 3.50.", "Depois foi."]
        );
        assert_eq!(
            frases("Ele chegou. Ela saiu! Fim?", 11),
            ["Ele chegou.", "Ela saiu!", "Fim?"]
        );
    }

    #[test]
    fn frases_max_zero_nao_trava() {
        assert_eq!(frases("ab cd", 0), ["ab", "cd"]);
    }
}
