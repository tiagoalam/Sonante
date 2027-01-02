# Conferência do som sem dispositivo

`engine.py` sobe um motor distribuído (`/usr/lib/sonante/runtimes/v1`, ou `SONANTE_RUNTIME`) com a
configuração que o próprio app escreve (teste ignorado `export_engine_config_for_audio_check`), num
perfil temporário. O ALSA só conhece um plugin `file` sobre o PCM `null`: não há dispositivo a abrir.

    python3 -B tools/audio-check/direct.py --compare tools/audio-check/direct-f4a576c.json

`direct-f4a576c.json` é a referência da rota Direct medida antes das mudanças da 0.9.7: formato de
saída, silêncio antes e depois e o SHA-256 do trecho igual ao original. DSD nativo sai como `DSD_U8`
porque é o que o motor escolhe neste dispositivo virtual; um DAC real costuma receber `DSD_U32_BE`.

`sacd.py [--quick] ISO` toca uma ISO sintética (`scarletbook-synth`) pela ponte SACD do app e pelo
mpd-direct em tempo real, com pausas, avanço e trocas. Use faixas de pelo menos 4 minutos: abaixo de
uns 128 MB o motor baixa a faixa inteira e a ponte nunca fica esperando.

`mp3.py [--engine mpd-eq]` confere o MP3 como o app o toca (libmad) ao lado do mpg123 de antes, contra
o FFmpeg.

`drop.py [CASO...]` derruba a conexão de um servidor falso no meio de uma faixa, com a ponte do app e o
mpd-direct na frente.

`restore.py` confere a volta à posição salva num servidor lento; `eq.py` mede o que o mpd-eq entrega ao
CamillaDSP, com o conversor padrão do MPD e com libsoxr.

`failed.py` confere o aviso de faixa que não pôde ser tocada (arquivo cortado, texto com nome de
áudio, servidor que recusa ou cai) e os casos em que ele tem de ficar calado. Leva cerca de cinco
minutos.

A fila com servidores fora é conferida sem motor por `cargo test --lib -- queue_check`.

`formats.py [--samples PASTA]` toca, nos dois motores distribuídos, um arquivo de cada extensão
da lista única da biblioteca (`AUDIO_EXTENSIONS`) e falha se alguma não tocar. Musepack e
Monkey's Audio não têm codificador aqui: `--samples` aponta uma pasta com um `.mpc` e um `.ape`.

`lyrics.py` mede, num PipeWire particular só com destino nulo (sem placa), quanto o relógio do
motor anda à frente do som nas três rotas, depois de tocar, avançar, pausar e trocar de faixa.
Em 2026-12-29: Shared e Direct 1040 ms, equalizador 552 ms, iguais nas quatro situações.

## Acrescentar no fim da fila

`continue.py` toca uma fila até o fim com uma saída que leva 2 s e 5 s para fechar e com arquivos que
demoram a abrir, e deixa o vigia do próprio app acrescentar e tocar um disco, inclusive um com CUE. Precisa de cargo e cc.
