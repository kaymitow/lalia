// Documento offscreen: só toca o WAV que o service worker manda, em base64.
// Não tem acesso a chrome.storage nem ao token.
let audio = null;
let url = null;

function parar() {
  if (audio) {
    audio.onended = null;
    audio.pause();
    audio.removeAttribute('src');
    audio.load();
    audio = null;
  }
  if (url) {
    URL.revokeObjectURL(url);
    url = null;
  }
}

function base64ParaBytes(b64) {
  const bin = atob(b64);
  const bytes = new Uint8Array(bin.length);
  for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
  return bytes;
}

chrome.runtime.onMessage.addListener((msg, sender, responder) => {
  // Content scripts têm o mesmo id da extensão; só o service worker (mesma origem) manda aqui.
  if (msg?.alvo !== 'offscreen' || sender.id !== chrome.runtime.id || !sender.url || new URL(sender.url).origin !== location.origin) {
    return false;
  }
  if (msg.acao === 'tocar') {
    parar();
    url = URL.createObjectURL(new Blob([base64ParaBytes(msg.wav)], { type: 'audio/wav' }));
    audio = new Audio(url);
    audio.onended = () => chrome.runtime.sendMessage({ origem: 'offscreen', acao: 'fimFrase' }).catch(() => {});
    audio.play().catch(() => {});
  } else if (msg.acao === 'pausar') {
    audio?.pause();
  } else if (msg.acao === 'retomar') {
    audio?.play().catch(() => {});
    // Diz se havia o que retomar; sem áudio, o service worker pede a frase de novo.
    responder({ tocando: !!audio });
  } else if (msg.acao === 'parar') {
    parar();
  }
  return false;
});
