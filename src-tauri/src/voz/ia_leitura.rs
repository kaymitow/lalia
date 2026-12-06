// resumo antes de ler. Opcional: sem IA configurada, ou se a IA falhar, a leitura segue normal.
use crate::ditado::DitadoConfig;
use std::time::Duration;

/// Acima disto (em caracteres) o texto ganha um resumo antes da leitura.
pub const LIMITE_RESUMO: usize = 1500;
const PRAZO: Duration = Duration::from_secs(20);
/// Quanto do texto vai para a IA: capítulo inteiro passaria do que um modelo local aguenta.
const MAX_ENTRADA: usize = 12_000;
/// Resumo maior que isto não é resumo.
const MAX_RESUMO: usize = 1_200;

pub fn precisa_resumo(texto: &str) -> bool {
    texto.chars().count() > LIMITE_RESUMO
}

/// Corta em fronteira de caractere (nunca no meio de um acento).
fn cortar(texto: &str, max: usize) -> &str {
    match texto.char_indices().nth(max) {
        Some((i, _)) => &texto[..i],
        None => texto,
    }
}

/// (sistema, usuário) do pedido de resumo.
pub fn prompt_resumo(texto: &str) -> (String, String) {
    let sistema = "Você resume textos para serem ouvidos em voz alta. Responda só com o resumo, \
        em 3 ou 4 frases, na mesma língua do texto. Sem título, sem listas e sem markdown."
        .to_string();
    let usuario = format!("Texto:\n{}", cortar(texto, MAX_ENTRADA));
    (sistema, usuario)
}

const PREFIXOS: [&str; 5] = [
    "resumo do capítulo:",
    "resumo do texto:",
    "resumo:",
    "chapter summary:",
    "summary:",
];

/// Limpa a resposta da IA. `None` se sobrou vazio, grande demais ou maior que o texto original.
pub fn limpar_resumo(resposta: &str, original: &str) -> Option<String> {
    let mut s = resposta.trim();
    if let Some(r) = s.strip_prefix("```") {
        // Cerca de código: tira a linha da linguagem (```text) e a cerca de fechamento.
        let r = match r.find('\n') {
            Some(nl) => &r[nl + 1..],
            None => r,
        };
        s = r.trim().strip_suffix("```").unwrap_or(r).trim();
    }
    for p in PREFIXOS {
        // `get` devolve None fora de fronteira de caractere, sem pânico.
        if s.get(..p.len()).is_some_and(|h| h.eq_ignore_ascii_case(p)) {
            s = &s[p.len()..];
            break;
        }
    }
    let limpo: String = s
        .chars()
        .filter(|c| !matches!(c, '*' | '#' | '`' | '_'))
        .collect();
    let limpo = limpo.split_whitespace().collect::<Vec<_>>().join(" ");
    let n = limpo.chars().count();
    if n == 0 || n > MAX_RESUMO || n >= original.chars().count() {
        return None;
    }
    Some(limpo)
}

/// Pede o resumo à IA; `None` em qualquer falha (sem IA, erro, demora).
pub async fn resumir(cfg: &DitadoConfig, texto: &str) -> Option<String> {
    let (sistema, usuario) = prompt_resumo(texto);
    let resposta = tokio::time::timeout(PRAZO, crate::ditado::ia::pedir(cfg, &sistema, &usuario))
        .await
        .ok()?
        .ok()?;
    limpar_resumo(&resposta, texto)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn limite_conta_caracteres_e_nao_bytes() {
        assert!(!precisa_resumo(&"é".repeat(LIMITE_RESUMO)));
        assert!(precisa_resumo(&"é".repeat(LIMITE_RESUMO + 1)));
        assert!(!precisa_resumo("curto"));
    }

    #[test]
    fn prompt_corta_em_fronteira_de_caractere() {
        let longo = "ção".repeat(10_000);
        let (sistema, usuario) = prompt_resumo(&longo);
        assert!(sistema.contains("3 ou 4 frases"));
        assert_eq!(usuario.chars().count(), "Texto:\n".len() + MAX_ENTRADA);
    }

    #[test]
    fn limpa_cerca_prefixo_e_markdown() {
        let bruto =
            "```text\nResumo: **O** herói volta para casa.   Ele encontra # a família.\n```";
        let original = "x".repeat(2000);
        assert_eq!(
            limpar_resumo(bruto, &original).as_deref(),
            Some("O herói volta para casa. Ele encontra a família.")
        );
    }

    #[test]
    fn prefixo_com_acento_nao_quebra() {
        let original = "a".repeat(2000);
        assert_eq!(
            limpar_resumo("Resumo do capítulo: Ação e pausa.", &original).as_deref(),
            Some("Ação e pausa.")
        );
        assert_eq!(
            limpar_resumo("ação", &"a".repeat(2000)).as_deref(),
            Some("ação")
        );
    }

    #[test]
    fn vazio_ou_maior_que_o_original_e_descartado() {
        assert_eq!(limpar_resumo("   ", "texto longo"), None);
        assert_eq!(limpar_resumo("```\n```", "texto longo"), None);
        assert_eq!(
            limpar_resumo("um resumo mais longo que o texto", "curto"),
            None
        );
        assert_eq!(
            limpar_resumo(&"a".repeat(MAX_RESUMO + 1), &"b".repeat(5000)),
            None
        );
    }
}
