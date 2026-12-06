//! Trava: confere se a IA não mexeu em números, termos ou no tamanho do texto.
//! Cada lado vira uma lista de números com chave canônica ("25", "3|50" para 3,50 ou 3h50,
//! "ord2" para segundo), mais as leituras que juntam vizinhos ("três" "e" "cinquenta" = 3|50).
//! Na dúvida, recusa: o ditado segue com a limpeza leve e nada se perde.

use crate::dicionario::contem;
use std::collections::HashSet;

#[derive(Debug, PartialEq)]
pub enum Motivo {
    NumeroInventado,
    NumeroPerdido,
    TermoPerdido,
    TamanhoSuspeito,
    Conversa,
    Vazio,
}

/// O que a trava confere, além de a resposta não vir vazia. Cada tarefa da IA tem as suas
/// (`comandos::Tarefa::regras`): um resumo perde números de propósito, uma resposta de e-mail
/// pode abrir com "Claro".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Regras {
    /// Recusa a resposta que abre como assistente ("Claro, aqui está").
    pub conversa: bool,
    /// Recusa número que não estava no original.
    pub inventado: bool,
    /// Recusa quando some um número ou um termo do original.
    pub perdido: bool,
    /// Recusa quando o tamanho muda demais.
    pub tamanho: bool,
}

impl Regras {
    /// Limpeza do ditado: tudo.
    pub const LIMPEZA: Regras = Regras {
        conversa: true,
        inventado: true,
        perdido: true,
        tamanho: true,
    };
    /// Prompt e reescrita: tudo menos o tamanho.
    pub const PROMPT: Regras = Regras {
        tamanho: false,
        ..Regras::LIMPEZA
    };
}

/// Confere uma limpeza (texto ditado -> texto limpo), com a regra de tamanho.
pub fn conferir(original: &str, ia: &str, termos: &[String]) -> Result<(), Motivo> {
    conferir_com(original, ia, termos, Regras::LIMPEZA)
}

/// Confere um prompt: igual a `conferir`, sem a regra de tamanho.
pub fn conferir_prompt(original: &str, ia: &str, termos: &[String]) -> Result<(), Motivo> {
    conferir_com(original, ia, termos, Regras::PROMPT)
}

/// Confere com as regras dadas. Resposta vazia é sempre recusada.
pub fn conferir_com(
    original: &str,
    ia: &str,
    termos: &[String],
    regras: Regras,
) -> Result<(), Motivo> {
    if !ia.contains(char::is_alphanumeric) {
        return Err(Motivo::Vazio);
    }
    let (o, r) = (ler(original), ler(ia));
    if regras.conversa && conversa(&o.toks, &r.toks) {
        return Err(Motivo::Conversa);
    }

    // "segunda-feira" autoriza "segunda": a palavra ordinal já estava no original.
    let palavras_o: HashSet<&str> = o.toks.iter().map(|t| t.palavra.as_str()).collect();
    let ja_dita = |n: &Num| {
        let t = &r.toks[n.ini..n.fim];
        t.len() == 1
            && ordinal(&t[0].palavra).is_some()
            && palavras_o.contains(t[0].palavra.as_str())
    };
    let dito = r.cobertos_por(&o);
    if regras.inventado
        && r.nums
            .iter()
            .zip(&dito)
            .any(|(n, ok)| n.afirma && !ok && !ja_dita(n))
    {
        return Err(Motivo::NumeroInventado);
    }
    let mantido = o.cobertos_por(&r);
    let correcoes = marcadores(&o);
    if regras.perdido
        && (0..o.nums.len())
            .any(|k| o.nums[k].exige && !mantido[k] && !corrigido(&o, k, &mantido, &correcoes))
    {
        return Err(Motivo::NumeroPerdido);
    }

    if regras.perdido {
        let (original_f, ia_f) = (minusculo_sem_acento(original), minusculo_sem_acento(ia));
        for termo in termos {
            let t = minusculo_sem_acento(termo);
            if contem(&original_f, &t) && !contem(&ia_f, &t) {
                return Err(Motivo::TermoPerdido);
            }
        }
    }

    if regras.tamanho {
        let (n, m) = (o.palavras(), r.palavras());
        // Texto curto tem folga para encolher, mas não para virar outro texto.
        // Autocorreção curta descarta metade da fala: piso 0,25.
        let piso = if n <= 12 && !correcoes.is_empty() {
            5
        } else {
            8
        };
        if (n == 0 && m > 0) || (n >= 6 && m * 20 < n * piso) || m * 2 > n.max(6) * 3 {
            return Err(Motivo::TamanhoSuspeito);
        }
    }
    Ok(())
}

/// Minúsculas e sem acento (pronto ou combinante): a forma usada para comparar texto em pt-BR.
pub(crate) fn minusculo_sem_acento(s: &str) -> String {
    s.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| !('\u{300}'..='\u{36f}').contains(c))
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            outro => outro,
        })
        .collect()
}

/// A resposta abre como assistente, e o original não tem essa abertura entre as primeiras palavras?
fn conversa(o: &[Tok], r: &[Tok]) -> bool {
    const ABERTURAS: [(&[&str], bool); 6] = [
        (&["claro"], false),
        (&["aqui", "esta"], false),
        (&["texto", "corrigido"], true),
        (&["segue", "o", "texto"], false),
        // só com pontuação depois: "certo dia", "com certeza vou"
        (&["certo"], true),
        (&["com", "certeza"], true),
    ];
    let bate = |t: &[Tok], a: &[&str]| t.len() >= a.len() && t.iter().zip(a).all(|(t, a)| t.p(a));
    ABERTURAS.iter().any(|(a, pausa)| {
        bate(r, a)
            && (!pausa || r.get(a.len()).is_none_or(|t| t.sep >= 2))
            && !(0..o.len().min(8)).any(|i| bate(&o[i..], a))
    })
}

// ---------- palavras e dígitos ----------

#[derive(Default)]
struct Tok {
    /// O que separa do anterior: 0 só espaço, 1 `-()/+.` colados, 2 vírgula, 3 outra coisa.
    sep: u8,
    palavra: String,
    num: Option<Digitos>,
    romano: Option<usize>,
}

struct Digitos {
    chave: String,
    /// Todos os dígitos, para juntar telefone, CPF e CEP.
    bruto: String,
    /// Valor inteiro, se for inteiro e couber.
    valor: Option<u128>,
    /// Parte decimal de "2,3", para "2,3 mil".
    fracao: String,
    ordinal: bool,
    /// "10k"
    mil: bool,
    /// Marcador de lista no começo da linha ("1. ").
    lista: bool,
}

impl Tok {
    fn p(&self, s: &str) -> bool {
        self.palavra == s
    }
}

fn tokens(s: &str) -> Vec<Tok> {
    let cs: Vec<char> = s.chars().collect();
    let digito = |i: usize| cs.get(i).is_some_and(char::is_ascii_digit);
    let e_letra = |i: usize| {
        cs.get(i)
            .is_some_and(|c| c.is_alphabetic() || ('\u{300}'..='\u{36f}').contains(c))
    };
    let corrida = |mut i: usize| {
        let ini = i;
        while digito(i) {
            i += 1;
        }
        (cs[ini..i].iter().collect::<String>(), i)
    };
    let mut out: Vec<Tok> = Vec::new();
    let mut sep = 0;
    let mut inicio_linha = true;
    let mut i = 0;
    while i < cs.len() {
        let c = cs[i];
        let ini = i;
        if c.is_ascii_digit() {
            let (mut int, mut j) = corrida(i);
            let milhar = int.len() <= 3;
            while milhar
                && cs.get(j) == Some(&'.')
                && digito(j + 1)
                && digito(j + 2)
                && digito(j + 3)
                && !digito(j + 4)
            {
                int.extend(&cs[j + 1..j + 4]);
                j += 4;
            }
            // "12.05.2024" e "1,2,3" não são decimais
            let solto =
                |sinal: char| !(ini >= 2 && cs[ini - 1] == sinal && cs[ini - 2].is_ascii_digit());
            let mut fracao = String::new();
            let mut hora = false;
            match cs.get(j) {
                Some(&sinal @ (',' | '.')) if digito(j + 1) && solto(sinal) => {
                    let (f, k) = corrida(j + 1);
                    if !(cs.get(k) == Some(&sinal) && digito(k + 1)) {
                        (fracao, j) = (f, k);
                    }
                }
                Some(&sinal @ (':' | 'h' | 'H')) if int.len() <= 2 => {
                    let (f, k) = corrida(j + 1);
                    if f.len() == 2 && !e_hora_colada(&cs, k) {
                        (fracao, hora, j) = (f, true, k);
                    } else if sinal != ':' && !digito(j + 1) && !e_letra(j + 1) {
                        j += 1; // "15h"
                    }
                }
                _ => {}
            }
            let ordinal = matches!(cs.get(j), Some('º' | 'ª'));
            let mil = matches!(cs.get(j), Some('k' | 'K')) && !e_letra(j + 1);
            let lista = inicio_linha
                && matches!(cs.get(j), Some('.' | ')'))
                && cs.get(j + 1).is_some_and(|c| c.is_whitespace());
            if ordinal || mil {
                j += 1;
            }
            let chave = chave(&int, &fracao);
            out.push(Tok {
                sep,
                num: Some(Digitos {
                    bruto: format!("{int}{fracao}"),
                    valor: if chave.contains('|') || int.len() > 18 {
                        None
                    } else {
                        chave.parse().ok()
                    },
                    fracao: if hora { String::new() } else { fracao },
                    chave,
                    ordinal,
                    mil,
                    lista,
                }),
                ..Tok::default()
            });
            i = j;
        } else if e_letra(i) {
            while e_letra(i) {
                i += 1;
            }
            let palavra: String = cs[ini..i].iter().collect();
            let romano = romano(&palavra)
                .filter(|_| i - ini > 1 || out.last().is_some_and(|t| t.p("seculo")));
            out.push(Tok {
                sep,
                palavra: minusculo_sem_acento(&palavra),
                romano,
                ..Tok::default()
            });
        } else {
            sep = sep.max(match c {
                '.' if cs.get(i + 1).is_none_or(|c| c.is_whitespace()) => 3,
                '-' | '(' | ')' | '/' | '+' | '.' => 1,
                ',' => 2,
                '\n' => 3,
                c if c.is_whitespace() => 0,
                _ => 3,
            });
            inicio_linha = c == '\n' || inicio_linha && c.is_whitespace();
            i += 1;
            continue;
        }
        sep = 0;
        inicio_linha = false;
    }
    out
}

/// "15:30:45" e "3:305" não são hora:minuto simples.
fn e_hora_colada(cs: &[char], k: usize) -> bool {
    matches!(cs.get(k), Some(':')) && cs.get(k + 1).is_some_and(char::is_ascii_digit)
}

/// Chave canônica: sem zero à esquerda; fração com duas casas ou mais, ausente se for zero.
fn chave(int: &str, fracao: &str) -> String {
    let int = match int.trim_start_matches('0') {
        "" => "0",
        n => n,
    };
    let mut f = fracao.trim_end_matches('0').to_string();
    if f.is_empty() {
        return int.to_string();
    }
    while f.len() < 2 {
        f.push('0');
    }
    format!("{int}|{f}")
}

/// Romano maiúsculo e bem formado até 39.
fn romano(s: &str) -> Option<usize> {
    if s.len() > 6 || !s.chars().all(|c| "IVX".contains(c)) {
        return None;
    }
    const U: [&str; 10] = ["", "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX"];
    (1..40).find(|n| format!("{}{}", "X".repeat(n / 10), U[n % 10]) == s)
}

// ---------- números ----------

struct Num {
    chave: String,
    /// Dígitos para juntar em sequência ditada; vazio se não entra.
    bruto: String,
    ini: usize,
    fim: usize,
    /// No original: sumir é perda. (artigo "um", "segunda", "meia" não exigem)
    exige: bool,
    /// Na IA: aparecer sem ter sido dito é invenção.
    afirma: bool,
}

#[derive(Default)]
struct Lido {
    toks: Vec<Tok>,
    nums: Vec<Num>,
    /// Outras leituras: (chave, primeiro e último número que ela cobre).
    juntos: Vec<(String, usize, usize)>,
    todas: HashSet<String>,
}

impl Lido {
    /// Para cada número daqui, se ele (ou uma leitura que o inclui) existe em `b`.
    fn cobertos_por(&self, b: &Lido) -> Vec<bool> {
        let mut ok: Vec<bool> = self
            .nums
            .iter()
            .map(|n| b.todas.contains(&n.chave))
            .collect();
        for (chave, de, ate) in &self.juntos {
            if b.todas.contains(chave) {
                ok[*de..=*ate].fill(true);
            }
        }
        ok
    }

    /// Palavras do texto, com cada sequência de números valendo uma.
    fn palavras(&self) -> usize {
        let mut trechos: Vec<(usize, usize)> = self
            .nums
            .iter()
            .map(|n| (n.ini, n.fim))
            .chain(
                self.juntos
                    .iter()
                    .map(|j| (self.nums[j.1].ini, self.nums[j.2].fim)),
            )
            .collect();
        trechos.sort_unstable();
        let (mut fora, mut n, mut fim) = (0, 0, 0);
        for (a, b) in trechos {
            // encostado no anterior é a mesma sequência
            if a > fim || n == 0 {
                fora += a - fim;
                n += 1;
            }
            fim = fim.max(b);
        }
        fora + self.toks.len() - fim + n
    }

    fn poe(&mut self, chave: String, bruto: String, ini: usize, fim: usize, forte: bool) {
        self.nums.push(Num {
            chave,
            bruto,
            ini,
            fim,
            exige: forte,
            afirma: forte,
        });
    }

    /// Outra leitura do último número.
    fn junta(&mut self, chave: String) {
        let k = self.nums.len() - 1;
        self.juntos.push((chave, k, k));
    }

    /// `toks[i..]` começa com estas palavras, só com espaço entre elas e o que vem antes?
    fn seq(&self, i: usize, ps: &[&str]) -> bool {
        self.toks.len() >= i + ps.len()
            && ps.iter().zip(&self.toks[i..]).all(|(p, t)| t.p(p))
            && self.toks[i..i + ps.len()].iter().all(|t| t.sep == 0)
    }
}

fn pequeno(p: &str) -> Option<u128> {
    Some(match p {
        "zero" => 0,
        "um" | "uma" => 1,
        "dois" | "duas" => 2,
        "tres" => 3,
        "quatro" => 4,
        "cinco" => 5,
        "seis" => 6,
        "sete" => 7,
        "oito" => 8,
        "nove" => 9,
        "dez" => 10,
        "onze" => 11,
        "doze" => 12,
        "treze" => 13,
        "quatorze" | "catorze" => 14,
        "quinze" => 15,
        "dezesseis" | "dezasseis" => 16,
        "dezessete" | "dezassete" => 17,
        "dezoito" => 18,
        "dezenove" | "dezanove" => 19,
        "vinte" => 20,
        "trinta" => 30,
        "quarenta" => 40,
        "cinquenta" => 50,
        "sessenta" => 60,
        "setenta" => 70,
        "oitenta" => 80,
        "noventa" => 90,
        "cem" | "cento" => 100,
        "duzentos" | "duzentas" => 200,
        "trezentos" | "trezentas" => 300,
        "quatrocentos" | "quatrocentas" => 400,
        "quinhentos" | "quinhentas" => 500,
        "seiscentos" | "seiscentas" => 600,
        "setecentos" | "setecentas" => 700,
        "oitocentos" | "oitocentas" => 800,
        "novecentos" | "novecentas" => 900,
        _ => return None,
    })
}

/// (valor, só conta como ordinal): "segunda" e "quarto" não valem 2 e 4 fora de "2ª" e "4º".
fn ordinal(p: &str) -> Option<(u32, bool)> {
    let tronco = p.strip_suffix('s').unwrap_or(p);
    let tronco = tronco.strip_suffix(['o', 'a'])?;
    Some(match tronco {
        "primeir" => (1, false),
        "segund" => (2, true),
        "terceir" => (3, false),
        "quart" => (4, true),
        "quint" => (5, true),
        "sext" => (6, true),
        "setim" => (7, false),
        "oitav" => (8, false),
        "non" => (9, false),
        "decim" => (10, false),
        "vigesim" => (20, false),
        "trigesim" => (30, false),
        "quadragesim" => (40, false),
        "quinquagesim" => (50, false),
        "sexagesim" => (60, false),
        "septuagesim" | "setuagesim" => (70, false),
        "octogesim" => (80, false),
        "nonagesim" => (90, false),
        "centesim" => (100, false),
        _ => return None,
    })
}

const MESES: [&str; 12] = [
    "janeiro",
    "fevereiro",
    "marco",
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

fn escala(t: &[Tok], i: usize) -> Option<u128> {
    let x = t.get(i).filter(|x| x.sep == 0)?;
    let apos_digito = i > 0 && t[i - 1].num.is_some();
    Some(match x.palavra.as_str() {
        "mil" => 1_000,
        "milhao" | "milhoes" => 1_000_000,
        "mi" if apos_digito => 1_000_000,
        "bilhao" | "bilhoes" => 1_000_000_000,
        "bi" if apos_digito => 1_000_000_000,
        "trilhao" | "trilhoes" => 1_000_000_000_000,
        _ => return None,
    })
}

/// Pula um "e" ligado por espaço. Devolve (posição seguinte, tinha "e").
fn pula_e(t: &[Tok], i: usize) -> (usize, bool) {
    let tem = t.get(i).is_some_and(|x| x.sep == 0 && x.p("e"));
    (i + usize::from(tem), tem)
}

/// Um grupo até 999 por extenso, ou um inteiro em dígitos: (valor, fim).
fn grupo(t: &[Tok], i: usize) -> Option<(u128, usize)> {
    if let Some(d) = &t.get(i)?.num {
        return Some((d.valor.filter(|_| !d.ordinal && !d.lista)?, i + 1));
    }
    let mut valor = pequeno(&t[i].palavra)?;
    let mut menor = if t[i].p("cem") { 0 } else { valor };
    let mut fim = i + 1;
    loop {
        let (k, com_e) = pula_e(t, fim);
        let Some(x) = t.get(k).filter(|x| x.sep == 0) else {
            break;
        };
        let cabe = match pequeno(&x.palavra) {
            None | Some(0) => None,
            Some(1) if !com_e => None, // "vinte um dia": artigo
            Some(v) if menor >= 100 && v < 100 => Some(v),
            Some(v) if (20..100).contains(&menor) && v < 10 => Some(v),
            _ => None,
        };
        let Some(v) = cabe else { break };
        valor += v;
        menor = v;
        fim = k + 1;
    }
    Some((valor, fim))
}

/// Número completo com escalas: (valor, última escala, fim). "um/uma" sozinho não é número aqui.
fn numero(t: &[Tok], i: usize) -> Option<(u128, u128, usize)> {
    let um = |k: usize| t[k].p("um") || t[k].p("uma");
    let (mut g, mut fim) = if t[i].p("mil") { (1, i) } else { grupo(t, i)? };
    // "cinco por cento" não é 100; "por cento e vinte reais" é 120
    if t[i].p("cento") && g == 100 && i > 0 && t[i - 1].p("por") {
        return None;
    }
    if fim == i {
        // "mil" abre o número, mesmo depois de vírgula
    } else if um(i) && escala(t, fim).is_none() {
        return None;
    }
    let mut total = 0;
    let mut limite = 1;
    loop {
        let s = if fim == i {
            1_000
        } else {
            match escala(t, fim) {
                Some(s) => s,
                None => {
                    total += g;
                    break;
                }
            }
        };
        total += g * s;
        limite = s;
        fim += 1;
        let (k, com_e) = pula_e(t, fim);
        if t.get(k).is_none_or(|x| x.sep > 0) {
            break;
        }
        let Some((g2, fim2)) = (if t[k].p("mil") {
            Some((1, k))
        } else {
            grupo(t, k)
        }) else {
            break;
        };
        let cabe = match escala(t, fim2) {
            Some(s2) => s2 < limite && g2 < 1_000,
            None => g2 < limite && g2 < 1_000 && (com_e || !um(k)),
        };
        if !cabe {
            break;
        }
        (g, fim) = (g2, fim2);
    }
    Some((total, limite, fim))
}

fn ler(s: &str) -> Lido {
    let mut l = Lido {
        toks: tokens(s),
        ..Lido::default()
    };
    let mut i = 0;
    while i < l.toks.len() {
        i = ler_um(&mut l, i).unwrap_or(i + 1);
    }
    // Lista que a IA numerou (1., 2., ...) não é número inventado.
    let itens: Vec<usize> = (0..l.nums.len())
        .filter(|&k| {
            let t = &l.toks[l.nums[k].ini];
            t.num.as_ref().is_some_and(|d| d.lista)
        })
        .collect();
    let em_ordem = itens
        .iter()
        .enumerate()
        .all(|(n, &k)| l.nums[k].chave == (n + 1).to_string());
    if itens.len() >= 2 && em_ordem {
        for k in itens {
            l.nums[k].afirma = false;
        }
    }
    pares(&mut l);
    sequencias(&mut l);
    l.todas = l.nums.iter().map(|n| n.chave.clone()).collect();
    l.todas.extend(l.juntos.iter().map(|j| j.0.clone()));
    l
}

/// Lê o número que começa em `i`, se houver, e devolve onde ele termina.
fn ler_um(l: &mut Lido, i: usize) -> Option<usize> {
    let t = &l.toks[i];
    let p = t.palavra.as_str();

    // dígitos que não entram em extenso: decimal, hora, ordinal, item de lista, número enorme
    if let Some(d) = &t.num {
        if d.valor.is_none() || d.ordinal || d.mil || d.lista {
            let (chave, bruto, ordinal, mil) = (d.chave.clone(), d.bruto.clone(), d.ordinal, d.mil);
            if let Some(v) = escala(&l.toks, i + 1).and_then(|s| decimal_vezes(d, s)) {
                l.poe(v.to_string(), v.to_string(), i, i + 2, true);
                return Some(i + 2);
            }
            let vezes_mil = decimal_vezes(d, 1_000).filter(|_| mil);
            l.poe(chave.clone(), bruto, i, i + 1, true);
            if ordinal {
                l.junta(format!("ord{chave}"));
            }
            if let Some(v) = vezes_mil {
                // "10k" é dez mil, nunca 10
                if let Some(n) = l.nums.last_mut() {
                    n.chave = v.to_string();
                }
            }
            return Some(i + 1);
        }
    }
    if let Some((v, fim)) = virgula_falada(&l.toks, i) {
        l.poe(v.to_string(), v.to_string(), i, fim, true);
        return Some(fim);
    }
    if let Some((v, escala, fim)) = numero(&l.toks, i) {
        return Some(com_metade(l, v, escala, i, fim, true));
    }
    let prox = |p: &str| l.toks.get(i + 1).is_some_and(|t| t.sep <= 1 && t.p(p));
    match p {
        "um" | "uma" => return Some(com_metade(l, 1, 1, i, i + 1, false)),
        "meio" if prox("dia") => return Some(com_metade(l, 12, 1, i, i + 2, false)),
        "meia" if prox("noite") => {
            let fim = com_metade(l, 0, 1, i, i + 2, false);
            l.junta("24".into());
            return Some(fim);
        }
        "meia" if prox("hora") => {
            l.poe("30".into(), String::new(), i, i + 1, true);
            return Some(i + 1);
        }
        "meia" => {
            l.poe("meia".into(), "6".into(), i, i + 1, false);
            return Some(i + 1);
        }
        "terco" | "tercos" => {
            l.poe("3".into(), String::new(), i, i + 1, false);
            return Some(i + 1);
        }
        _ => {}
    }
    if let Some((mut v, mut ambiguo)) = ordinal(p) {
        if prox("feira") {
            return Some(i + 1); // dia da semana
        }
        let mut fim = i + 1;
        while let Some((v2, _)) = l
            .toks
            .get(fim)
            .filter(|t| t.sep <= 1)
            .and_then(|t| ordinal(&t.palavra))
        {
            let cabe = (v % 100 == 0 && v2 < 100) || (v % 10 == 0 && v2 < 10);
            if !cabe {
                break;
            }
            v += v2;
            ambiguo = false;
            fim += 1;
        }
        l.poe(format!("ord{v}"), String::new(), i, fim, !ambiguo && v != 1);
        // trocar "primeiro" por "segundo" é invenção, mesmo que sumir com ele não seja perda
        if let Some(n) = l.nums.last_mut() {
            n.afirma = true;
        }
        if !ambiguo {
            l.junta(v.to_string());
        }
        return Some(fim);
    }
    if let Some(m) = MESES.iter().position(|m| *m == p) {
        // só em data: "cinco de março"
        let em_data =
            i > 0 && l.toks[i - 1].p("de") && l.nums.last().is_some_and(|n| n.fim == i - 1);
        if em_data {
            l.poe((m + 1).to_string(), String::new(), i, i + 1, false);
        }
        return Some(i + 1);
    }
    let r = t.romano?;
    l.poe(r.to_string(), String::new(), i, i + 1, false);
    Some(i + 1)
}

/// "dois vírgula cinco milhões" é um número só: 2500000.
fn virgula_falada(t: &[Tok], i: usize) -> Option<(u128, usize)> {
    let (int, f) = grupo(t, i)?;
    t.get(f).filter(|x| x.sep == 0 && x.p("virgula"))?;
    t.get(f + 1).filter(|x| x.sep == 0)?;
    let (frac, fim) = grupo(t, f + 1)?;
    let s = escala(t, fim)?;
    if frac >= s {
        return None;
    }
    let casas = 10u128.pow(frac.to_string().len() as u32);
    Some((int * s + frac * s / casas, fim + 1))
}

/// "2,3" com escala mil = 2300. Também serve a inteiros ("10k").
fn decimal_vezes(d: &Digitos, escala: u128) -> Option<u128> {
    if d.bruto.len() > 18 || (d.fracao.is_empty() && d.valor.is_none()) {
        return None;
    }
    let casas = 10u128.pow(d.fracao.len() as u32);
    let v = d.bruto.parse::<u128>().ok()? * escala;
    v.is_multiple_of(casas).then_some(v / casas)
}

/// Põe o número `v` e, se a fala segue com "e meio/meia", soma a metade. Devolve o fim.
fn com_metade(l: &mut Lido, v: u128, escala: u128, ini: usize, fim: usize, forte: bool) -> usize {
    let unidade = l.toks.get(fim).is_some_and(|t| {
        t.sep == 0 && matches!(&*t.palavra, "hora" | "horas" | "h" | "real" | "reais")
    });
    let e = fim + usize::from(unidade);
    let meio = l.seq(e, &["e", "meio"]);
    let meia = l.seq(e, &["e", "meia"])
        && !l
            .toks
            .get(e + 2)
            .is_some_and(|t| t.p("duzia") || t.p("noite") || t.p("hora"));
    if !(meio || meia) {
        let bruto = v.to_string();
        // dígitos ditados em extenso ou escritos: mantém o zero à esquerda do que foi escrito
        let bruto = match &l.toks[ini].num {
            Some(d) if fim == ini + 1 => d.bruto.clone(),
            _ if matches!(&*l.toks[ini].palavra, "meio" | "meia") => String::new(),
            _ => bruto,
        };
        l.poe(v.to_string(), bruto, ini, fim, forte);
        tarde(l, fim);
        return fim;
    }
    let fim = e + 2;
    if escala > 1 {
        l.poe((v + escala / 2).to_string(), String::new(), ini, fim, true);
    } else if meio {
        l.poe(format!("{v}|50"), String::new(), ini, fim, true);
    } else {
        l.poe(format!("{v}|meia"), String::new(), ini, fim, true);
        l.junta(format!("{v}|30"));
        l.junta(format!("{v}|50"));
        if tarde(l, fim) {
            l.junta(format!("{}|30", v + 12));
        }
    }
    fim
}

fn da_tarde(l: &Lido, fim: usize) -> bool {
    let k = fim
        + usize::from(
            l.toks
                .get(fim)
                .is_some_and(|t| matches!(&*t.palavra, "h" | "hora" | "horas" | "minutos")),
        );
    l.seq(k, &["da", "tarde"]) || l.seq(k, &["da", "noite"])
}

/// "três da tarde" também é 15.
fn tarde(l: &mut Lido, fim: usize) -> bool {
    let n = l.nums[l.nums.len() - 1].chave.clone();
    let hora = n.split('|').next().and_then(|h| h.parse::<u32>().ok());
    match hora {
        Some(h) if (1..12).contains(&h) && da_tarde(l, fim) => {
            let resto = &n[n.find('|').unwrap_or(n.len())..];
            l.junta(format!("{}{resto}", h + 12));
            true
        }
        _ => false,
    }
}

/// Leituras de dois números vizinhos: "três e cinquenta", "quinze horas e trinta",
/// "três vírgula zero cinco", "dez para as três", "cinquenta centavos".
fn pares(l: &mut Lido) {
    let mut novos = Vec::new();
    for k in 0..l.nums.len() {
        let a = &l.nums[k];
        let (Ok(va), da_vez) = (a.chave.parse::<u64>(), &l.toks[a.fim..]) else {
            // "3:30 da tarde"
            if let Some((h, m)) = a.chave.split_once('|') {
                if let Ok(h @ 1..=11) = h.parse::<u32>() {
                    if m != "meia" && da_tarde(l, a.fim) {
                        novos.push((format!("{}|{m}", h + 12), k, k));
                    }
                }
            }
            continue;
        };
        if va < 100
            && da_vez
                .first()
                .is_some_and(|t| t.sep == 0 && t.p("centavos"))
        {
            novos.push((chave("0", &format!("{va:02}")), k, k));
        }
        let Some(b) = l.nums.get(k + 1) else { continue };
        let meio = &l.toks[a.fim..b.ini];
        if meio.is_empty() || meio.len() > 2 || l.toks[a.fim..=b.ini].iter().any(|t| t.sep > 0) {
            continue;
        }
        let Ok(vb) = b.chave.parse::<u64>() else {
            continue;
        };
        let m: Vec<&str> = meio.iter().map(|t| t.palavra.as_str()).collect();
        match m.as_slice() {
            ["e" | "h" | "horas" | "hora"]
            | ["reais" | "real" | "horas" | "hora" | "h" | "dolares" | "dolar" | "euros" | "euro", "e"]
                if vb < 100 =>
            {
                novos.push((chave(&va.to_string(), &format!("{vb:02}")), k, k + 1));
                if (1..12).contains(&va) && da_tarde(l, b.fim) {
                    novos.push((chave(&(va + 12).to_string(), &format!("{vb:02}")), k, k + 1));
                }
            }
            ["virgula" | "ponto"] if !b.bruto.is_empty() => {
                // "vírgula um quatro": algarismo por algarismo
                let mut f = b.bruto.clone();
                let mut ate = k + 1;
                while let Some(n) = l.nums.get(ate + 1) {
                    let colado = n.ini == l.nums[ate].fim && l.toks[n.ini].sep == 0;
                    if !(colado && n.bruto.len() == 1 && f.len() < 12) {
                        break;
                    }
                    f.push_str(&n.bruto);
                    ate += 1;
                }
                novos.push((chave(&va.to_string(), &f), k, ate));
            }
            ["para" | "pra" | "pras"] | ["para" | "pra", "as" | "a"]
                if (1..60).contains(&va) && (1..=24).contains(&vb) =>
            {
                let h = if vb == 1 { 12 } else { vb - 1 };
                novos.push((chave(&h.to_string(), &format!("{:02}", 60 - va)), k, k + 1));
            }
            _ => {}
        }
    }
    l.juntos.extend(novos);
}

/// Telefone, CPF e afins: números seguidos também valem juntos ("nove oito sete..." = 987...).
fn sequencias(l: &mut Lido) {
    let mut de = 0;
    while de < l.nums.len() {
        let mut ate = de;
        let mut virgula = false;
        while let Some(n) = l.nums.get(ate + 1) {
            let sep = l.toks[n.ini].sep;
            if n.ini != l.nums[ate].fim || sep > 2 || n.bruto.is_empty() {
                break;
            }
            virgula |= sep == 2;
            ate += 1;
        }
        if ate > de && !l.nums[de].bruto.is_empty() {
            let tudo: String = l.nums[de..=ate].iter().map(|n| n.bruto.as_str()).collect();
            // curto demais seria coincidência: "dois três" não é 23
            if tudo.len() >= if virgula { 6 } else { 4 } {
                l.juntos.push((chave(&tudo, ""), de, ate));
            }
        }
        de = ate + 1;
    }
}

// ---------- autocorreção ----------

/// Onde o falante se corrige ("às 5, não, às 6"). "não" e "melhor" comuns não contam.
fn marcadores(l: &Lido) -> Vec<usize> {
    let mut comeca_num = vec![false; l.toks.len() + 4];
    for n in &l.nums {
        comeca_num[n.ini] = true;
    }
    let mut out = Vec::new();
    for (i, t) in l.toks.iter().enumerate() {
        let pausa_antes = t.sep >= 2 || i == 0;
        let apos_num = i > 0 && l.nums.binary_search_by(|n| n.fim.cmp(&i)).is_ok();
        let pausa_depois = l.toks.get(i + 1).is_none_or(|t| t.sep >= 2);
        let num_logo = comeca_num[i + 1..=i + 3].contains(&true);
        let vale = match t.palavra.as_str() {
            "nao" => (pausa_antes || apos_num) && (pausa_depois || num_logo),
            "melhor" => {
                (i > 0 && l.toks[i - 1].p("ou")) || (pausa_antes && (pausa_depois || num_logo))
            }
            "digo" => pausa_antes || num_logo,
            "alias" => true,
            "na" => l.seq(i + 1, &["verdade"]),
            "quer" => l.seq(i + 1, &["dizer"]),
            "desculpa" | "desculpe" | "perdao" | "corrigindo" | "minto" | "opa" => pausa_antes,
            _ => false,
        };
        if vale {
            out.push(i);
        }
    }
    out
}

/// O número `k` do original foi corrigido pelo próprio falante?
fn corrigido(l: &Lido, k: usize, mantido: &[bool], marcadores: &[usize]) -> bool {
    const ALCANCE: usize = 12;
    let n = &l.nums[k];
    let m = marcadores.partition_point(|&m| m < n.fim);
    if marcadores.get(m).is_some_and(|&m| m - n.fim <= ALCANCE) {
        return true;
    }
    // "são 6, e não 5": o negado pode sair se o afirmado ficou
    let Some(ant) = k.checked_sub(1) else {
        return false;
    };
    (n.ini.saturating_sub(2)..n.ini).any(|p| {
        p > l.nums[ant].fim.saturating_sub(1)
            && l.toks[p].p("nao")
            && l.toks[p + 1].sep == 0
            && (l.toks[p].sep >= 2 || l.toks[p - 1].p("e"))
            && mantido[ant]
    })
}

#[cfg(test)]
mod testes {
    use super::*;

    fn ok(original: &str, ia: &str) {
        assert_eq!(
            conferir(original, ia, &[]),
            Ok(()),
            "{original:?} -> {ia:?}"
        );
    }

    fn motivo(original: &str, ia: &str) -> Motivo {
        conferir(original, ia, &[]).expect_err("deveria bloquear")
    }

    fn termos(t: &[&str]) -> Vec<String> {
        t.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn numero_por_extenso_bate_com_digito() {
        ok("tenho vinte e cinco anos", "Tenho 25 anos.");
        ok("são vinte e um", "São 21.");
        ok("mil e duzentos reais", "R$ 1.200");
        ok("dois milhões de pessoas", "2.000.000 de pessoas");
        ok("dois mil e trezentos", "2300");
    }

    #[test]
    fn dinheiro_e_horario() {
        ok("R$ 3,50", "três reais e cinquenta centavos");
        ok("às 15h30", "às 15:30");
        ok("quinze e trinta", "15h30");
    }

    #[test]
    fn um_uma_artigo_nao_conta() {
        ok("eu tenho um carro", "Eu tenho carro.");
        ok("uma pessoa chegou", "Uma pessoa chegou.");
        ok("chegou um dia de sol", "Chegou dia de sol.");
    }

    #[test]
    fn numero_inventado_bloqueia() {
        assert_eq!(motivo("vou às 5", "vou às 6"), Motivo::NumeroInventado);
        assert_eq!(motivo("custa 10", "custa 100"), Motivo::NumeroInventado);
    }

    #[test]
    fn numero_perdido_bloqueia_sem_marcador() {
        assert_eq!(
            motivo("são 25 pessoas", "são pessoas"),
            Motivo::NumeroPerdido
        );
    }

    #[test]
    fn autocorrecao_pode_remover_numero() {
        ok("às 5, não, às 6", "às 6");
        ok("são 5, aliás, 6 pessoas", "são 6 pessoas");
        ok("custa 10, quer dizer, 12", "custa 12");
    }

    #[test]
    fn dois_e_dois_nao_e_quatro() {
        assert_eq!(
            motivo("dois e dois são quatro", "dois e dois são cinco"),
            Motivo::NumeroInventado
        );
        ok("dois e dois são quatro", "2 e 2 são 4");
    }

    #[test]
    fn termo_que_some_bloqueia() {
        let t = termos(&["Pix"]);
        assert_eq!(
            conferir("mande o pix agora", "mande o dinheiro agora", &t),
            Err(Motivo::TermoPerdido)
        );
        assert_eq!(
            conferir("mande o pix agora", "mande o PIX agora", &t),
            Ok(())
        );
        assert_eq!(conferir("mande o dinheiro", "mande o dinheiro", &t), Ok(()));
    }

    #[test]
    fn tamanho_suspeito_so_em_texto_longo() {
        let longo = "uma frase bem longa com várias palavras aqui";
        assert_eq!(conferir(longo, "ok", &[]), Err(Motivo::TamanhoSuspeito));
        let curto = "oi tudo bem";
        assert_eq!(conferir(curto, "oi tudo bem agora mesmo sim", &[]), Ok(()));
    }

    #[test]
    fn tamanho_muito_maior_e_suspeito() {
        let orig = "vou ao mercado comprar pão amanhã";
        let ia = "eu vou ao mercado comprar pão e também leite queijo café e frutas agora";
        assert_eq!(conferir(orig, ia, &[]), Err(Motivo::TamanhoSuspeito));
    }

    #[test]
    fn prompt_nao_checa_tamanho() {
        let longo = "uma frase bem longa com várias palavras aqui";
        assert_eq!(conferir_prompt(longo, "ok", &[]), Ok(()));
        assert_eq!(conferir(longo, "ok", &[]), Err(Motivo::TamanhoSuspeito));
    }

    #[test]
    fn conversa_de_assistente_bloqueia() {
        assert_eq!(
            conferir(
                "preciso de ajuda com a prova",
                "Claro! Aqui está a versão revisada.",
                &[]
            ),
            Err(Motivo::Conversa)
        );
        assert_eq!(
            conferir("vou sim", "Certo, vou sim.", &[]),
            Err(Motivo::Conversa)
        );
        assert_eq!(
            conferir("aqui está o livro", "Aqui está o livro.", &[]),
            Ok(())
        );
    }

    #[test]
    fn conversa_quando_original_tambem_comeca_assim_passa() {
        ok("claro que sim eu vou", "Claro, eu vou.");
    }

    #[test]
    fn vinte_e_uma_e_21() {
        ok("vinte e uma pessoas", "21 pessoas");
        ok("cento e cinquenta mil", "150.000");
        ok("um milhão de reais", "1.000.000 de reais");
    }

    #[test]
    fn termo_ausente_no_original_nao_bloqueia() {
        let t = termos(&["Pix"]);
        assert_eq!(conferir("mande o dinheiro", "mande o dinheiro", &t), Ok(()));
    }

    #[test]
    fn numero_novo_sem_marcador_e_inventado_mesmo_com_texto_igual() {
        assert_eq!(motivo("ok", "ok 7"), Motivo::NumeroInventado);
    }

    #[test]
    fn saida_vazia_bloqueia() {
        assert_eq!(conferir("oi tudo bem", "   ", &[]), Err(Motivo::Vazio));
    }

    #[test]
    fn texto_hostil_nao_panica() {
        let _ = conferir(
            "ação 1.2345.6 ✨ 99999999999999999999999999999999999999999999",
            "ação 2",
            &[],
        );
        let _ = conferir("mil mil mil e e e um", "1.", &[]);
        let _ = conferir("", "x", &[]);
        let _ = conferir_prompt("é\u{301}", "\u{301}", &termos(&["ç"]));
    }
}

#[cfg(test)]
mod auditoria {
    use super::*;
    use Motivo::*;

    const OK: &[(&str, &str)] = &[
        ("vinte e cinco pães", "25 pães"),
        ("25 pães", "vinte e cinco pães"),
        ("mil e duzentos reais", "R$ 1.200"),
        ("mil e duzentos reais", "R$ 1.200,00"),
        ("dois mil e trezentos", "2.300"),
        ("dois mil e trezentos", "2 mil e 300"),
        ("dois mil e trezentos", "2,3 mil"),
        ("2 mil e 300 reais", "R$ 2.300,00"),
        ("dois milhões e meio", "2,5 milhões"),
        ("dois milhões e trezentos mil", "2.300.000"),
        ("um milhão de pessoas", "1 milhão de pessoas"),
        ("um milhão de pessoas", "1.000.000 de pessoas"),
        ("dez mil seguidores", "10k seguidores"),
        ("cinco mil e dois mil", "5.000 e 2.000"),
        ("mil novecentos e noventa e oito", "1998"),
        ("nasci em mil novecentos e noventa e oito", "Nasci em 1998."),
        ("dois mil e vinte e quatro", "2024"),
        ("vinte vinte e quatro", "2024"),
        ("três reais e cinquenta centavos", "R$ 3,50"),
        ("três e cinquenta", "R$ 3,50"),
        ("R$ 3,50", "3 reais e 50 centavos"),
        ("cinquenta centavos", "R$ 0,50"),
        ("três vírgula cinco por cento", "3,5%"),
        ("três vírgula zero cinco", "3,05"),
        ("três e meio", "3,5"),
        ("quinze e trinta", "15h30"),
        ("quinze e trinta", "15:30"),
        ("às 15h30", "às 15:30"),
        ("às quinze horas e trinta minutos", "às 15h30min"),
        ("às três e meia", "às 3h30"),
        ("às três e meia da tarde", "às 15h30"),
        ("às três da tarde", "às 15h"),
        ("às 15h", "às 15:00"),
        ("dez para as três", "2h50"),
        ("ao meio-dia", "às 12h"),
        ("meia-noite", "0h"),
        ("às 5, não, às 6", "às 6"),
        ("às cinco, não, às seis", "às 6"),
        ("às cinco não às seis", "Às seis."),
        ("marca às cinco quer dizer às seis", "Marca às 6."),
        ("às cinco, ou melhor, às seis", "Às 6"),
        ("às 5, digo, 6", "Às 6"),
        ("são 5, aliás, 6", "São 6"),
        ("são 5, na verdade 6", "São 6"),
        ("são 6, e não 5", "São 6"),
        ("um problema", "problema"),
        ("um problema", "1 problema"),
        ("tem uma coisa", "Tem coisa"),
        ("problema", "um problema"),
        ("trinta e um", "31"),
        ("cento e um", "101"),
        ("primeiro lugar", "1º lugar"),
        ("segunda vez", "2ª vez"),
        ("1º lugar", "Primeiro lugar"),
        ("décimo primeiro andar", "11º andar"),
        ("vigésima terceira edição", "23ª edição"),
        ("capítulo terceiro", "capítulo 3"),
        ("na segunda-feira", "Na segunda."),
        ("segundo ele deu certo", "De acordo com ele, deu certo."),
        ("dia primeiro de março", "1º de março"),
        ("cinco de março de 2024", "05/03/2024"),
        ("12/05/2024", "12 de maio de 2024"),
        ("2024-05-12", "12/05/2024"),
        ("século vinte e um", "século XXI"),
        ("cem por cento", "100%"),
        ("paguei por cento e vinte reais", "Paguei por R$ 120."),
        ("mil e uma noites", "1001 noites"),
        ("um milhão e meio de reais", "R$ 1,5 milhão"),
        ("uma e meia da tarde", "13h30"),
        ("às três e quinze da tarde", "às 15:15"),
        ("à uma da tarde", "às 13h"),
        ("oito e meia da noite", "20h30"),
        ("3:30 da tarde", "15h30"),
        ("dez reais", "R$ 10,00"),
        ("R$ 1.234.567,89", "R$ 1234567,89"),
        ("dois vírgula cinco milhões", "2,5 milhões"),
        ("dois terços", "2/3"),
        ("cinco quilos", "5kg"),
        ("19 de dezembro de 2025", "19/12/2025"),
        ("primeiro de janeiro", "01/01"),
        ("entre 10 e 20", "de dez a vinte"),
        ("uma hora e meia", "1h30"),
        ("uma hora e trinta minutos", "1h30min"),
        ("nota nove e meio", "Nota 9,5."),
        ("vou às cinco, desculpa, às seis", "Vou às seis."),
        ("tenho cinco, não, espera, seis gatos", "Tenho 6 gatos."),
        ("mil reais", "R$ 1.000"),
        ("sete e quarenta e cinco", "7h45"),
        ("vinte e duas e quinze", "22:15"),
        ("trinta e dois vinte e cinco", "3225"),
        (
            "cento e vinte e três mil quatrocentos e cinquenta e seis",
            "123.456",
        ),
        ("duas mil e quinhentas pessoas", "2500 pessoas"),
        ("versão 2.0", "versão 2.0"),
        ("tre\u{302}s casas", "3 casas"),
        ("o um por cento", "O 1%"),
    ];

    const RUINS: &[(&str, &str, Motivo)] = &[
        ("são 25 pães", "São 26 pães", NumeroInventado),
        ("pães", "1 pão", NumeroInventado),
        ("são vinte e cinco", "São vinte e seis", NumeroInventado),
        ("custa R$ 3,50", "Custa R$ 35,00", NumeroInventado),
        ("custa R$ 3,50", "Custa R$ 3,05", NumeroInventado),
        ("custa R$ 3,50", "Custa R$ 350", NumeroInventado),
        ("custa 1.200", "Custa 1,2", NumeroInventado),
        ("custa 1.200", "Custa 12.000", NumeroInventado),
        ("às 15h30", "às 15h03", NumeroInventado),
        ("às 15h30", "às 15h", NumeroInventado),
        ("às três da tarde", "às 16h", NumeroInventado),
        ("dois três dias", "23 dias", NumeroInventado),
        ("5, 6 ou 7", "567", NumeroInventado),
        ("vinte e cinco", "20", NumeroInventado),
        ("vinte e cinco", "5", NumeroInventado),
        ("mil e duzentos", "200", NumeroInventado),
        ("dois mil", "2", NumeroInventado),
        ("2 mil", "2", NumeroInventado),
        ("na quarta-feira", "no dia 4", NumeroInventado),
        ("às três e meia", "às 3h", NumeroInventado),
        ("às três e meia", "às 3h15", NumeroInventado),
        ("dois milhões e meio", "2 milhões", NumeroInventado),
        ("2,3 mil", "2,3", NumeroInventado),
        ("2,3 milhões", "2,3 mil", NumeroInventado),
        ("10k", "10", NumeroInventado),
        ("uma e meia", "uma", NumeroPerdido),
        ("às 3 da manhã", "às 15h", NumeroInventado),
        ("três vírgula cinco", "3", NumeroPerdido),
        ("três reais e cinquenta centavos", "3 reais", NumeroPerdido),
        ("11987654321", "(11) 98765-4322", NumeroInventado),
        ("dois vírgula cinco milhões", "2,5", NumeroInventado),
        ("dois vírgula cinco milhões", "2 milhões", NumeroInventado),
        ("um milhão", "milhão", NumeroPerdido),
        ("pães", "R$ 1", NumeroInventado),
        ("reunião dia 5", "Reunião em maio", NumeroPerdido),
        ("12/05/2024", "12/06/2024", NumeroInventado),
        ("são 5 e não 6", "São 6", NumeroPerdido),
        ("não, são 5", "Não, são", NumeroPerdido),
        ("de 10% para 20%", "Para 20%", NumeroPerdido),
        (
            "fiquei em primeiro lugar",
            "Fiquei em segundo lugar",
            NumeroInventado,
        ),
        ("quarto lugar", "quinto lugar", NumeroInventado),
        ("espera meia hora", "Espera uma hora", NumeroPerdido),
        ("o terceiro lugar", "O quarto lugar", NumeroInventado),
        ("na segunda vez", "2 vezes", NumeroInventado),
        ("em março", "no mês 3", NumeroInventado),
        ("pães", "doze pães", NumeroInventado),
        ("5 pães", "pães", NumeroPerdido),
        ("cinco pães", "pães", NumeroPerdido),
        ("não quero cinco pães", "Não quero pães", NumeroPerdido),
        (
            "eu não vou comprar 5 pães",
            "Eu não vou comprar pães",
            NumeroPerdido,
        ),
        ("o melhor é comprar 5", "O melhor é comprar", NumeroPerdido),
        ("na verdade são 5", "Na verdade são", NumeroPerdido),
        ("às 5, não, às 6", "Às 5", NumeroPerdido),
        ("às 5, não, às 6", "Às 7", NumeroInventado),
        ("de 5 a 10", "De 5 em diante", NumeroPerdido),
        ("um dois três", "Um dois", NumeroPerdido),
        ("tudo bem", "Claro! Tudo bem", Conversa),
        ("tudo bem", "Claro, tudo bem", Conversa),
        ("tudo bem", "**Claro!** Tudo bem", Conversa),
        ("tudo bem", "\"Aqui está: tudo bem\"", Conversa),
        ("tudo bem", "Aqui está o texto", Conversa),
        ("tudo bem", "Certo, tudo bem", Conversa),
        ("clareou o dia", "Claro, o dia", Conversa),
        ("tudo bem", "", Vazio),
        ("tudo bem", " \n ", Vazio),
        ("tudo bem", "...", Vazio),
    ];

    #[test]
    fn limpeza_legitima_passa() {
        let mut erros = vec![];
        for (o, i) in OK {
            for (a, b) in [
                (conferir(o, i, &[]), "c"),
                (conferir_prompt(o, i, &[]), "p"),
            ] {
                if a != Ok(()) {
                    erros.push(format!("{b} {o:?} -> {i:?}: {a:?}"));
                }
            }
        }
        for (o, i) in [
            (
                "meu número é onze nove oito sete seis cinco quatro três dois um zero",
                "Meu número é (11) 98765-43210",
            ),
            ("liga no 11987654321", "Liga no (11) 98765-4321"),
            ("cpf 12345678900", "CPF 123.456.789-00"),
            ("meia nove meia dois três um", "696231"),
            ("é claro que eu vou amanhã", "Claro que eu vou amanhã."),
            ("certo, vamos lá", "Certo, vamos lá."),
            ("certo dia eu fui lá", "Certo dia eu fui lá."),
            ("o dia clareou", "Clareou o dia."),
            (
                "1. comprar pão 2. comprar leite",
                "1. Comprar pão\n2. Comprar leite",
            ),
            (
                "quero comprar pão e leite",
                "1. Comprar pão\n2. Comprar leite",
            ),
        ] {
            let r = conferir_prompt(o, i, &[]);
            if r != Ok(()) {
                erros.push(format!("{o:?} -> {i:?}: {r:?}"));
            }
        }
        assert!(erros.is_empty(), "{}", erros.join("\n"));
    }

    #[test]
    fn invencao_e_perda_nao_passam() {
        let mut erros = vec![];
        for (o, i, m) in RUINS {
            let r = conferir(o, i, &[]);
            if r.as_ref() != Err(m) {
                erros.push(format!("{o:?} -> {i:?}: {r:?} != {m:?}"));
            }
        }
        assert!(erros.is_empty(), "{}", erros.join("\n"));
    }

    #[test]
    fn termos() {
        for (o, i, t, ok) in [
            ("o Lalia abriu", "O lalia abriu", "Lalia", true),
            ("o Lalia abriu", "O app abriu", "Lalia", false),
            ("a lalia abriu", "As lalias abriram", "Lalia", false),
            ("banana", "Fruta", "ana", true),
            ("uso c++ aqui", "Uso C aqui", "c++", false),
            ("uso c++ aqui", "Uso C++ aqui.", "c++", true),
            ("AÇÃO agora", "Ação agora", "ação", true),
            ("nova york hoje", "Nova  York hoje", "Nova York", true),
            ("oi", "oi", "", true),
            ("guarda-chuva", "Guarda-sol", "chuva", true),
        ] {
            let r = conferir(o, i, &[t.to_string()]);
            assert_eq!(
                r,
                if ok { Ok(()) } else { Err(TermoPerdido) },
                "{o:?} -> {i:?}"
            );
        }
    }

    #[test]
    fn tamanho() {
        let dez = "a b c d e f g h i j";
        assert_eq!(conferir(dez, "a b c d", &[]), Ok(()));
        assert_eq!(conferir(dez, "a b c", &[]), Err(TamanhoSuspeito));
        assert_eq!(conferir(dez, &"a ".repeat(15), &[]), Ok(()));
        assert_eq!(conferir(dez, &"a ".repeat(16), &[]), Err(TamanhoSuspeito));
        assert_eq!(conferir("a b c d e", "a", &[]), Ok(()));
        // a folga dos textos curtos não pode deixar passar um texto inventado
        assert_eq!(
            conferir("oi", &"blá ".repeat(200), &[]),
            Err(TamanhoSuspeito)
        );
        assert_eq!(conferir("", "blá blá", &[]), Err(TamanhoSuspeito));
        assert_eq!(conferir_prompt("oi", &"blá ".repeat(200), &[]), Ok(()));
        // número por extenso vira uma palavra só: não é encolhimento
        assert_eq!(
            conferir("em mil novecentos e noventa e oito", "1998", &[]),
            Ok(())
        );
    }

    #[test]
    fn gerados() {
        let p = [
            "oi",
            "vinte",
            "e",
            "cinco",
            "mil",
            "milhões",
            "cento",
            "um",
            "meia",
            "vírgula",
            "25",
            "1.200",
            "3,50",
            "15h30",
            "R$",
            "não,",
            "às",
            "e\u{301}",
            "👍🏽",
            "İ",
            "\0",
            ",",
            "\n",
            "12/05",
            "99999999999999999999999999",
            "XX",
            "ª",
            "²",
            "٣",
            "centavos",
            "da tarde",
            "para as",
            ":",
            "h",
            ".",
        ];
        let mut x = 7u64;
        let mut antes = String::from("oi");
        for i in 0..5000 {
            let mut t = String::from("oi ");
            for _ in 0..i % 30 {
                x = x
                    .wrapping_mul(6364136223846793005)
                    .wrapping_add(1442695040888963407);
                t += p[(x >> 33) as usize % p.len()];
                if x >> 63 == 0 {
                    t.push(' ');
                }
            }
            // a identidade e a simples troca de caixa/espaço final sempre passam
            assert_eq!(conferir(&t, &t, &["oi".into()]), Ok(()), "{t:?}");
            assert_eq!(conferir(&t, &format!("{t}  "), &[]), Ok(()), "{t:?}");
            // número que não existe em lugar nenhum nunca passa
            assert_eq!(
                conferir(&t, &format!("{t}; foram 8641973"), &[]),
                Err(NumeroInventado),
                "{t:?}"
            );
            assert_eq!(
                conferir(&t, &format!("foram 8641973; {t}"), &[]),
                Err(NumeroInventado),
                "{t:?}"
            );
            assert_ne!(
                conferir(&format!("{t}; tem 777 itens"), &t, &[]),
                Ok(()),
                "{t:?}"
            );
            let _ = conferir(&antes, &t, &[]);
            antes = t;
        }
    }

    #[test]
    fn cem_mil_caracteres() {
        let t0 = std::time::Instant::now();
        for u in [
            "a",
            "é",
            "1",
            "1 ",
            "1.",
            "1,",
            "1.111.",
            "mil ",
            "mil e ",
            "não, ",
            "um ",
            "5, não, ",
            "nove e meia ",
            "milhão ",
        ] {
            let t = u.repeat(100_000 / u.len());
            assert_eq!(conferir(&t, &t, &["a".into(), "não".into()]), Ok(()), "{u}");
        }
        assert!(t0.elapsed().as_secs() < 20, "{:?}", t0.elapsed());
    }

    /// Extenso x dígito de 2 a 999.999, nos dois sentidos (amostra determinística).
    #[test]
    fn extenso_igual_a_digito() {
        fn ext(n: usize) -> String {
            const U: [&str; 20] = [
                "",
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
                "quatorze",
                "quinze",
                "dezesseis",
                "dezessete",
                "dezoito",
                "dezenove",
            ];
            const D: [&str; 10] = [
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
            const C: [&str; 10] = [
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
            let junta = |a: &str, b: String| {
                if b.is_empty() {
                    a.to_string()
                } else {
                    format!("{a} e {b}")
                }
            };
            match n {
                0..=19 => U[n].into(),
                20..=99 => junta(D[n / 10], ext(n % 10)),
                100 => "cem".into(),
                101..=999 => junta(C[n / 100], ext(n % 100)),
                _ => {
                    let (m, r) = (n / 1000, n % 1000);
                    let m = if m == 1 {
                        "mil".into()
                    } else {
                        format!("{} mil", ext(m))
                    };
                    match r {
                        0 => m,
                        r if r < 100 || r % 100 == 0 => format!("{m} e {}", ext(r)),
                        r => format!("{m} {}", ext(r)),
                    }
                }
            }
        }
        for n in (2..3000).chain((3000..1_000_000).step_by(487)) {
            let (p, d) = (format!("são {} casas", ext(n)), format!("são {n} casas"));
            assert_eq!(conferir(&p, &d, &[]), Ok(()), "{p}");
            assert_eq!(conferir(&d, &p, &[]), Ok(()), "{p}");
            assert_ne!(
                conferir(&p, &format!("são {} casas", n + 1), &[]),
                Ok(()),
                "{p}"
            );
        }
    }
}
