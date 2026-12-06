//! "Ei Lia": a fala começa chamando a Lia? Puro: recebe o texto transcrito.
//!
//! O modelo escreve a chamada de vários jeitos ("Ei, Lia", "Eli.", "Eilíia", "Oilyä", "Hey
//! Leah"), então valem três formas, sempre no começo da fala: uma chamada seguida do nome, as
//! duas coladas numa palavra só, ou só o nome ("Lia.", "Lia, que horas são?"). "e lia o jornal", "a Lia saiu" e "Leia o livro" não chamam.
use regex::Regex;
use std::sync::OnceLock;

/// Primeira palavra da forma separada. "e" fica de fora: "e lia o jornal" não chama ninguém.
const CHAMADAS: [&str; 7] = ["ei", "oi", "hey", "hi", "ok", "okay", "hei"];
/// Segunda palavra da forma separada. "leia" fica de fora: é o verbo ("Ei, leia isso").
const NOMES: [&str; 5] = ["lia", "leah", "lea", "lya", "liah"];

// "Lia" sozinho também chama. O modelo escreve "Lia.", "Leah." e às vezes "Leo.".
/// O nome dito sozinho (a fala é só ele) chama a Lia. "leia" e "leo" só valem assim.
const SOZINHOS: [&str; 7] = ["lia", "leah", "lea", "lya", "liah", "leia", "leo"];
/// Depois de "Lia" no começo, sem vírgula: a fala é um pedido se a palavra seguinte é uma destas
/// ("Lia que horas são", "Lia abre o bloco de notas"). "Lia saiu cedo" e "Lia é minha prima" não.
const PEDIDOS: &[&str] = &[
    // pt: perguntas
    "que", "qual", "quais", "quanto", "quanta", "quantos", "quantas", "quem", "como", "onde",
    "quando", "porque", "cade", "voce", // pt: pedidos
    "abre", "abra", "fecha", "feche", "toca", "toque", "coloca", "coloque", "poe", "liga", "ligue",
    "desliga", "desligue", "pausa", "pare", "continua", "aumenta", "diminui", "abaixa", "pesquisa",
    "pesquise", "procura", "procure", "escreve", "escreva", "le", "leia", "me", "faz", "faca",
    "manda", "mande", "cria", "crie", "anota", "anote", "lembra", "lembre", "traduz", "traduza",
    "resume", "resuma", "explica", "explique", "bom", "boa", "oi", "ola", "preciso", "quero",
    // en
    "what", "whats", "how", "who", "when", "where", "why", "can", "could", "would", "please",
    "open", "play", "close", "stop", "pause", "turn", "search", "read", "write", "tell", "set",
    "remind", "hi", "hello",
];

/// Palavras (letras, acentos combinantes e números), com a posição no texto original.
fn palavras(texto: &str) -> impl Iterator<Item = regex::Match<'_>> {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"[\p{L}\p{M}\p{N}]+").expect("regex fixa"))
        .find_iter(texto)
}

/// A chamada e o nome numa palavra só ("eli", "elia", "eiliia", "oilya"). Não pega "eleia",
/// "elias" nem "ela". "Eli" sozinho também é nome de gente: chama a Lia mesmo assim.
fn colada(palavra: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^(e|ei|ey|oi|oy)l(i|y|ii)a?h?$").expect("regex fixa"))
        .is_match(palavra)
}

/// Se a fala começa chamando a Lia, devolve o resto dela (sem a pontuação das pontas, mas com
/// "?" e "!" do fim), vazio quando só houve a chamada. `None` quando a fala não é uma chamada.
pub fn detectar(texto: &str) -> Option<&str> {
    let mut ditas = palavras(texto);
    let primeira = ditas.next()?;
    let p = crate::trava::minusculo_sem_acento(primeira.as_str());
    let fim = if colada(&p) {
        primeira.end()
    } else if CHAMADAS.contains(&p.as_str()) {
        let segunda = ditas.next()?;
        let s = crate::trava::minusculo_sem_acento(segunda.as_str());
        // "Ei, Léia!" vale quando a fala acaba ali ou tem pontuação: "Ei, leia isso" não.
        let leia_no_fim = s == "leia"
            && texto[segunda.end()..]
                .trim_start()
                .chars()
                .next()
                .is_none_or(|c| ",!?:;.".contains(c));
        if !NOMES.contains(&s.as_str()) && !leia_no_fim {
            return None;
        }
        segunda.end()
    } else if SOZINHOS.contains(&p.as_str()) {
        // "Lia." sozinho, "Lia, ..." com pontuação logo depois, ou "Lia <pedido>".
        let depois = texto[primeira.end()..].trim_start();
        let pontuado = depois.starts_with([',', '!', '?', ':', ';']);
        let seguinte = palavras(depois)
            .next()
            .map(|w| crate::trava::minusculo_sem_acento(w.as_str()));
        let nome = NOMES.contains(&p.as_str());
        match seguinte {
            None => primeira.end(),
            Some(_) if nome && pontuado => primeira.end(),
            Some(w) if nome && PEDIDOS.contains(&w.as_str()) => primeira.end(),
            Some(_) => return None,
        }
    } else {
        return None;
    };
    Some(
        texto[fim..]
            .trim_start_matches(|c: char| !c.is_alphanumeric())
            .trim_end_matches(|c: char| c == '.' || c == '…' || c.is_whitespace()),
    )
}

#[cfg(test)]
mod tests {
    use super::detectar;

    #[test]
    fn chama_e_devolve_o_resto() {
        // Pares do pedido e do que o modelo escreveu ouvindo vozes sintéticas.
        let casos = [
            ("ei lia", ""),
            ("oi lia", ""),
            ("hey lia", ""),
            ("ok lia", ""),
            ("hi lia", ""),
            ("Ei, Lia!", ""),
            ("Hey Lia.", ""),
            ("Eli.", ""),
            ("Eliá.", ""),
            ("Ei, Lia, que horas são?", "que horas são?"),
            ("Eilíia, que horas são?", "que horas são?"),
            ("Oilyä.", ""),
            ("Oi Lia, abre o bloco de notas.", "abre o bloco de notas"),
            ("Eliá toca uma música.", "toca uma música"),
            ("Hey Leah.", ""),
            ("Hey, Leah.", ""),
            ("Hey Leah, what time is it?", "what time is it?"),
            ("Hi Leah.", ""),
            ("Okay, Leah.", ""),
            ("EI LIA, ABRE O NAVEGADOR", "ABRE O NAVEGADOR"),
            ("— Ei, Lia… tudo bem?", "tudo bem?"),
            ("Ei-Lia, oi.", "oi"),
            // "Lia" sozinho, como o modelo escreveu ouvindo vozes sintéticas.
            ("Lia.", ""),
            ("Leah.", ""),
            ("Leo.", ""),
            ("Lia?", ""),
            ("Lia!", ""),
            ("Lia, que horas são?", "que horas são?"),
            ("Lia que horas são.", "que horas são"),
            ("Lia abre o bloco de notas.", "abre o bloco de notas"),
            ("Leah, what time is it?", "what time is it?"),
            ("Leah what time is it", "what time is it"),
            ("Ei, Léia!", ""),
            ("Ei Leia, que horas são?", "que horas são?"),
        ];
        for (texto, resto) in casos {
            assert_eq!(detectar(texto), Some(resto), "{texto:?}");
        }
    }

    #[test]
    fn acentos_e_vizinhas_coladas() {
        for texto in [
            "Ei, Líá!",
            "Ei Li\u{301}a",
            "Oi, Léa.",
            "hei lya",
            "Eilia.",
            "Oilia",
            "Eylia!",
            "Elia",
            "Eliah",
            "Oylia",
        ] {
            assert_eq!(detectar(texto), Some(""), "{texto:?}");
        }
    }

    #[test]
    fn fala_comum_nao_chama() {
        for texto in [
            // do pedido
            "eu li a notícia",
            "a Lia saiu",
            "e lia o jornal todo dia",
            "ele ia sair",
            "falei com a Lia ontem",
            "Natália",
            // o que o modelo escreveu ouvindo falas comuns
            "Eleia o jornal todo dia.",
            "Ei, Luiza, vem cá.",
            "Ei, olha isso!",
            "Leia o livro.",
            "Aliás, saíu cedo.",
            "Falei com Ariá ontem.",
            "A Natalia chegou.",
            "Hey! Look at this.",
            "Eu li a notícia hoje de manhã",
            "Ele ia sair mais tarde",
            "Eu lia muito quando era criança",
            // vizinhas que não são a chamada
            "Elias chegou",
            "Ela saiu",
            "Ei, leia isso",
            "E Lia?",
            // "Lia" no começo de uma frase comum
            "Lia saiu cedo hoje.",
            "Lia muito quando era criança.",
            "Lia é minha prima.",
            "Leah is my friend.",
            "Leia o livro.",
            "Leo saiu.",
            "Leia, que horas são?",
            "Live.",
            "Ela saiu.",
            "Eu li o jornal.",
            "Olá, Lia",
            "Ei",
            "",
            "...",
            "?!",
        ] {
            assert_eq!(detectar(texto), None, "{texto:?}");
        }
    }

    #[test]
    fn texto_estranho_nao_quebra() {
        // Fronteiras de UTF-8 e lixo: nunca entra em pânico.
        for texto in ["ÿ", "🙂 Ei Lia", "Ei 🙂 Lia", "Eli\u{0}", "Ei\nLia\n\n"] {
            let _ = detectar(texto);
        }
        assert_eq!(detectar("Ei\nLia\n\n"), Some(""));
        assert_eq!(detectar("🙂 Ei Lia"), Some(""));
        assert_eq!(detectar("Ei 🙂 Lia"), Some(""));
    }
}
