//! Texto selecionado no app em foco. Primeiro pela UI Automation do Windows (TextPattern): sem
//! tecla nenhuma e sem tocar na área de transferência. Ctrl+C só numa ação que o usuário pediu
//! (Ler, Comando) e só quando o app não oferece a UI Automation: num terminal sem seleção, um
//! Ctrl+C sintético interromperia o programa.
use std::time::Duration;
use tauri::AppHandle;

/// O que a UI Automation disse.
#[derive(Debug, PartialEq, Eq)]
pub enum Uia {
    /// O controle em foco respondeu: o texto selecionado ("" = nada selecionado, ou campo de senha).
    Texto(String),
    /// O controle não oferece TextPattern, ou não respondeu a tempo.
    SemSuporte,
}

/// Prazo de uma leitura em segundo plano (abrir o painel).
pub const PRAZO_FUNDO: Duration = Duration::from_millis(600);
/// Prazo de uma leitura que o usuário pediu.
const PRAZO_ACAO: Duration = Duration::from_millis(1500);
/// Teto do texto lido (a voz lê no máximo 20 mil caracteres).
const MAX_CHARS: i32 = 50_000;

/// Seleção para uma ação que o usuário pediu. A UI Automation primeiro; o Ctrl+C só quando ela não
/// serve. "Respondeu e não há seleção" não cai no Ctrl+C. `Ok(None)`: nada selecionado.
pub fn ler_com_copia(app: &AppHandle) -> Result<Option<String>, String> {
    match ler_uia(PRAZO_ACAO) {
        Uia::Texto(t) => Ok(Some(t).filter(|t| !t.trim().is_empty())),
        Uia::SemSuporte => crate::clipboard::capturar_selecao(app),
    }
}

/// Lê a seleção pela UI Automation numa thread própria, com prazo. Nunca aperta tecla.
pub fn ler_uia(prazo: Duration) -> Uia {
    let (tx, rx) = std::sync::mpsc::channel();
    let ms = prazo.as_millis().min(u32::MAX as u128) as u32;
    let criada = std::thread::Builder::new()
        .name("selecao-uia".into())
        .spawn(move || {
            let _ = tx.send(plataforma::ler(ms));
        });
    if criada.is_err() {
        return Uia::SemSuporte;
    }
    // A thread fica para trás se o app não responder; as chamadas têm o mesmo prazo.
    rx.recv_timeout(prazo + Duration::from_millis(200))
        .unwrap_or(Uia::SemSuporte)
}

#[cfg(target_os = "windows")]
mod plataforma {
    use super::{Uia, MAX_CHARS};
    use windows::core::Interface;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationTextPattern,
        UIA_TextPatternId,
    };

    pub fn ler(prazo_ms: u32) -> Uia {
        unsafe {
            let iniciou = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = ler_com_com(prazo_ms).unwrap_or(Uia::SemSuporte);
            if iniciou {
                CoUninitialize();
            }
            r
        }
    }

    unsafe fn ler_com_com(prazo_ms: u32) -> windows::core::Result<Uia> {
        // CUIAutomation8 aceita prazo (IUIAutomation2); sistemas antigos só têm a CUIAutomation.
        let uia: IUIAutomation = match CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
        {
            Ok(u) => u,
            Err(_) => CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?,
        };
        if let Ok(u2) = uia.cast::<IUIAutomation2>() {
            let _ = u2.SetConnectionTimeout(prazo_ms);
            let _ = u2.SetTransactionTimeout(prazo_ms);
        }
        let foco = uia.GetFocusedElement()?;
        // A janela da própria Lalia não conta (e não se lê a si mesma por aqui).
        if foco.CurrentProcessId().ok() == Some(std::process::id() as i32) {
            return Ok(Uia::SemSuporte);
        }
        if foco
            .CurrentIsPassword()
            .map(|b| b.as_bool())
            .unwrap_or(false)
        {
            return Ok(Uia::Texto(String::new()));
        }
        let Ok(padrao) = foco.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId)
        else {
            return Ok(Uia::SemSuporte);
        };
        let faixas = padrao.GetSelection()?;
        let mut texto = String::new();
        for i in 0..faixas.Length()? {
            let restante = MAX_CHARS - texto.chars().count() as i32;
            if restante <= 0 {
                break;
            }
            let t = faixas.GetElement(i)?.GetText(restante)?.to_string();
            if !texto.is_empty() && !t.is_empty() {
                texto.push('\n');
            }
            texto.push_str(&t);
        }
        Ok(Uia::Texto(texto))
    }
}

#[cfg(not(target_os = "windows"))]
mod plataforma {
    use super::Uia;
    pub fn ler(_prazo_ms: u32) -> Uia {
        Uia::SemSuporte
    }
}
