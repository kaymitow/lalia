//! Modo revisão: o texto é lido frase por frase e o usuário corrige falando.
//! Pedidos diretos ("troca X por Y", "apaga essa frase", "volta uma", "próxima", "repete")
//! são lidos aqui, sem IA. O que não for um pedido desses é `None`: vai para a IA.
//! Tudo por palavra inteira e por índice de palavra, sem fatiar string por byte.

use crate::normalizador::{dividir_frases, frases};
use crate::trava::minusculo_sem_acento;
use crate::Lingua; //

/// Frases com até esse tamanho; mais que isso a `frases` parte o trecho.
const MAX_FRASE: usize = 320;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pedido {
    /// Troca todas as ocorrências de `de` por `para`, por palavra inteira, sem diferenciar caixa.
    Troca { de: String, para: String },
    /// Apaga a frase atual.
    ApagaFrase,
    /// Volta uma frase.
    Volta,
    /// Vai para a próxima frase.
    Proxima,
    /// Lê a frase atual de novo.
    Repete,
    /// Apaga, no texto todo, cada item (uma ou mais palavras, sem diferenciar caixa nem acento).
    ApagaPalavras(Vec<String>),
    /// Tira as muletas de fala (né, sabe, entendeu, tipo assim, tá ligado) de todo o texto.
    TiraVicios,
    /// Termina: o texto revisado vai para colar.
    Fim,
    /// Sai sem colar nada.
    Cancela,
}

/// Pontuação que cerca a fala ou uma palavra, e aspas de qualquer tipo.
fn e_sinal(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '.' | ',' | '!' | '?' | '…' | ';' | ':' | '"' | '\'' | '“' | '”' | '‘' | '’'
        )
}

/// Palavra sem pontuação nas pontas, em forma comparável.
fn chave(palavra: &str) -> String {
    minusculo_sem_acento(palavra.trim_matches(e_sinal))
}

/// Lê a fala como pedido de revisão. Fala que não é pedido (ou pedido sem o que trocar) é `None`.
pub fn interpretar(fala: &str, lingua: Lingua) -> Option<Pedido> {
    match lingua {
        Lingua::Pt => interpretar_pt(fala),
        Lingua::En => interpretar_en(fala),
    }
}

fn interpretar_pt(fala: &str) -> Option<Pedido> {
    let palavras: Vec<&str> = fala.split_whitespace().collect();
    let chaves: Vec<String> = palavras.iter().map(|p| chave(p)).collect();
    let primeira = chaves.first()?.as_str();
    let resto: Vec<&str> = chaves.iter().skip(1).map(String::as_str).collect();
    match primeira {
        "troca" | "troque" => {
            // "troca X por Y": o primeiro "por" depois da primeira palavra separa X de Y.
            let p = chaves
                .iter()
                .enumerate()
                .skip(2)
                .find(|(_, c)| c.as_str() == "por")?
                .0;
            let de = limpar_trecho(&palavras[1..p]);
            let para = limpar_trecho(&palavras[p + 1..]);
            (!de.is_empty() && !para.is_empty()).then_some(Pedido::Troca { de, para })
        }
        "apaga" | "apague" | "remove" | "remova" | "tira" | "tire" => {
            // "todos os"/"todas as" depois do verbo não mudam o pedido.
            let s = usize::from(matches!(resto.first(), Some(&("todos" | "todas"))));
            let cs = &resto[s..];
            if matches!(cs, ["os", "vicios"] | ["os", "vicios", "de", "linguagem"]) {
                Some(Pedido::TiraVicios)
            } else if matches!(
                resto.as_slice(),
                ["essa" | "esta" | "a" | "aquela", "frase"] | ["frase"] | ["essa" | "esta"]
            ) {
                // Só "essa/esta/a/a frase" (ou nada): "apaga isso" é outro comando, de ditado.
                Some(Pedido::ApagaFrase)
            } else {
                itens_de_lista(cs, &palavras[1 + s..]).map(Pedido::ApagaPalavras)
            }
        }
        "limpa" | "limpe" => matches!(
            resto.as_slice(),
            ["os", "vicios"] | ["os", "vicios", "de", "linguagem"]
        )
        .then_some(Pedido::TiraVicios),
        "volta" | "voltar" => {
            matches!(resto.as_slice(), [] | ["uma"] | ["uma", "frase"]).then_some(Pedido::Volta)
        }
        "proxima" | "avanca" | "pula" => {
            matches!(resto.as_slice(), [] | ["frase"]).then_some(Pedido::Proxima)
        }
        "termina" => {
            matches!(resto.as_slice(), ["a", "revisao"] | ["revisao"]).then_some(Pedido::Fim)
        }
        "fim" => matches!(resto.as_slice(), ["da", "revisao"] | ["revisao"]).then_some(Pedido::Fim),
        "pronto" => resto.is_empty().then_some(Pedido::Fim),
        "cola" => matches!(resto.as_slice(), ["o", "texto"]).then_some(Pedido::Fim),
        "cancela" => {
            matches!(resto.as_slice(), ["a", "revisao"] | ["revisao"]).then_some(Pedido::Cancela)
        }
        "repete" | "repita" => matches!(
            resto.as_slice(),
            [] | ["essa" | "esta" | "a"] | ["essa" | "esta", "frase"] | ["a", "frase"]
        )
        .then_some(Pedido::Repete),
        _ => None,
    }
}

/// O pedido em inglês: "replace X with Y", "delete this sentence", "delete the X and the Y",
/// "remove the filler words", "previous", "next", "repeat", "done", "cancel".
fn interpretar_en(fala: &str) -> Option<Pedido> {
    let palavras: Vec<&str> = fala.split_whitespace().collect();
    let chaves: Vec<String> = palavras.iter().map(|p| chave(p)).collect();
    let primeira = chaves.first()?.as_str();
    let resto: Vec<&str> = chaves.iter().skip(1).map(String::as_str).collect();
    match primeira {
        "replace" | "change" => {
            // "replace X with Y" / "change X to Y": o primeiro "with" (ou "to") depois da primeira palavra.
            let sep = if primeira == "replace" { "with" } else { "to" };
            let p = chaves
                .iter()
                .enumerate()
                .skip(2)
                .find(|(_, c)| c.as_str() == sep)?
                .0;
            let de = limpar_trecho(&palavras[1..p]);
            let para = limpar_trecho(&palavras[p + 1..]);
            (!de.is_empty() && !para.is_empty()).then_some(Pedido::Troca { de, para })
        }
        "delete" | "remove" | "erase" => {
            let s = usize::from(matches!(resto.first(), Some(&("all" | "every"))));
            let cs = &resto[s..];
            if matches!(
                cs,
                ["the" | "my", "filler", "words"]
                    | ["filler", "words"]
                    | ["the" | "my", "fillers"]
                    | ["fillers"]
            ) {
                Some(Pedido::TiraVicios)
            } else if matches!(
                resto.as_slice(),
                ["this" | "that" | "the" | "current", "sentence"]
                    | ["the", "last" | "current", "sentence"]
                    | ["sentence"]
                    | ["this"]
            ) {
                // "delete that" é comando de ditado, não de revisão.
                Some(Pedido::ApagaFrase)
            } else {
                itens_de_lista_en(cs, &palavras[1 + s..]).map(Pedido::ApagaPalavras)
            }
        }
        "next" | "skip" => matches!(resto.as_slice(), [] | ["sentence"]).then_some(Pedido::Proxima),
        "previous" | "back" => {
            matches!(resto.as_slice(), [] | ["sentence"]).then_some(Pedido::Volta)
        }
        "go" => matches!(
            resto.as_slice(),
            ["back"] | ["back", "one"] | ["back", "a", "sentence"]
        )
        .then_some(Pedido::Volta),
        "repeat" => matches!(
            resto.as_slice(),
            [] | ["that" | "this" | "it"] | ["the" | "that" | "this", "sentence"]
        )
        .then_some(Pedido::Repete),
        "done" | "finish" | "finished" => matches!(
            resto.as_slice(),
            [] | ["the", "review"] | ["review"] | ["and", "paste"]
        )
        .then_some(Pedido::Fim),
        "paste" => matches!(resto.as_slice(), ["the", "text"] | ["it"]).then_some(Pedido::Fim),
        "cancel" => matches!(resto.as_slice(), [] | ["the", "review"] | ["review"])
            .then_some(Pedido::Cancela),
        _ => None,
    }
}

/// Itens de "the X and the Y", "the words X, Y and Z" ou "the word X" (inglês).
fn itens_de_lista_en(chaves: &[&str], raw: &[&str]) -> Option<Vec<String>> {
    let inicio = match chaves {
        ["the", "word" | "words", ..] => 2,
        ["word" | "words", ..] | ["the", ..] => 1,
        _ => return None,
    };
    let mut itens = Vec::new();
    let mut grupo: Vec<&str> = Vec::new();
    for (c, r) in chaves.iter().zip(raw).skip(inicio) {
        if *c == "and" {
            if !grupo.is_empty() {
                itens.push(limpar_trecho(&grupo));
                grupo.clear();
            }
            continue;
        }
        if grupo.is_empty() && *c == "the" {
            continue;
        }
        grupo.push(*r);
        if r.ends_with(',') {
            itens.push(limpar_trecho(&grupo));
            grupo.clear();
        }
    }
    if !grupo.is_empty() {
        itens.push(limpar_trecho(&grupo));
    }
    itens.retain(|i| !i.is_empty() && !matches!(chave(i).as_str(), "sentence" | "sentences"));
    (!itens.is_empty()).then_some(itens)
}

/// Junta as palavras de um trecho e tira aspas e pontuação das pontas.
fn limpar_trecho(palavras: &[&str]) -> String {
    let junto = palavras.join(" ");
    junto.trim_matches(e_sinal).to_string()
}

/// Itens de "os X e os Y", "as palavras X, Y e Z" ou "a palavra X". `chaves` e `raw` andam juntos.
/// Um item acaba no "e" ou numa palavra com vírgula; cada item pode ter mais de uma palavra.
fn itens_de_lista(chaves: &[&str], raw: &[&str]) -> Option<Vec<String>> {
    let inicio = match chaves {
        ["a" | "as" | "os", "palavra" | "palavras", ..] => 2,
        ["palavra" | "palavras", ..] | ["os" | "as", ..] => 1,
        _ => return None,
    };
    let mut itens = Vec::new();
    let mut grupo: Vec<&str> = Vec::new();
    for (c, r) in chaves.iter().zip(raw).skip(inicio) {
        if *c == "e" {
            if !grupo.is_empty() {
                itens.push(limpar_trecho(&grupo));
                grupo.clear();
            }
            continue;
        }
        // "os"/"as" no começo de um item é artigo, não palavra.
        if grupo.is_empty() && matches!(*c, "os" | "as") {
            continue;
        }
        grupo.push(*r);
        if r.ends_with(',') {
            itens.push(limpar_trecho(&grupo));
            grupo.clear();
        }
    }
    if !grupo.is_empty() {
        itens.push(limpar_trecho(&grupo));
    }
    // "apaga todas as frases" não é apagar a palavra "frases": fica para quem entende o pedido.
    itens.retain(|i| !i.is_empty() && !matches!(chave(i).as_str(), "frase" | "frases"));
    (!itens.is_empty()).then_some(itens)
}

/// Muletas que "tira os vícios" apaga, em forma comparável (sem acento, minúsculo).
const MULETAS: &[&[&str]] = &[
    &["ne"],
    &["sabe"],
    &["entendeu"],
    &["tipo", "assim"],
    &["ta", "ligado"],
];

/// As muletas em inglês. "like" é verbo: só vale entre vírgulas (ver `spans_vicios`).
const MULETAS_EN: &[&[&str]] = &[
    &["you", "know"],
    &["i", "mean"],
    &["like"],
    &["kind", "of"],
    &["sort", "of"],
];

/// Trechos de muleta (palavra inicial, palavra final sem incluir). A muleta vem depois de vírgula
/// ou no começo da frase, e é seguida de `?`, `,`, `.`, `!` ou do fim.
fn spans_vicios(lingua: Lingua, palavras: &[&str], chaves: &[String]) -> Vec<(usize, usize)> {
    let muletas = match lingua {
        Lingua::Pt => MULETAS,
        Lingua::En => MULETAS_EN,
    };
    let mut spans = Vec::new();
    let mut i = 0;
    while i < chaves.len() {
        let achou = muletas.iter().find(|m| {
            let n = m.len();
            i + n <= chaves.len()
                && m.iter().enumerate().all(|(k, w)| chaves[i + k] == *w)
                && (i == 0 || palavras[i - 1].ends_with(','))
                && (i + n == chaves.len() || palavras[i + n - 1].ends_with(['?', ',', '.', '!']))
                // "like" só vale entre vírgulas: "I like it" e "Like." ficam.
                && (**m != ["like"] || (i > 0 && palavras[i].ends_with(',')))
        });
        match achou {
            Some(m) => {
                spans.push((i, i + m.len()));
                i += m.len();
            }
            None => i += 1,
        }
    }
    spans
}

/// Trechos em que uma das `alvos` (já em forma comparável) aparece, por palavra inteira.
fn spans_apagar(chaves: &[String], alvos: &[Vec<String>]) -> Vec<(usize, usize)> {
    let mut spans = Vec::new();
    let mut i = 0;
    while i < chaves.len() {
        match alvos.iter().find(|a| casa(chaves, i, a)) {
            Some(a) => {
                spans.push((i, i + a.len()));
                i += a.len();
            }
            None => i += 1,
        }
    }
    spans
}

/// `alvo` está em `chaves` a partir de `i`, palavra por palavra.
fn casa(chaves: &[String], i: usize, alvo: &[String]) -> bool {
    !alvo.is_empty()
        && alvo.iter().all(|a| !a.is_empty())
        && chaves.get(i..i + alvo.len()) == Some(alvo)
}

/// Monta a frase sem os trechos. A pontuação final do trecho vai para a palavra anterior (`?` vira
/// `.`), trocando a vírgula dela. Sem palavra antes, a próxima começa com maiúscula.
fn aplicar_spans(palavras: &[&str], spans: &[(usize, usize)]) -> String {
    let mut out: Vec<String> = Vec::with_capacity(palavras.len());
    let mut cap = false;
    let mut k = 0;
    let mut i = 0;
    while i < palavras.len() {
        match spans.get(k) {
            Some(&(ini, fim)) if ini == i => {
                k += 1;
                let fim_pont = match palavras[fim - 1].chars().last() {
                    Some('?') => Some('.'),
                    Some(c @ ('.' | '!')) => Some(c),
                    _ => None,
                };
                if let Some(prev) = out.last_mut() {
                    if prev.ends_with(',') {
                        prev.pop();
                    }
                    if let Some(t) = fim_pont {
                        if !prev.ends_with(['.', '!']) {
                            prev.push(t);
                        }
                    }
                }
                cap = out.is_empty() || fim_pont.is_some();
                i = fim;
            }
            _ => {
                let w = palavras[i];
                if cap {
                    out.push(capitalizar(w));
                    cap = false;
                } else {
                    out.push(w.to_string());
                }
                i += 1;
            }
        }
    }
    out.join(" ")
}

/// Primeira letra em maiúscula, sem fatiar string por byte.
fn capitalizar(w: &str) -> String {
    let mut cs = w.chars();
    match cs.next() {
        Some(c) => c.to_uppercase().chain(cs).collect(),
        None => String::new(),
    }
}

/// Texto em revisão: frases, e a frase em que a leitura está.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Revisao {
    frases: Vec<String>,
    atual: usize,
}

/// O que um pedido mudou, para a tela e a voz dizerem algo.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Efeito {
    /// Trocas feitas (0 quer dizer que o trecho não existe no texto).
    Trocou(usize),
    /// Apagou a frase; `false` se não havia frase nenhuma.
    Apagou(bool),
    /// Tirou N palavras ou muletas do texto todo.
    Removeu(usize),
    /// Mudou de frase (`true`) ou já estava na primeira/última (`false`).
    Moveu(bool),
    /// Só repetir.
    Repetiu,
}

impl Revisao {
    pub fn nova(texto: &str) -> Self {
        // Uma frase por item (a `frases` junta frases curtas até o limite; aqui não junta).
        let itens = dividir_frases(texto)
            .iter()
            .flat_map(|f| frases(f, MAX_FRASE))
            .collect();
        Self {
            frases: itens,
            atual: 0,
        }
    }

    pub fn total(&self) -> usize {
        self.frases.len()
    }

    /// Índice da frase atual (base 0).
    pub fn atual(&self) -> usize {
        self.atual
    }

    /// Frase atual, se o texto não acabou.
    pub fn frase_atual(&self) -> Option<&str> {
        self.frases.get(self.atual).map(String::as_str)
    }

    /// Texto revisado, com uma frase por espaço.
    pub fn texto(&self) -> String {
        self.frases.join(" ")
    }

    /// Troca a frase atual pelo texto dado (pedido livre, respondido pela IA).
    pub fn trocar_atual(&mut self, texto: &str) -> bool {
        match self.frases.get_mut(self.atual) {
            Some(f) if !texto.trim().is_empty() => {
                *f = texto.trim().to_string();
                true
            }
            _ => false,
        }
    }

    pub fn aplicar(&mut self, pedido: &Pedido, lingua: Lingua) -> Efeito {
        match pedido {
            Pedido::Troca { de, para } => {
                let mut total = 0;
                for f in &mut self.frases {
                    let (nova, n) = trocar_palavras(f, de, para);
                    if n > 0 {
                        *f = nova;
                        total += n;
                    }
                }
                Efeito::Trocou(total)
            }
            Pedido::ApagaFrase => {
                if self.frases.is_empty() {
                    return Efeito::Apagou(false);
                }
                self.frases.remove(self.atual);
                if self.atual >= self.frases.len() {
                    self.atual = self.frases.len().saturating_sub(1);
                }
                Efeito::Apagou(true)
            }
            Pedido::Volta => {
                let movel = self.atual > 0;
                self.atual = self.atual.saturating_sub(1);
                Efeito::Moveu(movel)
            }
            Pedido::Proxima => {
                let movel = self.atual + 1 < self.frases.len();
                if movel {
                    self.atual += 1;
                }
                Efeito::Moveu(movel)
            }
            Pedido::ApagaPalavras(itens) => {
                let alvos: Vec<Vec<String>> = itens
                    .iter()
                    .map(|t| t.split_whitespace().map(chave).collect())
                    .collect();
                Efeito::Removeu(self.remover_trechos(|_, chaves| spans_apagar(chaves, &alvos)))
            }
            Pedido::TiraVicios => {
                Efeito::Removeu(self.remover_trechos(|p, c| spans_vicios(lingua, p, c)))
            }
            Pedido::Repete => Efeito::Repetiu,
            // Quem chama trata o fim e o cancelamento (colar ou não): aqui não muda nada.
            Pedido::Fim | Pedido::Cancela => Efeito::Repetiu,
        }
    }
}

impl Revisao {
    /// Apaga, em todas as frases, os trechos que `achar` devolve. Frase que fica vazia sai, e a
    /// frase atual continua a mesma (ou a próxima, se a atual saiu). Devolve quantos trechos saíram.
    fn remover_trechos(
        &mut self,
        achar: impl Fn(&[&str], &[String]) -> Vec<(usize, usize)>,
    ) -> usize {
        let mut total = 0;
        for f in &mut self.frases {
            let nova = {
                let palavras: Vec<&str> = f.split_whitespace().collect();
                let chaves: Vec<String> = palavras.iter().map(|p| chave(p)).collect();
                let spans = achar(&palavras, &chaves);
                (!spans.is_empty()).then(|| {
                    total += spans.len();
                    aplicar_spans(&palavras, &spans)
                })
            };
            if let Some(n) = nova {
                *f = n;
            }
        }
        let antigo = self.atual;
        let mut novo = 0;
        let mut i = 0;
        self.frases.retain(|f| {
            let manter = !f.is_empty();
            if manter && i < antigo {
                novo += 1;
            }
            i += 1;
            manter
        });
        self.atual = novo.min(self.frases.len().saturating_sub(1));
        total
    }
}

/// Troca a sequência de palavras `de` por `para` em `frase`, por palavra inteira.
/// Pontuação colada às pontas da palavra fica no lugar. Devolve o texto e quantas trocas.
fn trocar_palavras(frase: &str, de: &str, para: &str) -> (String, usize) {
    let alvo: Vec<String> = de.split_whitespace().map(chave).collect();
    if alvo.is_empty() {
        return (frase.to_string(), 0);
    }
    let palavras: Vec<&str> = frase.split(' ').collect();
    let chaves: Vec<String> = palavras.iter().map(|p| chave(p)).collect();
    let mut saida: Vec<String> = Vec::with_capacity(palavras.len());
    let mut trocas = 0;
    let mut i = 0;
    while i < palavras.len() {
        let cabe = i + alvo.len() <= palavras.len()
            && chaves[i..i + alvo.len()] == alvo[..]
            && !chaves[i].is_empty();
        if cabe {
            let primeira = palavras[i];
            let ultima = palavras[i + alvo.len() - 1];
            let antes = &primeira[..primeira.len() - primeira.trim_start_matches(e_sinal).len()];
            let depois = &ultima[ultima.trim_end_matches(e_sinal).len()..];
            saida.push(format!("{antes}{para}{depois}"));
            trocas += 1;
            i += alvo.len();
        } else {
            saida.push(palavras[i].to_string());
            i += 1;
        }
    }
    (saida.join(" "), trocas)
}

#[cfg(test)]
mod testes {
    use super::*;

    fn troca(de: &str, para: &str) -> Pedido {
        Pedido::Troca {
            de: de.into(),
            para: para.into(),
        }
    }

    #[test]
    fn reconhece_troca_com_acento_e_caixa() {
        assert_eq!(
            interpretar("Troca Joao por João.", Lingua::Pt),
            Some(troca("Joao", "João"))
        );
        assert_eq!(
            interpretar("troca \"São Paulo\" por Recife", Lingua::Pt),
            Some(troca("São Paulo", "Recife"))
        );
    }

    #[test]
    fn troca_sem_por_ou_sem_partes_nao_e_pedido() {
        assert_eq!(interpretar("troca de ideia", Lingua::Pt), None);
        assert_eq!(interpretar("troca por", Lingua::Pt), None);
        assert_eq!(interpretar("troca X por", Lingua::Pt), None);
    }

    #[test]
    fn frase_comum_com_troca_nao_e_pedido() {
        assert_eq!(
            interpretar("Eu troquei o pneu por um novo", Lingua::Pt),
            None
        );
        assert_eq!(interpretar("a troca foi boa", Lingua::Pt), None);
    }

    #[test]
    fn reconhece_os_outros_pedidos() {
        assert_eq!(
            interpretar("apaga essa frase", Lingua::Pt),
            Some(Pedido::ApagaFrase)
        );
        assert_eq!(
            interpretar("Apaga a frase.", Lingua::Pt),
            Some(Pedido::ApagaFrase)
        );
        assert_eq!(interpretar("volta uma", Lingua::Pt), Some(Pedido::Volta));
        assert_eq!(interpretar("próxima", Lingua::Pt), Some(Pedido::Proxima));
        assert_eq!(interpretar("repete", Lingua::Pt), Some(Pedido::Repete));
        assert_eq!(
            interpretar("repete essa frase", Lingua::Pt),
            Some(Pedido::Repete)
        );
    }

    #[test]
    fn termina_e_cancela() {
        assert_eq!(
            interpretar("Termina a revisão.", Lingua::Pt),
            Some(Pedido::Fim)
        );
        assert_eq!(interpretar("pronto", Lingua::Pt), Some(Pedido::Fim));
        assert_eq!(interpretar("cola o texto", Lingua::Pt), Some(Pedido::Fim));
        assert_eq!(
            interpretar("cancela a revisão", Lingua::Pt),
            Some(Pedido::Cancela)
        );
        // frase comum que começa com essas palavras não encerra a revisão
        assert_eq!(interpretar("pronto para o almoço, vamos", Lingua::Pt), None);
        assert_eq!(interpretar("termina o relatório hoje", Lingua::Pt), None);
    }

    #[test]
    fn apaga_isso_e_de_ditado_nao_de_revisao() {
        assert_eq!(interpretar("apaga isso", Lingua::Pt), None);
        assert_eq!(interpretar("apaga o arquivo do servidor", Lingua::Pt), None);
        assert_eq!(interpretar("apaga todas as frases", Lingua::Pt), None);
    }

    #[test]
    fn pedido_livre_vai_para_a_ia() {
        assert_eq!(
            interpretar("deixa esse trecho mais educado", Lingua::Pt),
            None
        );
        assert_eq!(interpretar("", Lingua::Pt), None);
    }

    #[test]
    fn troca_palavra_inteira_e_mantem_pontuacao() {
        let mut r = Revisao::nova("Vou ver Maria amanhã. Maria chega cedo. Mariana não vem.");
        assert_eq!(r.total(), 3);
        assert_eq!(
            r.aplicar(&troca("maria", "Ana"), Lingua::Pt),
            Efeito::Trocou(2)
        );
        assert_eq!(
            r.texto(),
            "Vou ver Ana amanhã. Ana chega cedo. Mariana não vem."
        );
    }

    #[test]
    fn troca_sem_ocorrencia_nao_muda_nada() {
        let mut r = Revisao::nova("Texto qualquer aqui.");
        assert_eq!(
            r.aplicar(&troca("ausente", "x"), Lingua::Pt),
            Efeito::Trocou(0)
        );
        assert_eq!(r.texto(), "Texto qualquer aqui.");
    }

    #[test]
    fn troca_expressao_de_varias_palavras() {
        let mut r = Revisao::nova("Fui a São Paulo ontem.");
        assert_eq!(
            r.aplicar(&troca("são paulo", "Recife"), Lingua::Pt),
            Efeito::Trocou(1)
        );
        assert_eq!(r.texto(), "Fui a Recife ontem.");
    }

    #[test]
    fn navega_e_apaga_frases() {
        let mut r = Revisao::nova("Um. Dois. Três.");
        assert_eq!(r.frase_atual(), Some("Um."));
        assert_eq!(r.aplicar(&Pedido::Volta, Lingua::Pt), Efeito::Moveu(false));
        assert_eq!(r.aplicar(&Pedido::Proxima, Lingua::Pt), Efeito::Moveu(true));
        assert_eq!(r.aplicar(&Pedido::Proxima, Lingua::Pt), Efeito::Moveu(true));
        assert_eq!(
            r.aplicar(&Pedido::Proxima, Lingua::Pt),
            Efeito::Moveu(false)
        );
        assert_eq!(r.atual(), 2);
        assert_eq!(
            r.aplicar(&Pedido::ApagaFrase, Lingua::Pt),
            Efeito::Apagou(true)
        );
        assert_eq!(r.texto(), "Um. Dois.");
        assert_eq!(r.atual(), 1, "apagar a última leva para a nova última");
        assert_eq!(r.aplicar(&Pedido::Repete, Lingua::Pt), Efeito::Repetiu);
    }

    #[test]
    fn apagar_todas_as_frases_esvazia_sem_panico() {
        let mut r = Revisao::nova("Só uma.");
        assert_eq!(
            r.aplicar(&Pedido::ApagaFrase, Lingua::Pt),
            Efeito::Apagou(true)
        );
        assert_eq!(r.total(), 0);
        assert_eq!(r.frase_atual(), None);
        assert_eq!(
            r.aplicar(&Pedido::ApagaFrase, Lingua::Pt),
            Efeito::Apagou(false)
        );
        assert_eq!(r.aplicar(&Pedido::Volta, Lingua::Pt), Efeito::Moveu(false));
        assert_eq!(r.texto(), "");
    }

    #[test]
    fn troca_a_frase_atual_e_recusa_vazio() {
        let mut r = Revisao::nova("Um. Dois.");
        r.aplicar(&Pedido::Proxima, Lingua::Pt);
        assert!(r.trocar_atual("  Dois, revisado.  "));
        assert_eq!(r.texto(), "Um. Dois, revisado.");
        assert!(!r.trocar_atual("   "));
        assert_eq!(r.texto(), "Um. Dois, revisado.");
    }

    #[test]
    fn texto_vazio_nao_tem_frases() {
        let r = Revisao::nova("   ");
        assert_eq!(r.total(), 0);
        assert_eq!(r.frase_atual(), None);
    }

    fn apaga(itens: &[&str]) -> Pedido {
        Pedido::ApagaPalavras(itens.iter().map(|s| s.to_string()).collect())
    }

    /// Aplica o pedido em um texto e devolve o texto revisado e o efeito.
    fn revisa(texto: &str, p: &Pedido) -> (String, Efeito) {
        let mut r = Revisao::nova(texto);
        let e = r.aplicar(p, Lingua::Pt);
        (r.texto(), e)
    }

    #[test]
    fn reconhece_apagar_varias_palavras() {
        assert_eq!(
            interpretar("apaga os entendeu e os né", Lingua::Pt),
            Some(apaga(&["entendeu", "né"]))
        );
        assert_eq!(
            interpretar("Apague as palavras tipo assim, né e entendeu.", Lingua::Pt),
            Some(apaga(&["tipo assim", "né", "entendeu"]))
        );
        assert_eq!(
            interpretar("remova os né, os sabe e os tá ligado", Lingua::Pt),
            Some(apaga(&["né", "sabe", "tá ligado"]))
        );
        assert_eq!(
            interpretar("tira todas as palavras sabe e né", Lingua::Pt),
            Some(apaga(&["sabe", "né"]))
        );
        assert_eq!(
            interpretar("apaga a palavra tipo assim", Lingua::Pt),
            Some(apaga(&["tipo assim"]))
        );
        assert_eq!(
            interpretar("apaga as palavras né", Lingua::Pt),
            Some(apaga(&["né"]))
        );
    }

    #[test]
    fn apagar_sem_artigo_plural_ou_palavra_nao_e_pedido() {
        for fala in [
            "apaga isso",
            "apaga o arquivo do servidor",
            "tira",
            "apaga a",
            "remove",
            "apaga os",
            "apaga a palavra",
        ] {
            assert_eq!(interpretar(fala, Lingua::Pt), None, "{fala}");
        }
    }

    #[test]
    fn apaga_frase_continua_como_antes() {
        for fala in [
            "apaga essa frase",
            "apaga a frase",
            "apaga frase",
            "apaga essa",
        ] {
            assert_eq!(
                interpretar(fala, Lingua::Pt),
                Some(Pedido::ApagaFrase),
                "{fala}"
            );
        }
    }

    #[test]
    fn reconhece_tira_os_vicios() {
        for fala in [
            "tira os vícios",
            "tira os vícios de linguagem",
            "limpa os vícios",
            "Tire os vícios.",
        ] {
            assert_eq!(
                interpretar(fala, Lingua::Pt),
                Some(Pedido::TiraVicios),
                "{fala}"
            );
        }
    }

    #[test]
    fn tira_muletas_com_pontuacao_certa() {
        let v = Pedido::TiraVicios;
        assert_eq!(revisa("Eu tô, né, cansado.", &v).0, "Eu tô cansado.");
        assert_eq!(revisa("Eu testei aqui, né?", &v).0, "Eu testei aqui.");
        assert_eq!(revisa("Né, eu acho que sim.", &v).0, "Eu acho que sim.");
        assert_eq!(revisa("Né, sabe, eu acho.", &v).0, "Eu acho.");
        assert_eq!(
            revisa("Eu acho, tipo assim, que vai dar certo.", &v).0,
            "Eu acho que vai dar certo."
        );
        assert_eq!(
            revisa("Ele tá, tipo assim, cansado, sabe?", &v).0,
            "Ele tá cansado."
        );
        assert_eq!(
            revisa("Eu tô, né, cansado. Né, é isso, sabe?", &v),
            ("Eu tô cansado. É isso.".to_string(), Efeito::Removeu(3))
        );
    }

    #[test]
    fn tira_vicios_na_fala_do_usuario() {
        let fala = "Eu testei aqui, sabe? E aparentemente não deu erro nenhum, né? \
                    Só que o usuário novo, ele vai se deparar com o problema, entendeu?";
        assert_eq!(
            revisa(fala, &Pedido::TiraVicios),
            (
                "Eu testei aqui. E aparentemente não deu erro nenhum. \
                 Só que o usuário novo, ele vai se deparar com o problema."
                    .to_string(),
                Efeito::Removeu(3)
            )
        );
    }

    #[test]
    fn tira_vicios_nao_mexe_no_que_nao_e_muleta() {
        for frase in [
            "Ele sabe?",
            "Você entendeu o problema?",
            "Tipo assim eu não sei.",
            "O tipo assim de carro é bonito.",
            "Ele tá ligado na política.",
            "Não sei se ele sabe.",
        ] {
            assert_eq!(
                revisa(frase, &Pedido::TiraVicios),
                (frase.to_string(), Efeito::Removeu(0)),
                "{frase}"
            );
        }
    }

    #[test]
    fn tira_vicios_tira_frase_que_fica_vazia() {
        assert_eq!(
            revisa("Né? Eu testei aqui.", &Pedido::TiraVicios),
            ("Eu testei aqui.".to_string(), Efeito::Removeu(1))
        );
    }

    #[test]
    fn apaga_palavra_no_texto_todo() {
        let mut r = Revisao::nova("Vou ver Maria amanhã. Maria chega cedo. Mariana não vem.");
        assert_eq!(
            r.aplicar(&apaga(&["Maria"]), Lingua::Pt),
            Efeito::Removeu(2)
        );
        assert_eq!(r.texto(), "Vou ver amanhã. Chega cedo. Mariana não vem.");
    }

    #[test]
    fn apaga_sem_diferenciar_caixa_acento_ou_expressao() {
        assert_eq!(
            revisa("Eu tô, NÉ, cansado.", &apaga(&["né"])).0,
            "Eu tô cansado."
        );
        assert_eq!(
            revisa("Eu acho, tipo assim, que vai dar.", &apaga(&["Tipo Assim"])).0,
            "Eu acho que vai dar."
        );
        assert_eq!(
            revisa("Eu tô, né, cansado, entendeu?", &apaga(&["né", "entendeu"])).0,
            "Eu tô cansado."
        );
    }

    #[test]
    fn apaga_palavra_ausente_nao_muda_nada() {
        assert_eq!(
            revisa("Eu gosto de café.", &apaga(&["chá"])),
            ("Eu gosto de café.".to_string(), Efeito::Removeu(0))
        );
    }

    #[test]
    fn apaga_frase_que_esvazia_sai_do_texto() {
        assert_eq!(
            revisa("Né. Eu testei.", &apaga(&["né"])),
            ("Eu testei.".to_string(), Efeito::Removeu(1))
        );
    }

    #[test]
    fn apagar_mantem_a_frase_atual() {
        let mut r = Revisao::nova("Um. Dois. Três.");
        r.aplicar(&Pedido::Proxima, Lingua::Pt);
        r.aplicar(&Pedido::Proxima, Lingua::Pt);
        r.aplicar(&apaga(&["um"]), Lingua::Pt);
        assert_eq!(r.frase_atual(), Some("Três."));
        assert_eq!(r.atual(), 1);
    }

    #[test]
    fn limpeza_com_texto_estranho_nao_entra_em_panico() {
        for texto in [
            "",
            "?!.,",
            "né",
            "né,",
            ", , , né ,",
            "… ‘sabe’ …",
            "tipo assim",
            "e e e",
        ] {
            let _ = revisa(texto, &Pedido::TiraVicios);
            let _ = revisa(texto, &apaga(&["né", "…", ""]));
        }
        assert_eq!(interpretar("apaga as palavras", Lingua::Pt), None);
        assert_eq!(interpretar("apaga as palavras e e", Lingua::Pt), None);
    }
}

#[cfg(test)]
mod ingles {
    use super::*;

    fn en(f: &str) -> Option<Pedido> {
        interpretar(f, Lingua::En)
    }

    #[test]
    fn pedidos_em_ingles() {
        assert_eq!(
            en("Replace Monday with Tuesday."),
            Some(Pedido::Troca {
                de: "Monday".into(),
                para: "Tuesday".into()
            })
        );
        assert_eq!(
            en("replace the red car with a blue bike"),
            Some(Pedido::Troca {
                de: "the red car".into(),
                para: "a blue bike".into()
            })
        );
        assert_eq!(en("delete this sentence"), Some(Pedido::ApagaFrase));
        assert_eq!(en("Delete the last sentence."), Some(Pedido::ApagaFrase));
        assert_eq!(
            en("delete the words very and really"),
            Some(Pedido::ApagaPalavras(vec!["very".into(), "really".into()]))
        );
        assert_eq!(
            en("delete the draft"),
            Some(Pedido::ApagaPalavras(vec!["draft".into()]))
        );
        assert_eq!(en("remove the filler words"), Some(Pedido::TiraVicios));
        assert_eq!(en("next"), Some(Pedido::Proxima));
        assert_eq!(en("Previous."), Some(Pedido::Volta));
        assert_eq!(en("go back"), Some(Pedido::Volta));
        assert_eq!(en("repeat"), Some(Pedido::Repete));
        assert_eq!(en("done"), Some(Pedido::Fim));
        assert_eq!(en("Finish."), Some(Pedido::Fim));
        assert_eq!(en("cancel"), Some(Pedido::Cancela));
    }

    #[test]
    fn nao_e_pedido_em_ingles() {
        // "delete that" é comando de ditado; frases comuns não são pedido
        assert_eq!(en("delete that"), None);
        assert_eq!(en("next week we will meet"), None);
        assert_eq!(en("replace it"), None);
        assert_eq!(en("I think this is done"), None);
        // idioma errado
        assert_eq!(interpretar("troca casa por carro", Lingua::En), None);
        assert_eq!(interpretar("replace a with b", Lingua::Pt), None);
        assert_eq!(interpretar("next", Lingua::Pt), None);
        assert_eq!(interpretar("done", Lingua::Pt), None);
    }

    fn tira(texto: &str, l: Lingua) -> String {
        let mut r = Revisao::nova(texto);
        r.aplicar(&Pedido::TiraVicios, l);
        r.texto()
    }

    #[test]
    fn muletas_em_ingles() {
        assert_eq!(
            tira("It was, you know, a long day.", Lingua::En),
            "It was a long day."
        );
        assert_eq!(tira("I mean, it works.", Lingua::En), "It works.");
        assert_eq!(tira("It was, like, huge.", Lingua::En), "It was huge.");
        assert_eq!(tira("We were, kind of, late.", Lingua::En), "We were late.");
        // "like" como verbo, "kind of" no meio de uma ideia e "you know" como pergunta ficam
        for t in [
            "I like it.",
            "Like, it was good.",
            "Do you know the way?",
            "It is a kind of music I like.",
            "What do you mean, exactly?",
            "She would like to go.",
        ] {
            assert_eq!(tira(t, Lingua::En), t, "{t}");
        }
        // as muletas do português não valem em inglês e vice-versa
        assert_eq!(
            tira("Fui, né, ao mercado.", Lingua::En),
            "Fui, né, ao mercado."
        );
        assert_eq!(
            tira("It was, you know, long.", Lingua::Pt),
            "It was, you know, long."
        );
    }
}
