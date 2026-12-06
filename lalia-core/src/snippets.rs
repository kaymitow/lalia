//! Snippets: um gatilho falado vira um texto inteiro, mas só quando a frase é o gatilho inteiro.

use crate::comandos::fecha_frase;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Snippet {
    pub gatilho: String,
    pub texto: String,
}

/// Expande frases que são exatamente um gatilho (sem diferenciar caixa nem a pontuação que o
/// transcritor põe no fim das palavras). O `texto` entra literal, inclusive `$`.
pub fn expandir(texto: &str, s: &[Snippet]) -> String {
    let mut gatilhos: HashMap<String, &str> = HashMap::new();
    let mut max = 0;
    for x in s {
        let chave: Vec<String> = x.gatilho.split_whitespace().map(limpa).collect();
        if chave.iter().any(|p| !p.is_empty()) {
            max = max.max(chave.len());
            gatilhos.entry(chave.join(" ")).or_insert(&x.texto);
        }
    }

    // Palavras com início e fim em bytes.
    let base = texto.as_ptr() as usize;
    let palavras: Vec<(usize, usize)> = texto
        .split_whitespace()
        .map(|p| {
            let i = p.as_ptr() as usize - base;
            (i, i + p.len())
        })
        .collect();
    let p = |k: usize| &texto[palavras[k].0..palavras[k].1];
    let quebra = |k: usize| texto[palavras[k].1..palavras[k + 1].0].contains('\n');
    // A frase acaba na palavra k?
    let acaba = |k: usize| k + 1 == palavras.len() || fecha_frase(p(k)) || quebra(k);

    let mut saida = String::with_capacity(texto.len());
    let mut copiado = 0;
    let mut i = 0;
    while i < palavras.len() {
        let mut achou = None;
        if i == 0 || acaba(i - 1) {
            let mut chave = String::new();
            for k in i..palavras.len().min(i + max) {
                if k > i {
                    chave.push(' ');
                }
                chave.push_str(&limpa(p(k)));
                if acaba(k) {
                    // o mais longo vence
                    achou = gatilhos.get(&chave).map(|t| (k, *t)).or(achou);
                }
                if k + 1 < palavras.len() && quebra(k) {
                    break;
                }
            }
        }
        if let Some((k, t)) = achou {
            saida.push_str(&texto[copiado..palavras[i].0]);
            saida.push_str(t);
            copiado = palavras[k].1;
            i = k;
        }
        i += 1;
    }
    saida.push_str(&texto[copiado..]);
    saida
}

/// Palavra comparável: minúscula e sem a pontuação do fim.
fn limpa(p: &str) -> String {
    p.trim_end_matches(['.', ',', ';', ':', '!', '?', '…'])
        .to_lowercase()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn s(gatilho: &str, texto: &str) -> Snippet {
        Snippet {
            gatilho: gatilho.into(),
            texto: texto.into(),
        }
    }

    #[test]
    fn expande_frase_inteira() {
        let d = [s("meu email", "ana@exemplo.com")];
        assert_eq!(expandir("meu email", &d), "ana@exemplo.com");
    }

    #[test]
    fn ignora_caixa_e_pontuacao_final() {
        let d = [s("meu email", "ana@exemplo.com")];
        assert_eq!(expandir("Meu email.", &d), "ana@exemplo.com");
        assert_eq!(expandir("MEU EMAIL!", &d), "ana@exemplo.com");
    }

    #[test]
    fn nao_expande_no_meio_de_frase() {
        let d = [s("meu email", "ana@exemplo.com")];
        assert_eq!(
            expandir("manda pro meu email aí", &d),
            "manda pro meu email aí"
        );
        assert_eq!(expandir("meu emailzinho", &d), "meu emailzinho");
    }

    #[test]
    fn expande_so_a_frase_que_bate() {
        let d = [s("meu email", "ana@exemplo.com")];
        assert_eq!(
            expandir("Oi. Meu email. Tchau", &d),
            "Oi. ana@exemplo.com Tchau"
        );
    }

    #[test]
    fn texto_inserido_e_literal() {
        let d = [s("preço", "R$ $1 e $& \\1")];
        assert_eq!(expandir("preço", &d), "R$ $1 e $& \\1");
    }

    #[test]
    fn expande_com_quebra_de_linha_preservada() {
        let d = [s("assinatura", "Ana")];
        assert_eq!(expandir("oi\nassinatura\ntchau", &d), "oi\nAna\ntchau");
    }

    #[test]
    fn primeiro_snippet_que_bate_vence() {
        let d = [s("oi", "um"), s("oi", "dois")];
        assert_eq!(expandir("Oi!", &d), "um");
    }

    #[test]
    fn gatilho_com_pontuacao_interna_bate() {
        let d = [s("e-mail", "ana@exemplo.com")];
        assert_eq!(expandir("E-mail.", &d), "ana@exemplo.com");
    }

    #[test]
    fn sem_snippets_ou_texto_vazio() {
        assert_eq!(expandir("nada aqui", &[]), "nada aqui");
        assert_eq!(expandir("", &[s("x", "y")]), "");
    }

    #[test]
    fn gatilho_vazio_nao_casa_nada() {
        let d = [s("  ", "y")];
        assert_eq!(expandir("oi.", &d), "oi.");
    }

    #[test]
    fn nao_panica_com_unicode() {
        let d = [s("café", "☕")];
        assert_eq!(expandir("CAFÉ 🙂. café", &d), "CAFÉ 🙂. ☕");
        assert_eq!(expandir("Café.", &d), "☕");
    }
}

#[cfg(test)]
mod auditoria {
    use super::*;
    fn s(g: &str, t: &str) -> Snippet {
        Snippet {
            gatilho: g.into(),
            texto: t.into(),
        }
    }

    #[test]
    fn casos_adversariais() {
        let mut erros = vec![];
        for (g, texto, quero) in [
            ("meu endereço", "Meu Endereço.", "RUA"),
            ("meu endereço", "MEU ENDEREÇO!?", "RUA"),
            ("meu endereço", " meu  endereço… ", " RUA "),
            ("Meu endereço.", "meu endereço", "RUA"),
            ("meu endereço", "Oi. Meu endereço. Tchau.", "Oi. RUA Tchau."),
            ("meu endereço", "Oi\nmeu endereço\nTchau", "Oi\nRUA\nTchau"),
            (
                "meu endereço",
                "Este é meu endereço.",
                "Este é meu endereço.",
            ),
            ("meu endereço", "Meu endereço mudou.", "Meu endereço mudou."),
            (
                "meu amor",
                "Olha, meu amor, não dá.",
                "Olha, meu amor, não dá.",
            ),
            ("meu amor", "Obrigado, meu amor.", "Obrigado, meu amor."),
            ("assinatura", "Assinatura: João", "Assinatura: João"),
            ("com", "site.com", "site.com"),
            ("5", "Custa 3.5", "Custa 3.5"),
            ("c", "c++", "c++"),
            ("", "Oi. .", "Oi. ."),
            ("...", "Oi...", "Oi..."),
            ("bom dia pessoal", "Bom dia, pessoal.", "RUA"),
            ("bom dia, pessoal", "Bom dia pessoal.", "RUA"),
            ("dr. silva", "Dr. Silva.", "RUA"),
            ("cafe", "cafe\u{301}.", "cafe\u{301}."),
            ("oi", "Oi. Oi. Oi.", "RUA RUA RUA"),
            ("silva", "Dr. Silva.", "Dr. Silva."),
            ("oi", "oi 👍🏽", "oi 👍🏽"),
        ] {
            let r = expandir(texto, &[s(g, "RUA")]);
            if r != quero {
                erros.push(format!("{g:?} em {texto:?}: {r:?} != {quero:?}"));
            }
        }
        assert!(erros.is_empty(), "{}", erros.join("\n"));
    }

    #[test]
    fn literal_mais_longo_e_sem_reexpandir() {
        let d = [
            s("oi", "tchau"),
            s("tchau", "$1 $$ ${x}\n\"a\""),
            s("oi. tudo", "LONGO"),
        ];
        assert_eq!(expandir("Oi. Tchau.", &d), "tchau $1 $$ ${x}\n\"a\"");
        assert_eq!(expandir("Oi. Tudo.", &d), "LONGO");
    }

    #[test]
    fn gerados() {
        let p = [
            "oi", "Oi.", " ", "\n", "é", "e\u{301}", "👍🏽", "...", "!", "$1", "İ", "\0", ", ",
        ];
        let d = [s("oi", "X$1"), s("é", "Y"), s("oi oi", "Z"), s("İ", "W")];
        let mut x = 7u64;
        for i in 0..5000 {
            let mut t = String::new();
            for _ in 0..i % 30 {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                t += p[(x >> 33) as usize % p.len()];
            }
            let r = expandir(&t, &d);
            assert_eq!(expandir(&t, &[]), t);
            assert_eq!(r.matches('\n').count(), t.matches('\n').count());
            assert_eq!(
                r.matches('👍').count(),
                t.matches('👍').count(),
                "{t:?} -> {r:?}"
            );
        }
    }

    #[test]
    fn cem_mil_caracteres() {
        let t0 = std::time::Instant::now();
        let d: Vec<_> = (0..500).map(|i| s(&format!("a. a. {i}"), "X")).collect();
        for t in [
            "a. ".repeat(33_000),
            "a ".repeat(50_000),
            ".".repeat(100_000),
            "\n".repeat(100_000),
        ] {
            assert_eq!(expandir(&t, &d), t);
        }
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
    }
}
