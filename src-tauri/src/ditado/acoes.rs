//! Os modos do ditado que usam o mesmo gravador: normal (que também salva nota), Prompt, Ler (com a
//! revisão) e Lia, mais o atalho de colar a versão crua. A gravação e a colagem continuam em `actions.rs`.
use super::pipeline::{self, Aviso};
use super::{ia, receitas, DitadoConfig};
use crate::actions::ShortcutAction;
use crate::notices::{self, Notice, NoticeCode, NoticeSource};
use crate::settings::get_settings;
use lalia_core::comandos::{self, Intencao, Tarefa};
use serde::Serialize;
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Emitter, Manager}; //

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Modo {
    Normal,
    Prompt,
    /// Lia (a antiga Conversa): pergunta falada, resposta falada (ver `conversa`). Só "escreve..." cola.
    Conversa,
    // painel "Ler": lê a seleção; uma fala de revisão ("troca X por Y") abre a revisão dela.
    Ler,
}

/// O que fazer com o texto pronto.
#[derive(Debug, PartialEq)]
pub enum Destino {
    Colar,
    /// Prompt: mostra a prévia e só cola quando o usuário confirmar.
    Previa,
    /// Nada a colar (nota salva, comando recusado...).
    Nada,
    // ouvir antes de enviar: o texto foi lido e espera "cola" ou "descarta".
    Ouvir,
}

pub struct Final {
    pub texto: String,
    pub enviar: bool,
    pub destino: Destino,
    pub aviso: Option<(NoticeCode, Option<String>)>,
}

impl Final {
    /// Nada a colar, com ou sem aviso.
    fn nada(aviso: Option<(NoticeCode, Option<String>)>) -> Self {
        Final {
            texto: String::new(),
            enviar: false,
            destino: Destino::Nada,
            aviso,
        }
    }
}

/// Passo de "mais rápido" e "mais devagar" na velocidade da leitura.
const PASSO_VELOCIDADE: f32 = 0.25;

// ouvir antes de enviar: o último texto lido, à espera de "cola" ou "descarta".
static PENDENTE: Mutex<Option<(String, bool)>> = Mutex::new(None);
/// Muda a cada texto guardado: o prazo de um texto antigo não descarta o novo.
static PENDENTE_GERACAO: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// Sem "cola" nem "descarta" nesse tempo, o texto some (e a pílula com ele).
const PENDENTE_VALIDADE: std::time::Duration = std::time::Duration::from_secs(120);

/// Guarda o texto lido para "cola" (ou o botão Colar da pílula) e o lê em voz alta.
pub fn segurar_para_ouvir(app: &AppHandle, texto: String, enviar: bool) {
    use std::sync::atomic::Ordering;
    crate::voz::falar(app, texto.clone());
    *PENDENTE.lock().unwrap_or_else(PoisonError::into_inner) = Some((texto, enviar));
    let geracao = PENDENTE_GERACAO.fetch_add(1, Ordering::SeqCst) + 1;
    crate::overlay::mostrar_pendente(app);
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(PENDENTE_VALIDADE);
        if PENDENTE_GERACAO.load(Ordering::SeqCst) == geracao {
            descartar_pendente(&app);
        }
    });
}

/// Tira o texto esperando para colar e some com a pílula dele.
pub fn colar_pendente(app: &AppHandle) -> Option<(String, bool)> {
    let pendente = PENDENTE
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .take();
    if pendente.is_some() {
        crate::overlay::esconder_pendente(app);
    }
    pendente
}

/// Descarta o texto esperando. `false` se não havia nada.
pub fn descartar_pendente(app: &AppHandle) -> bool {
    colar_pendente(app).is_some()
}

fn aviso(a: Aviso) -> (NoticeCode, Option<String>) {
    match a {
        Aviso::IaFalhou(e) => (NoticeCode::AiFailed, Some(e)),
        Aviso::IaRecusada(m) => (NoticeCode::CleanupRefused, Some(m)),
    }
}

/// Pasta das notas rápidas: `Documentos\Lalia\Notas` (ver `pastas`).
pub fn pasta_notas(app: &AppHandle) -> std::path::PathBuf {
    crate::pastas::notas(app)
}

/// Título e tags que a IA dá a uma nota rápida (`// `).
#[derive(Debug, PartialEq, Eq)]
pub struct InfoNota {
    pub titulo: String,
    pub tags: Vec<String>,
}

/// Prazo da IA para a nota. Passou, a nota sai como sempre, sem título.
const PRAZO_NOTA: std::time::Duration = std::time::Duration::from_secs(15);
const SISTEMA_NOTA: &str = "Você organiza notas. Responda só com JSON, sem texto em volta: \
{\"title\": \"...\", \"tags\": [\"...\"]}. \
title: título curto da nota, no máximo 8 palavras, no idioma do texto. \
tags: de 1 a 3 palavras-chave em minúsculas, sem # e sem espaços.";
const TITULO_MAX_PALAVRAS: usize = 8;
const TITULO_MAX_CHARS: usize = 80;
const TAGS_MAX: usize = 3;

/// Pede título e tags à IA. Sem IA, sem tempo ou resposta ruim: `None`, e a nota sai como antes.
pub async fn info_nota_ia(cfg: &DitadoConfig, texto: &str) -> Option<InfoNota> {
    let resposta = tokio::time::timeout(PRAZO_NOTA, ia::pedir(cfg, SISTEMA_NOTA, texto))
        .await
        .ok()?
        .ok()?;
    interpretar_info_nota(&resposta)
}

/// Lê a resposta da IA: o JSON entre a primeira `{` e a última `}`. Lixo vira `None`.
pub fn interpretar_info_nota(resposta: &str) -> Option<InfoNota> {
    let ini = resposta.find('{')?;
    let fim = resposta.rfind('}')?;
    if fim < ini {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&resposta[ini..=fim]).ok()?;
    let titulo = titulo_limpo(v.get("title")?.as_str()?);
    if titulo.is_empty() {
        return None;
    }
    let brutas: Vec<String> = match v.get("tags") {
        Some(serde_json::Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect(),
        Some(serde_json::Value::String(s)) => s.split(',').map(str::to_string).collect(),
        _ => Vec::new(),
    };
    let mut tags: Vec<String> = Vec::new();
    for t in brutas.iter().filter_map(|t| tag_limpa(t)) {
        if tags.len() < TAGS_MAX && !tags.contains(&t) {
            tags.push(t);
        }
    }
    Some(InfoNota { titulo, tags })
}

/// Título seguro para nome de arquivo e YAML: sem `<>:"/\|?*` nem controle, até 8 palavras e 80 caracteres.
pub fn titulo_limpo(bruto: &str) -> String {
    let sem_proibidos: String = bruto
        .chars()
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let palavras = sem_proibidos
        .split_whitespace()
        .take(TITULO_MAX_PALAVRAS)
        .collect::<Vec<_>>()
        .join(" ");
    palavras
        .chars()
        .take(TITULO_MAX_CHARS)
        .collect::<String>()
        .trim_end_matches(['.', ' '])
        .to_string()
}

/// Tag válida para o Obsidian: sem `#`, sem espaço (vira `-`), só letras, números, `-`, `_` e `/`.
/// Tag só de números não vale (o Obsidian não aceita).
pub fn tag_limpa(bruta: &str) -> Option<String> {
    let juntas = bruta
        .trim()
        .trim_start_matches('#')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-");
    let tag: String = juntas
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '/'))
        .take(40)
        .collect();
    let tag = tag.trim_matches(['-', '/']).to_string();
    (tag.chars().any(char::is_alphabetic)).then_some(tag)
}

/// Front matter do Obsidian: título, tags e data. O corpo da nota não muda.
fn front_matter(info: &InfoNota, data: &str) -> String {
    format!(
        "---\ntitle: \"{}\"\ntags: [{}]\ndate: {data}\n---\n\n",
        info.titulo,
        info.tags.join(", ")
    )
}

/// Grava a nota. Com `info`, o nome leva o título e o texto ganha front matter; sem, sai como antes.
pub fn salvar_nota(
    pasta: &std::path::Path,
    texto: &str,
    info: Option<&InfoNota>,
) -> Result<std::path::PathBuf, String> {
    std::fs::create_dir_all(pasta).map_err(|e| e.to_string())?;
    let agora = chrono::Local::now();
    let base = agora.format("%Y-%m-%d_%H-%M-%S").to_string();
    let nome = match info {
        Some(i) => format!("{base} {}", i.titulo),
        None => base,
    };
    // Duas notas no mesmo segundo não se sobrescrevem.
    let mut caminho = pasta.join(format!("{nome}.md"));
    let mut n = 2;
    while caminho.exists() {
        caminho = pasta.join(format!("{nome}-{n}.md"));
        n += 1;
    }
    let corpo = format!(
        "# Nota de {}\n\n{}\n",
        agora.format("%d/%m/%Y %H:%M"),
        texto.trim()
    );
    let conteudo = match info {
        Some(i) => format!(
            "{}{corpo}",
            front_matter(i, &agora.format("%Y-%m-%dT%H:%M:%S").to_string())
        ),
        None => corpo,
    };
    std::fs::write(&caminho, conteudo).map_err(|e| e.to_string())?;
    Ok(caminho)
}

/// Pede à IA a tarefa (ou a instrução falada) sobre a seleção. "Explica isto" lê a resposta em voz
/// e não cola nada; o resto cola o resultado no lugar da seleção, que continua selecionada no app.
/// Se a IA falhar ou a trava recusar, nada é colado e a seleção fica intacta.
async fn sobre_a_selecao(
    app: &AppHandle,
    cfg: &DitadoConfig,
    selecao: &str,
    instrucao: &str,
    tarefa: Option<Tarefa>,
) -> Final {
    let pedido = match tarefa {
        Some(t) => t.instrucao(crate::tray_i18n::lingua(&get_settings(app))),
        None => instrucao,
    };
    let regras = tarefa.map_or(lalia_core::trava::Regras::PROMPT, Tarefa::regras);
    let c = cfg.clone();
    let chamar = move |s: String, u: String| async move { ia::pedir(&c, &s, &u).await };
    match pipeline::reescrever(selecao, pedido, regras, cfg, chamar).await {
        Ok(texto) if tarefa == Some(Tarefa::Explicar) => {
            crate::voz::falar(app, texto);
            Final::nada(None)
        }
        Ok(texto) => Final {
            texto,
            enviar: false,
            destino: Destino::Colar,
            aviso: None,
        },
        Err(a) => Final::nada(Some(aviso(a))),
    }
}

/// Fala inteira que é comando de leitura, de desfazer ou de IA ("desfaz", "lê isso", "resume"...):
/// o app faz a ação e não cola a frase. `None` quando não é comando, ou é de IA sem IA escolhida
/// ou sem seleção: aí o que foi dito segue como ditado.
async fn intencao_no_ditado(app: &AppHandle, cfg: &DitadoConfig, bruto: &str) -> Option<Final> {
    // "cola" e "descarta" valem com um texto esperando, mesmo com os comandos desligados.
    let lingua = crate::tray_i18n::lingua(&get_settings(app)); //
    match comandos::intencao(bruto, lingua) {
        Some(Intencao::Colar) => {
            let (texto, enviar) = colar_pendente(app)?;
            return Some(Final {
                texto,
                enviar,
                destino: Destino::Colar,
                aviso: None,
            });
        }
        Some(Intencao::Descartar) => {
            return descartar_pendente(app).then(|| Final::nada(None));
        }
        _ => {}
    }
    if !cfg.comandos_voz {
        return None;
    }
    // atalhos de voz próprios e comandos diretos ("abre o Spotify", "pausa a música").
    if crate::conversa::ferramentas::direto(app, bruto).await {
        return Some(Final::nada(None));
    }
    let feito = Some(Final::nada(None));
    match comandos::intencao(bruto, lingua)? {
        Intencao::Desfazer => match crate::clipboard::desfazer(app) {
            Ok(()) => feito,
            Err(e) => Some(Final::nada(Some((NoticeCode::PasteFailed, Some(e))))),
        },
        Intencao::LerSelecao => match crate::voz::leitor::copiar_selecao(app).await {
            Some(t) => {
                crate::voz::falar(app, t);
                feito
            }
            None => Some(Final::nada(Some((NoticeCode::NoSelection, None)))),
        },
        Intencao::LeDeNovo => {
            crate::voz::leitor::ler_de_novo(app);
            feito
        }
        Intencao::ParaDeLer => {
            crate::voz::parar(app);
            feito
        }
        Intencao::MaisRapido => {
            crate::voz::leitor::mudar_velocidade(app, PASSO_VELOCIDADE);
            feito
        }
        Intencao::MaisDevagar => {
            crate::voz::leitor::mudar_velocidade(app, -PASSO_VELOCIDADE);
            feito
        }
        // leitura e fila "Ouvir depois" pela voz.
        Intencao::LerUltimo => {
            if let Some(t) = ultimo_final() {
                crate::voz::falar(app, t);
            }
            feito
        }
        Intencao::OuvirDepois => {
            if !crate::voz::config(app).ouvir_depois {
                return None;
            }
            // Como "lê isso": a seleção primeiro; sem seleção, o último ditado.
            let texto = match crate::voz::leitor::copiar_selecao(app).await {
                Some(t) => Some(t),
                None => ultimo_final(),
            };
            if let Some(t) = texto {
                if let Err(e) = crate::voz::fila_ouvir::enfileirar(app, "", &t, None) {
                    log::warn!("Ouvir depois: {e}");
                }
            }
            feito
        }
        // Tratados antes do bloqueio de comandos (ver acima).
        Intencao::Colar | Intencao::Descartar => None,
        Intencao::Ia(tarefa) => {
            // Sem IA, "resume" é só uma palavra ditada.
            if !ia::configurada(cfg) {
                return None;
            }
            let selecao = crate::voz::leitor::copiar_selecao(app).await?;
            Some(sobre_a_selecao(app, cfg, &selecao, bruto.trim(), Some(tarefa)).await)
        }
    }
}

/// Salva o texto como nota na pasta das notas (a IA dá título e tags, se estiver ligada).
/// Nada é colado: a nota é o resultado.
async fn salvar_como_nota(app: &AppHandle, cfg: &DitadoConfig, bruto: &str) -> Final {
    let c = cfg.clone();
    let chamar = move |s: String, u: String| async move { ia::pedir(&c, &s, &u).await };
    let s = pipeline::ditado(
        bruto,
        cfg,
        crate::tray_i18n::lingua(&get_settings(app)),
        chamar,
    )
    .await;
    let mut aviso_final = s.aviso.map(aviso);
    if !s.texto.trim().is_empty() {
        // com a IA ligada, título e tags; sem ela (ou com prazo estourado), nota igual à de sempre.
        let info = if cfg.organizar_notas_ia {
            info_nota_ia(cfg, &s.texto).await
        } else {
            None
        };
        let pasta = pasta_notas(app);
        // Um nome com o título que o disco recuse não pode custar a nota: grava sem ele.
        let gravada = salvar_nota(&pasta, &s.texto, info.as_ref()).or_else(|e| match info {
            Some(_) => salvar_nota(&pasta, &s.texto, None),
            None => Err(e),
        });
        if let Err(e) = gravada {
            aviso_final = Some((NoticeCode::NoteSaveFailed, Some(e)));
        }
    }
    Final {
        texto: s.texto,
        enviar: false,
        destino: Destino::Nada,
        aviso: aviso_final,
    }
}

/// Aplica o modo ao texto transcrito. Nunca falha: no pior caso devolve o texto sem a IA.
pub async fn finalizar(app: &AppHandle, modo: Modo, bruto: &str) -> Final {
    let cfg = get_settings(app).ditado;
    // no Ler, só uma fala de revisão (ou uma revisão já aberta) mexe no texto; qualquer
    // outra fala é ditado, como antes. Com a revisão desligada, o Ler nunca revisa.
    let modo = if modo == Modo::Ler && !crate::voz::revisao::vale_no_ler(app, bruto) {
        Modo::Normal
    } else {
        modo
    };
    let chamar = {
        let c = cfg.clone();
        move |s: String, u: String| async move { ia::pedir(&c, &s, &u).await }
    };
    match modo {
        Modo::Normal => {
            if let Some(f) = intencao_no_ditado(app, &cfg, bruto).await {
                return f;
            }
            // "anota isso" no fim vira nota (sem o gatilho), em vez de colar.
            if cfg.comandos_voz {
                if let Some(corpo) =
                    comandos::gatilho_nota(bruto, crate::tray_i18n::lingua(&get_settings(app)))
                {
                    return salvar_como_nota(app, &cfg, &corpo).await;
                }
            }
            // "..., traduz para o inglês" no fim, ou a opção "Traduzir todo ditado".
            let lingua = crate::tray_i18n::lingua(&get_settings(app));
            let (bruto, pedido) = match cfg
                .comandos_voz
                .then(|| comandos::gatilho_traducao(bruto, lingua))
                .flatten()
            {
                Some((corpo, d)) => (corpo, Some(d)),
                None => (bruto.to_string(), None),
            };
            let s = pipeline::ditado_traduzido(
                &bruto,
                &cfg,
                lingua,
                pedido,
                ia::configurada(&cfg),
                |s: String, u: String| {
                    let c = cfg.clone();
                    async move { ia::pedir(&c, &s, &u).await }
                },
            )
            .await;
            // "antes": o texto é lido e só cola com "cola" (ver `segurar_para_ouvir`).
            let destino = if cfg.ouvir_ditado == "antes" && !s.texto.trim().is_empty() {
                Destino::Ouvir
            } else {
                Destino::Colar
            };
            Final {
                texto: s.texto,
                enviar: s.enviar,
                destino,
                aviso: s.aviso.map(aviso),
            }
        }
        // painel "Ler" com revisão: a fala mexe na revisão; nada é colado até "termina".
        Modo::Ler => {
            let s = crate::voz::revisao::fala(app, &cfg, bruto).await;
            Final {
                destino: if s.colar.is_some() {
                    Destino::Colar
                } else {
                    Destino::Nada
                },
                texto: s.colar.unwrap_or_default(),
                enviar: false,
                aviso: s.aviso,
            }
        }
        Modo::Prompt => {
            let receita = receitas::pasta(app, &cfg).and_then(|p| {
                receitas::garantir(&p).map_err(|e| e.to_string())?;
                receitas::ler(&p, &cfg.receita)
            });
            let receita = match receita {
                Ok(r) => r,
                Err(e) => {
                    let s = pipeline::ditado(
                        bruto,
                        &cfg,
                        crate::tray_i18n::lingua(&get_settings(app)),
                        chamar,
                    )
                    .await;
                    return Final {
                        texto: s.texto,
                        enviar: false,
                        destino: Destino::Colar,
                        aviso: Some((NoticeCode::AiFailed, Some(e))),
                    };
                }
            };
            let s = pipeline::prompt(
                bruto,
                &format!("{receita}\n\n{}", receitas::REGRA_IDIOMA),
                &cfg,
                crate::tray_i18n::lingua(&get_settings(app)),
                chamar,
            )
            .await;
            Final {
                texto: s.texto,
                enviar: false,
                destino: if cfg.prompt_previa {
                    Destino::Previa
                } else {
                    Destino::Colar
                },
                aviso: s.aviso.map(aviso),
            }
        }
        // a pergunta vira resposta falada; só os pedidos de escrita colam (feito em `conversa`).
        Modo::Conversa => {
            let aviso = match crate::conversa::responder(app, bruto).await {
                Ok(()) => None,
                Err(falha) => {
                    crate::conversa::sessao_fim();
                    Some(falha)
                }
            };
            Final {
                texto: String::new(),
                enviar: false,
                destino: Destino::Nada,
                aviso,
            }
        }
    }
}

#[derive(Serialize, Clone)]
struct Previa {
    texto: String,
    enviar: bool,
}

/// Mostra a prévia do prompt na janela da Lalia (o frontend escuta `lalia-previa`).
pub fn mostrar_previa(app: &AppHandle, texto: String) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
    let _ = app.emit(
        "lalia-previa",
        Previa {
            texto,
            enviar: false,
        },
    );
}

/// Atalho "colar a versão crua": o texto do último ditado, antes do dicionário e da IA.
pub struct ColarCru;

/// Texto cru do último ditado, guardado na memória: vale com o histórico desligado.
static ULTIMO_CRU: Mutex<Option<String>> = Mutex::new(None);
/// Texto final do último ditado (o que foi colado ou ia ser). Com o histórico desligado, é por ele
/// que "Copiar a última transcrição" da bandeja recupera um ditado que não colou.
static ULTIMO_FINAL: Mutex<Option<String>> = Mutex::new(None);

/// Guarda o cru do ditado que acabou de sair (chamado pelo fluxo de gravação).
pub fn guardar_cru(texto: &str) {
    *ULTIMO_CRU.lock().unwrap_or_else(PoisonError::into_inner) = Some(texto.to_string());
}

/// Guarda o texto final do ditado que acabou de sair. Texto vazio não apaga o anterior.
pub fn guardar_final(texto: &str) {
    if !texto.trim().is_empty() {
        *ULTIMO_FINAL.lock().unwrap_or_else(PoisonError::into_inner) = Some(texto.to_string());
    }
}

/// O último texto final guardado na memória.
pub fn ultimo_final() -> Option<String> {
    ULTIMO_FINAL
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

impl ShortcutAction for ColarCru {
    fn start(&self, app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {
        // com histórico, o último ditado completo do banco; sem, o da memória.
        let texto = if get_settings(app).ditado.guardar_historico {
            let hm = Arc::clone(&app.state::<Arc<crate::managers::history::HistoryManager>>());
            match hm.get_latest_completed_entry() {
                Ok(Some(entrada)) => Some(entrada.transcription_text),
                _ => None,
            }
        } else {
            ULTIMO_CRU
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .clone()
        };
        let Some(texto) = texto else {
            return;
        };
        let app = app.clone();
        std::thread::spawn(move || {
            // Os modificadores do atalho ainda estão pressionados: espera soltarem.
            std::thread::sleep(std::time::Duration::from_millis(250));
            if let Err(e) = crate::clipboard::paste_com(texto, app.clone(), false) {
                log::warn!("Colar a versão crua falhou: {e}");
                notices::raise(
                    &app,
                    Notice::new(NoticeCode::PasteFailed, NoticeSource::Dictation),
                );
            }
        });
    }

    fn stop(&self, _app: &AppHandle, _binding_id: &str, _shortcut_str: &str) {}
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn notas_no_mesmo_segundo_nao_se_sobrescrevem() {
        let p = std::env::temp_dir().join(format!("lalia-notas-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let a = salvar_nota(&p, "primeira", None).unwrap();
        let b = salvar_nota(&p, "segunda", None).unwrap();
        assert_ne!(a, b);
        let t = std::fs::read_to_string(&a).unwrap();
        assert!(t.starts_with("# Nota de ") && t.contains("primeira"));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn nota_com_ia_leva_titulo_no_nome_e_front_matter() {
        let p = std::env::temp_dir().join(format!("lalia-notas-ia-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        let info = InfoNota {
            titulo: "Reunião de prazo".into(),
            tags: vec!["trabalho".into(), "prazos".into()],
        };
        let a = salvar_nota(&p, "  texto ditado  ", Some(&info)).unwrap();
        let b = salvar_nota(&p, "outro", Some(&info)).unwrap();
        assert_ne!(a, b);
        let nome = a.file_name().unwrap().to_string_lossy().to_string();
        assert!(nome.ends_with(" Reunião de prazo.md"), "{nome}");
        let t = std::fs::read_to_string(&a).unwrap();
        assert!(t.starts_with("---\ntitle: \"Reunião de prazo\"\ntags: [trabalho, prazos]\ndate: "));
        assert!(t.contains("# Nota de ") && t.contains("\n\ntexto ditado\n"));
        let _ = std::fs::remove_dir_all(&p);
    }

    #[test]
    fn leitura_da_resposta_da_ia() {
        let boa = r##"```json
{"title": "Compra do carro", "tags": ["#finanças", "carro novo", "carro novo", "2026", "x"]}
```"##;
        let i = interpretar_info_nota(boa).unwrap();
        assert_eq!(i.titulo, "Compra do carro");
        assert_eq!(i.tags, vec!["finanças", "carro-novo", "x"]);
    }

    #[test]
    fn resposta_ruim_vira_nada() {
        assert_eq!(interpretar_info_nota("oi, tudo bem?"), None);
        assert_eq!(interpretar_info_nota("}{ação"), None);
        assert_eq!(interpretar_info_nota("{\"title\": \"\"}"), None);
        assert_eq!(interpretar_info_nota("{\"title\": 5}"), None);
        assert_eq!(interpretar_info_nota("{\"title\": \"  ...  \"}"), None);
        assert_eq!(interpretar_info_nota("{quebrado"), None);
    }

    #[test]
    fn titulo_sem_caracteres_proibidos_e_curto() {
        assert_eq!(
            titulo_limpo("Reunião: prazo/lote? <ok>"),
            "Reunião prazo lote ok"
        );
        assert_eq!(titulo_limpo("a \"b\" c\\d|e*f"), "a b c d e f");
        let longo = "uma duas três quatro cinco seis sete oito nove dez";
        assert_eq!(
            titulo_limpo(longo),
            "uma duas três quatro cinco seis sete oito"
        );
        let comprido = "á".repeat(200);
        assert_eq!(titulo_limpo(&comprido).chars().count(), 80);
        assert_eq!(titulo_limpo("   "), "");
    }

    #[test]
    fn tags_com_espaco_e_hashtag() {
        assert_eq!(tag_limpa("  #Projeto X  "), Some("Projeto-X".into()));
        assert_eq!(tag_limpa("a/b.c"), Some("a/bc".into()));
        assert_eq!(tag_limpa("123"), None);
        assert_eq!(tag_limpa("#"), None);
        assert_eq!(tag_limpa("-/-"), None);
    }
}
