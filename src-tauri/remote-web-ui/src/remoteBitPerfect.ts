/** The same words as the computer (src/locales); a test keeps them equal. */
import type { RemoteBitPerfect } from "./remoteApi";

export const bitPerfectCopy = {
  "en": {
    label: "Bit-perfect",
    title: "Bit-perfect up to the USB output",
    help: "The file's samples reach the computer's USB output unchanged. Sonante does not compare this playback and does not assess the inside of the DAC.",
    helpServer: "The samples of the file the server delivered reach the computer's USB output unchanged. Sonante does not compare this playback, does not check the file on the server's disk and does not assess the inside of the DAC.",
    route: "ALSA Direct mode on a USB device ({{device}})",
    controller: "USB port on an xHCI controller ({{controller}})",
    engine: "Audio engine verified ({{engine}})",
    source: "Stereo FLAC file, {{bits}}-bit, {{rate}} kHz",
    sourceServer: "Stereo FLAC received from the server, {{bits}}-bit, {{rate}} kHz",
    network: "Transfer with no stall, cut, partial request or inserted silence so far",
    output: "ALSA output {{format}} at {{rate}} kHz",
    volume: "Volume at 100%, not muted",
    processing: "ReplayGain, crossfade and MixRamp off",
    capture: "This combination of architecture, bit depth and rate was verified by USB capture on the test computers",
  },
  "pt-BR": {
    label: "Bit-perfect",
    title: "Bit-perfect até a saída USB",
    help: "As amostras do arquivo chegam à saída USB do computador sem alteração. O Sonante não compara esta reprodução e não avalia o interior do DAC.",
    helpServer: "As amostras do arquivo que o servidor entregou chegam à saída USB do computador sem alteração. O Sonante não compara esta reprodução, não confere o arquivo no disco do servidor e não avalia o interior do DAC.",
    route: "Modo ALSA Direct em dispositivo USB ({{device}})",
    controller: "Porta USB em controlador xHCI ({{controller}})",
    engine: "Motor de áudio conferido ({{engine}})",
    source: "Arquivo FLAC estéreo, {{bits}} bits, {{rate}} kHz",
    sourceServer: "FLAC estéreo recebido do servidor, {{bits}} bits, {{rate}} kHz",
    network: "Transferência sem parada, corte, pedido por partes ou silêncio inserido até aqui",
    output: "Saída ALSA {{format}} em {{rate}} kHz",
    volume: "Volume em 100%, sem mudo",
    processing: "ReplayGain, crossfade e MixRamp desligados",
    capture: "Esta combinação de arquitetura, bits e frequência foi verificada por captura USB nos computadores de teste",
  },
} as const;

const fill = (text: string, values: Record<string, string | number>) =>
  text.replace(/\{\{(\w+)\}\}/g, (_, name: string) => String(values[name] ?? ""));

/** The computer's explanation, line by line, with what the computer sent. */
export function bitPerfectLines(badge: RemoteBitPerfect, locale: keyof typeof bitPerfectCopy) {
  const copy = bitPerfectCopy[locale];
  const rate = badge.rate / 1000;
  return {
    label: copy.label,
    title: copy.title,
    help: badge.server ? copy.helpServer : copy.help,
    checks: [
      fill(copy.route, { device: badge.device_model }),
      fill(copy.controller, { controller: badge.usb_controller }),
      fill(copy.engine, { engine: badge.engine }),
      fill(badge.server ? copy.sourceServer : copy.source, { bits: badge.bits, rate }),
      ...(badge.server ? [copy.network] : []),
      fill(copy.output, { format: badge.output_format, rate }),
      copy.volume,
      copy.processing,
      copy.capture,
    ],
  };
}
