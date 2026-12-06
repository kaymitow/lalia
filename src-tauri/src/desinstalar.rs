//! Desinstalar a Lalia: apaga só o que a própria Lalia criou e, se instalada, chama o desinstalador.
//
// A escolha do que apagar é `colher`, função pura e testada. Ela só devolve caminhos dentro das
// pastas que a própria Lalia escolhe (dados, dados locais, Documentos\Lalia padrão),
// nunca raiz de unidade, casa do usuário ou pasta de Documentos. Pasta que o usuário escolheu
// (voz, IA, livros, notas, receitas) fica e aparece em `deixados`; de uma pasta de livros
// escolhida saem só as pastas de livro que a Lalia criou. Os links simbólicos e junções são
// apagados como link, nunca seguidos.

use crate::portable;
use crate::settings::SETTINGS_STORE_PATH;
use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use tauri::{AppHandle, Manager};

/// Cada grupo que a tela mostra, com o tamanho e a pasta antes de apagar.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Type)]
#[serde(rename_all = "snake_case")]
pub enum Categoria {
    Configuracoes,
    Token,
    Historico,
    Receitas,
    Modelos,
    Caches,
    Voz,
    Logs,
    Credenciais,
    Inicializacao,
    Livros,
    Notas,
}

#[derive(Serialize, Clone, Type)]
pub struct Item {
    pub categoria: Categoria,
    pub bytes: f64,
    pub caminhos: Vec<String>,
}

#[derive(Serialize, Clone, Type)]
pub struct Plano {
    pub itens: Vec<Item>,
    /// Pastas que a Lalia não apaga (livros ou notas que ficam, pastas personalizadas).
    pub deixados: Vec<String>,
    pub portatil: bool,
    pub pasta_exe: String,
    /// Tem `uninstall.exe` ao lado: a instalação roda o desinstalador do Windows.
    pub instalada: bool,
}

#[derive(Serialize, Clone, Type)]
pub struct Resultado {
    /// Arquivos em uso que foram marcados para apagar na próxima inicialização do Windows.
    pub agendados: Vec<String>,
    /// O que não foi apagado nem agendado.
    pub falhas: Vec<String>,
    pub portatil: bool,
    pub pasta_exe: String,
    /// O desinstalador foi iniciado: o app deve fechar agora.
    pub desinstalador: bool,
}

/// As pastas de onde a Lalia tira o que apagar, já resolvidas pelas mesmas funções do app.
#[derive(Clone, Debug)]
pub struct Raizes {
    pub dados: PathBuf,
    pub local: Option<PathBuf>,
    pub logs: PathBuf,
    pub motor: PathBuf,
    /// Pasta da IA da Lalia (motor e modelos do `llama-server`).
    pub ia: PathBuf,
    pub livros: PathBuf,
    pub livros_ids: Vec<String>,
    pub notas: PathBuf,
    pub audios: PathBuf,
    pub receitas: PathBuf,
    /// Documentos\Lalia: a pasta padrão de livros, notas e áudios (a própria Lalia a criou).
    pub arquivos_padrao: Option<PathBuf>,
    /// A pasta Documentos do usuário.
    pub documentos: Option<PathBuf>,
    pub casa: Option<PathBuf>,
}

/// As caixas da tela de desinstalar. O programa, os caches e os logs saem sempre.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq, Eq, Type)]
pub struct Escolhas {
    /// Modelos de ditado, voz e IA.
    pub modelos: bool,
    /// Configurações, receitas e chaves no Cofre do Windows.
    pub configuracoes: bool,
    /// Histórico e áudios gravados.
    pub historico: bool,
    /// Meus arquivos em Documentos\Lalia: livros, notas e áudios.
    pub arquivos: bool,
}

impl Escolhas {
    pub const TUDO: Escolhas = Escolhas {
        modelos: true,
        configuracoes: true,
        historico: true,
        arquivos: true,
    };

    fn inclui(&self, c: Categoria) -> bool {
        match c {
            Categoria::Modelos | Categoria::Voz => self.modelos,
            Categoria::Configuracoes
            | Categoria::Token
            | Categoria::Receitas
            | Categoria::Credenciais => self.configuracoes,
            Categoria::Historico => self.historico,
            Categoria::Livros | Categoria::Notas => self.arquivos,
            Categoria::Caches | Categoria::Logs | Categoria::Inicializacao => true,
        }
    }
}

pub struct Colheita {
    pub alvos: Vec<(Categoria, PathBuf)>,
    pub deixados: Vec<PathBuf>,
}

/// Caminho para comparar: no Windows, maiúsculas e minúsculas dão no mesmo lugar.
fn chave(p: &Path) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(p.to_string_lossy().to_lowercase())
    } else {
        p.to_path_buf()
    }
}

/// Um caminho só é apagável se estiver estritamente dentro de uma pasta permitida, sem `..`,
/// com pelo menos duas partes (nunca `C:\` nem `D:\pasta`), e não for a casa nem Documentos
/// nem pasta que os contenha.
fn aceitavel(p: &Path, permitidas: &[&Path], proibidos: &[&Path]) -> bool {
    if p.components()
        .any(|c| matches!(c, Component::ParentDir | Component::CurDir))
    {
        return false;
    }
    let normais = p
        .components()
        .filter(|c| matches!(c, Component::Normal(_)))
        .count();
    if normais < 2 {
        return false;
    }
    let k = chave(p);
    if proibidos.iter().any(|x| chave(x).starts_with(&k)) {
        return false;
    }
    permitidas.iter().any(|r| {
        let r = chave(r);
        k != r && k.starts_with(&r)
    })
}

/// Escolhe o que apagar, só das categorias marcadas em `e`.
pub fn colher(r: &Raizes, e: Escolhas) -> Colheita {
    let apagar_extra = e.arquivos;

    // Só as pastas que a Lalia mesma escolhe: uma pasta configurada pode guardar coisas do usuário.
    let mut permitidas: Vec<&Path> = vec![r.dados.as_path()];
    if let Some(l) = &r.local {
        permitidas.push(l.as_path());
    }
    if let Some(p) = &r.arquivos_padrao {
        permitidas.push(p.as_path());
    }
    let mut proibidos: Vec<&Path> = Vec::new();
    if let Some(c) = &r.casa {
        proibidos.push(c.as_path());
    }
    if let Some(d) = &r.documentos {
        proibidos.push(d.as_path());
    }

    let mut alvos: Vec<(Categoria, PathBuf)> = Vec::new();
    let mut deixados: Vec<PathBuf> = Vec::new();
    let dentro = |p: &Path| aceitavel(p, &permitidas, &proibidos);
    let pedir = |cat: Categoria, p: PathBuf, alvos: &mut Vec<(Categoria, PathBuf)>| {
        if dentro(&p) {
            alvos.push((cat, p));
        }
    };

    let dados = &r.dados;
    pedir(
        Categoria::Configuracoes,
        dados.join(SETTINGS_STORE_PATH),
        &mut alvos,
    );
    // a memória da Lia some junto com as configurações.
    for nome in ["memoria-lia.json", "memoria-lia.json.tmp"] {
        pedir(Categoria::Configuracoes, dados.join(nome), &mut alvos);
    }
    pedir(Categoria::Historico, dados.join("history.db"), &mut alvos);
    pedir(
        Categoria::Historico,
        dados.join("history.db-wal"),
        &mut alvos,
    );
    pedir(
        Categoria::Historico,
        dados.join("history.db-shm"),
        &mut alvos,
    );
    pedir(Categoria::Historico, dados.join("recordings"), &mut alvos);
    // A fila "Ouvir depois" guarda os textos do usuário; os contadores, as palavras por dia.
    for nome in [
        "fila-ouvir.json",
        "fila-ouvir.json.tmp",
        "fila-ouvir.json.invalido",
        "contadores.json",
    ] {
        pedir(Categoria::Historico, dados.join(nome), &mut alvos);
    }
    pedir(Categoria::Modelos, dados.join("models"), &mut alvos);
    pedir(Categoria::Modelos, dados.join("huggingface"), &mut alvos);
    pedir(Categoria::Caches, dados.join("webview"), &mut alvos);
    if let Some(l) = &r.local {
        pedir(Categoria::Caches, l.join("EBWebView"), &mut alvos);
    }
    pedir(Categoria::Logs, r.logs.clone(), &mut alvos);
    if dentro(&r.motor) {
        pedir(Categoria::Voz, r.motor.join("motor"), &mut alvos);
        pedir(Categoria::Voz, r.motor.join("modelos"), &mut alvos);
    } else {
        deixados.push(r.motor.clone());
    }
    // A IA na pasta padrão (dados\models\ia) sai com os modelos.
    if !dentro(&r.ia) {
        deixados.push(r.ia.clone());
    }

    if dentro(&r.receitas) {
        pedir(Categoria::Receitas, r.receitas.clone(), &mut alvos);
    } else {
        deixados.push(r.receitas.clone());
    }

    if apagar_extra {
        if dentro(&r.livros) {
            pedir(Categoria::Livros, r.livros.clone(), &mut alvos);
        } else {
            // Pasta escolhida: só as pastas de livro da Lalia (id simples, com livro.json).
            for id in &r.livros_ids {
                let p = r.livros.join(id);
                if Path::new(id).file_name() == Some(std::ffi::OsStr::new(id))
                    && aceitavel(&p, &[r.livros.as_path()], &proibidos)
                {
                    alvos.push((Categoria::Livros, p));
                }
            }
            deixados.push(r.livros.clone());
        }
        if dentro(&r.notas) {
            pedir(Categoria::Notas, r.notas.clone(), &mut alvos);
        } else {
            deixados.push(r.notas.clone());
        }
        if dentro(&r.audios) {
            pedir(Categoria::Notas, r.audios.clone(), &mut alvos);
        } else {
            deixados.push(r.audios.clone());
        }
    } else {
        deixados.push(r.livros.clone());
        deixados.push(r.notas.clone());
        deixados.push(r.audios.clone());
    }
    alvos.retain(|(c, _)| e.inclui(*c));
    deixados.sort();
    deixados.dedup();

    Colheita { alvos, deixados }
}

fn tamanho(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return 0;
    };
    if m.file_type().is_symlink() {
        return 0;
    }
    if m.is_dir() {
        return std::fs::read_dir(p)
            .map(|es| es.flatten().map(|e| tamanho(&e.path())).sum())
            .unwrap_or(0);
    }
    m.len()
}

/// Apaga sem seguir links. O que não sai (em uso) vai para `falhas`, na ordem em que deve sair.
fn apagar(p: &Path, falhas: &mut Vec<PathBuf>) {
    let Ok(m) = std::fs::symlink_metadata(p) else {
        return;
    };
    let ok = if m.file_type().is_symlink() {
        std::fs::remove_dir(p)
            .or_else(|_| std::fs::remove_file(p))
            .is_ok()
    } else if m.is_dir() {
        if let Ok(es) = std::fs::read_dir(p) {
            for e in es.flatten() {
                apagar(&e.path(), falhas);
            }
        }
        std::fs::remove_dir(p).is_ok()
    } else {
        std::fs::remove_file(p).is_ok()
    };
    if !ok {
        falhas.push(p.to_path_buf());
    }
}

#[cfg(windows)]
#[link(name = "kernel32")]
extern "system" {
    fn MoveFileExW(existing: *const u16, novo: *const u16, flags: u32) -> i32;
}

/// Marca o caminho para ser apagado na próxima inicialização do Windows.
#[cfg(windows)]
fn agendar(p: &Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    const MOVEFILE_DELAY_UNTIL_REBOOT: u32 = 0x4;
    let w: Vec<u16> = p.as_os_str().encode_wide().chain(Some(0)).collect();
    // SAFETY: `w` é uma string UTF-16 terminada em zero que vive durante a chamada; novo nome nulo.
    unsafe { MoveFileExW(w.as_ptr(), std::ptr::null(), MOVEFILE_DELAY_UNTIL_REBOOT) != 0 }
}

#[cfg(not(windows))]
fn agendar(_p: &Path) -> bool {
    false
}

fn raizes(app: &AppHandle) -> Result<Raizes, String> {
    let ajustes = crate::settings::get_settings(app);
    let dados = portable::app_data_dir(app).map_err(|e| e.to_string())?;
    let local = if portable::is_portable() {
        None
    } else {
        app.path().app_local_data_dir().ok()
    };
    let motor = crate::voz::motor::pasta(app);
    let ia = crate::ditado::ia_local::pasta_de(app, &ajustes.ditado);
    let arquivos = crate::pastas::caminhos(app);
    let livros_ids = crate::voz::livros::listar(&arquivos.livros)
        .into_iter()
        .map(|l| l.id)
        .collect();
    Ok(Raizes {
        logs: portable::app_log_dir(app).map_err(|e| e.to_string())?,
        notas: arquivos.notas,
        audios: arquivos.audios,
        receitas: crate::ditado::receitas::pasta(app, &ajustes.ditado)?,
        documentos: app.path().document_dir().ok(),
        arquivos_padrao: Some(arquivos.padrao),
        casa: app.path().home_dir().ok(),
        dados,
        local,
        motor,
        ia,
        livros: arquivos.livros,
        livros_ids,
    })
}

fn pasta_do_exe() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
        .unwrap_or_default()
}

fn texto(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

#[tauri::command]
#[specta::specta]
/// O plano lista tudo, para a tela mostrar o tamanho de cada caixa; as escolhas só valem ao executar.
pub fn desinstalar_plano(app: AppHandle) -> Result<Plano, String> {
    let r = raizes(&app)?;
    let colheita = colher(&r, Escolhas::TUDO);
    let ordem = [
        Categoria::Configuracoes,
        Categoria::Token,
        Categoria::Historico,
        Categoria::Receitas,
        Categoria::Modelos,
        Categoria::Caches,
        Categoria::Voz,
        Categoria::Logs,
        Categoria::Livros,
        Categoria::Notas,
        Categoria::Credenciais,
        Categoria::Inicializacao,
    ];
    let itens = ordem
        .into_iter()
        .map(|cat| {
            let caminhos: Vec<PathBuf> = colheita
                .alvos
                .iter()
                .filter(|(c, _)| *c == cat)
                .map(|(_, p)| p.clone())
                .collect();
            Item {
                categoria: cat,
                bytes: caminhos.iter().map(|p| tamanho(p) as f64).sum(),
                caminhos: caminhos.iter().map(|p| texto(p)).collect(),
            }
        })
        .collect();
    let portatil = portable::is_portable();
    let exe_dir = pasta_do_exe();
    Ok(Plano {
        itens,
        deixados: colheita.deixados.iter().map(|p| texto(p)).collect(),
        portatil,
        pasta_exe: texto(&exe_dir),
        instalada: !portatil && exe_dir.join("uninstall.exe").exists(),
    })
}

/// Para o que está em uso, apaga, remove credenciais e atalho de inicialização e, se instalada,
/// chama o desinstalador em silêncio. Quem chama deve fechar o app em seguida.
#[tauri::command]
#[specta::specta]
pub fn desinstalar_executar(app: AppHandle, escolhas: Escolhas) -> Result<Resultado, String> {
    // Solta os arquivos em uso antes de apagar: o motor de voz, a leitura, os livros, a IA e o
    // modelo. A IA espera no máximo 5 s; o que ficar preso é apagado na próxima inicialização.
    crate::voz::encerrar(&app);
    crate::voz::parar(&app);
    crate::voz::livro_cancelar(app.clone());
    crate::ditado::ia_local::ia_local_cancelar();
    tauri::async_runtime::block_on(async {
        let espera = std::time::Duration::from_secs(5);
        let _ = tokio::time::timeout(espera, crate::ditado::ia_servidor::encerrar()).await;
    });
    if let Some(tm) = app.try_state::<Arc<crate::managers::transcription::TranscriptionManager>>() {
        let _ = tm.unload_model();
    }

    let r = raizes(&app)?;
    let colheita = colher(&r, escolhas);
    let mut agendados = Vec::new();
    let mut falhas = Vec::new();
    for (_, caminho) in &colheita.alvos {
        let mut presos = Vec::new();
        apagar(caminho, &mut presos);
        for p in presos {
            if agendar(&p) {
                agendados.push(texto(&p));
            } else {
                falhas.push(texto(&p));
            }
        }
    }

    // Só remove as pastas-mãe se ficaram vazias: nunca apaga o que não é da Lalia.
    if escolhas.arquivos {
        if let Some(p) = &r.arquivos_padrao {
            let _ = std::fs::remove_dir(p);
        }
    }
    let _ = std::fs::remove_dir(&r.dados);
    if let Some(l) = &r.local {
        let _ = std::fs::remove_dir(l);
    }

    if escolhas.configuracoes {
        if let Err(e) = crate::ditado::cofre::guardar("") {
            falhas.push(format!("Credencial do Windows: {e}"));
        }
        if let Err(e) = crate::conversa::busca::guardar_chave("") {
            falhas.push(format!("Credencial do Windows (busca): {e}"));
        }
    }
    crate::autostart::apply_autostart(&app, false);

    let portatil = portable::is_portable();
    let exe_dir = pasta_do_exe();
    let desinstalador = !portatil && exe_dir.join("uninstall.exe").exists();
    if desinstalador {
        iniciar_desinstalador(&exe_dir);
    }
    Ok(Resultado {
        agendados,
        falhas,
        portatil,
        pasta_exe: texto(&exe_dir),
        desinstalador,
    })
}

/// Espera o app fechar (o desinstalador recusa rodar com o app aberto) e chama `uninstall.exe /S`.
/// Sem `_?=`: o NSIS se copia para a pasta temporária e de lá apaga também a si mesmo e a pasta
/// do programa (com `_?=` ele roda no lugar e fica para trás; e o `_?=` não aceita aspas, que
/// o Rust põe num caminho com espaço).
#[cfg(windows)]
fn iniciar_desinstalador(exe_dir: &Path) {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let desinstalador = exe_dir.join("uninstall.exe");
    let _ = std::process::Command::new("cmd")
        .args(["/C", "ping", "-n", "3", "127.0.0.1", ">nul", "&"])
        .arg(&desinstalador)
        .arg("/S")
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
}

#[cfg(not(windows))]
fn iniciar_desinstalador(_exe_dir: &Path) {}

/// Fecha o processo sem salvar as configurações de novo: elas já foram apagadas.
#[tauri::command]
#[specta::specta]
pub fn desinstalar_sair() {
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIVROS: &str = "livros";
    const SEM_ARQUIVOS: Escolhas = Escolhas {
        arquivos: false,
        ..Escolhas::TUDO
    };

    fn base() -> PathBuf {
        if cfg!(windows) {
            PathBuf::from(r"C:\Users\teste")
        } else {
            PathBuf::from("/home/teste")
        }
    }

    fn raizes_padrao(b: &Path) -> Raizes {
        let dados = b.join("AppData").join("Roaming").join("lalia");
        let motor = dados.join("voz");
        let docs = b.join("Documents");
        let lalia = docs.join(crate::pastas::PASTA_APP);
        Raizes {
            notas: lalia.join("Notas"),
            audios: lalia.join("Áudios"),
            receitas: dados.join("receitas"),
            ia: dados.join("models").join("ia"),
            logs: b.join("AppData").join("Local").join("lalia").join("logs"),
            local: Some(b.join("AppData").join("Local").join("lalia")),
            livros_ids: vec!["abc".into()],
            arquivos_padrao: Some(lalia.clone()),
            documentos: Some(docs),
            casa: Some(b.to_path_buf()),
            dados,
            motor,
            livros: lalia.join("Livros"),
        }
    }

    #[test]
    fn nunca_apaga_raiz_casa_documentos_ou_fora_da_lalia() {
        let b = base();
        let proibidos = [
            PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" }),
            b.clone(),
            b.join("Documents"),
        ];
        // Pastas personalizadas perigosas, uma por vez.
        let ruins = [
            PathBuf::from(if cfg!(windows) { r"C:\" } else { "/" }),
            b.clone(),
            b.join("Documents"),
            b.join("..").join("outro"),
        ];
        for ruim in ruins {
            let mut r = raizes_padrao(&b);
            r.motor = ruim.clone();
            r.ia = ruim.clone();
            r.livros = ruim.join(LIVROS);
            r.livros_ids = vec!["..".into(), "abc".into()];
            r.notas = ruim.clone();
            r.audios = ruim.clone();
            r.receitas = ruim.clone();
            for extra in [false, true] {
                let c = colher(
                    &r,
                    Escolhas {
                        arquivos: extra,
                        ..Escolhas::TUDO
                    },
                );
                // A pasta escolhida fica: aparece entre as deixadas, nunca entre as apagadas.
                assert!(c.deixados.contains(&ruim), "{} sumiu", ruim.display());
                let da_lalia = [
                    r.dados.clone(),
                    r.local.clone().unwrap(),
                    b.join("Documents").join(crate::pastas::PASTA_APP),
                ];
                for (_, p) in &c.alvos {
                    assert!(
                        da_lalia.iter().any(|t| p.starts_with(t)) || *p == r.livros.join("abc"),
                        "fora das pastas da Lalia: {}",
                        p.display()
                    );
                    assert!(
                        !proibidos.iter().any(|x| x == p),
                        "caminho proibido: {}",
                        p.display()
                    );
                    assert!(
                        p.components().count() >= 3,
                        "raiz perigosa: {}",
                        p.display()
                    );
                    assert!(
                        !p.components()
                            .any(|c| matches!(c, Component::ParentDir | Component::CurDir)),
                        "caminho com ..: {}",
                        p.display()
                    );
                    assert!(!b.starts_with(p), "ancestral da casa: {}", p.display());
                }
            }
        }
    }

    #[test]
    fn pasta_escolhida_de_voz_e_ia_fica_inteira() {
        let b = base();
        let mut r = raizes_padrao(&b);
        // Voz e IA apontadas para a casa: "motor" e "modelos" ali podem ser do usuário.
        r.motor = b.clone();
        r.ia = b.join("IA");
        r.livros = b.join(LIVROS);
        let c = colher(&r, Escolhas::TUDO);
        for (_, p) in &c.alvos {
            assert!(
                *p != b.join("motor") && *p != b.join("modelos") && !p.starts_with(b.join("IA")),
                "apagaria pasta do usuário: {}",
                p.display()
            );
        }
        assert!(c.deixados.contains(&b) && c.deixados.contains(&b.join("IA")));
        // Dos livros, só as pastas que a Lalia criou.
        let livros: Vec<&PathBuf> = c
            .alvos
            .iter()
            .filter(|(k, _)| *k == Categoria::Livros)
            .map(|(_, p)| p)
            .collect();
        assert_eq!(livros, vec![&b.join(LIVROS).join("abc")]);
    }

    #[cfg(windows)]
    #[test]
    fn apagar_tira_a_juncao_sem_entrar_nela() {
        let d = tempfile::tempdir().unwrap();
        let alvo = d.path().join("alvo");
        std::fs::create_dir(&alvo).unwrap();
        std::fs::write(alvo.join("fica.txt"), "x").unwrap();
        let pasta = d.path().join("lalia");
        std::fs::create_dir(&pasta).unwrap();
        let juncao = pasta.join("link");
        let feito = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&juncao)
            .arg(&alvo)
            .output()
            .unwrap();
        assert!(feito.status.success(), "mklink /J falhou");
        let mut falhas = Vec::new();
        apagar(&pasta, &mut falhas);
        assert!(falhas.is_empty(), "{falhas:?}");
        assert!(!pasta.exists(), "a pasta com a junção ficou");
        assert!(alvo.join("fica.txt").exists(), "seguiu a junção");
    }

    #[cfg(windows)]
    #[test]
    fn casa_em_outra_caixa_continua_proibida() {
        let b = base();
        let mut r = raizes_padrao(&b);
        // Pasta de livros digitada em minúsculas, com um "livro" de id igual ao nome do usuário.
        r.livros = PathBuf::from(r"c:\users");
        r.livros_ids = vec!["teste".into()];
        let c = colher(&r, Escolhas::TUDO);
        assert!(
            !c.alvos.iter().any(|(_, p)| chave(p) == chave(&b)),
            "apagaria a casa"
        );
    }

    #[test]
    fn so_apaga_dentro_das_pastas_da_lalia() {
        let b = base();
        let r = raizes_padrao(&b);
        let c = colher(&r, Escolhas::TUDO);
        assert!(!c.alvos.is_empty());
        for (_, p) in &c.alvos {
            assert!(
                p.starts_with(&r.dados)
                    || p.starts_with(r.local.as_ref().unwrap())
                    || p.starts_with(b.join("Documents").join(crate::pastas::PASTA_APP)),
                "fora das pastas da Lalia: {}",
                p.display()
            );
        }
    }

    #[test]
    fn livros_ficam_se_a_caixa_esta_desmarcada() {
        let b = base();
        let r = raizes_padrao(&b);
        let sem = colher(&r, SEM_ARQUIVOS);
        let com = colher(&r, Escolhas::TUDO);
        assert!(!sem.alvos.iter().any(|(c, _)| *c == Categoria::Livros));
        assert!(!sem.alvos.iter().any(|(c, _)| *c == Categoria::Notas));
        assert!(com.alvos.iter().any(|(c, _)| *c == Categoria::Livros));
        // Os livros padrão não estão entre o que se apaga por padrão, nem o motor inteiro.
        for (_, p) in &sem.alvos {
            assert_ne!(p, &r.livros);
            assert_ne!(p, &r.motor);
        }
    }

    #[test]
    fn pasta_personalizada_de_livros_so_apaga_os_livros_pelo_id() {
        let b = base();
        let mut r = raizes_padrao(&b);
        r.livros = b.join("Livros");
        r.livros_ids = vec!["abc".into()];
        let c = colher(&r, Escolhas::TUDO);
        let livros: Vec<&PathBuf> = c
            .alvos
            .iter()
            .filter(|(k, _)| *k == Categoria::Livros)
            .map(|(_, p)| p)
            .collect();
        assert_eq!(livros, vec![&b.join("Livros").join("abc")]);
    }

    #[test]
    fn cada_caixa_so_leva_o_seu_grupo() {
        let r = raizes_padrao(&base());
        let nada = Escolhas {
            modelos: false,
            configuracoes: false,
            historico: false,
            arquivos: false,
        };
        let cats = |e: Escolhas| -> Vec<Categoria> {
            let mut v: Vec<Categoria> = colher(&r, e).alvos.iter().map(|(c, _)| *c).collect();
            v.dedup();
            v
        };
        // Sem nada marcado, só o programa: caches e logs.
        assert!(cats(nada)
            .iter()
            .all(|c| matches!(c, Categoria::Caches | Categoria::Logs)));
        let so = |e: Escolhas, ok: &[Categoria]| {
            let v = cats(e);
            assert!(!v.is_empty());
            assert!(
                v.iter()
                    .all(|c| ok.contains(c) || matches!(c, Categoria::Caches | Categoria::Logs)),
                "{v:?}"
            );
        };
        so(
            Escolhas {
                modelos: true,
                ..nada
            },
            &[Categoria::Modelos, Categoria::Voz],
        );
        so(
            Escolhas {
                historico: true,
                ..nada
            },
            &[Categoria::Historico],
        );
        so(
            Escolhas {
                configuracoes: true,
                ..nada
            },
            &[Categoria::Configuracoes, Categoria::Receitas],
        );
        so(
            Escolhas {
                arquivos: true,
                ..nada
            },
            &[Categoria::Livros, Categoria::Notas],
        );
        // Sem os arquivos, os dados do usuário em Documentos\Lalia nunca entram.
        let docs = base().join("Documents");
        let sem = colher(&r, SEM_ARQUIVOS);
        assert!(!sem.alvos.iter().any(|(_, p)| p.starts_with(&docs)));
    }
}
