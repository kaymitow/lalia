//! Onde ficam os arquivos que o usuário vê: livros e notas, numa pasta só.
// todo caminho de livro e de nota sai daqui. Dados internos (ajustes, histórico,
// modelos, motores, caches) continuam no AppData. Na abertura do app (`iniciar`, numa thread),
// os livros e as notas das pastas antigas são movidos para cá, sem sobrescrever nada; entre
// discos, a cópia é conferida antes de a origem ser apagada.

use crate::portable;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::collections::HashSet;
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use tauri::{AppHandle, Manager};

/// Nome da pasta do app dentro de Documentos. Trocar o nome do app muda só esta linha.
pub const PASTA_APP: &str = "Lalia";
const LIVROS: &str = "Livros";
const NOTAS: &str = "Notas";
const AUDIOS: &str = "Áudios";
/// Marcador da migração, na pasta de dados interna. Existindo, a migração não roda de novo.
const MARCADOR: &str = "migracao-pastas.json";
const VERSAO_MIGRACAO: u32 = 1;

/// Raiz escolhida pelo usuário. `None` (ou só espaço) usa `Documentos\Lalia`.
#[derive(Serialize, Deserialize, Debug, Clone, Default, Type)]
#[serde(default)]
pub struct PastasConfig {
    pub raiz: Option<String>,
}

/// Os caminhos já resolvidos.
#[derive(Clone, Debug, PartialEq)]
pub struct Pastas {
    pub raiz: PathBuf,
    /// `Documentos\Lalia`, sempre, mesmo quando a raiz foi trocada.
    pub padrao: PathBuf,
    pub livros: PathBuf,
    pub notas: PathBuf,
    /// Exportações do "Ouvir depois". Criada só ao exportar.
    pub audios: PathBuf,
}

impl Pastas {
    fn em(raiz: PathBuf, padrao: PathBuf) -> Self {
        Self {
            livros: raiz.join(LIVROS),
            notas: raiz.join(NOTAS),
            audios: raiz.join(AUDIOS),
            raiz,
            padrao,
        }
    }
}

/// Resposta da tela "Onde ficam seus arquivos".
#[derive(Serialize, Clone, Type)]
pub struct InfoPastas {
    pub raiz: String,
    pub padrao: String,
    /// A raiz foi trocada pelo usuário (não é a padrão).
    pub personalizada: bool,
    pub livros: String,
    pub notas: String,
    pub audios: String,
}

/// `Documentos\Lalia`, dado o caminho de Documentos do Windows.
pub fn padrao_em(documentos: &Path) -> PathBuf {
    documentos.join(PASTA_APP)
}

/// A raiz escolhida, ou a padrão quando nada (ou só espaço) foi escolhido.
pub fn raiz_escolhida(configurada: Option<&str>, documentos: &Path) -> PathBuf {
    match configurada.map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => padrao_em(documentos),
    }
}

fn documentos(app: &AppHandle) -> PathBuf {
    app.path()
        .document_dir()
        .or_else(|_| portable::app_data_dir(app))
        .unwrap_or_else(|_| std::env::temp_dir())
}

/// Os caminhos agora, sem migrar nada.
pub fn atuais(app: &AppHandle) -> Pastas {
    let doc = documentos(app);
    let configurada = crate::settings::get_settings(app).pastas.raiz;
    Pastas::em(
        raiz_escolhida(configurada.as_deref(), &doc),
        padrao_em(&doc),
    )
}

/// Os caminhos. Não move nada: a migração roda à parte (`iniciar`).
pub fn caminhos(app: &AppHandle) -> Pastas {
    atuais(app)
}

/// Uma migração por vez (a da abertura e a da troca de pasta não se cruzam).
static MOVENDO: Mutex<()> = Mutex::new(());

/// Chamado na abertura com janela (nunca no modo sem janela, como `--list-models`): leva os
/// livros e as notas das pastas antigas para a estrutura nova, numa thread, para uma cópia
/// grande entre discos não travar nada.
pub fn iniciar(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        let _uma = MOVENDO.lock().unwrap_or_else(PoisonError::into_inner);
        migrar(&app);
    });
}

/// Pasta dos livros (cada livro é uma subpasta).
pub fn livros(app: &AppHandle) -> PathBuf {
    caminhos(app).livros
}

/// Pasta das notas rápidas.
pub fn notas(app: &AppHandle) -> PathBuf {
    caminhos(app).notas
}

/// Pasta das exportações de áudio (ouvir depois). Quem exporta é que a cria.
pub fn audios(app: &AppHandle) -> PathBuf {
    caminhos(app).audios
}

/// Tipo de item antigo: pasta de livro ou arquivo de nota.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tipo {
    Livro,
    Nota,
}

/// Algo que está numa pasta antiga e pode ser movido.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Antigo {
    pub tipo: Tipo,
    pub origem: PathBuf,
    /// A pasta antiga que tem que conter a origem, como filha direta.
    pub base: PathBuf,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Movimento {
    pub origem: PathBuf,
    pub destino: PathBuf,
    pub tipo: Tipo,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Motivo {
    EmUso,
    /// Não é filha direta da pasta antiga declarada: nunca se move.
    Fora,
    NomeInvalido,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pulado {
    pub origem: PathBuf,
    pub motivo: Motivo,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Plano {
    pub mover: Vec<Movimento>,
    pub pulados: Vec<Pulado>,
}

pub struct Destinos<'a> {
    pub livros: &'a Path,
    pub notas: &'a Path,
}

/// `origem` é filha direta de `base`, sem `..` nem `.` no caminho.
fn dentro_direto(origem: &Path, base: &Path) -> bool {
    !origem
        .components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        && origem.parent() == Some(base)
        && origem.file_name().is_some()
}

/// Nome livre no destino. Livro vira `nome-2`, nota vira `nome (2).ext`; nunca sobrescreve.
fn escolher(dir: &Path, nome: &str, tipo: Tipo, ocupados: &HashSet<PathBuf>) -> PathBuf {
    let primeiro = dir.join(nome);
    if !ocupados.contains(&primeiro) {
        return primeiro;
    }
    let (base, ext) = match (tipo, nome.rsplit_once('.')) {
        (Tipo::Nota, Some((b, e))) if !b.is_empty() => (b, Some(e)),
        _ => (nome, None),
    };
    for n in 2u32.. {
        let novo = match (tipo, ext) {
            (Tipo::Livro, _) => format!("{base}-{n}"),
            (Tipo::Nota, Some(e)) => format!("{base} ({n}).{e}"),
            (Tipo::Nota, None) => format!("{base} ({n})"),
        };
        let p = dir.join(novo);
        if !ocupados.contains(&p) {
            return p;
        }
    }
    unreachable!("a sequência de números não termina")
}

/// Escolhe o que move e para onde. Puro: quem chama lê o disco e passa `existentes` (o que já
/// existe nos destinos) e `em_uso` (origens que estão sendo usadas agora).
pub fn planejar(
    antigos: &[Antigo],
    destinos: &Destinos,
    existentes: &HashSet<PathBuf>,
    em_uso: &HashSet<PathBuf>,
) -> Plano {
    let mut ocupados = existentes.clone();
    let mut vistos: HashSet<PathBuf> = HashSet::new();
    let mut plano = Plano::default();
    for a in antigos {
        if !vistos.insert(a.origem.clone()) {
            continue;
        }
        let dir = match a.tipo {
            Tipo::Livro => destinos.livros,
            Tipo::Nota => destinos.notas,
        };
        // Já está na pasta nova: não é antigo.
        if a.origem.parent() == Some(dir) {
            continue;
        }
        if em_uso.contains(&a.origem) {
            plano.pulados.push(Pulado {
                origem: a.origem.clone(),
                motivo: Motivo::EmUso,
            });
            continue;
        }
        if !dentro_direto(&a.origem, &a.base) {
            plano.pulados.push(Pulado {
                origem: a.origem.clone(),
                motivo: Motivo::Fora,
            });
            continue;
        }
        let Some(nome) = a.origem.file_name().and_then(|n| n.to_str()) else {
            plano.pulados.push(Pulado {
                origem: a.origem.clone(),
                motivo: Motivo::NomeInvalido,
            });
            continue;
        };
        let destino = escolher(dir, nome, a.tipo, &ocupados);
        ocupados.insert(destino.clone());
        plano.mover.push(Movimento {
            origem: a.origem.clone(),
            destino,
            tipo: a.tipo,
        });
    }
    plano
}

/// Pastas de livro antigas: a padrão do AppData, a da voz (se mudou) e a configurada à mão.
fn raizes_antigas_de_livros(app: &AppHandle, dados: &Path) -> Vec<PathBuf> {
    let mut v = vec![
        dados.join("voz").join("livros"),
        crate::voz::motor::pasta(app).join("livros"),
    ];
    if let Some(p) = crate::voz::config(app)
        .pasta_livros
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
    {
        v.push(PathBuf::from(p));
    }
    v
}

/// Subpastas que são livro da Lalia (id simples e `livro.json`). Link nunca é seguido.
fn livros_em(base: &Path) -> Vec<Antigo> {
    let Ok(es) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    es.flatten()
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_dir())
                && e.file_name()
                    .to_str()
                    .is_some_and(crate::voz::livros::id_valido)
                && e.path().join("livro.json").is_file()
        })
        .map(|e| Antigo {
            tipo: Tipo::Livro,
            origem: e.path(),
            base: base.to_path_buf(),
        })
        .collect()
}

/// Arquivos soltos da pasta de notas antiga.
fn notas_em(base: &Path) -> Vec<Antigo> {
    let Ok(es) = std::fs::read_dir(base) else {
        return Vec::new();
    };
    es.flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .map(|e| Antigo {
            tipo: Tipo::Nota,
            origem: e.path(),
            base: base.to_path_buf(),
        })
        .collect()
}

fn existentes(pastas: &[&Path]) -> HashSet<PathBuf> {
    pastas
        .iter()
        .filter_map(|p| std::fs::read_dir(p).ok())
        .flatten()
        .flatten()
        .map(|e| e.path())
        .collect()
}

/// Livros que estão sendo gerados ou juntados agora: não se mexe neles.
fn em_uso(app: &AppHandle, raizes: &[PathBuf]) -> HashSet<PathBuf> {
    let ids: Vec<String> = match app.try_state::<Arc<crate::voz::VozState>>() {
        Some(st) => [st.livros.gerando(), st.livros.ocupado()]
            .into_iter()
            .flatten()
            .collect(),
        None => Vec::new(),
    };
    raizes
        .iter()
        .flat_map(|r| ids.iter().map(move |id| r.join(id)))
        .collect()
}

#[derive(Serialize)]
struct Marcador {
    versao: u32,
    movidos: Vec<String>,
    pulados: Vec<String>,
}

fn gravar_marcador(dados: &Path, marca: &Marcador) {
    let _ = std::fs::create_dir_all(dados);
    if let Ok(json) = serde_json::to_string_pretty(marca) {
        let _ = std::fs::write(dados.join(MARCADOR), json);
    }
}

/// Move livros e notas das pastas antigas para a estrutura nova. Roda uma vez: o marcador
/// fica na pasta de dados. Se algo estava em uso ou não pôde ser movido, o marcador não é
/// gravado e a próxima abertura tenta de novo.
fn migrar(app: &AppHandle) {
    let Ok(dados) = portable::app_data_dir(app) else {
        return;
    };
    if dados.join(MARCADOR).exists() {
        return;
    }
    let raizes_livros = raizes_antigas_de_livros(app, &dados);
    let antigos: Vec<Antigo> = raizes_livros.iter().flat_map(|r| livros_em(r)).collect();

    let (movidos, pulados, completo) = levar(app, &antigos, &raizes_livros);
    if completo {
        gravar_marcador(
            &dados,
            &Marcador {
                versao: VERSAO_MIGRACAO,
                movidos,
                pulados,
            },
        );
    }
}

/// Leva `antigos` para as pastas atuais. Devolve o que moveu, o que pulou e se ficou tudo feito.
fn levar(
    app: &AppHandle,
    antigos: &[Antigo],
    raizes_livros: &[PathBuf],
) -> (Vec<String>, Vec<String>, bool) {
    let atuais = atuais(app);
    let plano = planejar(
        antigos,
        &Destinos {
            livros: atuais.livros.as_path(),
            notas: atuais.notas.as_path(),
        },
        &existentes(&[atuais.livros.as_path(), atuais.notas.as_path()]),
        &em_uso(app, raizes_livros),
    );

    let mut completo = !plano.pulados.iter().any(|p| p.motivo == Motivo::EmUso);
    let mut pulados: Vec<String> = plano
        .pulados
        .iter()
        .map(|p| format!("{}: {:?}", p.origem.display(), p.motivo))
        .collect();
    let mut movidos = Vec::new();
    for m in &plano.mover {
        let criado = m.destino.parent().map_or(Ok(()), std::fs::create_dir_all);
        match criado.and_then(|()| mover(&m.origem, &m.destino)) {
            Ok(()) => {
                log::info!(
                    "pastas: movido {} para {}",
                    m.origem.display(),
                    m.destino.display()
                );
                movidos.push(format!("{} -> {}", m.origem.display(), m.destino.display()));
            }
            Err(e) => {
                log::warn!("pastas: não movido {}: {e}", m.origem.display());
                pulados.push(format!("{}: {e}", m.origem.display()));
                completo = false;
            }
        }
    }
    if !movidos.is_empty() || !pulados.is_empty() {
        log::info!(
            "pastas: {} movido(s) e {} pulado(s)",
            movidos.len(),
            pulados.len()
        );
    }
    (movidos, pulados, completo)
}

/// Sufixo da cópia em andamento entre discos. Só a migração cria esse nome.
const PROVISORIO: &str = ".lalia-copiando";

fn existe(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok()
}

/// Move sem sobrescrever. No mesmo disco é um rename; entre discos (livros no D, Documentos no
/// C), copia para um nome provisório, confere arquivo por arquivo, dá o nome final e só então
/// apaga a origem. Qualquer falha antes disso deixa a origem intacta.
fn mover(origem: &Path, destino: &Path) -> io::Result<()> {
    // O rename do Windows substitui um arquivo existente: confere logo antes.
    if existe(destino) {
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    match std::fs::rename(origem, destino) {
        Err(e) if e.kind() == io::ErrorKind::CrossesDevices => {
            copiar_conferir_apagar(origem, destino)
        }
        r => r,
    }
}

fn copiar_conferir_apagar(origem: &Path, destino: &Path) -> io::Result<()> {
    let nome = destino
        .file_name()
        .ok_or_else(|| io::Error::other("destino sem nome"))?;
    let mut provisorio_nome = nome.to_os_string();
    provisorio_nome.push(PROVISORIO);
    let provisorio = destino.with_file_name(provisorio_nome);
    // Sobra de uma cópia interrompida (o app fechou no meio): a origem continua lá.
    if existe(&provisorio) {
        remover(&provisorio)?;
    }
    if let Err(e) = copiar(origem, &provisorio).and_then(|()| conferir(origem, &provisorio)) {
        let _ = remover(&provisorio);
        return Err(e);
    }
    if existe(destino) {
        let _ = remover(&provisorio);
        return Err(io::ErrorKind::AlreadyExists.into());
    }
    std::fs::rename(&provisorio, destino)?;
    // A cópia conferida já está no destino: só agora a origem sai.
    remover(origem)
}

fn remover(p: &Path) -> io::Result<()> {
    let m = std::fs::symlink_metadata(p)?;
    if m.is_dir() {
        std::fs::remove_dir_all(p)
    } else {
        std::fs::remove_file(p)
    }
}

/// Copia arquivo ou pasta. Link ou junção faz a cópia falhar: nunca é seguido.
fn copiar(de: &Path, para: &Path) -> io::Result<()> {
    let m = std::fs::symlink_metadata(de)?;
    if m.file_type().is_symlink() {
        return Err(io::Error::other(format!(
            "link não é copiado: {}",
            de.display()
        )));
    }
    if m.is_dir() {
        std::fs::create_dir(para)?;
        for e in std::fs::read_dir(de)? {
            let e = e?;
            copiar(&e.path(), &para.join(e.file_name()))?;
        }
        Ok(())
    } else {
        std::fs::copy(de, para).map(|_| ())
    }
}

/// A cópia tem os mesmos arquivos, com os mesmos tamanhos, que a origem.
fn conferir(origem: &Path, copia: &Path) -> io::Result<()> {
    if inventario(origem)? == inventario(copia)? {
        Ok(())
    } else {
        Err(io::Error::other("a cópia não bate com a origem"))
    }
}

/// Caminho relativo e tamanho de cada arquivo, em ordem.
fn inventario(raiz: &Path) -> io::Result<Vec<(PathBuf, u64)>> {
    fn andar(raiz: &Path, p: &Path, v: &mut Vec<(PathBuf, u64)>) -> io::Result<()> {
        let m = std::fs::symlink_metadata(p)?;
        if m.is_dir() {
            for e in std::fs::read_dir(p)? {
                andar(raiz, &e?.path(), v)?;
            }
        } else {
            let rel = p.strip_prefix(raiz).unwrap_or(p).to_path_buf();
            v.push((rel, m.len()));
        }
        Ok(())
    }
    let mut v = Vec::new();
    andar(raiz, raiz, &mut v)?;
    v.sort();
    Ok(v)
}

/// Pasta escolhida: caminho absoluto, sem `..`, com pelo menos uma parte (nunca `C:\`).
fn pasta_valida(p: &Path) -> bool {
    p.is_absolute()
        && !p
            .components()
            .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
        && p.components().any(|c| matches!(c, Component::Normal(_)))
}

fn info(p: &Pastas) -> InfoPastas {
    let s = |x: &Path| x.to_string_lossy().into_owned();
    InfoPastas {
        raiz: s(p.raiz.as_path()),
        padrao: s(p.padrao.as_path()),
        personalizada: p.raiz != p.padrao,
        livros: s(p.livros.as_path()),
        notas: s(p.notas.as_path()),
        audios: s(p.audios.as_path()),
    }
}

#[tauri::command]
#[specta::specta]
pub fn pastas_info(app: AppHandle) -> InfoPastas {
    info(&caminhos(&app))
}

/// Troca a raiz. Vazio volta à padrão. Os livros e as notas da pasta anterior vão junto, numa
/// thread, do mesmo jeito que a migração (sem sobrescrever; entre discos, cópia conferida).
#[tauri::command]
#[specta::specta]
pub fn pastas_definir_raiz(app: AppHandle, raiz: Option<String>) -> Result<InfoPastas, String> {
    let escolhida = raiz
        .as_deref()
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(PathBuf::from);
    if let Some(p) = &escolhida {
        if !pasta_valida(p) {
            return Err("pasta inválida".into());
        }
    }
    let anterior = atuais(&app);
    // Um livro gerando escreve na pasta atual: trocar agora o deixaria para trás.
    if !em_uso(&app, std::slice::from_ref(&anterior.livros)).is_empty() {
        return Err("ocupada".into());
    }
    let mut s = crate::settings::get_settings(&app);
    s.pastas.raiz = escolhida.map(|p| p.to_string_lossy().into_owned());
    crate::settings::write_settings(&app, s);
    let agora = atuais(&app);
    if agora.raiz != anterior.raiz {
        let app = app.clone();
        std::thread::spawn(move || {
            let _uma = MOVENDO.lock().unwrap_or_else(PoisonError::into_inner);
            let mut antigos = livros_em(&anterior.livros);
            antigos.extend(notas_em(&anterior.notas));
            levar(&app, &antigos, &[anterior.livros]);
        });
    }
    Ok(info(&agora))
}

#[cfg(test)]
mod testes {
    use super::*;

    fn doc() -> PathBuf {
        PathBuf::from("Usuario").join("Documents")
    }

    #[test]
    fn padrao_fica_em_documentos_com_o_nome_do_app() {
        let r = raiz_escolhida(None, &doc());
        assert_eq!(r, doc().join(PASTA_APP));
        assert_eq!(raiz_escolhida(Some("   "), &doc()), r);
        let p = Pastas::em(r.clone(), r.clone());
        assert_eq!(p.livros, r.join("Livros"));
        assert_eq!(p.notas, r.join("Notas"));
        assert_eq!(p.audios, r.join("Áudios"));
    }

    #[test]
    fn raiz_escolhida_vence_a_padrao() {
        assert_eq!(
            raiz_escolhida(Some(" D:/Meus Livros "), &doc()),
            PathBuf::from("D:/Meus Livros")
        );
    }

    fn velhos() -> (PathBuf, PathBuf) {
        let antigo = PathBuf::from("AppData").join("voz").join("livros");
        let notas = doc().join("Antiga").join("Notas");
        (antigo, notas)
    }

    #[test]
    fn livro_e_nota_vao_para_as_pastas_novas() {
        let (vl, vn) = velhos();
        let dl = padrao_em(&doc()).join("Livros");
        let dn = padrao_em(&doc()).join("Notas");
        let antigos = [
            Antigo {
                tipo: Tipo::Livro,
                origem: vl.join("dom-casmurro"),
                base: vl.clone(),
            },
            Antigo {
                tipo: Tipo::Nota,
                origem: vn.join("ideia.md"),
                base: vn.clone(),
            },
        ];
        let plano = planejar(
            &antigos,
            &Destinos {
                livros: &dl,
                notas: &dn,
            },
            &HashSet::new(),
            &HashSet::new(),
        );
        assert_eq!(
            plano.mover,
            vec![
                Movimento {
                    origem: vl.join("dom-casmurro"),
                    destino: dl.join("dom-casmurro"),
                    tipo: Tipo::Livro,
                },
                Movimento {
                    origem: vn.join("ideia.md"),
                    destino: dn.join("ideia.md"),
                    tipo: Tipo::Nota,
                },
            ]
        );
        assert!(plano.pulados.is_empty());
    }

    #[test]
    fn conflito_renomeia_e_nunca_sobrescreve() {
        let (vl, vn) = velhos();
        let dl = PathBuf::from("Lalia").join("Livros");
        let dn = PathBuf::from("Lalia").join("Notas");
        let existentes: HashSet<PathBuf> = [dl.join("dom-casmurro"), dn.join("ideia.md")]
            .into_iter()
            .collect();
        // Dois livros com o mesmo nome vindos de pastas antigas diferentes.
        let outra = PathBuf::from("Outra");
        let antigos = [
            Antigo {
                tipo: Tipo::Livro,
                origem: vl.join("dom-casmurro"),
                base: vl.clone(),
            },
            Antigo {
                tipo: Tipo::Livro,
                origem: outra.join("dom-casmurro"),
                base: outra.clone(),
            },
            Antigo {
                tipo: Tipo::Nota,
                origem: vn.join("ideia.md"),
                base: vn.clone(),
            },
        ];
        let plano = planejar(
            &antigos,
            &Destinos {
                livros: &dl,
                notas: &dn,
            },
            &existentes,
            &HashSet::new(),
        );
        let destinos: Vec<&PathBuf> = plano.mover.iter().map(|m| &m.destino).collect();
        assert_eq!(
            destinos,
            vec![
                &dl.join("dom-casmurro-2"),
                &dl.join("dom-casmurro-3"),
                &dn.join("ideia (2).md"),
            ]
        );
    }

    #[test]
    fn em_uso_fica_e_fora_da_pasta_antiga_nunca_move() {
        let (vl, vn) = velhos();
        let dl = PathBuf::from("Lalia").join("Livros");
        let dn = PathBuf::from("Lalia").join("Notas");
        let em_uso: HashSet<PathBuf> = [vl.join("ocupado")].into_iter().collect();
        let antigos = [
            Antigo {
                tipo: Tipo::Livro,
                origem: vl.join("ocupado"),
                base: vl.clone(),
            },
            Antigo {
                tipo: Tipo::Livro,
                origem: vl.join("..").join("fora"),
                base: vl.clone(),
            },
            Antigo {
                tipo: Tipo::Livro,
                origem: vl.join("sub").join("aninhado"),
                base: vl.clone(),
            },
            Antigo {
                tipo: Tipo::Nota,
                origem: PathBuf::from("Qualquer").join("nota.md"),
                base: vn.clone(),
            },
        ];
        let plano = planejar(
            &antigos,
            &Destinos {
                livros: &dl,
                notas: &dn,
            },
            &HashSet::new(),
            &em_uso,
        );
        assert!(plano.mover.is_empty(), "moveu algo: {:?}", plano.mover);
        let motivos: Vec<&Motivo> = plano.pulados.iter().map(|p| &p.motivo).collect();
        assert_eq!(
            motivos,
            vec![&Motivo::EmUso, &Motivo::Fora, &Motivo::Fora, &Motivo::Fora]
        );
    }

    #[test]
    fn ja_na_pasta_nova_e_repeticao_nao_movem_nem_avisam() {
        let dl = PathBuf::from("Lalia").join("Livros");
        let dn = PathBuf::from("Lalia").join("Notas");
        let antigos = [
            // Pasta configurada que já é a nova.
            Antigo {
                tipo: Tipo::Livro,
                origem: dl.join("abc"),
                base: dl.clone(),
            },
            Antigo {
                tipo: Tipo::Livro,
                origem: PathBuf::from("X").join("abc"),
                base: PathBuf::from("X"),
            },
            Antigo {
                tipo: Tipo::Livro,
                origem: PathBuf::from("X").join("abc"),
                base: PathBuf::from("X"),
            },
        ];
        let plano = planejar(
            &antigos,
            &Destinos {
                livros: &dl,
                notas: &dn,
            },
            &HashSet::new(),
            &HashSet::new(),
        );
        assert_eq!(plano.mover.len(), 1);
        assert!(plano.pulados.is_empty());
    }

    #[test]
    fn segunda_rodada_nao_move_nada() {
        let (vl, _) = velhos();
        let dl = PathBuf::from("Lalia").join("Livros");
        let dn = PathBuf::from("Lalia").join("Notas");
        let mut origens = vec![Antigo {
            tipo: Tipo::Livro,
            origem: vl.join("abc"),
            base: vl.clone(),
        }];
        let destinos = Destinos {
            livros: &dl,
            notas: &dn,
        };
        let primeira = planejar(&origens, &destinos, &HashSet::new(), &HashSet::new());
        assert_eq!(primeira.mover.len(), 1);
        // Simula o disco depois de mover: a origem sumiu, o destino passou a existir.
        origens.retain(|a| !primeira.mover.iter().any(|m| m.origem == a.origem));
        let existentes: HashSet<PathBuf> =
            primeira.mover.iter().map(|m| m.destino.clone()).collect();
        let segunda = planejar(&origens, &destinos, &existentes, &HashSet::new());
        assert_eq!(segunda, Plano::default());
    }

    fn tmp(nome: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("lalia-pastas-{nome}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    fn livro_falso(dir: &Path) {
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("livro.json"), "{\"titulo\":\"x\"}").unwrap();
        std::fs::write(dir.join("01-a.wav"), vec![7u8; 70_000]).unwrap();
        std::fs::write(dir.join("sub").join("capa.jpg"), [1u8, 2, 3]).unwrap();
    }

    // A cópia entre discos não dá para simular num teste: o caminho de cópia é chamado direto.
    #[test]
    fn copia_conferida_leva_tudo_e_so_entao_apaga_a_origem() {
        let base = tmp("copia");
        let origem = base.join("velho").join("dom-casmurro");
        let destino = base.join("novo").join("dom-casmurro");
        livro_falso(&origem);
        std::fs::create_dir_all(destino.parent().unwrap()).unwrap();
        let antes = inventario(&origem).unwrap();
        copiar_conferir_apagar(&origem, &destino).unwrap();
        assert!(!existe(&origem), "a origem deveria ter saído");
        assert_eq!(inventario(&destino).unwrap(), antes);
        assert!(!existe(
            &base.join("novo").join(format!("dom-casmurro{PROVISORIO}"))
        ));
        // Nota solta (arquivo) também.
        let nota = base.join("velho").join("ideia.md");
        std::fs::write(&nota, "texto").unwrap();
        copiar_conferir_apagar(&nota, &base.join("novo").join("ideia.md")).unwrap();
        assert_eq!(
            std::fs::read_to_string(base.join("novo").join("ideia.md")).unwrap(),
            "texto"
        );
        assert!(!existe(&nota));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn destino_ocupado_nunca_e_sobrescrito_e_a_origem_fica() {
        let base = tmp("ocupado");
        let origem = base.join("ideia.md");
        let destino = base.join("novo").join("ideia.md");
        std::fs::create_dir_all(destino.parent().unwrap()).unwrap();
        std::fs::write(&origem, "minha nota").unwrap();
        std::fs::write(&destino, "outra nota").unwrap();
        assert!(mover(&origem, &destino).is_err());
        assert!(copiar_conferir_apagar(&origem, &destino).is_err());
        assert_eq!(std::fs::read_to_string(&origem).unwrap(), "minha nota");
        assert_eq!(std::fs::read_to_string(&destino).unwrap(), "outra nota");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn sobra_de_copia_interrompida_e_refeita_sem_perder_a_origem() {
        let base = tmp("sobra");
        let origem = base.join("velho").join("livro");
        livro_falso(&origem);
        let sobra = base.join("novo").join(format!("livro{PROVISORIO}"));
        std::fs::create_dir_all(&sobra).unwrap();
        std::fs::write(sobra.join("01-a.wav"), [0u8; 10]).unwrap();
        copiar_conferir_apagar(&origem, &base.join("novo").join("livro")).unwrap();
        assert!(!existe(&sobra));
        assert_eq!(
            std::fs::metadata(base.join("novo").join("livro").join("01-a.wav"))
                .unwrap()
                .len(),
            70_000
        );
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn mover_no_mesmo_disco_e_rename() {
        let base = tmp("rename");
        let origem = base.join("a");
        livro_falso(&origem);
        mover(&origem, &base.join("b")).unwrap();
        assert!(!existe(&origem));
        assert!(base.join("b").join("livro.json").is_file());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn pasta_valida_recusa_raiz_e_relativo() {
        assert!(!pasta_valida(Path::new("relativa")));
        assert!(!pasta_valida(Path::new("/")));
        assert!(!pasta_valida(Path::new("/a/../b")));
        assert!(pasta_valida(&std::env::temp_dir().join("Livros")));
    }
}
