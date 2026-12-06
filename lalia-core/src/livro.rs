//! Abre livros (EPUB, TXT, MD, DOCX) e devolve capítulos em texto puro.
//! Puro: lê só da memória, nunca toca o disco. Entrada é dado hostil.

use quick_xml::events::{BytesStart, BytesText, Event};
use quick_xml::Reader;
use regex::Regex;
use std::collections::HashSet;
use std::io::{Cursor, Read};
use std::path::Path;
use std::sync::OnceLock;

#[derive(Debug, Clone, PartialEq)]
pub struct Capitulo {
    pub titulo: String,
    pub texto: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Livro {
    pub titulo: String,
    pub autor: Option<String>,
    pub capitulos: Vec<Capitulo>,
}

/// Limite por arquivo dentro do ZIP (bytes realmente lidos).
const LIMITE_ARQUIVO: u64 = 50 * 1024 * 1024;
/// Limite somado de todos os arquivos lidos de um ZIP.
const LIMITE_TOTAL: u64 = 300 * 1024 * 1024;
const LIMITE_ENTRADAS: usize = 5_000;
/// Fontes embutidas (ofuscação de fonte não é DRM).
const EXTENSOES_FONTE: &[&str] = &[".ttf", ".otf", ".woff", ".woff2"];

/// Abre um livro pelo nome do arquivo (para a extensão) e pelos bytes.
pub fn abrir(nome: &str, bytes: &[u8]) -> Result<Livro, String> {
    let ext = Path::new(nome)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();
    let stem = Path::new(nome)
        .file_stem()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or("Livro")
        .to_string();
    match ext.as_str() {
        "epub" => abrir_epub(&stem, bytes),
        "docx" => abrir_docx(&stem, bytes),
        "txt" => abrir_texto(&stem, &decodificar(bytes), false),
        "md" => abrir_texto(&stem, &tirar_markdown(&decodificar(bytes)), true),
        _ => Err(format!("formato não suportado: .{ext}")),
    }
}

/// UTF-16 com BOM, UTF-8 (com ou sem BOM, mesmo com algum byte ruim) ou,
/// se não parece UTF-8, Windows-1252.
fn decodificar(bytes: &[u8]) -> String {
    let utf16 = |de: fn([u8; 2]) -> u16| {
        let u: Vec<u16> = bytes[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| de(*c))
            .collect();
        String::from_utf16_lossy(&u)
    };
    match bytes {
        [0xff, 0xfe, ..] => return utf16(u16::from_le_bytes),
        [0xfe, 0xff, ..] => return utf16(u16::from_be_bytes),
        _ => {}
    }
    let lossy = String::from_utf8_lossy(bytes);
    let ruins = lossy.chars().filter(|&c| c == '\u{fffd}').count();
    let bons = lossy
        .chars()
        .filter(|&c| !c.is_ascii() && c != '\u{fffd}')
        .count();
    // Um byte ruim num texto UTF-8 não pode virar mojibake no livro inteiro.
    if matches!(lossy, std::borrow::Cow::Borrowed(_)) || bons > ruins {
        lossy.trim_start_matches('\u{feff}').to_string()
    } else {
        bytes.iter().map(|&b| cp1252(b)).collect()
    }
}

/// Tira a marcação do Markdown que seria lida em voz alta.
fn tirar_markdown(texto: &str) -> String {
    static RES: OnceLock<[Regex; 4]> = OnceLock::new();
    let [imagem, link, inicio, enfase] = RES.get_or_init(|| {
        [
            Regex::new(r"!\[[^\]\n]*\]\([^)\n]*\)").expect("regex fixa"),
            Regex::new(r"\[([^\]\n]*)\]\([^)\n]*\)").expect("regex fixa"),
            Regex::new(r"(?m)^[ \t]*(?:>[ \t>]*|[-*+][ \t]+)").expect("regex fixa"),
            Regex::new(r"[*_`]+").expect("regex fixa"),
        ]
    });
    let t = imagem.replace_all(texto, "");
    let t = link.replace_all(&t, "$1");
    let t = inicio.replace_all(&t, "");
    enfase.replace_all(&t, "").into_owned()
}

fn cp1252(b: u8) -> char {
    const ALTO: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match b {
        0x80..=0x9f => ALTO[(b - 0x80) as usize],
        _ => char::from(b),
    }
}

/// Texto puro de um trecho: sem vazio repetido e espaços colapsados. Em TXT
/// (muitas vezes vindo de PDF), também une hífen de quebra de linha e tira
/// número de página isolado; em EPUB e DOCX um "1" sozinho é título e fica.
fn limpar(texto: &str, txt: bool) -> String {
    static HIFEN: OnceLock<Regex> = OnceLock::new();
    let hifen =
        HIFEN.get_or_init(|| Regex::new(r"(\p{L})-[ \t]*\r?\n[ \t]*(\p{Ll})").expect("regex fixa"));
    let unido = if txt {
        hifen.replace_all(texto, "$1$2")
    } else {
        texto.into()
    };
    let mut linhas: Vec<String> = Vec::new();
    for linha in unido.lines() {
        let limpa = linha.split_whitespace().collect::<Vec<_>>().join(" ");
        if limpa.is_empty() {
            if linhas.last().is_some_and(|l| !l.is_empty()) {
                linhas.push(String::new());
            }
            continue;
        }
        let so_numero = txt && limpa.len() <= 4 && limpa.chars().all(|c| c.is_ascii_digit());
        if so_numero {
            continue;
        }
        linhas.push(limpa);
    }
    linhas.join("\n").trim().to_string()
}

/// Monta o livro: texto antes do primeiro título vira "Início"; capítulos vazios saem.
fn montar(
    titulo: &str,
    pre: &str,
    caps: Vec<(String, String)>,
    txt: bool,
) -> Result<Livro, String> {
    let mut capitulos = Vec::new();
    let inicio = limpar(pre, txt);
    if !inicio.is_empty() {
        capitulos.push(Capitulo {
            titulo: "Início".into(),
            texto: inicio,
        });
    }
    for (t, corpo) in caps {
        let texto = limpar(&corpo, txt);
        if !texto.is_empty() {
            capitulos.push(Capitulo { titulo: t, texto });
        }
    }
    if capitulos.is_empty() {
        return Err("o livro não tem texto".into());
    }
    Ok(Livro {
        titulo: titulo.to_string(),
        autor: None,
        capitulos,
    })
}

fn cabecalho(linha: &str, md: bool) -> Option<String> {
    static CAP: OnceLock<Regex> = OnceLock::new();
    let t = linha.trim();
    if md && t.starts_with('#') {
        // "# Título" é título; "#hashtag" é texto.
        let resto = t.trim_start_matches('#');
        if resto.is_empty() || resto.starts_with(char::is_whitespace) {
            let titulo = resto.trim();
            return (!titulo.is_empty()).then(|| titulo.to_string());
        }
    }
    let re = CAP.get_or_init(|| {
        Regex::new(r"(?i)^(capítulo|cap\.)\s+([0-9]+|[ivxlcdm]+)\b.*$").expect("regex fixa")
    });
    (re.is_match(t) && t.chars().count() <= 200).then(|| t.to_string())
}

fn abrir_texto(stem: &str, texto: &str, md: bool) -> Result<Livro, String> {
    let mut caps: Vec<(String, String)> = Vec::new();
    let mut pre = String::new();
    for linha in texto.lines() {
        if let Some(titulo) = cabecalho(linha, md) {
            caps.push((titulo, String::new()));
        } else if let Some((_, txt)) = caps.last_mut() {
            txt.push_str(linha);
            txt.push('\n');
        } else {
            pre.push_str(linha);
            pre.push('\n');
        }
    }
    if caps.is_empty() {
        return montar(stem, "", vec![(stem.to_string(), pre)], !md);
    }
    montar(stem, &pre, caps, !md)
}

/// Lê um ZIP só da memória, com os limites de tamanho e de caminho.
struct Zip<'a> {
    arq: zip::ZipArchive<Cursor<&'a [u8]>>,
    lidos: u64,
}

impl<'a> Zip<'a> {
    fn abrir(bytes: &'a [u8]) -> Result<Self, String> {
        let arq = zip::ZipArchive::new(Cursor::new(bytes))
            .map_err(|e| format!("arquivo compactado inválido: {e}"))?;
        if arq.len() > LIMITE_ENTRADAS {
            return Err("arquivo com entradas demais".into());
        }
        Ok(Zip { arq, lidos: 0 })
    }

    /// `None` se o arquivo não existe. Caminhos com `..`, absolutos ou com `\` são recusados.
    fn ler(&mut self, nome: &str) -> Result<Option<Vec<u8>>, String> {
        let seguro = !nome.starts_with('/')
            && !nome.contains('\\')
            && !nome.contains(':')
            && !nome.split('/').any(|p| p == "..");
        if !seguro {
            return Err(format!("caminho recusado no arquivo: {nome}"));
        }
        let mut f = match self.arq.by_name(nome) {
            Ok(f) => f,
            Err(zip::result::ZipError::FileNotFound) => return Ok(None),
            Err(e) => return Err(format!("não consigo ler {nome}: {e}")),
        };
        if f.size() > LIMITE_ARQUIVO {
            return Err(format!("arquivo grande demais: {nome}"));
        }
        let mut buf = Vec::new();
        let n = (&mut f)
            .take(LIMITE_ARQUIVO + 1)
            .read_to_end(&mut buf)
            .map_err(|e| format!("erro ao ler {nome}: {e}"))? as u64;
        if n > LIMITE_ARQUIVO {
            return Err(format!("arquivo grande demais: {nome}"));
        }
        self.lidos += n;
        if self.lidos > LIMITE_TOTAL {
            return Err("arquivo descompactado grande demais".into());
        }
        Ok(Some(buf))
    }

    fn ler_obrigatorio(&mut self, nome: &str) -> Result<Vec<u8>, String> {
        self.ler(nome)?
            .ok_or_else(|| format!("arquivo faltando: {nome}"))
    }
}

fn eh_titulo_docx(estilo: &str) -> bool {
    let s: String = estilo
        .to_lowercase()
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect();
    let prefixo = ["heading", "título", "titulo", "ttulo"]
        .iter()
        .any(|p| s.starts_with(p));
    prefixo && s.chars().last().is_some_and(|c| c.is_ascii_digit())
}

fn valor_atributo(e: &BytesStart, nome: &[u8]) -> Option<String> {
    e.attributes()
        .flatten()
        .find(|a| a.key.local_name().as_ref() == nome)
        .and_then(|a| a.unescape_value().ok())
        .map(|v| v.into_owned())
}

fn abrir_docx(stem: &str, bytes: &[u8]) -> Result<Livro, String> {
    let mut zip = Zip::abrir(bytes)?;
    let xml = zip.ler_obrigatorio("word/document.xml")?;
    let mut reader = Reader::from_reader(xml.as_slice());
    let mut buf = Vec::new();
    let mut em_texto = false;
    // Parágrafos abertos: caixa de texto põe parágrafo dentro de parágrafo.
    let mut abertos: Vec<(String, Option<String>)> = Vec::new();
    // Dentro de mc:Fallback vem a cópia do que já veio em mc:Choice.
    let mut copia = 0usize;
    let mut pre = String::new();
    let mut caps: Vec<(String, String)> = Vec::new();
    loop {
        let evento = reader
            .read_event_into(&mut buf)
            .map_err(|e| format!("XML inválido no DOCX: {e}"))?;
        match evento {
            Event::Eof => break,
            Event::Start(e) if e.local_name().as_ref() == b"Fallback" => copia += 1,
            Event::End(e) if e.local_name().as_ref() == b"Fallback" => {
                copia = copia.saturating_sub(1)
            }
            _ if copia > 0 => {}
            Event::Start(e) if e.local_name().as_ref() == b"p" => {
                abertos.push((String::new(), None));
            }
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"pStyle" => {
                if let Some((_, estilo)) = abertos.last_mut() {
                    *estilo = valor_atributo(&e, b"val");
                }
            }
            Event::Start(e) if e.local_name().as_ref() == b"t" => em_texto = true,
            Event::End(e) if e.local_name().as_ref() == b"t" => em_texto = false,
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"tab" => {
                if let Some((par, _)) = abertos.last_mut() {
                    par.push(' ');
                }
            }
            Event::Empty(e) | Event::Start(e) if e.local_name().as_ref() == b"br" => {
                if let Some((par, _)) = abertos.last_mut() {
                    par.push('\n');
                }
            }
            Event::Text(t) if em_texto => {
                if let Some((par, _)) = abertos.last_mut() {
                    par.push_str(&texto_xml(&t));
                }
            }
            Event::End(e) if e.local_name().as_ref() == b"p" => {
                let Some((par, estilo)) = abertos.pop() else {
                    continue;
                };
                let texto = par.trim();
                if texto.is_empty() {
                    continue;
                }
                if estilo.as_deref().is_some_and(eh_titulo_docx) {
                    caps.push((texto.to_string(), String::new()));
                } else {
                    let destino = caps.last_mut().map_or(&mut pre, |(_, txt)| txt);
                    destino.push_str(texto);
                    destino.push('\n');
                }
            }
            _ => {}
        }
        buf.clear();
    }
    if caps.is_empty() {
        return montar(stem, "", vec![(stem.to_string(), pre)], false);
    }
    montar(stem, &pre, caps, false)
}

/// Texto de um nó XML com as entidades do HTML que aparecem em livros.
/// Entidade desconhecida (inclusive as declaradas no DTD) some: nunca é
/// expandida, e "&foo;" não é lido em voz alta.
fn texto_xml(t: &BytesText) -> String {
    t.unescape_with(|nome| {
        Some(match nome {
            "amp" => "&",
            "lt" => "<",
            "gt" => ">",
            "quot" => "\"",
            "apos" => "'",
            "nbsp" | "ensp" | "emsp" | "thinsp" => " ",
            "mdash" => "—",
            "ndash" => "–",
            "hellip" => "…",
            "laquo" => "«",
            "raquo" => "»",
            "ldquo" => "“",
            "rdquo" => "”",
            "lsquo" => "‘",
            "rsquo" => "’",
            "bdquo" => "„",
            "bull" => "•",
            "middot" => "·",
            "deg" => "°",
            "ordm" => "º",
            "ordf" => "ª",
            "copy" => "©",
            "sect" => "§",
            "para" => "¶",
            "euro" => "€",
            "aacute" => "á",
            "agrave" => "à",
            "acirc" => "â",
            "atilde" => "ã",
            "eacute" => "é",
            "ecirc" => "ê",
            "iacute" => "í",
            "oacute" => "ó",
            "ocirc" => "ô",
            "otilde" => "õ",
            "uacute" => "ú",
            "uuml" => "ü",
            "ccedil" => "ç",
            "Aacute" => "Á",
            "Agrave" => "À",
            "Acirc" => "Â",
            "Atilde" => "Ã",
            "Eacute" => "É",
            "Ecirc" => "Ê",
            "Iacute" => "Í",
            "Oacute" => "Ó",
            "Ocirc" => "Ô",
            "Otilde" => "Õ",
            "Uacute" => "Ú",
            "Ccedil" => "Ç",
            _ => "",
        })
    })
    .map_or_else(
        |_| String::from_utf8_lossy(t).into_owned(),
        |c| c.into_owned(),
    )
}

/// Um item do manifesto do OPF.
struct Item {
    id: String,
    href: String,
    props: String,
    media: String,
}

#[derive(Default)]
struct Opf {
    titulo: Option<String>,
    autor: Option<String>,
    manifest: Vec<Item>,
    spine: Vec<String>,
    toc: Option<String>,
}

fn abrir_epub(stem: &str, bytes: &[u8]) -> Result<Livro, String> {
    let mut zip = Zip::abrir(bytes)?;
    verificar_drm(&mut zip)?;
    let container = zip.ler_obrigatorio("META-INF/container.xml")?;
    let opf_caminho = raiz_opf(&container)?;
    let opf_bytes = zip.ler_obrigatorio(&opf_caminho)?;
    let pasta = opf_caminho
        .rfind('/')
        .map_or("", |i| &opf_caminho[..=i])
        .to_string();
    let opf = ler_opf(&opf_bytes)?;

    // Títulos da navegação (nav do EPUB 3 ou NCX do EPUB 2), por caminho do arquivo.
    let mut titulos: Vec<(String, String)> = Vec::new();
    if let Some(item) = opf
        .manifest
        .iter()
        .find(|i| i.props.split_whitespace().any(|p| p == "nav"))
    {
        if let Ok(caminho) = juntar(&pasta, &item.href) {
            if let Some(nav) = zip.ler(&caminho)? {
                titulos = ler_navegacao(&nav, &caminho, false);
            }
        }
    }
    if titulos.is_empty() {
        let ncx = opf
            .manifest
            .iter()
            .find(|i| i.media == "application/x-dtbncx+xml" || Some(&i.id) == opf.toc.as_ref());
        if let Some(item) = ncx {
            if let Ok(caminho) = juntar(&pasta, &item.href) {
                if let Some(ncx) = zip.ler(&caminho)? {
                    titulos = ler_navegacao(&ncx, &caminho, true);
                }
            }
        }
    }

    let mut caps: Vec<(String, String)> = Vec::new();
    let mut lidos = HashSet::new();
    for idref in &opf.spine {
        let Some(item) = opf.manifest.iter().find(|i| &i.id == idref) else {
            continue;
        };
        if item.props.split_whitespace().any(|p| p == "nav") {
            continue;
        }
        let caminho = juntar(&pasta, &item.href)?;
        if !lidos.insert(caminho.clone()) {
            continue; // o mesmo arquivo duas vezes no spine leria o texto duas vezes
        }
        let Some(xhtml) = zip.ler(&caminho)? else {
            continue;
        };
        let (h1, texto) = xhtml_texto(&xhtml);
        if limpar(&texto, false).is_empty() {
            continue; // capa, sumário ou créditos sem texto
        }
        let titulo = titulos
            .iter()
            .find(|(c, _)| c == &caminho)
            .map(|(_, t)| t.clone())
            .or(h1)
            .unwrap_or_else(|| format!("Capítulo {}", caps.len() + 1));
        caps.push((titulo, texto));
    }
    let titulo = opf.titulo.unwrap_or_else(|| stem.to_string());
    let mut livro = montar(&titulo, "", caps, false)?;
    livro.autor = opf.autor;
    Ok(livro)
}

/// Recusa EPUB com criptografia que não seja só fonte embutida.
fn verificar_drm(zip: &mut Zip) -> Result<(), String> {
    let Some(xml) = zip.ler("META-INF/encryption.xml")? else {
        return Ok(());
    };
    let mut reader = Reader::from_reader(xml.as_slice());
    let mut buf = Vec::new();
    loop {
        match reader
            .read_event_into(&mut buf)
            .map_err(|e| format!("encryption.xml inválido: {e}"))?
        {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"CipherReference" => {
                let uri = valor_atributo(&e, b"URI")
                    .unwrap_or_default()
                    .to_lowercase();
                if !EXTENSOES_FONTE.iter().any(|x| uri.ends_with(x)) {
                    return Err("EPUB com DRM: o livro está protegido e não pode ser aberto".into());
                }
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(())
}

fn raiz_opf(container: &[u8]) -> Result<String, String> {
    let mut reader = Reader::from_reader(container);
    let mut buf = Vec::new();
    loop {
        match reader
            .read_event_into(&mut buf)
            .map_err(|e| format!("container.xml inválido: {e}"))?
        {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) if e.local_name().as_ref() == b"rootfile" => {
                if let Some(p) = valor_atributo(&e, b"full-path") {
                    return Ok(p);
                }
            }
            _ => {}
        }
        buf.clear();
    }
    Err("EPUB sem arquivo de conteúdo (OPF)".into())
}

fn ler_opf(xml: &[u8]) -> Result<Opf, String> {
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut opf = Opf::default();
    let mut campo: Option<&'static str> = None;
    let mut texto = String::new();
    loop {
        let evento = reader
            .read_event_into(&mut buf)
            .map_err(|e| format!("OPF inválido: {e}"))?;
        match evento {
            Event::Eof => break,
            Event::Start(e) | Event::Empty(e) => match e.local_name().as_ref() {
                b"item" => opf.manifest.push(Item {
                    id: valor_atributo(&e, b"id").unwrap_or_default(),
                    href: valor_atributo(&e, b"href").unwrap_or_default(),
                    props: valor_atributo(&e, b"properties").unwrap_or_default(),
                    media: valor_atributo(&e, b"media-type").unwrap_or_default(),
                }),
                b"itemref" => {
                    if let Some(id) = valor_atributo(&e, b"idref") {
                        opf.spine.push(id);
                    }
                }
                b"spine" => opf.toc = valor_atributo(&e, b"toc"),
                b"title" if opf.titulo.is_none() => {
                    campo = Some("title");
                    texto.clear();
                }
                b"creator" if opf.autor.is_none() => {
                    campo = Some("creator");
                    texto.clear();
                }
                _ => {}
            },
            Event::Text(t) if campo.is_some() => texto.push_str(&texto_xml(&t)),
            Event::End(e) if matches!(e.local_name().as_ref(), b"title" | b"creator") => {
                let valor = texto.trim().to_string();
                let vazio = valor.is_empty();
                match campo {
                    Some("title") if !vazio => opf.titulo = Some(valor),
                    Some("creator") if !vazio => opf.autor = Some(valor),
                    _ => {}
                }
                campo = None;
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(opf)
}

/// Caminho dentro do ZIP a partir de `base` (pasta) e `href` (URL relativa:
/// sem fragmento, com "%20" decodificado e "." e ".." resolvidos). Recusa
/// caminho absoluto, com `\` ou `:`, ou que sobe acima da raiz do ZIP.
fn juntar(base: &str, href: &str) -> Result<String, String> {
    let recusa = || format!("caminho recusado no EPUB: {href}");
    let sem_fragmento = href.split(['#', '?']).next().unwrap_or("");
    let caminho = decodificar_url(sem_fragmento);
    if caminho.starts_with('/') || caminho.contains('\\') || caminho.contains(':') {
        return Err(recusa());
    }
    let mut partes: Vec<&str> = base.split('/').filter(|p| !p.is_empty()).collect();
    for p in caminho.split('/') {
        match p {
            "" | "." => {}
            ".." => {
                partes.pop().ok_or_else(recusa)?;
            }
            _ => partes.push(p),
        }
    }
    Ok(partes.join("/"))
}

/// "%20" -> " ". Sequência inválida fica como está.
fn decodificar_url(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = b
            .get(i + 1..i + 3)
            .and_then(|h| std::str::from_utf8(h).ok())
            .and_then(|h| u8::from_str_radix(h, 16).ok());
        match (b[i], hex) {
            (b'%', Some(v)) => {
                out.push(v);
                i += 3;
            }
            (c, _) => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Pares (caminho, título) da navegação. `ncx` = true para o formato NCX do EPUB 2.
fn ler_navegacao(xml: &[u8], caminho_nav: &str, ncx: bool) -> Vec<(String, String)> {
    let pasta = caminho_nav.rfind('/').map_or("", |i| &caminho_nav[..=i]);
    let mut reader = Reader::from_reader(xml);
    let mut buf = Vec::new();
    let mut pares = Vec::new();
    let mut atual: Option<(String, String)> = None;
    let mut rotulo = String::new();
    let mut em_rotulo = false;
    let mut ultimo_rotulo: Option<String> = None;
    while let Ok(evento) = reader.read_event_into(&mut buf) {
        match evento {
            Event::Eof => break,
            Event::Start(e) if !ncx && e.local_name().as_ref() == b"a" => {
                if let Some(href) = valor_atributo(&e, b"href") {
                    atual = Some((href, String::new()));
                }
            }
            Event::Start(e) if ncx && e.local_name().as_ref() == b"text" => {
                em_rotulo = true;
                rotulo.clear();
            }
            Event::Start(e) | Event::Empty(e) if ncx && e.local_name().as_ref() == b"content" => {
                if let (Some(src), Some(r)) = (valor_atributo(&e, b"src"), ultimo_rotulo.take()) {
                    if let Ok(c) = juntar(pasta, &src) {
                        pares.push((c, r));
                    }
                }
            }
            Event::Text(t) => {
                let s = texto_xml(&t);
                if let Some((_, texto)) = atual.as_mut() {
                    texto.push_str(&s);
                } else if em_rotulo {
                    rotulo.push_str(&s);
                }
            }
            Event::End(e) if !ncx && e.local_name().as_ref() == b"a" => {
                if let Some((href, texto)) = atual.take() {
                    let t = texto.split_whitespace().collect::<Vec<_>>().join(" ");
                    if let (false, Ok(c)) = (t.is_empty(), juntar(pasta, &href)) {
                        pares.push((c, t));
                    }
                }
            }
            Event::End(e) if ncx && e.local_name().as_ref() == b"text" => {
                em_rotulo = false;
                let t = rotulo.split_whitespace().collect::<Vec<_>>().join(" ");
                ultimo_rotulo = (!t.is_empty()).then_some(t);
            }
            _ => {}
        }
        buf.clear();
    }
    pares
}

/// Título (primeiro h1) e texto de um XHTML. Pula head, script, style, aside e notas.
/// Entidades externas e do DTD não são expandidas. Tolera HTML mal fechado
/// (`<br>`): se o XML quebra no meio, fica o texto lido até ali.
fn xhtml_texto(xml: &[u8]) -> (Option<String>, String) {
    let mut reader = Reader::from_reader(xml);
    reader.config_mut().check_end_names = false;
    let mut buf = Vec::new();
    // Elemento pulado (nome e profundidade), contado pelo nome: um `<br>`
    // sem fechamento dentro dele não desalinha a contagem.
    let mut pulando: Option<(Vec<u8>, usize)> = None;
    let mut h1: Option<String> = None;
    let mut em_h1 = false;
    let mut buf_h1 = String::new();
    let mut texto = String::new();
    while let Ok(evento) = reader.read_event_into(&mut buf) {
        match evento {
            Event::Eof => break,
            Event::Start(e) => {
                let nome = e.local_name().as_ref().to_vec();
                match pulando.as_mut() {
                    Some((n, prof)) if *n == nome => *prof += 1,
                    Some(_) => {}
                    None if eh_pulado(&nome, &e) => pulando = Some((nome, 1)),
                    None => {
                        if eh_bloco(&nome) {
                            texto.push('\n');
                        }
                        if nome == b"h1" && h1.is_none() {
                            em_h1 = true;
                            buf_h1.clear();
                        }
                    }
                }
            }
            Event::Empty(e) if pulando.is_none() => {
                if eh_bloco(e.local_name().as_ref()) {
                    texto.push('\n');
                }
            }
            Event::End(e) => {
                let nome = e.local_name().as_ref().to_vec();
                if let Some((n, prof)) = pulando.as_mut() {
                    if *n == nome {
                        *prof -= 1;
                        if *prof == 0 {
                            pulando = None;
                        }
                    }
                    buf.clear();
                    continue;
                }
                if eh_bloco(&nome) {
                    texto.push('\n');
                }
                if nome == b"h1" && em_h1 {
                    em_h1 = false;
                    let t = buf_h1.split_whitespace().collect::<Vec<_>>().join(" ");
                    h1 = (!t.is_empty()).then_some(t);
                }
            }
            Event::Text(t) if pulando.is_none() => {
                // Quebra de linha no código-fonte é espaço, não fim de parágrafo.
                let s: String = texto_xml(&t)
                    .chars()
                    .map(|c| if c.is_whitespace() { ' ' } else { c })
                    .collect();
                texto.push_str(&s);
                if em_h1 {
                    buf_h1.push_str(&s);
                }
            }
            Event::CData(t) if pulando.is_none() => {
                texto.push_str(&String::from_utf8_lossy(&t));
            }
            _ => {}
        }
        buf.clear();
    }
    (h1, texto)
}

fn eh_pulado(nome: &[u8], e: &BytesStart) -> bool {
    if matches!(nome, b"head" | b"script" | b"style" | b"aside") {
        return true;
    }
    valor_atributo(e, b"type").is_some_and(|t| {
        ["footnote", "endnote", "noteref", "rearnote"]
            .iter()
            .any(|n| t.contains(n))
    })
}

fn eh_bloco(nome: &[u8]) -> bool {
    matches!(
        nome,
        b"p" | b"div"
            | b"li"
            | b"tr"
            | b"section"
            | b"blockquote"
            | b"br"
            | b"figcaption"
            | b"h1"
            | b"h2"
            | b"h3"
            | b"h4"
            | b"h5"
            | b"h6"
    )
}

#[cfg(test)]
mod testes {
    use super::*;
    use std::io::Write;

    /// ZIP montado em memória, com entradas (caminho, bytes) na ordem dada.
    fn zip_de(arquivos: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opcoes = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (nome, bytes) in arquivos {
            w.start_file(*nome, opcoes).expect("entrada");
            w.write_all(bytes).expect("escrita");
        }
        w.finish().expect("zip").into_inner()
    }

    const CONTAINER: &str = r#"<?xml version="1.0"?><container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;

    fn opf(titulo: &str, spine: &str, extra_manifest: &str, toc: &str) -> String {
        format!(
            r#"<package><metadata xmlns:dc="x"><dc:title>{titulo}</dc:title><dc:creator>Autora</dc:creator></metadata>
            <manifest><item id="nav" href="nav.xhtml" properties="nav" media-type="application/xhtml+xml"/>
            <item id="capa" href="capa.xhtml" media-type="application/xhtml+xml"/>
            <item id="c1" href="c1.xhtml" media-type="application/xhtml+xml"/>
            <item id="c2" href="c2.xhtml" media-type="application/xhtml+xml"/>{extra_manifest}</manifest>
            <spine{toc}>{spine}</spine></package>"#
        )
    }

    const NAV: &str = r#"<html><body><nav><ol><li><a href="c1.xhtml">Primeiro</a></li><li><a href="c2.xhtml">Segundo</a></li></ol></nav></body></html>"#;
    const CAPA: &str = r#"<html><body><img src="capa.jpg"/></body></html>"#;
    const C1: &str = r#"<html><head><title>cabeça</title></head><body><h1>Cap h1</h1><p>Olá mundo.</p></body></html>"#;
    const C2: &str = r#"<html><body><p>Segundo texto.</p></body></html>"#;
    const SPINE: &str = r#"<itemref idref="capa"/><itemref idref="c1"/><itemref idref="c2"/>"#;

    fn epub_padrao() -> Vec<u8> {
        let pacote = opf("Livro Teste", SPINE, "", "");
        zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", pacote.as_bytes()),
            ("OEBPS/nav.xhtml", NAV.as_bytes()),
            ("OEBPS/capa.xhtml", CAPA.as_bytes()),
            ("OEBPS/c1.xhtml", C1.as_bytes()),
            ("OEBPS/c2.xhtml", C2.as_bytes()),
        ])
    }

    fn texto_de(livro: &Livro, i: usize) -> &str {
        &livro.capitulos[i].texto
    }

    #[test]
    fn txt_capitulos_por_cabecalho() {
        let l = abrir(
            "livro.txt",
            "Capítulo 1\nTexto um.\nCapítulo 2\nTexto dois.".as_bytes(),
        )
        .unwrap();
        assert_eq!(l.capitulos.len(), 2);
        assert_eq!(l.capitulos[0].titulo, "Capítulo 1");
        assert_eq!(texto_de(&l, 0), "Texto um.");
        assert_eq!(l.capitulos[1].titulo, "Capítulo 2");
        assert_eq!(texto_de(&l, 1), "Texto dois.");
    }

    #[test]
    fn txt_sem_cabecalho_vira_um_capitulo_com_nome_do_arquivo() {
        let l = abrir("meu-livro.txt", b"So texto.").unwrap();
        assert_eq!(l.titulo, "meu-livro");
        assert_eq!(l.capitulos[0].titulo, "meu-livro");
        assert_eq!(texto_de(&l, 0), "So texto.");
    }

    #[test]
    fn txt_texto_antes_do_primeiro_capitulo_vira_inicio() {
        let l = abrir("a.txt", "Prólogo solto.\nCapítulo I\nCorpo.".as_bytes()).unwrap();
        assert_eq!(l.capitulos[0].titulo, "Início");
        assert_eq!(l.capitulos[1].titulo, "Capítulo I");
    }

    #[test]
    fn txt_windows_1252_e_lido() {
        // "Café" e aspas tipográficas em Windows-1252 (não é UTF-8 válido).
        let bytes = [0x43, 0x61, 0x66, 0xe9, b' ', 0x93, b'o', b'i', 0x94];
        let l = abrir("a.txt", &bytes).unwrap();
        assert_eq!(texto_de(&l, 0), "Café “oi”");
    }

    #[test]
    fn txt_utf8_com_bom_perde_o_bom() {
        let mut bytes = vec![0xef, 0xbb, 0xbf];
        bytes.extend_from_slice("Olá.".as_bytes());
        let l = abrir("a.txt", &bytes).unwrap();
        assert_eq!(texto_de(&l, 0), "Olá.");
    }

    #[test]
    fn txt_une_palavra_hifenizada_e_tira_numero_de_pagina() {
        let l = abrir("a.txt", "pala-\nvra longa\n12\nMais".as_bytes()).unwrap();
        assert_eq!(texto_de(&l, 0), "palavra longa\nMais");
    }

    #[test]
    fn txt_vazio_e_erro() {
        assert!(abrir("a.txt", b"  \n ").is_err());
    }

    #[test]
    fn md_capitulos_por_titulo() {
        let l = abrir("a.md", b"# Um\nTexto\n## Dois\nMais").unwrap();
        assert_eq!(l.capitulos[0].titulo, "Um");
        assert_eq!(l.capitulos[1].titulo, "Dois");
        assert_eq!(texto_de(&l, 1), "Mais");
    }

    #[test]
    fn formato_desconhecido_e_erro() {
        assert!(abrir("a.pdf", b"x").is_err());
    }

    #[test]
    fn epub_usa_ordem_do_spine_e_titulo_da_navegacao() {
        let l = abrir("livro.epub", &epub_padrao()).unwrap();
        assert_eq!(l.titulo, "Livro Teste");
        assert_eq!(l.autor.as_deref(), Some("Autora"));
        let titulos: Vec<&str> = l.capitulos.iter().map(|c| c.titulo.as_str()).collect();
        assert_eq!(titulos, ["Primeiro", "Segundo"]);
    }

    #[test]
    fn epub_pula_capa_sem_texto_e_remove_head() {
        let l = abrir("livro.epub", &epub_padrao()).unwrap();
        assert_eq!(l.capitulos.len(), 2);
        assert!(!texto_de(&l, 0).contains("cabeça"));
        assert!(texto_de(&l, 0).contains("Olá mundo."));
    }

    #[test]
    fn epub_sem_navegacao_usa_h1() {
        let pacote = opf("T", SPINE, "", "");
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", pacote.as_bytes()),
            ("OEBPS/c1.xhtml", C1.as_bytes()),
        ]);
        let l = abrir("t.epub", &bytes).unwrap();
        assert_eq!(l.capitulos[0].titulo, "Cap h1");
    }

    #[test]
    fn epub_ncx_do_epub2() {
        let pacote = opf(
            "T",
            SPINE,
            r#"<item id="ncx" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#,
            r#" toc="ncx""#,
        );
        let ncx = r#"<ncx><navMap><navPoint><navLabel><text>Um</text></navLabel><content src="c1.xhtml"/></navPoint></navMap></ncx>"#;
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", pacote.as_bytes()),
            ("OEBPS/toc.ncx", ncx.as_bytes()),
            ("OEBPS/c1.xhtml", C1.as_bytes()),
        ]);
        let l = abrir("t.epub", &bytes).unwrap();
        assert_eq!(l.capitulos[0].titulo, "Um");
    }

    #[test]
    fn epub_tira_notas_script_e_style() {
        let c1 = r#"<html><body><script>alert(1)</script><style>p{}</style><p>Texto<a epub:type="noteref">[1]</a></p><aside epub:type="footnote">Nota secreta</aside><p>Fim.</p></body></html>"#;
        let pacote = opf("T", r#"<itemref idref="c1"/>"#, "", "");
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", pacote.as_bytes()),
            ("OEBPS/c1.xhtml", c1.as_bytes()),
        ]);
        let l = abrir("t.epub", &bytes).unwrap();
        let t = texto_de(&l, 0);
        assert!(t.contains("Texto") && t.contains("Fim."));
        assert!(!t.contains("alert") && !t.contains("p{}") && !t.contains("Nota secreta"));
    }

    #[test]
    fn epub_entidade_externa_nao_e_expandida() {
        let c1 = r#"<!DOCTYPE html [<!ENTITY x SYSTEM "file:///etc/passwd">]><html><body><p>&x;</p><p>ok</p></body></html>"#;
        let pacote = opf("T", r#"<itemref idref="c1"/>"#, "", "");
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", pacote.as_bytes()),
            ("OEBPS/c1.xhtml", c1.as_bytes()),
        ]);
        let l = abrir("t.epub", &bytes).unwrap();
        assert!(!texto_de(&l, 0).contains("root:"));
        assert!(texto_de(&l, 0).contains("ok"));
    }

    #[test]
    fn epub_drm_e_erro_claro() {
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", opf("T", SPINE, "", "").as_bytes()),
            ("META-INF/encryption.xml", br#"<encryption><EncryptedData><CipherData><CipherReference URI="OEBPS/c1.xhtml"/></CipherData></EncryptedData></encryption>"#),
        ]);
        let erro = abrir("t.epub", &bytes).unwrap_err();
        assert!(erro.contains("DRM"), "{erro}");
    }

    #[test]
    fn epub_so_fonte_nao_e_drm() {
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", opf("T", r#"<itemref idref="c1"/>"#, "", "").as_bytes()),
            ("META-INF/encryption.xml", br#"<encryption><EncryptedData><CipherData><CipherReference URI="OEBPS/fonts/a.otf"/></CipherData></EncryptedData></encryption>"#),
            ("OEBPS/c1.xhtml", C1.as_bytes()),
        ]);
        assert!(abrir("t.epub", &bytes).is_ok());
    }

    #[test]
    fn epub_caminho_com_ponto_ponto_e_recusado() {
        let pacote = opf(
            "T",
            r#"<itemref idref="c1"/>"#,
            r#"<item id="x" href="../../segredo.xhtml"/>"#,
            "",
        );
        let pacote = pacote.replace(
            r#"<item id="c1" href="c1.xhtml""#,
            r#"<item id="c1" href="../../segredo.xhtml""#,
        );
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER.as_bytes()),
            ("OEBPS/content.opf", pacote.as_bytes()),
        ]);
        let erro = abrir("t.epub", &bytes).unwrap_err();
        assert!(erro.contains("recusado"), "{erro}");
    }

    #[test]
    fn epub_sem_opf_e_erro() {
        let bytes = zip_de(&[("META-INF/container.xml", b"<container/>")]);
        assert!(abrir("t.epub", &bytes).is_err());
    }

    #[test]
    fn zip_recusa_mais_de_5000_entradas() {
        let nomes: Vec<String> = (0..5_001).map(|i| format!("f{i}")).collect();
        let arquivos: Vec<(&str, &[u8])> = nomes.iter().map(|n| (n.as_str(), &b"x"[..])).collect();
        let bytes = zip_de(&arquivos);
        assert!(abrir("t.epub", &bytes).is_err());
    }

    #[test]
    fn zip_recusa_arquivo_acima_de_50_mb() {
        let grande = vec![0u8; (LIMITE_ARQUIVO + 1) as usize];
        let bytes = zip_de(&[("word/document.xml", &grande)]);
        let mut z = Zip::abrir(&bytes).unwrap();
        assert!(z.ler("word/document.xml").is_err());
    }

    #[test]
    fn zip_le_arquivo_no_limite() {
        let ok = vec![b'a'; 1024];
        let bytes = zip_de(&[("a.txt", &ok)]);
        let mut z = Zip::abrir(&bytes).unwrap();
        assert_eq!(z.ler("a.txt").unwrap().unwrap().len(), 1024);
        assert!(z.ler("nao-existe").unwrap().is_none());
    }

    #[test]
    fn zip_recusa_caminho_com_ponto_ponto() {
        let bytes = zip_de(&[("a.txt", b"x")]);
        let mut z = Zip::abrir(&bytes).unwrap();
        assert!(z.ler("../a.txt").is_err());
        assert!(z.ler("/a.txt").is_err());
    }

    #[test]
    fn docx_titulos_por_estilo() {
        let doc = r#"<w:document xmlns:w="x"><w:body>
            <w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Primeiro</w:t></w:r></w:p>
            <w:p><w:r><w:t>Corpo</w:t></w:r></w:p>
            <w:p><w:pPr><w:pStyle w:val="Ttulo2"/></w:pPr><w:r><w:t>Segundo</w:t></w:r></w:p>
            <w:p><w:r><w:t>Mais</w:t></w:r></w:p>
            </w:body></w:document>"#;
        let bytes = zip_de(&[("word/document.xml", doc.as_bytes())]);
        let l = abrir("t.docx", &bytes).unwrap();
        assert_eq!(l.capitulos.len(), 2);
        assert_eq!(l.capitulos[0].titulo, "Primeiro");
        assert_eq!(texto_de(&l, 0), "Corpo");
        assert_eq!(l.capitulos[1].titulo, "Segundo");
        assert_eq!(texto_de(&l, 1), "Mais");
    }

    #[test]
    fn docx_sem_documento_e_erro() {
        let bytes = zip_de(&[("outro.xml", b"<a/>")]);
        assert!(abrir("t.docx", &bytes).is_err());
    }

    #[test]
    fn zip_invalido_e_erro_sem_panico() {
        assert!(abrir("t.epub", b"nao sou zip").is_err());
        assert!(abrir("t.docx", b"").is_err());
    }

    #[test]
    fn extensao_em_maiusculas_funciona() {
        assert!(abrir("LIVRO.TXT", b"Texto.").is_ok());
    }
}

/// Casos adversariais da auditoria: arquivos hostis montados em memória.
#[cfg(test)]
mod auditoria {
    use super::*;
    use std::io::Write;

    fn zip_de(arquivos: &[(&str, &[u8])]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opcoes = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (nome, bytes) in arquivos {
            w.start_file(*nome, opcoes).expect("entrada");
            w.write_all(bytes).expect("escrita");
        }
        w.finish().expect("zip").into_inner()
    }

    const CONTAINER: &[u8] = br#"<container><rootfiles><rootfile full-path="OEBPS/content.opf"/></rootfiles></container>"#;

    /// EPUB com um capítulo por XHTML dado, OPF em `OEBPS/content.opf`.
    fn epub(caps: &[&str]) -> Vec<u8> {
        let mut manifest = String::new();
        let mut spine = String::new();
        let nomes: Vec<String> = (0..caps.len())
            .map(|i| format!("OEBPS/c{i}.xhtml"))
            .collect();
        for i in 0..caps.len() {
            manifest.push_str(&format!(r#"<item id="c{i}" href="c{i}.xhtml"/>"#));
            spine.push_str(&format!(r#"<itemref idref="c{i}"/>"#));
        }
        let opf =
            format!("<package><manifest>{manifest}</manifest><spine>{spine}</spine></package>");
        let mut arquivos: Vec<(&str, &[u8])> = vec![
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf.as_bytes()),
        ];
        for (n, c) in nomes.iter().zip(caps) {
            arquivos.push((n.as_str(), c.as_bytes()));
        }
        zip_de(&arquivos)
    }

    fn texto(l: &Livro) -> String {
        l.capitulos
            .iter()
            .map(|c| c.texto.as_str())
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn xorshift(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    #[test]
    fn zip_bomb_com_tamanho_declarado_falso() {
        let grande = vec![0u8; (LIMITE_ARQUIVO + 1024) as usize];
        let mut bytes = zip_de(&[("a.xhtml", &grande)]);
        // Mente o tamanho descompactado (local e diretório central) para 10 bytes.
        bytes[22..26].copy_from_slice(&10u32.to_le_bytes());
        let cd = bytes
            .windows(4)
            .rposition(|w| w == [0x50, 0x4b, 0x01, 0x02])
            .unwrap();
        bytes[cd + 24..cd + 28].copy_from_slice(&10u32.to_le_bytes());
        let mut z = Zip::abrir(&bytes).unwrap();
        assert!(z.ler("a.xhtml").is_err());
    }

    #[test]
    fn epub_com_milhares_de_capitulos_preserva_todas_as_palavras() {
        let mut s = 7u64;
        let mut esperado = Vec::new();
        let caps: Vec<String> = (0..4_000)
            .map(|i| {
                let palavra = format!("palavra{i}x{}", xorshift(&mut s) % 997);
                esperado.push(palavra.clone());
                format!("<html><body><p>{palavra} &amp; fim.</p></body></html>")
            })
            .collect();
        let refs: Vec<&str> = caps.iter().map(String::as_str).collect();
        let l = abrir("grande.epub", &epub(&refs)).unwrap();
        assert_eq!(l.capitulos.len(), 4_000);
        for (c, p) in l.capitulos.iter().zip(&esperado) {
            assert_eq!(c.texto, format!("{p} & fim."));
        }
    }

    #[test]
    fn zip_com_exatamente_5000_entradas_abre() {
        let nomes: Vec<String> = (0..4_997).map(|i| format!("lixo/{i}")).collect();
        let opf = r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
        let mut arquivos: Vec<(&str, &[u8])> =
            nomes.iter().map(|n| (n.as_str(), &b""[..])).collect();
        arquivos.push(("META-INF/container.xml", CONTAINER));
        arquivos.push(("OEBPS/content.opf", opf.as_bytes()));
        arquivos.push(("OEBPS/a.xhtml", b"<p>oi</p>"));
        assert_eq!(arquivos.len(), LIMITE_ENTRADAS);
        assert_eq!(texto(&abrir("x.epub", &zip_de(&arquivos)).unwrap()), "oi");
    }

    #[test]
    fn caminho_relativo_legitimo_com_ponto_ponto_funciona() {
        let container = br#"<container><rootfiles><rootfile full-path="OEBPS/opf/content.opf"/></rootfiles></container>"#;
        let opf = r#"<package><manifest><item id="a" href="../Text/cap%201.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
        let bytes = zip_de(&[
            ("META-INF/container.xml", container),
            ("OEBPS/opf/content.opf", opf.as_bytes()),
            ("OEBPS/Text/cap 1.xhtml", b"<p>dentro</p>"),
        ]);
        assert_eq!(texto(&abrir("x.epub", &bytes).unwrap()), "dentro");
    }

    #[test]
    fn caminho_que_sai_da_raiz_e_recusado() {
        let opf = r#"<package><manifest><item id="a" href="../../../etc/passwd"/></manifest><spine><itemref idref="a"/></spine></package>"#;
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf.as_bytes()),
        ]);
        assert!(abrir("x.epub", &bytes).is_err());
        assert!(juntar("OEBPS/", "/etc/passwd").is_err());
        assert!(juntar("OEBPS/", "C:/x").is_err());
        assert!(juntar("OEBPS/", "..\\..\\x").is_err());
        assert!(juntar("OEBPS/", "%2e%2e/%2e%2e/x").is_err());
    }

    #[test]
    fn entidades_html_viram_texto_e_desconhecidas_somem() {
        let c = "<html><body><p>Olá&nbsp;mundo&mdash;caf&eacute; &#233; &#x2014; &foo; fim&hellip;</p></body></html>";
        let t = texto(&abrir("x.epub", &epub(&[c])).unwrap());
        assert_eq!(t, "Olá mundo—café é — fim…");
    }

    #[test]
    fn entidade_recursiva_nao_expande() {
        let c = r#"<?xml version="1.0"?><!DOCTYPE l [<!ENTITY a "lol"><!ENTITY b "&a;&a;&a;&a;&a;&a;&a;&a;&a;&a;"><!ENTITY c "&b;&b;&b;&b;&b;&b;&b;&b;&b;&b;">]><html><body><p>&c;ok</p></body></html>"#;
        let t = texto(&abrir("x.epub", &epub(&[c])).unwrap());
        assert_eq!(t, "ok");
    }

    #[test]
    fn xhtml_mal_formado_nao_perde_o_livro() {
        let c = "<html><body><p>antes<br>depois</p><aside><br>nota</aside><p>fim</p></body></html>";
        let t = texto(&abrir("x.epub", &epub(&[c])).unwrap());
        assert!(
            t.contains("antes") && t.contains("depois") && t.contains("fim"),
            "{t:?}"
        );
        assert!(!t.contains("nota"), "{t:?}");
    }

    #[test]
    fn xhtml_quebra_de_linha_do_codigo_nao_quebra_frase() {
        let c = "<html><body><p>Era uma\n      vez</p><h2>1</h2><p>2024</p></body></html>";
        let t = texto(&abrir("x.epub", &epub(&[c])).unwrap());
        assert_eq!(t, "Era uma vez\n\n1\n\n2024");
    }

    #[test]
    fn spine_repetido_nao_duplica_texto() {
        let opf = r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="a"/></spine></package>"#;
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER),
            ("OEBPS/content.opf", opf.as_bytes()),
            ("OEBPS/a.xhtml", b"<p>uma vez</p>"),
        ]);
        assert_eq!(abrir("x.epub", &bytes).unwrap().capitulos.len(), 1);
    }

    #[test]
    fn drm_misturado_com_fonte_e_recusado() {
        let enc = br#"<encryption><EncryptedData><CipherData><CipherReference URI="OEBPS/f.otf"/></CipherData></EncryptedData><EncryptedData><CipherData><CipherReference URI="OEBPS/c0.xhtml"/></CipherData></EncryptedData></encryption>"#;
        let bytes = zip_de(&[
            ("META-INF/container.xml", CONTAINER),
            ("META-INF/encryption.xml", enc),
        ]);
        assert!(abrir("x.epub", &bytes).unwrap_err().contains("DRM"));
        let quebrado = zip_de(&[("META-INF/encryption.xml", b"<encryption><a></b>")]);
        assert!(abrir("x.epub", &quebrado).is_err());
    }

    #[test]
    fn docx_mal_formado_e_erro_sem_panico() {
        for doc in [
            &b"<w:document><w:body><w:p><w:r><w:t>oi"[..],
            b"<w:document><w:p></w:r></w:document>",
            b"\xff\xfe\x00<",
            b"",
        ] {
            let _ = abrir("x.docx", &zip_de(&[("word/document.xml", doc)]));
        }
        let ruim = zip_de(&[("word/document.xml", b"<a></b>")]);
        assert!(abrir("x.docx", &ruim).is_err());
    }

    #[test]
    fn docx_caixa_de_texto_nao_perde_nem_duplica() {
        let doc = r#"<w:document xmlns:w="x" xmlns:mc="m"><w:body><w:p><w:r><w:t>antes </w:t></w:r><w:r><mc:AlternateContent><mc:Choice><w:txbxContent><w:p><w:r><w:t>caixa</w:t></w:r></w:p></w:txbxContent></mc:Choice><mc:Fallback><w:txbxContent><w:p><w:r><w:t>caixa</w:t></w:r></w:p></w:txbxContent></mc:Fallback></mc:AlternateContent></w:r><w:r><w:t>depois</w:t></w:r></w:p></w:body></w:document>"#;
        let bytes = zip_de(&[("word/document.xml", doc.as_bytes())]);
        let t = texto(&abrir("x.docx", &bytes).unwrap());
        assert_eq!(t.matches("caixa").count(), 1, "{t:?}");
        assert!(t.contains("antes depois"), "{t:?}");
    }

    #[test]
    fn txt_utf16_e_utf8_com_byte_ruim() {
        let mut u16le = vec![0xff, 0xfe];
        for u in "Olá, ação.".encode_utf16() {
            u16le.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(texto(&abrir("a.txt", &u16le).unwrap()), "Olá, ação.");
        let mut u16be = vec![0xfe, 0xff];
        for u in "Olá".encode_utf16() {
            u16be.extend_from_slice(&u.to_be_bytes());
        }
        assert_eq!(texto(&abrir("a.txt", &u16be).unwrap()), "Olá");
        let mut ruim = "Ação e coração ".as_bytes().to_vec();
        ruim.push(0xff);
        assert!(texto(&abrir("a.txt", &ruim).unwrap()).starts_with("Ação e coração"));
    }

    #[test]
    fn md_sem_marcacao_lida_em_voz_alta() {
        let l = abrir(
            "a.md",
            b"#hashtag solta\n# Titulo\n**forte** e _leve_ com [link](http://x.y) e `codigo`\n![img](a.png)\n> citado\n- item",
        )
        .unwrap();
        assert_eq!(l.capitulos[0].texto, "#hashtag solta");
        assert_eq!(l.capitulos[1].titulo, "Titulo");
        assert_eq!(
            l.capitulos[1].texto,
            "forte e leve com link e codigo\n\ncitado\nitem"
        );
    }

    #[test]
    fn bytes_embaralhados_nunca_entram_em_panico() {
        let base = epub(&["<html><body><h1>T</h1><p>Texto &amp; mais.</p></body></html>"]);
        let doc = zip_de(&[(
            "word/document.xml",
            &br#"<w:document><w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>T</w:t></w:r></w:p></w:body></w:document>"#[..],
        )]);
        let mut s = 0x2545_f491_4f6c_dd1du64;
        for i in 0..3_000u64 {
            let mut b = if i % 2 == 0 {
                base.clone()
            } else {
                doc.clone()
            };
            for _ in 0..1 + (i % 4) {
                let r = xorshift(&mut s);
                let pos = (r % b.len() as u64) as usize;
                b[pos] = (r >> 32) as u8;
            }
            let _ = abrir(if i % 2 == 0 { "x.epub" } else { "x.docx" }, &b);
            let _ = abrir("x.txt", &b);
            let _ = abrir("x.md", &b);
        }
    }

    #[test]
    fn txt_preserva_todas_as_palavras() {
        let mut s = 99u64;
        for _ in 0..500 {
            let mut palavras = Vec::new();
            let mut t = String::new();
            for _ in 0..30 {
                let r = xorshift(&mut s);
                let p = format!("pal{}", r % 1000);
                t.push_str(&p);
                t.push_str(["  ", "\n", "\r\n", "\t", " \n\n "][(r >> 40) as usize % 5]);
                palavras.push(p);
            }
            let l = abrir("a.txt", t.as_bytes()).unwrap();
            let obtido: Vec<String> = texto(&l).split_whitespace().map(String::from).collect();
            assert_eq!(obtido, palavras);
        }
    }
}
