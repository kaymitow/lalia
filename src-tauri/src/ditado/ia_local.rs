//! IA da Lalia no próprio PC: `llama-server` do llama.cpp (MIT) e um modelo GGUF, baixados só quando a pessoa clica.
//! O servidor sobe sob demanda em `ia_servidor`. Tudo fica na pasta da IA (padrão: `models/ia`, fora da
//! pasta de modelos de ditado, que o Handy varre à procura de `.gguf` no nível de cima).
// ponytail: o download e a extração são cópias das de `voz/motor.rs` (funções privadas de lá).

use super::config::DitadoConfig;
use crate::settings::get_settings;
use futures_util::StreamExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
use specta::Type;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter};

/// Um arquivo baixado com URL, tamanho e SHA-256 fixos.
pub struct Arquivo {
    pub nome: &'static str,
    pub url: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

/// llama.cpp b12931 (2026-12-02), MIT. Tamanho e SHA-256 vêm da API de releases do GitHub
/// (o Vulkan foi baixado e conferido na bancada).
pub const MOTOR_VULKAN: Arquivo = Arquivo {
    nome: "llama-b12931-bin-win-vulkan-x64.zip",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/llama-b12931-bin-win-vulkan-x64.zip",
    bytes: 38_100_116,
    sha256: "49e61d5cad2794d40fcb405314adc423fe8e26d16ea29ca0de604fb397d0f727",
};
pub const MOTOR_CPU: Arquivo = Arquivo {
    nome: "llama-b12931-bin-win-cpu-x64.zip",
    url: "https://github.com/ggml-org/llama.cpp/releases/download/b12931/llama-b12931-bin-win-cpu-x64.zip",
    bytes: 25_569_512,
    sha256: "721df5b2148d5a9a18df313943395253a9120c9fa94ff31ecf46072d17a1678e",
};

/// Modelos Qwen3.5 (Apache-2.0) do Unsloth, GGUF Q4_K_M, texto apenas (sem os `mmproj` de imagem).
/// Qwen3.5 tem bom português entre os modelos pequenos com licença livre. Q4_K_M é o quant de
/// equilíbrio entre tamanho e qualidade. Os números de RAM são estimativas, não medidas.
pub struct ModeloIa {
    pub id: &'static str,
    pub nome: &'static str,
    pub licenca: &'static str,
    /// Commit do repositório no Hugging Face; o teste confere que a URL baixa este.
    #[allow(dead_code)]
    pub revisao: &'static str,
    pub ram_gb: u32,
    pub recomendado: bool,
    pub arquivo: Arquivo,
}

pub const MODELOS: [ModeloIa; 3] = [
    ModeloIa {
        id: "qwen3.5-2b",
        nome: "Qwen3.5 2B",
        licenca: "Apache-2.0",
        revisao: "f6d5376be1edb4d416d56da11e5397a961aca8ae",
        ram_gb: 4,
        recomendado: false,
        arquivo: Arquivo {
            nome: "Qwen3.5-2B-Q4_K_M.gguf",
            url: "https://huggingface.co/unsloth/Qwen3.5-2B-GGUF/resolve/f6d5376be1edb4d416d56da11e5397a961aca8ae/Qwen3.5-2B-Q4_K_M.gguf",
            bytes: 1_280_835_840,
            sha256: "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
        },
    },
    ModeloIa {
        id: "qwen3.5-4b",
        nome: "Qwen3.5 4B",
        licenca: "Apache-2.0",
        revisao: "e87f176479d0855a907a41277aca2f8ee7a09523",
        ram_gb: 8,
        recomendado: true,
        arquivo: Arquivo {
            nome: "Qwen3.5-4B-Q4_K_M.gguf",
            url: "https://huggingface.co/unsloth/Qwen3.5-4B-GGUF/resolve/e87f176479d0855a907a41277aca2f8ee7a09523/Qwen3.5-4B-Q4_K_M.gguf",
            bytes: 2_740_937_888,
            sha256: "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
        },
    },
    ModeloIa {
        id: "qwen3.5-9b",
        nome: "Qwen3.5 9B",
        licenca: "Apache-2.0",
        revisao: "3885219b6810b007914f3a7950a8d1b469d598a5",
        ram_gb: 16,
        recomendado: false,
        arquivo: Arquivo {
            nome: "Qwen3.5-9B-Q4_K_M.gguf",
            url: "https://huggingface.co/unsloth/Qwen3.5-9B-GGUF/resolve/3885219b6810b007914f3a7950a8d1b469d598a5/Qwen3.5-9B-Q4_K_M.gguf",
            bytes: 5_680_522_464,
            sha256: "03b74727a860a56338e042c4420bb3f04b2fec5734175f4cb9fa853daf52b7e8",
        },
    },
];

/// Quanto tempo sem pedido antes de fechar o servidor.
pub const OCIOSO: Duration = Duration::from_secs(10 * 60);

static BAIXANDO: AtomicBool = AtomicBool::new(false);
static CANCELAR: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone, Type)]
pub struct ModeloEstado {
    pub id: String,
    pub nome: String,
    pub licenca: String,
    pub mb: u32,
    pub ram_gb: u32,
    pub recomendado: bool,
    pub baixado: bool,
}

#[derive(Serialize, Clone, Type)]
pub struct EstadoIaLocal {
    pub pasta: String,
    pub backend: String,
    pub motor_ok: bool,
    pub baixando: bool,
    pub rodando: bool,
    pub modelos: Vec<ModeloEstado>,
}

#[derive(Serialize, Clone)]
struct Progresso {
    alvo: String,
    etapa: String,
    baixado: u64,
    total: u64,
    erro: Option<String>,
}

pub fn modelo(id: &str) -> Option<&'static ModeloIa> {
    MODELOS.iter().find(|m| m.id == id)
}

/// Vulkan se a máquina tem o loader (a GPU é usada pelo llama.cpp); CPU caso contrário.
pub fn backend() -> &'static str {
    if crate::voz::motor::tem_vulkan() {
        "vulkan"
    } else {
        "cpu"
    }
}

pub fn exe(pasta: &Path, backend: &str) -> PathBuf {
    pasta.join("motor").join(backend).join("llama-server.exe")
}

const RUNTIME_VC: [&str; 3] = ["msvcp140.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

/// Copia o runtime do VC++ da pasta do app para a do llama-server, sem sobrescrever o que já houver.
/// Devolve quantos arquivos copiou.
pub fn copiar_runtime_vc(app_dir: &Path, motor_dir: &Path) -> usize {
    RUNTIME_VC
        .iter()
        .filter(|nome| {
            let (de, para) = (app_dir.join(nome), motor_dir.join(nome));
            de.is_file() && !para.exists() && std::fs::copy(&de, &para).is_ok()
        })
        .count()
}

pub fn arquivo_modelo(pasta: &Path, m: &ModeloIa) -> PathBuf {
    pasta.join("modelos").join(m.arquivo.nome)
}

// ponytail: só o tamanho confere o que já está no disco; o SHA-256 é conferido no download.
pub fn modelo_ok(pasta: &Path, m: &ModeloIa) -> bool {
    std::fs::metadata(arquivo_modelo(pasta, m))
        .map(|x| x.len() == m.arquivo.bytes)
        .unwrap_or(false)
}

/// Pasta da IA: a configurada, ou `models/ia` dentro da pasta de dados da Lalia.
pub fn pasta_de(app: &AppHandle, cfg: &DitadoConfig) -> PathBuf {
    match cfg.ia_local_pasta.trim() {
        "" => crate::portable::app_data_dir(app)
            .unwrap_or_default()
            .join("models")
            .join("ia"),
        p => PathBuf::from(p),
    }
}

/// Baixa o motor (se faltar) e o modelo, com progresso no evento `ia-local-progresso`.
async fn instalar(app: &AppHandle, m: &ModeloIa) -> Result<(), String> {
    if !cfg!(all(windows, target_arch = "x86_64")) {
        return Err("a IA da Lalia só tem pacote para Windows x64 nesta versão".into());
    }
    let pasta = pasta_de(app, &get_settings(app).ditado);
    let b = backend();
    if !exe(&pasta, b).exists() {
        let pacote = if b == "vulkan" {
            &MOTOR_VULKAN
        } else {
            &MOTOR_CPU
        };
        let zip = pasta.join("downloads").join(pacote.nome);
        baixar(app, pacote, &zip, "motor").await?;
        let (z, destino) = (zip.clone(), pasta.join("motor").join(b));
        tokio::task::spawn_blocking(move || extrair(&z, &destino))
            .await
            .map_err(|e| e.to_string())??;
        let _ = std::fs::remove_file(&zip);
    }
    // Windows limpo não tem o runtime do VC++; o instalador da Lalia leva e o motor o usa.
    if let Some(app_dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(Path::to_path_buf))
    {
        copiar_runtime_vc(&app_dir, &pasta.join("motor").join(b));
    }
    if !modelo_ok(&pasta, m) {
        baixar(app, &m.arquivo, &arquivo_modelo(&pasta, m), m.id).await?;
    }
    Ok(())
}

/// Retoma de onde parou, confere tamanho e SHA-256 e só então põe o arquivo no lugar.
async fn baixar(app: &AppHandle, arq: &Arquivo, destino: &Path, alvo: &str) -> Result<(), String> {
    let parcial = PathBuf::from(format!("{}.parte", destino.display()));
    std::fs::create_dir_all(destino.parent().ok_or("caminho inválido")?)
        .map_err(|e| e.to_string())?;
    let mut feito = std::fs::metadata(&parcial)
        .map(|m| m.len())
        .unwrap_or(0)
        .min(arq.bytes);
    if feito < arq.bytes {
        let http = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .build()
            .map_err(|e| e.to_string())?;
        let mut req = http.get(arq.url);
        if feito > 0 {
            req = req.header("Range", format!("bytes={feito}-"));
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("falha de rede: {e}"))?;
        let status = resp.status();
        if feito > 0 && status.as_u16() != 206 {
            feito = 0; // o servidor ignorou o Range: recomeça
        }
        if !status.is_success() {
            return Err(format!("o servidor respondeu {status}"));
        }
        let mut arq_parcial = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .append(feito > 0)
            .truncate(feito == 0)
            .open(&parcial)
            .map_err(|e| e.to_string())?;
        let mut fluxo = resp.bytes_stream();
        let mut ultimo = Instant::now();
        loop {
            // Trava de estagnação: 60 s sem bytes é conexão presa, não lenta.
            let parte = match tokio::time::timeout(Duration::from_secs(60), fluxo.next()).await {
                Err(_) => {
                    return Err("o download travou (sem bytes por 60 s); tente de novo".into())
                }
                Ok(None) => break,
                Ok(Some(p)) => p.map_err(|e| format!("falha de rede: {e}"))?,
            };
            if CANCELAR.load(Ordering::SeqCst) {
                return Err("download cancelado (o que já veio fica para retomar)".into());
            }
            arq_parcial.write_all(&parte).map_err(|e| e.to_string())?;
            feito += parte.len() as u64;
            if ultimo.elapsed() > Duration::from_millis(250) {
                ultimo = Instant::now();
                progresso(app, alvo, "baixando", feito, arq.bytes, None);
            }
        }
        arq_parcial.flush().map_err(|e| e.to_string())?;
    }
    progresso(app, alvo, "conferindo", arq.bytes, arq.bytes, None);
    let tamanho = std::fs::metadata(&parcial).map(|m| m.len()).unwrap_or(0);
    let hash = if tamanho == arq.bytes {
        // Gigabytes de leitura: fora do executor.
        let p = parcial.clone();
        tokio::task::spawn_blocking(move || sha256_arquivo(&p))
            .await
            .map_err(|e| e.to_string())??
    } else {
        String::new()
    };
    if hash != arq.sha256 {
        let _ = std::fs::remove_file(&parcial);
        return Err(format!(
            "{}: tamanho ou SHA-256 não conferem; apaguei o arquivo, tente de novo",
            arq.nome
        ));
    }
    std::fs::rename(&parcial, destino).map_err(|e| e.to_string())
}

fn progresso(
    app: &AppHandle,
    alvo: &str,
    etapa: &str,
    baixado: u64,
    total: u64,
    erro: Option<String>,
) {
    let _ = app.emit(
        "ia-local-progresso",
        Progresso {
            alvo: alvo.into(),
            etapa: etapa.into(),
            baixado,
            total,
            erro,
        },
    );
}

fn sha256_arquivo(p: &Path) -> Result<String, String> {
    let mut f = std::fs::File::open(p).map_err(|e| e.to_string())?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Extrai ao lado e só então põe no lugar: uma extração pela metade (disco cheio) nunca parece
/// um motor instalado, e o próximo Baixar refaz.
fn extrair(zip: &Path, destino: &Path) -> Result<(), String> {
    let tmp = destino.with_extension("parte");
    let _ = std::fs::remove_dir_all(&tmp);
    extrair_em(zip, &tmp)?;
    let _ = std::fs::remove_dir_all(destino);
    std::fs::rename(&tmp, destino).map_err(|e| e.to_string())
}

fn extrair_em(zip: &Path, destino: &Path) -> Result<(), String> {
    let mut z = zip::ZipArchive::new(std::fs::File::open(zip).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    std::fs::create_dir_all(destino).map_err(|e| e.to_string())?;
    for i in 0..z.len() {
        let mut e = z.by_index(i).map_err(|e| e.to_string())?;
        let Some(rel) = e.enclosed_name() else {
            continue;
        }; // recusa ../ e caminhos absolutos
        let alvo = destino.join(rel);
        if e.is_dir() {
            std::fs::create_dir_all(&alvo).map_err(|e| e.to_string())?;
        } else {
            if let Some(pai) = alvo.parent() {
                std::fs::create_dir_all(pai).map_err(|e| e.to_string())?;
            }
            std::io::copy(
                &mut e,
                &mut std::fs::File::create(&alvo).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn ia_local_estado(app: AppHandle) -> EstadoIaLocal {
    let pasta = pasta_de(&app, &get_settings(&app).ditado);
    let b = backend();
    EstadoIaLocal {
        pasta: pasta.display().to_string(),
        backend: b.into(),
        motor_ok: exe(&pasta, b).exists(),
        baixando: BAIXANDO.load(Ordering::SeqCst),
        rodando: super::ia_servidor::rodando(),
        modelos: MODELOS
            .iter()
            .map(|m| ModeloEstado {
                id: m.id.into(),
                nome: m.nome.into(),
                licenca: m.licenca.into(),
                mb: (m.arquivo.bytes / 1_000_000) as u32,
                ram_gb: m.ram_gb,
                recomendado: m.recomendado,
                baixado: modelo_ok(&pasta, m),
            })
            .collect(),
    }
}

/// Baixa o motor e o modelo escolhido. Um download por vez.
#[tauri::command]
#[specta::specta]
pub async fn ia_local_baixar(app: AppHandle, id: String) -> Result<(), String> {
    let m = modelo(&id).ok_or("modelo desconhecido")?;
    if BAIXANDO.swap(true, Ordering::SeqCst) {
        return Err("já está baixando".into());
    }
    CANCELAR.store(false, Ordering::SeqCst);
    let r = instalar(&app, m).await;
    BAIXANDO.store(false, Ordering::SeqCst);
    progresso(
        &app,
        &id,
        if r.is_ok() { "pronto" } else { "erro" },
        0,
        0,
        r.clone().err(),
    );
    r
}

#[tauri::command]
#[specta::specta]
pub fn ia_local_cancelar() {
    CANCELAR.store(true, Ordering::SeqCst);
}

/// Apaga o modelo. Antes para o servidor, porque o Windows não apaga arquivo aberto por ele.
#[tauri::command]
#[specta::specta]
pub async fn ia_local_remover(app: AppHandle, id: String) -> Result<(), String> {
    let m = modelo(&id).ok_or("modelo desconhecido")?;
    if BAIXANDO.load(Ordering::SeqCst) {
        return Err("espere o download terminar".into());
    }
    super::ia_servidor::encerrar().await;
    let arq = arquivo_modelo(&pasta_de(&app, &get_settings(&app).ditado), m);
    if arq.exists() {
        std::fs::remove_file(&arq).map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod testes {
    use super::*;

    #[test]
    fn catalogo_tem_dados_completos() {
        let mut ids = std::collections::HashSet::new();
        for m in &MODELOS {
            assert!(ids.insert(m.id), "id repetido: {}", m.id);
            assert_eq!(m.revisao.len(), 40, "{}: revisão não é commit", m.id);
            assert!(
                m.arquivo.url.contains(m.revisao),
                "{}: URL fora da revisão",
                m.id
            );
            assert!(m.arquivo.url.starts_with("https://huggingface.co/"));
            assert!(m.arquivo.url.ends_with(m.arquivo.nome));
            assert_eq!(m.arquivo.sha256.len(), 64, "{}: sha256", m.id);
            assert!(m.arquivo.sha256.bytes().all(|b| b.is_ascii_hexdigit()));
            assert!(m.arquivo.bytes > 1_000_000, "{}: tamanho", m.id);
            assert_eq!(m.licenca, "Apache-2.0");
        }
        assert_eq!(MODELOS.iter().filter(|m| m.recomendado).count(), 1);
        for motor in [&MOTOR_VULKAN, &MOTOR_CPU] {
            assert!(motor.url.contains("/b12931/"));
            assert!(motor.url.ends_with(motor.nome));
            assert_eq!(motor.sha256.len(), 64);
            assert!(motor.bytes > 1_000_000);
        }
    }

    #[test]
    fn runtime_vc_copia_so_o_que_falta() {
        let (app, motor) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        for n in RUNTIME_VC {
            std::fs::write(app.path().join(n), "novo").unwrap();
        }
        std::fs::write(motor.path().join("msvcp140.dll"), "antigo").unwrap();
        assert_eq!(copiar_runtime_vc(app.path(), motor.path()), 2);
        assert_eq!(
            std::fs::read(motor.path().join("msvcp140.dll")).unwrap(),
            b"antigo"
        );
        assert!(motor.path().join("vcruntime140_1.dll").exists());
        // Sem DLL no app, nada a copiar.
        let vazio = tempfile::tempdir().unwrap();
        assert_eq!(copiar_runtime_vc(vazio.path(), motor.path()), 0);
    }

    #[test]
    fn caminhos_ficam_na_pasta_da_ia() {
        let p = Path::new("D:/x/ia");
        assert!(exe(p, "vulkan").ends_with("motor/vulkan/llama-server.exe"));
        let m = modelo("qwen3.5-4b").unwrap();
        assert!(arquivo_modelo(p, m).ends_with("modelos/Qwen3.5-4B-Q4_K_M.gguf"));
    }

    #[test]
    fn modelo_so_conta_com_tamanho_certo() {
        let d = tempfile::tempdir().unwrap();
        let m = modelo("qwen3.5-2b").unwrap();
        assert!(!modelo_ok(d.path(), m));
        std::fs::create_dir_all(d.path().join("modelos")).unwrap();
        std::fs::write(arquivo_modelo(d.path(), m), b"curto").unwrap();
        assert!(!modelo_ok(d.path(), m));
    }

    #[test]
    fn sha256_confere() {
        let d = tempfile::tempdir().unwrap();
        let f = d.path().join("a");
        std::fs::write(&f, b"abc").unwrap();
        assert_eq!(
            sha256_arquivo(&f).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn zip_com_caminho_malicioso_nao_escapa() {
        let d = tempfile::tempdir().unwrap();
        let zp = d.path().join("m.zip");
        {
            let mut w = zip::ZipWriter::new(std::fs::File::create(&zp).unwrap());
            let o = zip::write::SimpleFileOptions::default();
            w.start_file("../fora.txt", o).unwrap();
            w.write_all(b"x").unwrap();
            w.start_file("ok.txt", o).unwrap();
            w.write_all(b"y").unwrap();
            w.finish().unwrap();
        }
        let dest = d.path().join("dest");
        // Uma extração velha pela metade some; a nova entra inteira, sem a pasta temporária.
        std::fs::create_dir_all(&dest).unwrap();
        std::fs::write(dest.join("velho.txt"), b"z").unwrap();
        extrair(&zp, &dest).unwrap();
        assert!(dest.join("ok.txt").exists());
        assert!(!dest.join("velho.txt").exists());
        assert!(!dest.with_extension("parte").exists());
        assert!(!d.path().join("fora.txt").exists());
    }
}
