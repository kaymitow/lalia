// leitor em voz alta, voz para agentes, API local da extensão e livros em áudio.
// Texto -> lalia-core (normalizar, dicionário, frases) -> motor audio.cpp (Supertonic 3) -> rodio ou WAV.
pub mod fila;
pub mod fila_ouvir; //
pub mod ia_leitura; //
pub mod leitor;
pub mod livros;
pub mod local_api;
pub mod motor;
pub mod personagens; //
pub mod revisao; //
mod revisao_ia; //
pub mod wav;

use crate::actions::ShortcutAction;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

#[derive(Serialize, Deserialize, Debug, Clone, Type)]
#[serde(default)]
pub struct VozConfig {
    /// Pasta do motor e dos modelos; `None` usa a pasta de dados da Lalia.
    pub pasta: Option<String>,
    /// Legado: os livros ficam na pasta de arquivos (`pastas`). Só a migração lê este campo.
    pub pasta_livros: Option<String>,
    /// Id de `motor::VOZES` (F1 a F5, M1 a M5). Id desconhecido usa F1.
    pub voz: String,
    /// 0,5 a 2.
    pub velocidade: f32,
    /// "auto", "cpu" ou "vulkan".
    pub backend: String,
    /// Minutos sem uso até fechar o motor (0 = nunca).
    pub ociosidade_min: u32,
    /// Uma linha por palavra: `escrita = como falar`.
    pub dicionario: String,
    /// Transcrever de volta cada trecho do livro e refazer o que saiu errado.
    pub conferir_livros: bool,
    // opções de IA (desligadas por padrão; sem IA configurada não fazem nada).
    /// Antes de ler um texto longo, lê antes um resumo feito pela IA.
    #[serde(default)]
    pub resumir_antes: bool,
    /// Nos livros, a IA marca quem fala e cada personagem ganha uma voz.
    #[serde(default)]
    pub vozes_personagem: bool,
    /// Só o hash do token da extensão fica guardado.
    pub token_hash: Option<String>,
    // recursos da rodada 3 (ligados por padrão). Desligados somem das telas e dos atalhos.
    /// Modo revisão no painel.
    pub revisao: bool,
    /// Fila "Ouvir depois" (pela tela, pela voz e pela API /v1/fila).
    pub ouvir_depois: bool,
}

impl Default for VozConfig {
    fn default() -> Self {
        Self {
            pasta: None,
            pasta_livros: None,
            voz: "F1".into(),
            velocidade: 1.0,
            backend: "auto".into(),
            ociosidade_min: 5,
            dicionario: String::new(),
            conferir_livros: true,
            resumir_antes: false,
            vozes_personagem: false,
            token_hash: None,
            revisao: true,
            ouvir_depois: true,
        }
    }
}

pub fn config(app: &AppHandle) -> VozConfig {
    crate::settings::get_settings(app).voz
}

pub fn salvar_config(app: &AppHandle, voz: VozConfig) {
    let mut s = crate::settings::get_settings(app);
    s.voz = voz;
    crate::settings::write_settings(app, s);
}

/// "escrita = fala" por linha; linha sem `=` ou vazia é ignorada.
pub fn dicionario(cfg: &VozConfig) -> Vec<lalia_core::dicionario::Entrada> {
    cfg.dicionario
        .lines()
        .filter_map(|l| {
            let (a, b) = l.split_once('=')?;
            let (a, b) = (a.trim(), b.trim());
            (!a.is_empty() && !b.is_empty()).then(|| lalia_core::dicionario::Entrada {
                escrever: a.into(),
                ouvir: vec![],
                falar: Some(b.into()),
            })
        })
        .collect()
}

#[derive(Default)]
pub struct VozState {
    pub motor: motor::Motor,
    pub leitor: leitor::Leitor,
    pub api: local_api::ApiEstado,
    pub livros: livros::Livros,
}

fn estado(app: &AppHandle) -> Arc<VozState> {
    app.state::<Arc<VozState>>().inner().clone()
}

/// Chamado uma vez no setup.
pub fn iniciar(app: &AppHandle, falar: Option<String>) {
    let cfg = config(app);
    let st = VozState {
        api: local_api::ApiEstado::com_hash(cfg.token_hash),
        ..Default::default()
    };
    app.manage(Arc::new(st));
    local_api::iniciar(app.clone());
    motor::Motor::vigiar_ociosidade(app.clone());
    // Só em build de desenvolvimento: deixa testar o pareamento sem clicar na tela.
    #[cfg(debug_assertions)]
    if std::env::var_os("LALIA_CODIGO_TESTE").is_some() {
        let c = app.state::<Arc<VozState>>().api.novo_codigo();
        log::warn!("LALIA_CODIGO_TESTE={c}");
    }
    #[cfg(debug_assertions)]
    if let Some(caminho) = std::env::var_os("LALIA_LIVRO_TESTE") {
        match importar_arquivo(app, &caminho.to_string_lossy()) {
            Ok(l) => log::warn!("LALIA_LIVRO_TESTE {:?}", livros::gerar(app, l.id)),
            Err(e) => log::warn!("LALIA_LIVRO_TESTE erro: {e}"),
        }
    }
    if let Some(t) = falar {
        leitor::ler(app, t);
    }
}

/// Ao sair: não deixa o motor órfão.
pub fn encerrar(app: &AppHandle) {
    if let Some(st) = app.try_state::<Arc<VozState>>() {
        st.motor.encerrar_agora();
    }
}

/// O idioma em que um texto é lido (voz e números por extenso): o do próprio texto; se ele é curto
/// ou não decide, o "Idioma que você fala". As falas da Lalia saem no idioma do usuário porque já
/// chegam nele.
pub fn lingua_do_texto(app: &AppHandle, texto: &str) -> lalia_core::Lingua {
    lalia_core::Lingua::do_texto(texto)
        .unwrap_or_else(|| crate::tray_i18n::lingua(&crate::settings::get_settings(app)))
}

/// `lalia --falar "texto"` e o atalho de texto: fala sem passar pela tela.
pub fn falar(app: &AppHandle, texto: String) {
    leitor::ler(app, texto.chars().take(20_000).collect());
}

/// fala com a voz da Lia (resposta, lembrete, erro falado). A leitura em voz
/// alta usa `falar`, com a voz da leitura.
pub fn falar_lia(app: &AppHandle, texto: String) {
    leitor::ler_voz(
        app,
        texto.chars().take(20_000).collect(),
        crate::conversa::voz_da_lia(app),
    );
}

pub fn parar(app: &AppHandle) {
    fila_ouvir::parou(app);
    if let Some(st) = app.try_state::<Arc<VozState>>() {
        st.leitor.parar(app);
    }
}

// Atalhos globais: só `start` (ao apertar) faz algo.
pub struct LerSelecaoAction;
pub struct PararLeituraAction;

impl ShortcutAction for LerSelecaoAction {
    fn start(&self, app: &AppHandle, _id: &str, _atalho: &str) {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            match leitor::copiar_selecao(&app).await {
                Some(t) => falar(&app, t),
                None => log::info!("ler seleção: nada selecionado"),
            }
        });
    }
    fn stop(&self, _app: &AppHandle, _id: &str, _atalho: &str) {}
}

impl ShortcutAction for PararLeituraAction {
    fn start(&self, app: &AppHandle, _id: &str, _atalho: &str) {
        parar(app);
    }
    fn stop(&self, _app: &AppHandle, _id: &str, _atalho: &str) {}
}

pub fn atalhos_padrao() -> Vec<crate::settings::ShortcutBinding> {
    // Mesma regra dos atalhos do ditado: Ctrl+Shift+L e Ctrl+Shift+K são do Excel e do VS Code.
    #[cfg(target_os = "windows")]
    let (ler, parar) = ("ctrl+shift+alt+l", "ctrl+shift+alt+k");
    #[cfg(target_os = "macos")]
    let (ler, parar) = ("option+shift+l", "option+shift+k");
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let (ler, parar) = ("ctrl+alt+shift+l", "ctrl+alt+shift+k");
    let b = |id: &str, nome: &str, desc: &str, atalho: &str| crate::settings::ShortcutBinding {
        id: id.into(),
        name: nome.into(),
        description: desc.into(),
        default_binding: atalho.into(),
        current_binding: atalho.into(),
    };
    vec![
        b(
            "ler_selecao",
            "Ler seleção",
            "Lê em voz alta o texto selecionado.",
            ler,
        ),
        b(
            "parar_leitura",
            "Parar leitura",
            "Para a leitura em voz alta.",
            parar,
        ),
    ]
}

// ---------- comandos para a interface ----------

type R<T> = Result<T, String>;

#[tauri::command]
#[specta::specta]
pub fn voz_estado_motor(app: AppHandle) -> motor::EstadoMotor {
    estado(&app).motor.estado(&app)
}

/// Baixa o que falta em segundo plano; o andamento vem pelo evento `voz-progresso`.
#[tauri::command]
#[specta::specta]
pub fn voz_baixar(app: AppHandle) -> R<()> {
    let st = estado(&app);
    if st.motor.estado(&app).baixando {
        return Err("já está baixando".into());
    }
    tauri::async_runtime::spawn(async move {
        if let Err(e) = st.motor.instalar(&app).await {
            log::error!("download da voz: {e}");
        }
    });
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn voz_cancelar_download(app: AppHandle) {
    estado(&app).motor.cancelar_download();
}

#[tauri::command]
#[specta::specta]
pub fn voz_obter_config(app: AppHandle) -> VozConfig {
    VozConfig {
        token_hash: None,
        ..config(&app)
    }
}

#[tauri::command]
#[specta::specta]
pub fn voz_salvar_config(app: AppHandle, config_nova: VozConfig) -> R<()> {
    if !motor::VOZES.iter().any(|(id, _)| *id == config_nova.voz) {
        return Err("voz desconhecida".into());
    }
    if !matches!(config_nova.backend.as_str(), "auto" | "cpu" | "vulkan") {
        return Err("backend desconhecido".into());
    }
    let atual = config(&app);
    let mudou_motor = atual.pasta != config_nova.pasta || atual.backend != config_nova.backend;
    salvar_config(
        &app,
        VozConfig {
            velocidade: if config_nova.velocidade.is_finite() {
                config_nova.velocidade.clamp(0.5, 2.0)
            } else {
                1.0
            },
            token_hash: atual.token_hash,
            ..config_nova
        },
    );
    if mudou_motor {
        let st = estado(&app);
        tauri::async_runtime::spawn(async move { st.motor.encerrar().await });
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn voz_estado_leitor(app: AppHandle) -> leitor::EstadoLeitor {
    estado(&app).leitor.estado()
}

#[tauri::command]
#[specta::specta]
pub fn voz_ler(app: AppHandle, texto: String) {
    falar(&app, texto);
}

#[tauri::command]
#[specta::specta]
pub fn voz_ler_selecao(app: AppHandle) {
    LerSelecaoAction.start(&app, "ler_selecao", "");
}

#[tauri::command]
#[specta::specta]
pub fn voz_pausar(app: AppHandle) {
    estado(&app).leitor.pausar();
}

#[tauri::command]
#[specta::specta]
pub fn voz_retomar(app: AppHandle) {
    estado(&app).leitor.retomar();
}

#[tauri::command]
#[specta::specta]
pub fn voz_parar(app: AppHandle) {
    parar(&app);
}

#[tauri::command]
#[specta::specta]
pub fn voz_pular(app: AppHandle) {
    estado(&app).leitor.pular();
}

/// Código de 6 dígitos para parear a extensão (vale 2 min).
#[tauri::command]
#[specta::specta]
pub fn voz_novo_codigo(app: AppHandle) -> String {
    estado(&app).api.novo_codigo()
}

#[tauri::command]
#[specta::specta]
pub fn voz_extensao_pareada(app: AppHandle) -> bool {
    estado(&app).api.pareado()
}

#[tauri::command]
#[specta::specta]
pub fn voz_desparear(app: AppHandle) {
    estado(&app).api.desparear();
    let mut c = config(&app);
    c.token_hash = None;
    salvar_config(&app, c);
}

/// Caminho do executável, para os exemplos de hook.
#[tauri::command]
#[specta::specta]
pub fn voz_caminho_exe() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "lalia".into())
}

#[tauri::command]
#[specta::specta]
pub async fn livro_importar(app: AppHandle, caminho: String) -> R<livros::LivroUi> {
    // PDF e imagem passam pelo OCR (segundos): fora da thread da interface.
    tauri::async_runtime::spawn_blocking(move || importar_arquivo(&app, &caminho))
        .await
        .map_err(|e| e.to_string())?
}

fn importar_arquivo(app: &AppHandle, caminho: &str) -> R<livros::LivroUi> {
    let p = std::path::Path::new(caminho);
    let meta = std::fs::metadata(p).map_err(|e| e.to_string())?;
    if meta.len() > livros::LIMITE_ARQUIVO {
        return Err("arquivo grande demais (limite de 200 MB)".into());
    }
    let nome = p
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or("nome de arquivo inválido")?;
    let bytes = std::fs::read(p).map_err(|e| e.to_string())?;
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    if matches!(ext.as_str(), "pdf" | "png" | "jpg" | "jpeg") {
        return importar_ocr(app, p, nome, &ext, &bytes);
    }
    livros::importar(&livros::raiz(app), nome, &bytes)
}

/// PDF e imagem: o OCR do Windows lê o texto, e cada 10 páginas viram um capítulo.
fn importar_ocr(
    app: &AppHandle,
    caminho: &std::path::Path,
    nome: &str,
    ext: &str,
    bytes: &[u8],
) -> R<livros::LivroUi> {
    use crate::conversa::ocr;
    let s = crate::settings::get_settings(app);
    let f = crate::tray_i18n::falas(&s);
    let lingua = crate::tray_i18n::lingua(&s);
    let erro = |e: ocr::Erro| match e {
        ocr::Erro::SemMotor => f.book_ocr_missing.clone(),
        _ => f.book_ocr_failed.clone(),
    };
    let paginas = if ext == "pdf" {
        // Com 0 páginas pedidas, só abre o PDF e conta: o teto vale antes de gastar o OCR.
        let total = ocr::pdf(bytes, 0, lingua, |_, _| {}).map_err(&erro)?.total;
        if total > livros::MAX_PAGINAS_OCR {
            return Err(f
                .book_too_many_pages
                .replace("{n}", &total.to_string())
                .replace("{max}", &livros::MAX_PAGINAS_OCR.to_string()));
        }
        ocr::pdf(bytes, total, lingua, |_, _| {})
            .map_err(&erro)?
            .paginas
    } else {
        vec![ocr::imagem(bytes, lingua).map_err(&erro)?]
    };
    let capitulos = livros::capitulos_de_paginas(&paginas, |a, b| {
        if a == b {
            f.book_page.replace("{n}", &a.to_string())
        } else {
            f.book_pages
                .replace("{a}", &a.to_string())
                .replace("{b}", &b.to_string())
        }
    });
    if capitulos.is_empty() {
        return Err(f.book_no_text.clone());
    }
    let titulo = caminho
        .file_stem()
        .and_then(|n| n.to_str())
        .unwrap_or(nome)
        .to_string();
    let livro = lalia_core::livro::Livro {
        titulo,
        autor: None,
        capitulos,
    };
    livros::guardar_livro(&livros::raiz(app), livro, nome, bytes)
}

#[tauri::command]
#[specta::specta]
pub fn livro_listar(app: AppHandle) -> Vec<livros::ResumoLivro> {
    livros::listar(&livros::raiz(&app))
}

#[tauri::command]
#[specta::specta]
pub fn livro_obter(app: AppHandle, id: String) -> R<livros::LivroUi> {
    livros::carregar(&livros::raiz(&app), &id)
}

#[tauri::command]
#[specta::specta]
pub fn livro_salvar(app: AppHandle, livro: livros::LivroUi) -> R<livros::LivroUi> {
    // A geração trabalha com o texto de quando começou: salvar no meio deixaria áudio velho
    // marcado como pronto num capítulo editado.
    if estado(&app).livros.ocupado().as_deref() == Some(livro.id.as_str()) {
        return Err("o livro está sendo gerado ou juntado; espere ou cancele para editar".into());
    }
    livros::salvar(&livros::raiz(&app), livro)
}

#[tauri::command]
#[specta::specta]
pub fn livro_gerar(app: AppHandle, id: String) -> R<()> {
    livros::gerar(&app, id)
}

#[tauri::command]
#[specta::specta]
pub fn livro_pausar(app: AppHandle, pausar: bool) {
    estado(&app).livros.pausar(pausar);
}

#[tauri::command]
#[specta::specta]
pub fn livro_cancelar(app: AppHandle) {
    estado(&app).livros.cancelar();
}

#[tauri::command]
#[specta::specta]
pub fn livro_gerando(app: AppHandle) -> Option<String> {
    estado(&app).livros.gerando()
}

/// Pasta do livro (para abrir no explorador de arquivos).
#[tauri::command]
#[specta::specta]
pub fn livro_pasta(app: AppHandle, id: String) -> R<String> {
    let p = livros::raiz(&app).join(&id);
    livros::carregar(&livros::raiz(&app), &id)?;
    Ok(p.display().to_string())
}

// áudio único do livro (juntar capítulos).
#[tauri::command]
#[specta::specta]
pub async fn livro_juntar(app: AppHandle, id: String) -> R<livros::Juntado> {
    livros::juntar_agora(&app, id).await
}

#[tauri::command]
#[specta::specta]
pub fn livro_juntado(app: AppHandle, id: String) -> Option<livros::Juntado> {
    livros::juntado(&livros::raiz(&app), &id)
}

// resumo de um capítulo para o botão "Resumo do capítulo". `None` sem IA (silencioso).
#[tauri::command]
#[specta::specta]
pub async fn livro_resumir_capitulo(app: AppHandle, id: String, indice: u32) -> R<Option<String>> {
    let livro = livros::carregar(&livros::raiz(&app), &id)?;
    let cap = livro
        .capitulos
        .get(indice as usize)
        .ok_or("capítulo inexistente")?;
    let ditado = crate::settings::get_settings(&app).ditado;
    Ok(ia_leitura::resumir(&ditado, &cap.texto).await)
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn dicionario_le_linhas_validas() {
        let c = VozConfig {
            dicionario: "Lalia = To-ada\nsem igual\n = vazio\nKDE=ca de e\n".into(),
            ..Default::default()
        };
        let d = dicionario(&c);
        assert_eq!(d.len(), 2);
        assert_eq!(d[1].escrever, "KDE");
        assert_eq!(d[1].falar.as_deref(), Some("ca de e"));
    }

    #[test]
    fn config_antiga_sem_campos_usa_padrao() {
        let c: VozConfig = serde_json::from_str("{}").unwrap();
        assert_eq!(c.voz, "F1");
        assert_eq!(c.velocidade, 1.0);
    }
}
