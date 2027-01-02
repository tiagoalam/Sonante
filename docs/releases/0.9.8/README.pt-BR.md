# Sonante 0.9.8

**A música pode continuar quando a fila acaba, e correções na fila e nas faixas de alta resolução.**

Mudanças desde a 0.9.7.

**O Sonante é beta até a versão 1.0.** Erros, sugestões e ideias são bem-vindos por e-mail ou pelo GitHub; os endereços estão em Sobre.

## Novidades

- **Continuar com música parecida:** opção desligada de fábrica; quando a fila acaba sozinha, entra um disco inteiro da mesma fonte.
- **Disco surpresa:** mostra capa e nome; só toca depois de "Tocar".
- **Temporizador:** também para no fim da faixa ou do disco.
- **Coleções:** botão "Tocar" para a coleção inteira, na ordem mostrada.
- **Pastas e encarte:** o Local ganha a visão "Pastas", e discos com PDF ou imagens na pasta ganham o botão "Encarte".
- **Servidores:** dá para informar ao Plex, Jellyfin ou Subsonic o que foi ouvido (desligado de fábrica).

## Correções

Todos estes defeitos já existiam na 0.9.7.

- Uma faixa de alta resolução vinda de um servidor rápido podia terminar antes da hora, sem aviso (visto em ARM64).
- Adicionar à fila um disco local com folha CUE sempre falhava.
- Adicionar um disco podia terminar em "não foi possível confirmar" quando o disco ou a pasta de rede demorava a abrir os arquivos.
- Adicionar um disco local inteiro pelo celular era recusado.
- "Motor de áudio indisponível" aparecia por um instante no fim da fila.

## Atenção: certificados

Um endereço HTTPS aberto pelo motor de áudio (por exemplo, uma rádio num servidor caseiro) agora é recusado se o certificado traz o nome do servidor só no Common Name, sem SAN. Gere o certificado de novo com SAN.

## Limitações

- O aviso ao servidor e a exibição em "tocando agora" foram testados só com servidores de imitação.
- "Continuar com música parecida" não foi testado com Jellyfin nem Plex.

## O que foi validado, e como

- **Som:** com arquivos sintéticos e os motores distribuídos escrevendo em saída virtual.
- **Servidores:** servidores Plex, Subsonic e Jellyfin de imitação.
- **Telas:** conferência automática em navegador sem janela.
- **Em máquinas reais:** o mantenedor usou uma candidata desta versão num PC e numa Orange Pi, e instalou os pacotes oficiais nos dois.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os próprios motores de áudio (os da 0.9.7 com uma libcurl mais nova) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalação |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.8-1_amd64.deb` | `sudo apt install ./sonante_0.9.8-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.8-1_arm64.deb` | `sudo apt install ./sonante_0.9.8-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.8-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.8-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.8-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.8-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.8-1_amd64.deb` | 98 890 666 | `be1d97efd1b7f076016a39a9a27369a242f4fe9b64e5b64652c55d7a82b18e1c` |
| `sonante_0.9.8-1_arm64.deb` | 45 629 692 | `f6924d5a77bf26ac023d7783b5ae3cc967575794e2408113f3344ce1c05b2eaa` |
| `sonante-0.9.8-1.x86_64.rpm` | 90 330 721 | `473b424a32f08b2cb5ce4e6ce112bc0ec8b01d00532538f920af8324e1b34c47` |
| `sonante-0.9.8-1-x86_64.pkg.tar.zst` | 111 641 414 | `393ea28aa5c12d9a2b8ce0ec827376eb9ebec7220dc65ede4c104484e49e24e3` |
