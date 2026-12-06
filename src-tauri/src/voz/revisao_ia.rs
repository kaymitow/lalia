//! Revisão com IA: para cada frase a Lia sugere a melhoria e lê a sugestão; o usuário responde
//! "aceita", "recusa" ou "explica". Dois níveis (leve: só erros; profundo: estilo). Sem IA, ou com
//! o nível desligado, a revisão continua a de sempre (`revisao.rs`).
use crate::ditado::{ia, DitadoConfig};
use lalia_core::agente::{self, Nivel};
use std::sync::{Mutex, PoisonError};
use tauri::AppHandle;

/// (frase original, sugestão) da frase atual, esperando "aceita", "recusa" ou "explica".
static SUGESTAO: Mutex<Option<(String, String)>> = Mutex::new(None);

fn guardada() -> std::sync::MutexGuard<'static, Option<(String, String)>> {
    SUGESTAO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// O nível escolhido, se há IA para sugerir.
pub fn nivel(app: &AppHandle, cfg: &DitadoConfig) -> Option<Nivel> {
    if !ia::configurada(cfg) {
        return None;
    }
    Nivel::de_texto(&crate::settings::get_settings(app).agente.revisao_ia)
}

pub fn limpar() {
    *guardada() = None;
}

/// A sugestão que espera resposta: `(original, sugestão)`.
pub fn pendente() -> Option<(String, String)> {
    guardada().clone()
}

/// Lê a frase: pede a melhoria à IA e fala a sugestão; sem melhoria (ou se a IA falhar), só lê a frase.
pub async fn ler(app: &AppHandle, cfg: &DitadoConfig, n: Nivel, frase: &str) {
    limpar();
    let lingua = crate::tray_i18n::lingua(&crate::settings::get_settings(app));
    let usuario = format!("Frase:\n{}", frase.replace(['<', '>'], " "));
    let sugestao = match ia::pedir(cfg, agente::prompt_revisao(n, lingua), &usuario).await {
        Ok(r) => agente::sugestao_util(frase, &r, n),
        Err(_) => None,
    };
    match sugestao {
        Some(s) => {
            let fala = agente::fala_sugestao(&s, lingua);
            *guardada() = Some((frase.to_string(), s));
            crate::voz::falar(app, fala);
        }
        None => crate::voz::falar(app, frase.to_string()),
    }
}

/// "Explica": por que a frase mudou, em voz.
pub async fn explicar(
    app: &AppHandle,
    cfg: &DitadoConfig,
    original: &str,
    sugestao: &str,
) -> String {
    let settings = crate::settings::get_settings(app);
    let lingua = crate::tray_i18n::lingua(&settings);
    let usuario = format!(
        "Frase original:\n{}\n\nFrase nova:\n{}",
        original.replace(['<', '>'], " "),
        sugestao.replace(['<', '>'], " ")
    );
    ia::pedir(cfg, agente::prompt_explicacao(lingua), &usuario)
        .await
        .unwrap_or_else(|_| crate::tray_i18n::falas(&settings).lia_cannot_explain)
}
