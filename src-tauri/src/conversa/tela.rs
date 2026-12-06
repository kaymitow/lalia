//! Texto da janela ativa pela UI Automation: o nome da janela e o texto dos elementos, com limite
//! de tamanho e de tempo. Só lê (nunca clica nem digita); campo de senha é pulado; a janela da
//! própria Lalia não conta. Quando a UI Automation devolve nada ou quase nada (imagem, jogo, vídeo,
//! PDF escaneado), fotografa a mesma janela com `PrintWindow` e passa ao OCR.
use lalia_core::Lingua;
use std::time::{Duration, Instant};

/// Teto do texto devolvido.
const MAX_CHARS: usize = 12_000;
/// Prazo total da leitura.
const PRAZO: Duration = Duration::from_millis(3_500);
/// Prazo do OCR da foto da janela, depois da UI Automation.
const PRAZO_OCR: Duration = Duration::from_millis(3_000);
/// Com menos letras que isto a UI Automation "não deu texto" (barra de abas e botões somam
/// pouco): tenta o OCR.
const POUCO_TEXTO: usize = 120;

/// O que se leu da janela em primeiro plano.
pub struct Janela {
    pub titulo: String,
    pub texto: String,
    /// O texto veio do OCR, não da UI Automation.
    pub por_ocr: bool,
}

fn letras(t: &str) -> usize {
    t.chars().filter(|c| !c.is_whitespace()).count()
}

/// A UI Automation deu pouco texto: vale tentar o OCR?
fn precisa_ocr(uia: &str) -> bool {
    letras(uia) < POUCO_TEXTO
}

/// Fica com o texto do OCR só se ele tem bem mais que o da UI Automation (uma janela de aviso
/// pequena tem pouco texto nos dois, e a UI Automation é mais fiel).
fn escolher<'a>(uia: &'a str, ocr: Option<&'a str>) -> (&'a str, bool) {
    match ocr {
        Some(o) if letras(o) > 2 * letras(uia) => (o, true),
        _ => (uia, false),
    }
}

/// A janela em primeiro plano, lida. `None`: não deu para ler (nenhuma janela, a da Lalia, ou nem
/// texto nem OCR).
pub fn ler_janela(lingua: Lingua) -> Option<Janela> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("tela-uia".into())
        .spawn(move || {
            let _ = tx.send(plataforma::ler());
        })
        .ok()?;
    let (titulo, uia, hwnd) = rx
        .recv_timeout(PRAZO + Duration::from_millis(300))
        .ok()
        .flatten()?;
    let mut j = Janela {
        titulo,
        texto: uia,
        por_ocr: false,
    };
    if precisa_ocr(&j.texto) {
        if let Some(o) = ocr_da_janela(hwnd, lingua) {
            let (texto, por_ocr) = escolher(&j.texto, Some(&o));
            j.texto = texto.chars().take(MAX_CHARS).collect();
            j.por_ocr = por_ocr;
        }
    }
    (!j.texto.trim().is_empty()).then_some(j)
}

/// Foto da janela + OCR, com prazo. Janela minimizada ou OCR sem idioma: `None`.
fn ocr_da_janela(hwnd: isize, lingua: Lingua) -> Option<String> {
    let inicio = Instant::now();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("tela-ocr".into())
        .spawn(move || {
            let r = plataforma::foto(hwnd)
                .and_then(|(l, a, px)| super::ocr::pixels(l, a, &px, lingua).ok());
            let _ = tx.send(r);
        })
        .ok()?;
    let r = rx.recv_timeout(PRAZO_OCR).ok().flatten();
    log::info!(
        "window ocr: {} chars in {} ms",
        r.as_ref().map(|t| t.chars().count()).unwrap_or(0),
        inicio.elapsed().as_millis()
    );
    r
}

#[cfg(target_os = "windows")]
mod plataforma {
    use super::{MAX_CHARS, PRAZO};
    use std::collections::VecDeque;
    use windows::core::Interface;
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    };
    use windows::Win32::UI::Accessibility::{
        CUIAutomation, CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationTextPattern,
        UIA_TextPatternId,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;

    /// Elementos visitados e profundidade: navegadores têm árvores enormes.
    const MAX_NOS: usize = 2_500;
    const MAX_PROF: u32 = 12;

    pub fn ler() -> Option<(String, String, isize)> {
        unsafe {
            let iniciou = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = ler_com_com().ok().flatten();
            if iniciou {
                CoUninitialize();
            }
            r
        }
    }

    unsafe fn ler_com_com() -> windows::core::Result<Option<(String, String, isize)>> {
        let uia: IUIAutomation = match CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER)
        {
            Ok(u) => u,
            Err(_) => CoCreateInstance(&CUIAutomation, None, CLSCTX_INPROC_SERVER)?,
        };
        let ms = PRAZO.as_millis() as u32;
        if let Ok(u2) = uia.cast::<IUIAutomation2>() {
            let _ = u2.SetConnectionTimeout(ms);
            let _ = u2.SetTransactionTimeout(ms / 3);
        }
        let hwnd = GetForegroundWindow();
        if hwnd.is_invalid() {
            return Ok(None);
        }
        let janela = uia.ElementFromHandle(hwnd)?;
        if janela.CurrentProcessId().ok() == Some(std::process::id() as i32) {
            return Ok(None);
        }
        let titulo = janela
            .CurrentName()
            .map(|s| s.to_string())
            .unwrap_or_default();

        let andador = uia.ControlViewWalker()?;
        let mut fila = VecDeque::new();
        fila.push_back((janela, 0u32));
        let mut texto = String::new();
        let mut tamanho = 0usize;
        let mut ultimo = String::new();
        let mut nos = 0usize;
        while let Some((el, prof)) = fila.pop_front() {
            nos += 1;
            if nos > MAX_NOS || tamanho >= MAX_CHARS {
                break;
            }
            if el.CurrentIsPassword().map(|b| b.as_bool()).unwrap_or(false) {
                continue;
            }
            // Documento ou campo de texto: o texto inteiro vem do TextPattern (os filhos repetem).
            let mut pego = String::new();
            if let Ok(p) = el.GetCurrentPatternAs::<IUIAutomationTextPattern>(UIA_TextPatternId) {
                let restante = (MAX_CHARS - tamanho) as i32;
                if let Ok(t) = p.DocumentRange().and_then(|r| r.GetText(restante)) {
                    pego = t.to_string();
                }
            }
            let tem_texto = !pego.trim().is_empty();
            if !tem_texto {
                pego = el.CurrentName().map(|s| s.to_string()).unwrap_or_default();
            }
            let pego = pego.trim();
            if !pego.is_empty() && pego != ultimo && pego != titulo {
                texto.push_str(pego);
                texto.push('\n');
                tamanho += pego.chars().count() + 1;
                ultimo = pego.to_string();
            }
            if tem_texto || prof >= MAX_PROF {
                continue;
            }
            let mut filho = andador.GetFirstChildElement(&el);
            while let Ok(f) = filho {
                let proximo = andador.GetNextSiblingElement(&f);
                fila.push_back((f, prof + 1));
                filho = proximo;
                if fila.len() > MAX_NOS {
                    break;
                }
            }
        }
        Ok(Some((
            titulo,
            texto.chars().take(MAX_CHARS).collect(),
            hwnd.0 as isize,
        )))
    }

    /// Pixels BGRA (de cima para baixo) da janela, desenhados por ela mesma com `PrintWindow`: com
    /// o DC da janela, navegadores e apps da Loja saem pretos, e copiar a tela pegaria o painel da
    /// Lalia por cima. Janela minimizada ou fora de proporção: `None`.
    pub fn foto(hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::Graphics::Gdi::{
            CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, BITMAPINFO,
            BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
        };
        use windows::Win32::Storage::Xps::{PrintWindow, PRINT_WINDOW_FLAGS};
        use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, IsIconic};
        // PW_RENDERFULLCONTENT: inclui o conteúdo de janelas aceleradas por GPU.
        const PW_RENDERFULLCONTENT: u32 = 2;
        unsafe {
            let hwnd = HWND(hwnd as *mut _);
            if IsIconic(hwnd).as_bool() {
                return None;
            }
            let mut r = RECT::default();
            GetWindowRect(hwnd, &mut r).ok()?;
            let (l, a) = (r.right - r.left, r.bottom - r.top);
            if !(16..=10_000).contains(&l) || !(16..=10_000).contains(&a) {
                return None;
            }
            let dc = CreateCompatibleDC(None);
            let info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: l,
                    biHeight: -a,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut dados = std::ptr::null_mut();
            let bmp = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut dados, None, 0).ok();
            let mut saida = None;
            if let Some(bmp) = bmp {
                let antigo = SelectObject(dc, bmp.into());
                if PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(PW_RENDERFULLCONTENT)).as_bool()
                    && !dados.is_null()
                {
                    let mut px =
                        std::slice::from_raw_parts(dados as *const u8, (l * a * 4) as usize)
                            .to_vec();
                    // O GDI deixa o alfa em zero; o OCR lê o pixel como opaco.
                    px.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
                    saida = Some((l as u32, a as u32, px));
                }
                SelectObject(dc, antigo);
                let _ = DeleteObject(bmp.into());
            }
            let _ = DeleteDC(dc);
            saida
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod plataforma {
    pub fn ler() -> Option<(String, String, isize)> {
        None
    }
    pub fn foto(_hwnd: isize) -> Option<(u32, u32, Vec<u8>)> {
        None
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn pouco_texto_da_uia_chama_o_ocr() {
        assert!(precisa_ocr(""));
        assert!(precisa_ocr("Arquivo Editar Exibir\nAjuda"));
        assert!(!precisa_ocr(&"palavra ".repeat(40)));
    }

    #[test]
    fn ocr_so_vale_se_der_bem_mais_texto_que_a_uia() {
        let aviso = "Erro 5: acesso negado";
        let ocr_aviso = "Erro 5: acesso negado OK";
        // Janelas de aviso: a UI Automation é mais fiel, mesmo com o OCR lendo o mesmo.
        assert_eq!(escolher(aviso, Some(ocr_aviso)), (aviso, false));
        assert_eq!(escolher(aviso, None), (aviso, false));
        // PDF escaneado no navegador: só a barra de abas na UI Automation.
        let pagina = "Contrato de prestação de serviços entre as partes abaixo assinadas";
        assert_eq!(escolher("Nova guia", Some(pagina)), (pagina, true));
        assert_eq!(escolher("", Some(pagina)), (pagina, true));
    }
}
