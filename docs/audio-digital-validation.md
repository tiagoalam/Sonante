# CORE-08 — Validação digital do áudio

## Resultado homologado

O MPD Direct 0.24.15 foi atualizado para manter silêncio DoP corretamente
encapsulado quando completa um período ALSA no encerramento da saída. O patch
`packaging/mpd-direct-dop-period-silence.patch` altera somente MPD Direct; não
altera o pipeline Rust, o volume, buffers de reprodução, MPD EQ ou CamillaDSP.

O binário definitivo homologado pelo responsável tem SHA-256
`63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc`, Build ID
`cef661fbfab4e3719e3a6d66765abdb6a757618b`, e corresponde ao MPD 0.24.15 no
commit upstream `b1c87eb85e9b211369e42433526b55469bf1b6c9`. Os dois testes
integrados executados fora do sandbox terminaram em 2 aprovados, 0 falhas e 0
ignorados (21,92 s). Os recibos preservados estão descritos em
`~/sonante-core-audit/CORE-08F/MATRIZ-FINAL.md`.

## Causa e correção

No encerramento, `AlsaOutput::DrainInternal()` completava um período parcial
com o padrão de silêncio PCM de ALSA. Esse preenchimento ocorria depois do
encapsulamento do conteúdo DoP e produzia frames de cauda com marcador `0x00`.
O problema foi observado igualmente em unity e mute. O período negociado no
fixture foi de 22.050 frames, equivalente a 125 ms.

O patch compartilha o padrão de silêncio produzido por `PcmExport`, identifica
o DoP ativo e preenche os bytes restantes com silêncio DSD dentro de frames DoP.
Ele acompanha a fase dos marcadores, inclusive depois de escritas parciais e
entre buffers. PCM continua usando o silêncio de formato de ALSA; DSD nativo
mantém o silêncio DSD já usado pelo motor. O patch inclui cinco testes C++
focados, aprovados na CORE-08C.

## Resultados da fronteira digital virtual

O responsável executou os testes integrados sobre fixtures determinísticas e
uma cadeia ALSA virtual `file` → `null`. A captura foi feita na entrada do
plugin ALSA `file`; isso valida os bytes apresentados nessa fronteira e o
comportamento observado no ALSA virtual, não todos os DACs ou drivers físicos.

| Cenário | Entrada e saída negociada | Conteúdo comparado | Captura | Cauda | Resultado |
| --- | --- | ---: | ---: | ---: | --- |
| PCM16 unity/mute | 44,1 kHz, estéreo; saída S24_LE em container de 32 bits | 17.654 amostras por execução, valores normalizados | 132.288 bytes | silêncio PCM adicional | Validado |
| PCM24 unity/mute | 96 kHz, estéreo; saída S32_LE | 17.654 amostras por execução, valores normalizados | 192.000 bytes | silêncio PCM adicional | Validado |
| PCM32 unity/mute | 48 kHz, estéreo; saída S32_LE | 17.654 amostras por execução, valores normalizados | 144.000 bytes | silêncio PCM adicional | Validado |
| DSD nativo unity/mute | DSD64, 2,8224 MHz, estéreo; DSD_U8 a 352,8 kHz | 65.536 bytes de payload | 88.200 bytes; 44.100 frames por canal | 22.664 bytes/11.332 frames por canal de silêncio DSD válido | Validado |
| DoP unity/mute | DSD64, estéreo; S24_LE, container de 32 bits a 176,4 kHz | 65.536 bytes de payload para fixture de 16.384 frames | 176.400 bytes; 22.050 frames | 45.328 bytes/5.666 frames de silêncio DSD com framing válido | Validado |

Nos formatos PCM, a comparação normaliza os valores numéricos e não exige
igualdade dos containers de entrada e saída. Nos cenários DSD/DoP, o payload
musical foi comparado integralmente; não houve primeiro mismatch. Unity e mute
foram avaliados separadamente.

### Matriz de cauda DoP

Os 12 recibos cobrem A-unity, A-mute, B-unity, B-mute, C1-strict, C2-always-on,
C3-close-on-pause, C4-replay-gain-software, C-prod-unity, C-prod-mute,
D-short e D-long. Nos cenários A/B/C/C-prod, a fixture contém 16.384 frames
DoP e 65.536 bytes de payload; a captura contém 22.050 frames (176.400 bytes),
dos quais 5.666 frames (45.328 bytes) são silêncio adicional. D-short contém
8.192 frames e 32.768 bytes de payload, com 22.050 frames capturados e uma
cauda de 13.858 frames (110.864 bytes). D-long contém 32.768 frames e 131.072
bytes de payload, com 44.100 frames capturados e uma cauda de 11.332 frames
(90.656 bytes).

Em todos os cenários: payload integralmente igual ao esperado; metadados de
saída compatíveis; marcadores DoP anteriores e posteriores ao conteúdo válidos
e alternados; mesmos marcadores entre canais; nenhum marcador inválido,
repetido ou desalinhado; toda a cauda classificada como silêncio DSD. As
capturas no stop natural, antes de desativar a saída ou terminar o processo,
foram estáveis e tinham o mesmo tamanho da captura após shutdown.

## Alcance e limites

Esta evidência não é uma declaração genérica de bit-perfect. Ela comprova os
formatos, fixtures, configuração de volume e fronteira digital indicados acima
para esta identidade do motor. ALSA `file/null` não substitui um DAC, driver,
clock ou caminho físico. CamillaDSP, resampling intencional, SACD/CUE e
capturas digitais em DACs físicos não fizeram parte da matriz homologada.

## Captura USB do motor Direct distribuído (0.8.9) — 22/12

O MPD Direct instalado pelo pacote tocou um ruído sintético estéreo em FLAC (pico
de -40 dBFS), com a seção de saída que o aplicativo gera e volume do motor em
100. O `usbmon` gravou os pedidos USB concluídos pelo host, comparados quadro a
quadro com a referência. "approved": todos os quadros presentes, em ordem, bit a
bit, com apenas zeros depois.

Motor (SHA-256): x86_64 `63b9906909ee2781860c2f8acbe29b527351a28d22bed89065ba942447efdacc`;
aarch64 `4a9c83261d16d97823c37cf1dfc5fdac42137e77b18947d9dc410ec2db110c5a`.
Kernels: x86_64 6.18.68-1-cachyos-lts; aarch64 6.18.49-rockchip-rk3588.

| Pasta da captura | Arquitetura | DAC | Fonte | Analisador | Negociado | Controlador | Veredito |
|---|---|---|---|---|---|---|---|
| k17-16-44100 | x86_64 | FiiO K17 | PCM 16/44,1 | desligado | S32_LE 44100 | xhci_hcd | approved |
| k17-24-96000 | x86_64 | FiiO K17 | PCM 24/96 | desligado | S32_LE 96000 | xhci_hcd | approved |
| orange-E70-20261222-234229/16-48000 | aarch64 | Topping E70 | PCM 16/48 | ligado | S32_LE 48000 | ehci-platform | approved |
| orange-E70-20261222-234229/24-44100 | aarch64 | Topping E70 | PCM 24/44,1 | ligado | — | ehci-platform | interrompida: `submission_payload_unavailable` |
| orange2-16-44100 | aarch64 | Topping E70 | PCM 16/44,1 | desligado | S32_LE 44100 | ehci-platform | approved |
| orange2-24-96000 | aarch64 | Topping E70 | PCM 24/96 | desligado | S32_LE 96000 | ehci-platform | approved |
| pc-Velvet-20261222-233704/16-44100 | x86_64 | Topping E70 Velvet | PCM 16/44,1 | ligado | S32_LE 44100 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/16-48000 | x86_64 | Topping E70 Velvet | PCM 16/48 | ligado | S32_LE 48000 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/24-176400 | x86_64 | Topping E70 Velvet | PCM 24/176,4 | ligado | S32_LE 176400 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/24-192000 | x86_64 | Topping E70 Velvet | PCM 24/192 | ligado | S32_LE 192000 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/24-44100 | x86_64 | Topping E70 Velvet | PCM 24/44,1 | ligado | S32_LE 44100 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/24-48000 | x86_64 | Topping E70 Velvet | PCM 24/48 | ligado | S32_LE 48000 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/24-88200 | x86_64 | Topping E70 Velvet | PCM 24/88,2 | ligado | S32_LE 88200 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/24-96000 | x86_64 | Topping E70 Velvet | PCM 24/96 | ligado | S32_LE 96000 | xhci_hcd | approved |
| pc-Velvet-20261222-233704/gapless | x86_64 | Topping E70 Velvet | duas faixas 16/44,1 | ligado | S32_LE 44100 | xhci_hcd | approved |
| velvet-16-44100 | x86_64 | Topping E70 Velvet | PCM 16/44,1 | desligado | S32_LE 44100 | xhci_hcd | approved |
| velvet-24-192000 | x86_64 | Topping E70 Velvet | PCM 24/192 | desligado | S32_LE 192000 | xhci_hcd | approved |
| velvet-24-96000 | x86_64 | Topping E70 Velvet | PCM 24/96 | desligado | S32_LE 96000 | xhci_hcd | approved |
| velvet-gapless | x86_64 | Topping E70 Velvet | duas faixas 16/44,1 | desligado | S32_LE 44100 | xhci_hcd | approved |
| orange-E70-20261223-073548/16-44100 | aarch64 | Topping E70 | PCM 16/44,1 | ligado | S32_LE 44100 | ehci-platform | invalid: pacotes perdidos |
| orange-E70-20261223-090621/16-44100 | aarch64 | Topping E70 | PCM 16/44,1 | ligado | S32_LE 44100 | xhci-hcd | approved |
| orange-E70-20261223-090621/16-48000 | aarch64 | Topping E70 | PCM 16/48 | ligado | S32_LE 48000 | xhci-hcd | approved |
| orange-E70-20261223-090621/24-44100 | aarch64 | Topping E70 | PCM 24/44,1 | ligado | S32_LE 44100 | xhci-hcd | approved |
| orange-E70-20261223-090621/24-48000 | aarch64 | Topping E70 | PCM 24/48 | ligado | S32_LE 48000 | xhci-hcd | approved |
| orange-E70-20261223-090621/24-88200 | aarch64 | Topping E70 | PCM 24/88,2 | ligado | S32_LE 88200 | xhci-hcd | approved |
| orange-E70-20261223-090621/24-96000 | aarch64 | Topping E70 | PCM 24/96 | ligado | S32_LE 96000 | xhci-hcd | approved |
| orange-E70-20261223-090621/24-176400 | aarch64 | Topping E70 | PCM 24/176,4 | ligado | S32_LE 176400 | xhci-hcd | approved |
| orange-E70-20261223-090621/24-192000 | aarch64 | Topping E70 | PCM 24/192 | ligado | S32_LE 192000 | xhci-hcd | approved |

Nenhuma captura teve amostra diferente da fonte. A interrompida (24-44100) e a
`invalid` (16-44100 de 23/12) perderam os primeiros pacotes do stream, ambas no
controlador `ehci-platform`. Isto vale para os pedidos USB do host naquelas execuções:
não observa o fio, o interior do DAC nem a saída analógica, e não cobre outros
formatos, contêineres, DSD, pausa, busca ou troca de taxa entre faixas.

### Orange 24/44,1 interrompida: pacotes não agendados no início do stream

No primeiro pedido USB do stream, 4 dos 7 pacotes isócronos voltaram com `-18`
(EXDEV, não agendados): 176 bytes, cerca de 22 quadros do começo da referência,
que o host não enviou. O restante da captura, a partir do quadro 38 (o primeiro
pedido inteiro é descartado), é idêntico à referência até o fim, com cauda em
zeros. A mensagem `submission_payload_unavailable` era do kit: o reenvio do
mesmo pedido ainda trazia o contador de erros da conclusão anterior (inferência
sobre o usbmon). O extrator passou a ignorar esse campo na submissão; a
conclusão com falha continua quebrando o fluxo, e o resultado é `invalid`.

Repetiu-se em 23/12; o ensaio abaixo mede a frequência por porta.

### Orange Pi 5: a perda depende da porta USB (23/12)

Mesmo DAC (Topping E70), cabo, kernel e formato (16/44,1), 40 inícios de stream por
porta, metade com o motor e metade com `aplay`, pausas de 2 e 20 s.

| Pasta | Porta | Barramento | Controlador (driver) | Com o motor | Sem o motor | Total |
|---|---|---|---|---|---|---|
| loss-orange-20261223-081058 | preta | 6 | EHCI `fc880000.usb` (`ehci-platform`) | 6 perdas em 20 | 14 em 20 | **20 em 40** |
| loss-orange-20261223-084041 | branca | 7 | xHCI `xhci-hcd.7.auto` (`xhci-hcd`) | 0 em 20 | 0 em 20 | **0 em 40** |

Fatos:

- Toda perda foi no primeiro pedido do stream, a partir do quadro 0: de 1 a 4
  pacotes, de 5 a 22 quadros (até 0,5 ms), código `-18`. O resto confere bit a bit.
- Na porta preta a perda seguiu a fase do primeiro pacote no milissegundo: fases 4 a
  7, 20 perdas em 20; fases 0 a 3, nenhuma em 20.
- Acontece também sem o motor do Sonante: não é causada por ele.
- As 8 capturas `orange-E70-20261223-090621` são da porta branca.
- As capturas anteriores do Orange, inclusive as três aprovadas, são da porta preta
  (`fc880000.usb`). Seguem registradas, mas nenhuma sustenta mais o selo.

### Controlador USB: o que foi medido e o que é inferido

O selo exige, a cada leitura, que o DAC esteja num controlador xHCI, por PCI ou de
plataforma, em x86_64 ou ARM64. A regra é uma só e vai além do que foi medido.

**Medido:**

| Computador | Controlador (driver) | Resultado |
|---|---|---|
| PC x86_64 | xHCI por PCI, `0000:07:00.3` (`xhci_hcd`) | nenhuma perda nas 15 capturas aprovadas da tabela, com dois DACs, ambos atrás de um hub |
| Orange Pi 5, porta branca | xHCI de plataforma, `xhci-hcd.7.auto` (`xhci-hcd`) | 0 perdas em 40 inícios e 8 capturas aprovadas, sem hub |
| Orange Pi 5, porta preta | EHCI, `fc880000.usb` (`ehci-platform`) | 20 perdas em 40 inícios |

No PC, as capturas gravaram o endereço do controlador, não o driver; o driver foi lido em
23/12, no mesmo endereço. O ensaio de 40 inícios não foi feito no PC.

**Inferido, sem medição:**

- Outros computadores e placas com xHCI, inclusive de outros fabricantes. Zero perda em 40
  não prova que a perda seja impossível, nem na porta branca.
- Drivers xHCI de fabricante: `xhci-pci-renesas`, `xhci-mtk`, `tegra-xusb`,
  `xhci-renesas-hcd` e `xhci-histb`. Os nomes vêm do código do Linux 6.18.
- Hub entre o DAC e o xHCI no ARM64, e DAC USB 1.1 (12 Mb/s) em qualquer dos dois.

**Sem selo:** EHCI, OHCI, UHCI, dwc2, dwc_otg, driver fora da lista ou ilegível. Só o EHCI da
Orange teve perda medida; os outros ficam de fora por falta de medição, não por defeito
conhecido. Com hub no caminho, conta o controlador acima dele.

Quando o controlador é a única condição que falta, os detalhes técnicos dizem que a
reprodução é normal e que outra porta USB pode habilitar o selo. O motivo vai para o log.

## Problema aberto: fonte de 16 bits em saída S16_LE não é bit-perfect

Medido em 22/12, só em ALSA virtual (`file` para `null`), com o motor Direct
x86_64 distribuído, seção de saída de produção e volume do motor em 100. Com a
saída forçada a `44100:16:2`, o resultado é **rejected**: cerca de 49% das
amostras diferem da fonte, em até ±2 LSB (dither). Com `44100:32:2` ou
`44100:24_3:2` (negociado `S24_LE`), approved.

Causa provável (inferência): o volume por software do MPD eleva 16 bits para 24
e a redução de volta a 16 bits aplica dither. Alcança, em princípio, DACs que só
aceitem 16 bits; nenhum dispositivo físico assim foi capturado. Não corrigido.
O caso está em `tools/usb-capture/test_virtual.py` (kit privado).

## Capturas com origem em servidor (26/12/2026, 0.9.4)

O próprio Sonante 0.9.4 de teste tocou as faixas "Sonante selo" do Jellyfin, pela ponte local, em Direct, e o
USB foi capturado. Todos os quadros iguais, com apenas zeros depois. É o que sustenta o selo das faixas de
Plex, Jellyfin e Subsonic (`CAPTURED_HTTP`): os três chegam ao motor pela mesma ponte. Subsonic (só no PC,
3 formatos) e Plex direto, antes da ponte (PC e Orange), também foram aprovados. O estado do analisador não
foi registrado nessas capturas.

| Pasta da captura | Arquitetura | DAC | Fonte | Analisador | Negociado | Controlador | Veredito |
|---|---|---|---|---|---|---|---|
| pc-jellyfin-K17-20261226-223624/16-44100 | x86_64 | FiiO K17 | PCM 16/44,1 | não registrado | S32_LE 44100 | xhci_hcd | approved |
| pc-jellyfin-K17-20261226-223624/24-96000 | x86_64 | FiiO K17 | PCM 24/96 | não registrado | S32_LE 96000 | xhci_hcd | approved |
| pc-jellyfin-K17-20261226-223835/24-192000 | x86_64 | FiiO K17 | PCM 24/192 | não registrado | S32_LE 192000 | xhci_hcd | approved |
| orange-jellyfin-E70-20261226-224603/16-44100 | aarch64 | Topping E70 | PCM 16/44,1 | não registrado | S32_LE 44100 | xhci-hcd | approved |
| orange-jellyfin-E70-20261226-224603/24-96000 | aarch64 | Topping E70 | PCM 24/96 | não registrado | S32_LE 96000 | xhci-hcd | approved |
| orange-jellyfin-E70-20261226-224603/24-192000 | aarch64 | Topping E70 | PCM 24/192 | não registrado | S32_LE 192000 | xhci-hcd | approved |

### Faixas de servidor: medido por HTTP e inferido (0.9.6)

O selo vale para Plex, Jellyfin e Subsonic nas mesmas combinações do arquivo local, nas duas arquiteturas.

| Combinação | Base para faixa de servidor |
|---|---|
| 16/44,1, 24/96, 24/192 | **Medido** por HTTP (tabela acima); o selo cita essa captura |
| 16/48, 24/44,1, 24/48, 24/88,2, 24/176,4 | **Inferido**, sem captura por HTTP: mesma ponte local e mesmo motor, cujas amostras foram medidas com arquivo local; o selo cita a captura local |

A ponte entrega ao motor os mesmos bytes que recebeu, e o selo continua lendo o formato no cabeçalho FLAC que ela
viu passar; qualquer falha de rede o apaga. A inferência não foi medida: em particular, não há captura por HTTP
em 88,2 ou 176,4 kHz.

## Saída S24_3LE: Fosi Audio SK02 (28/12/2026, 0.9.6)

Fosi Audio SK02 (`262a:0001`), Manjaro, kernel `6.12.117-1-MANJARO`, x86_64, controlador `xhci_hcd`, motor distribuído `63b99069`, arquivo local, analisador ligado durante a reprodução. O controlador foi informado por quem capturou; os demais campos estão nos `result.json`. As oito terminaram em `every_frame_exact`, sem URB falho, pendente ou lacuna.

| Pasta da captura | Arquitetura | DAC | Fonte | Analisador | Negociado | Controlador | Veredito |
|---|---|---|---|---|---|---|---|
| sk02-captura-20261228-153606/16-44100 | x86_64 | Fosi Audio SK02 | PCM 16/44,1 | ligado | S24_3LE 44100 | xhci_hcd | approved |
| sk02-captura-20261228-153606/16-48000 | x86_64 | Fosi Audio SK02 | PCM 16/48 | ligado | S24_3LE 48000 | xhci_hcd | approved |
| sk02-captura-20261228-153606/24-44100 | x86_64 | Fosi Audio SK02 | PCM 24/44,1 | ligado | S24_3LE 44100 | xhci_hcd | approved |
| sk02-captura-20261228-153606/24-48000 | x86_64 | Fosi Audio SK02 | PCM 24/48 | ligado | S24_3LE 48000 | xhci_hcd | approved |
| sk02-captura-20261228-153606/24-88200 | x86_64 | Fosi Audio SK02 | PCM 24/88,2 | ligado | S24_3LE 88200 | xhci_hcd | approved |
| sk02-captura-20261228-153606/24-96000 | x86_64 | Fosi Audio SK02 | PCM 24/96 | ligado | S24_3LE 96000 | xhci_hcd | approved |
| sk02-captura-20261228-153606/24-176400 | x86_64 | Fosi Audio SK02 | PCM 24/176,4 | ligado | S24_3LE 176400 | xhci_hcd | approved |
| sk02-captura-20261228-153606/24-192000 | x86_64 | Fosi Audio SK02 | PCM 24/192 | ligado | S24_3LE 192000 | xhci_hcd | approved |

O selo passa a valer para S24_3LE **somente em x86_64**, nessas oito combinações. Em ARM64 não há captura e não há selo. S16_LE e S24_LE continuam sem selo nas duas arquiteturas. Faixas de Plex, Jellyfin e Subsonic seguem a mesma tabela também em S24_3LE: isso é **inferência**, porque por HTTP só há captura em S32_LE.
