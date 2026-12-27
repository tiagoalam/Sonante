# Sonante 0.9.4

**O selo bit-perfect agora também vale para FLAC de Plex, Jellyfin e Subsonic, a tela pode ficar ligada com a música e a biblioteca local ganhou ferramentas para arquivos que sumiram.**

Mudanças desde a 0.9.3. O perfil e a biblioteca continuam no mesmo formato: a 0.9.3 ainda os abre.

**O Sonante é beta até a versão 1.0.** Erros, sugestões e ideias são bem-vindos por e-mail ou no GitHub; os endereços estão em Sobre.

## Selo bit-perfect

- **FLAC de Plex, Jellyfin e Subsonic** recebe o selo nas mesmas condições do arquivo local, somente em estéreo 16/44,1, 24/96 e 24/192. O formato é lido do que o servidor de fato entregou.
- Se a transferência parar, for cortada ou vier em partes, o selo se apaga até o fim da faixa.
- **O FLAC do Plex agora passa pela ponte local do Sonante**, como o do Jellyfin e o do Subsonic, também no modo Compartilhado. O motor de áudio não recebe mais o endereço do servidor.

## Biblioteca local

- **Remover do catálogo** os arquivos indisponíveis.
- **Localizar pasta** de uma fonte que foi renomeada ou movida, sem perder favoritos e playlists.
- O Sonante **pergunta antes** de marcar como indisponível uma fonte que de repente aparece sem música.

## Tela

- **Manter a tela ligada enquanto a música toca**: nova opção, ligada no Appliance e desligada no Desktop.

## Celular (Sonante Remote)

- Percebe pastas adicionadas ou removidas, e a troca entre Desktop e Appliance, sem reabrir.
- Escolhe os modelos de VU e de espectro do Appliance.

## Preferências

- Em Interface, a escolha entre Desktop e Appliance vem primeiro, e Aparência passou a ser um subitem.

## Limitações conhecidas

- O selo de servidor só existe em 16/44,1, 24/96 e 24/192, e não aparece no celular.
- O selo de servidor com Subsonic não foi medido em ARM64.
- Pausar e retomar perde cerca de 0,6 segundo de áudio, também com arquivo no computador. Já era assim. Foi medido em saída virtual, não em um DAC.
- Na Orange Pi, abrir o Sonante pelo ícone já levou de 6 a 15 segundos a mais. A causa ainda não é conhecida.
- Em placa ARM64, a primeira abertura depois de reiniciar pode demorar de 5 a 7 segundos a mais.
- Se só uma parte das pastas de música respondeu quando o Sonante abriu, as outras só entram ao abrir de novo.
- Em Direct, o momento em que os medidores se movem é calculado pela placa de som, não medido.
- Medidores e espectro param por cerca de um segundo e meio perto do fim de uma faixa em que você pulou.
- Pausar nos últimos quatro segundos dessa faixa pode retomar até um segundo adiante.

Não é preciso atualizar o app do celular: o computador envia a página nova.

## O que foi validado, e como

- **Antes da publicação, o código foi testado pelo mantenedor em pacotes de teste** (Arch e ARM64) em um PC, em uma Orange Pi e, pelo Sonante Remote, no celular: as mudanças da biblioteca local, a tela ligada, o celular, as Preferências e o selo de servidor, incluindo o corte de rede numa faixa longa. Os pacotes de teste levam o mesmo código do aplicativo, com número de versão anterior, e os mesmos motores de áudio, mas não são os arquivos desta release.
- **Saída USB capturada** nas três taxas: Plex e Jellyfin no PC e na Orange Pi, Subsonic no PC. As capturas do Plex foram feitas antes de o FLAC dele passar pela ponte local.
- **Pacotes finais:** não instalados em nenhuma máquina quando a release foi publicada.
- **`.deb` amd64 e `.rpm`:** não testados pelo mantenedor.
- **Conferido automaticamente:** as suítes de testes do projeto e a instalação dos quatro pacotes finais em sistemas limpos.
- **Não testado:** voltar para a 0.9.3.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os motores de áudio fixados (os mesmos da 0.9.3), passam a depender da libXss e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.4-1_amd64.deb` | `sudo apt install ./sonante_0.9.4-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.4-1_arm64.deb` | `sudo apt install ./sonante_0.9.4-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.4-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.4-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.4-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.4-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.4-1_amd64.deb` | 98 150 114 | `d08a369456c5082e56bd0df2a92d4857b59d19b8a0a3895d3efec1a738f3e558` |
| `sonante_0.9.4-1_arm64.deb` | 45 223 952 | `396a2e948c80c5ed6984c305c52a232e2c6c33b6def1dcd737bb82842c5a9ecc` |
| `sonante-0.9.4-1.x86_64.rpm` | 89 736 709 | `2ce4b8645edda8d42d7cf8ea90f5e7cf6ec61ce274f293826f8d0a03744cc0b2` |
| `sonante-0.9.4-1-x86_64.pkg.tar.zst` | 110 986 380 | `ab22055c5db20355cc8d2c11269d73249d8df2d2b8984c4b29f46eb8a83af315` |
