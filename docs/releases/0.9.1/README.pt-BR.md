# Sonante 0.9.1

**O celular passa a controlar o Sonante inteiro, inclusive o Jellyfin, e os seus dados ganham uma cópia de segurança.**

Mudanças desde a 0.9.0.

## Antes de atualizar

Na primeira abertura, a 0.9.1 atualiza o catálogo da biblioteca, depois de guardar uma cópia completa ao lado dele. **Depois disso, a 0.9.0 não abre mais esse catálogo.** Para voltar, é preciso repor a cópia `.bak`: veja [Voltar para a 0.9.0](#voltar-para-a-090).

## Celular (Sonante Remote)

- **Jellyfin no celular:** álbuns, artistas, gêneros, busca, Explorar, favoritos, recentes, playlists e capas.
- **Limpar fila**, com confirmação.
- Coleções: abrir, tocar, acrescentar, mover e tirar álbuns.
- Timer para dormir. Desligar ou reiniciar o aparelho, se você permitir em Preferências.
- Mostra o fone em uso e pergunta antes de um preset tomar o lugar dele.
- **Reconecta sozinho** e diz a causa quando não consegue. Voltar devolve ao mesmo ponto da lista.
- Depois de uma queda do servidor, da saída de áudio ou do motor, os controles continuam funcionando. Se o áudio não iniciar, há um botão para tentar de novo. Nada toca sozinho.
- O pareamento só vence com 30 dias **sem uso**. Na interface Appliance, só acaba quando você o revoga.

## Seus dados

- **Backup em Preferências:** guarda favoritos, playlists, coleções, histórico, presets, fones, rádios e preferências; restaura na abertura seguinte e permite desfazer. Não guarda músicas, senhas nem contas. O arquivo não é cifrado.

## Biblioteca

- Coleções pessoais aceitam álbuns do Jellyfin, e a ordem dos álbuns pode ser mudada.
- Bits e compositores das músicas locais, com filtro por bits e busca por compositor. Eles são lidos em segundo plano depois da atualização; numa biblioteca de 56 mil faixas a estimativa é de pouco mais de uma hora, uma vez só, com botão de pausa.
- Créditos unidos por "/" aparecem como artistas separados quando a biblioteca comprova uma das partes. Nada é gravado nos arquivos.

## Áudio

- Se o DAC cai durante o Shared EQ, dá para voltar ao Shared EQ quando ele retorna, sem fechar o Sonante.
- Próxima e Anterior tocam também com a fila parada.
- Toda troca de modo que falha fica registrada no log, com a etapa e a causa, sem o nome do aparelho.

## Aparelho dedicado

- Opção de abrir o Sonante com o sistema (desligada por padrão). Aberto assim, ele espera até 2 minutos pelas pastas de música da rede antes de iniciar o áudio; a janela já aparece nesse tempo. Disco USB desconectado ou pasta apagada não seguram a abertura.
- Depois que o Sonante abre com o sistema, **o áudio e a fila levam alguns segundos para liberar**, mais ainda se ele estiver esperando a rede. A fila volta parada.
- Se a pasta de rede não vier nesse prazo, o PC e o celular avisam e dizem o que fazer.
- O Remote ligado antes de a rede existir tenta de novo até ela chegar, no mesmo endereço e com as mesmas permissões que você configurou.
- Um script, `scripts/setup-appliance.sh`, prepara uma placa ARM64 com Debian ou Ubuntu só para o Sonante. Ele foi usado numa Orange Pi 5 com Debian 13 que já entrava sozinha na conta: ligou a abertura do Sonante e depois desfez. Ligar o login automático do zero não foi testado numa placa real.

## Limitações conhecidas

- **Pastas de música em rede:** a espera de até 2 minutos só vale quando o Sonante abre com o sistema. Aberto pelo ícone, ou depois desse prazo, o áudio não tenta de novo sozinho quando a pasta volta. Se nenhuma pasta responder, o áudio não inicia; se só uma parte responder, as faixas das outras ficam marcadas na fila. Quando a pasta voltar, feche e abra o Sonante. Isso vale para quem configurou as pastas pelo assistente inicial ou por Preferências; perfis antigos, sem essa configuração, esperam a pasta e continuam sozinhos. Pastas de rede montadas à mão, fora do `fstab` e do systemd, não são esperadas.
- Arquivos APE não mostram os bits.
- Backup: faixas de SACD e itens sem prova não são reconhecidos em outro computador.
- Playlists inteligentes, sessões de escuta e Comparar versões não incluem o Jellyfin.
- O Remote não tem o selo bit-perfect nem o cadastro de fones, e não busca por compositor.
- O Windows não faz parte desta versão.

## Voltar para a 0.9.0

O que você mudou nas coleções ou indexou depois da atualização não volta. Com o Sonante fechado:

```bash
cd ~/.local/share/sonante/data/catalog
mkdir catalogo-esquema-16 && mv catalog.sqlite3 catalogo-esquema-16/
for f in catalog.sqlite3-wal catalog.sqlite3-shm; do [ -e "$f" ] && mv "$f" catalogo-esquema-16/; done
cp -p "$(ls -t catalog.sqlite3.pre-migration-v15-*.bak | head -1)" catalog.sqlite3
```

Depois, instale a 0.9.0. Os arquivos `-wal` e `-shm` precisam sair junto. A volta foi testada só no catálogo, não no programa inteiro: faça antes uma cópia do perfil (`~/.config/sonante`).

## O que foi validado, e como

- **Pacote final ARM64, testado pelo mantenedor numa Orange Pi 5 (Debian 13):** dois boots seguidos com início automático e músicas numa pasta de rede. Nos dois, o Sonante abriu antes da rede, esperou a pasta e continuou sozinho.
- **Pacote final Arch:** instalado num PC (CachyOS).
- **Pacotes finais `.deb` amd64 e `.rpm`, testados pelo mantenedor em máquinas virtuais:** o `.deb` em Debian e Ubuntu, o `.rpm` em Fedora. Não foram testados em equipamento físico.
- **Testado pelo mantenedor com uma versão de teste, anterior aos pacotes finais:** num PC (CachyOS), com o DAC, e num celular Android.
- **Verificado automaticamente:** as suítes do projeto, o motor de áudio em saída nula, a atualização a partir da cópia de um perfil da 0.9.0 e a espera pela pasta de rede numa máquina virtual.
- **Não testado:** voltar para a 0.9.0 com o programa inteiro.

## Instalação

Feche o Sonante antes de atualizar. Os pacotes trazem os seus runtimes de áudio fixados (os mesmos da 0.9.0) e não ativam um serviço MPD do sistema.

| Distribuição | Pacote | Instalar |
|---|---|---|
| Ubuntu 22.04 ou mais novo, Linux Mint, Debian 13 (x86_64) | `sonante_0.9.1-1_amd64.deb` | `sudo apt install ./sonante_0.9.1-1_amd64.deb` |
| Debian 13 (ARM64) | `sonante_0.9.1-1_arm64.deb` | `sudo apt install ./sonante_0.9.1-1_arm64.deb` |
| Fedora 43 ou 44 (x86_64) | `sonante-0.9.1-1.x86_64.rpm` | `sudo dnf install ./sonante-0.9.1-1.x86_64.rpm` |
| Arch, Manjaro, CachyOS (x86_64) | `sonante-0.9.1-1-x86_64.pkg.tar.zst` | `sudo pacman -U ./sonante-0.9.1-1-x86_64.pkg.tar.zst` |

Ou use o instalador guiado: `curl -fsSLO https://tiagoalam.github.io/Sonante/install.sh && bash install.sh`. Para conferir um download, rode `sha256sum -c SHA256SUMS.txt` na pasta com todos os arquivos da release.

| Pacote | Bytes | SHA-256 |
|---|---:|---|
| `sonante_0.9.1-1_amd64.deb` | 97 974 710 | `3d5d3f92a8a43b0c692ad8776c1657f5033e684cc7c3831ac59017cd2eba08eb` |
| `sonante_0.9.1-1_arm64.deb` | 45 064 568 | `9cbbf977fe2fd7f36e93f1fb85d2ea674baafeff083fde59a182e036f1d4f9a5` |
| `sonante-0.9.1-1.x86_64.rpm` | 89 473 361 | `e07a0c7653d49dcc6453dee506fc7dc2961c67c5ca51ff4ea375cadaeac59462` |
| `sonante-0.9.1-1-x86_64.pkg.tar.zst` | 110 720 569 | `9885fe0ee070a949080cd26e68d552ce0e5c75f9af711c61e03a349fddc58b37` |
