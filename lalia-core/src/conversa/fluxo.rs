//! Resposta da IA que chega aos pedaços: corta em frases para a voz começar antes de a IA terminar.

/// Abreviações que terminam em ponto sem fechar a frase (minúsculas, sem o ponto final).
const ABREVIACOES: &[&str] = &[
    "sr", "sra", "srta", "dr", "dra", "ex", "etc", "prof", "profa", "av", "obs", "mr", "mrs", "ms",
    "vs", "e.g", "i.e",
];
/// Frase com menos palavras que isto espera a seguinte (uma voz não lê "Sim." sozinha com graça).
const PALAVRAS_MIN: usize = 3;

/// Fecha frase só num destes (e só se o seguinte for espaço ou o fim do fluxo).
fn fecha(c: char) -> bool {
    matches!(c, '.' | '?' | '!' | '…')
}

/// Aspas e parênteses que ainda pertencem à frase que acabou ("disse isso.")
fn fecho(c: char) -> bool {
    matches!(c, '"' | '\'' | '”' | '’' | ')' | '»')
}

/// A palavra colada antes do ponto em `antes` é uma abreviação ("Dr", "e.g")?
fn abreviacao(antes: &str) -> bool {
    let ini = antes
        .rfind(|c: char| !(c.is_alphabetic() || c == '.'))
        .map_or(0, |i| {
            i + antes[i..].chars().next().map_or(1, char::len_utf8)
        });
    let palavra = antes[ini..].trim_start_matches('.').to_lowercase();
    ABREVIACOES.contains(&palavra.as_str())
}

fn palavras(frase: &str) -> usize {
    frase
        .split_whitespace()
        .filter(|p| p.chars().any(char::is_alphanumeric))
        .count()
}

/// Corta de `texto` as frases completas e devolve o resto (sempre um sufixo de `texto`).
/// Com `fim`, o resto também sai como frase. Uma frase curta demais vai junto com a seguinte.
pub fn cortar_frases(texto: &str, fim: bool) -> (Vec<String>, &str) {
    let mut frases = Vec::new();
    let mut ini = 0; // começo da frase em montagem
    let mut it = texto.char_indices().peekable();
    while let Some((i, c)) = it.next() {
        if !fecha(c) {
            continue;
        }
        // Come o resto da pontuação ("?!", "...") e os fechos ("." ")").
        let mut fim_pont = i + c.len_utf8();
        while let Some(&(j, d)) = it.peek() {
            if fecha(d) || fecho(d) {
                fim_pont = j + d.len_utf8();
                it.next();
            } else {
                break;
            }
        }
        let seguinte = texto[fim_pont..].chars().next();
        let confirmado = match seguinte {
            Some(s) => s.is_whitespace(),
            None => fim, // "3." no fim do pedaço pode ser o começo de "3.5"
        };
        let so_ponto = c == '.' && fim_pont == i + 1;
        if !confirmado || (so_ponto && abreviacao(&texto[ini..i])) {
            continue;
        }
        if palavras(&texto[ini..fim_pont]) >= PALAVRAS_MIN {
            frases.push(texto[ini..fim_pont].trim().to_string());
            ini = fim_pont;
        }
    }
    let resto = texto[ini..].trim_start();
    if fim && !resto.trim().is_empty() {
        frases.push(resto.trim().to_string());
        return (frases, "");
    }
    (frases, resto)
}

/// O que se pode falar do texto acumulado: sem o `<think>…</think>` do começo. `None` enquanto o
/// bloco está aberto ou o começo ainda pode virar um (`<thi`).
pub fn visivel(acumulado: &str) -> Option<&str> {
    let t = acumulado.trim_start();
    const ABRE: &str = "<think>";
    if let Some(rest) = t.strip_prefix(ABRE) {
        let fim = rest.find("</think>")?;
        return Some(&rest[fim + "</think>".len()..]);
    }
    if ABRE.starts_with(t) {
        return None;
    }
    Some(acumulado)
}

/// Acumula os pedaços da IA e entrega as frases prontas para falar.
#[derive(Default)]
pub struct Fluxo {
    texto: String,
    /// Bytes do texto visível que já viraram frase.
    entregue: usize,
}

impl Fluxo {
    fn novas(&mut self, fim: bool) -> Vec<String> {
        let Some(vis) = visivel(&self.texto) else {
            return Vec::new();
        };
        // `visivel` devolve um sufixo do texto: o começo dele só anda para a frente.
        let desde = self.texto.len() - vis.len();
        let pendente = &self.texto[desde + self.entregue.min(vis.len())..];
        let (frases, resto) = cortar_frases(pendente, fim);
        self.entregue += pendente.len() - resto.len();
        frases
    }

    pub fn empurrar(&mut self, pedaco: &str) -> Vec<String> {
        self.texto.push_str(pedaco);
        self.novas(false)
    }

    /// O fluxo acabou: o que sobrou também é frase.
    pub fn fechar(&mut self) -> Vec<String> {
        self.novas(true)
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    fn cortar(t: &str) -> (Vec<String>, String) {
        let (f, r) = cortar_frases(t, false);
        (f, r.to_string())
    }

    #[test]
    fn corta_nas_pontuacoes_e_guarda_o_resto() {
        let (f, r) = cortar("Hoje faz sol em Recife. Amanhã pode chover! E depois de amanhã");
        assert_eq!(f, ["Hoje faz sol em Recife.", "Amanhã pode chover!"]);
        assert_eq!(r, "E depois de amanhã");
    }

    #[test]
    fn ponto_no_fim_do_pedaco_espera_confirmacao() {
        // Podia ser "3.5": só o espaço seguinte (ou o fim do fluxo) fecha a frase.
        let (f, r) = cortar("A nota ficou em 3.");
        assert!(f.is_empty());
        assert_eq!(r, "A nota ficou em 3.");
        let (f, r) = cortar_frases("A nota ficou em 3.", true);
        assert_eq!(f, ["A nota ficou em 3."]);
        assert_eq!(r, "");
    }

    #[test]
    fn numeros_nao_cortam() {
        let (f, r) = cortar("A nota ficou em 3.5 no total e custou 1.000,50 reais. Ok");
        assert_eq!(f, ["A nota ficou em 3.5 no total e custou 1.000,50 reais."]);
        assert_eq!(r, "Ok");
    }

    #[test]
    fn abreviacoes_nao_cortam() {
        let (f, _) = cortar("Fale com o Dr. Silva sobre isso hoje. Depois volte aqui");
        assert_eq!(f, ["Fale com o Dr. Silva sobre isso hoje."]);
        let (f, _) = cortar("Leve pão, leite, etc. e volte cedo para casa. Certo");
        assert_eq!(f, ["Leve pão, leite, etc. e volte cedo para casa."]);
        let (f, _) = cortar("Use frutas, e.g. maçã ou pera, no bolo. Tchau");
        assert_eq!(f, ["Use frutas, e.g. maçã ou pera, no bolo."]);
        let (f, _) = cortar("Ask Mr. Smith about the plan today. Then call");
        assert_eq!(f, ["Ask Mr. Smith about the plan today."]);
        // Palavra que só termina parecido com uma abreviação corta normal.
        let (f, _) = cortar("Eu comi o bolo do Alex. Foi muito bom ontem. Fim");
        assert_eq!(f, ["Eu comi o bolo do Alex.", "Foi muito bom ontem."]);
    }

    #[test]
    fn reticencias_e_pontuacao_junta_fecham_uma_vez() {
        let (f, r) = cortar("Bem... acho que sim, talvez… Vamos ver isso?! Sim");
        assert_eq!(f, ["Bem... acho que sim, talvez…", "Vamos ver isso?!"]);
        assert_eq!(r, "Sim");
        let (f, _) = cortar("Ela disse \"vamos agora.\" Depois saiu de casa. Fim");
        assert_eq!(f, ["Ela disse \"vamos agora.\"", "Depois saiu de casa."]);
    }

    #[test]
    fn frase_curta_vai_junto_com_a_proxima() {
        let (f, r) = cortar("Claro. Posso abrir o programa para você agora. Mais");
        assert_eq!(f, ["Claro. Posso abrir o programa para você agora."]);
        assert_eq!(r, "Mais");
        // Sozinha, a frase curta espera; no fim do fluxo ela sai.
        let (f, r) = cortar("Sim. ");
        assert!(f.is_empty());
        assert_eq!(r, "Sim. ");
        assert_eq!(cortar_frases("Sim. ", true).0, ["Sim."]);
    }

    #[test]
    fn texto_sem_pontuacao_so_sai_no_fim() {
        assert!(cortar("uma resposta sem fim").0.is_empty());
        assert_eq!(
            cortar_frases("uma resposta sem fim", true).0,
            ["uma resposta sem fim"]
        );
        assert!(cortar_frases("   ", true).0.is_empty());
    }

    #[test]
    fn think_nao_e_falado() {
        assert_eq!(visivel("<think>hum"), None);
        assert_eq!(visivel("<thi"), None);
        assert_eq!(visivel(""), None);
        assert_eq!(
            visivel("<think>hum</think>\nOi, tudo bem?"),
            Some("\nOi, tudo bem?")
        );
        assert_eq!(visivel("Oi <think> no meio"), Some("Oi <think> no meio"));
        assert_eq!(visivel("<b>negrito</b>"), Some("<b>negrito</b>"));
    }

    #[test]
    fn fluxo_pedaco_a_pedaco_com_think() {
        let mut f = Fluxo::default();
        let mut falado = Vec::new();
        for p in [
            "<thi",
            "nk>vou pen",
            "sar. Ok. </think>",
            "\nO jogo ter",
            "minou em 2.",
            "1 ontem à noite. Foi",
            " bom! Até",
            " logo",
        ] {
            falado.extend(f.empurrar(p));
        }
        falado.extend(f.fechar());
        assert_eq!(
            falado,
            ["O jogo terminou em 2.1 ontem à noite.", "Foi bom! Até logo"]
        );
    }

    #[test]
    fn fluxo_sem_think_e_fechar_sem_nada() {
        let mut f = Fluxo::default();
        assert!(f.fechar().is_empty());
        let mut f = Fluxo::default();
        let mut t = f.empurrar("Bom dia, tudo bem com você? ");
        t.extend(f.fechar());
        assert_eq!(t, ["Bom dia, tudo bem com você?"]);
    }
}
