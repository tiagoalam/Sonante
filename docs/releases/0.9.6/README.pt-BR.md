# Sonante 0.9.6

**O selo bit-perfect em mais casos, e correções nos servidores HTTPS no Fedora, na contagem de álbuns favoritos e no Appliance.**

Mudanças desde a 0.9.5.

**O Sonante é beta até a versão 1.0.** Erros, sugestões e ideias são bem-vindos por e-mail ou pelo GitHub; os endereços estão em Sobre.

## Selo bit-perfect

- Plex, Jellyfin e Subsonic ganham o selo nos mesmos formatos do arquivo local: 16 bits em 44,1 e 48 kHz, 24 bits de 44,1 a 192 kHz.
- Em x86_64 o selo passa a valer também para DACs que recebem S24_3LE. A captura foi feita num Fosi Audio SK02. Não vale para ARM64.

## Correções

- **Fedora:** o motor de áudio podia recusar servidores HTTPS por não achar o arquivo de certificados. Agora usa o arquivo do próprio sistema. Certificado e nome do servidor continuam verificados.
- **Arch:** o pacote pede `libgcc`, `libstdc++` e `libgomp` no lugar de `gcc-libs`.
- **Favoritos:** o número de álbuns do Subsonic e do Jellyfin aparece ao abrir a tela, sem abrir cada aba.
- **Appliance:** as prateleiras de tema do Explorar mantêm o botão de tocar na tela.

## Limitações conhecidas

- Em faixas de servidor, só 16/44,1, 24/96 e 24/192 em S32_LE foram capturados com o áudio vindo por HTTP. Os demais casos, S24_3LE incluído, são inferidos do arquivo local.
- Pausar e retomar perde cerca de 1 segundo em Direct e Shared (medido em saída virtual).

## O que foi validado, e como

- **S24_3LE:** oito capturas USB num PC x86_64, com o motor distribuído e arquivo local, todas exatas.
- **Certificados:** os dois motores distribuídos contra um servidor HTTPS local, com saída virtual. Não testado num Fedora de verdade.
- **Telas:** conferência automática em navegador sem janela, em 1024x600, 800x480 e 1920x1080, com dados inventados.
- **Arch:** a regra dos metadados tem testes automáticos.
- **Em máquinas de verdade:** o mantenedor usou uma candidata desta versão num PC com CachyOS e num PC do trabalho com Manjaro e o SK02, e instalou o pacote oficial no PC com CachyOS.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os motores de áudio fixados (os mesmos da 0.9.5) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.6-1_amd64.deb` | `sudo apt install ./sonante_0.9.6-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.6-1_arm64.deb` | `sudo apt install ./sonante_0.9.6-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.6-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.6-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.6-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.6-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.6-1_amd64.deb` | 98 294 002 | `db164799f8f1c6a89aaa73efac392f9f2ccd5d944a7d1d989344fb7a5d0029da` |
| `sonante_0.9.6-1_arm64.deb` | 45 334 336 | `8bec97794337513ac0e8086db8a2d2a66f988977c8158e6e1d5e94314ae3d278` |
| `sonante-0.9.6-1.x86_64.rpm` | 89 850 813 | `471796589c354104cca642924cb777eac02cf8b13e15e1b614f09c691aff9c28` |
| `sonante-0.9.6-1-x86_64.pkg.tar.zst` | 111 132 409 | `a80f9e0c3128786c29bb98615d915a87ab0f6a76f86838b739b84f3ee6aa0f11` |
