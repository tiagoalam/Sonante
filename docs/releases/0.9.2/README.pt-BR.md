# Sonante 0.9.2

**Início nova no Appliance e no celular, o celular troca a saída de áudio e mostra as letras, e uma pasta de música recriada não deixa mais o Sonante esperando.**

Mudanças desde a 0.9.1. O perfil e a biblioteca continuam como estão: a 0.9.1 ainda os abre.

## Início, no Appliance e no celular

- **"Adicionados recentemente" tem uma aba por fonte** (Local, Plex, Subsonic, Jellyfin), e a aba escolhida é lembrada. Cada seção carrega sozinha: um servidor lento não segura as outras.
- **Abre com o que mostrou por último** e atualiza por trás. No Appliance isso vale também depois de fechar o Sonante; no celular, enquanto a tela estiver aberta.
- No celular, as fileiras da Início rolam para o lado. O computador guarda em memória os últimos álbuns do Plex, para o celular não esperar a biblioteca lenta toda vez.
- **Favoritos na Início do celular:** locais e do Plex juntos, na ordem da sua lista de favoritos; depois Subsonic e Jellyfin.

## Celular (Sonante Remote)

- **Reconexão:** quando o Wi-Fi cai e volta, o Remote pede de novo sozinho (veja a exceção em Limitações conhecidas). Depois de dez segundos ele diz "Reconectando". Com o Sonante fechado, fica na mesma tela, com o que mostrou por último e um aviso.

- **Saída de áudio:** troque entre Compartilhado, Compartilhado com equalizador e Exclusivo (Direct), e escolha o DAC. Antes do Direct, o celular mostra o mesmo aviso do computador. Fica em "Signal Path".
- **Letras** da faixa atual, acompanhando a música quando sincronizadas. A versão escolhida no computador é a que aparece.
- Uma pasta de música que não pode ser usada pode ser adotada ou removida pelo celular, com confirmação.

## Computador

- Uma pasta de música apagada e criada de novo agora é explicada na tela, com "Usar a pasta atual" e "Remover a pasta". O Sonante continua sem aceitá-la sozinho e nunca apaga música.
- **Editar faixa** na coleção local: título, artista, números de faixa e de disco, em FLAC. O áudio não é tocado. Faixas de CUE e SACD, e arquivos numa pasta com folha CUE, não podem ser editados.
- As informações do arquivo funcionam na coleção local.
- "N faixas adicionadas" flutua acima do player e não empurra mais as capas.
- "Atualizar biblioteca" funciona com uma pasta e em "Todas".
- Fim do erro falso depois de gravar tags de um álbum.
- Teclas de mídia e scrobbling funcionam logo depois do assistente inicial.
- Instalações novas sugerem a porta 8787 para o Remote.

## Appliance

- Volume, mudo e temporizador no player.

## Limitações conhecidas

- No Sonante Remote, depois de o Wi-Fi cair com o Signal Path aberto, é preciso fechar e abrir o app.

Não é preciso atualizar o app: o Sonante Remote 0.2.0 e o 0.1.0 mostram as telas novas, que são enviadas pelo computador.

## O que foi validado, e como

- **Pacote Arch final, testado pelo mantenedor** em um PC.
- **Pacote ARM64 final, testado pelo mantenedor** em uma Orange Pi.
- **`.deb` amd64 e `.rpm` finais, testados pelo mantenedor em máquinas virtuais:** o `.deb` em Debian e Ubuntu 22.04, o `.rpm` em Fedora. A instalação e o início automático funcionaram normalmente. Não foram testados em equipamento físico.
- **Conferido automaticamente:** as suítes de testes do projeto e a instalação dos quatro pacotes em sistemas limpos.
- **Não testado:** voltar para a 0.9.1.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os motores de áudio fixados (os mesmos da 0.9.1) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.2-1_amd64.deb` | `sudo apt install ./sonante_0.9.2-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.2-1_arm64.deb` | `sudo apt install ./sonante_0.9.2-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.2-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.2-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.2-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.2-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.2-1_amd64.deb` | 98 133 002 | `86f878128f7e50bd823761356c1916816f4eb84cd0c13e5e70f71fdb149046f6` |
| `sonante_0.9.2-1_arm64.deb` | 45 141 104 | `44e3783b6eb2127edcb4c60b4f51b62f4deec44fa697cfff278842449cee736e` |
| `sonante-0.9.2-1.x86_64.rpm` | 89 642 201 | `414a5b7514e8796af959b2b50c8291215cab7da0aa24186e3c7e72176962ed57` |
| `sonante-0.9.2-1-x86_64.pkg.tar.zst` | 110 864 193 | `34a512599e296c2647e1be246d7d9e7b1d7dd22250f7d1f272434793848851d6` |
