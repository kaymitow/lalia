// "Ouvir depois": fila de textos (artigos, capítulos, o que o usuário guardou) para
// ouvir em sequência, com a frase em que a leitura parou. Fica em JSON na pasta de dados interna;
// exportar junta a fila num WAV só em Documentos\Lalia\Áudios (`pastas::audios`).
// A sequência é daqui: ao fim de um item, o próximo começa sozinho, com a tela aberta ou não.
// Cada mudança na fila sai no evento `fila-ouvir` (o id que toca, ou nulo), para a tela recarregar.
use crate::portable;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Emitter, Manager};

const ARQUIVO: &str = "fila-ouvir.json";
pub const MAX_TITULO: usize = 200;
/// Acima disso o texto é recusado (pouco mais que um livro curto). Cabe no corpo do `/v1/fila`.
pub const MAX_TEXTO: usize = 100_000;
pub const MAX_URL: usize = 2_048;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Type)]
pub struct ItemFila {
    pub id: u32,
    pub titulo: String,
    pub texto: String,
    /// Só http ou https.
    pub url: Option<String>,
    /// Segundos desde 1970 (UTC).
    pub adicionado_em: u32,
    /// Frase em que a leitura parou (0 = do começo).
    pub posicao: u32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Fila {
    pub itens: Vec<ItemFila>,
}

/// Confere e arruma o que entra na fila. Título vazio vira o começo do texto.
pub fn validar(
    titulo: &str,
    texto: &str,
    url: Option<&str>,
) -> Result<(String, String, Option<String>), String> {
    let texto = texto.trim();
    if texto.is_empty() {
        return Err("texto vazio".into());
    }
    if texto.chars().count() > MAX_TEXTO {
        return Err(format!("texto acima de {MAX_TEXTO} caracteres"));
    }
    let titulo: String = titulo.trim().chars().take(MAX_TITULO).collect();
    let titulo = if titulo.is_empty() {
        texto.chars().take(60).collect()
    } else {
        titulo
    };
    let url = match url.map(str::trim).filter(|u| !u.is_empty()) {
        None => None,
        Some(u) if u.len() > MAX_URL => return Err("endereço grande demais".into()),
        Some(u) if u.starts_with("http://") || u.starts_with("https://") => Some(u.to_string()),
        Some(_) => return Err("endereço precisa ser http ou https".into()),
    };
    Ok((titulo, texto.to_string(), url))
}

/// Põe no fim da fila e devolve o id novo (maior id + 1).
pub fn adicionar(
    itens: &mut Vec<ItemFila>,
    titulo: String,
    texto: String,
    url: Option<String>,
    agora: u32,
) -> u32 {
    let id = itens
        .iter()
        .map(|i| i.id)
        .max()
        .map_or(1, |m| m.saturating_add(1));
    itens.push(ItemFila {
        id,
        titulo,
        texto,
        url,
        adicionado_em: agora,
        posicao: 0,
    });
    id
}

/// Tira o item. `false` se o id não existe.
pub fn remover(itens: &mut Vec<ItemFila>, id: u32) -> bool {
    let antes = itens.len();
    itens.retain(|i| i.id != id);
    itens.len() != antes
}

/// Põe o item na posição `para` (0 = primeiro; passa do fim vai para o fim).
pub fn mover(itens: &mut Vec<ItemFila>, id: u32, para: usize) -> bool {
    let Some(i) = itens.iter().position(|x| x.id == id) else {
        return false;
    };
    let item = itens.remove(i);
    itens.insert(para.min(itens.len()), item);
    true
}

/// Próximo item depois de `id` na fila (`None` se é o último ou não existe).
pub fn proximo(itens: &[ItemFila], id: u32) -> Option<u32> {
    let i = itens.iter().position(|x| x.id == id)?;
    itens.get(i + 1).map(|x| x.id)
}

/// Lembra até onde o item foi ouvido.
pub fn guardar_posicao(itens: &mut [ItemFila], id: u32, frase: u32) -> bool {
    match itens.iter_mut().find(|x| x.id == id) {
        Some(i) => {
            i.posicao = frase;
            true
        }
        None => false,
    }
}

/// Lê o arquivo da fila. Arquivo ilegível é posto de lado (não se apaga o que o usuário guardou).
fn ler_de(caminho: &Path) -> Result<Fila, String> {
    match std::fs::read(caminho) {
        Ok(bytes) => match serde_json::from_slice::<Fila>(&bytes) {
            Ok(f) => Ok(f),
            Err(e) => {
                log::warn!("fila de ouvir ilegível, guardada de lado: {e}");
                let _ = std::fs::rename(caminho, caminho.with_extension("json.invalido"));
                Ok(Fila::default())
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Fila::default()),
        Err(e) => Err(format!("não consegui ler a fila: {e}")),
    }
}

/// Grava em arquivo temporário e troca (um corte de energia não deixa a fila pela metade).
fn gravar_em(caminho: &Path, f: &Fila) -> Result<(), String> {
    if let Some(dir) = caminho.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = caminho.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(f).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, caminho).map_err(|e| e.to_string())
}

static TRAVA: Mutex<()> = Mutex::new(());
/// Item que a fila está tocando (0 = nenhum; os ids começam em 1).
static TOCANDO: AtomicU32 = AtomicU32::new(0);

/// Avisa a tela: a fila mudou, e qual item toca agora.
fn avisar(app: &AppHandle) {
    let id = TOCANDO.load(Ordering::SeqCst);
    let _ = app.emit("fila-ouvir", (id != 0).then_some(id));
}

/// Outra leitura tomou a voz, ou o usuário mandou parar: a fila deixa de tocar.
pub fn parou(app: &AppHandle) {
    if TOCANDO.swap(0, Ordering::SeqCst) != 0 {
        avisar(app);
    }
}

/// Toca o item a partir da frase `de` (0 = do começo), guarda até onde foi ouvido e, quando ele
/// acaba de tocar, volta a posição dele para o começo e segue para o próximo da fila.
pub fn tocar(app: &AppHandle, id: u32, de: u32) -> Result<(), String> {
    let item = ler(app)?
        .itens
        .into_iter()
        .find(|i| i.id == id)
        .ok_or("item não existe")?;
    let dic = super::dicionario(&super::config(app));
    let frases =
        super::leitor::preparar(&item.texto, &dic, super::lingua_do_texto(app, &item.texto));
    let resto = frases.get(de as usize..).unwrap_or(&[]).join(" ");
    if resto.trim().is_empty() {
        return Err("nada para ler".into());
    }
    let aviso: super::leitor::Aviso = Box::new(move |app, andamento| match andamento {
        super::leitor::Andamento::Frase(n) => {
            // `n` é a frase que toca: ela ainda não foi ouvida até o fim.
            let posicao = de.saturating_add(n.saturating_sub(1));
            let _ = mudar(app, |f| Ok(guardar_posicao(&mut f.itens, id, posicao)));
        }
        super::leitor::Andamento::Fim => {
            let seguinte = mudar(app, |f| {
                guardar_posicao(&mut f.itens, id, 0);
                Ok(proximo(&f.itens, id))
            });
            let seguiu = matches!(seguinte, Ok(Some(p)) if tocar(app, p, 0).is_ok());
            if !seguiu {
                TOCANDO.store(0, Ordering::SeqCst);
                avisar(app);
            }
        }
    });
    super::leitor::ler_com(app, resto, false, Some(aviso));
    TOCANDO.store(id, Ordering::SeqCst);
    avisar(app);
    Ok(())
}

fn caminho(app: &AppHandle) -> Result<PathBuf, String> {
    portable::app_data_dir(app)
        .map(|d| d.join(ARQUIVO))
        .map_err(|e| e.to_string())
}

fn ler(app: &AppHandle) -> Result<Fila, String> {
    let _g = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    ler_de(&caminho(app)?)
}

/// Lê, muda e grava com a trava. Se `f` falhar, nada é gravado.
fn mudar<T>(app: &AppHandle, f: impl FnOnce(&mut Fila) -> Result<T, String>) -> Result<T, String> {
    let _g = TRAVA.lock().unwrap_or_else(PoisonError::into_inner);
    let c = caminho(app)?;
    let mut fila = ler_de(&c)?;
    let r = f(&mut fila)?;
    gravar_em(&c, &fila)?;
    Ok(r)
}

fn agora() -> u32 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as u32)
}

/// Entrada usada pelo comando de voz, pela tela e pela API local.
pub fn enfileirar(
    app: &AppHandle,
    titulo: &str,
    texto: &str,
    url: Option<&str>,
) -> Result<ItemFila, String> {
    let (titulo, texto, url) = validar(titulo, texto, url)?;
    let item = mudar(app, |f| {
        let id = adicionar(
            &mut f.itens,
            titulo.clone(),
            texto.clone(),
            url.clone(),
            agora(),
        );
        f.itens
            .iter()
            .find(|i| i.id == id)
            .cloned()
            .ok_or_else(|| "item sumiu".to_string())
    })?;
    avisar(app);
    Ok(item)
}

#[tauri::command]
#[specta::specta]
pub fn fila_ouvir_listar(app: AppHandle) -> Result<Vec<ItemFila>, String> {
    Ok(ler(&app)?.itens)
}

#[tauri::command]
#[specta::specta]
pub fn fila_ouvir_adicionar(
    app: AppHandle,
    titulo: String,
    texto: String,
    url: Option<String>,
) -> Result<ItemFila, String> {
    enfileirar(&app, &titulo, &texto, url.as_deref())
}

#[tauri::command]
#[specta::specta]
pub fn fila_ouvir_remover(app: AppHandle, id: u32) -> Result<(), String> {
    if TOCANDO.load(Ordering::SeqCst) == id {
        super::parar(&app);
    }
    mudar(&app, |f| {
        if remover(&mut f.itens, id) {
            Ok(())
        } else {
            Err("item não existe".into())
        }
    })?;
    avisar(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub fn fila_ouvir_mover(app: AppHandle, id: u32, para: u32) -> Result<(), String> {
    mudar(&app, |f| {
        if mover(&mut f.itens, id, para as usize) {
            Ok(())
        } else {
            Err("item não existe".into())
        }
    })?;
    avisar(&app);
    Ok(())
}

/// O item que a fila está tocando agora, se algum.
#[tauri::command]
#[specta::specta]
pub fn fila_ouvir_tocando() -> Option<u32> {
    Some(TOCANDO.load(Ordering::SeqCst)).filter(|&id| id != 0)
}

/// Toca o item a partir da frase `de` (0 = do começo); a fila segue sozinha depois dele.
#[tauri::command]
#[specta::specta]
pub fn fila_ouvir_tocar(app: AppHandle, id: u32, de: u32) -> Result<(), String> {
    tocar(&app, id, de)
}

/// Junta a fila inteira num WAV só em `Documentos\Lalia\Áudios`. Devolve o caminho do arquivo.
#[tauri::command]
#[specta::specta]
pub async fn fila_ouvir_exportar(app: AppHandle) -> Result<String, String> {
    let itens = ler(&app)?.itens;
    if itens.is_empty() {
        return Err("a fila está vazia".into());
    }
    let cfg = super::config(&app);
    let dic = super::dicionario(&cfg);
    let st = app
        .state::<std::sync::Arc<super::VozState>>()
        .inner()
        .clone();
    let pasta = crate::pastas::audios(&app);
    std::fs::create_dir_all(&pasta).map_err(|e| e.to_string())?;
    let destino = pasta.join(format!("ouvir-depois-{}.wav", agora()));
    // Escreve num arquivo provisório e só troca o nome no fim: nunca sobra um WAV pela metade.
    let parte = destino.with_extension("parte");
    match gravar_fila(&app, &st, &itens, &cfg, &dic, &parte).await {
        Ok(()) => {
            std::fs::rename(&parte, &destino).map_err(|e| e.to_string())?;
            Ok(destino.to_string_lossy().into_owned())
        }
        Err(e) => {
            let _ = std::fs::remove_file(&parte);
            Err(e)
        }
    }
}

/// Sintetiza cada frase e vai juntando no WAV à medida que sai (sem guardar tudo na memória).
async fn gravar_fila(
    app: &AppHandle,
    st: &super::VozState,
    itens: &[ItemFila],
    cfg: &super::VozConfig,
    dic: &[lalia_core::dicionario::Entrada],
    parte: &Path,
) -> Result<(), String> {
    let arquivo = std::fs::File::create(parte).map_err(|e| e.to_string())?;
    let mut juntador = super::wav::Juntador::novo(arquivo);
    for item in itens {
        let lingua = super::lingua_do_texto(app, &item.texto);
        for frase in super::leitor::preparar(&item.texto, dic, lingua) {
            let wav = st
                .motor
                .sintetizar(app, &frase, &cfg.voz, cfg.velocidade, lingua)
                .await?;
            juntador.adicionar(&wav)?;
        }
    }
    juntador.fechar()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn com(n: u32) -> Vec<ItemFila> {
        let mut v = Vec::new();
        for i in 0..n {
            adicionar(&mut v, format!("t{i}"), format!("x{i}"), None, 0);
        }
        v
    }

    fn ids(v: &[ItemFila]) -> Vec<u32> {
        v.iter().map(|i| i.id).collect()
    }

    #[test]
    fn valida_texto_titulo_e_endereco() {
        assert!(validar("t", "   ", None).is_err());
        let longo = "a".repeat(MAX_TEXTO + 1);
        assert!(validar("t", &longo, None).is_err());
        let (t, x, u) = validar("", "Um texto qualquer", None).unwrap();
        assert_eq!(
            (t.as_str(), x.as_str(), u),
            ("Um texto qualquer", "Um texto qualquer", None)
        );
        assert!(validar("t", "x", Some("javascript:alert(1)")).is_err());
        assert!(validar("t", "x", Some("https://exemplo.com/a")).is_ok());
        assert_eq!(validar("t", "x", Some("  ")).unwrap().2, None);
    }

    #[test]
    fn titulo_com_acento_nao_quebra_no_corte() {
        let titulo = "ç".repeat(MAX_TITULO + 5);
        let (t, _, _) = validar(&titulo, "x", None).unwrap();
        assert_eq!(t.chars().count(), MAX_TITULO);
    }

    #[test]
    fn ids_crescem_e_fim_da_fila() {
        let mut v = com(3);
        assert_eq!(ids(&v), vec![1, 2, 3]);
        assert_eq!(proximo(&v, 1), Some(2));
        assert_eq!(proximo(&v, 3), None);
        assert_eq!(proximo(&v, 9), None);
        assert!(remover(&mut v, 2));
        assert!(!remover(&mut v, 2));
        assert_eq!(ids(&v), vec![1, 3]);
    }

    #[test]
    fn mover_reordena_e_passar_do_fim_vai_para_o_fim() {
        let mut v = com(3);
        assert!(mover(&mut v, 3, 0));
        assert_eq!(ids(&v), vec![3, 1, 2]);
        assert!(mover(&mut v, 3, 99));
        assert_eq!(ids(&v), vec![1, 2, 3]);
        assert!(!mover(&mut v, 7, 0));
    }

    #[test]
    fn posicao_fica_guardada() {
        let mut v = com(2);
        assert!(guardar_posicao(&mut v, 2, 5));
        assert_eq!(v[1].posicao, 5);
        assert!(!guardar_posicao(&mut v, 8, 1));
    }

    #[test]
    fn fila_ilegivel_vai_para_o_lado_e_nao_se_perde() {
        let dir = std::env::temp_dir().join(format!("lalia-fila-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let c = dir.join(ARQUIVO);
        std::fs::write(&c, b"{ isto nao e json").unwrap();
        assert_eq!(ler_de(&c).unwrap(), Fila::default());
        assert!(dir.join("fila-ouvir.json.invalido").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn grava_e_le_de_volta() {
        let dir = std::env::temp_dir().join(format!("lalia-fila-ok-{}", std::process::id()));
        let c = dir.join(ARQUIVO);
        let f = Fila { itens: com(2) };
        gravar_em(&c, &f).unwrap();
        assert_eq!(ler_de(&c).unwrap(), f);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
