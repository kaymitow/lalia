//! Comandos do frontend para as telas Dicionário, Snippets, Prompt e Limpeza e IA.
use super::receitas::{self, Receita};
use super::{cofre, ia, DitadoConfig};
use crate::managers::history::HistoryManager;
use crate::settings::{get_settings, write_settings};
use serde::{Deserialize, Serialize};
use specta::Type;
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Grava a configuração inteira. `custom_words` (o vocabulário do motor) acompanha o dicionário.
#[tauri::command]
#[specta::specta]
pub fn ditado_salvar(app: AppHandle, config: DitadoConfig) -> Result<(), String> {
    let mut s = get_settings(&app);
    let a = &s.ditado;
    let ia_antes = (&a.ia_lalia, &a.ia_url, &a.ia_modelo, &a.ia_local_modelo);
    let ia_agora = (
        &config.ia_lalia,
        &config.ia_url,
        &config.ia_modelo,
        &config.ia_local_modelo,
    );
    if ia_antes != ia_agora {
        ia::esquecer_resultado();
    }
    s.custom_words = config.palavras();
    s.ditado = DitadoConfig {
        migrado: true,
        ..config
    };
    write_settings(&app, s);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn ditado_chave_definir(chave: String) -> Result<(), String> {
    cofre::guardar(&chave)
}

#[tauri::command]
#[specta::specta]
pub fn ditado_chave_existe() -> bool {
    cofre::ler().is_some()
}

/// Lista os modelos do servidor de IA: serve de teste de conexão.
#[tauri::command]
#[specta::specta]
pub async fn ditado_ia_modelos(app: AppHandle) -> Result<Vec<String>, String> {
    ia::modelos(&get_settings(&app).ditado).await
}

/// Pasta das receitas (criada com as receitas padrão se não existir).
#[tauri::command]
#[specta::specta]
pub fn ditado_receitas_pasta(app: AppHandle) -> Result<String, String> {
    let pasta = receitas::pasta(&app, &get_settings(&app).ditado)?;
    receitas::garantir(&pasta).map_err(|e| e.to_string())?;
    Ok(pasta.to_string_lossy().to_string())
}

#[tauri::command]
#[specta::specta]
pub fn ditado_receitas(app: AppHandle) -> Result<Vec<Receita>, String> {
    let pasta = ditado_receitas_pasta(app)?;
    Ok(receitas::listar(std::path::Path::new(&pasta)))
}

#[tauri::command]
#[specta::specta]
pub fn ditado_abrir_pasta(app: AppHandle, pasta: String) -> Result<(), String> {
    use tauri_plugin_opener::OpenerExt;
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    app.opener()
        .open_path(pasta, None::<&str>)
        .map_err(|e| e.to_string())
}

/// Pasta das notas rápidas: `Documentos\Lalia\Notas` (ver `pastas`).
#[tauri::command]
#[specta::specta]
pub fn ditado_notas_pasta(app: AppHandle) -> String {
    super::acoes::pasta_notas(&app)
        .to_string_lossy()
        .to_string()
}

/// Prévia do prompt confirmada: esconde a janela da Lalia para o foco voltar ao app de origem e cola.
#[tauri::command]
#[specta::specta]
pub async fn ditado_colar_previa(app: AppHandle, texto: String) -> Result<(), String> {
    use tauri::Manager;
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.hide();
    }
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(350));
        crate::clipboard::paste_com(texto, app, false).map(|_| ())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Botão "Colar" da pílula (ouvir antes de colar): cola o texto que a Lalia leu e esperava.
#[tauri::command]
#[specta::specta]
pub async fn ditado_colar_pendente(app: AppHandle) -> Result<(), String> {
    let Some((texto, enviar)) = super::acoes::colar_pendente(&app) else {
        return Err("nada esperando".into());
    };
    tauri::async_runtime::spawn_blocking(move || {
        std::thread::sleep(std::time::Duration::from_millis(350));
        crate::clipboard::paste_com(texto, app, enviar).map(|_| ())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Botão "Descartar" da pílula: o texto esperando some sem ser colado.
#[tauri::command]
#[specta::specta]
pub fn ditado_descartar_pendente(app: AppHandle) {
    super::acoes::descartar_pendente(&app);
}

// IA (teste e estado) e histórico opcional.

/// Resposta do teste da IA: o texto que voltou e quanto demorou (em milissegundos).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct TesteIa {
    pub resposta: String,
    pub ms: u32,
}

const SISTEMA_TESTE: &str = "Responda em português do Brasil, em uma frase curta, sem explicar.";

/// Manda uma frase curta à IA e devolve a resposta e o tempo. Sem IA ou sem resposta: erro.
#[tauri::command]
#[specta::specta]
pub async fn ditado_testar_ia(app: AppHandle) -> Result<TesteIa, String> {
    let cfg = get_settings(&app).ditado;
    let inicio = std::time::Instant::now();
    let resposta = ia::pedir(
        &cfg,
        SISTEMA_TESTE,
        "Diga que a IA da Lalia está funcionando.",
    )
    .await?;
    if resposta.trim().is_empty() {
        return Err("a IA respondeu vazio".into());
    }
    let ms = inicio.elapsed().as_millis().min(u32::MAX as u128) as u32;
    Ok(TesteIa { resposta, ms })
}

/// "desligada", "carregando", "pronta", "falhou" ou "configurada" (ver `ia::estado`).
#[tauri::command]
#[specta::specta]
pub fn ditado_ia_estado(app: AppHandle) -> String {
    ia::estado(&get_settings(&app).ditado).to_string()
}

/// Apaga todo o histórico e os áudios guardados (ao desligar o histórico, se o usuário pedir).
#[tauri::command]
#[specta::specta]
pub fn ditado_apagar_historico(app: AppHandle) -> Result<(), String> {
    app.state::<Arc<HistoryManager>>()
        .apagar_tudo()
        .map_err(|e| e.to_string())
}

/// Contadores do Início com o histórico desligado (sem texto: só números).
#[tauri::command]
#[specta::specta]
pub fn ditado_contadores(app: AppHandle) -> super::contadores::Contadores {
    super::contadores::ler(&app)
}

// correções do histórico e o Dicionário que aprende.

/// Trecho de uma correção que pode virar entrada do Dicionário (espelho de `lalia_core::dicionario::Sugestao`).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Type)]
pub struct SugestaoTermo {
    pub ouvir: String,
    pub escrever: String,
}

const PRAZO_TERMO: std::time::Duration = std::time::Duration::from_secs(15);
const SISTEMA_TERMO: &str = "Você confere correções de ditado. Responda só \"sim\" ou \"não\": \
o trecho ouvido e o trecho escrito são um nome próprio ou um termo que vale guardar num dicionário de ditado?";

/// Grava a correção de um item do histórico e devolve os trechos que o Dicionário pode aprender.
/// Nada entra no Dicionário aqui: o usuário decide na tela.
#[tauri::command]
#[specta::specta]
pub async fn ditado_corrigir_historico(
    app: AppHandle,
    id: i64,
    texto: String,
) -> Result<Vec<SugestaoTermo>, String> {
    let texto = texto.trim().to_string();
    if texto.is_empty() {
        return Err("o texto corrigido está vazio".into());
    }
    let hm: Arc<HistoryManager> = app.state::<Arc<HistoryManager>>().inner().clone();
    // O texto que o histórico mostra é o final; o cru (transcription_text) só serve ao "colar cru".
    let original = hm
        .get_entry_by_id(id)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("entrada não encontrada")?;
    let original = original
        .post_processed_text
        .unwrap_or(original.transcription_text);
    hm.corrigir_texto(id, &texto).map_err(|e| e.to_string())?;

    let dicionario = get_settings(&app).ditado.dicionario;
    Ok(lalia_core::dicionario::sugerir_termos(&original, &texto)
        .into_iter()
        // Já sabido (o trecho ouvido já está numa entrada): não sugere de novo.
        .filter(|s| {
            !dicionario
                .iter()
                .any(|e| e.ouvir.iter().any(|o| o.eq_ignore_ascii_case(&s.ouvir)))
        })
        .map(|s| SugestaoTermo {
            ouvir: s.ouvir,
            escrever: s.escrever,
        })
        .collect())
}

/// A IA diz se o trecho vale o Dicionário. Erro (sem IA, prazo, resposta vaga): o frontend mantém a sugestão.
#[tauri::command]
#[specta::specta]
pub async fn ditado_eh_termo(
    app: AppHandle,
    ouvir: String,
    escrever: String,
) -> Result<bool, String> {
    let cfg = get_settings(&app).ditado;
    let pedido = format!("Ouvido: {ouvir}\nEscrito: {escrever}");
    let resposta = tokio::time::timeout(PRAZO_TERMO, ia::pedir(&cfg, SISTEMA_TERMO, &pedido))
        .await
        .map_err(|_| "a IA demorou demais".to_string())??;
    resposta_sim(&resposta).ok_or_else(|| "a IA não respondeu sim ou não".to_string())
}

/// "sim" ou "não" na primeira palavra da resposta. Qualquer outra coisa: `None`.
pub fn resposta_sim(resposta: &str) -> Option<bool> {
    let primeira = resposta
        .trim()
        .split(|c: char| !c.is_alphabetic())
        .find(|p| !p.is_empty())?
        .to_lowercase();
    match primeira.as_str() {
        "sim" | "yes" => Some(true),
        "não" | "nao" | "no" => Some(false),
        _ => None,
    }
}

// catálogo dos comandos de voz (tela "Comandos de voz" e dicas do Início).

/// Espelho de `lalia_core::comandos::Comando`. `frase` é o exemplo na língua dos comandos ("Idioma que você fala"); o nome vem das traduções.
#[derive(Serialize, Clone, Type)]
pub struct ComandoVoz {
    pub id: String,
    pub categoria: String,
    pub precisa_ia: bool,
    pub frase: String,
}

/// Lista única dos comandos de voz: o frontend não repete a lista.
#[tauri::command]
#[specta::specta]
pub fn lalia_comandos_voz(app: AppHandle) -> Vec<ComandoVoz> {
    lalia_core::comandos::catalogo(crate::tray_i18n::lingua(&crate::settings::get_settings(
        &app,
    )))
    .into_iter()
    .map(|c| ComandoVoz {
        id: c.id.to_string(),
        categoria: c.categoria.nome().to_string(),
        precisa_ia: c.precisa_ia,
        frase: c.frase.to_string(),
    })
    .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn resposta_sim_ou_nao() {
        assert_eq!(resposta_sim("Sim."), Some(true));
        assert_eq!(resposta_sim("  sim, é um nome"), Some(true));
        assert_eq!(resposta_sim("Não"), Some(false));
        assert_eq!(resposta_sim("não é termo"), Some(false));
        assert_eq!(resposta_sim("talvez"), None);
        assert_eq!(resposta_sim("simples"), None);
        assert_eq!(resposta_sim("   "), None);
        assert_eq!(resposta_sim("}{"), None);
    }
}
