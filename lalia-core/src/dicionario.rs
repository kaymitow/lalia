//! Dicionário de mão dupla: ditado (ouvir -> escrever) e leitura (escrever -> falar).
//! Troca palavra inteira, sem diferenciar caixa, expressão mais longa primeiro, em uma passada.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeSet, HashMap};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entrada {
    pub escrever: String,
    #[serde(default)]
    pub ouvir: Vec<String>,
    #[serde(default)]
    pub falar: Option<String>,
}

/// Ditado: cada item de `ouvir` vira `escrever`.
pub fn aplicar_escrita(texto: &str, d: &[Entrada]) -> String {
    let pares = d.iter().flat_map(|e| {
        e.ouvir
            .iter()
            .map(move |o| (o.as_str(), e.escrever.as_str()))
    });
    trocar(texto, pares)
}

/// Leitura: cada `escrever` vira `falar`. Entradas sem `falar` ficam como estão.
pub fn aplicar_fala(texto: &str, d: &[Entrada]) -> String {
    let pares = d
        .iter()
        .filter_map(|e| e.falar.as_deref().map(|f| (e.escrever.as_str(), f)));
    trocar(texto, pares)
}

/// `termo` aparece em `texto` como palavra inteira?
pub(crate) fn contem(texto: &str, termo: &str) -> bool {
    trocar(texto, std::iter::once((termo, "\0"))) != texto
}

/// Uma passada sobre o texto original: o que sai de uma troca nunca é trocado de novo.
/// Destino em branco é ignorado: uma entrada pela metade não pode apagar a fala.
fn trocar<'a>(texto: &str, pares: impl Iterator<Item = (&'a str, &'a str)>) -> String {
    let mut regras: HashMap<Vec<char>, &str> = HashMap::new();
    for (de, para) in pares.filter(|(_, para)| !para.trim().is_empty()) {
        let de: Vec<char> = dobra(de.trim()).into_iter().map(|(_, c)| c).collect();
        if de.iter().any(|&c| letra(c)) {
            regras.entry(de).or_insert(para); // empate: vale a primeira da lista
        }
    }
    let tamanhos: BTreeSet<usize> = regras.keys().map(Vec::len).collect();
    let (pos, cs): (Vec<usize>, Vec<char>) = dobra(texto).into_iter().unzip();
    let byte = |i: usize| pos.get(i).copied().unwrap_or(texto.len());

    let mut saida = String::with_capacity(texto.len());
    let mut i = 0;
    while i < cs.len() {
        let achou = if comeca(&cs, i) {
            tamanhos.iter().rev().find_map(|&n| {
                let para = regras.get(cs.get(i..i + n)?)?;
                termina(&cs, i + n).then_some((n, *para))
            })
        } else {
            None
        };
        let n = achou.map_or(1, |(n, _)| n);
        saida.push_str(achou.map_or(&texto[byte(i)..byte(i + 1)], |(_, para)| para));
        i += n;
    }
    saida
}

/// Cada char em minúscula, com seu índice em bytes. Espaços seguidos viram um só; com quebra
/// de linha no meio viram '\n', que nenhuma expressão atravessa.
fn dobra(s: &str) -> Vec<(usize, char)> {
    let mut out: Vec<(usize, char)> = Vec::with_capacity(s.len());
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            let c = if c == '\n' { c } else { ' ' };
            match out.last_mut() {
                Some((_, a)) if a.is_whitespace() => {
                    if c == '\n' {
                        *a = c;
                    }
                }
                _ => out.push((i, c)),
            }
        } else {
            let mut m = c.to_lowercase();
            out.push((
                i,
                if m.len() == 1 {
                    m.next().unwrap_or(c)
                } else {
                    c
                },
            ));
        }
    }
    out
}

fn letra(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || ('\u{300}'..='\u{36f}').contains(&c)
}

/// Sinal entre `a` e `b` que faz deles uma palavra só: "guarda-chuva", "d'água", "site.com", "1,5".
fn cola(a: Option<&char>, sinal: char, b: Option<&char>) -> bool {
    let (Some(&a), Some(&b)) = (a, b) else {
        return false;
    };
    match sinal {
        '-' | '\'' | '’' | '.' | '@' => letra(a) && letra(b),
        ',' | ':' | '/' => a.is_ascii_digit() && b.is_ascii_digit(),
        _ => false,
    }
}

fn comeca(cs: &[char], i: usize) -> bool {
    let Some(p) = i.checked_sub(1) else {
        return true;
    };
    let antes = p.checked_sub(1).and_then(|k| cs.get(k));
    !letra(cs[p]) && !cola(antes, cs[p], cs.get(i))
}

fn termina(cs: &[char], j: usize) -> bool {
    let Some(&n) = cs.get(j) else {
        return true;
    };
    let fim = cs[j - 1];
    // "c" não é "c++" nem "c#"
    !(letra(n) || matches!(n, '+' | '#') && (letra(fim) || fim == n))
        && !cola(Some(&fim), n, cs.get(j + 1))
}

/// Trecho que a correção trocou (palavra ou expressão curta) e que pode virar entrada do dicionário.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sugestao {
    /// O que o ditado escreveu (vira `ouvir`).
    pub ouvir: String,
    /// O que o usuário deixou (vira `escrever`).
    pub escrever: String,
}

/// Palavras comuns do português: trocar uma delas não sugere termo.
const COMUNS: &[&str] = &[
    "a", "o", "e", "é", "de", "do", "da", "dos", "das", "em", "no", "na", "nos", "nas", "um",
    "uma", "uns", "umas", "que", "se", "por", "para", "pra", "com", "sem", "não", "nao", "eu",
    "ele", "ela", "eles", "elas", "mas", "ou", "como", "mais", "menos", "foi", "ser", "ter", "tem",
    "está", "isso", "isto", "esse", "essa", "este", "esta", "ao", "à", "pelo", "pela", "meu",
    "minha", "seu", "sua", "muito", "bem", "já", "também", "só", "quando", "onde", "então", "aí",
    "vai", "vou", "ir",
];

/// Acima disso (palavras de um texto vezes palavras do outro) a comparação não roda.
const LIMITE_CELULAS: usize = 1_000_000;
/// Um trecho trocado com mais palavras que isso não é termo.
const MAX_PALAVRAS_TRECHO: usize = 3;

/// Palavra sem pontuação das pontas e em minúsculas, para comparar.
fn chave(palavra: &str) -> String {
    palavra
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase()
}

/// O trecho tem cara de nome ou termo: maiúscula, dígito ou alguma palavra fora das comuns.
fn parece_termo(trecho: &str) -> bool {
    let palavras: Vec<String> = trecho
        .split_whitespace()
        .map(chave)
        .filter(|p| !p.is_empty())
        .collect();
    let digito = trecho.chars().any(|c| c.is_ascii_digit());
    let maiuscula = trecho
        .split_whitespace()
        .any(|p| p.chars().next().is_some_and(char::is_uppercase));
    let incomum = palavras.iter().any(|p| !COMUNS.contains(&p.as_str()));
    !palavras.is_empty() && (digito || maiuscula || incomum)
}

/// Diff de palavras entre o ditado e a correção: cada trecho trocado (curto) que parece termo.
/// Só troca conta: palavra inserida ou apagada não vira sugestão. Sem repetidas.
pub fn sugerir_termos(original: &str, corrigido: &str) -> Vec<Sugestao> {
    let a: Vec<&str> = original.split_whitespace().collect();
    let b: Vec<&str> = corrigido.split_whitespace().collect();
    let ka: Vec<String> = a.iter().map(|p| chave(p)).collect();
    let kb: Vec<String> = b.iter().map(|p| chave(p)).collect();
    // Só o miolo que mudou entra no diff: uma palavra corrigida num texto longo continua barata.
    let pre = ka.iter().zip(&kb).take_while(|(x, y)| x == y).count();
    let suf = ka[pre..]
        .iter()
        .rev()
        .zip(kb[pre..].iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[pre..a.len() - suf], &b[pre..b.len() - suf]);
    let (ka, kb) = (&ka[pre..ka.len() - suf], &kb[pre..kb.len() - suf]);
    let (n, m) = (a.len(), b.len());
    // Só inserção ou só remoção nunca vira sugestão; e um lado vazio não pede tabela nenhuma.
    if n == 0 || m == 0 || n.saturating_mul(m) > LIMITE_CELULAS {
        return Vec::new();
    }
    // lcs[i][j]: tamanho da maior sequência comum a partir de a[i] e b[j].
    let mut lcs = vec![vec![0usize; m + 1]; n + 1];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i][j] = if ka[i] == kb[j] {
                lcs[i + 1][j + 1] + 1
            } else {
                lcs[i + 1][j].max(lcs[i][j + 1])
            };
        }
    }

    // Caminha pelo diff e junta cada bloco apagado/inserido entre dois trechos iguais.
    let mut blocos: Vec<(Vec<&str>, Vec<&str>)> = Vec::new();
    let (mut ra, mut rb): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && ka[i] == kb[j] {
            if !ra.is_empty() || !rb.is_empty() {
                blocos.push((std::mem::take(&mut ra), std::mem::take(&mut rb)));
            }
            i += 1;
            j += 1;
        } else if i < n && (j >= m || lcs[i + 1][j] > lcs[i][j + 1]) {
            ra.push(a[i]);
            i += 1;
        } else {
            rb.push(b[j]);
            j += 1;
        }
    }
    if !ra.is_empty() || !rb.is_empty() {
        blocos.push((ra, rb));
    }

    let mut saida: Vec<Sugestao> = Vec::new();
    for (de, para) in blocos {
        // Pontuação das pontas sai: "Marcos." vira "Marcos" no dicionário.
        let limpos = |v: &[&str]| -> Vec<String> {
            v.iter()
                .map(|p| p.trim_matches(|c: char| !c.is_alphanumeric()).to_string())
                .filter(|p| !p.is_empty())
                .collect()
        };
        let (de, para) = (limpos(&de), limpos(&para));
        if de.is_empty()
            || para.is_empty()
            || de.len() > MAX_PALAVRAS_TRECHO
            || para.len() > MAX_PALAVRAS_TRECHO
        {
            continue;
        }
        let ouvir = de.join(" ");
        let escrever = para.join(" ");
        // Só caixa mudou: não é termo novo. Trecho de uma letra (ex.: "3" -> "4") não vira regra global.
        if chave(&ouvir) == chave(&escrever)
            || chave(&ouvir).chars().count() < 2
            || !parece_termo(&escrever)
        {
            continue;
        }
        let repetida = saida
            .iter()
            .any(|s| s.ouvir.eq_ignore_ascii_case(&ouvir) && s.escrever == escrever);
        if !repetida {
            saida.push(Sugestao { ouvir, escrever });
        }
    }
    saida
}

#[cfg(test)]
mod testes_sugestoes {
    use super::*;

    fn s(o: &str, e: &str) -> Sugestao {
        Sugestao {
            ouvir: o.into(),
            escrever: e.into(),
        }
    }

    #[test]
    fn troca_de_nome_vira_sugestao() {
        assert_eq!(
            sugerir_termos("ontem falei com o Marcos.", "ontem falei com o Markus."),
            vec![s("Marcos", "Markus")]
        );
    }

    #[test]
    fn troca_de_comum_ou_sem_mudanca_nao_sugere() {
        assert!(sugerir_termos("eu vou ao mercado", "eu vou ao mercado").is_empty());
        assert!(sugerir_termos("eu vou ao mercado", "eu vai ao mercado").is_empty());
        assert!(sugerir_termos("markus foi", "Markus foi").is_empty());
    }

    #[test]
    fn insercao_ou_remocao_nao_sugere() {
        assert!(sugerir_termos("bom dia", "bom dia Markus").is_empty());
        assert!(sugerir_termos("bom dia Markus", "bom dia").is_empty());
    }

    #[test]
    fn digito_de_uma_letra_nao_vira_regra() {
        assert!(sugerir_termos("versão 3", "versão 4").is_empty());
    }

    #[test]
    fn trecho_longo_nao_vira_termo() {
        // Quatro palavras trocadas de uma vez: é frase, não termo.
        assert!(
            sugerir_termos("oi um dois três quatro fim", "oi Alfa Beta Gama Delta fim").is_empty()
        );
    }

    #[test]
    fn acentos_e_repetidas() {
        assert_eq!(
            sugerir_termos("Iraí e Iraí", "Irajá e Irajá"),
            vec![s("Iraí", "Irajá")]
        );
        assert!(sugerir_termos("", "").is_empty());
        assert!(sugerir_termos("ação", "").is_empty());
    }

    #[test]
    fn nome_trocado_no_meio_de_texto_longo_ainda_sugere() {
        let miolo = "palavra ".repeat(1500);
        let original = format!("{miolo}Marcos fim");
        let corrigido = format!("{miolo}Markus fim");
        assert_eq!(
            sugerir_termos(&original, &corrigido),
            vec![s("Marcos", "Markus")]
        );
    }

    #[test]
    fn texto_grande_nao_roda_a_comparacao() {
        // 5000 x 1000 palavras passa do limite: volta vazio sem custo quadrático.
        let grande = "palavra ".repeat(5000);
        let outro = "outra ".repeat(1000);
        assert!(sugerir_termos(&grande, &outro).is_empty());
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn e(escrever: &str, ouvir: &[&str]) -> Entrada {
        Entrada {
            escrever: escrever.to_string(),
            ouvir: ouvir.iter().map(|s| s.to_string()).collect(),
            falar: None,
        }
    }

    #[test]
    fn troca_palavra_inteira() {
        let d = [e("PIX", &["pix"])];
        assert_eq!(
            aplicar_escrita("vou pagar no pix hoje", &d),
            "vou pagar no PIX hoje"
        );
    }

    #[test]
    fn nao_troca_dentro_de_palavra() {
        let d = [e("PIX", &["pix"])];
        assert_eq!(
            aplicar_escrita("o pixel e o pixar", &d),
            "o pixel e o pixar"
        );
        assert_eq!(aplicar_escrita("dispix", &d), "dispix");
    }

    #[test]
    fn ignora_caixa_e_mantem_pontuacao() {
        let d = [e("PIX", &["pix"])];
        assert_eq!(aplicar_escrita("Pix. PIX, pIx!", &d), "PIX. PIX, PIX!");
    }

    #[test]
    fn expressao_mais_longa_primeiro() {
        let d = [e("!", &["ponto final"]), e(".", &["ponto"])];
        assert_eq!(aplicar_escrita("fim ponto final", &d), "fim !");
        assert_eq!(aplicar_escrita("fim ponto", &d), "fim .");
    }

    #[test]
    fn espacos_extras_entre_palavras_da_expressao() {
        let d = [e("!", &["ponto final"])];
        assert_eq!(aplicar_escrita("fim ponto  final", &d), "fim !");
    }

    #[test]
    fn uma_so_passada() {
        let d = [e("b", &["a"]), e("c", &["b"])];
        assert_eq!(aplicar_escrita("a b", &d), "b c");
    }

    #[test]
    fn unicode_com_acento() {
        let d = [e("São Paulo", &["são paulo"])];
        assert_eq!(aplicar_escrita("vou a são paulo", &d), "vou a São Paulo");
        assert_eq!(aplicar_escrita("são paulinho", &d), "são paulinho");
        assert_eq!(aplicar_escrita("SÃO PAULO", &d), "São Paulo");
    }

    #[test]
    fn dicionario_vazio_ou_texto_vazio() {
        assert_eq!(aplicar_escrita("oi tudo bem", &[]), "oi tudo bem");
        assert_eq!(aplicar_escrita("", &[e("x", &["y"])]), "");
    }

    #[test]
    fn leitura_usa_falar() {
        let d = [Entrada {
            escrever: "PIX".into(),
            ouvir: vec![],
            falar: Some("pi-xis".into()),
        }];
        assert_eq!(aplicar_fala("Pague no PIX.", &d), "Pague no pi-xis.");
        assert_eq!(aplicar_fala("pixel", &d), "pixel");
    }

    #[test]
    fn leitura_sem_falar_nao_muda() {
        let d = [e("PIX", &["pix"])];
        assert_eq!(aplicar_fala("Pague no PIX", &d), "Pague no PIX");
    }

    #[test]
    fn ouvir_vazio_nao_troca_nada() {
        let d = [e("X", &[])];
        assert_eq!(aplicar_escrita("qualquer coisa", &d), "qualquer coisa");
    }

    #[test]
    fn troca_todas_as_ocorrencias() {
        let d = [e("PIX", &["pix"])];
        assert_eq!(aplicar_escrita("pix, pix e pix", &d), "PIX, PIX e PIX");
    }

    #[test]
    fn expressao_nao_casa_com_prefixo_de_palavra() {
        let d = [e("!", &["ponto final"])];
        assert_eq!(aplicar_escrita("ponto finalizado", &d), "ponto finalizado");
    }

    #[test]
    fn nao_panica_com_texto_hostil() {
        // "🙂" não tem palavra: a entrada é ignorada, sem pânico
        let d = [e("X", &["ação", "🙂"])];
        assert_eq!(aplicar_escrita("ação 🙂 çãõ\u{301}", &d), "X 🙂 çãõ\u{301}");
    }
}

#[cfg(test)]
mod auditoria {
    use super::*;
    fn e(ouvir: &str, escrever: &str) -> Entrada {
        Entrada {
            escrever: escrever.into(),
            ouvir: vec![ouvir.into()],
            falar: Some(ouvir.into()),
        }
    }

    #[test]
    fn casos_adversariais() {
        let mut erros = vec![];
        for (ouvir, escrever, texto, quero) in [
            ("ana", "Anna", "banana Ana ananás", "banana Anna ananás"),
            ("chuva", "X", "guarda-chuva e chuva", "guarda-chuva e X"),
            ("água", "X", "copo d'água, d’água", "copo d'água, d’água"),
            ("cafe", "X", "cafe\u{301} cafe", "cafe\u{301} X"),
            (
                "lalia",
                "Lalia",
                "ana@lalia.com lalia.com.br lalia.",
                "ana@lalia.com lalia.com.br Lalia.",
            ),
            ("c++", "C++", "c++, c e C++x", "C++, c e C++x"),
            ("c", "X", "c++ c# c", "c++ c# X"),
            ("dr.", "doutor", "Dr. Silva e dr", "doutor Silva e dr"),
            (".net", ".NET", "o .net e asp.net", "o .NET e asp.net"),
            ("r$", "reais", "R$ 5", "reais 5"),
            ("preço", "$1 ${0} $$", "o PREÇO.", "o $1 ${0} $$."),
            ("ação", "Ação", "AÇÃO reação", "Ação reação"),
            (
                "guarda chuva",
                "X",
                "guarda  chuva, guarda\nchuva, guarda, chuva",
                "X, guarda\nchuva, guarda, chuva",
            ),
            ("", "X", "a  b", "a  b"),
            (" ", "X", "a  b", "a  b"),
            (" oi ", "olá", "oi oi", "olá olá"),
            ("...", "X", "oi...", "oi..."),
            ("oi", "", "oi gente", "oi gente"),
            (
                "oi",
                "Oi",
                "(oi) \"oi\" oi/tchau oi👍🏽oi",
                "(Oi) \"Oi\" Oi/tchau Oi👍🏽Oi",
            ),
            ("e-mail", "email", "E-mail e-mails", "email e-mails"),
            ("1", "um", "1 11 1,5 1.000 1º", "um 11 1,5 1.000 1º"),
        ] {
            let r = aplicar_escrita(texto, &[e(ouvir, escrever)]);
            if r != quero {
                erros.push(format!("{ouvir:?} em {texto:?}: {r:?} != {quero:?}"));
            }
        }
        // mão inversa
        for (escrever, falar, texto, quero) in [
            ("Dr.", "doutor", "Dr. Silva", "doutor Silva"),
            ("SQL", "", "SQL", "SQL"),
            ("SQL", "éssi quê éle", "sql MySQL", "éssi quê éle MySQL"),
        ] {
            let r = aplicar_fala(texto, &[e(falar, escrever)]);
            if r != quero {
                erros.push(format!("fala {texto:?}: {r:?} != {quero:?}"));
            }
        }
        assert!(erros.is_empty(), "{}", erros.join("\n"));
    }

    #[test]
    fn uma_passada_e_mais_longa() {
        let d = [
            e("a", "b"),
            e("b", "c"),
            e("nova york", "NY"),
            e("nova", "N"),
        ];
        assert_eq!(aplicar_escrita("a b nova york nova", &d), "b c NY N");
    }

    #[test]
    fn gerados() {
        let p = [
            "a",
            "A",
            " ",
            "é",
            "e\u{301}",
            "👍🏽",
            "-",
            "'",
            ".",
            "$1",
            "\n",
            "İ",
            "ß",
            "ana",
            "ção",
            "\u{200d}",
            "1",
            ",",
            "nova york",
            "ǆ",
            "\0",
        ];
        let d = [
            e("ana", "Anna"),
            e("e\u{301}", "$1"),
            e("İ", "i"),
            e("nova york", "NY"),
            e("-", "a"),
        ];
        let mut s = 7u64;
        for i in 0..5000 {
            let mut t = String::new();
            for _ in 0..i % 40 {
                s = s
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                t += p[(s >> 33) as usize % p.len()];
            }
            let r = aplicar_escrita(&t, &d);
            aplicar_fala(&t, &d);
            assert_eq!(aplicar_escrita(&t, &[]), t);
            // sem letra de gatilho nada muda
            if !t.chars().any(char::is_alphanumeric) {
                assert_eq!(r, t);
            }
            // dígitos e quebras não são gatilho: sobrevivem todos
            for c in ['\n', '1', ',', '👍'] {
                assert!(
                    r.matches(c).count() >= t.matches(c).count(),
                    "{t:?} -> {r:?}"
                );
            }
        }
    }

    #[test]
    fn cem_mil_caracteres() {
        let t0 = std::time::Instant::now();
        let d: Vec<_> = (0..500).map(|i| e(&format!("a a a {i}"), "X")).collect();
        for t in [
            "a ".repeat(50_000),
            "a".repeat(100_000),
            " ".repeat(100_000),
            "a-".repeat(50_000),
            "é".repeat(100_000),
        ] {
            assert_eq!(aplicar_escrita(&t, &d), t);
        }
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
    }
}
