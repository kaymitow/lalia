// revisão dentro do modo Ler do painel: lê o texto frase por frase e aplica o que o usuário fala.
// Pedidos diretos (troca, apaga, volta, próxima, repete, termina, cancela) são lidos sem IA
// (lalia_core::revisao). Pedido livre vai para a IA quando ela está ligada. Nada é colado até
// o usuário dizer "termina a revisão": a revisão da seleção é colada por cima dela; a do último
// ditado (que já foi colado) só vai para a área de transferência, para não duplicar o texto.
use super::revisao_ia;
use crate::ditado::{ia, DitadoConfig};
use crate::notices::NoticeCode;
use crate::settings::get_settings;
use lalia_core::agente::{self, RespostaSugestao};
use lalia_core::revisao::{interpretar, Efeito, Pedido, Revisao};
use std::sync::{Mutex, MutexGuard, PoisonError};
use tauri::AppHandle;
use tauri_plugin_clipboard_manager::ClipboardExt;

const SISTEMA: &str = "Você edita uma frase conforme o pedido de voz. Mantenha o idioma da frase, \
    sem traduzir, a menos que o pedido peça outro. Responda só com a frase editada, sem aspas e \
    sem explicações. Mantenha os fatos e os números, a menos que o pedido peça para mudá-los.";

/// A revisão em andamento (uma por vez) e se ela veio da seleção (`true`) ou do último ditado.
static SESSAO: Mutex<Option<(Revisao, bool)>> = Mutex::new(None);

fn sessao() -> MutexGuard<'static, Option<(Revisao, bool)>> {
    SESSAO.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Há uma revisão aberta: o painel abre nela, e não no ditado.
pub fn aberta() -> bool {
    sessao().is_some()
}

/// Fecha a revisão sem colar nada (o usuário trocou de modo).
pub fn encerrar() {
    revisao_ia::limpar(); //
    *sessao() = None;
}

/// Pedido que abre a revisão sozinho: "termina" e "cancela" não têm o que fechar.
fn abre_revisao(fala: &str, lingua: lalia_core::Lingua) -> Option<Pedido> {
    interpretar(fala, lingua).filter(|p| !matches!(p, Pedido::Fim | Pedido::Cancela))
}

/// A fala dita no Ler vai para a revisão? Com a revisão ligada: se já há uma aberta, sempre; se
/// não, só um pedido direto ("troca X por Y", "próxima"...) com texto selecionado. Pedido livre
/// ("começa") não abre nada e não vai para a IA.
pub fn vale_no_ler(app: &AppHandle, fala: &str) -> bool {
    super::config(app).revisao
        && (aberta()
            || (!crate::overlay::selecao_do_painel().trim().is_empty()
                && abre_revisao(
                    fala,
                    crate::tray_i18n::lingua(&crate::settings::get_settings(app)),
                )
                .is_some()))
}

/// O que a Lalia diz de volta sobre o que o pedido fez ("Troquei 2.", "Apaguei a frase.").
fn efeito_falado(
    pedido: &Pedido,
    efeito: &Efeito,
    f: &crate::tray_i18n::TrayStrings,
) -> Option<String> {
    match (pedido, efeito) {
        (Pedido::Troca { de, .. }, Efeito::Trocou(0)) => {
            Some(f.revision_not_found.replace("{de}", de))
        }
        (_, Efeito::Trocou(n)) => Some(f.revision_replaced.replace("{n}", &n.to_string())),
        (_, Efeito::Removeu(0)) => Some(f.revision_no_words.clone()),
        (_, Efeito::Removeu(1)) => Some(f.revision_removed_one.clone()),
        (_, Efeito::Removeu(n)) => Some(f.revision_removed.replace("{n}", &n.to_string())),
        (_, Efeito::Apagou(true)) => Some(f.revision_deleted.clone()),
        (_, Efeito::Apagou(false)) => Some(f.revision_nothing_to_delete.clone()),
        (Pedido::Volta, Efeito::Moveu(false)) => Some(f.revision_at_first.clone()),
        (_, Efeito::Moveu(false)) => Some(f.revision_at_end.clone()),
        _ => None,
    }
}

/// Aplica um pedido direto à revisão aberta e fala o resultado. Editar (trocar, apagar) fala o
/// efeito e a frase atual; mover ou repetir lê a frase (com a sugestão da Lia, se ligada).
async fn aplicar_pedido(app: &AppHandle, cfg: &DitadoConfig, pedido: &Pedido) {
    revisao_ia::limpar(); //
    let (efeito, frase) = {
        let mut g = sessao();
        match g.as_mut() {
            Some((r, _)) => (
                Some(r.aplicar(pedido, crate::tray_i18n::lingua(&get_settings(app)))),
                r.frase_atual().map(str::to_string),
            ),
            None => (None, None),
        }
    };
    let Some(efeito) = efeito else {
        return;
    };
    let dito = efeito_falado(
        pedido,
        &efeito,
        &crate::tray_i18n::falas(&get_settings(app)),
    );
    let edicao = matches!(
        efeito,
        Efeito::Trocou(_) | Efeito::Apagou(_) | Efeito::Removeu(_)
    );
    match (dito, frase) {
        (Some(d), Some(f)) if edicao => crate::voz::falar(app, format!("{d} {f}")),
        (Some(d), _) => crate::voz::falar(app, d),
        (None, Some(f)) => match revisao_ia::nivel(app, cfg) {
            Some(n) => revisao_ia::ler(app, cfg, n, &f).await,
            None => crate::voz::falar(app, f),
        },
        (None, None) => {}
    }
}

/// O que uma fala no modo revisão faz: o texto a colar (só ao terminar) e um aviso.
pub struct Saida {
    pub colar: Option<String>,
    pub aviso: Option<(NoticeCode, Option<String>)>,
}

fn nada(aviso: Option<(NoticeCode, Option<String>)>) -> Saida {
    Saida { colar: None, aviso }
}

fn falar_atual(app: &AppHandle, r: &Revisao) {
    if let Some(f) = r.frase_atual() {
        crate::voz::falar(app, f.to_string());
    }
}

/// Uma fala do ditado no modo revisão. Sem revisão aberta, a fala abre uma com a seleção
/// (já lida ao abrir o painel, sem tecla) ou com o último ditado.
pub async fn fala(app: &AppHandle, cfg: &DitadoConfig, bruto: &str) -> Saida {
    let lingua = crate::tray_i18n::lingua(&get_settings(app)); //
    if sessao().is_none() {
        let selecao = crate::overlay::selecao_do_painel();
        let da_selecao = !selecao.trim().is_empty();
        let texto = if da_selecao {
            selecao
        } else {
            crate::ditado::acoes::ultimo_final().unwrap_or_default()
        };
        let r = Revisao::nova(&texto);
        if r.total() == 0 {
            return nada(Some((NoticeCode::NoSelection, None)));
        }
        // O primeiro pedido direto também vale ("troca casa por carro" já troca).
        if let Some(pedido) = abre_revisao(bruto, lingua) {
            *sessao() = Some((r, da_selecao));
            aplicar_pedido(app, cfg, &pedido).await;
            return nada(None);
        }
        // com a revisão com IA ligada, cada frase vem com a sugestão da Lia.
        if let Some(n) = revisao_ia::nivel(app, cfg) {
            let frase = r.frase_atual().map(str::to_string);
            *sessao() = Some((r, da_selecao));
            if let Some(f) = frase {
                revisao_ia::ler(app, cfg, n, &f).await;
            }
            return nada(None);
        }
        falar_atual(app, &r);
        *sessao() = Some((r, da_selecao));
        return nada(None);
    }
    // "aceita", "recusa" ou "explica" a sugestão da frase atual.
    if let (Some(n), Some((original, sugestao))) =
        (revisao_ia::nivel(app, cfg), revisao_ia::pendente())
    {
        match agente::interpretar_resposta(bruto, lingua) {
            Some(RespostaSugestao::Explica) => {
                let t = revisao_ia::explicar(app, cfg, &original, &sugestao).await;
                crate::voz::falar(app, t);
                return nada(None);
            }
            Some(r) => {
                revisao_ia::limpar();
                let (moveu, frase) = {
                    let mut g = sessao();
                    match g.as_mut() {
                        Some((rev, _)) => {
                            if r == RespostaSugestao::Aceita {
                                rev.trocar_atual(&sugestao);
                            }
                            let moveu =
                                rev.aplicar(&Pedido::Proxima, lingua) == Efeito::Moveu(true);
                            (moveu, rev.frase_atual().map(str::to_string))
                        }
                        None => (false, None),
                    }
                };
                match (moveu, frase) {
                    (true, Some(f)) => revisao_ia::ler(app, cfg, n, &f).await,
                    _ => crate::voz::falar(
                        app,
                        crate::tray_i18n::falas(&get_settings(app)).revision_at_end,
                    ),
                }
                return nada(None);
            }
            None => {}
        }
    }
    match interpretar(bruto, lingua) {
        Some(Pedido::Fim) => {
            revisao_ia::limpar(); //
            let Some((r, da_selecao)) = sessao().take() else {
                return nada(None);
            };
            let texto = r.texto();
            if texto.trim().is_empty() {
                return nada(None);
            }
            if da_selecao {
                // A seleção continua marcada no app: colar troca o texto antigo pelo revisado.
                return Saida {
                    colar: Some(texto),
                    aviso: None,
                };
            }
            crate::ditado::acoes::guardar_final(&texto);
            return match app.clipboard().write_text(texto) {
                Ok(()) => nada(Some((NoticeCode::RevisionCopied, None))),
                Err(e) => nada(Some((NoticeCode::PasteFailed, Some(e.to_string())))),
            };
        }
        Some(Pedido::Cancela) => {
            revisao_ia::limpar(); //
            *sessao() = None;
            return nada(None);
        }
        Some(pedido) => {
            aplicar_pedido(app, cfg, &pedido).await;
            return nada(None);
        }
        None => {}
    }
    // Pedido livre: a IA reescreve só a frase atual.
    let frase = sessao()
        .as_ref()
        .and_then(|(r, _)| r.frase_atual().map(str::to_string));
    let Some(frase) = frase else {
        return nada(None);
    };
    if !ia::configurada(cfg) {
        return nada(None);
    }
    let usuario = format!("Frase:\n{frase}\n\nPedido:\n{bruto}");
    match ia::pedir(cfg, SISTEMA, &usuario).await {
        Ok(nova) => {
            // A trava confere contra a frase e o pedido: número que o usuário pediu não é invenção.
            let original = format!("{frase}\n{bruto}");
            if lalia_core::trava::conferir_prompt(&original, &nova, &[]).is_err() {
                return nada(Some((NoticeCode::CleanupRefused, None)));
            }
            revisao_ia::limpar(); //
            if let Some((r, _)) = sessao().as_mut() {
                r.trocar_atual(&nova);
                falar_atual(app, r);
            }
            nada(None)
        }
        Err(e) => nada(Some((NoticeCode::AiNoAnswer, Some(e)))),
    }
}

#[cfg(test)]
mod testes {
    use super::*;

    const L: lalia_core::Lingua = lalia_core::Lingua::Pt;

    fn pt() -> crate::tray_i18n::TrayStrings {
        crate::tray_i18n::get_tray_translations(Some("pt".into()))
    }

    fn troca(de: &str, para: &str) -> Pedido {
        Pedido::Troca {
            de: de.into(),
            para: para.into(),
        }
    }

    #[test]
    fn so_pedido_direto_abre_a_revisao() {
        assert!(abre_revisao("troca casa por carro", L).is_some());
        assert!(abre_revisao("próxima", L).is_some());
        // Sem o que fechar, e fala livre, não abrem nada.
        assert!(abre_revisao("termina a revisão", L).is_none());
        assert!(abre_revisao("cancela a revisão", L).is_none());
        assert!(abre_revisao("começa", L).is_none());
        assert!(abre_revisao("reescreve isso mais curto", L).is_none());
    }

    #[test]
    fn fala_o_efeito_do_pedido() {
        let p = troca("casa", "carro");
        assert_eq!(
            efeito_falado(&p, &Efeito::Trocou(2), &pt()).as_deref(),
            Some("Troquei 2.")
        );
        assert_eq!(
            efeito_falado(&p, &Efeito::Trocou(0), &pt()).as_deref(),
            Some("Não achei casa.")
        );
        assert_eq!(
            efeito_falado(&Pedido::ApagaFrase, &Efeito::Apagou(true), &pt()).as_deref(),
            Some("Apaguei a frase.")
        );
        assert_eq!(
            efeito_falado(&Pedido::Volta, &Efeito::Moveu(false), &pt()).as_deref(),
            Some("Esta já é a primeira frase.")
        );
        assert_eq!(
            efeito_falado(&Pedido::TiraVicios, &Efeito::Removeu(3), &pt()).as_deref(),
            Some("Tirei 3 palavras.")
        );
        assert_eq!(
            efeito_falado(&Pedido::TiraVicios, &Efeito::Removeu(0), &pt()).as_deref(),
            Some("Não achei essas palavras.")
        );
        // Mover com sucesso ou repetir não tem o que dizer: lê a frase.
        assert_eq!(
            efeito_falado(&Pedido::Proxima, &Efeito::Moveu(true), &pt()),
            None
        );
        assert_eq!(
            efeito_falado(&Pedido::Repete, &Efeito::Repetiu, &pt()),
            None
        );
    }
}
