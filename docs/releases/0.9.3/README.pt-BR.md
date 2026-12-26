# Sonante 0.9.3

**Capas e pastas voltam sozinhas depois de uma falha de rede, os medidores andam junto com o som, e há um Psico novo.**

Mudanças desde a 0.9.2. O perfil e a biblioteca continuam como estão: a 0.9.2 ainda os abre.

**O Sonante é beta até a versão 1.0.** Erros, sugestões e ideias são bem-vindos por e-mail ou no GitHub; os endereços estão em Sobre.

## Som

- **Fim do silêncio na troca de faixa** com os medidores ou o espectro na tela. Em Compartilhado e em Direct, a primeira troca depois de pular, de apertar "próxima" ou de pausar tinha um buraco de 0,13 a 0,2 segundo, que estragava discos ao vivo.

## Rede

- **Capas e listas da Início pedem de novo sozinhas** depois de uma falha de rede, no computador, no Appliance e no celular. Vale também para as capas do player, da fila, das sessões e das coleções.
- Se o Sonante abriu sem nenhuma das pastas de música, o motor de áudio agora inicia quando uma delas volta. A fila volta parada e nada toca sozinho.
- **Celular (Sonante Remote):** a conexão agora volta depois de o Wi-Fi cair com o Signal Path aberto. Não é preciso atualizar o app; a página nova vem do computador.

## Tocando agora

- **Medidores e espectro andam junto com o som.** Antes corriam cerca de um segundo à frente quando ligados com música tocando.
- **Ponteiros** como em um VU clássico: 0 VU é −14 dBFS e eles levam cerca de 300 ms para assentar. Uma luz em cada canal substitui a marca de pico.
- **Espectro:** cada barra de graves responde à própria frequência.
- **Psico novo (computador):** Caleidoscópio, Túnel, Óleo e Mandala, com as cores da capa, controle de intensidade e posições moldura, fundo e tela cheia. Substituem Aurora, Mandala e Cosmos.

## Appliance

- **O Sonante reabre depois de uma queda** quando a interface é Appliance e ele foi instalado por pacote. São três tentativas.

## Limitações conhecidas

- O selo bit-perfect só aparece para arquivos FLAC locais. Plex e Jellyfin ficam para a 0.9.4.
- Se só uma parte das pastas de música respondeu quando o Sonante abriu, as outras só entram ao abrir de novo.
- Em Direct, o momento em que os medidores se movem é calculado pela placa de som, não medido.
- Medidores e espectro param por cerca de um segundo e meio perto do fim de uma faixa em que você pulou.
- Pausar nos últimos quatro segundos dessa faixa pode retomar até um segundo adiante.
- Em placa ARM64, a primeira abertura depois de reiniciar pode demorar de 5 a 7 segundos a mais. A causa ainda não é conhecida; esta versão registra quanto cada etapa demora.

Não é preciso atualizar o app: o Sonante Remote 0.2.0 e o 0.1.0 continuam funcionando; o computador envia a página nova.

## O que foi validado, e como

- **Antes da publicação, o código foi testado pelo mantenedor em pacotes de teste** (Arch e ARM64) em um PC, em uma Orange Pi e, pelo Sonante Remote, no celular: o silêncio na troca de faixa, os medidores, o espectro, o Psico, a volta do Wi-Fi com o Signal Path aberto, a abertura automática na Orange, as capas depois de uma falha de rede e a reabertura depois de uma queda. Os pacotes de teste levam o mesmo código do aplicativo e os mesmos motores de áudio, mas não são os arquivos desta release.
- **Depois da publicação, o mantenedor instalou a release publicada com o `install.sh`, e tudo funcionou:**
  - Pacote Arch em um PC com CachyOS.
  - Pacote ARM64 em uma Orange Pi.
  - `.deb` amd64 em máquinas virtuais Debian 13 e Ubuntu 22.04, e o `.rpm` em uma máquina virtual Fedora. O `.deb` amd64 e o `.rpm` não foram testados em equipamento físico.
- **Conferido automaticamente:** as suítes de testes do projeto e a instalação dos quatro pacotes finais em sistemas limpos.
- **Não testado:** voltar para a 0.9.2.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os motores de áudio fixados (os mesmos da 0.9.2) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.3-1_amd64.deb` | `sudo apt install ./sonante_0.9.3-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.3-1_arm64.deb` | `sudo apt install ./sonante_0.9.3-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.3-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.3-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.3-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.3-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.3-1_amd64.deb` | 98 144 608 | `5c6e904f22ca3bfc9af56ae37bf388c52c4554188c5dccb222a1214c32818414` |
| `sonante_0.9.3-1_arm64.deb` | 45 169 700 | `e1f2ad08fb17f9dce6e3024839bbd44df7656fb02b89903d5aefa55afdd374b8` |
| `sonante-0.9.3-1.x86_64.rpm` | 89 667 665 | `08ecec173cc7a42a0d6a98b912ccedfe7c5d60463a88cad43bd81245fcda68d7` |
| `sonante-0.9.3-1-x86_64.pkg.tar.zst` | 110 901 530 | `d138c64bc8f6a2a7f51fd49c42232d82b197a448f54125fbffce7bff7c0e16ed` |
