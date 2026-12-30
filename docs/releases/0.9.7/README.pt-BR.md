# Sonante 0.9.7

**Discos contínuos sem cortes, letra no tempo da música, busca sem acento e um celular que responde mesmo com um servidor lento.**

Mudanças desde a 0.9.6.

**O Sonante é beta até a versão 1.0.** Erros, sugestões e ideias são bem-vindos por e-mail ou pelo GitHub; os endereços estão em Sobre.

## Ouvir

- **SACD:** faixas contínuas se emendam sem perder som, uma pausa longa não corta mais a faixa e um disco sem índice começa na hora.
- **MP3:** arquivos codificados com LAME tocam até a última amostra.
- **Equalizador:** os agudos de músicas em 44,1 kHz deixam de ser atenuados. Com um ajuste sem atenuação, material alto pode chegar ao máximo da saída: confira o volume na primeira vez.
- **Letra:** a linha destacada acompanha o que está sendo ouvido, e o ajuste `[offset:]` do arquivo passa a valer.
- **Conexão que cai:** uma faixa FLAC de servidor é retomada de onde parou quando o arquivo é o mesmo.

## Servidores desligados ou lentos

- Uma playlist, um álbum ou "Adicionar à fila" seguem com o que pode tocar, e um aviso diz qual servidor não respondeu.
- A fila salva volta inteira com o Plex desligado, e a posição salva espera a faixa abrir.
- Um aviso aparece quando uma faixa não pôde ser tocada.

## No celular

- O menu abre na hora mesmo com o Plex sem responder.
- Estado e pausa continuam respondendo enquanto um servidor demora.
- O celular deixa de perder o computador quando a rede só avisa de mudanças sem importância.

## Biblioteca

- A busca encontra nomes com e sem acento.
- Folhas CUE em outras codificações são lidas, e encontram o arquivo mesmo com o nome escrito de outro jeito.
- `.ape`, `.wma` e `.mpc` tocam.
- Um arquivo com tags editadas em outro programa toca sem precisar de "Atualizar".
- A primeira leitura de um acervo grande ficou mais leve.
- No Appliance em tela baixa, a lista de álbuns ocupa a maior parte da tela.

## Limitação conhecida

- A letra foi medida sem placa de som: um aparelho Bluetooth acrescenta um atraso próprio, e a linha pode chegar um pouco antes do som.

## O que foi validado, e como

- **Som:** com arquivos sintéticos e os motores distribuídos escrevendo em saída virtual.
- **Servidores:** servidores falsos, desligados, mudos, lentos, com erro e recusando a senha.
- **Telas:** conferência automática em navegador sem janela.
- **Em máquinas reais:** o mantenedor usou uma candidata desta versão num PC e numa Orange Pi, e instalou o pacote oficial no PC.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os próprios motores de áudio (os mesmos da 0.9.6) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalação |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.7-1_amd64.deb` | `sudo apt install ./sonante_0.9.7-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.7-1_arm64.deb` | `sudo apt install ./sonante_0.9.7-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.7-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.7-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.7-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.7-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.7-1_amd64.deb` | 98 616 374 | `348416aea321e8165c2da06009c6391208d273e92308c3fa74363c92a161f637` |
| `sonante_0.9.7-1_arm64.deb` | 45 433 556 | `29e022a85f048c0f21b2e3565d24d5673dd080b5dfd2559431a09139a2d49794` |
| `sonante-0.9.7-1.x86_64.rpm` | 90 028 161 | `c680ad146778680890af5ba753255f91e562c39dde5eb43bb4efd06a657621c7` |
| `sonante-0.9.7-1-x86_64.pkg.tar.zst` | 111 315 856 | `64a07cdf93626a3a503c890cb7f8dfb204dfa8d8fe5676e27a8659e5731f726e` |
