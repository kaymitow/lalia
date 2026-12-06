// vozes por personagem nos livros. A IA diz quem fala em cada frase; cada personagem
// ganha uma voz do motor, fixa no livro. Sem IA, ou se a resposta for inválida, vale a voz única.
use super::motor::VOZES;
use crate::ditado::DitadoConfig;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::atomic::{AtomicBool, Ordering};

/// Frases por pedido à IA (o pedido inteiro estoura o limite de 60 s).
pub const TAMANHO_LOTE: usize = 50;
/// Personagens além disto falam com a voz do narrador.
const MAX_PERSONAGENS: usize = 12;
const MAX_NOME: usize = 40;

/// Personagem do livro, com a voz que ele usa em todo o livro.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Type)]
pub struct Personagem {
    pub nome: String,
    pub voz: String,
    /// "F" ou "M", quando a IA disse.
    pub genero: Option<String>,
}

/// Quem fala numa frase. `quem` vazio é o narrador.
#[derive(Clone, Debug, PartialEq)]
pub struct Marca {
    pub quem: String,
    pub genero: Option<char>,
}

#[derive(Deserialize)]
struct MarcaBruta {
    quem: Option<String>,
    genero: Option<String>,
}

fn narrador() -> Marca {
    Marca {
        quem: String::new(),
        genero: None,
    }
}

/// Tira cerca de código (```json ... ```) e espaços em volta.
fn sem_cerca(s: &str) -> &str {
    let t = s.trim();
    let Some(r) = t.strip_prefix("```") else {
        return t;
    };
    let r = r.strip_prefix("json").unwrap_or(r);
    r.trim().strip_suffix("```").unwrap_or(r).trim()
}

/// Nome sem controle, aparado e limitado; alias de narrador vira vazio.
fn nome_limpo(bruto: &str) -> String {
    let s: String = bruto
        .chars()
        .filter(|c| !c.is_control())
        .take(MAX_NOME)
        .collect();
    let s = s.trim().to_string();
    match s.to_lowercase().as_str() {
        "narrador" | "narradora" | "narrator" => String::new(),
        _ => s,
    }
}

/// Valida a resposta de um lote: JSON com exatamente `n` objetos, na ordem das frases.
/// Qualquer desvio devolve `None` e o lote inteiro fica com o narrador.
pub fn validar_lote(resposta: &str, n: usize) -> Option<Vec<Marca>> {
    let v: Vec<MarcaBruta> = serde_json::from_str(sem_cerca(resposta)).ok()?;
    if v.len() != n {
        return None;
    }
    Some(
        v.into_iter()
            .map(|m| Marca {
                quem: nome_limpo(m.quem.as_deref().unwrap_or("")),
                genero: match m.genero.as_deref() {
                    Some("F") => Some('F'),
                    Some("M") => Some('M'),
                    _ => None,
                },
            })
            .collect(),
    )
}

fn prompt_lote(frases: &[String]) -> (String, String) {
    let sistema = format!(
        "Você marca quem fala em cada frase de um livro. Responda só com um array JSON de \
         exatamente {} objetos, na mesma ordem das frases. Cada objeto tem \"quem\": \
         \"narrador\" para narração, ou o nome do personagem que fala; e \"genero\": \"F\" ou \
         \"M\" quando der para saber, senão null. Sem texto fora do JSON.",
        frases.len()
    );
    let usuario = frases
        .iter()
        .enumerate()
        .map(|(i, f)| format!("{i}: {f}"))
        .collect::<Vec<_>>()
        .join("\n");
    (sistema, usuario)
}

/// Uma marca por frase. Lote com resposta inválida fica com o narrador. Se a IA não responde
/// (fora do ar, prazo estourado), `ia_ok` vira falso e o resto do livro segue com o narrador,
/// sem esperar o prazo de novo a cada lote; cancelar a geração (`parar`) também para os pedidos.
pub async fn marcar(
    cfg: &DitadoConfig,
    frases: &[String],
    ia_ok: &mut bool,
    parar: &AtomicBool,
) -> Vec<Marca> {
    let mut out = Vec::with_capacity(frases.len());
    for lote in frases.chunks(TAMANHO_LOTE) {
        let mut marcas = None;
        if *ia_ok && !parar.load(Ordering::SeqCst) {
            let (sistema, usuario) = prompt_lote(lote);
            match crate::ditado::ia::pedir(cfg, &sistema, &usuario).await {
                Ok(r) => marcas = validar_lote(&r, lote.len()),
                Err(e) => {
                    log::warn!("vozes por personagem: sem IA, segue o narrador: {e}");
                    *ia_ok = false;
                }
            }
        }
        out.extend(marcas.unwrap_or_else(|| lote.iter().map(|_| narrador()).collect()));
    }
    out
}

/// Acrescenta ao elenco os personagens novos, na ordem da primeira fala, com uma voz cada.
/// O que já está no elenco não muda (voz estável no livro). Voz do narrador fica fora do sorteio.
pub fn atribuir(elenco: &mut Vec<Personagem>, marcas: &[Marca], voz_narrador: &str) {
    for m in marcas {
        if m.quem.is_empty() {
            continue;
        }
        let genero = m.genero.map(|g| g.to_string());
        if let Some(p) = elenco
            .iter_mut()
            .find(|p| p.nome.eq_ignore_ascii_case(&m.quem))
        {
            if p.genero.is_none() {
                p.genero = genero;
            }
            continue;
        }
        if elenco.len() >= MAX_PERSONAGENS {
            continue;
        }
        let voz = escolher_voz(elenco, m.genero, voz_narrador);
        elenco.push(Personagem {
            nome: m.quem.clone(),
            voz,
            genero,
        });
    }
}

/// Primeira voz livre do gênero; sem livre, a do outro gênero; sem nenhuma, cicla.
fn escolher_voz(elenco: &[Personagem], genero: Option<char>, voz_narrador: &str) -> String {
    let usadas: Vec<&str> = elenco
        .iter()
        .map(|p| p.voz.as_str())
        .chain(std::iter::once(voz_narrador))
        .collect();
    let ids: Vec<&str> = VOZES.iter().map(|(id, _)| *id).collect();
    let do_genero =
        |g: char| -> Vec<&str> { ids.iter().copied().filter(|id| id.starts_with(g)).collect() };
    let (preferida, outra) = match genero {
        Some('M') => (do_genero('M'), do_genero('F')),
        _ => (do_genero('F'), do_genero('M')),
    };
    preferida
        .iter()
        .chain(outra.iter())
        .find(|id| !usadas.contains(*id))
        .map(|id| id.to_string())
        .unwrap_or_else(|| {
            let livres: Vec<&str> = ids
                .iter()
                .copied()
                .filter(|id| *id != voz_narrador)
                .collect();
            livres[elenco.len() % livres.len()].to_string()
        })
}

/// Voz de cada frase: narrador usa a voz escolhida; personagem, a voz do elenco.
pub fn vozes_das_frases(
    elenco: &[Personagem],
    marcas: &[Marca],
    voz_narrador: &str,
) -> Vec<String> {
    marcas
        .iter()
        .map(|m| {
            elenco
                .iter()
                .find(|p| !m.quem.is_empty() && p.nome.eq_ignore_ascii_case(&m.quem))
                .map(|p| p.voz.clone())
                .unwrap_or_else(|| voz_narrador.to_string())
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn valida_tamanho_e_json() {
        let ok = r#"[{"quem":"narrador"},{"quem":"Maria","genero":"F"}]"#;
        let m = validar_lote(ok, 2).expect("lote certo");
        assert_eq!(m[0].quem, "");
        assert_eq!(m[1].quem, "Maria");
        assert_eq!(m[1].genero, Some('F'));
        assert!(validar_lote(ok, 3).is_none(), "tamanho errado");
        assert!(validar_lote("[{\"quem\":", 1).is_none(), "json quebrado");
        assert!(validar_lote(r#"{"falas":[]}"#, 0).is_none(), "não é array");
    }

    #[test]
    fn aceita_cerca_e_recusa_genero_fora_do_padrao() {
        let cerca = "```json\n[{\"quem\":\"João\",\"genero\":\"M\"}]\n```";
        assert_eq!(validar_lote(cerca, 1).unwrap()[0].genero, Some('M'));
        let minusculo = r#"[{"quem":"Ana","genero":"f"}]"#;
        assert_eq!(validar_lote(minusculo, 1).unwrap()[0].genero, None);
    }

    #[test]
    fn nome_sem_controle_e_com_limite() {
        let r = validar_lote("[{\"quem\":\"Ma\\u0007ria\"}]", 1).unwrap();
        assert_eq!(r[0].quem, "Maria");
        let longo = format!("[{{\"quem\":\"{}\"}}]", "ç".repeat(200));
        assert_eq!(
            validar_lote(&longo, 1).unwrap()[0].quem.chars().count(),
            MAX_NOME
        );
        let r = validar_lote(r#"[{"quem":"Narradora"}]"#, 1).unwrap();
        assert_eq!(r[0].quem, "");
    }

    #[test]
    fn atribui_vozes_por_genero_e_mantem_as_existentes() {
        let marcas = vec![
            Marca {
                quem: "Maria".into(),
                genero: Some('F'),
            },
            Marca {
                quem: String::new(),
                genero: None,
            },
            Marca {
                quem: "João".into(),
                genero: Some('M'),
            },
            Marca {
                quem: "ana".into(),
                genero: Some('F'),
            },
            Marca {
                quem: "Maria".into(),
                genero: None,
            },
        ];
        let mut elenco = Vec::new();
        atribuir(&mut elenco, &marcas, "F1");
        let vozes: Vec<(&str, &str)> = elenco
            .iter()
            .map(|p| (p.nome.as_str(), p.voz.as_str()))
            .collect();
        // F1 é do narrador; Maria pega a primeira feminina livre, ana a seguinte.
        assert_eq!(vozes, vec![("Maria", "F2"), ("João", "M1"), ("ana", "F3")]);
        // Segundo capítulo: quem já tem voz não muda.
        atribuir(
            &mut elenco,
            &[Marca {
                quem: "MARIA".into(),
                genero: Some('M'),
            }],
            "F1",
        );
        assert_eq!(elenco[0].voz, "F2");
        assert_eq!(elenco.len(), 3);
    }

    #[test]
    fn frases_usam_a_voz_do_personagem() {
        let elenco = vec![Personagem {
            nome: "Maria".into(),
            voz: "F2".into(),
            genero: None,
        }];
        let marcas = vec![
            Marca {
                quem: String::new(),
                genero: None,
            },
            Marca {
                quem: "maria".into(),
                genero: None,
            },
            Marca {
                quem: "Pedro".into(),
                genero: None,
            },
        ];
        assert_eq!(
            vozes_das_frases(&elenco, &marcas, "F1"),
            vec!["F1", "F2", "F1"]
        );
    }
}
