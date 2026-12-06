//! Os pedidos diretos da Lia em inglês (`agente::intencao_direta` com `Lingua::En`): mesmas
//! ferramentas e mesmos argumentos do português, só as palavras mudam. Só vale com o idioma
//! "inglês" escolhido; no português nada daqui roda.
use crate::agente::{
    chave, formatar_duracao, sem_pontuacao, Chamada, Palavras, MAX_SEGUNDOS, NOME_ATIVO,
};
use crate::Lingua;

const ARTIGOS: [&str; 7] = ["the", "a", "an", "my", "some", "this", "that"];

// ---------------------------------------------------------------- tempo

fn numero(p: &str) -> Option<u64> {
    if let Ok(n) = p.parse::<u64>() {
        return Some(n);
    }
    Some(match p {
        "a" | "an" | "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "fifteen" => 15,
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        _ => return None,
    })
}

fn unidade(p: &str) -> Option<u64> {
    Some(match p {
        "second" | "seconds" | "sec" | "secs" => 1,
        "minute" | "minutes" | "min" | "mins" => 60,
        "hour" | "hours" | "hr" | "hrs" | "h" => 3600,
        _ => return None,
    })
}

/// "10 minutes", "half an hour", "an hour and a half", "twenty five minutes", "1 hour and 30
/// minutes". Tudo ou nada: sobra de texto é `None`. Entre 1 segundo e 24 horas.
pub(crate) fn duracao_segundos(texto: &str) -> Option<u64> {
    let k = chave(&texto.replace('’', "'"));
    let palavras: Vec<&str> = k.split(' ').collect();
    let mut total = 0u64;
    let mut soma: Option<u64> = None;
    let mut visto = false;
    let mut ultima_unidade = 0u64;
    let mut i = 0;
    while i < palavras.len() {
        let p = palavras[i];
        i += 1;
        if matches!(p, "and" | "in" | "from" | "now" | "for" | "after" | "about") {
            continue;
        }
        // "a half hour", "and a half": o "a" só acompanha o "half".
        if matches!(p, "a" | "an") && palavras.get(i) == Some(&"half") {
            continue;
        }
        if p == "half" {
            if matches!(palavras.get(i), Some(&("a" | "an"))) {
                i += 1;
            }
            let meia = match palavras.get(i).and_then(|u| unidade(u)) {
                Some(u) if soma.is_none() => {
                    i += 1;
                    u
                }
                _ if soma.is_none() && ultima_unidade > 0 => ultima_unidade,
                _ => return None,
            };
            total += meia / 2;
            visto = true;
            continue;
        }
        if let Some(n) = numero(p) {
            soma = Some(soma.unwrap_or(0) + n);
        } else {
            let u = unidade(p)?;
            total = total.checked_add(soma.take().unwrap_or(1).checked_mul(u)?)?;
            ultima_unidade = u;
            visto = true;
        }
    }
    if soma.is_some() || !visto || total == 0 || total > MAX_SEGUNDOS {
        return None;
    }
    Some(total)
}

// ---------------------------------------------------------------- pedidos diretos

/// Fala inteira que é um pedido direto a uma ferramenta ("open Spotify", "pause the music",
/// "remind me in ten minutes to drink water"). Fala que só parece é `None`.
pub(crate) fn intencao_direta(fala: &str) -> Option<Chamada> {
    let fala = fala.replace('’', "'");
    let originais: Vec<&str> = sem_pontuacao(&fala).split_whitespace().collect();
    let k: Vec<String> = originais.iter().map(|p| chave(sem_pontuacao(p))).collect();
    let ks: Vec<&str> = k.iter().map(String::as_str).collect();
    let junto = ks.join(" ");
    let resto_de = |n: usize| -> Vec<&str> {
        let mut i = n;
        while ks.get(i).is_some_and(|p| ARTIGOS.contains(p)) {
            i += 1;
        }
        originais[i.min(originais.len())..].to_vec()
    };
    let primeira = *ks.first()?;
    // "start over" e "start a new conversation" são da conversa.
    if crate::conversa::pede_nova_conversa(&fala, Lingua::En).is_some() {
        return None;
    }

    let midia = match junto.as_str() {
        "pause" | "pause the music" | "pause music" | "pause the video" | "pause playback"
        | "play" | "play the music" | "play music" | "resume" | "resume the music"
        | "resume playback" | "continue the music" | "play pause" => Some("tocar_pausar"),
        "next" | "next track" | "next song" | "skip" | "skip this song" | "skip the song"
        | "skip song" | "skip track" | "skip this track" => Some("proxima"),
        "previous" | "previous track" | "previous song" | "go back a song" | "last song" => {
            Some("anterior")
        }
        _ => None,
    };
    if let Some(a) = midia {
        return Some(Chamada::nova("midia", &[("acao", a)]));
    }
    let volume = match junto.as_str() {
        "volume up"
        | "turn the volume up"
        | "turn up the volume"
        | "raise the volume"
        | "increase the volume"
        | "louder"
        | "more volume" => Some("sobe"),
        "volume down"
        | "turn the volume down"
        | "turn down the volume"
        | "lower the volume"
        | "decrease the volume"
        | "quieter"
        | "less volume" => Some("desce"),
        "mute" | "mute the sound" | "mute the volume" | "silence" => Some("mudo"),
        _ => None,
    };
    if let Some(a) = volume {
        return Some(Chamada::nova("volume", &[("acao", a)]));
    }
    if let Some(c) = resumo_do_dia_direto(&ks).or_else(|| janela_direta(&originais, &ks)) {
        return Some(c);
    }
    if matches!(
        junto.as_str(),
        "what's on this window"
            | "what's on the screen"
            | "what's on my screen"
            | "what's on this screen"
            | "what is on the screen"
            | "what is on my screen"
            | "what is on this window"
            | "read the screen"
    ) {
        return Some(Chamada::nova("ler_tela", &[("pedido", "descrever")]));
    }
    if matches!(
        junto.as_str(),
        "summarize this page"
            | "summarize this window"
            | "summarize the page"
            | "summarize the window"
    ) {
        return Some(Chamada::nova("ler_tela", &[("pedido", "resumir")]));
    }
    if matches!(
        junto.as_str(),
        "explain this error" | "explain the error" | "what does this error mean"
    ) {
        return Some(Chamada::nova("ler_tela", &[("pedido", "explicar_erro")]));
    }
    if crate::agente::arquivo_direto(&ks, Lingua::En) {
        return Some(Chamada::nova(
            "ler_arquivo",
            &[("pergunta", &originais.join(" "))],
        ));
    }
    if junto.starts_with("what do you remember") || junto.starts_with("what do you know about me") {
        return Some(Chamada::nova("listar_memoria", &[]));
    }

    // "read this thing you found" é a resposta da Lia, não a seleção.
    if ler_selecao_direta(&ks) && !ks.iter().any(|w| PALAVRAS.dito.contains(w)) {
        return Some(Chamada::nova("ler_selecao", &[]));
    }

    match primeira {
        "close" | "quit" | "exit" => fechar_direto(&originais, &ks),
        "play" | "put" => {
            tocar_direto(&originais, &ks).or_else(|| lembrete_direto(&originais, &ks))
        }
        "open" | "launch" | "start" | "run" => {
            // "start a timer for five minutes" é lembrete.
            if primeira == "start" {
                if let Some(c) = lembrete_direto(&originais, &ks) {
                    return Some(c);
                }
            }
            let resto = resto_de(1);
            let r0 = resto.first().map(|p| chave(p)).unwrap_or_default();
            // "open quote", "open parenthesis": é ditado, não programa.
            if matches!(
                r0.as_str(),
                "quote"
                    | "quotes"
                    | "parenthesis"
                    | "parentheses"
                    | "paren"
                    | "parens"
                    | "bracket"
                    | "brackets"
                    | "brace"
                    | "braces"
            ) {
                return None;
            }
            if matches!(r0.as_str(), "site" | "website" | "page" | "webpage") {
                let dom = resto[1..]
                    .iter()
                    .map(|p| if chave(p) == "dot" { "." } else { *p })
                    .collect::<Vec<_>>()
                    .join("")
                    .to_lowercase();
                return (dom.contains('.') && !dom.starts_with("http"))
                    .then(|| Chamada::nova("abrir_site", &[("url", &format!("https://{dom}"))]));
            }
            // "open the downloads folder", "open folder downloads"
            if let Some(f) = resto
                .iter()
                .position(|p| matches!(chave(p).as_str(), "folder" | "directory"))
            {
                let nome = if f == 0 {
                    resto[1..].join(" ")
                } else {
                    resto[..f].join(" ")
                };
                let nome = nome.trim_start_matches("of ").trim_start_matches("the ");
                return Some(Chamada::nova("abrir_pasta", &[("pasta", nome)]));
            }
            if resto.is_empty() {
                return None;
            }
            Some(Chamada::nova(
                "abrir_programa",
                &[("nome", &resto.join(" "))],
            ))
        }
        "find" | "locate" | "search" | "look" => {
            // Só "find the file X": "search for news" é pesquisa da conversa.
            let mut i = 1;
            while ks
                .get(i)
                .is_some_and(|p| *p == "for" || ARTIGOS.contains(p))
            {
                i += 1;
            }
            if ks.get(i) != Some(&"file") {
                return None;
            }
            let nome = originais[i + 1..].join(" ");
            let nome = nome
                .trim_start_matches("called ")
                .trim_start_matches("named ")
                .trim();
            (!nome.is_empty()).then(|| Chamada::nova("procurar_arquivo", &[("nome", nome)]))
        }
        "note" | "take" | "make" | "write" | "jot" => {
            let n = match ks.as_slice() {
                ["note", ..] => 1,
                ["take" | "make", "a", "note", ..] => 3,
                ["write" | "jot", "down", ..] => 2,
                _ => return None,
            };
            let mut r = originais[n..].to_vec();
            if r.first().map(|p| chave(p)).as_deref() == Some("that") {
                r.remove(0);
            }
            (!r.is_empty()).then(|| Chamada::nova("anotar", &[("texto", &r.join(" "))]))
        }
        "forget" => {
            let mut r = resto_de(1);
            if matches!(
                r.first().map(|p| chave(p)).as_deref(),
                Some("that" | "about")
            ) {
                r.remove(0);
            }
            (!r.is_empty()).then(|| Chamada::nova("esquecer", &[("trecho", &r.join(" "))]))
        }
        "remember" if ks.get(1) == Some(&"that") => {
            let r = originais[2..].join(" ");
            (!r.is_empty()).then(|| Chamada::nova("lembrar", &[("fato", &r)]))
        }
        "remind" | "set" | "timer" | "alarm" | "create" => lembrete_direto(&originais, &ks),
        _ => None,
    }
}

// janelas e resumo do dia.

fn resumo_do_dia_direto(ks: &[&str]) -> Option<Chamada> {
    let k = crate::agente::sem_cortesia(
        ks,
        &[
            "please", "can", "could", "you", "show", "tell", "give", "me",
        ],
    )
    .join(" ");
    matches!(
        k.as_str(),
        "daily summary"
            | "my daily summary"
            | "the daily summary"
            | "summary of the day"
            | "summary for today"
            | "today's summary"
            | "what did i note today"
            | "what did i write down today"
            | "what did i jot down today"
            | "what notes did i take today"
            | "what are my reminders"
            | "what reminders do i have"
            | "my reminders"
            | "the reminders"
            | "what do i have today"
            | "what do i have for today"
    )
    .then(|| Chamada::nova("resumo_do_dia", &[]))
}

/// Primeira palavra do nome que nunca é um programa ("go to sleep", "go to the end").
const NAO_E_PROGRAMA: [&str; 16] = [
    "sleep",
    "bed",
    "work",
    "home",
    "school",
    "next",
    "previous",
    "back",
    "start",
    "end",
    "top",
    "bottom",
    "beginning",
    "line",
    "page",
    "there",
];

fn janela_direta(originais: &[&str], ks: &[&str]) -> Option<Chamada> {
    const DET: [&str; 8] = [
        "the", "this", "that", "window", "current", "active", "it", "here",
    ];
    let junto = ks.join(" ");
    let c = |a: &str| Some(Chamada::nova("janela", &[("acao", a)]));
    if matches!(
        junto.as_str(),
        "show desktop"
            | "show the desktop"
            | "show my desktop"
            | "show me the desktop"
            | "go to the desktop"
            | "go to desktop"
            | "minimize all"
            | "minimize all windows"
            | "minimize everything"
            | "hide all windows"
    ) {
        return c("area_de_trabalho");
    }
    const FS: [&str; 17] = [
        "full",
        "screen",
        "fullscreen",
        "go",
        "make",
        "put",
        "this",
        "the",
        "window",
        "it",
        "exit",
        "leave",
        "out",
        "of",
        "in",
        "on",
        "set",
    ];
    if (junto.contains("full screen") || junto.contains("fullscreen"))
        && ks.iter().all(|p| FS.contains(p))
    {
        return c("tela_cheia");
    }
    let acao = match *ks.first()? {
        "minimize" | "minimise" => "minimizar",
        "maximize" | "maximise" => "maximizar",
        "restore" => "restaurar",
        _ => "",
    };
    if !acao.is_empty() {
        return if ks[1..].iter().all(|p| DET.contains(p)) {
            c(acao)
        } else {
            None
        };
    }
    let n = match ks {
        ["switch", "to", ..] | ["go", "to", ..] | ["jump", "to", ..] => 2,
        ["switch", "back", "to", ..] | ["go", "back", "to", ..] => 3,
        _ => return None,
    };
    let mut i = n;
    while ks.get(i).is_some_and(|p| ARTIGOS.contains(p)) {
        i += 1;
    }
    let nome = originais.get(i..).unwrap_or(&[]);
    if nome.is_empty()
        || nome.len() > 3
        || NAO_E_PROGRAMA.contains(&ks[i])
        || ks[i..].iter().any(|p| matches!(*p, "mode" | "window"))
    {
        return None;
    }
    Some(Chamada::nova(
        "janela",
        &[("acao", "trocar"), ("nome", &nome.join(" "))],
    ))
}

/// "read this", "read the selected text", "read what I highlighted".
fn ler_selecao_direta(ks: &[&str]) -> bool {
    let Some(i) = ks.iter().take(4).position(|p| *p == "read") else {
        return false;
    };
    if !ks[..i].iter().all(|p| {
        matches!(
            *p,
            "please" | "can" | "could" | "would" | "you" | "me" | "now" | "just" | "so" | "hey"
        )
    }) {
        return false;
    }
    let resto = &ks[i + 1..];
    if resto.iter().any(|p| {
        matches!(
            *p,
            "screen"
                | "window"
                | "page"
                | "site"
                | "book"
                | "file"
                | "email"
                | "e-mail"
                | "quote"
                | "quotes"
        )
    }) {
        return false;
    }
    resto.iter().any(|p| {
        matches!(
            *p,
            "this" | "that" | "these" | "selection" | "selected" | "highlighted" | "marked"
        ) || p.starts_with("highlight")
            || p.starts_with("select")
    })
}

/// "close Spotify", "quit Chrome", "close this window". Sem nome nada acontece, e "close quote"
/// é ditado.
fn fechar_direto(originais: &[&str], ks: &[&str]) -> Option<Chamada> {
    let mut i = 1;
    while ks.get(i).is_some_and(|p| ARTIGOS.contains(p)) {
        i += 1;
    }
    let resto = originais.get(i..).unwrap_or(&[]);
    let r0 = ks.get(i).copied().unwrap_or("");
    if resto.is_empty()
        || matches!(
            r0,
            "quote"
                | "quotes"
                | "parenthesis"
                | "parentheses"
                | "paren"
                | "parens"
                | "bracket"
                | "brackets"
                | "brace"
                | "braces"
                | "paragraph"
                | "door"
                | "everything"
                | "all"
        )
    {
        return None;
    }
    let nome = if ks[i..].iter().all(|p| {
        matches!(
            *p,
            "program"
                | "app"
                | "application"
                | "window"
                | "it"
                | "this"
                | "here"
                | "current"
                | "active"
                | "now"
        )
    }) {
        NOME_ATIVO.to_string()
    } else {
        resto.join(" ")
    };
    Some(Chamada::nova("fechar_programa", &[("nome", &nome)]))
}

/// "play Metallica on Spotify", "play the song Yesterday on YouTube". Sem serviço dito, só com uma
/// palavra que indique música ("play music by X", "play the album X"); "play it" não é pedido.
fn tocar_direto(originais: &[&str], ks: &[&str]) -> Option<Chamada> {
    if ks[0] != "play" {
        return None;
    }
    let mut fim = ks.len();
    let mut servico = "";
    if let Some(sv) = ks.last().filter(|p| matches!(**p, "spotify" | "youtube")) {
        servico = *sv;
        fim -= 1;
        if fim > 1
            && matches!(
                ks[fim - 1],
                "on" | "in" | "with" | "using" | "through" | "via" | "from"
            )
        {
            fim -= 1;
        }
    }
    let mut ini = 1;
    while ks.get(ini).is_some_and(|p| ARTIGOS.contains(p)) && ini < fim {
        ini += 1;
    }
    let musica = matches!(
        ks.get(ini),
        Some(
            &("music"
                | "song"
                | "songs"
                | "album"
                | "band"
                | "playlist"
                | "artist"
                | "singer"
                | "track")
        )
    );
    if musica {
        ini += 1;
        if matches!(
            ks.get(ini),
            Some(&("by" | "from" | "of" | "called" | "named"))
        ) {
            ini += 1;
        }
    }
    if ini >= fim || (servico.is_empty() && !musica) {
        return None;
    }
    let busca = originais[ini..fim].join(" ");
    let args: Vec<(&str, &str)> = if servico.is_empty() {
        vec![("busca", &busca)]
    } else {
        vec![("servico", servico), ("busca", &busca)]
    };
    Some(Chamada::nova("tocar_musica", &args))
}

/// "remind me in 10 minutes to drink water", "set a timer for five minutes": acha a duração e o
/// que sobra é o texto.
fn lembrete_direto(originais: &[&str], ks: &[&str]) -> Option<Chamada> {
    let pede = ks
        .iter()
        .take(4)
        .any(|p| matches!(*p, "remind" | "reminder" | "timer" | "alarm"));
    if !pede {
        return None;
    }
    for i in 0..ks.len() {
        if !matches!(ks[i], "in" | "for" | "after" | "of") {
            continue;
        }
        for j in (i + 1..=ks.len()).rev() {
            let cand = ks[i + 1..j].join(" ");
            if cand.is_empty() {
                continue;
            }
            let Some(seg) = duracao_segundos(&cand) else {
                continue;
            };
            let texto = originais[..i]
                .iter()
                .chain(originais[j..].iter())
                .copied()
                .skip_while(|p| {
                    matches!(
                        chave(p).as_str(),
                        "remind"
                            | "me"
                            | "set"
                            | "start"
                            | "create"
                            | "put"
                            | "a"
                            | "an"
                            | "the"
                            | "reminder"
                            | "timer"
                            | "alarm"
                            | "to"
                            | "that"
                            | "for"
                            | "of"
                    )
                })
                .collect::<Vec<_>>()
                .join(" ");
            let texto = texto.trim_start_matches("to ").trim().to_string();
            return Some(Chamada::nova(
                "lembrete",
                &[
                    ("quando", &formatar_duracao(seg, Lingua::En)),
                    ("texto", &texto),
                ],
            ));
        }
    }
    None
}

/// Passo de um atalho de voz: "paste X" ou "type X".
pub(crate) fn intencao_passo(fala: &str) -> Option<Chamada> {
    let t = sem_pontuacao(fala);
    let (verbo, resto) = t.split_once(char::is_whitespace)?;
    matches!(chave(verbo).as_str(), "paste" | "type" | "write")
        .then(|| Chamada::nova("colar_texto", &[("texto", resto.trim())]))
}

/// A fala pede texto para a tela (responder, continuar, e-mail, reescrever)?
pub(crate) fn pede_texto(fala: &str) -> bool {
    // Por palavra inteira: "responde" (português) não é "respond".
    let k = format!(
        " {} ",
        chave(fala)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    );
    [
        "reply",
        "respond",
        "response",
        "continue the text",
        "continue this",
        "rewrite",
        "write an email",
        "write an e-mail",
        "draft an email",
        "compose an email",
        "selected message",
    ]
    .iter()
    .any(|p| k.contains(&format!(" {p} ")))
}

/// Resposta falada ao "posso?": `Some(true)` sim, `Some(false)` não, `None` não entendi.
pub(crate) fn resposta_confirmacao(fala: &str) -> Option<bool> {
    let k = chave(sem_pontuacao(&fala.replace('’', "'")));
    if k.starts_with("go ahead") || k.starts_with("do it") {
        return Some(true);
    }
    let primeira = k
        .split(' ')
        .next()
        .unwrap_or("")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '\'');
    match primeira {
        "no" | "nope" | "nah" | "cancel" | "don't" | "dont" | "stop" | "negative" | "never" => {
            Some(false)
        }
        "yes" | "yeah" | "yep" | "yup" | "sure" | "ok" | "okay" | "please" | "confirm"
        | "absolutely" | "affirmative" => Some(true),
        _ => None,
    }
}

/// "accept", "reject" ou "explain" (com os jeitos comuns de falar), para a sugestão da revisão.
pub(crate) fn interpretar_resposta(fala: &str) -> Option<crate::agente::RespostaSugestao> {
    use crate::agente::RespostaSugestao::*;
    let k = chave(sem_pontuacao(&fala.replace('’', "'")));
    match k.as_str() {
        "accept" | "yes" | "sure" | "ok" | "okay" | "replace it" | "go ahead" | "sounds good"
        | "fine" | "do it" => Some(Aceita),
        "reject" | "no" | "nope" | "keep it" | "leave it" | "keep it as is" | "leave it as is"
        | "skip" => Some(Recusa),
        "explain"
        | "why"
        | "why did you change it"
        | "why change it"
        | "what's the difference"
        | "what is the difference" => Some(Explica),
        _ => None,
    }
}

/// Palavras-chave de cada ferramenta (ver `agente::ferramentas_da_fala`), sem acento nem caixa.
pub(crate) const PALAVRAS: Palavras = Palavras {
    fechar: &["close", "quit", "exit", "shut"],
    fechar_giria: &["kill"],
    abrir: &["open", "launch", "start", "run", "opening"],
    tocar: &[
        "play", "music", "song", "songs", "spotify", "youtube", "playlist", "album", "band",
        "singer", "artist", "listen",
    ],
    midia: &["pause", "skip", "next", "previous", "resume", "continue"],
    volume: &["volume", "mute", "silence", "louder", "quieter"],
    som: &["sound"],
    verbo_volume: &[
        "turn", "raise", "lower", "increase", "decrease", "up", "down", "more", "less",
    ],
    verbo_tocar: &["play", "put"],
    ler: &["read", "selected", "selection", "highlighted", "marked"],
    tela: &["screen", "window", "page", "error"],
    lembrete: &[
        "remind", "reminder", "timer", "alarm", "minutes", "minute", "hour", "hours", "seconds",
    ],
    memoria: &["remember", "memory", "forget"],
    anotar: &["note", "notes", "jot"],
    arquivo: &["file", "files", "find", "locate"],
    pasta: &["folder", "folders", "downloads", "documents"],
    site: &["site", "website", "link", "address"],
    texto: &[
        "write",
        "reply",
        "respond",
        "rewrite",
        "paste",
        "email",
        "message",
        "text",
        "copy",
        "translate",
    ],
    leitura_arquivo: &[
        "file",
        "pdf",
        "document",
        "image",
        "picture",
        "photo",
        "screenshot",
        "contract",
        "docx",
    ],
    escrever: &["write", "paste", "draft", "compose", "writing"],
    fazer: &[
        "make", "put", "create", "add", "insert", "generate", "fill", "place", "type", "typing",
    ],
    lugar: &["cursor", "field", "box", "bar", "here"],
    escrito: &[
        "text",
        "list",
        "prompt",
        "message",
        "email",
        "number",
        "value",
        "sentence",
        "paragraph",
        "poem",
        "title",
        "reply",
        "letter",
        "caption",
        "comment",
    ],
    selecao: &["selected", "selection", "highlighted", "marked"],
    entender: &["summarize", "summarise", "summary", "explain"],
    dito: &["found", "searched", "said", "told", "answered"],
    duvida: &["how", "what", "which", "why", "when"],
};
