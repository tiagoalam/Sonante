# Sonante 0.9.5

**A ficha do disco, os discos esquecidos no Explorar, o Jellyfin com o que as outras fontes já tinham e o selo bit-perfect repetido no celular.**

Mudanças desde a 0.9.4. O catálogo continua no mesmo formato: a 0.9.4 ainda o abre.

**O Sonante é beta até a versão 1.0.** Erros, sugestões e ideias são bem-vindos por e-mail ou no GitHub; os endereços estão em Sobre.

## Biblioteca local

- **Ficha do disco** na tela do álbum: gravadora, ano original, regência, músicos, produção, letra, só quando os arquivos trazem. Um clique no nome mostra os outros discos com o mesmo nome escrito igual, e voltar retorna ao disco.
- **Esquecidos**, no Explorar: discos ouvidos há mais de 90 dias e discos sem reprodução registrada desde que o histórico passou a valer. Com o histórico desligado ou curto, nada é afirmado sobre o que nunca foi tocado.

## Jellyfin

- Playlists inteligentes, sessões de escuta e comparação de versões. Nada é gravado no servidor.

## Celular (Sonante Remote)

- Mostra o selo bit-perfect quando o computador mostra, com a mesma explicação. Na dúvida, sem selo.

## Telas

- No Appliance, a barra de baixo avança e volta na faixa, e o topo de duas linhas não é mais espremido.
- No Desktop, o botão de tocar sobre a capa é o mesmo no Local, Plex, Subsonic e Jellyfin; no Appliance ele continua sempre à vista, no centro ou no canto conforme a fonte. Clicar na capa abre o álbum, também no Explorar Local.

## Diagnóstico

- **Copiar diagnóstico** inclui sistema, motores, modo e saída de áudio e o estado das fontes, sem caminhos, nomes de usuário, endereços nem senhas.

## Limitações conhecidas

- Pausar e retomar perde cerca de 1 segundo em Direct e Compartilhado (0,14 segundo no Compartilhado com equalizador).
- A primeira leitura das fichas de disco em pasta de rede é demorada.
- A 0.9.4 não restaura um backup que contenha os dados novos do Jellyfin.

Não é preciso atualizar o app do celular: o computador envia a página nova.

## O que foi validado, e como

- **Pacotes oficiais instalados pelo mantenedor** em um PC com CachyOS (x86_64) e em uma Orange Pi (ARM64), e o roteiro de verificação passou: instalar, abrir, tocar uma faixa, abrir a ficha de um disco e, na Orange, o topo e a barra de baixo do Appliance.
- **Não testado com a 0.9.5:** máquinas virtuais com Debian, Fedora e Ubuntu; o `.deb` amd64 e o `.rpm` pelo mantenedor.
- **Conferido automaticamente:** as suítes de testes do projeto e a instalação dos quatro pacotes finais em sistemas limpos.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os motores de áudio fixados (os mesmos da 0.9.4), não passam a depender de nada novo e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.5-1_amd64.deb` | `sudo apt install ./sonante_0.9.5-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.5-1_arm64.deb` | `sudo apt install ./sonante_0.9.5-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.5-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.5-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.5-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.5-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.5-1_amd64.deb` | 98 262 620 | `492c6566c4bf15aae59fde0c094c7ca48222c5f38d735ed504ab4862d9d0a146` |
| `sonante_0.9.5-1_arm64.deb` | 45 333 956 | `d2b00c2a3b0e1fe74d89213a618aa526024761ead24be17373ac5d03e7175638` |
| `sonante-0.9.5-1.x86_64.rpm` | 89 838 817 | `6ccfdac6e05c65d97e5696bafde524b928ae49c5afb2974fb42c5f790fbee00b` |
| `sonante-0.9.5-1-x86_64.pkg.tar.zst` | 111 134 628 | `2fbaac455c1813a329ddc156460808acfb9c53b01b602442a8b95f35815e870e` |
