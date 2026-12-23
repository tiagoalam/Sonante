# Sonante 0.9.0

**Ajuste o seu fone de ouvido, toque a sua coleção do Jellyfin e veja quando o modo Direct entrega o som sem alterações até a saída USB.**

Mudanças desde a 0.8.9.

## Meus fones (aba nova no Equalizador)

- Cadastre o seu fone e guarde ajustes com nome, calculados a partir de uma medição publicada, de uma curva alvo e do seu gosto (graves, agudos, inclinação e intensidade).
- **As medições não vêm com o Sonante.** Ele só as baixa do projeto AutoEq, no GitHub, depois que você autoriza, e as guarda para uso sem internet.
- Também dá para cadastrar um fone só pelo nome ou a partir de um arquivo `ParametricEQ.txt`.
- **Comparar:** dois ajustes, ou um ajuste e sem EQ, no mesmo volume, com a sua música. **Teste às cegas** em seis rodadas. **Descobrir meu gosto** monta um ajuste pelas suas respostas.
- Os ajustes de fone atuam só em Shared EQ.

## Equalizador

- As duas abas têm o mesmo topo, que diz o que está tocando.
- Em Shared EQ, escolher um preset manual já o aplica.
- O Sonante pergunta antes de perder uma edição não salva, ao trocar de preset ou ao sair do Equalizador.

## Jellyfin (fonte nova)

- Ative em Preferências → Fontes. Álbuns, artistas, anos, gêneros, busca, Explorar, favoritos, recentes, fila e playlists.
- O Sonante toca o arquivo original do servidor e não grava nada nele: favoritos e histórico ficam no seu computador. A senha é usada uma vez e não é guardada.
- A API foi conferida num servidor 12.4.0. A 10.11 foi conferida apenas no código do Jellyfin.

## Selo bit-perfect no modo Direct

O selo aparece só quando tudo é verdade para a faixa tocando: modo Direct, arquivo **FLAC estéreo do seu computador** (16 bits em 44,1 ou 48 kHz; 24 bits de 44,1 a 192 kHz), DAC USB em **controlador xHCI**, saída na mesma taxa, volume em 100 sem mudo, e sem ReplayGain, crossfade ou MixRamp.

- Ele vale **até a saída USB**. Não diz nada sobre o que o DAC faz por dentro.
- A regra foi medida em **duas máquinas** (um PC x86_64 e uma Orange Pi 5). Para outros computadores com xHCI, é uma inferência.
- Sem selo não quer dizer som alterado: quer dizer que o Sonante não tem como afirmar. Numa porta USB 2.0 antiga (EHCI), medimos a perda dos primeiros pacotes em parte dos inícios; outra porta pode resolver.

## Fontes e biblioteca

- Local, Plex, Subsonic e Jellyfin usam as mesmas abas, barra, busca e cartões.
- **Mudou o padrão:** as fontes abrem em "Adicionados recentemente" e lembram a ordem que você escolher.
- O Subsonic ganhou Artistas, Anos e Gêneros, o menu de fila, a seleção de faixas e "Informações do arquivo". As telas de artista do Plex e do Subsonic têm as quatro visualizações do Local.
- O menu lateral mostra as quatro fontes; a desativada fica apagada e leva às Preferências.
- Coleção local: filtro por formato e taxa de amostragem.
- Playlists de arquivos locais podem ser importadas e exportadas em M3U e M3U8.

## Limitações conhecidas

- O Remote não navega na biblioteca do Jellyfin (mostra a faixa que está tocando), não tem o selo nem Meus fones.
- O backup portátil (`.snb`) continua **sem tela**. Está previsto voltar na 0.9.1.
- Coleções pessoais, playlists inteligentes, sessões de escuta e Comparar versões não incluem o Jellyfin.
- **Antes de voltar para a 0.8.9:** faça uma cópia do perfil. Versões anteriores podem recusar playlists com faixas do Jellyfin. A volta não foi testada.
- Nos ajustes de fone, o Sonante reduz o nível com uma margem pequena para não perder volume. Pode haver saturação em algumas músicas; nesse caso ele reduz um pouco mais sozinho. Esse ajuste automático fica parado durante a comparação e o teste às cegas. Comece com o volume baixo.
- O `.deb` amd64 e o `.rpm` foram testados só em máquinas virtuais, não em equipamento físico.
- Windows não faz parte desta versão.

## O que foi validado, e como

- **Pacotes finais, instalados e testados pelo mantenedor em equipamento:**
  - pacote Arch num PC (CachyOS): instalado, tudo certo;
  - `.deb` ARM64 numa Orange Pi: instalado, selo bit-perfect, tocando bem, layout da tela do fone corrigido.
- **Pacotes finais instalados e testados pelo mantenedor em máquinas virtuais:** o `.deb` amd64 e o `.rpm`.
- **Testado pelo mantenedor em máquina real com versões de teste, anteriores aos pacotes finais:**
  - o selo bit-perfect e as fontes padronizadas, num PC (CachyOS) e numa Orange Pi;
  - Meus fones, comparação, teste às cegas, Descobrir meu gosto e presets do equalizador, no PC e na Orange Pi;
  - importar e exportar M3U;
  - o filtro por formato e taxa, no PC, no Desktop e no Appliance;
  - Jellyfin, no PC e na Orange Pi.
- **Medições do selo:** capturas do sinal USB nas duas máquinas acima.
- **Sem teste registrado em máquina real:** álbuns CUE nesta versão e o reaproveitamento da cópia do banco.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os seus runtimes de áudio fixados (os mesmos da 0.8.9) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.0-1_amd64.deb` | `sudo apt install ./sonante_0.9.0-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.0-1_arm64.deb` | `sudo apt install ./sonante_0.9.0-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.0-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.0-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.0-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.0-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.0-1_amd64.deb` | 97 561 026 | `d2b495afaa90874f79df03c4ea7eb692dab3c2ed013f0b51ffacc9acccf1b0f7` |
| `sonante_0.9.0-1_arm64.deb` | 44 794 536 | `71026c165c2a64f74d2f36ae4af9bc1a3772db955c87bc41b838d46a3f7ddc96` |
| `sonante-0.9.0-1.x86_64.rpm` | 89 142 829 | `7305e020373597051f587540645fa9ed4f4b09e5119757dd0101c47e40838772` |
| `sonante-0.9.0-1-x86_64.pkg.tar.zst` | 110 324 812 | `1816913513ebbc4d2d502de363faac17a6113421ca9e28d62baf1dab462182d9` |
