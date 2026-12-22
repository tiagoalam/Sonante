# Sonante 0.8.8

**O Sonante 0.8.8 cuida de quem tem música em discos de rede: o Sonante não trava mais na abertura quando uma pasta não responde, e a fila salva é tratada com mais cuidado.**

Estas notas dizem o que foi testado em equipamento real, o que foi testado em máquinas virtuais e o que não foi validado.

## Pastas de música em discos de rede

- **Fila salva em NFS.** O Sonante não recusa mais um arquivo de um compartilhamento NFS só porque o sistema deu a ele outro número de dispositivo depois de uma nova montagem. O arquivo ainda precisa ser o mesmo (tamanho, datas e número do arquivo).
- **Itens indisponíveis continuam na fila.** Ao restaurar a fila, os itens que não podem ser abertos no momento são mantidos, em vez de descartados, e os disponíveis voltam. A reprodução fica pausada.
- **Sem travamento na abertura.** Uma pasta que não responde não impede mais a janela de abrir.
- **Abre com o que está disponível.** Numa biblioteca gerenciada pelo Sonante, se algumas pastas respondem e outras não, o Sonante inicia com as que respondem. As outras ficam de fora até você fechar e abrir o Sonante de novo.
- **Aguardando fonte.** Nos casos em que o motor de áudio não consegue iniciar porque uma pasta não respondeu, o player mostra "Aguardando fonte" e o Sonante tenta de novo, pelo menos a cada 30 segundos, por até 30 minutos. Se a pasta voltar, o motor inicia. A retomada do UPnP e do scrobbling depois disso ainda não foi validada com os serviços reais. Nada começa a tocar sozinho.
- Uma pasta indisponível não é mais observada em busca de mudanças.

## Reprodução e configurações

- Trocar a rota de áudio não inicia mais a reprodução sozinho.
- As configurações de áudio mantêm o layout estável quando algo falha.
- Se o `config.json` não puder ser lido ou não for válido, a tela de partida agora diz isso e informa que o arquivo foi mantido sem alteração.

## Remote

- Os álbuns Local e Plex podem ser ordenados com as mesmas opções do aplicativo principal.
- Os artistas do Plex mostram a quantidade de álbuns em vez de 0.
- Artistas locais cujos nomes diferem só por acento ou maiúsculas aparecem como um só, como no aplicativo principal. Créditos que juntam vários artistas com "/" continuam separados.

## Limitações conhecidas

- **Uma pasta deixada de fora de uma sessão só volta depois que você reabre o Sonante.**
- **O `.deb` amd64 e o `.rpm` foram testados em máquina virtual, não em máquina física.** O Fedora 44 não foi testado pelo mantenedor.
- **Primeira indexação e reinício.** Se você reiniciar o computador antes de terminar a primeira indexação da primeira pasta (e, em kernels Linux anteriores à 6.8, também se fechar e reabrir o Sonante), o Sonante pode pedir que você escolha a pasta de novo. Nada é apagado; escolha a mesma pasta e a indexação continua.
- A contagem de álbuns do Plex não foi conferida num servidor Plex real.
- Os motores de áudio são os mesmos da 0.8.7.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os seus runtimes de áudio fixados e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.8.8-1_amd64.deb` | `sudo apt install ./sonante_0.8.8-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.8.8-1_arm64.deb` | `sudo apt install ./sonante_0.8.8-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.8.8-1.x86_64.rpm` | `sudo dnf install ./sonante-0.8.8-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.8.8-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.8.8-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.8.8-1_amd64.deb` | 97 211 954 | `5676bfff7d09fd42ae0c756f273f3618f3d26034d772296cdbe251fa61b4e63d` |
| `sonante_0.8.8-1_arm64.deb` | 44 450 948 | `ea905227f651e3b154c323b13bc2b924e3612f779f79c855f30fca861a9c8953` |
| `sonante-0.8.8-1.x86_64.rpm` | 88 744 233 | `ab4464b3fba1c512457d8804eae215a6a72b4be76dd681ab7a5d53ec2e31b970` |
| `sonante-0.8.8-1-x86_64.pkg.tar.zst` | 109 924 342 | `e4692751a7081d13ef9994106fc51bde1ecd1f5d658ecce267525b0df5966386` |

## O que foi validado, e como

- **Testado pelo mantenedor em equipamento:** o `.deb` ARM64 numa Orange Pi e o pacote Arch no CachyOS.
- **Testado pelo mantenedor em máquinas virtuais:** o `.deb` amd64 no Debian 13 e no Ubuntu 22.04, e o `.rpm` no Fedora 43.
- **Não testado pelo mantenedor:** o Fedora 44.
- **Não validado:** qualidade de áudio ou saída bit-perfect (nada é afirmado); Windows.
