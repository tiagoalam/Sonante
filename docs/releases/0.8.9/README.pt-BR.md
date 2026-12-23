# Sonante 0.8.9

**Trocar o modo de áudio volta a continuar a música, a fila pode ser editada mesmo com itens indisponíveis, e o Remote ficou mais confiável em bibliotecas grandes.**

Mudanças desde a 0.8.8.

## Reprodução

- **A música continua depois da troca.** Ao mudar o modo de áudio, o DAC ou o equalizador com uma música tocando, ela volta a tocar de onde estava, como na 0.8.7.
- **Aviso de volume.** Antes de passar para o modo Direct ou para outro DAC com música tocando, o Sonante avisa que a reprodução vai retomar e pede para você conferir o volume do equipamento.

## Fila, favoritos e playlists

- **A fila pode ser editada** mesmo quando alguns itens estão indisponíveis. A posição mostrada no Remote conta esses itens.
- **Favoritos e playlists locais** não ficam mais indisponíveis só porque o arquivo foi editado (por exemplo, ao corrigir as etiquetas).

## Remote

- "Ordenar por" também em Local, "Todas as bibliotecas".
- O Subsonic ganhou "Ordenar por", com "Adicionados recentemente" e "Álbum A–Z", como no aplicativo. O padrão agora é "Adicionados recentemente".
- Corrigida a abertura de alguns artistas, que falhava e ficava tentando sem parar.
- Álbuns já mostrados continuam abrindo depois de rolar por uma biblioteca grande.
- Corrigido o erro "Não foi possível concluir" que aparecia ao rolar muito, às vezes com capas em branco ou a lista vazia.
- **Limite novo:** o Sonante agora aceita até 1.800 pedidos por minuto de cada aparelho (antes, 180). Um pedido que chega com o Sonante ocupado espera a vez, em vez de ser descartado.

## Limitações conhecidas

- Houve **uma falha única ao passar para o modo Direct**: a troca não aconteceu. A causa não foi identificada e a falha não se repetiu nos testes. Se acontecer, tente fechar e abrir o Sonante.
- **O `.deb` amd64 e o `.rpm` não foram testados em nenhuma máquina.** Eles só passaram pelo teste de instalação do pipeline de construção.
- Windows não faz parte desta versão.

## O que foi validado, e como

- **Instalados e testados pelo mantenedor em equipamento:** o `.deb` ARM64 numa Orange Pi e o pacote Arch num PC (CachyOS).
- **Só o teste de instalação do pipeline de construção:** o `.deb` amd64 e o `.rpm`.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os seus runtimes de áudio fixados (os mesmos da 0.8.7) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.8.9-1_amd64.deb` | `sudo apt install ./sonante_0.8.9-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.8.9-1_arm64.deb` | `sudo apt install ./sonante_0.8.9-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.8.9-1.x86_64.rpm` | `sudo dnf install ./sonante-0.8.9-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.8.9-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.8.9-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.8.9-1_amd64.deb` | 97 268 000 | `8e37d643d6579d186a7b8703bcacb3be3ad48a9a7675286e30025ee38329d7d1` |
| `sonante_0.8.9-1_arm64.deb` | 44 456 452 | `d524123be7d8816db71df9f134424711d2c40b7122221ce7c8c7cf814a9142b5` |
| `sonante-0.8.9-1.x86_64.rpm` | 88 735 965 | `cf04d2b0ee4433783a68fe6e27f6d07b694e2cb921e1a920a87315df6d859e9e` |
| `sonante-0.8.9-1-x86_64.pkg.tar.zst` | 109 918 915 | `647e1d3e21ac1cae73890f0faa9078a09e641c72c1e83ccc0bc474f5e20e6db1` |
