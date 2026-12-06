//! Modo Conversa: pergunta falada -> IA -> resposta falada, com a conversa na memória da sessão.
//! Desligado por padrão e precisa de IA. As regras puras (prompt, memória, ranking) estão em
//! `lalia_core::conversa`; aqui fica a cola com a IA, a voz e os comandos.
mod arquivo; //
pub mod busca;
pub mod ferramentas; //
mod musica; //
pub mod ocr;
pub mod resumo; //
mod tela; // //

use crate::ditado::ia;
use crate::notices::NoticeCode;
use crate::settings::get_settings;
use crate::voz;
use lalia_core::conversa::{self as regras, Acao, Busca, Turno};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};

/// Falha da Conversa: o código do aviso e o detalhe que só o Rust sabe.
pub type Falha = (NoticeCode, Option<String>);

fn sem_resposta(e: impl Into<String>) -> Falha {
    (NoticeCode::AiNoAnswer, Some(e.into()))
}

/// Falha do pedido à IA. Se a troca de modo, uma gravação nova ou "nova conversa" invalidou o pedido
/// no meio (`GERACAO` mudou), ele foi cancelado: não vira aviso.
fn falha_da_ia(geracao: u64, e: String) -> Result<(), Falha> {
    if GERACAO.load(Ordering::SeqCst) != geracao {
        Ok(())
    } else {
        Err(sem_resposta(e))
    }
}

/// Cola `texto` no campo em foco pelo mesmo caminho do ditado (que devolve a área de transferência).
async fn colar(app: &AppHandle, texto: String) -> Result<(), Falha> {
    let app = app.clone();
    let r = tauri::async_runtime::spawn_blocking(move || {
        crate::clipboard::paste_com(texto, app, false)
    })
    .await
    .map_err(|e| (NoticeCode::PasteFailed, Some(e.to_string())))?;
    match r {
        Ok(crate::clipboard::PasteOutcome::Pasted) => Ok(()),
        Ok(crate::clipboard::PasteOutcome::Blocked) => {
            Err((NoticeCode::PasteBlockedElevated, None))
        }
        Err(e) => Err((NoticeCode::PasteFailed, Some(e))),
    }
}

/// Configuração do modo Conversa, guardada em `AppSettings`.
#[derive(Serialize, Deserialize, Debug, Clone, Type)]
#[serde(default)]
pub struct ConversaConfig {
    pub ativo: bool,
    /// Nome que o assistente usa. Vazio: "Lia".
    pub nome_assistente: String,
    /// Nome do usuário, opcional. Vazio: o assistente não usa nome.
    pub nome_usuario: String,
    /// Já se apresentou nesta instalação (só muda pelo próprio app).
    pub apresentou: bool,
    /// "" (só a Wikipedia), "brave" ou "tavily" (precisa da chave no cofre).
    pub buscador: String,
    /// Falar por cima da resposta cala a Lalia e grava a nova pergunta.
    pub interromper_falando: bool,
    /// Sessão contínua: segundos sem fala até a Lalia encerrar sozinha. 0 desliga o limite.
    pub sessao_ociosa_seg: u32,
    /// Voz da Lia (id de `voz::motor::VOZES`). Vazio ou desconhecida: a mesma da leitura.
    pub voz: String,
    /// "equilibrada" (padrão), "direta" ou "calorosa".
    pub jeito: String,
    /// "Ei Lia": o microfone fica aberto e a fala que começa com "Ei Lia" abre a Lia.
    pub ei_lia: bool,
}

impl Default for ConversaConfig {
    fn default() -> Self {
        Self {
            // Ligada por padrão: o painel mostra os 4 modos (Ditado, Prompt, Ler e Lia).
            ativo: true,
            nome_assistente: "Lia".into(),
            nome_usuario: String::new(),
            apresentou: false,
            buscador: String::new(),
            interromper_falando: true,
            sessao_ociosa_seg: 30,
            voz: String::new(),
            jeito: "equilibrada".into(),
            ei_lia: false, //
        }
    }
}

// a voz própria da Lia (a leitura em voz alta segue com a dela).

/// A voz da Lia: a escolhida, se existir; senão a da leitura (que o motor ainda confere).
fn voz_escolhida(da_lia: &str, da_leitura: &str) -> String {
    if voz::motor::VOZES.iter().any(|(id, _)| *id == da_lia) {
        da_lia.to_string()
    } else {
        da_leitura.to_string()
    }
}

/// A voz que a Lia usa agora. `None` quando a configuração manda ficar com a da leitura.
pub fn voz_da_lia(app: &AppHandle) -> Option<String> {
    let s = get_settings(app);
    let v = voz_escolhida(&s.conversa.voz, &s.voz.voz);
    (v != s.voz.voz).then_some(v)
}

/// Só os jeitos que existem; o resto volta ao padrão.
fn jeito_valido(j: &str) -> String {
    match j {
        "direta" | "calorosa" => j.to_string(),
        _ => "equilibrada".into(),
    }
}

/// Fonte mostrada na tela. Espelho de `lalia_core::conversa::Fonte`, com o specta.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct FonteUi {
    pub titulo: String,
    pub url: String,
    pub trecho: String,
}

/// Memória da conversa, desta sessão (some ao fechar o app).
static MEMORIA: Mutex<Vec<Turno>> = Mutex::new(Vec::new());
/// Fontes da última resposta; só elas podem ser abertas no navegador.
static FONTES: Mutex<Vec<FonteUi>> = Mutex::new(Vec::new());
/// Muda a cada pergunta e a cada gravação nova: uma resposta atrasada não fala por cima.
static GERACAO: AtomicU64 = AtomicU64::new(0);
/// A Conversa mandou a última fala (para só calar a fala dela, nunca a do Ler).
static FALANDO: AtomicBool = AtomicBool::new(false);

fn trava<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn config(app: &AppHandle) -> ConversaConfig {
    get_settings(app).conversa
}

/// O modo Conversa está ligado? (Liga o chip no painel e aceita a fala "modo conversa".)
pub fn ativo(app: &AppHandle) -> bool {
    config(app).ativo
}

fn salvar(app: &AppHandle, c: ConversaConfig) {
    let mut s = get_settings(app);
    s.conversa = c;
    crate::settings::write_settings(app, s);
}

fn nome_assistente(cfg: &ConversaConfig) -> String {
    let n = cfg.nome_assistente.trim();
    if n.is_empty() {
        "Lia".into()
    } else {
        n.chars().take(40).collect()
    }
}

/// Threads de "interromper falando" ainda com o microfone aberto.
static ESCUTAS: AtomicU64 = AtomicU64::new(0);

/// Conta uma escuta enquanto viver (a contagem sobe antes de a thread nascer).
struct Escutando;

impl Drop for Escutando {
    fn drop(&mut self) {
        ESCUTAS.fetch_sub(1, Ordering::SeqCst);
    }
}

/// Espera (até 300 ms) as escutas invalidadas fecharem o microfone: nenhuma gravação nova começa
/// com o do "interromper falando" ainda aberto.
fn esperar_escutas() {
    for _ in 0..30 {
        if ESCUTAS.load(Ordering::SeqCst) == 0 {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

/// Gravação nova começou: a Conversa cala a própria fala e descarta a resposta que estava a caminho.
/// A fala do Ler não é tocada.
pub fn interromper(app: &AppHandle) {
    GERACAO.fetch_add(1, Ordering::SeqCst);
    esperar_escutas();
    // Quem nunca usou a Conversa para aqui: o leitor nem é consultado.
    if !FALANDO.swap(false, Ordering::SeqCst) {
        return;
    }
    let ocupado = app
        .try_state::<Arc<voz::VozState>>()
        .is_some_and(|st| st.leitor.estado().estado != "parado");
    if ocupado {
        voz::parar(app);
    }
}

/// "Nova conversa": esquece a memória e cala a fala.
pub fn nova_conversa(app: &AppHandle) {
    GERACAO.fetch_add(1, Ordering::SeqCst);
    trava(&MEMORIA).clear();
    trava(&FONTES).clear();
    let _ = app.emit("conversa-fontes", Vec::<FonteUi>::new());
    if FALANDO.swap(false, Ordering::SeqCst) {
        voz::parar(app);
    }
}

/// Uma pergunta falada: pesquisa se foi pedida, responde com a IA, fala a resposta e guarda o turno.
/// "Escreve...", "responde essa mensagem" e "reescreve isso" colam o texto da IA no campo em foco
/// (a seleção, se houver, é substituída); o resto só fala. `Err` vira um aviso.
pub async fn responder(app: &AppHandle, bruto: &str) -> Result<(), Falha> {
    // com a Lia desligada, esta vez só existe para o "sim" ou "não" de um "posso?"
    // do ditado: nada é respondido pela IA, colado nem reaberto (a sessão acaba aqui).
    if !ativo(app) {
        if let Some(ferramentas::Resp::Fala(fala)) =
            ferramentas::responder_pendente(app, bruto).await
        {
            voz::falar_lia(app, fala);
        }
        sessao_fim();
        return Ok(());
    }
    let inicio = Instant::now(); //
                                 // "Nova conversa" falado: esquece a memória; o que vem depois do pedido é a pergunta.
    let lingua = crate::tray_i18n::lingua(&get_settings(app)); //
    let falado = match regras::pede_nova_conversa(bruto, lingua) {
        Some(resto) => {
            nova_conversa(app);
            resto
        }
        None => bruto.to_string(),
    };
    let pergunta = falado.trim();
    if pergunta.is_empty() {
        return Ok(());
    }
    let cfg = config(app);
    // "Tchau": encerra a sessão sem responder. A pílula some quando a gravação termina.
    if regras::pede_encerrar(pergunta, &nome_assistente(&cfg), lingua) {
        sessao_fim();
        return Ok(());
    }
    // resposta a um "posso?", atalho de voz ou comando direto: valem sem IA.
    // "sim" à oferta de pesquisa: a pergunta original volta, com a busca forçada.
    let pergunta_oferecida;
    let mut busca_forcada = false;
    let pergunta = match ferramentas::antes_da_ia(app, pergunta).await {
        Some(ferramentas::Resp::Fala(fala)) => {
            let geracao = GERACAO.fetch_add(1, Ordering::SeqCst) + 1;
            guardar_turno(pergunta, &fala);
            comecar_fala(app, &cfg, geracao, fala);
            return Ok(());
        }
        Some(ferramentas::Resp::Pesquisar(q)) => {
            busca_forcada = true;
            pergunta_oferecida = q;
            pergunta_oferecida.as_str()
        }
        None => pergunta,
    };
    let configuracoes = get_settings(app);
    let falas = crate::tray_i18n::falas(&configuracoes);
    let ditado = configuracoes.ditado;
    if !ia::configurada(&ditado) {
        return Err(sem_resposta("sem IA escolhida para o modo Conversa"));
    }
    let geracao = GERACAO.fetch_add(1, Ordering::SeqCst) + 1;

    let historico = trava(&MEMORIA).clone();

    // "Explica isso": o texto selecionado vira contexto. Sem seleção guardada, lê a atual só pela
    // UI Automation: um "isso" no meio da pergunta não justifica um Ctrl+C sintético.
    let selecao = if regras::quer_selecao(pergunta, lingua) {
        let guardada = crate::overlay::selecao_do_painel();
        if guardada.trim().is_empty() {
            let lida = tauri::async_runtime::spawn_blocking(|| {
                crate::selecao::ler_uia(crate::selecao::PRAZO_FUNDO)
            })
            .await;
            match lida {
                Ok(crate::selecao::Uia::Texto(t)) if !t.trim().is_empty() => Some(t),
                _ => None,
            }
        } else {
            Some(guardada)
        }
    } else {
        None
    };

    let acao = regras::classificar(pergunta, selecao.is_some(), lingua);
    if acao != Acao::Falar {
        let sistema = regras::prompt_sistema_escrita(&nome_assistente(&cfg), lingua);
        let usuario =
            regras::prompt_usuario_escrita(&historico, pergunta, selecao.as_deref(), lingua);
        let texto = match ia::pedir(&ditado, &sistema, &usuario).await {
            Ok(t) => t,
            Err(e) => return falha_da_ia(geracao, e),
        };
        if GERACAO.load(Ordering::SeqCst) != geracao {
            return Ok(());
        }
        let texto = regras::limpar_escrita(&texto);
        if texto.is_empty() {
            return Err(sem_resposta("a IA respondeu vazio"));
        }
        colar(app, texto.clone()).await?;
        // O texto escrito fica na memória: "agora deixa mais curto" tem o que encurtar.
        guardar_turno(pergunta, &texto);
        let pronto = crate::tray_i18n::falas(&get_settings(app)).written_done;
        comecar_fala(app, &cfg, geracao, pronto);
        return Ok(());
    }

    // "pesquisa sobre isso": o assunto vem da última pergunta da conversa.
    let anterior = regras::refere_conversa(pergunta, lingua)
        .then(|| {
            historico
                .iter()
                .rev()
                .find(|t| !lalia_core::agente::so_confirmacao(&t.pergunta, lingua))
        })
        .flatten();
    let (fontes, busca) = if busca_forcada || regras::precisa_pesquisa(pergunta, lingua) {
        // só o assunto vai para o buscador, sem o "pesquisa na internet".
        let consulta = match anterior {
            Some(t) => regras::consulta_com_assunto(pergunta, &t.pergunta, lingua),
            None => regras::consulta_da_busca(pergunta, lingua),
        };
        let achadas = busca::buscar(&cfg.buscador, &consulta, lingua).await;
        let estado = busca::estado_da_busca(&achadas);
        (achadas, estado)
    } else {
        (Vec::new(), Busca::Desligada)
    };

    let sistema = regras::prompt_sistema_com_jeito(
        &regras::Prompt {
            assistente: &nome_assistente(&cfg),
            usuario: cfg.nome_usuario.trim(),
            apresentar: regras::apresentar_agora(cfg.apresentou),
            busca,
            lingua,
        },
        &cfg.jeito,
    );
    // oferta de pesquisa e ação dita de outro jeito: o que muda por turno vai depois.
    let sem_pesquisa = busca == Busca::Desligada;
    let acoes = if sem_pesquisa {
        ferramentas::acoes_para_associar(app, pergunta)
    } else {
        String::new()
    };
    let proativo = regras::prompt_proativo(
        busca,
        &regras::Proativa {
            oferta_pesquisa: &falas.lia_offer_search,
            posso: &falas.lia_can_i,
            acoes: &acoes,
            lingua,
        },
    );
    let sistema = if proativo.is_empty() {
        sistema
    } else {
        format!("{sistema}\n{proativo}")
    };
    // com fontes, a conversa de antes fica de fora: respostas de pesquisas antigas,
    // sobre outros assuntos, se misturavam às fontes desta.
    // menos a conversa a que a pergunta se refere ("pesquisa sobre isso").
    let historico: &[Turno] = if fontes.is_empty() {
        &historico
    } else {
        anterior.map(std::slice::from_ref).unwrap_or(&[])
    };
    let usuario = regras::prompt_usuario(historico, pergunta, selecao.as_deref(), &fontes, lingua);
    // com ferramentas ligadas, a IA pode pedir uma ação em vez de só falar. Com texto
    // de páginas na pergunta, a IA só fala.
    let plano = ferramentas::leva_ferramentas(&fontes)
        .then(|| ferramentas::planejar(app, pergunta, &sistema));
    // sem ferramenta, a resposta vai para a voz enquanto a IA ainda escreve.
    let (resposta, entrega) = match plano {
        Some(p) if !p.so_fala() => match ferramentas::pedir_ia(app, &ditado, &p, &usuario).await {
            Ok(t) => (t, None),
            Err(e) => return falha_da_ia(geracao, e),
        },
        outro => {
            let sistema = outro.map_or(sistema, |p| p.sistema);
            match pedir_falando(app, &cfg, &ditado, geracao, &sistema, &usuario, inicio).await? {
                // nada foi falado e a resposta só diz que agiu sem ter agido.
                Some((t, None)) if lalia_core::agente::afirma_acao(&t, lingua) => {
                    (falas.lia_not_understood.clone(), None)
                }
                Some(r) => r,
                None => return Ok(()),
            }
        }
    };

    // Uma gravação nova ou "nova conversa" chegou antes da resposta: ela não vale mais.
    if GERACAO.load(Ordering::SeqCst) != geracao {
        return Ok(());
    }
    let resposta = resposta.trim().to_string();
    if resposta.is_empty() {
        return Err(sem_resposta("a IA respondeu vazio"));
    }

    // Antes de fechar a fala: a pendência ("Posso fazer?") já existe quando a vez do usuário abrir.
    guardar_turno(pergunta, &resposta);
    if sem_pesquisa {
        ferramentas::guardar_oferta(app, pergunta, &resposta);
    }
    *trava(&FONTES) = fontes
        .iter()
        .map(|f| FonteUi {
            titulo: f.titulo.clone(),
            url: f.url.clone(),
            trecho: f.trecho.clone(),
        })
        .collect();
    // As fontes vão para a tela de configurações, se ela estiver aberta.
    let ui = trava(&FONTES).clone();
    let _ = app.emit("conversa-fontes", ui);
    if regras::apresentar_agora(cfg.apresentou) {
        // Relê a configuração: a IA pode ter demorado e o usuário pode ter mudado outra coisa.
        let mut atual = config(app);
        atual.apresentou = true;
        salvar(app, atual);
    }
    match entrega {
        // Já falou: fechar o canal deixa a leitura terminar o que falta.
        Some(tx) => {
            voz::leitor::guardar_ultimo(resposta);
            drop(tx);
            log::info!(
                "conversa: resposta completa em {} ms",
                inicio.elapsed().as_millis()
            );
        }
        None => comecar_fala(app, &cfg, geracao, resposta),
    }
    Ok(())
}

/// Pede a resposta em fluxo e manda cada frase para a voz assim que ela fecha. Devolve o texto
/// inteiro e o canal da leitura, ainda aberto (quem chama fecha depois de guardar o turno), ou
/// `None` se o pedido foi cancelado no meio. Falha antes da primeira frase é erro; depois dela, o
/// que já foi falado fica.
async fn pedir_falando(
    app: &AppHandle,
    cfg: &ConversaConfig,
    ditado: &crate::ditado::DitadoConfig,
    geracao: u64,
    sistema: &str,
    usuario: &str,
    inicio: Instant,
) -> Result<Option<(String, Option<mpsc::Sender<String>>)>, Falha> {
    let mut fluxo = regras::fluxo::Fluxo::default();
    let mut tx: Option<mpsc::Sender<String>> = None;
    let mut bruto = String::new();
    let mut retidas = Retidas::nova(crate::tray_i18n::lingua(&get_settings(app))); //
    let r = ia::pedir_em_fluxo(ditado, sistema, usuario, |pedaco| {
        if GERACAO.load(Ordering::SeqCst) != geracao {
            return false;
        }
        bruto.push_str(pedaco);
        let frases = retidas.filtrar(fluxo.empurrar(pedaco));
        entregar(app, cfg, geracao, inicio, &mut tx, frases);
        true
    })
    .await;
    if GERACAO.load(Ordering::SeqCst) != geracao {
        return Ok(None); // `tx` cai aqui; quem mudou a geração já calou a voz
    }
    let texto = match r {
        Ok(t) => {
            let frases = retidas.filtrar(fluxo.fechar());
            entregar(app, cfg, geracao, inicio, &mut tx, frases);
            t
        }
        Err(e) if tx.is_some() => {
            log::warn!("conversa: a IA falhou no meio da resposta: {e}");
            let frases = retidas.filtrar(fluxo.fechar());
            entregar(app, cfg, geracao, inicio, &mut tx, frases);
            let limpo = crate::actions::strip_think_block(&bruto);
            crate::actions::strip_invisible_chars(limpo)
        }
        Err(e) => return falha_da_ia(geracao, e).map(|()| None),
    };
    Ok(Some((texto, tx)))
}

/// Frase que diz ter agido ("estou escrevendo") sem ferramenta nenhuma fica retida: só vai para a
/// voz se uma pergunta vier depois ("Vou escrever a lista. Posso fazer?" é oferta, não mentira).
struct Retidas {
    lingua: lalia_core::Lingua,
    frases: Vec<String>,
}

impl Retidas {
    fn nova(lingua: lalia_core::Lingua) -> Self {
        Self {
            lingua,
            frases: Vec::new(),
        }
    }

    fn filtrar(&mut self, frases: Vec<String>) -> Vec<String> {
        let mut saida = Vec::new();
        for f in frases {
            if lalia_core::agente::afirma_acao(&f, self.lingua) {
                self.frases.push(f);
                continue;
            }
            if f.trim_end().ends_with('?') {
                saida.append(&mut self.frases);
            }
            saida.push(f);
        }
        saida
    }
}

/// Manda as frases para a leitura. A primeira abre a fala (e a sessão contínua).
fn entregar(
    app: &AppHandle,
    cfg: &ConversaConfig,
    geracao: u64,
    inicio: Instant,
    tx: &mut Option<mpsc::Sender<String>>,
    frases: Vec<String>,
) {
    for frase in frases {
        let frase = crate::actions::strip_invisible_chars(&frase);
        if frase.trim().is_empty() {
            continue;
        }
        if tx.is_none() {
            log::info!(
                "conversa: primeira frase da IA em {} ms",
                inicio.elapsed().as_millis()
            );
            *tx = voz::leitor::ler_em_partes(app, inicio, voz_da_lia(app));
            if tx.is_some() {
                acompanhar(app, cfg, geracao);
            }
        }
        if let Some(t) = tx {
            let _ = t.send(frase);
        }
    }
}

/// o painel entrou na Lia: sobe a IA local e o motor de voz em segundo plano, para
/// a primeira pergunta não esperar por eles. Nada espera nem avisa se falhar: o pedido real mostra o erro.
pub fn aquecer(app: &AppHandle) {
    if !ativo(app) {
        return;
    }
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        let ditado = get_settings(&a).ditado;
        if ditado.ia_lalia && ia::configurada(&ditado) {
            let _ = crate::ditado::ia_servidor::conexao(&ditado).await;
        }
    });
    let a = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Some(st) = a.try_state::<Arc<voz::VozState>>() {
            st.motor.aquecer(&a).await;
        }
    });
}

/// fala `texto` (um "posso?") e abre a vez do usuário para a resposta.
pub(crate) fn falar_e_escutar(app: &AppHandle, texto: String) {
    let cfg = config(app);
    let geracao = GERACAO.fetch_add(1, Ordering::SeqCst) + 1;
    comecar_fala(app, &cfg, geracao, texto);
}

/// Guarda o par pergunta/resposta na memória da conversa.
fn guardar_turno(pergunta: &str, resposta: &str) {
    let mut m = trava(&MEMORIA);
    m.push(Turno {
        pergunta: regras::cortar(pergunta, regras::MAX_CHARS_PERGUNTA).to_string(),
        resposta: resposta.to_string(),
    });
    regras::aparar(&mut m);
}

/// Fala `texto` e deixa a sessão pronta para a próxima vez do usuário.
fn comecar_fala(app: &AppHandle, cfg: &ConversaConfig, geracao: u64, texto: String) {
    voz::falar_lia(app, texto);
    acompanhar(app, cfg, geracao);
}

/// A fala já foi pedida à voz: marca a sessão e liga o que a acompanha (a próxima vez do usuário e
/// o "Interromper falando").
fn acompanhar(app: &AppHandle, cfg: &ConversaConfig, geracao: u64) {
    FALANDO.store(true, Ordering::SeqCst);
    SESSAO.store(true, Ordering::SeqCst);
    {
        let app = app.clone();
        std::thread::spawn(move || continuar(app, geracao));
    }
    if cfg.interromper_falando {
        let app = app.clone();
        ESCUTAS.fetch_add(1, Ordering::SeqCst);
        std::thread::spawn(move || escutar(app, geracao));
    }
}

/// Pedido de gravação feito pela voz por cima da resposta; vale por alguns segundos.
static PEDIDO_POR_VOZ: Mutex<Option<Instant>> = Mutex::new(None);
/// A gravação atual veio de uma interrupção falada: para sozinha no silêncio curto.
static SESSAO_POR_VOZ: AtomicBool = AtomicBool::new(false);
/// Silêncio que encerra a vez do usuário na Conversa (por cima da resposta ou na sessão).
const SILENCIO_POR_VOZ: Duration = Duration::from_millis(1000);
/// Sessão contínua aberta: depois de cada resposta falada, a Lalia volta a escutar sozinha.
static SESSAO: AtomicBool = AtomicBool::new(false);

pub fn sessao_ativa() -> bool {
    SESSAO.load(Ordering::SeqCst)
}

/// Marca o fim da sessão (a pílula e a gravação em curso são de quem chama). Também zera tudo o que
/// ela deixava para a próxima gravação (pedido e silêncio curto da fala por cima) e invalida as
/// threads de escuta (`GERACAO`), o que fecha o microfone do "Interromper falando".
pub fn sessao_fim() {
    SESSAO.store(false, Ordering::SeqCst);
    SESSAO_POR_VOZ.store(false, Ordering::SeqCst);
    *trava(&PEDIDO_POR_VOZ) = None;
    GERACAO.fetch_add(1, Ordering::SeqCst);
    esperar_escutas();
}

/// O painel entrou na Lia ou saiu dela com a gravação aberta: a sessão acaba, a fala cala e o áudio
/// gravado até aqui é descartado; quem chama abre a gravação nova, vazia, no modo escolhido.
pub fn sair_da_conversa(app: &AppHandle) {
    sessao_fim();
    if FALANDO.swap(false, Ordering::SeqCst) {
        voz::parar(app);
    }
}

/// Trocar de modo com uma gravação aberta obriga a recomeçá-la ao entrar na Lia ou sair dela: o que
/// foi falado num lado não vale no outro (um ditado não é pergunta, uma pergunta não é ditado).
/// Entre Ditado, Prompt e Ler a fala continua valendo.
pub(crate) fn troca_descarta_audio(de_lia: bool, para_lia: bool, gravando: bool) -> bool {
    de_lia != para_lia && gravando
}

/// Encerra a sessão de fora (Ctrl + Espaço, Esc): cala a fala, cancela a vez em curso e some.
pub fn encerrar(app: &AppHandle) {
    sessao_fim();
    GERACAO.fetch_add(1, Ordering::SeqCst);
    if FALANDO.swap(false, Ordering::SeqCst) {
        voz::parar(app);
    }
    crate::utils::descartar_operacao(app);
}

/// Quanto silêncio encerra a gravação agora. Na Conversa, antes de qualquer fala vale o limite da
/// sessão (`sessao_ociosa_seg`) e depois dela o silêncio curto; fora da Conversa, o `fixo` do ditado.
pub fn limite_silencio(app: &AppHandle, fixo: Duration, ouviu: bool) -> Duration {
    limite(
        crate::overlay::painel_em_conversa(),
        ouviu,
        fixo,
        config(app).sessao_ociosa_seg,
    )
}

fn limite(conversa: bool, ouviu: bool, fixo: Duration, ociosa_seg: u32) -> Duration {
    match (conversa, ouviu, ociosa_seg) {
        (false, _, _) => fixo,
        (true, true, _) => SILENCIO_POR_VOZ,
        (true, false, 0) => Duration::MAX,
        (true, false, s) => Duration::from_secs(u64::from(s)),
    }
}

/// Chamado quando uma gravação começa: `true` se ela foi pedida pela interrupção falada
/// (o painel abre no modo Conversa).
pub fn tomar_pedido_por_voz() -> bool {
    let pedido = trava(&PEDIDO_POR_VOZ)
        .take()
        .is_some_and(|t| t.elapsed() < Duration::from_secs(5));
    SESSAO_POR_VOZ.store(pedido, Ordering::SeqCst);
    if !pedido {
        *trava(&PERGUNTA_PRONTA) = None; // uma gravação do atalho nunca usa a de antes
    }
    pedido
}

/// Limite de silêncio da gravação atual, se ela veio de uma interrupção falada.
pub fn silencio_por_voz() -> Option<Duration> {
    SESSAO_POR_VOZ
        .load(Ordering::SeqCst)
        .then_some(SILENCIO_POR_VOZ)
}

fn falando(app: &AppHandle) -> bool {
    app.try_state::<Arc<voz::VozState>>().is_some_and(|st| {
        matches!(
            st.leitor.estado().estado.as_str(),
            "sintetizando" | "lendo" | "pausado"
        )
    })
}

/// Sessão contínua: quando a resposta termina de ser falada, abre a próxima vez do usuário (a
/// gravação começa no modo Conversa, como a interrupção falada). Sai se algo a invalidou no meio.
fn continuar(app: AppHandle, geracao: u64) {
    let vale = || SESSAO.load(Ordering::SeqCst) && GERACAO.load(Ordering::SeqCst) == geracao;
    let inicio = Instant::now();
    while !falando(&app) {
        if !vale() || inicio.elapsed() > Duration::from_secs(20) {
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    while falando(&app) {
        if !vale() {
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    if !vale() {
        return;
    }
    FALANDO.store(false, Ordering::SeqCst);
    *trava(&PEDIDO_POR_VOZ) = Some(Instant::now());
    if let Some(c) = app.try_state::<crate::TranscriptionCoordinator>() {
        c.send_external_input("transcribe", "conversa");
    }
}

/// Recebe o microfone durante a resposta: só a energia de cada quadro vai ao detector.
struct Escuta {
    detector: regras::eco::Interruptor,
    disparou: Arc<AtomicBool>,
}

impl handy_recorder::Sink for Escuta {
    fn process_chunk(&mut self, c: handy_recorder::AudioChunk<'_>) {
        let reais = (c.valid_frames * usize::from(c.channels)).min(c.samples.len());
        let mic = regras::eco::rms(&c.samples[..reais]);
        if self.detector.quadro(mic, voz::leitor::tomar_referencia()) {
            self.disparou.store(true, Ordering::SeqCst);
        }
    }
}

fn lendo(app: &AppHandle) -> bool {
    app.try_state::<Arc<voz::VozState>>()
        .is_some_and(|st| st.leitor.estado().estado == "lendo")
}

/// "Interromper falando": abre o microfone só enquanto a resposta toca. Se o usuário fala por
/// cima, cala a fala e começa a gravar a nova pergunta no modo Conversa. Nada é gravado aqui.
fn escutar(app: AppHandle, geracao: u64) {
    let guarda = Escutando;
    let vale = || GERACAO.load(Ordering::SeqCst) == geracao;
    // A síntese da primeira frase leva um tempo.
    let inicio = Instant::now();
    while !lendo(&app) {
        if !vale() || inicio.elapsed() > Duration::from_secs(20) {
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    let _ = voz::leitor::tomar_referencia();
    // O mesmo microfone do ditado; sem ele escolhido (ou fora da lista), o padrão do sistema.
    let device = get_settings(&app).selected_microphone.and_then(|nome| {
        handy_recorder::list_input_devices()
            .ok()?
            .into_iter()
            .find(|d| d.name == nome)
            .map(|d| d.id)
    });
    let rec = match handy_recorder::Recorder::open(handy_recorder::RecorderConfig {
        device,
        ..handy_recorder::RecorderConfig::speech()
    }) {
        Ok(r) => r,
        Err(e) => {
            log::warn!("conversa: microfone indisponível para interromper: {e}");
            return;
        }
    };
    let disparou = Arc::new(AtomicBool::new(false));
    if rec
        .start(Escuta {
            detector: regras::eco::Interruptor::novo(),
            disparou: disparou.clone(),
        })
        .is_err()
    {
        return;
    }
    while !disparou.load(Ordering::SeqCst) {
        if !vale() || !lendo(&app) {
            return; // `rec` cai aqui e fecha o microfone.
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    drop(rec);
    drop(guarda); // `interromper` espera as escutas: esta já fechou o microfone.
    if !vale() {
        return;
    }
    log::info!("conversa: fala por cima da resposta; gravando a nova pergunta");
    interromper(&app);
    *trava(&PEDIDO_POR_VOZ) = Some(Instant::now());
    if let Some(c) = app.try_state::<crate::TranscriptionCoordinator>() {
        c.send_external_input("transcribe", "conversa");
    }
}

/// Ao abrir uma fonte, só vale uma URL http(s) da última resposta.
fn fonte_permitida(url: &str) -> bool {
    (url.starts_with("https://") || url.starts_with("http://"))
        && trava(&FONTES).iter().any(|f| f.url == url)
}

#[tauri::command]
#[specta::specta]
pub fn conversa_obter_config(app: AppHandle) -> ConversaConfig {
    config(&app)
}

/// Salva a configuração. O "já se apresentou" continua o que estava: só a conversa muda isso.
#[tauri::command]
#[specta::specta]
pub fn conversa_salvar_config(app: AppHandle, nova: ConversaConfig) -> Result<(), String> {
    let atual = config(&app);
    let mut nova = nova;
    nova.apresentou = atual.apresentou;
    nova.nome_assistente = nova.nome_assistente.chars().take(40).collect();
    nova.nome_usuario = nova.nome_usuario.chars().take(40).collect();
    if !matches!(nova.buscador.as_str(), "" | "brave" | "tavily") {
        nova.buscador = String::new();
    }
    nova.jeito = jeito_valido(&nova.jeito);
    if !voz::motor::VOZES.iter().any(|(id, _)| *id == nova.voz) {
        nova.voz = String::new();
    }
    // o "Ei Lia" só muda pelo `ei_lia_definir` (a bandeja também o muda).
    nova.ei_lia = atual.ei_lia;
    let ativo_mudou = atual.ativo != nova.ativo; //
    salvar(&app, nova);
    if ativo_mudou {
        crate::ei_lia::aplicar(&app); // sem a Lia, o "Ei Lia" fecha o microfone
    }
    Ok(())
}

/// "Ouvir": a Lia diz uma frase com a voz que está salva.
#[tauri::command]
#[specta::specta]
pub fn conversa_ouvir_voz(app: AppHandle) {
    let amostra = crate::tray_i18n::falas(&get_settings(&app)).lia_voice_sample;
    voz::falar_lia(&app, amostra);
}

#[tauri::command]
#[specta::specta]
pub fn conversa_guardar_chave_busca(chave: String) -> Result<(), String> {
    busca::guardar_chave(&chave)
}

#[tauri::command]
#[specta::specta]
pub fn conversa_chave_busca_existe() -> bool {
    busca::chave().is_some()
}

#[tauri::command]
#[specta::specta]
pub fn conversa_nova(app: AppHandle) {
    nova_conversa(&app);
}

#[tauri::command]
#[specta::specta]
pub fn conversa_fontes() -> Vec<FonteUi> {
    trava(&FONTES).clone()
}

#[tauri::command]
#[specta::specta]
pub fn conversa_abrir_fonte(app: AppHandle, url: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    if !fonte_permitida(&url) {
        return Err("fonte fora da última resposta".into());
    }
    app.opener()
        .open_url(url, None::<String>)
        .map_err(|e| e.to_string())
}

/// a gravação que começar nos próximos segundos abre na Lia (o "Ei Lia" usa o
/// mesmo pedido da fala por cima da resposta).
pub fn pedir_por_voz() {
    *trava(&PEDIDO_POR_VOZ) = Some(Instant::now());
}

/// A pergunta dita junto com o nome ("Lia, que horas são?"): a gravação que o "Ei Lia" abre acaba no
/// silêncio curto e responde a ela, sem pedir para repetir.
static PERGUNTA_PRONTA: Mutex<Option<(String, Instant)>> = Mutex::new(None);
/// Depois disso, a pergunta é velha: a gravação que ela pedia não começou.
const PRAZO_PERGUNTA: Duration = Duration::from_secs(10);

pub fn guardar_pergunta_pronta(texto: String) {
    *trava(&PERGUNTA_PRONTA) = Some((texto, Instant::now()));
}

pub fn tem_pergunta_pronta() -> bool {
    trava(&PERGUNTA_PRONTA)
        .as_ref()
        .is_some_and(|(_, t)| t.elapsed() < PRAZO_PERGUNTA)
}

pub fn tomar_pergunta_pronta() -> Option<String> {
    trava(&PERGUNTA_PRONTA)
        .take()
        .filter(|(_, t)| t.elapsed() < PRAZO_PERGUNTA)
        .map(|(p, _)| p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn voz_da_lia_cai_na_da_leitura() {
        assert_eq!(voz_escolhida("M3", "F2"), "M3");
        assert_eq!(voz_escolhida("", "F2"), "F2");
        assert_eq!(voz_escolhida("X9", "F2"), "F2");
        assert_eq!(voz_escolhida("m3", "F2"), "F2");
    }

    #[test]
    fn config_antiga_sem_voz_e_jeito_abre_igual() {
        let antiga = r#"{"ativo":false,"nome_assistente":"Ana","nome_usuario":"","apresentou":true,
            "buscador":"brave","interromper_falando":false,"sessao_ociosa_seg":12}"#;
        let c: ConversaConfig = serde_json::from_str(antiga).unwrap();
        assert_eq!((c.voz.as_str(), c.jeito.as_str()), ("", "equilibrada"));
        assert!(!c.ativo && c.apresentou && c.sessao_ociosa_seg == 12);
        assert_eq!(c.nome_assistente, "Ana");
        let d = ConversaConfig::default();
        assert_eq!((d.voz.as_str(), d.jeito.as_str()), ("", "equilibrada"));
        // Um jeito que não existe volta ao padrão.
        assert_eq!(jeito_valido("agressiva"), "equilibrada");
        assert_eq!(jeito_valido(""), "equilibrada");
        assert_eq!(jeito_valido("direta"), "direta");
    }

    #[test]
    fn frase_que_diz_ter_agido_so_vai_com_pergunta_depois() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let mut r = Retidas::nova(lalia_core::Lingua::Pt);
        assert_eq!(
            r.filtrar(v(&["Claro!", "Estou escrevendo."])),
            v(&["Claro!"])
        );
        assert_eq!(
            r.filtrar(v(&["Mais alguma coisa"])),
            v(&["Mais alguma coisa"])
        );
        let mut r = Retidas::nova(lalia_core::Lingua::Pt);
        assert_eq!(
            r.filtrar(v(&["Vou escrever a lista.", "Posso fazer?"])),
            v(&["Vou escrever a lista.", "Posso fazer?"])
        );
        let mut r = Retidas::nova(lalia_core::Lingua::En);
        assert_eq!(
            r.filtrar(v(&["Done, I wrote it.", "The sky is blue."])),
            v(&["The sky is blue."])
        );
    }

    #[test]
    fn nome_vazio_vira_lia() {
        let mut c = ConversaConfig::default();
        assert_eq!(nome_assistente(&c), "Lia");
        c.nome_assistente = "  Ana  ".into();
        assert_eq!(nome_assistente(&c), "Ana");
    }

    #[test]
    fn so_fonte_da_ultima_resposta_abre() {
        *trava(&FONTES) = vec![FonteUi {
            titulo: "IBGE".into(),
            url: "https://www.ibge.gov.br/x".into(),
            trecho: String::new(),
        }];
        assert!(fonte_permitida("https://www.ibge.gov.br/x"));
        assert!(!fonte_permitida("https://outro.exemplo.com/"));
        assert!(!fonte_permitida("file:///C:/Windows/win.ini"));
        trava(&FONTES).clear();
    }
}

#[cfg(test)]
mod testes_sessao {
    use super::*;

    #[test]
    fn limites_da_sessao() {
        let fixo = Duration::from_secs(5);
        assert_eq!(limite(false, false, fixo, 30), fixo);
        assert_eq!(limite(false, true, fixo, 30), fixo);
        // Conversa: espera a primeira fala pelo limite da sessão, depois 1 s de silêncio.
        assert_eq!(limite(true, false, fixo, 30), Duration::from_secs(30));
        assert_eq!(limite(true, true, fixo, 30), Duration::from_secs(1));
        assert_eq!(limite(true, false, fixo, 0), Duration::MAX);
    }

    #[test]
    fn fim_da_sessao_zera_o_que_ela_deixava() {
        SESSAO.store(true, Ordering::SeqCst);
        SESSAO_POR_VOZ.store(true, Ordering::SeqCst);
        *trava(&PEDIDO_POR_VOZ) = Some(Instant::now());
        let antes = GERACAO.load(Ordering::SeqCst);
        sessao_fim(); // também é o que o Esc chama
        assert!(!sessao_ativa());
        // O ditado seguinte não herda o silêncio de 1 s nem o pedido da Conversa.
        assert_eq!(silencio_por_voz(), None);
        assert!(!tomar_pedido_por_voz());
        // As threads de escuta (e o microfone do barge-in) saem.
        assert!(GERACAO.load(Ordering::SeqCst) > antes);
    }

    #[test]
    fn entrar_na_lia_ou_sair_dela_com_gravacao_descarta_o_audio() {
        // Ditado -> Lia, Prompt -> Lia e Ler -> Lia: o ditado não vira pergunta.
        assert!(troca_descarta_audio(false, true, true));
        // Lia -> Ditado: a pergunta não vira ditado.
        assert!(troca_descarta_audio(true, false, true));
        // Sem gravação aberta não há o que descartar.
        assert!(!troca_descarta_audio(true, false, false));
        assert!(!troca_descarta_audio(false, true, false));
        // Entre os modos de ditado a fala continua valendo.
        assert!(!troca_descarta_audio(false, false, true));
        assert!(!troca_descarta_audio(true, true, true));
    }

    #[test]
    fn pedido_cancelado_pela_troca_nao_vira_aviso() {
        let geracao = GERACAO.fetch_add(1, Ordering::SeqCst) + 1;
        // Ainda valendo: a falha da IA é um aviso de verdade.
        assert!(falha_da_ia(geracao, "timeout".into()).is_err());
        // A troca de modo (que fecha a sessão e muda a geração) invalidou o pedido: sem aviso.
        sessao_fim();
        assert!(falha_da_ia(geracao, "cancelado".into()).is_ok());
    }
}
